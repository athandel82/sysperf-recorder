//! Reads and checks the configuration file.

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
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Host {
    /// The machine the program runs on.
    Local,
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
    /// [`ConfigurationError`] when the file cannot be read, is no YAML, lacks `host.connection`,
    /// or holds an unknown key or an unsupported value. The text names the faulty key or value and
    /// never shows lines of the file.
    pub fn load(file: &Path) -> Result<Self, ConfigurationError> {
        let failure = |cause: String| ConfigurationError {
            file: file.to_owned(),
            cause,
        };
        let text = fs::read_to_string(file).map_err(|error| failure(error.to_string()))?;
        // The default text of a YAML error quotes the file, which can hold a password.
        let settings: Settings = serde_saphyr::from_str(&text)
            .map_err(|error| failure(error.without_snippet().to_string()))?;
        Ok(Self {
            host: settings.host.connection,
            result_dir: settings.result_dir,
        })
    }
}

/// The configuration file as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    host: HostSection,
    #[serde(default = "default_result_dir")]
    result_dir: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostSection {
    connection: Host,
}

fn default_result_dir() -> PathBuf {
    PathBuf::from("./result/")
}
