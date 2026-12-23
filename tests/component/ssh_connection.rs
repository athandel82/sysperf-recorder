//! The device connection to an SSH host.

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use russh::keys::{Algorithm, EcdsaCurve};
use sysperf_recorder::{
    Configuration, ConnectOptions, ConnectionError, DeviceConnection, Host, Interrupt, connect,
};
use tempfile::TempDir;

use crate::support::ssh_server::{
    Credential, Fault, PASSWORD, Reply, Setup, SshServer, USER, new_key, options, ssh_dir,
    write_ssh_file,
};

const ACCEPT: &str = "  accept_new_host_key: true\n";

/// A throw-away key, encrypted with a passphrase; no host accepts it.
const ENCRYPTED_KEY: &str = "\
-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABDfCsinl/
ybLrfUjVo4c1dEAAAAEAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAIEkac0XGIu54mLYp
TkNkhGlskSNK2oXeQbIaKOs56sB4AAAAoD9r6UD5aiiEvRi1C3jxotAQbl1Y3YhuSea1Xk
IAUyzvHbIMbuhOxdvRGj9JhM8WHByZXAumXq5ZNJLsc/QduZUzZ5oUTLZrGjabN9vHr7Ud
QA0ypsm6O39a6ToWMF7FlTChAmuF6YogJzeaeYV1ZHu76bhkwIVF58l06cU3JBrUMiU494
qewan5XUSEhtJXePrUkflHBqqZ2P60YIbQjmQ=
-----END OPENSSH PRIVATE KEY-----
";

fn open(
    server: &SshServer,
    dir: &Path,
    settings: &str,
) -> Result<Box<dyn DeviceConnection>, ConnectionError> {
    connect(&server.host(dir, settings), &options(dir))
}

fn error_of(result: Result<Box<dyn DeviceConnection>, ConnectionError>) -> ConnectionError {
    result.err().expect("no connection")
}

#[test]
fn a_host_where_nobody_listens_is_unreachable() {
    let dir = TempDir::new().expect("temporary directory");
    let free = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = free.local_addr().expect("an address").port();
    drop(free);
    let mut host = SshServer::start(Setup::default()).host(dir.path(), "");
    if let Host::Ssh(host) = &mut host {
        host.port = port;
    }

    let error = error_of(connect(&host, &options(dir.path())));

    assert!(
        matches!(&error, ConnectionError::Unreachable { host, .. }
            if *host == format!("127.0.0.1:{port}")),
        "{error}"
    );
}

#[test]
fn only_a_configured_password_is_tried_an_empty_one_included() {
    // Password line, passwords the host sees, whether the login succeeds
    for (line, tried, success) in [
        ("  password: \"\"\n", vec![""], true),
        ("  password:\n", vec![], false),
        ("", vec![], false),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let server = SshServer::start(Setup {
            password: Some(""),
            ..Setup::default()
        });
        server.trust(dir.path());
        let configured = format!("  password: {PASSWORD}\n");
        let config = server.config(dir.path(), "").replace(&configured, line);
        let file = dir.path().join("host.yaml");
        fs::write(&file, config).expect("writable test directory");
        let host = Configuration::load(&file)
            .expect("a valid configuration")
            .host;

        let result = connect(&host, &options(dir.path()));

        assert_eq!(result.is_ok(), success, "{line}");
        let logins = server.logins();
        let tried: Vec<_> = tried
            .into_iter()
            .map(|password| Credential::Password(password.to_owned()))
            .collect();
        let seen: Vec<_> = logins.into_iter().map(|login| login.credential).collect();
        assert_eq!(seen, tried, "{line}");
    }
}

#[test]
fn a_silent_host_ends_at_the_time_limit() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup {
        fault: Some(Fault::SilentHandshake),
        ..Setup::default()
    });
    let connect_limit = Duration::from_millis(200);
    let options = ConnectOptions {
        connect_limit,
        ..options(dir.path())
    };

    let error = error_of(connect(&server.host(dir.path(), ""), &options));

    assert!(
        matches!(&error, ConnectionError::TimeLimit { limit, .. } if *limit == connect_limit),
        "{error}"
    );
}

/// Triggers `interrupt` from another thread after a moment, while `work` waits.
fn interrupted<T>(interrupt: &Interrupt, work: impl FnOnce() -> T) -> (T, Duration) {
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(200));
            interrupt.trigger();
        });
        let start = Instant::now();
        (work(), start.elapsed())
    })
}

#[test]
fn an_interrupt_ends_connecting_to_a_silent_host() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup {
        fault: Some(Fault::SilentHandshake),
        ..Setup::default()
    });
    let interrupt = Interrupt::default();
    let options = ConnectOptions {
        interrupt: interrupt.clone(),
        ..options(dir.path())
    };
    let host = server.host(dir.path(), "");

    let (result, time) = interrupted(&interrupt, || connect(&host, &options));

    let error = error_of(result);
    assert!(matches!(error, ConnectionError::Interrupted(_)), "{error}");
    assert!(time < Duration::from_secs(5), "{time:?}");
}

#[test]
fn an_interrupt_ends_a_command_without_an_answer() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup {
        reply: Box::new(|_, _| Reply::Silence),
        ..Setup::default()
    });
    server.trust(dir.path());
    let interrupt = Interrupt::default();
    let options = ConnectOptions {
        interrupt: interrupt.clone(),
        ..options(dir.path())
    };
    let mut device = connect(&server.host(dir.path(), ""), &options).expect("a connection");

    let (result, time) = interrupted(&interrupt, || device.execute("true"));

    assert!(
        matches!(result, Err(ConnectionError::Interrupted(_))),
        "{result:?}"
    );
    assert!(time < Duration::from_secs(5), "{time:?}");
}

#[test]
fn a_refused_login_names_user_host_and_unusable_key_files() {
    for skipped in [vec![], vec!["id_ecdsa", "id_rsa"]] {
        let dir = TempDir::new().expect("temporary directory");
        let server = SshServer::start(Setup {
            password: None,
            ..Setup::default()
        });
        server.trust(dir.path());
        if !skipped.is_empty() {
            // A directory cannot be read as a file, not even by root.
            fs::create_dir(ssh_dir(dir.path()).join("id_ecdsa")).expect("a directory");
            write_ssh_file(dir.path(), "id_rsa", ENCRYPTED_KEY);
        }

        let error = error_of(open(&server, dir.path(), ""));

        let expected: Vec<_> = skipped
            .iter()
            .map(|name| ssh_dir(dir.path()).join(name))
            .collect();
        assert!(
            matches!(&error, ConnectionError::LoginRefused { username, skipped_keys, .. }
                if username == USER && *skipped_keys == expected),
            "{error}"
        );
        let text = error.to_string();
        assert!(text.contains("127.0.0.1") && text.contains(USER), "{text}");
        assert_eq!(text.contains("id_rsa"), !skipped.is_empty(), "{text}");
        assert_eq!(server.logins().len(), 1, "only the password was tried");
    }
}

#[test]
fn a_host_with_two_keys_presents_the_recorded_one() {
    let dir = TempDir::new().expect("temporary directory");
    let recorded = new_key(Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP256,
    });
    let server = SshServer::start(Setup {
        // Without a recorded key the first one would be presented.
        host_keys: vec![new_key(Algorithm::Ed25519), recorded.clone()],
        ..Setup::default()
    });
    let line = server.known_hosts_line(recorded.public_key());
    write_ssh_file(dir.path(), "known_hosts", &line);

    let mut device = open(&server, dir.path(), "").expect("a trusted host");

    let output = device.execute("cat /proc/meminfo").expect("an output");
    assert!(output.starts_with("1000.00"), "{output}");
}

#[test]
fn an_unreadable_known_hosts_is_an_error() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup::default());
    fs::create_dir(ssh_dir(dir.path())).expect("writable test directory");
    let file = ssh_dir(dir.path()).join("known_hosts");
    // A link to itself cannot be opened, not even by root.
    symlink(&file, &file).expect("a link");

    // Without accepting new keys: writing one to that file would fail in the same way.
    let error = error_of(open(&server, dir.path(), ""));

    assert!(
        matches!(&error, ConnectionError::KnownHosts { file: named, .. } if *named == file),
        "{error}"
    );
    assert_eq!(server.logins(), []);
}

#[test]
fn no_new_key_is_accepted_beside_a_line_that_is_not_evaluated() {
    for change in [
        |line: &str| line.replace(' ', "\t"),
        |line: &str| format!("@revoked {line}"),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let server = SshServer::start(Setup::default());
        let line = change(&server.known_hosts_line(server.host_key()));
        let text = format!("# known hosts\n{line}");
        write_ssh_file(dir.path(), "known_hosts", &text);

        let error = error_of(open(&server, dir.path(), ACCEPT));

        assert!(
            matches!(&error, ConnectionError::KnownHosts { cause, .. }
                if cause.starts_with("line 2 ")),
            "{line}: {error}"
        );
        assert_eq!(server.logins(), [], "{line}");
    }
}

#[test]
fn a_changed_key_is_refused_beside_an_upper_case_entry() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup::default());
    let other = new_key(Algorithm::Ed25519);
    let line = server.known_hosts_line(other.public_key());
    write_ssh_file(
        dir.path(),
        "known_hosts",
        &line.replace("127.0.0.1", "LocalHost"),
    );
    let mut host = server.host(dir.path(), ACCEPT);
    if let Host::Ssh(ssh) = &mut host {
        ssh.name = "localhost".to_owned();
    }

    let error = error_of(connect(&host, &options(dir.path())));

    assert!(
        matches!(&error, ConnectionError::KnownHosts { cause, .. }
            if cause.starts_with("line 1 ")),
        "{error}"
    );
    assert_eq!(server.logins(), []);
}

#[test]
fn a_new_key_needs_a_place_to_be_recorded() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup::default());
    let options = ConnectOptions {
        ssh_dir: None,
        ..ConnectOptions::default()
    };

    let error = error_of(connect(&server.host(dir.path(), ACCEPT), &options));

    assert!(
        matches!(&error, ConnectionError::KnownHosts { .. }),
        "{error}"
    );
    assert_eq!(server.logins(), []);
}

#[test]
fn a_connection_dropped_during_login_is_lost_not_refused() {
    let dir = TempDir::new().expect("temporary directory");
    // No key file: trying one on the closed connection would end in the same error.
    let server = SshServer::start(Setup {
        fault: Some(Fault::DropAtLogin),
        ..Setup::default()
    });
    server.trust(dir.path());

    let error = error_of(open(&server, dir.path(), ""));

    assert!(matches!(&error, ConnectionError::Lost { .. }), "{error}");
    assert_eq!(server.logins().len(), 1, "the drop came at the login");
}

#[test]
fn a_refused_command_is_an_error_at_once() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup {
        reply: Box::new(|_, _| Reply::Refuse),
        ..Setup::default()
    });
    server.trust(dir.path());
    let mut device = open(&server, dir.path(), "").expect("a trusted host");

    let error = device.execute("anything").expect_err("a refusal");

    assert!(
        matches!(&error, ConnectionError::CommandRefused { .. }),
        "{error}"
    );
    assert!(!error.to_string().contains(PASSWORD));
}

#[test]
fn output_that_follows_the_exit_status_is_returned() {
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup {
        reply: Box::new(|_, _| Reply::StatusFirst("late".to_owned())),
        ..Setup::default()
    });
    server.trust(dir.path());
    let mut device = open(&server, dir.path(), "").expect("a trusted host");

    let result = device.execute("anything");

    assert_eq!(result, Ok("late".to_owned()));
}

/// A server that drops the connection at the first command `lost`.
fn server_with_a_loss() -> SshServer {
    SshServer::start(Setup {
        reply: Box::new(|command, number| {
            if command == "lost" && number == 1 {
                Reply::Disconnect
            } else {
                Reply::StatusFirst("here".to_owned())
            }
        }),
        ..Setup::default()
    })
}

#[test]
fn a_lost_connection_is_made_anew_unless_that_is_switched_off() {
    // Setting, answer of `reconnect`, whether the command answers then, logins
    for (setting, expected, answers, logins) in [
        ("", Ok(true), true, 2),
        ("  reconnect: false\n", Ok(false), false, 1),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let server = server_with_a_loss();
        server.trust(dir.path());
        let mut device = open(&server, dir.path(), setting).expect("a trusted host");
        let first = device.execute("lost");
        assert!(
            matches!(first, Err(ConnectionError::Lost { .. })),
            "{first:?}"
        );

        let reconnected = device.reconnect();

        assert_eq!(reconnected, expected, "{setting}");
        let second = device.execute("lost");
        assert_eq!(second.is_ok(), answers, "{setting}: {second:?}");
        assert_eq!(server.logins().len(), logins, "{setting}");
    }
}

#[test]
fn a_changed_key_is_refused_when_connecting_again() {
    let dir = TempDir::new().expect("temporary directory");
    let server = server_with_a_loss();
    server.trust(dir.path());
    let mut device = open(&server, dir.path(), "").expect("a trusted host");
    let other = new_key(Algorithm::Ed25519);
    let line = server.known_hosts_line(other.public_key());
    write_ssh_file(dir.path(), "known_hosts", &line);

    let reconnected = device.reconnect();

    assert!(
        matches!(reconnected, Err(ConnectionError::ChangedHostKey { .. })),
        "{reconnected:?}"
    );
    assert_eq!(server.logins().len(), 1);
}
