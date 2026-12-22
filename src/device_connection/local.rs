//! Runs commands on the machine the program runs on.

use std::process::{Command, Stdio};

use super::{ConnectionError, DeviceConnection, first_line};

/// The machine the program runs on.
pub(super) struct LocalConnection;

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
            return Err(ConnectionError::CommandFailed {
                host: THIS_MACHINE.to_owned(),
                status: output.status.to_string(),
                message: first_line(&output.stderr),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}
