//! Receives the DLT messages of a device with the program `dlt-receive`.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};

use super::{ConnectOptions, ConnectionError, first_line, process};
use crate::configuration::Host;
use crate::interrupt::Interrupt;

/// How often to look whether `dlt-receive` has ended.
const END_POLL: Duration = Duration::from_millis(10);

/// The port of the DLT daemon, on the device and, forwarded by `adb`, on this machine.
const PORT: &str = "tcp:3490";

/// Receives the DLT messages of a device into a file; a test replaces it. Every failure but an
/// interrupt signal is a [`ConnectionError`] that names the device.
pub trait DltReceiver {
    /// Starts to receive into the new file `file`. It need not reach the device yet, see
    /// [`DltReceiver::check`].
    ///
    /// # Errors
    ///
    /// The program, or the port forwarding it needs, cannot be started; an interrupt signal.
    fn start(&mut self, file: &Path) -> Result<(), ConnectionError>;
    /// Connects again if the DLT connection has ended without a message; to be called again and
    /// again while messages are wanted. Does not wait for a DLT connection; for what an ended
    /// `dlt-receive` has said, at most 1 s.
    ///
    /// # Errors
    ///
    /// The DLT connection has ended after a message, or cannot be made again.
    fn check(&mut self) -> Result<(), ConnectionError>;
    /// Ends receiving, also after an interrupt signal; nothing that was started stays behind. After
    /// a failed [`DltReceiver::start`] or [`DltReceiver::check`] it only cleans up.
    ///
    /// # Errors
    ///
    /// No message was received, the DLT connection had ended before, or the end cannot be made
    /// within the time limit of a command.
    fn stop(&mut self) -> Result<(), ConnectionError>;
}

/// The receiver for the device of `host`; of the `options` it needs `dlt_receive`, `command_limit`
/// and `interrupt`, and for an ADB device `adb`. Contacts no device.
///
/// # Errors
///
/// [`ConnectionError::Dlt`] when `dlt-receive` cannot be run; an interrupt signal.
pub fn dlt_receiver(
    host: &Host,
    options: &ConnectOptions,
) -> Result<Box<dyn DltReceiver>, ConnectionError> {
    let receiver = DltReceive {
        program: options.dlt_receive.clone(),
        address: match host {
            Host::Ssh(host) => host.name.clone(),
            Host::Local | Host::Adb(_) => "localhost".to_owned(),
        },
        forward: match host {
            Host::Adb(host) => {
                let mut adb = vec![options.adb.clone().into_os_string()];
                if let Some(serial) = &host.serial {
                    adb.extend(["-s".into(), serial.into()]);
                }
                Some(adb)
            }
            Host::Local | Host::Ssh(_) => None,
        },
        host: host.to_string(),
        limit: options.command_limit,
        interrupt: options.interrupt.clone(),
        forwarded: false,
        running: None,
        file: PathBuf::new(),
        refused: None,
    };
    // Whatever its exit status: only whether it can be run matters.
    process::run(
        Command::new(&receiver.program).arg("-h"),
        receiver.limit,
        &receiver.interrupt,
    )
    .map_err(|error| receiver.failed(format!("dlt-receive: {error}")))?;
    receiver.interrupt.check()?;
    Ok(Box::new(receiver))
}

struct DltReceive {
    program: PathBuf,
    address: String,
    /// `adb` with the choice of the device, for an ADB device.
    forward: Option<Vec<OsString>>,
    host: String,
    limit: Duration,
    interrupt: Interrupt,
    /// Whether this receiver has set up the port forwarding: another one is not its to remove.
    forwarded: bool,
    running: Option<(Child, Receiver<io::Result<Vec<u8>>>)>,
    file: PathBuf,
    /// Why the last try to connect ended without a message.
    refused: Option<String>,
}

impl DltReceive {
    fn failed(&self, cause: String) -> ConnectionError {
        ConnectionError::Dlt {
            host: self.host.clone(),
            cause,
        }
    }

    fn received(&self) -> bool {
        fs::metadata(&self.file).is_ok_and(|file| file.len() > 0)
    }

    fn adb(&self, args: &[&str]) -> Result<(), ConnectionError> {
        let Some((program, choice)) = self.forward.as_deref().and_then(<[_]>::split_first) else {
            return Ok(());
        };
        let mut adb = Command::new(program);
        adb.args(choice).arg("forward").args(args);
        // An arrived interrupt signal must not end it: whether the port is forwarded would be
        // unknown, and the removal would not run.
        let output = process::run(&mut adb, self.limit, &Interrupt::default())
            .map_err(|error| self.failed(format!("adb: {error}")))?;
        match output {
            Some(output) if output.status.success() => Ok(()),
            Some(output) => {
                Err(self.failed(format!("adb forward: {}", first_line(&output.stderr))))
            }
            None => Err(self.failed(
                "adb forward: no answer; if the port stays forwarded, run adb forward --remove \
                 tcp:3490"
                    .to_owned(),
            )),
        }
    }

    fn spawn(&mut self) -> Result<(), ConnectionError> {
        let mut child = Command::new(&self.program)
            .arg(&self.address)
            .arg("-o")
            .arg(&self.file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|error| self.failed(format!("dlt-receive: {error}")))?;
        let stderr = process::read_aside(child.stderr.take());
        self.running = Some((child, stderr));
        Ok(())
    }

    /// Why `dlt-receive` has ended by itself, or `None` while it runs.
    fn ended(&mut self) -> Result<Option<String>, ConnectionError> {
        let Some((child, stderr)) = &mut self.running else {
            return Ok(None);
        };
        let status = match child.try_wait() {
            Ok(None) => return Ok(None),
            Ok(Some(status)) => status,
            Err(error) => return Err(self.failed(error.to_string())),
        };
        let said = stderr.recv_timeout(Duration::from_secs(1));
        let said = said.ok().and_then(Result::ok).unwrap_or_default();
        self.running = None;
        Ok(Some(format!(
            "dlt-receive ended ({status}){}",
            match first_line(&said) {
                line if line.is_empty() => line,
                line => format!(": {line}"),
            }
        )))
    }
}

impl DltReceiver for DltReceive {
    /// @satisfies: REQ-CON-015 -- response "write the DLT messages of the device to the DLT file"
    ///     via `dlt-receive`
    fn start(&mut self, file: &Path) -> Result<(), ConnectionError> {
        file.clone_into(&mut self.file);
        self.adb(&["--no-rebind", PORT, PORT])?;
        self.forwarded = true;
        self.interrupt.check()?;
        self.spawn()
    }

    /// @satisfies: REQ-CON-016 -- trigger "the DLT connection is lost before a DLT message has been
    ///     received", response "connect to the DLT daemon again"
    /// @satisfies: REQ-CON-017 -- trigger "the DLT connection is lost after a DLT message has been
    ///     received", response "fail with an error naming the device and the cause"
    fn check(&mut self) -> Result<(), ConnectionError> {
        let Some(cause) = self.ended()? else {
            return Ok(());
        };
        if self.received() {
            return Err(self.failed(cause));
        }
        self.refused = Some(cause);
        self.spawn()
    }

    /// @satisfies: REQ-CON-015 -- precondition "a recording with DLT messages runs" via SIGTERM
    /// @satisfies: REQ-CON-018 -- trigger "no DLT message has been received when the recording
    ///     ends", response "fail with an error naming the device"
    fn stop(&mut self) -> Result<(), ConnectionError> {
        let started = self.running.is_some();
        let mut result = self.ended().and_then(|ended| match ended {
            Some(cause) if self.received() => Err(self.failed(cause)),
            Some(cause) => {
                self.refused = Some(cause);
                Ok(())
            }
            None => Ok(()),
        });
        if let Some((mut child, _)) = self.running.take() {
            // Fails only when the program has ended meanwhile.
            let _ = kill_process_group(Pid::from_child(&child), Signal::TERM);
            let start = Instant::now();
            while !matches!(child.try_wait(), Ok(Some(_))) {
                if start.elapsed() >= self.limit {
                    process::end(child);
                    result = Err(self.failed("dlt-receive did not end".to_owned()));
                    break;
                }
                thread::sleep(END_POLL);
            }
        }
        if started && result.is_ok() && !self.received() {
            let cause = self
                .refused
                .take()
                .map_or(String::new(), |cause| format!("; {cause}"));
            result = Err(self.failed(format!("no message received{cause}")));
        }
        if self.forwarded {
            self.forwarded = false;
            result = result.and(self.adb(&["--remove", PORT]));
        }
        result
    }
}
