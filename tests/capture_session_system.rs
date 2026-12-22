//! Acceptance tests of a recording: result directory, columns, rows and timing.

use std::fs;
use std::time::Duration;

use sysperf_recorder::{Clock, ConnectionError};
use tempfile::TempDir;

mod support;

use support::{FakeClock, FakeDevice, record, sample};

/// The header of `resources/templates/sysStat_template.csv` of the Python tool.
const HEADER: &str = "host_time;marker;uptime;idle;idle_proc;user;nice;system;idle;iowait;irq;\
                      softirq;steal;guest;guest_nice;";

fn answer(text: &str) -> Result<String, ConnectionError> {
    Ok(text.to_owned())
}

/// @verifies: REQ-CAP-001 -- asserts response "a new directory named after its start time and its
/// recording name"
///
/// STATEMENT: The capture session shall write each recording to a new directory named after its
/// start time and its recording name.
#[test]
fn req_req_cap_001_result_directory() {
    // Given: a clock at 2026-01-02 03:04:05
    let dir = TempDir::new().expect("temporary directory");
    let args = ["-n", "IDLE", "-t", "1"];
    let device = FakeDevice::new([sample()]);

    // When: two recordings of one name start in the same second
    let first = record(dir.path(), &args, &device, &FakeClock::new());
    let file = dir.path().join("result/20260102030405_IDLE/sysStat.csv");
    let written = fs::read_to_string(&file).expect("the first recording");
    let second = record(dir.path(), &args, &device, &FakeClock::new());

    // Then: the directory has that name, and the second recording does not touch it
    let kept = fs::read_to_string(&file).expect("the first recording");
    assert_eq!(first.code, 0, "{}", first.err);
    assert_eq!(second.code, 1);
    assert_eq!(kept, written);
    assert_eq!(second.results.len(), 1);
}

/// @verifies: REQ-CAP-002 -- asserts response "give sysStat.csv the column names of the Python tool
/// perf_capture"
///
/// STATEMENT: The capture session shall give sysStat.csv the column names of the Python tool
/// perf_capture.
#[test]
fn req_req_cap_002_column_names() {
    // Given: a device that answers
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: one sample is recorded
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: the first line holds the Python tool's column names
    let header = outcome.stat_lines().remove(0);
    assert_eq!(header, HEADER);
}

/// @verifies: REQ-CAP-003 -- asserts response "one row of sysStat.csv that holds one field per
/// column"
///
/// STATEMENT: The capture session shall write each CPU sample as one row of sysStat.csv that holds
/// one field per column.
#[test]
fn req_req_cap_003_cpu_sample_row() {
    // Given: a kernel with ten counters, then one with seven
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([
        answer("1000.00 500.00\ncpu 1 2 3 4 5 6 7 8 9 10\ncpu0 1 2 3 4\n"),
        answer("1004.50 502.25\ncpu 11 12 13 14 15 16 17\ncpu0 1 2 3 4\n"),
    ]);

    // When: two samples are recorded
    let outcome = record(dir.path(), &["-t", "5"], &device, &FakeClock::new());

    // Then: each row holds every value under its column
    let lines = outcome.stat_lines();
    assert_eq!(
        lines[1..],
        [
            "03:04:05;Test_Main;1000.00;500.00;;1;2;3;4;5;6;7;8;9;10;",
            "03:04:09;Test_Main;1004.50;502.25;50;11;12;13;14;15;16;17;;;;",
        ]
    );
    let separators = HEADER.matches(';').count();
    assert!(
        lines
            .iter()
            .all(|line| line.matches(';').count() == separators)
    );
}

/// @verifies: REQ-CAP-004 -- asserts response "record in the column idle_proc the idle share of the
/// device since the previous CPU sample"
///
/// STATEMENT: The capture session shall record in the column idle_proc the idle share of the
/// device since the previous CPU sample.
#[test]
fn req_req_cap_004_idle_share() {
    // Given: four cores that were idle for 12 of their 16 seconds
    let dir = TempDir::new().expect("temporary directory");
    let cores = "cpu 1 2 3 4\ncpu0 1\ncpu1 1\ncpu2 1\ncpu3 1\n";
    let device = FakeDevice::new([
        answer(&format!("1000.00 3000.00\n{cores}")),
        answer(&format!("1004.00 3012.00\n{cores}")),
    ]);

    // When: two samples are recorded
    let outcome = record(dir.path(), &["-t", "5"], &device, &FakeClock::new());

    // Then: the first row has no idle share, the second 75 percent
    let shares: Vec<String> = outcome
        .stat_lines()
        .iter()
        .skip(1)
        .map(|row| row.split(';').nth(4).expect("idle_proc").to_owned())
        .collect();
    assert_eq!(shares, ["", "75"]);
}

/// @verifies: REQ-CAP-005 -- asserts response "take a CPU sample every 4 seconds until the
/// recording time has passed"
///
/// STATEMENT: The capture session shall take a CPU sample every 4 seconds until the recording time
/// has passed.
#[test]
fn req_req_cap_005_sampling_interval() {
    // Given: a device that answers at once
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let device = FakeDevice::new([sample()]);

    // When: 10 seconds are recorded
    let outcome = record(dir.path(), &["-t", "10"], &device, &clock);

    // Then: a sample every 4 seconds, and the recording ends after 10
    let times: Vec<String> = outcome
        .stat_lines()
        .iter()
        .skip(1)
        .map(|row| row.split(';').next().expect("host_time").to_owned())
        .collect();
    assert_eq!(times, ["03:04:05", "03:04:09", "03:04:13"]);
    assert_eq!(clock.elapsed(), Duration::from_secs(10));
}

/// @verifies: REQ-CAP-006 -- trigger "a CPU sample fails", asserts response "end the recording with
/// an error and keep the rows already written"
///
/// STATEMENT: If a CPU sample fails, the capture session shall end the recording with an error and
/// keep the rows already written.
#[test]
fn req_req_cap_006_failed_sample() {
    // Given: a device that answers twice and then fails
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let failure = Err(ConnectionError::CommandFailed {
        host: "this machine".to_owned(),
        status: "exit status: 1".to_owned(),
        message: "gone".to_owned(),
    });
    let device = FakeDevice::new([sample(), sample(), failure]);

    // When: a longer recording is made
    let outcome = record(dir.path(), &["-t", "60"], &device, &clock);

    // Then: it ends with the error at the third sample, and both rows and the path remain
    assert_eq!(outcome.code, 1);
    assert!(outcome.err.contains("gone"), "{}", outcome.err);
    assert_eq!(outcome.stat_lines().len(), 3);
    assert_eq!(outcome.out, format!("{}\n", outcome.result().display()));
    assert_eq!(clock.elapsed(), Duration::from_secs(8));
}
