//! Runs commands on the machine the program runs on.

use std::io;
use std::process::{Command, Output};
use std::time::Duration;

use super::{ConnectionError, DeviceConnection, first_line, process};
use crate::configuration::Host;
use crate::interrupt::Interrupt;

/// The machine the program runs on.
pub(super) struct LocalConnection {
    /// Time allowed for one command.
    pub(super) command_limit: Duration,
    pub(super) interrupt: Interrupt,
}

impl DeviceConnection for LocalConnection {
    /// @satisfies: REQ-CON-001 -- response "run device commands on the machine the program runs on"
    ///     via `sh -c`
    /// @satisfies: REQ-CON-009 -- trigger "a device command on the machine the program runs on does
    ///     not end in time", response "fail with an error naming the machine and the time limit" via
    ///     `process::run`
    /// @satisfies: REQ-CON-010 -- trigger "an interrupt signal arrives", response "end the device
    ///     command that is running on the machine the program runs on" via `process::run`
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        self.interrupt.check()?;
        let cannot_run = |error: io::Error| ConnectionError::Start {
            host: Host::Local.to_string(),
            cause: error.to_string(),
        };
        let mut shell = Command::new("sh");
        shell.arg("-c").arg(command);
        let Some(output) =
            process::run(&mut shell, self.command_limit, &self.interrupt).map_err(cannot_run)?
        else {
            self.interrupt.check()?;
            return Err(ConnectionError::TimeLimit {
                host: Host::Local.to_string(),
                limit: self.command_limit,
            });
        };
        answer(&output, &self.interrupt)
    }
}

/// The output of a command that has ended, or why it failed.
fn answer(output: &Output, interrupt: &Interrupt) -> Result<String, ConnectionError> {
    if !output.status.success() {
        // The signal may have ended the command before it left the program's process group.
        interrupt.check()?;
        return Err(ConnectionError::CommandFailed {
            host: Host::Local.to_string(),
            status: output.status.to_string(),
            message: first_line(&output.stderr),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    use super::*;

    #[test]
    fn a_failed_command_after_an_interrupt_is_an_interrupt() {
        // Wait status of `exit 1`.
        let output = Output {
            status: ExitStatus::from_raw(1 << 8),
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        let interrupt = Interrupt::default();
        interrupt.trigger();

        let result = answer(&output, &interrupt);

        assert!(
            matches!(result, Err(ConnectionError::Interrupted(_))),
            "{result:?}"
        );
    }
}
