//! Runs commands on a device over SSH: session, login, time limits. The async runtime stays in
//! here.

use std::borrow::Cow;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use russh::client::{self, AuthResult, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh::{ChannelMsg, Preferred};
use tokio::runtime::{Builder, Runtime};
use tokio::time::timeout;

use super::host_key::{self, Decision, KnownHosts};
use super::{ConnectOptions, ConnectionError, DeviceConnection, first_line};
use crate::configuration::SshHost;
use crate::interrupt::{Interrupt, Interrupted, POLL};

/// Keeps a connection open between two samples and notices a dead one.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);

/// The key files tried, in this order.
const KEY_FILES: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];

/// The number of standard error in extended channel data (RFC 4254, section 5.2).
const STDERR: u32 = 1;

/// A logged-in session with an SSH host.
pub(super) struct SshConnection {
    host: SshHost,
    options: ConnectOptions,
    session: Session,
    runtime: Background,
}

impl SshConnection {
    /// Connects, checks the host key and logs in, all within `connect_limit`.
    pub(super) fn open(host: &SshHost, options: &ConnectOptions) -> Result<Self, ConnectionError> {
        let address = host.address();
        let runtime = Background::start(options.interrupt.clone()).map_err(|error| {
            ConnectionError::Unreachable {
                host: address.clone(),
                cause: error.to_string(),
            }
        })?;
        let ssh_dir = options.ssh_dir.as_deref();
        let limit = options.connect_limit;
        let session = runtime
            .run(limit, async {
                let mut session = Session::start(host, address.clone(), ssh_dir).await?;
                session.log_in(host, ssh_dir).await?;
                Ok(session)
            })?
            .unwrap_or(Err(ConnectionError::TimeLimit {
                host: address,
                limit,
            }))?;
        Ok(Self {
            host: host.clone(),
            options: options.clone(),
            session,
            runtime,
        })
    }
}

impl DeviceConnection for SshConnection {
    /// @satisfies: REQ-CON-002 -- response "run device commands on the configured host" via
    ///     `Session::run`
    /// @satisfies: REQ-CON-008 -- trigger "a device command does not end with exit status 0 and
    ///     complete output on the SSH host", response "fail with an error naming the host and the
    ///     cause" via `Session::run`
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        let limit = self.options.command_limit;
        self.runtime
            .run(limit, self.session.run(command))?
            .unwrap_or_else(|| {
                Err(ConnectionError::TimeLimit {
                    host: self.session.address.clone(),
                    limit,
                })
            })
    }

    /// Logs in again. The old session is closed only once there is a new one.
    ///
    /// @satisfies: REQ-REC-031 -- trigger "reconnecting is switched off"
    fn reconnect(&mut self) -> Result<bool, ConnectionError> {
        if !self.host.reconnect {
            return Ok(false);
        }
        *self = Self::open(&self.host, &self.options)?;
        Ok(true)
    }
}

/// The async runtime of one connection. It has its own thread, so that keepalives are answered
/// between two commands too.
struct Background {
    runtime: Option<Runtime>,
    interrupt: Interrupt,
}

impl Background {
    fn start(interrupt: Interrupt) -> std::io::Result<Self> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        Ok(Self {
            runtime: Some(runtime),
            interrupt,
        })
    }

    /// The result of `work`, or `None` when it takes longer than `limit`.
    ///
    /// # Errors
    ///
    /// [`Interrupted`] as soon as an interrupt signal has arrived.
    fn run<T>(
        &self,
        limit: Duration,
        work: impl Future<Output = T>,
    ) -> Result<Option<T>, Interrupted> {
        let Some(runtime) = &self.runtime else {
            return Ok(None);
        };
        let start = Instant::now();
        runtime.block_on(async {
            let mut work = pin!(work);
            loop {
                self.interrupt.check()?;
                let left = limit.saturating_sub(start.elapsed());
                if let Ok(result) = timeout(left.min(POLL), &mut work).await {
                    return Ok(Some(result));
                }
                if left.is_zero() {
                    return Ok(None);
                }
            }
        })
    }
}

impl Drop for Background {
    /// Does not wait: dropping a runtime waits for a name lookup that hangs.
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// The settings of a session with a host for which `recorded` keys are known.
fn client_config(recorded: &[PublicKey]) -> client::Config {
    client::Config {
        preferred: Preferred {
            key: Cow::Owned(host_key::algorithms(recorded)),
            ..Preferred::DEFAULT
        },
        keepalive_interval: Some(KEEPALIVE_INTERVAL),
        nodelay: true,
        ..client::Config::default()
    }
}

/// A session with a host whose key is trusted.
struct Session {
    handle: Handle<HostKeyCheck>,
    address: String,
}

impl Session {
    async fn start(
        host: &SshHost,
        address: String,
        ssh_dir: Option<&Path>,
    ) -> Result<Self, ConnectionError> {
        let known_hosts = ssh_dir.map(|dir| KnownHosts::new(dir, &host.name, host.port));
        let accept_new = host.accept_new_host_key;
        let recorded = match &known_hosts {
            Some(known_hosts) => known_hosts.recorded(accept_new)?,
            None => Vec::new(),
        };
        let config = client_config(&recorded);
        let check = HostKeyCheck {
            address: address.clone(),
            known_hosts,
            recorded,
            accept_new,
        };
        let target = (host.name.as_str(), host.port);
        match client::connect(Arc::new(config), target, check).await {
            Ok(handle) => Ok(Self { handle, address }),
            Err(SessionError::Refused(error)) => Err(error),
            Err(SessionError::Protocol(error)) => Err(ConnectionError::Unreachable {
                host: address,
                cause: error.to_string(),
            }),
        }
    }

    /// Logs in with the password, else with a key file.
    ///
    /// @satisfies: REQ-CON-003 -- trigger "a password is configured", response "log in to the SSH
    ///     host with the configured user name and password" via `authenticate_password`
    async fn log_in(
        &mut self,
        host: &SshHost,
        ssh_dir: Option<&Path>,
    ) -> Result<(), ConnectionError> {
        // An empty one too, as configured; the server decides whether it accepts that.
        if let Some(password) = &host.password {
            let answer = self
                .handle
                .authenticate_password(&host.username, password.expose())
                .await;
            if self.accepted(answer)? {
                return Ok(());
            }
        }
        self.log_in_with_key(&host.username, ssh_dir).await
    }

    /// Tries the user's key files one after the other; one that is missing is no problem.
    ///
    /// @satisfies: REQ-CON-004 -- response "log in with the user's SSH key files" via
    ///     `authenticate_publickey`
    async fn log_in_with_key(
        &mut self,
        username: &str,
        ssh_dir: Option<&Path>,
    ) -> Result<(), ConnectionError> {
        let mut skipped_keys = Vec::new();
        let files = ssh_dir.map(|dir| KEY_FILES.map(|name| dir.join(name)));
        for file in files.into_iter().flatten() {
            let key = match russh::keys::load_secret_key(&file, None) {
                Ok(key) => key,
                Err(russh::keys::Error::IO(error)) if error.kind() == ErrorKind::NotFound => {
                    continue;
                }
                Err(_) => {
                    skipped_keys.push(file);
                    continue;
                }
            };
            let hash = if key.algorithm().is_rsa() {
                let best = self.handle.best_supported_rsa_hash().await;
                best.map_err(|_| self.lost())?.flatten()
            } else {
                None
            };
            let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
            let answer = self.handle.authenticate_publickey(username, key).await;
            if self.accepted(answer)? {
                return Ok(());
            }
        }
        Err(ConnectionError::LoginRefused {
            host: self.address.clone(),
            username: username.to_owned(),
            skipped_keys,
        })
    }

    /// Whether a login was accepted. `russh` answers with a refusal when the connection ends meanwhile;
    /// that is reported as a lost connection.
    fn accepted(&self, answer: Result<AuthResult, russh::Error>) -> Result<bool, ConnectionError> {
        match answer {
            Ok(AuthResult::Success) => Ok(true),
            Ok(AuthResult::Failure { .. }) if !self.handle.is_closed() => Ok(false),
            _ => Err(self.lost()),
        }
    }

    /// Runs `command` and returns its output once it has ended with exit status 0 and the host
    /// has ended the output.
    async fn run(&self, command: &str) -> Result<String, ConnectionError> {
        let refused = |error: russh::Error| self.refused(&error.to_string());
        let mut channel = self.handle.channel_open_session().await.map_err(refused)?;
        channel.exec(true, command).await.map_err(refused)?;

        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut status = None;
        let mut ended = false;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                ChannelMsg::ExtendedData { data, ext: STDERR } => stderr.extend_from_slice(&data),
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                // Only the host's own messages: a lost connection just ends the loop.
                ChannelMsg::Eof | ChannelMsg::Close => ended = true,
                ChannelMsg::Failure => return Err(self.refused("the host does not run it")),
                _ => {}
            }
        }
        let host = self.address.clone();
        match status {
            Some(0) if ended => Ok(String::from_utf8_lossy(&stdout).into_owned()),
            // Without a close the loop ends only with the session, which may not show as closed yet.
            Some(0) => Err(self.lost()),
            Some(status) => Err(ConnectionError::CommandFailed {
                host,
                status: format!("exit status: {status}"),
                message: first_line(&stderr),
            }),
            None if self.handle.is_closed() => Err(self.lost()),
            None => Err(ConnectionError::NoExitStatus { host }),
        }
    }

    fn refused(&self, cause: &str) -> ConnectionError {
        if self.handle.is_closed() {
            return self.lost();
        }
        ConnectionError::CommandRefused {
            host: self.address.clone(),
            cause: cause.to_owned(),
        }
    }

    fn lost(&self) -> ConnectionError {
        ConnectionError::Lost {
            host: self.address.clone(),
        }
    }
}

/// Why no session came about.
#[derive(Debug)]
enum SessionError {
    /// The host key was refused.
    Refused(ConnectionError),
    /// Anything that went wrong between the two programs.
    Protocol(russh::Error),
}

impl From<russh::Error> for SessionError {
    fn from(error: russh::Error) -> Self {
        Self::Protocol(error)
    }
}

/// Checks the key of the host before anything else is sent to it.
struct HostKeyCheck {
    address: String,
    /// `None` without a home directory.
    known_hosts: Option<KnownHosts>,
    recorded: Vec<PublicKey>,
    accept_new: bool,
}

impl HostKeyCheck {
    fn unknown(&self, key: &PublicKey) -> ConnectionError {
        ConnectionError::UnknownHostKey {
            host: self.address.clone(),
            fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        }
    }

    fn known_hosts(&self) -> Result<&KnownHosts, ConnectionError> {
        self.known_hosts
            .as_ref()
            .ok_or_else(|| ConnectionError::KnownHosts {
                file: PathBuf::from("~/.ssh/known_hosts"),
                cause: "there is no home directory to record the host key in".to_owned(),
            })
    }
}

impl client::Handler for HostKeyCheck {
    type Error = SessionError;

    /// @satisfies: REQ-CON-005 -- trigger "known_hosts records only other keys for the SSH host",
    ///     response "refuse the connection with an error naming the host" via `host_key::decide`
    /// @satisfies: REQ-CON-006 -- precondition "new host keys are not accepted", response "refuse
    ///     the connection to an unknown SSH host with an error naming the key's fingerprint" via
    ///     `host_key::decide`
    /// @satisfies: REQ-CON-007 -- precondition "new host keys are accepted", response "record the
    ///     key of an unknown SSH host in known_hosts and connect" via `KnownHosts::record`
    async fn check_server_key(
        &mut self,
        offered: &PublicKeyOrCertificate,
    ) -> Result<bool, SessionError> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = offered else {
            // Certificates are not asked for, and nothing could vouch for this one.
            return Err(SessionError::Refused(self.unknown(&offered.public_key())));
        };
        let checked = match host_key::decide(&self.recorded, key, self.accept_new) {
            Decision::Trust => Ok(()),
            Decision::RefuseChanged => self.known_hosts().and_then(|known_hosts| {
                Err(ConnectionError::ChangedHostKey {
                    host: self.address.clone(),
                    file: known_hosts.file().to_owned(),
                })
            }),
            Decision::RefuseUnknown => Err(self.unknown(key)),
            Decision::Record => self.known_hosts().and_then(|known| known.record(key)),
        };
        checked.map(|()| true).map_err(SessionError::Refused)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_session_is_kept_alive_and_sends_at_once() {
        let config = client_config(&[]);

        // Sent while a command without an answer is waited for, not only after it.
        let limit = ConnectOptions::default().command_limit;
        assert!(
            config
                .keepalive_interval
                .is_some_and(|interval| interval < limit)
        );
        assert!(config.nodelay);
    }

    #[test]
    fn a_hanging_lookup_does_not_delay_the_end() {
        let background = Background::start(Interrupt::default()).expect("a runtime");
        let (started, start) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let ended = Arc::new(AtomicBool::new(false));
        let lookup_ended = Arc::clone(&ended);
        // Name lookups run as blocking tasks.
        let runtime = background.runtime.as_ref().expect("a running runtime");
        runtime.spawn_blocking(move || {
            started.send(()).expect("the test waits");
            // Ends by itself, so that a failing test ends too.
            let _ = released.recv_timeout(Duration::from_secs(5));
            lookup_ended.store(true, Ordering::SeqCst);
        });
        start.recv().expect("the lookup has started");

        drop(background);

        assert!(!ended.load(Ordering::SeqCst), "the end waited");
        drop(release);
    }
}
