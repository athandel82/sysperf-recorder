//! Runs commands on an ADB device through the `adb` program.
//!
//! The device's shell reports the exit status at the end of the output: devices before Android 7
//! make `adb shell` exit with 0 always, and a lost device must not look like a complete answer.

use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;

use super::{ConnectOptions, ConnectionError, DeviceConnection, process};
use crate::configuration::{AdbHost, Host};
use crate::interrupt::Interrupt;

/// Starts the line with which the device's shell ends an answer.
const END: &str = "=== exit ";

/// The shells of a device and the programs the device commands run, which start their messages
/// with their name.
const PROGRAMS: [&str; 14] = [
    "sh", "-sh", "ash", "bash", "dash", "mksh", "busybox", "cat", "grep", "reboot", "sync", "tee",
    "dd", "top",
];

/// Stands for an output that is not shown.
const NOT_SHOWN: &str = "no message on standard error, and the output is not shown";

/// An ADB device.
pub(super) struct AdbConnection {
    program: PathBuf,
    serial: Option<String>,
    /// The device as messages name it.
    host: String,
    /// Whether a lost device is looked for again.
    reconnect: bool,
    connect_limit: Duration,
    command_limit: Duration,
    interrupt: Interrupt,
}

impl AdbConnection {
    /// Runs a first command within `connect_limit`, so that a device that cannot be used is noticed
    /// before anything is recorded.
    pub(super) fn open(host: &AdbHost, options: &ConnectOptions) -> Result<Self, ConnectionError> {
        let connection = Self {
            program: options.adb.clone(),
            serial: host.serial.clone(),
            host: Host::Adb(host.clone()).to_string(),
            reconnect: host.reconnect,
            connect_limit: options.connect_limit,
            command_limit: options.command_limit,
            interrupt: options.interrupt.clone(),
        };
        connection.look_for_device()?;
        Ok(connection)
    }

    fn look_for_device(&self) -> Result<(), ConnectionError> {
        self.run("true", self.connect_limit).map(|_| ())
    }

    /// Runs a device command within `limit` and returns its standard output.
    ///
    /// @satisfies: REQ-CON-011 -- precondition "the connection type is adb", response "run device
    ///     commands on the configured ADB device" via `adb -s <serial> shell`
    fn run(&self, command: &str, limit: Duration) -> Result<String, ConnectionError> {
        self.interrupt.check()?;
        let mut adb = Command::new(&self.program);
        if let Some(serial) = &self.serial {
            adb.arg("-s").arg(serial);
        }
        // A subshell: a command may use `exit`.
        adb.arg("shell")
            .arg(format!("(\n{command}\n)\necho \"{END}$?\""));
        let output = process::run(&mut adb, limit, &self.interrupt).map_err(|error| {
            ConnectionError::Start {
                host: self.host.clone(),
                cause: format!("adb: {error}"),
            }
        })?;
        let Some(output) = output else {
            self.interrupt.check()?;
            return Err(ConnectionError::TimeLimit {
                host: self.host.clone(),
                limit,
            });
        };
        answer(&self.host, &output, &self.interrupt)
    }
}

impl DeviceConnection for AdbConnection {
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        self.run(command, self.command_limit)
    }

    /// `adb` keeps no connection, so this only finds out whether the device answers again.
    ///
    /// @satisfies: REQ-REC-031 -- trigger "reconnecting is switched off"
    fn reconnect(&mut self) -> Result<bool, ConnectionError> {
        if !self.reconnect {
            return Ok(false);
        }
        self.look_for_device()?;
        Ok(true)
    }
}

/// The output of the device command that `adb` answered with `output`, or why it failed. Only the
/// end line of the device's shell tells that the answer is complete and how the command ended.
///
/// @satisfies: REQ-CON-012 -- trigger "a device command does not end with exit status 0 and complete
///     output on the ADB device", response "fail with an error naming the device and the cause"
fn answer(host: &str, output: &Output, interrupt: &Interrupt) -> Result<String, ConnectionError> {
    // Old devices run the command in a terminal, which ends lines with `\r\n`.
    let text = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    let ended = end_line(&text);
    if let Some((answer, 0)) = ended {
        return Ok(answer.to_owned());
    }
    // The signal may have ended `adb` before it left the program's process group.
    interrupt.check()?;
    let host = host.to_owned();
    let said = said(&output.stderr);
    Err(match ended {
        Some((answer, status)) => ConnectionError::CommandFailed {
            host,
            status: format!("exit status: {status}"),
            // A terminal mixes standard error into the answer. The rest of it is data of the
            // device, which can hold passwords.
            message: said.unwrap_or_else(|| {
                let last = answer.lines().rfind(|line| !line.is_empty());
                last.filter(|line| is_message(line))
                    .unwrap_or(NOT_SHOWN)
                    .to_owned()
            }),
        },
        None if !output.status.success() => ConnectionError::Unreachable {
            host,
            cause: said.unwrap_or_else(|| format!("adb ended with {}", output.status)),
        },
        None => ConnectionError::NoExitStatus { host },
    })
}

/// Whether `line` is a message of a shell or a program, such as `/system/bin/sh: top: not found`.
/// A row of `top` or of a file starts differently, even when it names such a program.
fn is_message(line: &str) -> bool {
    line.split_once(": ").is_some_and(|(name, _)| {
        let program = name.rsplit('/').next().unwrap_or_default();
        !name.contains(char::is_whitespace) && PROGRAMS.contains(&program)
    })
}

/// The answer before its end line, and the exit status that the line reports.
fn end_line(text: &str) -> Option<(&str, u32)> {
    let (answer, status) = text.strip_suffix('\n')?.rsplit_once(END)?;
    Some((answer, status.parse().ok()?))
}

/// The first line of the standard error of `adb` that tells something: it reports the start of its
/// server, in lines that begin with `* `, before the real cause.
fn said(stderr: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stderr);
    let mut lines = text.lines();
    let line = lines.find(|line| !line.is_empty() && !line.starts_with("* "));
    line.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    use super::*;

    const HOST: &str = "adb device";

    /// What `adb` gives when it exits with `code`.
    fn output(code: i32, stdout: &str, stderr: &str) -> Output {
        Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    fn failed(status: u32, message: &str) -> ConnectionError {
        ConnectionError::CommandFailed {
            host: HOST.to_owned(),
            status: format!("exit status: {status}"),
            message: message.to_owned(),
        }
    }

    fn unreachable(cause: &str) -> ConnectionError {
        ConnectionError::Unreachable {
            host: HOST.to_owned(),
            cause: cause.to_owned(),
        }
    }

    #[test]
    fn an_answer_is_read_by_its_end_line_the_exit_status_of_adb_and_what_it_says() {
        let daemon = "* daemon not running; starting now\n\n* daemon started successfully\n";
        let no_end = || ConnectionError::NoExitStatus {
            host: HOST.to_owned(),
        };
        let cases = [
            (output(0, "a\n=== exit 0\n", ""), Ok("a\n")),
            (output(1, "a=== exit 0\n", "error: closed\n"), Ok("a")),
            (output(0, "=== exit 0\n", ""), Ok("")),
            (output(0, "a\r\nb\r\n=== exit 0\r\n", ""), Ok("a\nb\n")),
            (
                output(0, "a\n=== exit 3\n", "grep: broken\nmore\n"),
                Err(failed(3, "grep: broken")),
            ),
            (
                output(0, "=== exit 3\n", &format!("{daemon}grep: broken\n")),
                Err(failed(3, "grep: broken")),
            ),
            (
                output(0, "x\r\nsh: top: not found\r\n\r\n=== exit 127\r\n", ""),
                Err(failed(127, "sh: top: not found")),
            ),
            (output(0, "=== exit 1\n", ""), Err(failed(1, NOT_SHOWN))),
            (
                output(0, "/system/bin/sh: top: not found\n=== exit 1\n", ""),
                Err(failed(1, "/system/bin/sh: top: not found")),
            ),
            (
                output(0, "-sh: reboot: not found\n=== exit 1\n", ""),
                Err(failed(1, "-sh: reboot: not found")),
            ),
            (
                output(0, "top: Permission denied\n=== exit 1\n", ""),
                Err(failed(1, "top: Permission denied")),
            ),
            (
                output(0, "  7 root /opt/app --password=secret\n=== exit 1\n", ""),
                Err(failed(1, NOT_SHOWN)),
            ),
            (
                output(
                    0,
                    "top: broken\n  7 root /opt/app --password=secret\n=== exit 1\n",
                    "",
                ),
                Err(failed(1, NOT_SHOWN)),
            ),
            (
                output(0, "  7 root /opt/sh: --password=secret\n=== exit 1\n", ""),
                Err(failed(1, NOT_SHOWN)),
            ),
            (
                output(0, "password: secret\n=== exit 1\n", ""),
                Err(failed(1, NOT_SHOWN)),
            ),
            (
                output(1, "a\n", &format!("{daemon}error: closed\n")),
                Err(unreachable("error: closed")),
            ),
            (
                output(1, "", ""),
                Err(unreachable("adb ended with exit status: 1")),
            ),
            (
                output(1, "", daemon),
                Err(unreachable("adb ended with exit status: 1")),
            ),
            (output(0, "a\n", "error: closed\n"), Err(no_end())),
            (output(0, "=== exit 0\nb\n", ""), Err(no_end())),
            (output(0, "a\n=== exit 0", ""), Err(no_end())),
            (output(0, "a\n=== exit \n", ""), Err(no_end())),
        ];
        for (output, expected) in cases {
            let result = answer(HOST, &output, &Interrupt::default());

            assert_eq!(result, expected.map(str::to_owned), "{output:?}");
        }
    }

    #[test]
    fn after_an_interrupt_only_a_complete_answer_with_status_0_counts() {
        let interrupt = Interrupt::default();
        interrupt.trigger();

        let complete = answer(HOST, &output(1, "a\n=== exit 0\n", ""), &interrupt);
        assert_eq!(complete, Ok("a\n".to_owned()));
        for failure in [
            output(0, "=== exit 3\n", ""),
            output(1, "", "error: closed\n"),
            output(0, "a\n", ""),
        ] {
            let result = answer(HOST, &failure, &interrupt);

            assert!(
                matches!(result, Err(ConnectionError::Interrupted(_))),
                "{result:?}"
            );
        }
    }
}
