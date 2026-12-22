//! Acceptance test of the local connection, with the built program and the real `/proc`.

use std::fs;
use std::process::Command;

use tempfile::TempDir;

mod support;

use support::{directories, lines_of};

fn uptime() -> f64 {
    let text = fs::read_to_string("/proc/uptime").expect("a Linux machine");
    let first = text.split_whitespace().next().expect("the uptime");
    first.parse().expect("a number")
}

/// @verifies: REQ-CON-001 -- precondition "the connection type is local", asserts response "run
/// device commands on the machine the program runs on"
///
/// STATEMENT: While the connection type is local, the device connection shall run device commands
/// on the machine the program runs on.
#[test]
fn req_req_con_001_local_device() {
    // Given: a configuration with a local connection, found by its default name
    let dir = TempDir::new().expect("temporary directory");
    fs::write(
        dir.path().join("config.yaml"),
        "host:\n  connection: local\n",
    )
    .expect("writable test directory");

    // When: the program records this machine
    let before = uptime();
    let output = Command::new(env!("CARGO_BIN_EXE_sysperf-recorder"))
        .args(["test", "base_load", "-t", "1"])
        .current_dir(dir.path())
        .output()
        .expect("the built program runs");
    let after = uptime();

    // Then: the recorded uptime is this machine's
    let results = directories(&dir.path().join("result"));
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(results.len(), 1, "{err}");
    assert!(results[0].display().to_string().ends_with("_BASE_LOAD"));
    let row = lines_of(&results[0].join("sysStat.csv")).remove(1);
    let recorded: f64 = row
        .split(';')
        .nth(2)
        .expect("uptime")
        .parse()
        .expect("a number");
    assert!(
        (before..=after).contains(&recorded),
        "{before} {recorded} {after}"
    );
}
