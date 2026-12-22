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

/// How often to look whether a command that has closed its output has exited.
const EXIT_POLL: Duration = Duration::from_millis(1);

/// The machine the program runs on.
pub(super) struct LocalConnection {
    /// Time allowed for one command.
    pub(super) command_limit: Duration,
}

impl DeviceConnection for LocalConnection {
    /// @satisfies: REQ-CON-001 -- response "run device commands on the machine the program runs on"
    ///     via `sh -c`
    /// @satisfies: REQ-CON-009 -- trigger "a device command on the machine the program runs on does
    ///     not end in time", response "fail with an error naming the machine and the time limit" via
    ///     `finish`
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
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
        let Some(output) = finish(&mut child, self.command_limit).map_err(cannot_run)? else {
            end(child);
            return Err(ConnectionError::TimeLimit {
                host: Host::Local.to_string(),
                limit: self.command_limit,
            });
        };
        if !output.status.success() {
            return Err(ConnectionError::CommandFailed {
                host: Host::Local.to_string(),
                status: output.status.to_string(),
                message: first_line(&output.stderr),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// The exit status and output of `child`, or `None` when it has not closed its output and exited
/// within `limit`. It is only reaped when it has, so until then its ID stays its own.
fn finish(child: &mut Child, limit: Duration) -> io::Result<Option<Output>> {
    let start = Instant::now();
    let left = || limit.saturating_sub(start.elapsed());
    let stdout = read_aside(child.stdout.take());
    let stderr = read_aside(child.stderr.take());
    let (Ok(stdout), Ok(stderr)) = (stdout.recv_timeout(left()), stderr.recv_timeout(left()))
    else {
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
        if left().is_zero() {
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
