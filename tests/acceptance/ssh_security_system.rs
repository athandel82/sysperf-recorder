//! Acceptance tests of the safety of SSH: host keys, and where the password may appear.

use std::fs;
use std::path::Path;

use russh::keys::{Algorithm, EcdsaCurve, HashAlg};
use tempfile::TempDir;

use crate::support;

use support::Outcome;
use support::ssh_server::{PASSWORD, Setup, SshServer, new_key, options, ssh_dir, write_ssh_file};

const ACCEPT: &str = "  accept_new_host_key: true\n";
const REFUSE: &str = "  accept_new_host_key: false\n";

fn record(server: &SshServer, dir: &Path, settings: &str, name: &str) -> Outcome {
    server.record(dir, settings, &["-t", "1", "-n", name], &options(dir))
}

/// @verifies: REQ-CON-005 -- trigger "known_hosts records only other keys for the SSH host",
/// asserts response "refuse the connection with an error naming the host"
///
/// STATEMENT: If known_hosts records only other keys for the SSH host, the device connection shall
/// refuse the connection with an error naming the host.
#[test]
fn req_req_con_005_changed_host_key() {
    let ecdsa = Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP256,
    };
    for algorithm in [Algorithm::Ed25519, ecdsa] {
        for settings in [REFUSE, ACCEPT] {
            // Given: another key recorded for the host, of the same or another algorithm
            let dir = TempDir::new().expect("temporary directory");
            let server = SshServer::start(Setup::default());
            let other = new_key(algorithm.clone());
            let recorded = server.known_hosts_line(other.public_key());
            write_ssh_file(dir.path(), "known_hosts", &recorded);

            // When: a recording is made, new host keys being accepted or not
            let outcome = record(&server, dir.path(), settings, "CHANGED");

            // Then: it fails before any login, and the recorded key stays
            let case = format!("{algorithm} {settings}: {}", outcome.err);
            assert_eq!(outcome.code, 1, "{case}");
            assert!(outcome.err.contains("127.0.0.1"), "{case}");
            assert!(outcome.err.contains("host key is not the one"), "{case}");
            assert_eq!(server.logins(), [], "{case}");
            let kept = fs::read_to_string(ssh_dir(dir.path()).join("known_hosts"));
            assert_eq!(kept.expect("known_hosts"), recorded, "{case}");
        }
    }
}

/// @verifies: REQ-CON-006 -- precondition "new host keys are not accepted", asserts response
/// "refuse the connection to an unknown SSH host with an error naming the key's fingerprint"
///
/// STATEMENT: While new host keys are not accepted, the device connection shall refuse the
/// connection to an unknown SSH host with an error naming the key's fingerprint.
#[test]
fn req_req_con_006_unknown_host_key() {
    // Given: a host without a recorded key, and no setting about new keys
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup::default());

    // When: a recording is made
    let outcome = record(&server, dir.path(), "", "UNKNOWN");

    // Then: it fails with the fingerprint before any login, and nothing is recorded
    let fingerprint = server.host_key().fingerprint(HashAlg::Sha256).to_string();
    assert_eq!(outcome.code, 1);
    assert!(outcome.err.contains(&fingerprint), "{}", outcome.err);
    assert_eq!(server.logins(), []);
    assert!(!ssh_dir(dir.path()).join("known_hosts").exists());
}

/// @verifies: REQ-CON-007 -- precondition "new host keys are accepted", asserts response "record
/// the key of an unknown SSH host in known_hosts and connect"
///
/// STATEMENT: While new host keys are accepted, the device connection shall record the key of an
/// unknown SSH host in known_hosts and connect.
#[test]
fn req_req_con_007_new_host_key_accepted() {
    // Given: a host without a recorded key
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup::default());

    // When: one recording accepts new host keys and the next one does not
    let first = record(&server, dir.path(), ACCEPT, "FIRST");
    let second = record(&server, dir.path(), REFUSE, "SECOND");

    // Then: both connect, and the host's key is recorded once
    assert_eq!(first.code, 0, "{}", first.err);
    assert_eq!(second.code, 0, "{}", second.err);
    let text = fs::read_to_string(ssh_dir(dir.path()).join("known_hosts")).expect("known_hosts");
    let recorded = server.known_hosts_line(server.host_key());
    assert_eq!(text.trim_start(), recorded);
}

#[test]
fn the_password_is_in_no_output_and_no_result_file() {
    let changed = |server: &SshServer, dir: &Path| {
        let other = new_key(Algorithm::Ed25519);
        let line = server.known_hosts_line(other.public_key());
        write_ssh_file(dir, "known_hosts", &line);
    };
    let trusted = |server: &SshServer, dir: &Path| server.trust(dir);
    type Prepare<'a> = &'a dyn Fn(&SshServer, &Path);
    // Accepted password, known_hosts, further settings, exit code, part of the error
    let cases: [(Option<&'static str>, Prepare, String, u8, &str); 4] = [
        (Some(PASSWORD), &trusted, String::new(), 0, ""),
        (None, &trusted, String::new(), 1, "login refused"),
        (Some(PASSWORD), &changed, String::new(), 1, "host key"),
        (
            Some(PASSWORD),
            &trusted,
            format!("  passphrase: {PASSWORD}\n"),
            1,
            "config.yaml",
        ),
    ];
    for (password, prepare, settings, code, cause) in cases {
        let dir = TempDir::new().expect("temporary directory");
        let server = SshServer::start(Setup {
            password,
            ..Setup::default()
        });
        prepare(&server, dir.path());

        let outcome = record(&server, dir.path(), &settings, "SECRET");

        assert_eq!(outcome.code, code, "{}", outcome.err);
        assert!(outcome.err.contains(cause), "{cause}: {}", outcome.err);
        if code == 0 {
            let result = outcome.result();
            let files = support::directories(result);
            for name in ["test.log", "testinfo.yaml"] {
                assert!(files.contains(&result.join(name)), "{files:?}");
            }
            let log = fs::read_to_string(result.join("test.log")).expect("test.log");
            assert!(log.contains("Device: tester@127.0.0.1"), "{log}");
        }
        let mut texts = vec![outcome.out, outcome.err];
        for result in &outcome.results {
            for file in support::directories(result) {
                // A picture is no text.
                let content = fs::read(file).expect("readable result file");
                texts.push(String::from_utf8_lossy(&content).into_owned());
            }
        }
        assert_eq!(texts.len() > 2, code == 0, "{cause}");
        assert!(
            texts.iter().all(|text| !text.contains(PASSWORD)),
            "{texts:?}"
        );
    }
}
