//! Reads and checks the configuration file.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The settings of a recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Configuration {
    /// The device to record.
    pub host: Host,
    /// Parent directory of the result directories; relative paths are relative to the current
    /// directory.
    pub result_dir: PathBuf,
    /// The limits by which the report of a recording judges the device.
    pub limits: Limits,
    /// The limits by which a comparison judges a figure as worse.
    pub comparison: ComparisonLimits,
}

/// From which change on a figure of a comparison counts as worse; the defaults are not yet checked
/// on real devices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComparisonLimits {
    /// The fall of the lowest available memory, in percentage points of the total.
    pub available_memory_points: f64,
    /// The rise of the mean CPU load, in percentage points of all cores.
    pub cpu_load_points: f64,
    /// The rise of the mean `iowait`, in percentage points of all cores.
    pub disk_wait_points: f64,
    /// How much later the load of a startup settles, in seconds.
    pub settling_seconds: f64,
    /// How much more the used swap grows, in MB.
    pub swap_growth_mb: f64,
    /// How much more a program with a suspected leak grows than before, in MB.
    pub leak_growth_mb: f64,
    /// The rise of the CPU load of a program, in percentage points of one core.
    pub program_cpu_points: f64,
    /// The rise of the mean memory of a program, in MB.
    pub program_memory_mb: f64,
    /// The rise a program also needs, in percent of the earlier value.
    pub program_percent: f64,
}

impl Default for ComparisonLimits {
    fn default() -> Self {
        Self {
            available_memory_points: 5.0,
            cpu_load_points: 5.0,
            disk_wait_points: 5.0,
            settling_seconds: 20.0,
            swap_growth_mb: 50.0,
            leak_growth_mb: 10.0,
            program_cpu_points: 10.0,
            program_memory_mb: 20.0,
            program_percent: 20.0,
        }
    }
}

/// From which value on a check of the report counts as exceeded; the defaults are not yet checked
/// on real devices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// The CPU load in percent of all cores from which on an interval counts as high.
    pub cpu_load_percent: f64,
    /// The seconds of high CPU load from which on the check is exceeded.
    pub cpu_load_seconds: f64,
    /// The share of the memory, in percent, below which available memory is short.
    pub memory_available_percent: f64,
    /// The share of the memory, in percent, below which the device is unhealthy.
    pub memory_critical_percent: f64,
    /// The growth of the used swap in MB.
    pub swap_growth_mb: f64,
    /// The mean share of the CPU time spent waiting for the disk, in percent.
    pub disk_wait_percent: f64,
    /// For a suspected leak: the share of the steps between process samples in which `rss` rises.
    pub leak_rising_steps_percent: f64,
    /// For a suspected leak: the growth in MB.
    pub leak_growth_mb: f64,
    /// For a suspected leak: the growth in MB per minute.
    pub leak_growth_mb_per_minute: f64,
    /// The CPU load in percent of all cores below which the load of a startup counts as settled.
    pub settled_load_percent: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cpu_load_percent: 80.0,
            cpu_load_seconds: 30.0,
            memory_available_percent: 20.0,
            memory_critical_percent: 5.0,
            swap_growth_mb: 50.0,
            disk_wait_percent: 10.0,
            leak_rising_steps_percent: 80.0,
            leak_growth_mb: 10.0,
            leak_growth_mb_per_minute: 1.0,
            settled_load_percent: 50.0,
        }
    }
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
    /// @satisfies: REQ-CFG-003 -- response "take the report limits from the configuration file" via
    ///     `LimitsSection::check`
    /// @satisfies: REQ-CFG-004 -- response "take the comparison limits from the configuration
    ///     file" via `ComparisonSection::check`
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
    /// as left out. A limit must be a finite number of 0 or more, a percent value of `limits` at
    /// most 100, and the critical memory limit at most the available one. The text names the faulty
    /// key or value and never shows lines of the file.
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
        let limits = settings
            .limits
            .unwrap_or_default()
            .check()
            .map_err(failure)?;
        let comparison = settings
            .comparison
            .unwrap_or_default()
            .check()
            .map_err(failure)?;
        Ok(Self {
            host,
            result_dir,
            limits,
            comparison,
        })
    }
}

/// The configuration file as it is written; a key without a value is `None`, as one left out.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    host: Option<HostSection>,
    result_dir: Option<PathBuf>,
    limits: Option<LimitsSection>,
    comparison: Option<ComparisonSection>,
}

/// The section `limits`. Text, so that the error of a value can name its key.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitsSection {
    cpu_load_percent: Option<String>,
    cpu_load_seconds: Option<String>,
    memory_available_percent: Option<String>,
    memory_critical_percent: Option<String>,
    swap_growth_mb: Option<String>,
    disk_wait_percent: Option<String>,
    leak_rising_steps_percent: Option<String>,
    leak_growth_mb: Option<String>,
    leak_growth_mb_per_minute: Option<String>,
    settled_load_percent: Option<String>,
}

impl LimitsSection {
    /// The limits, with the default for each key left out, or why a value is invalid.
    fn check(self) -> Result<Limits, String> {
        let default = Limits::default();
        let value = |key: &str, text: Option<String>, default: f64| {
            let highest_100 = key.ends_with("_percent");
            number(&format!("limits.{key}"), text, default, highest_100)
        };
        let limits = Limits {
            cpu_load_percent: value(
                "cpu_load_percent",
                self.cpu_load_percent,
                default.cpu_load_percent,
            )?,
            cpu_load_seconds: value(
                "cpu_load_seconds",
                self.cpu_load_seconds,
                default.cpu_load_seconds,
            )?,
            memory_available_percent: value(
                "memory_available_percent",
                self.memory_available_percent,
                default.memory_available_percent,
            )?,
            memory_critical_percent: value(
                "memory_critical_percent",
                self.memory_critical_percent,
                default.memory_critical_percent,
            )?,
            swap_growth_mb: value(
                "swap_growth_mb",
                self.swap_growth_mb,
                default.swap_growth_mb,
            )?,
            disk_wait_percent: value(
                "disk_wait_percent",
                self.disk_wait_percent,
                default.disk_wait_percent,
            )?,
            leak_rising_steps_percent: value(
                "leak_rising_steps_percent",
                self.leak_rising_steps_percent,
                default.leak_rising_steps_percent,
            )?,
            leak_growth_mb: value(
                "leak_growth_mb",
                self.leak_growth_mb,
                default.leak_growth_mb,
            )?,
            leak_growth_mb_per_minute: value(
                "leak_growth_mb_per_minute",
                self.leak_growth_mb_per_minute,
                default.leak_growth_mb_per_minute,
            )?,
            settled_load_percent: value(
                "settled_load_percent",
                self.settled_load_percent,
                default.settled_load_percent,
            )?,
        };
        if limits.memory_critical_percent > limits.memory_available_percent {
            return Err(
                "limits.memory_critical_percent is above limits.memory_available_percent"
                    .to_owned(),
            );
        }
        Ok(limits)
    }
}

/// The section `comparison`, as `limits`.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ComparisonSection {
    available_memory_points: Option<String>,
    cpu_load_points: Option<String>,
    disk_wait_points: Option<String>,
    settling_seconds: Option<String>,
    swap_growth_mb: Option<String>,
    leak_growth_mb: Option<String>,
    program_cpu_points: Option<String>,
    program_memory_mb: Option<String>,
    program_percent: Option<String>,
}

impl ComparisonSection {
    /// The limits, with the default for each key left out, or why a value is invalid.
    fn check(self) -> Result<ComparisonLimits, String> {
        let default = ComparisonLimits::default();
        let value = |key: &str, text: Option<String>, default: f64| {
            number(&format!("comparison.{key}"), text, default, false)
        };
        Ok(ComparisonLimits {
            available_memory_points: value(
                "available_memory_points",
                self.available_memory_points,
                default.available_memory_points,
            )?,
            cpu_load_points: value(
                "cpu_load_points",
                self.cpu_load_points,
                default.cpu_load_points,
            )?,
            disk_wait_points: value(
                "disk_wait_points",
                self.disk_wait_points,
                default.disk_wait_points,
            )?,
            settling_seconds: value(
                "settling_seconds",
                self.settling_seconds,
                default.settling_seconds,
            )?,
            swap_growth_mb: value(
                "swap_growth_mb",
                self.swap_growth_mb,
                default.swap_growth_mb,
            )?,
            leak_growth_mb: value(
                "leak_growth_mb",
                self.leak_growth_mb,
                default.leak_growth_mb,
            )?,
            program_cpu_points: value(
                "program_cpu_points",
                self.program_cpu_points,
                default.program_cpu_points,
            )?,
            program_memory_mb: value(
                "program_memory_mb",
                self.program_memory_mb,
                default.program_memory_mb,
            )?,
            program_percent: value(
                "program_percent",
                self.program_percent,
                default.program_percent,
            )?,
        })
    }
}

/// The value of `key`, a finite number of 0 or more, or `default` for a key left out.
fn number(key: &str, text: Option<String>, default: f64, highest_100: bool) -> Result<f64, String> {
    let Some(text) = text else {
        return Ok(default);
    };
    let number = text
        .parse()
        .ok()
        .filter(|number: &f64| number.is_finite() && *number >= 0.0)
        .ok_or_else(|| format!("{key}: '{text}' is no number of 0 or more"))?;
    if highest_100 && number > 100.0 {
        return Err(format!("{key}: '{text}' is above 100 %"));
    }
    Ok(number)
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
