//! A failed or interrupted recording ends with one message and exit status 1, and what it left
//! behind can still be summarised.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::process::Output;
use std::sync::atomic::{AtomicBool, Ordering};

use rustix::process::Signal;
use tempfile::TempDir;

use crate::program;
use crate::support;

use program::{Program, until};
use support::kpi::summary;
use support::ssh_server::{Reply, Setup, SshServer, options};
use support::{directories, fake_program, lines_of};

/// Asserts exit status 1 and one line on standard error that holds every cause.
fn assert_failure(code: Option<i32>, err: &str, causes: &[&str]) {
    assert_eq!(code, Some(1), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(err.starts_with("error: "), "{err}");
    for cause in causes {
        assert!(err.contains(cause), "{cause}: {err}");
    }
}

/// Runs `test base_load` with the built program in `dir`, `dir` as its `HOME` and the fake
/// programs of `dir` first in its `PATH`.
fn test_command(dir: &Path, config: &str, more: &[&str]) -> Output {
    let mut path = OsString::from(dir.join("bin"));
    path.push(":");
    path.push(env::var_os("PATH").expect("a PATH"));
    let mut args = vec!["test", "base_load", "-t", "1"];
    args.extend(more);
    Program::start_as(dir, config, &path, dir, &args).end()
}

/// As [`assert_failure`], for a run that must leave no result directory.
fn assert_refused(dir: &Path, output: &Output, causes: &[&str]) {
    let err = String::from_utf8_lossy(&output.stderr);
    assert_failure(output.status.code(), &err, causes);
    // `result` is the configured directory and the default one.
    assert_eq!(
        directories(&dir.join("result")),
        Vec::<std::path::PathBuf>::new()
    );
}

#[test]
fn an_unreachable_device_is_reported() {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();
    let cases = [
        (
            format!("  name: 127.0.0.1\n  port: {port}\n  username: tester\n"),
            "cannot connect",
        ),
        (
            "  connection: adb\n".to_owned(),
            "error: no devices/emulators found",
        ),
    ];
    for (host, cause) in cases {
        let dir = TempDir::new().expect("temporary directory");
        fake_program(
            dir.path(),
            "adb",
            "echo 'error: no devices/emulators found' >&2; exit 1",
        );
        let result = dir.path().join("result");
        let config = format!("host:\n{host}result_dir: {}\n", result.display());

        let output = test_command(dir.path(), &config, &[]);

        assert_refused(dir.path(), &output, &[cause]);
    }
}

#[test]
fn an_invalid_configuration_is_reported() {
    let cases: [(Option<&str>, &str); 6] = [
        (None, "No such file"),
        (Some("host: [\n"), "line"),
        (
            Some("host:\n  connection: local\nresult_dri: x\n"),
            "result_dri",
        ),
        (Some("host: {}\n"), "host.username"),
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
        let (output, file) = match config {
            Some(config) => (
                test_command(dir.path(), config, &[]),
                "config.yaml".to_owned(),
            ),
            None => {
                let file = dir.path().join("missing.yaml").display().to_string();
                let output = test_command(dir.path(), "", &["-c", &file]);
                (output, file)
            }
        };

        assert_refused(dir.path(), &output, &[&file, cause]);
        // Nothing but what the test wrote: no result directory in the current directory either.
        let written = [dir.path().join("config.yaml")];
        assert_eq!(directories(dir.path()), written, "{config:?}");
    }
}

#[test]
fn an_unwritable_result_directory_is_reported() {
    let dir = TempDir::new().expect("temporary directory");
    fs::write(dir.path().join("file"), "").expect("writable test directory");
    let result = dir.path().join("file/result").display().to_string();
    let config = format!("host:\n  connection: local\nresult_dir: {result}\n");

    let output = test_command(dir.path(), &config, &[]);

    assert_refused(dir.path(), &output, &[&result, "Not a directory"]);
}

/// Asserts that the summary of `directory` succeeds with `note` first and writes the KPI files.
fn assert_summarised(directory: &Path, code: Option<i32>, err: &str, note: &str) {
    assert_eq!(code, Some(0), "{err}");
    assert!(err.starts_with(note), "{err}");
    for file in ["KPI_CpuLoad.txt", "KPI_MemoryUsage.txt"] {
        assert!(directory.join(file).is_file(), "{file}");
    }
}

#[test]
fn a_connection_lost_for_good_keeps_a_recording_to_summarise() {
    let lost = AtomicBool::new(false);
    let server = SshServer::start(Setup {
        reply: Box::new(move |command, number| {
            if command.contains("/proc/meminfo") && number > 2 {
                lost.store(true, Ordering::SeqCst);
            }
            // Every command from then on: a new login finds no working device either.
            if lost.load(Ordering::SeqCst) {
                Reply::Disconnect
            } else {
                Reply::healthy(command)
            }
        }),
        ..Setup::default()
    });
    let dir = TempDir::new().expect("temporary directory");
    server.trust(dir.path());

    let outcome = server.record(dir.path(), "", &["-t", "60"], &options(dir.path()));

    let code = Some(i32::from(outcome.code));
    assert_failure(code, &outcome.err, &["127.0.0.1", "connection lost"]);
    let result = outcome.result();
    assert_eq!(outcome.out, format!("{}\n", result.display()));
    assert!(!directories(result).iter().any(|file| {
        let name = file.file_name().expect("a name").to_string_lossy();
        support::kpi::is_kpi_file(&name)
    }));
    let last = lines_of(&result.join("test.log")).pop().expect("a line");
    assert!(last.contains("Recording failed: "), "{last}");
    assert_eq!(outcome.stat_lines().len(), 3);

    let (code, _, err) = summary(result);

    let note = "note: the recording failed: ";
    assert_summarised(result, Some(i32::from(code)), &err, note);
}

#[test]
fn a_recording_goes_on_after_a_short_loss_of_the_connection() {
    let server = SshServer::start(Setup {
        reply: Box::new(|command, number| {
            if command.contains("/proc/meminfo") && number == 3 {
                Reply::Disconnect
            } else {
                Reply::healthy(command)
            }
        }),
        ..Setup::default()
    });
    let dir = TempDir::new().expect("temporary directory");
    server.trust(dir.path());

    let outcome = server.record(dir.path(), "", &["-t", "60"], &options(dir.path()));

    assert_eq!(outcome.code, 0, "{}", outcome.err);
    assert_eq!(server.logins().len(), 2);
    // The names of the columns and a sample every 4 seconds: the loss took no time on this clock.
    assert_eq!(outcome.stat_lines().len(), 1 + 15);
    let result = outcome.result();
    let log = fs::read_to_string(result.join("test.log")).expect("test.log");
    for text in [
        "WARNING  Connection lost, connecting again: 127.0.0.1",
        "WARNING  Connected again after 0 s\n",
        "Recording ended\n",
    ] {
        assert!(log.contains(text), "{text}: {log}");
    }
    for file in ["KPI_CpuLoad.txt", "KPI_MemoryUsage.txt"] {
        assert!(result.join(file).is_file(), "{file}");
    }
}

#[test]
fn an_interrupted_recording_can_be_summarised() {
    let dir = TempDir::new().expect("temporary directory");
    let parent = dir.path().join("result");
    let program = Program::start(dir.path(), "", "base_load", &["-t", "60", "--no-memory"]);
    until("a memory row", || {
        directories(&parent).first().is_some_and(|result| {
            fs::read_to_string(result.join("sysMem.csv"))
                .is_ok_and(|text| text.matches('\n').count() > 1)
        })
    });

    program.signal(Signal::INT);
    let output = program.end();

    let err = String::from_utf8_lossy(&output.stderr);
    assert_failure(output.status.code(), &err, &["interrupted by SIGINT"]);
    let result = directories(&parent).remove(0);
    let (code, _, err) = summary(&result);
    let note = "note: the recording failed: interrupted by SIGINT";
    assert_summarised(&result, Some(i32::from(code)), &err, note);
}
