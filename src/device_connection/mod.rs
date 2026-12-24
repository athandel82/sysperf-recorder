//! Runs commands on the device.

mod adb;
mod dlt;
mod host_key;
mod local;
mod process;
mod restart;
mod ssh;

use std::path::PathBuf;
use std::time::Duration;

use crate::configuration::Host;
use crate::interrupt::{Interrupt, Interrupted};
use crate::proc_data::ProcDataError;
pub use dlt::{DltReceiver, dlt_receiver};
pub(crate) use restart::has_restarted;
pub use restart::restart;

/// The one seam to the device.
pub trait DeviceConnection {
    /// Runs a shell command and returns its standard output; an exit status other than 0 is an
    /// error.
    ///
    /// # Errors
    ///
    /// [`ConnectionError`] when the command cannot be started or does not exit with status 0.
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError>;

    /// Makes a lost connection anew, in one attempt. `false`: that is switched off, or there is
    /// none that could be lost, as on this machine.
    ///
    /// # Errors
    ///
    /// [`ConnectionError`] when the device cannot be reached; the lost connection stays then.
    fn reconnect(&mut self) -> Result<bool, ConnectionError> {
        Ok(false)
    }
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
        /// What it said: the first line of its standard error. Over ADB, the first that is not
        /// empty and does not start with `* `; without such a line the last line of its output if
        /// that is a message of a shell or a program, else that the output is not shown.
        message: String,
    },
    /// The name lookup, the TCP connection or the SSH handshake failed, or `adb` could not run a
    /// command on the device.
    #[error("{host}: cannot connect: {cause}")]
    Unreachable {
        /// The device.
        host: String,
        /// What failed.
        cause: String,
    },
    /// `known_hosts` records no key for the host, and new keys are not accepted.
    #[error(
        "{host}: unknown host key {fingerprint}; if it is the device's, set \
         host.accept_new_host_key: true to record it"
    )]
    UnknownHostKey {
        /// The device.
        host: String,
        /// SHA-256 fingerprint of the key the host offered.
        fingerprint: String,
    },
    /// `known_hosts` records only other keys for the host.
    #[error(
        "{host}: the host key is not the one recorded in {}; another machine may pose as the device",
        file.display()
    )]
    ChangedHostKey {
        /// The device.
        host: String,
        /// The `known_hosts` file.
        file: PathBuf,
    },
    /// `known_hosts` cannot be read, understood or written.
    #[error("{}: {cause}", file.display())]
    KnownHosts {
        /// The `known_hosts` file.
        file: PathBuf,
        /// What is wrong with it.
        cause: String,
    },
    /// The host accepted neither the password nor a key file.
    #[error(
        "{host}: login refused for user '{username}'{}",
        skipped_note(skipped_keys)
    )]
    LoginRefused {
        /// The device.
        host: String,
        /// The configured user.
        username: String,
        /// Key files that could not be loaded.
        skipped_keys: Vec<PathBuf>,
    },
    /// A command, or connecting to the host, did not end in time.
    #[error("{host}: no answer within {limit:?}")]
    TimeLimit {
        /// The device.
        host: String,
        /// The time allowed.
        limit: Duration,
    },
    /// An established connection ended.
    #[error("{host}: connection lost")]
    Lost {
        /// The device.
        host: String,
    },
    /// The host is connected but refuses to run a command.
    #[error("{host}: command refused: {cause}")]
    CommandRefused {
        /// The device.
        host: String,
        /// What was refused.
        cause: String,
    },
    /// An interrupt signal arrived.
    #[error(transparent)]
    Interrupted(#[from] Interrupted),
    /// The command ended, but not by itself; its output may be cut off.
    #[error("{host}: command ended without an exit status")]
    NoExitStatus {
        /// The device.
        host: String,
    },
    /// The device does not answer as restarted in time.
    #[error("the device has not restarted within {limit:?}: {cause}")]
    NotRestarted {
        /// The time allowed.
        limit: Duration,
        /// What the last attempt found, or why the device refused to restart.
        cause: String,
    },
    /// The DLT messages cannot be received.
    #[error("{host}: no DLT recording: {cause}")]
    Dlt {
        /// The device.
        host: String,
        /// Why.
        cause: String,
    },
    /// The answer to the question for the uptime is none.
    #[error("unexpected uptime of the device: {0}")]
    Uptime(#[from] ProcDataError),
}

impl ConnectionError {
    /// Whether this is what a connection that ends does to a device command. A cut network shows
    /// as a time limit that passed.
    pub(crate) fn is_loss(&self) -> bool {
        matches!(
            self,
            Self::Lost { .. }
                | Self::Unreachable { .. }
                | Self::NoExitStatus { .. }
                | Self::TimeLimit { .. }
        )
    }

    /// Whether waiting for the device cannot heal this. A refused login is not among them: a
    /// device that is starting refuses logins.
    pub(crate) fn is_final(&self) -> bool {
        matches!(
            self,
            Self::Interrupted(_)
                | Self::ChangedHostKey { .. }
                | Self::UnknownHostKey { .. }
                | Self::KnownHosts { .. }
        )
    }
}

fn skipped_note(keys: &[PathBuf]) -> String {
    if keys.is_empty() {
        return String::new();
    }
    let keys: Vec<String> = keys.iter().map(|key| key.display().to_string()).collect();
    format!("; encrypted or unreadable: {}", keys.join(", "))
}

/// Where the user's SSH files and the `adb` program are and how long to wait for a device.
#[derive(Debug, Clone)]
pub struct ConnectOptions {
    /// Directory of `known_hosts` and the key files; `None`: no recorded keys and no key files.
    pub ssh_dir: Option<PathBuf>,
    /// Time allowed for connecting and logging in.
    pub connect_limit: Duration,
    /// Time allowed for one device command.
    pub command_limit: Duration,
    /// Ends connecting and a running command early.
    pub interrupt: Interrupt,
    /// The `adb` program, searched in `PATH` when it is a bare name.
    pub adb: PathBuf,
    /// The `dlt-receive` program, found like `adb`.
    pub dlt_receive: PathBuf,
}

impl Default for ConnectOptions {
    /// `~/.ssh`, 20 seconds, 30 seconds and `adb`.
    fn default() -> Self {
        Self {
            ssh_dir: std::env::home_dir().map(|home| home.join(".ssh")),
            connect_limit: Duration::from_secs(20),
            command_limit: Duration::from_secs(30),
            interrupt: Interrupt::default(),
            adb: PathBuf::from("adb"),
            dlt_receive: PathBuf::from("dlt-receive"),
        }
    }
}

/// Connects to the device of `host`; of the `options`, the local connection needs only
/// `command_limit` and `interrupt`, and an ADB device also `connect_limit` and `adb`.
///
/// # Errors
///
/// [`ConnectionError`] when an SSH host cannot be reached in time, its key is not trusted or it
/// refuses the login, or when an ADB device does not run a first command in time.
pub fn connect(
    host: &Host,
    options: &ConnectOptions,
) -> Result<Box<dyn DeviceConnection>, ConnectionError> {
    Ok(match host {
        Host::Local => Box::new(local::LocalConnection {
            command_limit: options.command_limit,
            interrupt: options.interrupt.clone(),
        }),
        Host::Ssh(host) => Box::new(ssh::SshConnection::open(host, options)?),
        Host::Adb(host) => Box::new(adb::AdbConnection::open(host, options)?),
    })
}

/// The first line of a command's standard error.
fn first_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    text.lines().next().unwrap_or_default().to_owned()
}
