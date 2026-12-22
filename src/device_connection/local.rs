//! Runs commands on the machine the program runs on.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};

use super::{ConnectionError, DeviceConnection, first_line};
use crate::configuration::Host;
use crate::interrupt::{Interrupt, POLL};

/// How often to look whether a command that has closed its output has exited.
const EXIT_POLL: Duration = Duration::from_millis(1);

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
    ///     `finish`
    /// @satisfies: REQ-CON-010 -- trigger "an interrupt signal arrives", response "end the device
    ///     command that is running on the machine the program runs on" via `end`
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        self.interrupt.check()?;
        let cannot_run = |error: io::Error| ConnectionError::Start {
            host: Host::Local.to_string(),
            cause: error.to_string(),
        };
        // A process group of its own: all that the command starts can be ended with it, and the
        // program is not in it.
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(cannot_run)?;
        let Some(output) =
            finish(&mut child, self.command_limit, &self.interrupt).map_err(cannot_run)?
        else {
            end(child);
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

/// The exit status and output of `child`, or `None` when it has not closed its output and exited
/// within `limit` or before an interrupt signal arrived. It is only reaped when it has, so until
/// then its ID stays its own.
fn finish(child: &mut Child, limit: Duration, interrupt: &Interrupt) -> io::Result<Option<Output>> {
    let start = Instant::now();
    let left = || limit.saturating_sub(start.elapsed());
    let stdout = read_aside(child.stdout.take());
    let stderr = read_aside(child.stderr.take());
    let receive = |pipe: Receiver<io::Result<Vec<u8>>>| {
        loop {
            match pipe.recv_timeout(left().min(POLL)) {
                Ok(read) => return Some(read),
                Err(_) if left().is_zero() || interrupt.check().is_err() => return None,
                Err(_) => {}
            }
        }
    };
    let (Some(stdout), Some(stderr)) = (receive(stdout), receive(stderr)) else {
        return Ok(None);
    };
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(Output {
                status,
                stdout: stdout?,
                stderr: stderr?,
            }));
        }
        if left().is_zero() || interrupt.check().is_err() {
            return Ok(None);
        }
        thread::sleep(EXIT_POLL);
    }
}

/// Reads `pipe` to its end on a thread of its own, so that waiting for it can be given up.
fn read_aside(pipe: Option<impl Read + Send + 'static>) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = pipe.map_or(Ok(0), |mut pipe| pipe.read_to_end(&mut bytes));
        // Nobody listens any more once the time limit has passed.
        let _ = sender.send(read.map(|_| bytes));
    });
    receiver
}

/// Kills the process group that `child` leads. A process in uninterruptible sleep does not end, so
/// the child is reaped on a thread of its own.
fn end(mut child: Child) {
    // Fails only when the group has ended meanwhile or may not be signalled; neither can be helped.
    let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
    thread::spawn(move || child.wait());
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
