//! Runs a program of this machine with a time limit; an interrupt signal ends it early.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};

use crate::interrupt::{Interrupt, POLL};

/// How often to look whether a command that has closed its output has exited.
const EXIT_POLL: Duration = Duration::from_millis(1);

/// Starts `command` without input and returns its exit status and output, or `None` when it has not
/// closed its output and exited within `limit` or before an interrupt signal arrived; it is then
/// ended with all it started.
pub(super) fn run(
    command: &mut Command,
    limit: Duration,
    interrupt: &Interrupt,
) -> io::Result<Option<Output>> {
    // A process group of its own: all that the command starts can be ended with it, and the
    // program is not in it.
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let output = finish(&mut child, limit, interrupt)?;
    if output.is_none() {
        end(child);
    }
    Ok(output)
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
pub(super) fn read_aside(
    pipe: Option<impl Read + Send + 'static>,
) -> Receiver<io::Result<Vec<u8>>> {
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
pub(super) fn end(mut child: Child) {
    // Fails only when the group has ended meanwhile or may not be signalled; neither can be helped.
    let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
    thread::spawn(move || child.wait());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The command ends by itself, so that a limit that does not hold fails the test; the tests
    /// with commands that never end would not come to an end then.
    #[test]
    fn a_command_over_the_limit_gives_no_output() {
        let mut command = Command::new("sleep");
        command.arg("5");

        let output = run(
            &mut command,
            Duration::from_millis(100),
            &Interrupt::default(),
        );

        assert!(matches!(output, Ok(None)), "{output:?}");
    }
}
