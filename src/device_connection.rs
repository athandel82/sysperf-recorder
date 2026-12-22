//! Runs commands on the device.

use std::process::{Command, Stdio};

use crate::configuration::Host;

/// The one seam to the device.
pub trait DeviceConnection {
    /// Runs a shell command and returns its standard output; an exit status other than 0 is an
    /// error.
    ///
    /// # Errors
    ///
    /// [`ConnectionError`] when the command cannot be started or does not exit with status 0.
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError>;
}

/// The device cannot be reached or a command on it failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectionError {
    /// The command could not be started.
    #[error("{host}: cannot run a command: {cause}")]
    Start {
        /// The device.
        host: String,
        /// Why it could not be started.
        cause: String,
    },
    /// The command ran and did not succeed.
    #[error("{host}: command failed ({status}): {message}")]
    CommandFailed {
        /// The device.
        host: String,
        /// How the command ended.
        status: String,
        /// First line of its standard error.
        message: String,
    },
}

/// Connects to the device of `host`.
///
/// # Errors
///
/// None for the local connection, the only one so far.
pub fn connect(host: &Host) -> Result<Box<dyn DeviceConnection>, ConnectionError> {
    match host {
        Host::Local => Ok(Box::new(LocalConnection)),
    }
}

/// Runs commands on the machine the program runs on.
struct LocalConnection;

/// The `host` of errors of the local connection.
const THIS_MACHINE: &str = "this machine";

impl DeviceConnection for LocalConnection {
    /// @satisfies: REQ-CON-001 -- response "run device commands on the machine the program runs on"
    ///     via `sh -c`
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        let output = Command::new("sh")
            .arg("-c")
            .arg(command)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| ConnectionError::Start {
                host: THIS_MACHINE.to_owned(),
                cause: error.to_string(),
            })?;
        if !output.status.success() {
            let text = String::from_utf8_lossy(&output.stderr);
            return Err(ConnectionError::CommandFailed {
                host: THIS_MACHINE.to_owned(),
                status: output.status.to_string(),
                message: text.lines().next().unwrap_or_default().to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}
