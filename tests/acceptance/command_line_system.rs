//! Acceptance tests of the command line: the test command, its messages and exit codes.

use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use rustix::process::Signal;
use sysperf_recorder::{
    Clock, ConnectOptions, ConnectionError, DeviceConnection, Host, dlt_receiver,
};
use tempfile::TempDir;

use crate::program;
use crate::support;

use program::{Program, first_in_path, until};
use support::{
    FakeClock, FakeDevice, Outcome, directories, fake_program, lines_of, local_config, record,
    run_args, run_config, run_dlt, sample, ssh_config,
};

/// The time and the marker of the rows of `file`, each once.
fn phases(outcome: &Outcome, file: &str) -> Vec<String> {
    let mut phases: Vec<String> = lines_of(&outcome.result().join(file))
        .iter()
        .skip(1)
        .map(|row| {
            let mut fields = row.split(';');
            let time = fields.next().expect("the time");
            format!("{time} {}", fields.next().expect("the marker"))
        })
        .collect();
    phases.dedup();
    phases
}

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

/// @verifies: REQ-CLI-007 -- trigger "the summary command is given", asserts response "print the
/// path of each KPI file written for the named result directory"
///
/// STATEMENT: When the summary command is given, the command line shall print the path of each KPI
/// file written for the named result directory.
#[test]
fn req_req_cli_007_summary_of_a_recording() {
    // Given: a recording that holds an older, longer KPI file
    let dir = TempDir::new().expect("temporary directory");
    let memory = "MemTotal: 2048000 kB\nMemFree: 1024000 kB\nMemAvailable: 1536000 kB\n";
    let answer = sample().map(|text| {
        let cpu = text.split("MemTotal").next().expect("the CPU part");
        format!("{cpu}{memory}")
    });
    let device = FakeDevice::new([answer]);
    let directory = record(dir.path(), &["-t", "5"], &device, &FakeClock::new())
        .result()
        .to_owned();
    let cpu = directory.join("KPI_CpuLoad.txt");
    fs::write(&cpu, "old\n".repeat(99)).expect("own directory");
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        panic!("a summary needs no device")
    };

    // When: the summary command is given
    let named = directory.to_str().expect("UTF-8 path");
    let (code, out, err) = run_args(&["summary", named], &connect, &FakeClock::new());

    // Then: the output is the paths of the files, and the old one is replaced
    let paths: String = [
        "KPI_CpuLoad.txt",
        "KPI_MemoryUsage.txt",
        "KPI_ProcTop.txt",
        "KPI_MemoryTop_HeapTotal.txt",
        "KPI_MemoryTop_HeapDelta.txt",
        "KPI_MemoryTop_AnonTotal.txt",
        "KPI_MemoryTop_AnonDelta.txt",
        "KPI_MemoryTop_Total.txt",
        "CpuLoad2.txt",
        "CpuLoad2.png",
        "Memory.txt",
        "Memory.png",
        "report-memory-available.svg",
        "report.md",
    ]
    .map(|name| format!("{}\n", directory.join(name).display()))
    .concat();
    assert_eq!((code, out, err.as_str()), (0, paths, ""));
    assert_eq!(lines_of(&cpu).len(), 2);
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

/// The scenarios, each with the arguments it needs.
const SCENARIOS: [&[&str]; 5] = [
    &["base_load"],
    &["short"],
    &["top_compare"],
    &["fsread_stress", "--file", "/data/file"],
    &["startup"],
];

/// Records `args` after `test` from a device on which a read of a file takes a second.
fn record_scenario(dir: &std::path::Path, args: &[&str], clock: &FakeClock) -> Outcome {
    let device = FakeDevice::new([sample()]).delaying(clock, "drop_caches", Duration::from_secs(1));
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    let mut all = vec!["test"];
    all.extend(args);
    run_config(dir, &local_config(dir), &all, &connect, clock)
}

/// @verifies: REQ-CLI-004 -- asserts response "record every scenario as a snapshot marked
/// Test_Start, the recording time marked Test_Main and a snapshot marked Test_End"
///
/// STATEMENT: The command line shall record every scenario as a snapshot marked Test_Start, the
/// recording time marked Test_Main and a snapshot marked Test_End.
#[test]
fn req_req_cli_004_phases_of_a_scenario() {
    for scenario in SCENARIOS {
        // Given: a device that answers
        let dir = TempDir::new().expect("temporary directory");
        let mut args = scenario.to_vec();
        args.extend(["-t", "20"]);

        // When: the scenario is recorded for 20 seconds
        let outcome = record_scenario(dir.path(), &args, &FakeClock::new());

        // Then: a snapshot, the recording time and a snapshot, each with its marker
        let processes = phases(&outcome, "sysProc.csv");
        assert_eq!(
            processes,
            [
                "03:04:05 Test_Start",
                "03:04:15 Test_Main",
                "03:04:25 Test_End",
            ],
            "{scenario:?}"
        );
        let cpu = phases(&outcome, "sysStat.csv");
        assert_eq!(cpu.len(), 5, "{scenario:?}: {cpu:?}");
        assert!(cpu.iter().all(|row| row.ends_with("Test_Main")), "{cpu:?}");
    }
}

#[test]
fn the_scenarios_record_for_360_seconds_under_their_name() {
    for (scenario, name) in [
        (SCENARIOS[2], "_TOP_COMPARE"),
        (SCENARIOS[3], "_FSREAD_STRESS"),
        (SCENARIOS[4], "_STARTUP"),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();

        let outcome = record_scenario(dir.path(), scenario, &clock);

        assert_eq!(outcome.code, 0, "{}", outcome.err);
        assert_eq!(sysperf_recorder::Clock::elapsed(&clock).as_secs(), 360);
        let found = outcome.result().display().to_string();
        assert!(found.ends_with(name), "{found}");
    }
}

#[test]
fn a_file_is_required_for_fsread_stress_and_refused_for_the_others() {
    for args in [
        &["fsread_stress"][..],
        &["base_load", "--file", "/data/file"],
        &["short", "-f", "/data/file"],
        &["top_compare", "--file", "/data/file"],
        &["startup", "--file", "/data/file"],
    ] {
        let dir = TempDir::new().expect("temporary directory");

        let outcome = record_scenario(dir.path(), args, &FakeClock::new());

        assert_eq!(outcome.code, 2, "{args:?}");
        assert!(outcome.err.contains("--file"), "{}", outcome.err);
        assert!(outcome.err.contains("Usage"), "{}", outcome.err);
        assert_eq!(outcome.out, "", "{args:?}");
        assert!(outcome.results.is_empty(), "{args:?}");
    }
}

/// @verifies: REQ-CLI-005 -- trigger "the scenario short is given without a recording time", asserts
/// response "record base_load for 40 seconds"
///
/// STATEMENT: When the scenario short is given without a recording time, the command line shall
/// record base_load for 40 seconds.
#[test]
fn req_req_cli_005_scenario_short() {
    // Given: a device that answers at once
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let device = FakeDevice::new([sample()]);
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };

    // When: the scenario short is given without a time and a name
    let config = local_config(dir.path());
    let outcome = run_config(dir.path(), &config, &["test", "short"], &connect, &clock);

    // Then: what base_load records in 40 seconds is recorded, under the name SHORT
    let other = TempDir::new().expect("temporary directory");
    let base_load = record(other.path(), &["-t", "40"], &device, &FakeClock::new());
    for file in ["sysStat.csv", "sysMem.csv", "sysProc.csv", "sysSmaps.csv"] {
        let recorded = lines_of(&outcome.result().join(file));
        assert_eq!(recorded, lines_of(&base_load.result().join(file)), "{file}");
    }
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    assert_eq!(sysperf_recorder::Clock::elapsed(&clock).as_secs(), 40);
    let name = outcome.result().display().to_string();
    assert!(name.ends_with("_SHORT"), "{name}");
    assert_eq!(
        phases(&outcome, "sysProc.csv"),
        [
            "03:04:05 Test_Start",
            "03:04:15 Test_Main",
            "03:04:35 Test_Main",
            "03:04:45 Test_End",
        ]
    );
}

#[test]
fn a_given_time_replaces_the_default_of_short() {
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(FakeDevice::new([sample()])))
    };

    let config = local_config(dir.path());
    let args = ["test", "short", "-t", "7"];
    let outcome = run_config(dir.path(), &config, &args, &connect, &clock);

    assert_eq!(outcome.code, 0, "{}", outcome.err);
    assert_eq!(sysperf_recorder::Clock::elapsed(&clock).as_secs(), 7);
}

#[test]
fn wrong_arguments_exit_with_2_and_a_usage_text() {
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(FakeDevice::new([sample()])))
    };
    for args in [
        &[][..],
        &["test", "nothing"],
        &["summary"],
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
    assert!(out.contains("summary"), "{out}");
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

/// @verifies: REQ-CLI-006 -- trigger "a recording without process memory is requested", asserts
/// response "skip the process memory samples of the scenario"
///
/// STATEMENT: When a recording without process memory is requested, the command line shall skip the
/// process memory samples of the scenario.
#[test]
fn req_req_cli_006_without_process_memory() {
    for (args, markers) in [
        (&["-t", "1", "--no-memory"][..], &[][..]),
        (&["-t", "1"][..], &["Test_Start", "Test_End"][..]),
    ] {
        // Given: a device that answers
        let dir = TempDir::new().expect("temporary directory");
        let device = FakeDevice::new([sample()]);

        // When: base_load is recorded
        let outcome = record(dir.path(), args, &device, &FakeClock::new());

        // Then: with the option no process memory is read and only the column names are written
        let rows = phases(&outcome, "sysSmaps.csv");
        let found: Vec<&str> = rows
            .iter()
            .map(|row| row.split(' ').nth(1).expect("a marker"))
            .collect();
        assert_eq!(found, markers, "{args:?}");
        let commands = device.commands();
        let asked = commands.iter().filter(|one| one.contains("smaps")).count();
        assert_eq!(asked, markers.len(), "{commands:?}");
        assert_eq!(outcome.code, 0, "{}", outcome.err);
    }
}

#[test]
fn an_ignored_signal_stays_ignored() {
    // As under `nohup` or in the background job of a script, with a device command that waits.
    let dir = TempDir::new().expect("temporary directory");
    let wait =
        "touch waiting; until [ -e go ]; do sleep 0.01; done; PATH=${PATH#*:} exec cat \"$@\"";
    let before = format!(
        "{} trap '' HUP INT TERM;",
        first_in_path(&fake_program(dir.path(), "cat", wait))
    );
    let program = Program::start(
        dir.path(),
        &before,
        "base_load",
        &["-t", "1", "--no-memory"],
    );
    until("the command waits", || dir.path().join("waiting").exists());

    for signal in [Signal::HUP, Signal::INT, Signal::TERM] {
        program.signal(signal);
    }
    fs::write(dir.path().join("go"), "").expect("writable test directory");
    let output = program.end();

    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{err}");
}

/// The local time of the shell in the time zone of `ZONE`, in the form of a result directory.
fn shell_time() -> String {
    let output = Command::new("sh")
        .args(["-c", &format!("{ZONE} date +%Y%m%d%H%M%S")])
        .output()
        .expect("a shell");
    String::from_utf8(output.stdout)
        .expect("a date")
        .trim_end()
        .to_owned()
}

/// Shell text that sets a time zone no machine is likely to use.
const ZONE: &str = "TZ=TST-5:17; export TZ;";

#[test]
fn a_recording_takes_its_time_and_carries_the_local_time() {
    let dir = TempDir::new().expect("temporary directory");
    let before = shell_time();
    let start = Instant::now();

    let output = Program::start(dir.path(), ZONE, "base_load", &["-t", "1", "--no-memory"]).end();

    let taken = start.elapsed();
    let after = shell_time();
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{err}");
    assert!(taken >= Duration::from_secs(1), "{taken:?}");
    let result = directories(&dir.path().join("result")).remove(0);
    let name = result.file_name().expect("a name").to_string_lossy();
    let started = name.split('_').next().expect("the start time");
    assert!(
        (before.as_str()..=after.as_str()).contains(&started),
        "{before} {started} {after}"
    );
}

#[test]
fn a_local_command_that_cannot_be_started_is_an_error() {
    let dir = TempDir::new().expect("temporary directory");

    // No `sh` in the search path of the program.
    let program = Program::start(
        dir.path(),
        "PATH=/nonexistent; export PATH;",
        "base_load",
        &["-t", "1"],
    );
    let output = program.end();

    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    let message = "error: this machine: cannot run a command: ";
    assert!(err.starts_with(message), "{err}");
}

/// A configuration that records an ADB device into `<dir>/result`.
fn adb_config(dir: &std::path::Path) -> String {
    local_config(dir).replace("local", "adb")
}

/// A device that has just restarted whenever it is asked for its uptime after `reboot`.
fn restarting_device() -> FakeDevice {
    FakeDevice::new([sample()])
        .with_uptimes([Ok("900.00 1.00\n".to_owned()), Ok("1.00 1.00\n".to_owned())])
        .answering("reboot", [Ok(String::new())])
}

/// @verifies: REQ-CLI-008 -- trigger "the scenario startup is given for an SSH or ADB device",
/// asserts response "restart the device before the recording"
///
/// STATEMENT: When the scenario startup is given for an SSH or ADB device, the command line shall
/// restart the device before the recording.
#[test]
fn req_req_cli_008_scenario_startup() {
    for config in [ssh_config, adb_config] {
        for (scenario, before_recording, memory) in [
            (
                "startup",
                &["cat /proc/uptime", "reboot", "cat /proc/uptime"][..],
                &["Test_End"][..],
            ),
            ("base_load", &[], &["Test_Start", "Test_End"]),
        ] {
            // Given: an SSH or ADB device that restarts when it is told to
            let dir = TempDir::new().expect("temporary directory");
            let device = restarting_device();
            let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
                Ok(Box::new(device.clone()))
            };

            // When: the scenario is given
            let config = config(dir.path());
            let args = ["test", scenario, "-t", "1"];
            let outcome = run_config(dir.path(), &config, &args, &connect, &FakeClock::new());

            // Then: only startup restarts the device, once and before the first command of the
            // recording, and leaves the process memory out of the first snapshot
            assert_eq!((outcome.code, outcome.err.as_str()), (0, ""), "{config}");
            let commands = device.commands();
            let first = commands
                .iter()
                .position(|command| command.contains("/etc/issue"))
                .expect("a recording");
            assert_eq!(commands[..first], *before_recording, "{config}");
            let reboots = commands.iter().filter(|one| one.contains("reboot")).count();
            assert_eq!(reboots, usize::from(scenario == "startup"), "{config}");
            let rows = phases(&outcome, "sysSmaps.csv");
            let markers: Vec<&str> = rows
                .iter()
                .map(|row| row.split(' ').nth(1).expect("a marker"))
                .collect();
            assert_eq!(markers, memory, "{config}");
        }
    }
}

/// @verifies: REQ-CLI-009 -- trigger "the scenario startup is given for the machine the program
/// runs on", asserts response "print a note on standard error that the machine is not restarted"
///
/// STATEMENT: When the scenario startup is given for the machine the program runs on, the command
/// line shall print a note on standard error that the machine is not restarted.
#[test]
fn req_req_cli_009_startup_of_this_machine() {
    // Given: a local connection, faked, so that no test can restart the machine it runs on
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let device = restarting_device();
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };

    // When: the scenario startup is given
    let config = local_config(dir.path());
    let args = ["test", "startup", "-t", "1"];
    let outcome = run_config(dir.path(), &config, &args, &connect, &clock);

    // Then: the note says so, nothing was restarted, and the recording started at once
    assert_eq!(
        outcome.err,
        "note: this machine is not restarted; the recording starts now\n"
    );
    assert_eq!(outcome.code, 0);
    let commands = device.commands();
    assert!(
        !commands.iter().any(|one| one.contains("reboot")),
        "{commands:?}"
    );
    assert_eq!(phases(&outcome, "sysStat.csv"), ["03:04:05 Test_Main"]);
    assert_eq!(clock.elapsed(), Duration::from_secs(1));
}

#[test]
fn startup_checks_the_name_and_the_result_directory_before_the_restart() {
    // With the start time one byte more than a file system takes.
    let long = "X".repeat(241);
    for (name, result_dir, cause) in [
        ("a/b", None, "'a/b'"),
        // Not even root can create a directory in /proc.
        ("X", Some("/proc"), "/proc"),
        (&long, None, "File name too long"),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let device = restarting_device();
        let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
            Ok(Box::new(device.clone()))
        };
        let config = match result_dir {
            None => ssh_config(dir.path()),
            Some(parent) => {
                format!("host:\n  name: 192.0.2.1\n  username: root\nresult_dir: {parent}\n")
            }
        };

        let args = ["test", "startup", "-n", name];
        let outcome = run_config(dir.path(), &config, &args, &connect, &FakeClock::new());

        assert_eq!(outcome.code, 1, "{name}");
        assert!(outcome.err.contains(cause), "{}", outcome.err);
        assert_eq!(device.commands(), [""; 0], "{name}");
        assert!(outcome.results.is_empty(), "{:?}", outcome.results);
    }
}

#[test]
fn a_missing_dlt_program_costs_no_restart_and_leaves_no_directory() {
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    let options = ConnectOptions {
        dlt_receive: "/none/dlt-receive".into(),
        ..ConnectOptions::default()
    };
    let file = dir.path().join("config.yaml");
    fs::write(&file, ssh_config(dir.path())).expect("writable test directory");
    let file = file.to_str().expect("UTF-8 path");

    let (code, _, err) = run_dlt(
        &["test", "startup", "--dlt", "-c", file],
        &connect,
        &|host| dlt_receiver(host, &options),
        &FakeClock::new(),
    );

    assert_eq!(code, 1);
    assert!(err.contains("dlt-receive: No such file"), "{err}");
    assert_eq!(device.commands(), [""; 0]);
    assert!(directories(&dir.path().join("result")).is_empty());
}

#[test]
fn dlt_with_another_scenario_is_a_usage_error() {
    for scenario in ["base_load", "short", "top_compare", "fsread_stress"] {
        let (code, _, err) = run_args(
            &["test", scenario, "--dlt"],
            &|_| panic!("no device is needed"),
            &FakeClock::new(),
        );

        assert_eq!(code, 2, "{scenario}: {err}");
        assert!(
            err.contains("--dlt is only for the scenario startup"),
            "{err}"
        );
        assert!(err.contains("Usage:"), "{err}");
    }
}

/// The names of the KPI files in `directory`, sorted.
fn kpi_files(directory: &std::path::Path) -> Vec<String> {
    directories(directory)
        .iter()
        .map(|file| {
            let name = file.file_name().expect("a name");
            name.to_string_lossy().into_owned()
        })
        .filter(|name| name.starts_with("KPI_"))
        .collect()
}

/// @verifies: REQ-CLI-010 -- trigger "a recording ends without an error", asserts response "write
///     the KPI files of the recording into its result directory"
///
/// STATEMENT: When a recording ends without an error, the command line shall write the KPI files of
/// the recording into its result directory.
#[test]
fn req_req_cli_010_summary_after_a_recording() {
    // Given: a device that answers
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: a recording succeeds
    let outcome = record(dir.path(), &["-t", "5"], &device, &FakeClock::new());

    // Then: its KPI files are in its result directory, and only the directory is printed
    assert_eq!((outcome.code, outcome.err.as_str()), (0, ""));
    assert_eq!(
        kpi_files(outcome.result()),
        [
            "KPI_CpuLoad.txt",
            "KPI_MemoryTop_AnonDelta.txt",
            "KPI_MemoryTop_AnonTotal.txt",
            "KPI_MemoryTop_HeapDelta.txt",
            "KPI_MemoryTop_HeapTotal.txt",
            "KPI_MemoryTop_Total.txt",
            "KPI_MemoryUsage.txt",
            "KPI_ProcTop.txt",
        ]
    );
    assert_eq!(lines_of(&outcome.result().join("KPI_CpuLoad.txt")).len(), 2);
    assert_eq!(outcome.out, format!("{}\n", outcome.result().display()));
}

/// @verifies: REQ-CLI-011 -- trigger "a failed or incomplete recording is summarised", asserts
///     response "print a note on standard error that the recording failed or is incomplete"
///
/// STATEMENT: When a failed or incomplete recording is summarised, the command line shall print a
/// note on standard error that the recording failed or is incomplete.
#[test]
fn req_req_cli_011_note_on_an_unsuccessful_recording() {
    let incomplete = "the recording is incomplete: test.log does not say how it ended";
    // The last line of test.log, and the note about it
    for (end, note) in [
        (
            "2026-01-02 03:04:05 ERROR    Recording failed: interrupted by SIGINT\n",
            "the recording failed: interrupted by SIGINT",
        ),
        ("", incomplete),
        ("2026-01-02 03:04:05 INFO     Recording en", incomplete),
        (
            "2026-01-02 03:04:05 INFO     Recording: Recording ended\n",
            incomplete,
        ),
    ] {
        // Given: a recording whose log does not end with its success, without KPI files
        let dir = TempDir::new().expect("temporary directory");
        let device = FakeDevice::new([sample()]);
        let outcome = record(dir.path(), &["-t", "5"], &device, &FakeClock::new());
        let directory = support::kpi::without_kpi_files(outcome.result());
        let log = directory.join("test.log");
        let mut lines = lines_of(&log);
        let last = lines.pop().expect("a last line");
        assert!(last.ends_with("Recording ended"), "{last}");
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        fs::write(&log, text + end).expect("own directory");

        // When: it is summarised
        let (code, _, err) = support::kpi::summary(&directory);

        // Then: one note says so, and the KPI files are written
        assert_eq!((code, err), (0, format!("note: {note}\n")));
        assert!(directory.join("KPI_CpuLoad.txt").exists());
    }
}

#[test]
fn a_summary_that_fails_after_a_good_recording_fails_the_command() {
    // Claims: none (internal contract)
    let dir = TempDir::new().expect("temporary directory");
    let answer = sample().map(|text| text.replace("MemFree", "MemNone"));
    let device = FakeDevice::new([answer]);

    let outcome = record(dir.path(), &["-t", "5"], &device, &FakeClock::new());

    assert_eq!(outcome.code, 1, "{}", outcome.err);
    assert_eq!(outcome.err.lines().count(), 1, "{}", outcome.err);
    assert!(outcome.err.starts_with("error: "), "{}", outcome.err);
    assert!(outcome.err.contains("sysMem.csv"), "{}", outcome.err);
    assert_eq!(outcome.out, format!("{}\n", outcome.result().display()));
    let log = lines_of(&outcome.result().join("test.log"));
    let last = log.last().expect("a last line");
    assert!(last.ends_with("Recording ended"), "{last}");
    assert!(kpi_files(outcome.result()).is_empty());
}

#[test]
fn a_failed_recording_is_not_summarised() {
    // Claims: none (internal contract)
    let dir = TempDir::new().expect("temporary directory");
    let failure = Err(ConnectionError::CommandFailed {
        host: "this machine".to_owned(),
        status: "exit status: 1".to_owned(),
        message: "gone".to_owned(),
    });
    let device = FakeDevice::new([sample(), failure]);

    let outcome = record(dir.path(), &["-t", "9"], &device, &FakeClock::new());

    assert_eq!(outcome.code, 1, "{}", outcome.err);
    assert_eq!(outcome.err.lines().count(), 1, "{}", outcome.err);
    assert!(outcome.err.contains("gone"), "{}", outcome.err);
    assert!(kpi_files(outcome.result()).is_empty());
}

/// @verifies: REQ-CLI-012 -- trigger "the compare command is given", asserts response "print the
///     path of the comparison written for the two named result directories"
#[test]
fn compare_prints_the_path_of_the_comparison() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let (before, after) = (dir.path().join("before"), dir.path().join("after"));
    support::report::Recording::idle(101).write(&before);
    support::report::Recording::idle(101).write(&after);
    let files = |directory: &std::path::Path| {
        let mut files: Vec<_> = support::directories(directory)
            .into_iter()
            .map(|file| (file.clone(), std::fs::read(file).expect("a file")))
            .collect();
        files.sort();
        files
    };
    let earlier = files(&before);

    let (code, out, err) = crate::compare_support::run_compare(&before, &after, &[]);

    assert_eq!(code, 0, "{err}");
    let written = after.join("comparison.md");
    assert_eq!(out, format!("{}\n", written.display()));
    assert!(written.is_file());
    assert_eq!(files(&before), earlier);
    assert_eq!(
        err,
        "note: Nothing got worse: No compared figure got worse beyond its limit.\n"
    );
}
