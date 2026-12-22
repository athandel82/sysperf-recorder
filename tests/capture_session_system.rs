//! Acceptance tests of a recording: result directory, columns, rows and timing.

use std::fs;
use std::time::Duration;

use sysperf_recorder::{Clock, ConnectionError};
use tempfile::TempDir;

mod support;

use support::{FakeClock, FakeDevice, lines_of, process_sample, record, sample};

/// The header of `resources/templates/sysStat_template.csv` of the Python tool.
const HEADER: &str = "host_time;marker;uptime;idle;idle_proc;user;nice;system;idle;iowait;irq;\
                      softirq;steal;guest;guest_nice;";

/// The header of `resources/templates/sysMem_template.csv` of the Python tool.
const MEMORY_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;MemTotal;MemFree;MemAvailable;Buffers;Cached;SwapCached;Active;Inactive;\
                             Active_anon;Inactive_anon;Active_file;Inactive_file;Unevictable;Mlocked;SwapTotal;SwapFree;Dirty;Writeback;AnonPages;Mapped;Shmem;Slab;SReclaimable;SUnreclaim;KernelStack;PageTables;\
                             NFS_Unstable;Bounce;WritebackTmp;CommitLimit;Committed_AS;VmallocTotal;VmallocUsed;VmallocChunk;\
                             Unknown_1;Unknown_2;Unknown_3;Unknown_4;Unknown_5;Unknown_6;Unknown_7;Unknown_8;Unknown_9;Unknown_10;\
                             Unknown_11;Unknown_12;Unknown_13;Unknown_14;Unknown_15;Unknown_16;Unknown_17;Unknown_18;Unknown_19;Unknown_20;";

/// The header of `resources/templates/sysProc_template.csv` of the Python tool.
const PROCESS_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;pid;comm;state;ppid;pgrp;session;tty_nr;tpgid;flags;minflt;cminflt;majflt;cmajflt;utime;stime;cutime;cstime;priority;nice;num_threads;itrealvalue;starttime;vsize;rss;rsslim;startcode;endcode;startstack;kstkesp;kstkeip;signal;blocked;sigignore;sigcatch;wchan;nswap;cnswap;exit_signal;processor;rt_priority;policy;delayacct_blkio_ticks;guest_time;cguest_time;start_data;end_data;start_brk;arg_start;arg_end;env_start;env_end;exit_code;";

/// The column `column` of every row of `file` in the only result directory.
fn column(outcome: &support::Outcome, file: &str, column: usize) -> Vec<String> {
    lines_of(&outcome.result().join(file))
        .iter()
        .skip(1)
        .map(|row| row.split(';').nth(column).expect("a column").to_owned())
        .collect()
}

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
        answer("1000.00 500.00\ncpu 1 2 3 4 5 6 7 8 9 10\ncpu0 1 2 3 4\nMemTotal: 1 kB\n"),
        answer("1004.50 502.25\ncpu 11 12 13 14 15 16 17\ncpu0 1 2 3 4\nMemTotal: 1 kB\n"),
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

/// @verifies: REQ-CAP-004 -- asserts response "record in the column idle_proc of each CSV file the
/// idle share of the device since the previous sample in that file"
///
/// STATEMENT: The capture session shall record in the column idle_proc of each CSV file the idle
/// share of the device since the previous sample in that file.
#[test]
fn req_req_cap_004_idle_share() {
    // Given: four cores that were idle for 12 of their 16 seconds
    let dir = TempDir::new().expect("temporary directory");
    let cores = "cpu 1 2 3 4\ncpu0 1\ncpu1 1\ncpu2 1\ncpu3 1\nMemTotal: 1 kB\n";
    let process = |uptime: &str, idle: &str| {
        answer(&format!(
            "{uptime} {idle}\n{}=== processes\n{}",
            cores.replace("MemTotal: 1 kB\n", ""),
            "1 (init) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1000 100\n"
        ))
    };
    // The process samples at 0 and 5 seconds: idle for 16 of 32 core seconds. Since the CPU sample
    // at 4 seconds it would be 4 of 16.
    let device = FakeDevice::new([
        answer(&format!("1000.00 3000.00\n{cores}")),
        answer(&format!("1004.00 3012.00\n{cores}")),
    ])
    .answering(
        "=== processes",
        [process("1000.00", "3000.00"), process("1008.00", "3016.00")],
    );

    // When: two samples are recorded
    let outcome = record(dir.path(), &["-t", "5"], &device, &FakeClock::new());

    // Then: in each file the first row has no idle share, the second the one since the first
    let cpu = column(&outcome, "sysStat.csv", 4);
    let memory = column(&outcome, "sysMem.csv", 4);
    assert_eq!(cpu, ["", "75"]);
    assert_eq!(memory, ["", "75"]);
    let processes = column(&outcome, "sysProc.csv", 4);
    assert_eq!(processes, ["", "50"]);
}

/// @verifies: REQ-CAP-005 -- asserts response "take a CPU sample and a memory sample every 4
/// seconds until the recording time has passed"
///
/// STATEMENT: The capture session shall take a CPU sample and a memory sample every 4 seconds until
/// the recording time has passed.
#[test]
fn req_req_cap_005_sampling_interval() {
    // Given: a device that answers at once
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let device = FakeDevice::new([sample()]);

    // When: 10 seconds are recorded
    let outcome = record(dir.path(), &["-t", "10"], &device, &clock);

    // Then: both files have a row every 4 seconds, and the recording ends after 10
    let cpu = column(&outcome, "sysStat.csv", 0);
    let memory = column(&outcome, "sysMem.csv", 0);
    assert_eq!(cpu, ["03:04:05", "03:04:09", "03:04:13"]);
    assert_eq!(memory, cpu);
    assert_eq!(clock.elapsed(), Duration::from_secs(10));
}

/// @verifies: REQ-CAP-006 -- trigger "a sample fails", asserts response "end the recording with an
/// error and keep the rows already written"
///
/// STATEMENT: If a sample fails, the capture session shall end the recording with an error and keep
/// the rows already written.
#[test]
fn req_req_cap_006_failed_sample() {
    let failure = Err(ConnectionError::CommandFailed {
        host: "this machine".to_owned(),
        status: "exit status: 1".to_owned(),
        message: "gone".to_owned(),
    });
    let no_memory = answer("1004.00 502.00\ncpu 1 2 3 4\ncpu0 1\n");
    // Answers, part of the error, rows written before the failing sample
    for (answers, cause, rows) in [
        (vec![sample(), sample(), failure], "gone", 2),
        (vec![sample(), no_memory], "MemTotal", 1),
    ] {
        // Given: a device whose later sample fails
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let device = FakeDevice::new(answers);

        // When: a longer recording is made
        let outcome = record(dir.path(), &["-t", "60"], &device, &clock);

        // Then: it ends with the error at that sample, and the rows and the path remain
        assert_eq!(outcome.code, 1, "{cause}");
        assert!(outcome.err.contains(cause), "{cause}: {}", outcome.err);
        assert_eq!(outcome.stat_lines().len(), rows + 1, "{cause}");
        let memory = lines_of(&outcome.result().join("sysMem.csv"));
        assert_eq!(memory.len(), rows + 1, "{cause}");
        assert_eq!(outcome.out, format!("{}\n", outcome.result().display()));
        assert_eq!(clock.elapsed(), Duration::from_secs(4 * rows as u64));
    }
}

/// @verifies: REQ-CAP-007 -- asserts response "give sysMem.csv the column names of the Python tool
/// perf_capture"
///
/// STATEMENT: The capture session shall give sysMem.csv the column names of the Python tool
/// perf_capture.
#[test]
fn req_req_cap_007_memory_column_names() {
    // Given: a device that answers
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: one sample is recorded
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: the first line holds the Python tool's column names
    let header = lines_of(&outcome.result().join("sysMem.csv")).remove(0);
    assert_eq!(header, MEMORY_HEADER);
}

/// @verifies: REQ-CAP-008 -- asserts response "one row of sysMem.csv whose columns hold the kernel
/// fields they are named after"
///
/// STATEMENT: The capture session shall write each memory sample as one row of sysMem.csv whose
/// columns hold the kernel fields they are named after.
#[test]
fn req_req_cap_008_memory_sample_row() {
    // Given: a new kernel with fields that have no column, then an old one without MemAvailable
    let new_kernel = "MemTotal: 101 kB\nMemFree: 102 kB\nMemAvailable: 103 kB\nBuffers: 104 kB\n\
        Cached: 105 kB\nSwapCached: 106 kB\nActive: 107 kB\nInactive: 108 kB\nActive(anon): 109 kB\n\
        Inactive(anon): 110 kB\nActive(file): 111 kB\nInactive(file): 112 kB\nUnevictable: 113 kB\n\
        Mlocked: 114 kB\nSwapTotal: 115 kB\nSwapFree: 116 kB\nZswap: 900 kB\nDirty: 117 kB\n\
        Writeback: 118 kB\nAnonPages: 119 kB\nMapped: 120 kB\nShmem: 121 kB\nKReclaimable: 901 kB\n\
        Slab: 122 kB\nSReclaimable: 123 kB\nSUnreclaim: 124 kB\nKernelStack: 125 kB\n\
        PageTables: 126 kB\nNFS_Unstable: 127 kB\nBounce: 128 kB\nWritebackTmp: 129 kB\n\
        CommitLimit: 130 kB\nCommitted_AS: 131 kB\nVmallocTotal: 132 kB\nVmallocUsed: 133 kB\n\
        VmallocChunk: 134 kB\nPercpu: 902 kB\nHugePages_Total:     903\n";
    let old_kernel = "MemTotal: 201 kB\nMemFree: 202 kB\nBuffers: 204 kB\nCached: 205 kB\n\
        SwapCached: 206 kB\nActive: 207 kB\nInactive: 208 kB\nSwapTotal: 215 kB\nSwapFree: 216 kB\n";
    let cpu = "cpu 1 2 3 4\ncpu0 1\n";
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([
        answer(&format!("1000.00 500.00\n{cpu}{new_kernel}")),
        answer(&format!("1004.00 502.00\n{cpu}{old_kernel}")),
    ]);

    // When: two samples are recorded
    let outcome = record(dir.path(), &["-t", "5"], &device, &FakeClock::new());

    // Then: every value is under its column, and Unknown_1 to Unknown_20 are empty
    let lines = lines_of(&outcome.result().join("sysMem.csv"));
    let unknown = ";".repeat(20);
    assert_eq!(
        lines[1..],
        [
            format!(
                "03:04:05;Test_Main;1000.00;500.00;;101;102;103;104;105;106;107;108;109;110;111;112;\
                 113;114;115;116;117;118;119;120;121;122;123;124;125;126;127;128;129;130;131;132;133;\
                 134;{unknown}"
            ),
            format!(
                "03:04:09;Test_Main;1004.00;502.00;50;201;202;;204;205;206;207;208;;;;;;;215;216;;;;;\
                 ;;;;;;;;;;;;;;{unknown}"
            ),
        ]
    );
    let separators = MEMORY_HEADER.matches(';').count();
    assert!(
        lines
            .iter()
            .all(|line| line.matches(';').count() == separators),
        "{lines:?}"
    );
}

/// @verifies: REQ-CAP-009 -- asserts response "write the recording name, the start time and the
/// baseline of the device to testinfo.yaml"
///
/// STATEMENT: The capture session shall write the recording name, the start time and the baseline
/// of the device to testinfo.yaml.
#[test]
fn req_req_cap_009_test_info() {
    // Given: a Debian device, and a recording name that YAML would read as something else
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: a recording is made
    let args = ["-n", "yes: 1", "-t", "1"];
    let outcome = record(dir.path(), &args, &device, &FakeClock::new());

    // Then: testinfo.yaml holds the baseline, the name and the start time, as text
    let text = fs::read_to_string(outcome.result().join("testinfo.yaml")).expect("testinfo.yaml");
    assert_eq!(
        text,
        "baseline: Debian\ntest_name: \"yes: 1\"\ntest_id: \"20260102030405\"\n"
    );
}

/// @verifies: REQ-CAP-010 -- asserts response "write the recorded device, each marker and the
/// outcome of the recording to test.log, each with its time"
///
/// STATEMENT: The capture session shall write the recorded device, each marker and the outcome of
/// the recording to test.log, each with its time.
#[test]
fn req_req_cap_010_recording_log() {
    let failure = Err(ConnectionError::CommandFailed {
        host: "this machine".to_owned(),
        status: "exit status: 1".to_owned(),
        message: "gone\nfor good".to_owned(),
    });
    // Answers, recording time, last line of the log
    for (answers, time, last) in [
        (
            vec![sample()],
            "5",
            "2026-01-02 03:04:10 INFO     Marker: Test_End\n\
             2026-01-02 03:04:10 INFO     Recording ended",
        ),
        (
            vec![sample(), failure],
            "60",
            "2026-01-02 03:04:09 ERROR    Recording failed: this machine: command failed (exit \
             status: 1): gone for good",
        ),
    ] {
        // Given: a device that answers as listed
        let dir = TempDir::new().expect("temporary directory");
        let device = FakeDevice::new(answers);

        // When: a recording is made
        let args = ["-n", "IDLE", "-t", time];
        let outcome = record(dir.path(), &args, &device, &FakeClock::new());

        // Then: the log names the device, the marker and how the recording ended
        let log = fs::read_to_string(outcome.result().join("test.log")).expect("test.log");
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            log,
            format!(
                "2026-01-02 03:04:05 INFO     sysperf-recorder {version}\n\
                 2026-01-02 03:04:05 INFO     Recording: IDLE\n\
                 2026-01-02 03:04:05 INFO     Device: this machine\n\
                 2026-01-02 03:04:05 INFO     Marker: Test_Start\n\
                 2026-01-02 03:04:05 INFO     Marker: Test_Main\n\
                 {last}\n"
            )
        );
    }
}

/// @verifies: REQ-CAP-011 -- trigger "a sample takes so long that sampling times pass", asserts
/// response "state the number of skipped samples in test.log"
///
/// STATEMENT: If a sample takes so long that sampling times pass, the capture session shall state
/// the number of skipped samples in test.log.
#[test]
fn req_req_cap_011_skipped_samples() {
    // Recording time, number of skipped samples, times of the rows
    for (time, skipped, rows) in [
        ("13", 2, &["03:04:05", "03:04:17"][..]),
        ("6", 1, &["03:04:05"][..]),
    ] {
        // Given: a first sample that takes 9 seconds
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let device = FakeDevice::slow(
            &clock,
            [
                (sample(), Duration::from_secs(9)),
                (sample(), Duration::ZERO),
            ],
        );

        // When: a recording is made
        let outcome = record(dir.path(), &["-t", time], &device, &clock);

        // Then: one warning, written after that sample, counts the times it missed
        let log = lines_of(&outcome.result().join("test.log"));
        let warnings: Vec<&String> = log.iter().filter(|line| line.contains("WARNING")).collect();
        assert_eq!(
            warnings,
            [&format!(
                "2026-01-02 03:04:14 WARNING  Samples skipped, the device answered too late: \
                 {skipped} (sysStat.csv, sysMem.csv)"
            )],
            "{time}"
        );
        assert_eq!(column(&outcome, "sysStat.csv", 0), rows, "{time}");
    }
}

/// @verifies: REQ-CAP-012 -- asserts response "give sysProc.csv the column names of the Python tool
/// perf_capture"
///
/// STATEMENT: The capture session shall give sysProc.csv the column names of the Python tool
/// perf_capture.
#[test]
fn req_req_cap_012_process_column_names() {
    // Given: a device that answers
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: a recording is made
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: the first line holds the Python tool's column names
    let header = lines_of(&outcome.result().join("sysProc.csv")).remove(0);
    assert_eq!(header, PROCESS_HEADER);
}

/// @verifies: REQ-CAP-013 -- asserts response "one row of sysProc.csv whose columns hold the kernel
/// fields they are named after"
///
/// STATEMENT: The capture session shall write each process of a process sample as one row of
/// sysProc.csv whose columns hold the kernel fields they are named after.
#[test]
fn req_req_cap_013_process_rows() {
    // Given: three processes: every value distinct, a name with spaces, parentheses and ';', and the
    // line of an old kernel, which ends after its 44th field
    let numbers = |from: u32, to: u32| {
        let words: Vec<String> = (from..=to).map(|n| n.to_string()).collect();
        words.join(" ")
    };
    let processes = format!(
        "7 (worker) S {}\n8 (Web Content) (x;y) R {}\n9 (old) Z {}\n",
        numbers(104, 152),
        numbers(204, 252),
        numbers(304, 344),
    );
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]).answering(
        "=== processes",
        [process_sample("1000.00 500.00", &processes)],
    );

    // When: a recording is made
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: each process of the first sample is a row that holds every value under its column
    let lines = lines_of(&outcome.result().join("sysProc.csv"));
    let fields = |from: u32, to: u32| numbers(from, to).replace(' ', ";");
    let leading = "03:04:05;Test_Start;1000.00;500.00;";
    assert_eq!(lines[0], PROCESS_HEADER);
    assert_eq!(
        lines[1..4],
        [
            format!("{leading};7;worker;S;{};", fields(104, 152)),
            format!("{leading};8;Web Content) (x_y;R;{};", fields(204, 252)),
            format!("{leading};9;old;Z;{};;;;;;;;;", fields(304, 344)),
        ]
    );
    let separators = PROCESS_HEADER.matches(';').count();
    assert!(
        lines
            .iter()
            .all(|line| line.matches(';').count() == separators),
        "{lines:?}"
    );
}

/// @verifies: REQ-CAP-014 -- asserts response "take a process sample every 20 seconds during the
/// recording time"
///
/// STATEMENT: The capture session shall take a process sample every 20 seconds during the recording
/// time.
#[test]
fn req_req_cap_014_process_sampling_interval() {
    // Given: a device that answers at once
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: 60 seconds are recorded
    let outcome = record(dir.path(), &["-t", "60"], &device, &FakeClock::new());

    // Then: the process samples of the recording time are 20 seconds apart
    let lines = lines_of(&outcome.result().join("sysProc.csv"));
    let mut times: Vec<&str> = lines
        .iter()
        .filter(|line| line.split(';').nth(1) == Some("Test_Main"))
        .map(|line| &line[..8])
        .collect();
    assert_eq!(times.len(), 9, "three processes in three samples");
    times.dedup();
    assert_eq!(times, ["03:04:15", "03:04:35", "03:04:55"]);
}
