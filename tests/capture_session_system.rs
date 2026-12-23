//! Acceptance tests of a recording: result directory, columns, rows and timing.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rustix::process::Signal;
use sysperf_recorder::{Clock, ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

#[path = "support/program.rs"]
mod program;
mod support;

use program::{Program, first_in_path, until};
use support::{
    FakeClock, FakeDevice, directories, fake_program, lines_of, local_config, process_sample,
    record, run_args, run_config, sample,
};

/// The header of `resources/templates/sysStat_template.csv` of the Python tool.
const PYTHON_STAT_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;user;nice;system;idle;iowait;irq;\
                      softirq;steal;guest;guest_nice;";

/// The header of `resources/templates/sysMem_template.csv` of the Python tool.
const PYTHON_MEMORY_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;MemTotal;MemFree;MemAvailable;Buffers;Cached;SwapCached;Active;Inactive;\
                             Active_anon;Inactive_anon;Active_file;Inactive_file;Unevictable;Mlocked;SwapTotal;SwapFree;Dirty;Writeback;AnonPages;Mapped;Shmem;Slab;SReclaimable;SUnreclaim;KernelStack;PageTables;\
                             NFS_Unstable;Bounce;WritebackTmp;CommitLimit;Committed_AS;VmallocTotal;VmallocUsed;VmallocChunk;\
                             Unknown_1;Unknown_2;Unknown_3;Unknown_4;Unknown_5;Unknown_6;Unknown_7;Unknown_8;Unknown_9;Unknown_10;\
                             Unknown_11;Unknown_12;Unknown_13;Unknown_14;Unknown_15;Unknown_16;Unknown_17;Unknown_18;Unknown_19;Unknown_20;";

/// The header of `resources/templates/sysProc_template.csv` of the Python tool.
const PYTHON_PROCESS_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;pid;comm;state;ppid;pgrp;session;tty_nr;tpgid;flags;minflt;cminflt;majflt;cmajflt;utime;stime;cutime;cstime;priority;nice;num_threads;itrealvalue;starttime;vsize;rss;rsslim;startcode;endcode;startstack;kstkesp;kstkeip;signal;blocked;sigignore;sigcatch;wchan;nswap;cnswap;exit_signal;processor;rt_priority;policy;delayacct_blkio_ticks;guest_time;cguest_time;start_data;end_data;start_brk;arg_start;arg_end;env_start;env_end;exit_code;";

/// The header of `resources/templates/sysSmaps_template.csv` of the Python tool.
const PYTHON_SMAPS_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;ProcId;ProcName;Library;Size;KernelPageSize;MMUPageSize;Rss;Pss;Shared_Clean;Shared_Dirty;Private_Clean;Private_Dirty;Referenced;Anonymous;LazyFree;AnonHugePages;ShmemHugePages;ShmemPmdMapped;Shared_Hugetlb;Private_Hugetlb;Swap;SwapPss;Locked;Total;";

/// The line of `/proc/[pid]/stat` of a process with memory of its own, or without for a `vsize`
/// of 0.
fn stat(pid: u32, name: &str, vsize: u32) -> String {
    format!("{pid} ({name}) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 {vsize} 100\n")
}

/// A mapping of `smaps`: its sizes are `from`, `from + 1`, ... in the order of the columns `Size`
/// to `Locked`. An old kernel has no `LazyFree` and no `SwapPss`.
fn mapping(rights: &str, path: &str, from: u32, old_kernel: bool) -> String {
    let columns: Vec<&str> = PYTHON_SMAPS_HEADER.split_terminator(';').skip(8).collect();
    let mut text = format!("7f0000000000-7f0000001000 {rights} 00000000 08:02 1234      {path}\n");
    for (value, field) in (from..).zip(&columns[..columns.len() - 1]) {
        if !(old_kernel && (*field == "LazyFree" || *field == "SwapPss")) {
            text += &format!("{field}:{value:>12} kB\n");
        }
    }
    text + "THPeligible:    0\nVmFlags: rd mr mw me\n"
}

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
    assert_eq!(header, PYTHON_STAT_HEADER);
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
    let separators = PYTHON_STAT_HEADER.matches(';').count();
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
    // Snapshots at 0 and 15 seconds, a process sample at 10. sysProc.csv: idle for 16 of 32 core
    // seconds, then for 32 of 32. sysSmaps.csv, since the first snapshot: 48 of 64.
    let device = FakeDevice::new([
        answer(&format!("1000.00 3000.00\n{cores}")),
        answer(&format!("1004.00 3012.00\n{cores}")),
    ])
    .answering(
        "=== processes",
        [
            process("1000.00", "3000.00"),
            process("1008.00", "3016.00"),
            process("1016.00", "3048.00"),
        ],
    );

    // When: 15 seconds are recorded
    let outcome = record(dir.path(), &["-t", "15"], &device, &FakeClock::new());

    // Then: in each file the first row has no idle share, a later one the share since the previous
    // sample of that file
    let cpu = column(&outcome, "sysStat.csv", 4);
    let memory = column(&outcome, "sysMem.csv", 4);
    assert_eq!(cpu, ["", "75", "", ""]);
    assert_eq!(memory, cpu);
    let processes = column(&outcome, "sysProc.csv", 4);
    assert_eq!(processes, ["", "50", "100"]);
    let maps = column(&outcome, "sysSmaps.csv", 4);
    assert_eq!(maps, ["", "75"]);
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
    assert_eq!(header, PYTHON_MEMORY_HEADER);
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
    let separators = PYTHON_MEMORY_HEADER.matches(';').count();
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
    assert_eq!(header, PYTHON_PROCESS_HEADER);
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
    assert_eq!(lines[0], PYTHON_PROCESS_HEADER);
    assert_eq!(
        lines[1..4],
        [
            format!("{leading};7;worker;S;{};", fields(104, 152)),
            format!("{leading};8;Web Content) (x_y;R;{};", fields(204, 252)),
            format!("{leading};9;old;Z;{};;;;;;;;;", fields(304, 344)),
        ]
    );
    let separators = PYTHON_PROCESS_HEADER.matches(';').count();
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

/// @verifies: REQ-CAP-015 -- asserts response "give sysSmaps.csv the column names of the Python tool
/// perf_capture"
///
/// STATEMENT: The capture session shall give sysSmaps.csv the column names of the Python tool
/// perf_capture.
#[test]
fn req_req_cap_015_memory_map_column_names() {
    // Given: a device that answers
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()]);

    // When: a recording is made
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: the first line holds the Python tool's column names
    let header = lines_of(&outcome.result().join("sysSmaps.csv")).remove(0);
    assert_eq!(header, PYTHON_SMAPS_HEADER);
}

/// @verifies: REQ-CAP-016 -- asserts response "for each process and library of a process memory
/// sample, one row of sysSmaps.csv that holds the memory of all mappings of that library"
///
/// STATEMENT: The capture session shall write, for each process and library of a process memory
/// sample, one row of sysSmaps.csv that holds the memory of all mappings of that library.
#[test]
fn req_req_cap_016_memory_map_rows() {
    // Given: a process with a library mapped three times, a heap, a mapping without a path and a
    // deleted file with a space and ';' in its path; and one process on an old kernel
    let memory = [
        "=== 7\n".to_owned(),
        mapping("r-xp", "/usr/lib/libc.so.6", 100, false),
        mapping("rw-p", "[heap]", 200, false),
        mapping("---p", "/usr/lib/libc.so.6", 300, false),
        mapping("rw-p", "", 400, false),
        mapping("r--p", "/usr/lib/libc.so.6", 500, false),
        mapping("r--s", "/a b/lib;x.so (deleted)", 600, false),
        "=== 8\n".to_owned(),
        mapping("r-xp", "/usr/lib/libc.so.6", 700, true),
    ]
    .concat();
    let processes = stat(7, "Web Content", 1000) + &stat(8, "old", 1000);
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()])
        .answering(
            "=== processes",
            [process_sample("1000.00 500.00", &processes)],
        )
        .answering("/smaps", [Ok(memory)]);

    // When: a recording is made
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: each process has one row per library with the sums of its mappings
    let lines = lines_of(&outcome.result().join("sysSmaps.csv"));
    let start = "03:04:05;Test_Start;1000.00;500.00;;7;Web Content";
    assert_eq!(
        lines[1..6],
        [
            // Mapped once: the values as they are; Total is Rss + Swap.
            format!(
                "{start};[anonymous];400;401;402;403;404;405;406;407;408;409;410;411;412;413;414;\
                 415;416;417;418;419;820;"
            ),
            format!(
                "{start};[heap];200;201;202;203;204;205;206;207;208;209;210;211;212;213;214;215;\
                 216;217;218;219;420;"
            ),
            format!(
                "{start};lib_x.so;600;601;602;603;604;605;606;607;608;609;610;611;612;613;614;615;\
                 616;617;618;619;1220;"
            ),
            // 100 + 300 + 500 and so on; the page sizes are the largest ones.
            format!(
                "{start};libc.so.6;900;501;502;909;912;915;918;921;924;927;930;933;936;939;942;\
                 945;948;951;954;957;1860;"
            ),
            "03:04:05;Test_Start;1000.00;500.00;;8;old;libc.so.6;700;701;702;703;704;705;706;707;\
             708;709;710;;712;713;714;715;716;717;;719;1420;"
                .to_owned(),
        ]
    );
    let separators = PYTHON_SMAPS_HEADER.matches(';').count();
    assert!(
        lines
            .iter()
            .all(|line| line.matches(';').count() == separators),
        "{lines:?}"
    );
}

/// @verifies: REQ-CAP-017 -- asserts response "record in the column Total of sysSmaps.csv the sum
/// of the columns Rss and Swap"
///
/// STATEMENT: The capture session shall record in the column Total of sysSmaps.csv the sum of the
/// columns Rss and Swap.
#[test]
fn req_req_cap_017_total_memory_of_a_library() {
    // Given: a library with 30 kB in RAM and 12 kB swapped out, beside other sizes
    let memory = "=== 1\n7f00-7f01 rw-p 00000000 00:00 0 [heap]\nSize: 500 kB\n\
                  KernelPageSize: 4 kB\nRss: 30 kB\nPss: 20 kB\nSwap: 12 kB\nSwapPss: 6 kB\n";
    let dir = TempDir::new().expect("temporary directory");
    let device = FakeDevice::new([sample()])
        .answering(
            "=== processes",
            [process_sample("1000.00 500.00", &stat(1, "init", 1000))],
        )
        .answering("/smaps", [answer(memory)]);

    // When: a recording is made
    let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

    // Then: Total is their sum
    let total = column(&outcome, "sysSmaps.csv", 28);
    assert_eq!(total, ["42", "42"]);
}

/// @verifies: REQ-CAP-018 -- trigger "the memory of running processes cannot be read", asserts
/// response "state the number of these processes in test.log"
///
/// STATEMENT: If the memory of running processes cannot be read, the capture session shall state
/// the number of these processes in test.log.
#[test]
fn req_req_cap_018_unreadable_process_memory() {
    // Given: two readable processes, an unreadable one, one that has ended and a kernel thread;
    // then the same with every process readable
    let readable = |pid: u32| format!("=== {pid}\n{}", support::MAPPING);
    let processes = [
        stat(1, "a", 1000),
        stat(2, "kthreadd", 0),
        stat(3, "b", 1000),
        stat(4, "c", 1000),
        stat(5, "d", 1000),
    ]
    .concat();
    let partly = [
        readable(1),
        "=== 3\n=== unreadable\n".to_owned(),
        "=== 4\n".to_owned(),
        readable(5),
    ]
    .concat();
    let all = [readable(1), readable(3), readable(4), readable(5)].concat();
    let warning = "WARNING  Process memory not readable: 1 of 4 processes";
    let marked = |marker: &str| format!("2026-01-02 03:04:{marker} {warning}");
    for (memory, expected) in [
        (partly, vec![marked("05"), marked("06")]),
        (all, Vec::new()),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let device = FakeDevice::new([sample()])
            .answering(
                "=== processes",
                [process_sample("1000.00 500.00", &processes)],
            )
            .answering("/smaps", [Ok(memory)]);

        // When: a recording is made
        let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

        // Then: each snapshot states how many of the asked processes were unreadable
        let log = lines_of(&outcome.result().join("test.log"));
        let warnings: Vec<String> = log
            .into_iter()
            .filter(|line| line.contains("WARNING"))
            .collect();
        assert_eq!(warnings, expected);
        assert_eq!(outcome.code, 0, "{}", outcome.err);
        let commands = device.commands();
        let asked = commands.iter().filter(|one| one.contains("/smaps"));
        assert!(
            asked.clone().count() == 2 && asked.clone().all(|one| one.contains("in 1 3 4 5;")),
            "{commands:?}"
        );
    }
}

/// @verifies: REQ-CAP-019 -- trigger "an interrupt signal arrives during a recording", asserts
/// response "end the recording with an error naming the signal and keep the rows already written"
///
/// STATEMENT: If an interrupt signal arrives during a recording, the capture session shall end the
/// recording with an error naming the signal and keep the rows already written.
#[test]
fn req_req_cap_019_interrupted_recording() {
    for (signal, name) in [
        (Signal::INT, "SIGINT"),
        (Signal::TERM, "SIGTERM"),
        (Signal::HUP, "SIGHUP"),
    ] {
        // Given: a recording of this machine that has written rows
        let dir = TempDir::new().expect("temporary directory");
        let program = Program::start(dir.path(), "", &["-t", "60", "--no-memory"]);
        let parent = dir.path().join("result");
        until("a memory row", || {
            directories(&parent).first().is_some_and(|result| {
                fs::read_to_string(result.join("sysMem.csv"))
                    .is_ok_and(|text| text.matches('\n').count() > 1)
            })
        });
        let result = directories(&parent).remove(0);
        let files = ["sysStat.csv", "sysMem.csv"].map(|file| result.join(file));
        let seen = files.each_ref().map(|file| lines_of(file));

        // When: the signal arrives
        let start = Instant::now();
        program.signal(signal);
        let output = program.end();
        let taken = start.elapsed();

        // Then: the error names it, and the rows are still there, each complete
        let err = String::from_utf8_lossy(&output.stderr);
        assert_eq!(err, format!("error: interrupted by {name}\n"));
        for (file, seen) in files.iter().zip(seen) {
            let lines = lines_of(file);
            assert!(lines.starts_with(&seen), "{name}: {lines:?}");
            let fields = |line: &String| line.matches(';').count();
            assert!(lines.iter().all(|line| fields(line) == fields(&lines[0])));
        }
        assert_eq!(output.status.code(), Some(1), "{name}");
        // Well before the next sample, 4 seconds after the first: the wait itself ends.
        assert!(taken < Duration::from_secs(2), "{name}: {taken:?}");
        let out = String::from_utf8_lossy(&output.stdout);
        assert_eq!(out, format!("{}\n", result.display()));
        let last = lines_of(&result.join("test.log")).pop().expect("a line");
        let outcome = format!("ERROR    Recording failed: interrupted by {name}");
        assert!(last.ends_with(&outcome), "{last}");
    }
}

/// @verifies: REQ-CAP-020 -- trigger "a row cannot be written completely", asserts response
/// "remove the incomplete row from its CSV file"
///
/// STATEMENT: If a row cannot be written completely, the capture session shall remove the
/// incomplete row from its CSV file.
#[test]
fn req_req_cap_020_incomplete_row() {
    // Given: files that cannot grow beyond a few kilobytes, and more processes than fit
    let dir = TempDir::new().expect("temporary directory");
    let path = first_in_path(&fake_program(
        dir.path(),
        "cat",
        "case $1 in\n\
         /proc/[0-9]*) i=0; while [ $i -lt 100 ]; do i=$((i+1))\n\
         echo \"$i (p) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 0 1\"; done;;\n\
         *) exec /bin/cat \"$@\";;\n\
         esac",
    ));
    // A cut-off coverage profile would fail the coverage run.
    let before = format!("{path} trap '' XFSZ; ulimit -f 4; export LLVM_PROFILE_FILE=/dev/null;");

    // When: a recording is made
    let output = Program::start(dir.path(), &before, &["-t", "1"]).end();

    // Then: the file of the failed row ends with a complete row
    let result = directories(&dir.path().join("result")).remove(0);
    let text = fs::read_to_string(result.join("sysProc.csv")).expect("the process file");
    let fields: Vec<usize> = text.lines().map(|line| line.matches(';').count()).collect();
    assert!(text.ends_with('\n'), "{text}");
    assert!(fields.len() > 1, "{text}");
    assert!(fields.iter().all(|count| *count == fields[0]), "{fields:?}");
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("sysProc.csv"), "{err}");
}

/// @verifies: REQ-CAP-023 -- trigger "the rows of a process in a process memory sample cannot all
/// be written", asserts response "remove all of them from sysSmaps.csv"
///
/// STATEMENT: If the rows of a process in a process memory sample cannot all be written, the
/// capture session shall remove all of them from sysSmaps.csv.
#[test]
fn req_req_cap_023_incomplete_process_memory() {
    // Given: files that cannot grow beyond a few kilobytes, and a process whose libraries no
    // longer fit in the second snapshot. Both processes are real ones of this user.
    let dir = TempDir::new().expect("temporary directory");
    let (first, grown) = (std::os::unix::process::parent_id(), std::process::id());
    let again = dir.path().join("again");
    let path = first_in_path(&fake_program(
        dir.path(),
        "cat",
        &format!(
            "libraries() {{ i=0; while [ $i -lt $1 ]; do i=$((i+1))\n\
             echo \"1000-2000 r-xp 0 08:02 1 /lib/$i\"; echo 'Rss: 4 kB'; echo 'Swap: 0 kB'; done; }}\n\
             case $1 in\n\
             /proc/{first}/smaps) libraries 2;;\n\
             /proc/{grown}/smaps) if [ -e '{again}' ]; then libraries 200; \
             else : >'{again}'; libraries 2; fi;;\n\
             /proc/[0-9]*) for pid in {first} {grown}; do\n\
             echo \"$pid (p) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\"; done;;\n\
             *) exec /bin/cat \"$@\";;\n\
             esac",
            again = again.display()
        ),
    ));
    // A cut-off coverage profile would fail the coverage run.
    let before = format!("{path} trap '' XFSZ; ulimit -f 8; export LLVM_PROFILE_FILE=/dev/null;");

    // When: a recording is made and summarised
    let output = Program::start(dir.path(), &before, &["-t", "1"]).end();
    let result = directories(&dir.path().join("result")).remove(0);
    let directory = result.to_str().expect("UTF-8 path");
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        unreachable!("summary needs no device")
    };
    let (code, _, summary_err) = run_args(&["summary", directory], &connect, &FakeClock::new());

    // Then: the last snapshot holds the first process only
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("sysSmaps.csv"), "{err}");
    let rows: Vec<(String, String)> = lines_of(&result.join("sysSmaps.csv"))
        .iter()
        .skip(1)
        .map(|row| {
            let fields: Vec<&str> = row.split(';').collect();
            (fields[1].to_owned(), fields[5].to_owned())
        })
        .collect();
    let row = |marker: &str, pid: u32| (marker.to_owned(), pid.to_string());
    assert_eq!(
        rows,
        [
            row("Test_Start", first),
            row("Test_Start", first),
            row("Test_Start", grown),
            row("Test_Start", grown),
            row("Test_End", first),
            row("Test_End", first),
        ]
    );

    // And: the summary gives the cut-off process no memory at the end, not too little
    assert_eq!(code, 0, "{summary_err}");
    let totals = lines_of(&result.join("KPI_MemoryTop_Total.txt"));
    let of_grown = totals
        .iter()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .find(|fields| fields[0] == grown.to_string())
        .expect("a row of the process");
    assert_eq!(of_grown[2..], ["8", "NaN", "NaN"]);
}

/// A healthy device that removes a path when it is asked for a CPU sample.
struct Removing(FakeDevice, PathBuf);

impl DeviceConnection for Removing {
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        if command.contains("/proc/meminfo") && self.1.exists() {
            if self.1.is_dir() {
                fs::remove_dir_all(&self.1).expect("a removable directory");
            } else {
                fs::remove_file(&self.1).expect("a removable file");
            }
        }
        self.0.execute(command)
    }
}

/// @verifies: REQ-CAP-021 -- trigger "a result file is missing at the end of a recording", asserts
/// response "fail with an error naming the file"
///
/// STATEMENT: If a result file is missing at the end of a recording, the capture session shall fail
/// with an error naming the file.
#[test]
fn req_req_cap_021_missing_result_file() {
    for (removed, named) in [("", "sysStat.csv"), ("testinfo.yaml", "testinfo.yaml")] {
        // Given: a result directory, or one file of it, that disappears during the recording
        let dir = TempDir::new().expect("temporary directory");
        let path = dir
            .path()
            .join("result/20260102030405_BASE_LOAD")
            .join(removed);
        let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
            let device = FakeDevice::new([sample()]);
            Ok(Box::new(Removing(device, path.clone())))
        };

        // When: the recording is made
        let config = local_config(dir.path());
        let args = ["test", "base_load", "-t", "1"];
        let outcome = run_config(dir.path(), &config, &args, &connect, &FakeClock::new());

        // Then: it fails and names the missing file
        assert_eq!(outcome.code, 1, "{named}");
        assert!(outcome.err.contains(named), "{}", outcome.err);
    }
}

/// @verifies: REQ-CAP-022 -- trigger "a CSV file or test.log cannot be created", asserts response
/// "remove the new result directory"
///
/// STATEMENT: If a CSV file or test.log cannot be created, the capture session shall remove the new
/// result directory.
#[test]
fn req_req_cap_022_result_directory_without_files() {
    // Given: no file can hold a byte
    let dir = TempDir::new().expect("temporary directory");
    let before = "trap '' XFSZ; ulimit -f 0; export LLVM_PROFILE_FILE=/dev/null;";

    // When: a recording is started
    let output = Program::start(dir.path(), before, &["-t", "1"]).end();

    // Then: no result directory stays
    let parent = dir.path().join("result");
    assert!(parent.is_dir());
    assert_eq!(directories(&parent), Vec::<PathBuf>::new());
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("sysStat.csv"), "{err}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
}
