//! Acceptance tests of the configuration file.

use std::cell::RefCell;

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

use crate::support;

use support::{FakeClock, FakeDevice, directories, run_args, run_config, sample};

fn fake(_: &Host) -> Result<Box<dyn DeviceConnection>, ConnectionError> {
    Ok(Box::new(FakeDevice::new([sample()])))
}

/// @verifies: REQ-CFG-001 -- asserts response "take the connection type and the parent directory of
/// the results from the configuration file"
///
/// STATEMENT: The configuration shall take the connection type and the parent directory of the
/// results from the configuration file.
#[test]
fn req_req_cfg_001_settings_from_the_file() {
    type Expected = fn(&Host) -> bool;
    let cases: [(&str, Expected); 2] = [
        ("local", |host| matches!(host, Host::Local)),
        ("ssh\n  username: tester", |host| {
            matches!(host, Host::Ssh(_))
        }),
    ];
    for (connection, expected) in cases {
        // Given: a file that names a connection type and a result directory
        let dir = TempDir::new().expect("temporary directory");
        let parent = dir.path().join("elsewhere/results");
        let config = format!(
            "host:\n  connection: {connection}\nresult_dir: {}\n",
            parent.display()
        );

        // When: a recording is made with it
        let used = RefCell::new(None);
        let connect = |host: &Host| {
            used.replace(Some(host.clone()));
            fake(host)
        };
        let args = ["test", "base_load", "-t", "1"];
        let outcome = run_config(dir.path(), &config, &args, &connect, &FakeClock::new());

        // Then: that type of connection is used, and the result lies in that directory
        let host = used.take().expect("a connection");
        assert!(expected(&host), "{connection}: {host:?}");
        let results = directories(&parent);
        assert_eq!(results.len(), 1, "{}", outcome.err);
        assert_eq!(outcome.out, format!("{}\n", results[0].display()));
    }
}

/// @verifies: REQ-CFG-002 -- trigger "the configuration file is missing or invalid", asserts
/// response "an error naming the file and the cause"
///
/// STATEMENT: If the configuration file is missing or invalid, the configuration shall fail with
/// an error naming the file and the cause.
#[test]
fn req_req_cfg_002_invalid_configuration() {
    // Given: a missing file and files that are invalid, each with the cause to be named
    let cases: [(Option<&str>, &str); 8] = [
        (None, "No such file"),
        (Some("host: [\n"), "line"),
        (
            Some("host:\n  connection: local\nresult_dri: x\n"),
            "result_dri",
        ),
        (Some("result_dir: x\n"), "host"),
        (Some("host:\n  connection: telnet\n"), "telnet"),
        (Some("host: {}\n"), "username"),
        (
            Some("host:\n  name: ''\n  username: tester\n"),
            "host.name is empty",
        ),
        (
            Some("host:\n  connection: local\nresult_dir: ''\n"),
            "result_dir is empty",
        ),
    ];
    for (config, cause) in cases {
        let dir = TempDir::new().expect("temporary directory");

        // When: the test command is given with it
        let (code, err) = match config {
            Some(config) => {
                let args = ["test", "base_load", "-t", "1"];
                let outcome = run_config(dir.path(), config, &args, &fake, &FakeClock::new());
                assert!(outcome.results.is_empty(), "{config}");
                (outcome.code, outcome.err)
            }
            None => {
                let file = dir.path().join("config.yaml").display().to_string();
                let args = ["test", "base_load", "-c", &file];
                let (code, _, err) = run_args(&args, &fake, &FakeClock::new());
                (code, err)
            }
        };

        // Then: it fails with the file and the cause on one line
        let file = dir.path().join("config.yaml").display().to_string();
        assert_eq!(code, 1, "{config:?}");
        assert_eq!(err.lines().count(), 1, "{err}");
        assert!(err.contains(&file) && err.contains(cause), "{cause}: {err}");
    }
}
