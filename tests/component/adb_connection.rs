//! The connection to an ADB device, against a fake `adb` program.

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use sysperf_recorder::{AdbHost, ConnectOptions, ConnectionError, Host, Interrupt, connect};
use tempfile::TempDir;

use crate::support::adb::{HEALTHY, calls, fake_adb};
use crate::support::{FakeClock, run_config};

fn device() -> Host {
    Host::Adb(AdbHost {
        serial: None,
        reconnect: true,
    })
}

#[test]
fn a_missing_adb_program_is_an_error_that_names_adb() {
    let dir = TempDir::new().expect("temporary directory");
    let options = ConnectOptions {
        adb: dir.path().join("none"),
        ..ConnectOptions::default()
    };

    let error = connect(&device(), &options).err().expect("no program");

    assert!(
        matches!(&error, ConnectionError::Start { cause, .. } if cause.starts_with("adb: ")),
        "{error}"
    );
}

#[test]
fn without_a_serial_number_adb_chooses_the_device() {
    let dir = TempDir::new().expect("temporary directory");
    let options = fake_adb(dir.path(), HEALTHY);

    connect(&device(), &options).expect("a device");

    let calls = calls(dir.path());
    assert_eq!(calls, [["shell", "(\ntrue\n)\necho \"=== exit $?\""]]);
}

#[test]
fn a_refused_device_fails_before_a_result_directory() {
    let dir = TempDir::new().expect("temporary directory");
    let options = fake_adb(dir.path(), "echo 'adb: device unauthorized.' >&2; exit 1");
    let config = format!(
        "host:\n  connection: adb\nresult_dir: {}\n",
        dir.path().join("result").display()
    );

    let outcome = run_config(
        dir.path(),
        &config,
        &["test", "base_load"],
        &|host: &Host| connect(host, &options),
        &FakeClock::new(),
    );

    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .err
            .contains("adb device: cannot connect: adb: device unauthorized."),
        "{}",
        outcome.err
    );
    assert!(outcome.results.is_empty(), "{:?}", outcome.results);
}

/// Whether the process `pid` runs; a zombie has ended.
fn runs(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| !stat.contains(") Z "))
}

#[test]
fn an_interrupt_ends_a_running_command_and_its_processes() {
    let dir = TempDir::new().expect("temporary directory");
    let interrupt = Interrupt::default();
    let options = ConnectOptions {
        interrupt: interrupt.clone(),
        ..fake_adb(dir.path(), HEALTHY)
    };
    let mut device = connect(&device(), &options).expect("a device");
    let file: PathBuf = dir.path().join("pid");
    let command = format!(
        "sleep 60 & echo $! > '{0}.new'; mv '{0}.new' '{0}'; wait",
        file.display()
    );
    let start = Instant::now();
    let watched = file.clone();
    let watcher = thread::spawn(move || {
        // Ends by itself, so that a failing test ends too.
        while !watched.exists() && start.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(10));
        }
        interrupt.trigger();
    });

    let result = device.execute(&command);

    watcher.join().expect("the watcher");
    assert!(
        matches!(result, Err(ConnectionError::Interrupted(_))),
        "{result:?}"
    );
    assert!(start.elapsed() < Duration::from_secs(20));
    let text = fs::read_to_string(&file).expect("the child's ID");
    let pid: u32 = text.trim().parse().expect("a process ID");
    while runs(pid) {
        assert!(start.elapsed() < Duration::from_secs(25), "still running");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_output_comes_back_unchanged() {
    let dir = TempDir::new().expect("temporary directory");
    let options = fake_adb(dir.path(), HEALTHY);
    let mut device = connect(&device(), &options).expect("a device");

    for (command, expected) in [("printf abc", "abc"), ("echo one", "one\n"), ("true", "")] {
        let output = device.execute(command).expect("the command runs");

        assert_eq!(output, expected, "{command}");
    }
}

#[test]
fn a_command_with_exit_quotes_and_dollars_reaches_the_device_unchanged() {
    let dir = TempDir::new().expect("temporary directory");
    let options = fake_adb(dir.path(), HEALTHY);
    let mut device = connect(&device(), &options).expect("a device");
    let command = "a='x y'; echo \"sh: $a\" '$a'; exit 1";

    let result = device.execute(command);

    assert_eq!(
        result,
        Err(ConnectionError::CommandFailed {
            host: "adb device".to_owned(),
            status: "exit status: 1".to_owned(),
            message: "sh: x y $a".to_owned(),
        })
    );
    let sent = calls(dir.path()).pop().expect("a call");
    assert_eq!(sent[1], format!("(\n{command}\n)\necho \"=== exit $?\""));
}

#[test]
fn a_failed_command_does_not_show_a_line_of_its_output() {
    let dir = TempDir::new().expect("temporary directory");
    let options = fake_adb(dir.path(), HEALTHY);
    let mut device = connect(&device(), &options).expect("a device");

    let result = device.execute("echo '  7 root /opt/app --password=secret'; exit 1");

    let error = result.expect_err("a failure").to_string();
    assert_eq!(
        error,
        "adb device: command failed (exit status: 1): no message on standard error, \
         and the output is not shown"
    );
}

#[test]
fn connecting_has_a_time_limit_of_its_own() {
    let dir = TempDir::new().expect("temporary directory");
    let options = ConnectOptions {
        connect_limit: Duration::from_millis(200),
        ..fake_adb(dir.path(), "sleep 60")
    };

    let error = connect(&device(), &options).err().expect("no answer");

    assert_eq!(error.to_string(), "adb device: no answer within 200ms");
}

#[test]
fn a_device_that_comes_back_is_found_by_an_attempt_to_reconnect() {
    let dir = TempDir::new().expect("temporary directory");
    let gone = dir.path().join("gone");
    let body = format!(
        "if [ -e '{}' ]; then echo 'error: closed' >&2; exit 1; fi\n{HEALTHY}",
        gone.display()
    );
    let mut device = connect(&device(), &fake_adb(dir.path(), &body)).expect("a device");
    fs::write(&gone, "").expect("writable test directory");

    let while_gone = device.reconnect();
    fs::remove_file(&gone).expect("the file");
    let after = device.reconnect();

    assert!(
        matches!(&while_gone, Err(ConnectionError::Unreachable { cause, .. })
            if cause == "error: closed"),
        "{while_gone:?}"
    );
    assert_eq!(after, Ok(true));
    assert_eq!(device.execute("echo one"), Ok("one\n".to_owned()));
}

#[test]
fn an_attempt_to_reconnect_has_the_time_limit_of_connecting() {
    let dir = TempDir::new().expect("temporary directory");
    let options = ConnectOptions {
        // Shorter than any command takes.
        command_limit: Duration::from_millis(10),
        ..fake_adb(dir.path(), &format!("sleep 0.1\n{HEALTHY}"))
    };
    let mut device = connect(&device(), &options).expect("a device");

    let reconnected = device.reconnect();

    assert_eq!(reconnected, Ok(true));
    assert_eq!(
        device.execute("true"),
        Err(ConnectionError::TimeLimit {
            host: "adb device".to_owned(),
            limit: options.command_limit,
        })
    );
}

#[test]
fn a_device_is_not_asked_when_reconnecting_is_switched_off() {
    let dir = TempDir::new().expect("temporary directory");
    let options = fake_adb(dir.path(), HEALTHY);
    let host = Host::Adb(AdbHost {
        serial: None,
        reconnect: false,
    });
    let mut device = connect(&host, &options).expect("a device");

    let reconnected = device.reconnect();

    assert_eq!(reconnected, Ok(false));
    assert_eq!(calls(dir.path()).len(), 1, "only the first command");
}
