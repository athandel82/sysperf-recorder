//! Acceptance tests of the command line: the test command, its messages and exit codes.

use std::process::Command;

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

mod support;

use support::{FakeClock, FakeDevice, local_config, record, run_args, run_config, sample};

/// @verifies: REQ-CLI-001 -- trigger "the test command is given", asserts response "under the given
/// recording name and for the given recording time"
///
/// STATEMENT: When the test command is given, the command line shall record the named scenario
/// under the given recording name and for the given recording time.
#[test]
fn req_req_cli_001_name_and_time() {
    // Given: a device that answers, and a clock that stands still unless the program waits
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let device = FakeDevice::new([sample()]);

    // When: the test command is given with a name and a time
    let outcome = record(dir.path(), &["-n", "IDLE", "-t", "9"], &device, &clock);

    // Then: one recording of that name covers that time
    let name = outcome.result().display().to_string();
    let rows = outcome.stat_lines().split_off(1);
    assert!(name.ends_with("_IDLE"), "{name}");
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(
        rows.iter()
            .all(|row| row.split(';').nth(1) == Some("Test_Main")),
        "{rows:?}"
    );
    assert_eq!(sysperf_recorder::Clock::elapsed(&clock).as_secs(), 9);
}

/// @verifies: REQ-CLI-002 -- trigger "a recording ends", asserts response "print the path of its
/// result directory"
///
/// STATEMENT: When a recording ends, the command line shall print the path of its result
/// directory.
#[test]
fn req_req_cli_002_result_directory_message() {
    // Given: a device that answers
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: a recording succeeds
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: the output is the path of the result directory
    let printed = outcome.out.clone();
    assert_eq!(printed, format!("{}\n", outcome.result().display()));
    assert_eq!(outcome.code, 0, "{}", outcome.err);
}

/// @verifies: REQ-CLI-003 -- trigger "a command fails", asserts response "exit with code 1 after
/// printing the cause as one line on standard error"
///
/// STATEMENT: If a command fails, the command line shall exit with code 1 after printing the cause
/// as one line on standard error.
#[test]
fn req_req_cli_003_failure_report() {
    // Given: a device that cannot be reached, with a cause of two lines
    let dir = TempDir::new().expect("temporary directory");
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Err(ConnectionError::Start {
            host: "this machine".to_owned(),
            cause: "no shell\nat all".to_owned(),
        })
    };

    // When: the test command is given
    let outcome = run_config(
        dir.path(),
        &local_config(dir.path()),
        &["test", "base_load"],
        &connect,
        &FakeClock::new(),
    );

    // Then: exit code 1, one line with the cause, and no result directory
    assert_eq!(outcome.code, 1);
    assert_eq!(
        outcome.err,
        "error: this machine: cannot run a command: no shell at all\n"
    );
    assert!(outcome.results.is_empty());
}

#[test]
fn wrong_arguments_exit_with_2_and_a_usage_text() {
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(FakeDevice::new([sample()])))
    };
    for args in [
        &[][..],
        &["test", "nothing"],
        &["test", "base_load", "-t", "0"],
    ] {
        let (code, out, err) = run_args(args, &connect, &FakeClock::new());

        assert_eq!(code, 2, "{args:?}");
        assert_eq!(out, "", "{args:?}");
        assert!(err.contains("Usage") || err.contains("--help"), "{err}");
    }
}

#[test]
fn help_goes_to_standard_output_and_exits_with_0() {
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(FakeDevice::new([sample()])))
    };

    let (code, out, err) = run_args(&["--help"], &connect, &FakeClock::new());

    assert_eq!(code, 0);
    assert!(out.contains("test"), "{out}");
    assert_eq!(err, "");
}

#[test]
fn the_program_reports_a_missing_configuration_file() {
    let dir = TempDir::new().expect("temporary directory");

    let output = Command::new(env!("CARGO_BIN_EXE_sysperf-recorder"))
        .args(["test", "base_load"])
        .current_dir(dir.path())
        .output()
        .expect("the built program runs");

    let err = String::from_utf8(output.stderr).expect("UTF-8 errors");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(err.starts_with("error: config.yaml: "), "{err}");
}
