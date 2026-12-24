//! An SSH server inside the test process that can be told to fail.

use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::{Algorithm, PrivateKey, PublicKey};
use russh::server::{self, Auth, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use sysperf_recorder::{Configuration, ConnectOptions, Host, connect};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::{Builder, Runtime};

use super::{FakeClock, Outcome, device_output, run_config, sample};

/// The user and the password in the configuration of [`SshServer::config`].
pub const USER: &str = "tester";
pub const PASSWORD: &str = "s3cret-pass";

/// What the server does with a command.
pub enum Reply {
    Output {
        stdout: String,
        stderr: String,
        status: u32,
    },
    /// Sends the text and ends the command without an exit status.
    CutOff(String),
    /// Sends the text and exit status 0, then drops the connection without ending the channel.
    LostAfterStatus(String),
    /// Sends exit status 0 ahead of the text, then ends and closes the channel, as OpenSSH may.
    StatusFirst(String),
    /// Drops the connection.
    Disconnect,
    /// Accepts the command and never answers.
    Silence,
    /// Refuses to run the command.
    Refuse,
}

impl Reply {
    /// The answer of a healthy device to `command`, see [`device_output`].
    pub fn healthy(command: &str) -> Self {
        Self::Output {
            stdout: device_output(command),
            stderr: String::new(),
            status: 0,
        }
    }

    /// The output of the sample command, as from [`sample`].
    pub fn sample() -> Self {
        Self::Output {
            stdout: sample().expect("an output"),
            stderr: String::new(),
            status: 0,
        }
    }
}

/// How a connection fails before the first command.
#[derive(Clone, Copy, PartialEq)]
pub enum Fault {
    /// Accepts the TCP connection and stays silent.
    SilentHandshake,
    /// Drops the connection when a password arrives.
    DropAtLogin,
}

/// Answers a command, given its text and the number of the commands with that text so far,
/// this one included.
type Answer = Box<dyn Fn(&str, usize) -> Reply + Send + Sync>;

pub struct Setup {
    pub host_keys: Vec<PrivateKey>,
    /// The password accepted for [`USER`].
    pub password: Option<&'static str>,
    /// The key accepted for [`USER`].
    pub public_key: Option<PublicKey>,
    pub reply: Answer,
    pub fault: Option<Fault>,
    /// While false, an accepted connection is dropped. The port stays bound.
    pub available: Box<dyn Fn() -> bool + Send + Sync>,
}

impl Default for Setup {
    /// Accepts [`PASSWORD`] and answers as [`Reply::healthy`].
    fn default() -> Self {
        Self {
            host_keys: vec![new_key(Algorithm::Ed25519)],
            password: Some(PASSWORD),
            public_key: None,
            reply: Box::new(|command, _| Reply::healthy(command)),
            fault: None,
            available: Box::new(|| true),
        }
    }
}

pub fn new_key(algorithm: Algorithm) -> PrivateKey {
    PrivateKey::random(&mut rand::rng(), algorithm).expect("a new key")
}

#[derive(Debug, Clone, PartialEq)]
pub enum Credential {
    Password(String),
    Key(PublicKey),
}

/// A login the server was asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Login {
    pub user: String,
    pub credential: Credential,
    pub accepted: bool,
}

#[derive(Default)]
struct Log {
    logins: Vec<Login>,
    commands: Vec<String>,
}

/// A running server; it stops when dropped.
pub struct SshServer {
    port: u16,
    host_key: PublicKey,
    log: Arc<Mutex<Log>>,
    _runtime: Runtime,
}

impl SshServer {
    pub fn start(setup: Setup) -> Self {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime");
        let listener = runtime
            .block_on(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
            .expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        let host_key = setup.host_keys[0].public_key().clone();
        let log = Arc::default();
        runtime.spawn(serve(listener, Arc::new(setup), Arc::clone(&log)));
        Self {
            port,
            host_key,
            log,
            _runtime: runtime,
        }
    }

    /// The public part of the first host key.
    pub fn host_key(&self) -> &PublicKey {
        &self.host_key
    }

    pub fn logins(&self) -> Vec<Login> {
        self.log.lock().expect("log").logins.clone()
    }

    pub fn commands(&self) -> Vec<String> {
        self.log.lock().expect("log").commands.clone()
    }

    /// The sample commands among [`SshServer::commands`].
    pub fn sample_commands(&self) -> Vec<String> {
        let mut commands = self.commands();
        commands.retain(|command| command.contains("/proc/meminfo"));
        commands
    }

    /// The line of `known_hosts` that records `key` for this server.
    pub fn known_hosts_line(&self, key: &PublicKey) -> String {
        let key = key.to_openssh().expect("a printable key");
        format!("[127.0.0.1]:{} {key}\n", self.port)
    }

    /// Records the first host key in the `known_hosts` of `dir`.
    pub fn trust(&self, dir: &Path) {
        write_ssh_file(dir, "known_hosts", &self.known_hosts_line(&self.host_key));
    }

    /// A configuration that records this server into `<dir>/result`; `settings` are further lines
    /// of the section `host`.
    pub fn config(&self, dir: &Path, settings: &str) -> String {
        format!(
            "host:\n  connection: ssh\n  name: 127.0.0.1\n  port: {}\n  username: {USER}\n  \
             password: {PASSWORD}\n{settings}result_dir: {}\n",
            self.port,
            dir.join("result").display()
        )
    }

    /// The host of [`SshServer::config`].
    pub fn host(&self, dir: &Path, settings: &str) -> Host {
        let file = dir.join("host.yaml");
        fs::write(&file, self.config(dir, settings)).expect("writable test directory");
        Configuration::load(&file)
            .expect("a valid configuration")
            .host
    }

    /// Records `base_load` from this server into `<dir>/result`.
    pub fn record(
        &self,
        dir: &Path,
        settings: &str,
        args: &[&str],
        options: &ConnectOptions,
    ) -> Outcome {
        let mut all = vec!["test", "base_load"];
        all.extend(args);
        let config = self.config(dir, settings);
        let connect = |host: &Host| connect(host, options);
        run_config(dir, &config, &all, &connect, &FakeClock::new())
    }
}

/// The default options, except for the SSH files, which are in [`ssh_dir`].
pub fn options(dir: &Path) -> ConnectOptions {
    ConnectOptions {
        ssh_dir: Some(ssh_dir(dir)),
        ..ConnectOptions::default()
    }
}

pub fn ssh_dir(dir: &Path) -> PathBuf {
    dir.join("ssh")
}

pub fn write_ssh_file(dir: &Path, name: &str, text: &str) {
    fs::create_dir_all(ssh_dir(dir)).expect("writable test directory");
    fs::write(ssh_dir(dir).join(name), text).expect("writable test directory");
}

async fn serve(listener: TcpListener, setup: Arc<Setup>, log: Arc<Mutex<Log>>) {
    let config = Arc::new(server::Config {
        keys: setup.host_keys.clone(),
        auth_rejection_time: Duration::ZERO,
        ..server::Config::default()
    });
    while let Ok((stream, _)) = listener.accept().await {
        if !(setup.available)() {
            continue;
        }
        let session = Client {
            setup: Arc::clone(&setup),
            log: Arc::clone(&log),
        };
        tokio::spawn(answer(stream, Arc::clone(&config), session));
    }
}

async fn answer(stream: TcpStream, config: Arc<server::Config>, client: Client) {
    if client.setup.fault == Some(Fault::SilentHandshake) {
        std::future::pending::<()>().await;
    }
    // An error is a client that went away or a planned disconnect.
    if let Ok(session) = server::run_stream(config, stream, client).await {
        let _ = session.await;
    }
}

/// The server's side of one connection.
struct Client {
    setup: Arc<Setup>,
    log: Arc<Mutex<Log>>,
}

impl Client {
    fn login(&self, user: &str, credential: Credential, accepted: bool) -> Auth {
        let accepted = accepted && user == USER;
        self.log.lock().expect("log").logins.push(Login {
            user: user.to_owned(),
            credential,
            accepted,
        });
        if accepted {
            Auth::Accept
        } else {
            Auth::reject()
        }
    }
}

impl server::Handler for Client {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, russh::Error> {
        let accepted = self.setup.password == Some(password);
        let answer = self.login(user, Credential::Password(password.to_owned()), accepted);
        if self.setup.fault == Some(Fault::DropAtLogin) {
            return Err(russh::Error::Disconnect);
        }
        Ok(answer)
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, russh::Error> {
        let accepted = self
            .setup
            .public_key
            .as_ref()
            .is_some_and(|accepted| accepted.key_data() == key.public_key.key_data());
        Ok(self.login(user, Credential::Key(key.public_key.clone()), accepted))
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), russh::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> Result<(), russh::Error> {
        let command = String::from_utf8_lossy(command).into_owned();
        let number = {
            let mut log = self.log.lock().expect("log");
            log.commands.push(command.clone());
            log.commands.iter().filter(|one| **one == command).count()
        };
        match (self.setup.reply)(&command, number) {
            Reply::Output {
                stdout,
                stderr,
                status,
            } => {
                session.channel_success(channel)?;
                session.data(channel, stdout)?;
                session.extended_data(channel, 1, stderr)?;
                session.exit_status_request(channel, status)?;
                session.eof(channel)?;
                session.close(channel)
            }
            Reply::CutOff(text) => {
                session.channel_success(channel)?;
                session.data(channel, text)?;
                session.close(channel)
            }
            Reply::LostAfterStatus(text) => {
                session.channel_success(channel)?;
                // Through the handle and from a task: an error returned here would discard what
                // is queued.
                let handle = session.handle();
                tokio::spawn(async move {
                    // A failed send shows in the client's result.
                    let _ = handle.data(channel, text).await;
                    let _ = handle.exit_status_request(channel, 0).await;
                    let _ = handle
                        .disconnect(
                            russh::Disconnect::ByApplication,
                            String::new(),
                            String::new(),
                        )
                        .await;
                });
                Ok(())
            }
            Reply::StatusFirst(text) => {
                session.channel_success(channel)?;
                session.exit_status_request(channel, 0)?;
                session.data(channel, text)?;
                session.eof(channel)?;
                session.close(channel)
            }
            Reply::Disconnect => Err(russh::Error::Disconnect),
            Reply::Silence => session.channel_success(channel),
            Reply::Refuse => session.channel_failure(channel),
        }
    }
}
