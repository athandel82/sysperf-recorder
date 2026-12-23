//! Reads and checks the configuration file.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The settings of a recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configuration {
    /// The device to record.
    pub host: Host,
    /// Parent directory of the result directories; relative paths are relative to the current
    /// directory.
    pub result_dir: PathBuf,
}

/// The device to record, chosen by its connection type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Host {
    /// The machine the program runs on.
    Local,
    /// A device reached over SSH.
    Ssh(SshHost),
    /// A device reached through the `adb` program.
    Adb(AdbHost),
}

/// Which ADB device to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbHost {
    /// Serial number, never empty; `None`: the only attached device.
    pub serial: Option<String>,
    /// Whether a connection lost during a recording is made anew.
    pub reconnect: bool,
}

/// Where an SSH device is and how to log in to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshHost {
    /// Host name or address.
    pub name: String,
    /// TCP port, never 0.
    pub port: u16,
    /// The user to log in as.
    pub username: String,
    /// The password; without one only key files are tried.
    pub password: Option<Password>,
    /// Whether the key of an unknown host is accepted and recorded.
    pub accept_new_host_key: bool,
    /// Whether a connection lost during a recording is made anew.
    pub reconnect: bool,
}

/// `this machine`, `<user>@<address>` for SSH, or `adb device` with the serial number if one is
/// configured; never the password.
impl fmt::Display for Host {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Local => formatter.write_str("this machine"),
            Self::Ssh(host) => write!(formatter, "{}@{}", host.username, host.address()),
            Self::Adb(AdbHost { serial: None, .. }) => formatter.write_str("adb device"),
            Self::Adb(AdbHost {
                serial: Some(serial),
                ..
            }) => write!(formatter, "adb device {serial}"),
        }
    }
}

impl SshHost {
    /// The host name, with the port when it is not the usual one.
    pub fn address(&self) -> String {
        match self.port {
            22 => self.name.clone(),
            port => format!("{}:{port}", self.name),
        }
    }
}

/// A password; its debug output is `***`.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Password(String);

impl Password {
    /// The password itself, for the login only: never print or store it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("***")
    }
}

/// The configuration file is missing or invalid; reads `<file>: <cause>`, on one line.
#[derive(Debug, thiserror::Error)]
#[error("{}: {cause}", file.display())]
pub struct ConfigurationError {
    file: PathBuf,
    cause: String,
}

impl Configuration {
    /// Reads the settings from `file`.
    ///
    /// @satisfies: REQ-CFG-001 -- response "take the connection type and the parent directory of
    ///     the results from the configuration file"
    /// @satisfies: REQ-CFG-002 -- trigger "the configuration file is missing or invalid", response
    ///     "fail with an error naming the file and the cause"
    ///
    /// # Errors
    ///
    /// [`ConfigurationError`] when the file cannot be read, is no YAML, lacks `host` or, for SSH,
    /// `host.username`, or holds an unknown key or an unsupported value, such as an empty
    /// `result_dir`, `host.name` for SSH or `host.serial` for ADB. A key without a value counts
    /// as left out. The text names the faulty key or value and never shows lines of the file.
    pub fn load(file: &Path) -> Result<Self, ConfigurationError> {
        let failure = |cause: String| ConfigurationError {
            file: file.to_owned(),
            cause,
        };
        let text = fs::read_to_string(file).map_err(|error| failure(error.to_string()))?;
        // The default text of a YAML error quotes the file, which can hold a password.
        let settings: Settings = serde_saphyr::from_str(&text)
            .map_err(|error| failure(error.without_snippet().to_string()))?;
        let host = settings
            .host
            .ok_or_else(|| failure("host is missing, it is mandatory".to_owned()))?
            .check()
            .map_err(failure)?;
        let result_dir = settings.result_dir.unwrap_or_else(default_result_dir);
        // It would put the results into the current directory without a word.
        if result_dir.as_os_str().is_empty() {
            return Err(failure("result_dir is empty".to_owned()));
        }
        Ok(Self { host, result_dir })
    }
}

/// The configuration file as it is written; a key without a value is `None`, as one left out.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    host: Option<HostSection>,
    result_dir: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostSection {
    connection: Option<ConnectionType>,
    name: Option<String>,
    username: Option<String>,
    password: Option<Password>,
    // Text, because the Python tool's template quotes the number.
    port: Option<String>,
    accept_new_host_key: Option<bool>,
    serial: Option<String>,
    reconnect: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ConnectionType {
    Local,
    Adb,
    #[default]
    Ssh,
}

impl HostSection {
    /// The device these settings describe, or why they are invalid. For `local` and `adb` the SSH
    /// settings are not looked at, nor `serial` for another type than `adb`, nor `reconnect` for
    /// `local`, so that one line of the file switches the device.
    fn check(self) -> Result<Host, String> {
        let reconnect = self.reconnect.unwrap_or(true);
        match self.connection.unwrap_or_default() {
            ConnectionType::Local => return Ok(Host::Local),
            ConnectionType::Adb => {
                // `adb -s ''` would answer with a message nobody understands.
                if self.serial.as_deref() == Some("") {
                    return Err("host.serial is empty".to_owned());
                }
                return Ok(Host::Adb(AdbHost {
                    serial: self.serial,
                    reconnect,
                }));
            }
            ConnectionType::Ssh => {}
        }
        let name = self.name.unwrap_or_else(default_name);
        if name.is_empty() {
            return Err("host.name is empty".to_owned());
        }
        let text = self.port.unwrap_or_else(default_port);
        let port = match text.parse() {
            Ok(port) if port > 0 => port,
            _ => {
                return Err(format!("host.port: '{text}' is no number from 1 to 65535"));
            }
        };
        Ok(Host::Ssh(SshHost {
            name,
            port,
            username: self
                .username
                .ok_or("host.username is missing, it is mandatory for ssh")?,
            password: self.password,
            accept_new_host_key: self.accept_new_host_key.unwrap_or_default(),
            reconnect,
        }))
    }
}

fn default_name() -> String {
    "localhost".to_owned()
}

fn default_port() -> String {
    "22".to_owned()
}

fn default_result_dir() -> PathBuf {
    PathBuf::from("./result/")
}
