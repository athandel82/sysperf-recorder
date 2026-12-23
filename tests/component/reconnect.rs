//! Component tests of the wait for a device whose connection is lost; every device is a fake.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sysperf_recorder::{Clock, ConnectionError, DeviceConnection, Host, Interrupt};
use tempfile::TempDir;

use crate::support::{
    FakeClock, FakeDevice, Outcome, PROCESSES, UPTIME_COMMAND, device_output, lines_of,
    local_config, process_sample, record, run_config, sample,
};

fn host() -> String {
    "192.0.2.1".to_owned()
}

fn lost() -> ConnectionError {
    ConnectionError::Lost { host: host() }
}

fn unreachable() -> ConnectionError {
    ConnectionError::Unreachable {
        host: host(),
        cause: "no route".to_owned(),
    }
}

fn time_limit() -> ConnectionError {
    ConnectionError::TimeLimit {
        host: host(),
        limit: Duration::from_secs(30),
    }
}

fn no_exit_status() -> ConnectionError {
    ConnectionError::NoExitStatus { host: host() }
}

/// The messages of the warnings in `test.log` that concern the connection.
fn warnings(outcome: &Outcome) -> Vec<String> {
    lines_of(&outcome.result().join("test.log"))
        .iter()
        .filter_map(|line| line.split_once("WARNING  "))
        .map(|(_, message)| message.to_owned())
        .filter(|message| message.starts_with("Connect"))
        .collect()
}

/// The two warnings of a gap of `seconds` that began with `error`.
fn gap(error: &ConnectionError, seconds: u64) -> Vec<String> {
    vec![
        format!("Connection lost, connecting again: {error}"),
        format!("Connected again after {seconds} s"),
    ]
}

/// Records `args` after `test` from `device` into `<dir>/result`.
fn record_scenario(dir: &Path, args: &[&str], device: &FakeDevice, clock: &FakeClock) -> Outcome {
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    let mut all = vec!["test"];
    all.extend(args);
    run_config(dir, &local_config(dir), &all, &connect, clock)
}

#[test]
fn only_a_lost_connection_is_waited_for() {
    let failed = ConnectionError::CommandFailed {
        host: host(),
        status: "exit status: 1".to_owned(),
        message: "gone".to_owned(),
    };
    let refused = ConnectionError::CommandRefused {
        host: host(),
        cause: "no".to_owned(),
    };
    let start = ConnectionError::Start {
        host: host(),
        cause: "adb: not found".to_owned(),
    };
    for (error, is_loss) in [
        (lost(), true),
        (unreachable(), true),
        (no_exit_status(), true),
        (time_limit(), true),
        (failed, false),
        (refused, false),
        (start, false),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let device = FakeDevice::new([sample(), Err(error.clone()), sample()])
            .running(&clock, 1000.0)
            .reconnecting([Ok(true)]);

        let outcome = record(dir.path(), &["-t", "9"], &device, &clock);

        if is_loss {
            assert_eq!(outcome.code, 0, "{error}: {}", outcome.err);
            assert_eq!(warnings(&outcome), gap(&error, 0));
        } else {
            assert_eq!(outcome.code, 1, "{error}");
            assert_eq!(outcome.err, format!("error: {error}\n"));
            assert_eq!(warnings(&outcome), Vec::<String>::new(), "{error}");
        }
    }
}

#[test]
fn a_command_that_fails_again_on_a_working_connection_ends_the_recording() {
    for (error, waits) in [
        (time_limit(), false),
        (no_exit_status(), false),
        (lost(), true),
        (unreachable(), true),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let first = time_limit();
        let answers = [sample(), Err(first.clone()), Err(error.clone()), sample()];
        let device = FakeDevice::new(answers)
            .running(&clock, 1000.0)
            .reconnecting([Ok(true)]);

        let outcome = record(dir.path(), &["-t", "20"], &device, &clock);

        if waits {
            assert_eq!(outcome.code, 0, "{error}: {}", outcome.err);
            assert_eq!(warnings(&outcome), gap(&first, 5), "{error}");
        } else {
            assert_eq!(outcome.err, format!("error: {error}\n"));
            assert_eq!(clock.elapsed(), Duration::from_secs(4), "{error}");
            assert_eq!(warnings(&outcome), gap(&first, 0)[..1], "{error}");
        }
    }
}

#[test]
fn an_error_that_waiting_cannot_heal_ends_the_wait_at_once() {
    let interrupt = Interrupt::default();
    interrupt.trigger();
    let interrupted = interrupt.check().expect_err("a triggered interrupt");
    let file = || PathBuf::from("known_hosts");
    let changed = ConnectionError::ChangedHostKey {
        host: host(),
        file: file(),
    };
    let unknown = ConnectionError::UnknownHostKey {
        host: host(),
        fingerprint: "SHA256:abc".to_owned(),
    };
    let known_hosts = ConnectionError::KnownHosts {
        file: file(),
        cause: "unreadable".to_owned(),
    };
    let refused = ConnectionError::LoginRefused {
        host: host(),
        username: "root".to_owned(),
        skipped_keys: Vec::new(),
    };
    for (error, is_final) in [
        (interrupted.into(), true),
        (changed, true),
        (unknown, true),
        (known_hosts, true),
        // A device that is starting refuses logins.
        (refused, false),
    ] {
        let error: ConnectionError = error;
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let device = FakeDevice::new([sample(), Err(lost()), sample()])
            .running(&clock, 1000.0)
            .reconnecting([Err(error.clone()), Ok(true)]);

        let outcome = record(dir.path(), &["-t", "20"], &device, &clock);

        if is_final {
            assert_eq!(outcome.err, format!("error: {error}\n"));
            assert_eq!(clock.elapsed(), Duration::from_secs(4), "{error}");
        } else {
            assert_eq!(outcome.code, 0, "{error}: {}", outcome.err);
            assert_eq!(warnings(&outcome), gap(&lost(), 5), "{error}");
        }
    }
}

#[test]
fn without_a_connection_to_make_anew_the_first_error_ends_the_recording() {
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let device = FakeDevice::new([sample(), Err(lost()), sample()]).reconnecting([Ok(false)]);

    let outcome = record(dir.path(), &["-t", "20"], &device, &clock);

    assert_eq!(outcome.err, format!("error: {}\n", lost()));
    assert_eq!(clock.elapsed(), Duration::from_secs(4));
    assert_eq!(warnings(&outcome), Vec::<String>::new());
}

#[test]
fn a_restart_is_noticed_since_the_last_sample_of_either_kind() {
    let restarted = "error: the device restarted while the connection was lost\n";
    let attempts = |failed: usize| {
        let mut attempts = vec![Err(lost()); failed];
        attempts.push(Ok(true));
        attempts
    };
    let young = sample().map(|text| text.replacen("1000.00", "20.00", 1));
    // CPU samples, failed attempts, uptime after the gap
    for (samples, failed, uptime) in [
        // Up for 20 s, lost 4 s later for 60 s, and since 40 s up again: more than before the gap.
        (vec![young, Err(lost()), sample()], 12, "40.00 1.00\n"),
        // Only the process sample of `Test_Start` came before.
        (vec![Err(lost()), sample()], 0, "3.00 1.00\n"),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let device = FakeDevice::new(samples)
            .with_uptimes([Ok(uptime.to_owned())])
            .reconnecting(attempts(failed));

        let outcome = record(dir.path(), &["-t", "120"], &device, &FakeClock::new());

        assert_eq!(outcome.err, restarted, "{uptime}");
    }
}

#[test]
fn the_uptime_is_compared_with_that_of_the_last_sample_not_an_earlier_one() {
    let dir = TempDir::new().expect("temporary directory");
    // The process sample of `Test_Start` says 1000 s, the CPU sample after it 20 s.
    let young = sample().map(|text| text.replacen("1000.00", "20.00", 1));
    let device = FakeDevice::new([young, Err(lost()), sample()])
        .with_uptimes([Ok("24.00 1.00\n".to_owned())])
        .reconnecting([Ok(true)]);

    let outcome = record(dir.path(), &["-t", "9"], &device, &FakeClock::new());

    assert_eq!(outcome.code, 0, "{}", outcome.err);
}

#[test]
fn before_the_first_sample_no_uptime_is_asked_for() {
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let device = FakeDevice::new([sample()])
        .answering("/etc/issue", [Err(lost()), Ok("Debian\n".to_owned())])
        .reconnecting([Ok(true)]);

    let outcome = record(dir.path(), &["-t", "1"], &device, &clock);

    assert_eq!(outcome.code, 0, "{}", outcome.err);
    assert!(!device.commands().iter().any(|one| one == UPTIME_COMMAND));
    let info = lines_of(&outcome.result().join("testinfo.yaml"));
    assert_eq!(info[0], "baseline: Debian");
}

#[test]
fn a_slow_answer_before_the_gap_is_no_restart() {
    let slow = Duration::from_secs(20);
    // Whether the slow answer is that of a CPU sample or of a process sample; its uptime, 1000 s,
    // is read at its end.
    for of_cpu in [true, false] {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let device = if of_cpu {
            let processes = || process_sample("980.00 500.00", PROCESSES);
            FakeDevice::slow(&clock, [(sample(), slow), (sample(), Duration::ZERO)])
                .answering("=== processes", [processes(), Err(lost()), processes()])
        } else {
            FakeDevice::new([Err(lost()), sample()]).delaying(&clock, "=== processes", slow)
        };
        let device = device.running(&clock, 980.0).reconnecting([Ok(true)]);

        let outcome = record(dir.path(), &["-t", "30"], &device, &clock);

        assert_eq!(outcome.code, 0, "{of_cpu}: {}", outcome.err);
        assert_eq!(warnings(&outcome).len(), 2, "{of_cpu}");
    }
}

#[test]
fn a_loss_in_the_memory_of_a_snapshot_costs_no_row_of_it() {
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let processes: String = (1..=25)
        .map(|pid| format!("{pid} (p) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n"))
        .collect();
    let second_group = device_output("for pid in 21 22 23 24 25; do cat /proc/$pid/smaps; done");
    let device = FakeDevice::new([sample()])
        .running(&clock, 1000.0)
        .answering(
            "=== processes",
            [process_sample("1000.00 500.00", &processes)],
        )
        .answering("for pid in 21 ", [Err(lost()), Ok(second_group)])
        .reconnecting([Err(lost()), Ok(true)]);

    let outcome = record(dir.path(), &["-t", "1"], &device, &clock);

    assert_eq!(outcome.code, 0, "{}", outcome.err);
    assert_eq!(warnings(&outcome), gap(&lost(), 5));
    let rows = lines_of(&outcome.result().join("sysSmaps.csv"));
    assert_eq!(rows.len(), 1 + 2 * 25);
    // The time of the process sample, also after the gap.
    assert!(
        rows[1..26].iter().all(|row| row.starts_with("03:04:05;")),
        "{rows:?}"
    );
}

#[test]
fn a_loss_in_an_activity_repeats_it() {
    // Scenario, its option, part of its command, output of the repeated command
    for (args, part, output) in [
        (&["top_compare"][..], "top -b", "top - again\n"),
        (
            &["fsread_stress", "--file", "/data/file"][..],
            "drop_caches",
            "",
        ),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let device = FakeDevice::new([sample()])
            .running(&clock, 1000.0)
            .answering(part, [Err(lost()), Ok(output.to_owned())])
            .delaying(&clock, part, Duration::from_secs(1))
            .reconnecting([Ok(true)]);
        let mut all = args.to_vec();
        all.extend(["-t", "3"]);

        let outcome = record_scenario(dir.path(), &all, &device, &clock);

        assert_eq!(outcome.code, 0, "{part}: {}", outcome.err);
        assert_eq!(warnings(&outcome), gap(&lost(), 1), "{part}");
        if part == "top -b" {
            // The time of the CPU sample, not that of the repeated command.
            let top = lines_of(&outcome.result().join("top.txt"));
            assert_eq!(top, ["=== 03:04:05", "top - again"]);
        }
    }
}
