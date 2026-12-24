//! Acceptance tests of the summary: a recording is made from known /proc data, then summarised.
//! The expected values are calculated by hand from that data.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::compare_support::{AT_THE_LIMITS, Changes, compare, compare_of, pair, shift, table_row};
use crate::support;

use support::kpi::{
    Listed, PLOT_FILES, Picture, device_a_samples, fields, is_kpi_file, picture, record_scenario,
    rows_of, smaps, stat_lines, summary, without_kpi_files,
};
use support::report::{Recording, findings, report_of, section, task, top_output, verdict};
use support::{FakeClock, FakeDevice, lines_of, process_sample, record};

const CPU_PLOT: &str = "CpuLoad2.png";
const CPU_VALUES: &str = "CpuLoad2.txt";
const MEMORY_PLOT: &str = "Memory.png";
const MEMORY_VALUES: &str = "Memory.txt";
const CPU_CHART: &str = "report-cpu-load.svg";
const MEMORY_CHART: &str = "report-memory-available.svg";
const PROCESS_CHART: &str = "report-process-cpu.svg";
const CPU: &str = "KPI_CpuLoad.txt";
const MEMORY: &str = "KPI_MemoryUsage.txt";
const PROCESS_TOP: &str = "KPI_ProcTop.txt";
const STARTUP_60: &str = "KPI_StartupTop_60.txt";
const STARTUP_120: &str = "KPI_StartupTop_120.txt";
const STARTUP_HEADER: &str =
    "PID Command Age_Seconds StartTime_Ticks CPU_% TotalTime_Ticks Uptime_Seconds";
/// The files about the memory of the processes, each with the name its columns begin with.
const PROCESS_MEMORY: [(&str, &str); 5] = [
    ("KPI_MemoryTop_HeapTotal.txt", "HeapTotal"),
    ("KPI_MemoryTop_HeapDelta.txt", "HeapDelta"),
    ("KPI_MemoryTop_AnonTotal.txt", "AnonTotal"),
    ("KPI_MemoryTop_AnonDelta.txt", "AnonDelta"),
    ("KPI_MemoryTop_Total.txt", "MemTotal"),
];

/// `/proc/uptime` and the counters of the `cpu` line of a device with two cores.
///
/// | Interval | Seconds | Idle of 2 cores | Load | Busy ticks | All ticks |
/// |---|---|---|---|---|---|
/// | 1 | 4 | 6 of 8 s | 25 % | 200 | 800 |
/// | 2, a sample was skipped | 8 | 4 of 16 s | 75 % | 1200 | 1600 |
/// | 3 | 4 | 8 of 8 s | 0 % | 16 | 800 |
const CPU_SAMPLES: [(&str, &str); 4] = [
    ("1000.00 1500.00", "1000 0 500 150000 0 0 0 0 0 0"),
    ("1004.00 1506.00", "1100 40 530 150600 10 5 5 10 50 20"),
    ("1012.00 1510.00", "2300 40 530 151000 10 5 5 10 50 20"),
    ("1016.00 1518.00", "2300 40 546 151784 10 5 5 10 50 20"),
];

/// Total 2000 MB; used 1000, then 1500 MB; really used 500, then 1000 MB.
const NEW_KERNEL: [&str; 2] = [
    "MemTotal: 2048000 kB\nMemFree: 1024000 kB\nMemAvailable: 1536000 kB\nBuffers: 102400 kB\nCached: 512000 kB\nShmem: 51200 kB\n",
    "MemTotal: 2048000 kB\nMemFree: 512000 kB\nMemAvailable: 1024000 kB\nBuffers: 102400 kB\nCached: 512000 kB\nShmem: 51200 kB\n",
];

/// Records the samples; `counters` is the number of CPU counters the kernel provides.
fn recording(dir: &Path, counters: usize, memory: [&str; 2]) -> PathBuf {
    fs::create_dir_all(dir).expect("own directory");
    let [first, later] = memory;
    let samples = CPU_SAMPLES.iter().enumerate().map(|(i, (uptime, ticks))| {
        let ticks: Vec<&str> = ticks.split(' ').take(counters).collect();
        let memory = if i == 0 { first } else { later };
        Ok(format!(
            "{uptime}\ncpu  {}\ncpu0 1 1 1 1\ncpu1 1 1 1 1\n{memory}",
            ticks.join(" ")
        ))
    });
    let outcome = record(
        dir,
        &["-t", "13"],
        &FakeDevice::new(samples),
        &FakeClock::new(),
    );
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    without_kpi_files(outcome.result())
}

/// Moves the rows of the last two samples of both CSV files into the phase `Test_Other`.
fn split_into_two_phases(directory: &Path) {
    for name in ["sysStat.csv", "sysMem.csv"] {
        let file = directory.join(name);
        let text: String = lines_of(&file)
            .iter()
            .enumerate()
            .map(|(i, line)| match i {
                3.. => format!("{}\n", line.replace("Test_Main", "Test_Other")),
                _ => format!("{line}\n"),
            })
            .collect();
        fs::write(&file, text).expect("own directory");
    }
}

/// The values of a column of a KPI file, one per row.
fn column(rows: &[Vec<String>], name: &str) -> Vec<String> {
    let index = rows[0]
        .iter()
        .position(|field| field == name)
        .expect("the column");
    rows[1..].iter().map(|row| row[index].clone()).collect()
}

/// @verifies: REQ-KPI-001 -- asserts response "give in KPI_CpuLoad.txt the mean, the smallest and
///     the largest CPU load of each phase with CPU samples"
///
/// STATEMENT: The KPI summary shall give in KPI_CpuLoad.txt the mean, the smallest and the largest
/// CPU load of each phase with CPU samples.
#[test]
fn req_req_kpi_001_cpu_load() {
    // Given: a recording of one phase, and one of two phases
    let dir = TempDir::new().expect("temporary directory");
    let one = recording(&dir.path().join("one"), 10, NEW_KERNEL);
    let two = recording(&dir.path().join("two"), 10, NEW_KERNEL);
    split_into_two_phases(&two);

    // When: both are summarised
    let codes = [&one, &two].map(|directory| summary(directory).0);

    // Then: each phase has its mean, weighted by time, its smallest and its largest load
    let [one, two] = [one, two].map(|directory| {
        let rows = fields(&directory.join(CPU));
        [
            "marker",
            "CpuLoad.mean",
            "CpuLoad.min",
            "CpuLoad.max",
            "CpuLoad.len",
        ]
        .map(|name| column(&rows, name).join(" "))
    });
    assert_eq!(codes, [0, 0]);
    // (25 * 4 + 75 * 8 + 0 * 4) / 16
    assert_eq!(one, ["Test_Main", "43.75", "0.00", "75.00", "4"]);
    // (75 * 8 + 0 * 4) / 12
    assert_eq!(
        two,
        [
            "Test_Main Test_Other",
            "25.00 50.00",
            "25.00 0.00",
            "25.00 75.00",
            "2 2"
        ]
    );
}

/// @verifies: REQ-KPI-002 -- asserts response "give in KPI_CpuLoad.txt the counter load of each
///     phase with CPU samples"
///
/// STATEMENT: The KPI summary shall give in KPI_CpuLoad.txt the counter load of each phase with
/// CPU samples.
#[test]
fn req_req_kpi_002_counter_load() {
    // Given: recordings of kernels with 10 and with 7 counters, and one of two phases
    let dir = TempDir::new().expect("temporary directory");
    let new = recording(&dir.path().join("new"), 10, NEW_KERNEL);
    let old = recording(&dir.path().join("old"), 7, NEW_KERNEL);
    let two = recording(&dir.path().join("two"), 10, NEW_KERNEL);
    split_into_two_phases(&two);

    // When: they are summarised
    let codes = [&new, &old, &two].map(|directory| summary(directory).0);

    // Then: the share of the ticks that were not idle, per phase
    let loads = [new, old, two]
        .map(|directory| column(&fields(&directory.join(CPU)), "CpuLoad2.mean").join(" "));
    assert_eq!(codes, [0, 0, 0]);
    // (200 + 1200 + 16) / 3200; without steal (190 + 1200 + 16) / 3190; 200 / 800 and 1216 / 2400
    assert_eq!(loads, ["44.25", "44.08", "25.00 50.67"]);
}

/// @verifies: REQ-KPI-003 -- asserts response "give in KPI_MemoryUsage.txt the mean used memory
///     and the mean really used memory of each phase with memory samples"
///
/// STATEMENT: The KPI summary shall give in KPI_MemoryUsage.txt the mean used memory and the mean
/// really used memory of each phase with memory samples.
#[test]
fn req_req_kpi_003_memory_usage() {
    // Given: recordings of a new and of an old kernel without MemAvailable, and one of two phases
    let old = [
        "MemTotal: 2048000 kB\nMemFree: 1024000 kB\nBuffers: 102400 kB\nCached: 512000 kB\nShmem: 102400 kB\n",
        "MemTotal: 2048000 kB\nMemFree: 512000 kB\nBuffers: 102400 kB\nCached: 512000 kB\nShmem: 102400 kB\n",
    ];
    let dir = TempDir::new().expect("temporary directory");
    let new = recording(&dir.path().join("new"), 10, NEW_KERNEL);
    let old = recording(&dir.path().join("old"), 10, old);
    let two = recording(&dir.path().join("two"), 10, NEW_KERNEL);
    split_into_two_phases(&two);

    // When: they are summarised
    let codes = [&new, &old, &two].map(|directory| summary(directory).0);

    // Then: used and really used memory in percent and MB, per phase
    let [new, old, two] = [new, old, two].map(|directory| fields(&directory.join(MEMORY)));
    assert_eq!(codes, [0, 0, 0]);
    let header = [
        "marker",
        "MemUsed.mean(%)",
        "MemReallyUsed.mean(%)",
        "MemUsed.mean(MB)",
        "MemReallyUsed.mean(MB)",
        "MemTotal(MB)",
        "count",
    ];
    let whole = [
        "Test_Main",
        "68.75",
        "43.75",
        "1375.00",
        "875.00",
        "2000.00",
        "4",
    ];
    assert_eq!(new, [header, whole]);
    assert_eq!(old, [header, whole]);
    assert_eq!(
        two,
        [
            header,
            [
                "Test_Main",
                "62.50",
                "37.50",
                "1250.00",
                "750.00",
                "2000.00",
                "2"
            ],
            [
                "Test_Other",
                "75.00",
                "50.00",
                "1500.00",
                "1000.00",
                "2000.00",
                "2"
            ],
        ]
    );
}

/// @verifies: REQ-KPI-004 -- trigger "a directory holds no recording of sysperf-recorder", asserts
///     response "fail with an error naming its test.log"
///
/// STATEMENT: If a directory holds no recording of sysperf-recorder, the KPI summary shall fail
/// with an error naming its test.log.
#[test]
fn req_req_kpi_004_foreign_directory() {
    // Given: a good recording whose test.log is that of the Python tool, empty or missing
    let python = "2026-01-02 03:04:05 INFO     Initializing test log.\n";
    let foreign = "not written by sysperf-recorder; only its own recordings can be summarised";
    for (log, message) in [
        (Some(python), foreign),
        (Some(""), foreign),
        (None, "No such file or directory (os error 2)"),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let directory = recording(dir.path(), 10, NEW_KERNEL);
        let file = directory.join("test.log");
        match log {
            Some(text) => fs::write(&file, text),
            None => fs::remove_file(&file),
        }
        .expect("own directory");

        // When: it is summarised
        let (code, out, err) = summary(&directory);

        // Then: one line names test.log, and no KPI file is written
        let written = directory.join(CPU).exists() || directory.join(MEMORY).exists();
        assert_eq!((code, out.as_str(), written), (1, "", false));
        assert_eq!(err, format!("error: {}: {message}\n", file.display()));
    }
}

/// @verifies: REQ-KPI-005 -- trigger "a row of a CSV file cannot be read", asserts response "fail
///     with an error naming the file and the line"
///
/// STATEMENT: If a row of a CSV file cannot be read, the KPI summary shall fail with an error naming
/// the file and the line.
#[test]
fn req_req_kpi_005_unreadable_row() {
    // Given: a good recording with one row changed: text to replace, replacement
    for (from, to, expected) in [
        (";2300;40;530;", ";2300;530;", "one field per column"),
        (
            ";2300;40;530;",
            ";2300;4x;530;",
            "a number in the column 'nice', found '4x'",
        ),
        (
            ";2300;40;530;",
            ";2300;inf;530;",
            "a number in the column 'nice', found 'inf'",
        ),
        (
            ";1012.00;",
            ";;",
            "a number in the column 'uptime', found none",
        ),
        (
            ";2300;40;530;",
            ";2300;40;;",
            "a number in the column 'system', found none",
        ),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let directory = recording(dir.path(), 10, NEW_KERNEL);
        let file = change(&directory, "sysStat.csv", from, to);

        // When: it is summarised
        let (code, _, err) = summary(&directory);

        // Then: one line names file, line and what was expected, and no KPI file is written
        let written = directory.join(CPU).exists() || directory.join(MEMORY).exists();
        assert_eq!((code, written), (1, false));
        assert_eq!(
            err,
            format!("error: {}, line 4: expected {expected}\n", file.display())
        );
    }
}

/// Replaces `from` in the file `name` of a recording.
fn change(directory: &Path, name: &str, from: &str, to: &str) -> PathBuf {
    let file = directory.join(name);
    let text = fs::read_to_string(&file).expect("a CSV file");
    assert!(text.contains(from), "{from}: {text}");
    fs::write(&file, text.replace(from, to)).expect("own directory");
    file
}

#[test]
fn a_missing_column_or_a_total_of_0() {
    for (from, to, expected) in [
        (";MemTotal;", ";Total;", "a column 'MemTotal'"),
        (";2048000;", ";0;", "a 'MemTotal' above 0"),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let directory = recording(dir.path(), 10, NEW_KERNEL);
        let file = change(&directory, "sysMem.csv", from, to);

        let (code, _, err) = summary(&directory);

        assert_eq!(
            (code, err),
            (
                1,
                format!("error: {}, line 2: expected {expected}\n", file.display())
            )
        );
        assert!(!directory.join(CPU).exists());
    }
}

/// Leaves the first `lines` lines of a file.
fn cut(file: &Path, lines: usize) {
    let text: String = lines_of(file)
        .iter()
        .take(lines)
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(file, text).expect("own directory");
}

const MEMORY_TOP: [&str; 5] = [
    "KPI_MemoryTop_HeapTotal.txt",
    "KPI_MemoryTop_HeapDelta.txt",
    "KPI_MemoryTop_AnonTotal.txt",
    "KPI_MemoryTop_AnonDelta.txt",
    "KPI_MemoryTop_Total.txt",
];

/// The CSV file to cut, the lines it keeps, what the note says is missing, and the files written.
type Cut = (&'static str, usize, &'static str, Vec<&'static str>);

fn cuts() -> [Cut; 4] {
    let of_cpu = "KPI_CpuLoad.txt, CpuLoad2.txt or CpuLoad2.png";
    let of_memory = "KPI_MemoryUsage.txt, Memory.txt or Memory.png";
    let of_processes = "KPI_ProcTop.txt, KPI_StartupTop or KPI_MemoryTop file";
    let [cpu_values, cpu_plot, memory_values, memory_plot] = PLOT_FILES;
    let but_cpu = [
        &[MEMORY, PROCESS_TOP][..],
        &MEMORY_TOP,
        &[memory_values, memory_plot],
        &[MEMORY_CHART, "report.md"],
    ]
    .concat();
    let but_memory = [
        &[CPU, PROCESS_TOP][..],
        &MEMORY_TOP,
        &[cpu_values, cpu_plot],
        &[CPU_CHART, "report.md"],
    ]
    .concat();
    let but_processes = [
        &[CPU, MEMORY][..],
        &PLOT_FILES,
        &[CPU_CHART, MEMORY_CHART, "report.md"],
    ]
    .concat();
    [
        ("sysStat.csv", 1, of_cpu, but_cpu),
        ("sysMem.csv", 1, of_memory, but_memory.clone()),
        ("sysMem.csv", 0, of_memory, but_memory),
        ("sysProc.csv", 1, of_processes, but_processes),
    ]
}

/// The names of the KPI files in `directory`, sorted.
fn kpi_files(directory: &Path) -> Vec<String> {
    support::directories(directory)
        .iter()
        .map(|file| {
            let name = file.file_name().expect("a name");
            name.to_string_lossy().into_owned()
        })
        .filter(|name| is_kpi_file(name))
        .collect()
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|&name| name.to_owned()).collect();
    names.sort();
    names
}

/// @verifies: REQ-KPI-010 -- trigger "a CSV file of a recording holds no sample", asserts response
///     "write the KPI files that need only the other CSV files"
///
/// STATEMENT: When a CSV file of a recording holds no sample, the KPI summary shall write the KPI
/// files that need only the other CSV files.
#[test]
fn req_req_kpi_010_a_file_without_samples() {
    for (empty, lines, missing, written) in cuts() {
        // Given: a recording with one CSV file that holds no sample
        let dir = TempDir::new().expect("temporary directory");
        let directory = recording(dir.path(), 10, NEW_KERNEL);
        cut(&directory.join(empty), lines);

        // When: it is summarised
        let (code, out, err) = summary(&directory);

        // Then: the files that need only the other files are written, and a note names the rest
        let note = format!("note: {empty} holds no sample, so there is no {missing}\n");
        assert_eq!((code, err), (0, note));
        let paths: String = written
            .iter()
            .map(|name| format!("{}\n", directory.join(name).display()))
            .collect();
        assert_eq!(out, paths, "{empty}");
        assert_eq!(kpi_files(&directory), sorted(&written), "{empty}");
    }
}

/// @verifies: REQ-KPI-011 -- trigger "a summary leaves out a KPI file", asserts response "remove
///     the one of an earlier summary from the result directory"
///
/// STATEMENT: When a summary leaves out a KPI file, the KPI summary shall remove the one of an
/// earlier summary from the result directory.
#[test]
fn req_req_kpi_011_file_of_an_earlier_summary() {
    for (empty, lines, _, written) in cuts() {
        // Given: a recording summarised while all its files held samples, then one file emptied
        let dir = TempDir::new().expect("temporary directory");
        let directory = recording(dir.path(), 10, NEW_KERNEL);
        assert_eq!(summary(&directory).0, 0);
        fs::write(directory.join(STARTUP_60), "old").expect("own directory");
        cut(&directory.join(empty), lines);

        // When: it is summarised again
        let code = summary(&directory).0;

        // Then: no left-out file of the earlier summary stays; the recording does
        assert_eq!(code, 0);
        assert_eq!(kpi_files(&directory), sorted(&written), "{empty}");
        for name in ["sysStat.csv", "sysMem.csv", "sysProc.csv", "test.log"] {
            assert!(directory.join(name).exists(), "{empty}: {name}");
        }
    }
}

/// Records device A and summarises it.
fn device_a_summary(dir: &Path) -> PathBuf {
    let listed = stat_lines(&[(1, 5, "init", 100, 50)]);
    let processes = [format!(
        "20.00 40.00\ncpu 1 2 3 4\ncpu0 1 2 3 4\n=== processes\n{listed}"
    )];
    let args = ["base_load", "-t", "13"];
    let directory = record_scenario(dir, &args, &device_a_samples(), &processes, &[]);
    let (code, _, err) = summary(&directory);
    assert_eq!((code, err.as_str()), (0, ""));
    directory
}

/// The column of `CpuLoad2.png` at `time` seconds, and its row at `percent` percent.
fn cpu_pixel(picture: &Picture, time: f64, percent: f64) -> u32 {
    let x = (100.0 + 870.0 * time / 16.5).round() as u32;
    let y = (719.0 - 664.0 * percent / 100.0).round() as u32;
    picture.at(x, y)
}

const WHITE: u32 = 0xff_ffff;
const SYSTEM: u32 = 0x25_7de0;
const USER: u32 = 0xf4_7230;
const NICE: u32 = 0x00_b894;
const SOFTIRQ: u32 = 0xf2_a600;
const IRQ: u32 = 0xee_7fac;
const IOWAIT: u32 = 0x00_8a17;
const STEAL: u32 = 0x6a_4ce2;
const STACK: [u32; 7] = [SYSTEM, USER, NICE, SOFTIRQ, IRQ, IOWAIT, STEAL];
const TOTAL_LINE: u32 = 0x66_6666;
const USED: u32 = SYSTEM;
const REALLY_USED: u32 = USER;

/// @verifies: REQ-KPI-012 -- trigger "a recording holds CPU samples", asserts response "draw in
///     CpuLoad2.png the CPU shares over the time of the plotted CPU samples"
///
/// STATEMENT: When a recording holds CPU samples, the KPI summary shall draw in CpuLoad2.png the
/// CPU shares over the time of the plotted CPU samples.
#[test]
fn req_req_kpi_012_cpu_plot() {
    // Given: a recording of CPU samples 4, 8.5 and 4 seconds apart with differing shares
    let dir = TempDir::new().expect("temporary directory");

    // When: it is summarised
    let directory = device_a_summary(dir.path());

    // Then: the plot shows the stack of the shares, each interval as wide as its time
    let plot = picture(&directory.join(CPU_PLOT));
    assert_eq!((plot.width, plot.height), (1200, 800));
    let expected: [(f64, &[(f64, u32)]); 4] = [
        (
            3.0,
            &[
                (3.0, SYSTEM),
                (12.0, USER),
                (20.0, NICE),
                (23.5, IOWAIT),
                (37.0, WHITE),
            ],
        ),
        // Within the second interval only if each is as wide as its time
        (4.75, &[(25.0, USER), (42.6, NICE)]),
        (
            8.25,
            &[
                (4.0, SYSTEM),
                (25.0, USER),
                (42.6, NICE),
                (44.55, SOFTIRQ),
                (45.3, IRQ),
                (47.0, IOWAIT),
                (49.3, STEAL),
                (55.0, WHITE),
            ],
        ),
        (14.5, &[(0.7, USER), (5.0, WHITE)]),
    ];
    for (time, pixels) in expected {
        for &(percent, colour) in pixels {
            let found = cpu_pixel(&plot, time, percent);
            assert_eq!(found, colour, "{time} s, {percent} %: {found:06x}");
        }
    }
}

/// @verifies: REQ-KPI-013 -- trigger "a recording holds CPU samples", asserts response "give in
///     CpuLoad2.txt the CPU shares of each plotted CPU sample"
///
/// STATEMENT: When a recording holds CPU samples, the KPI summary shall give in CpuLoad2.txt the
/// CPU shares of each plotted CPU sample.
#[test]
fn req_req_kpi_013_values_of_the_cpu_plot() {
    // Given: a recording of four CPU samples with differing shares
    let dir = TempDir::new().expect("temporary directory");

    // When: it is summarised
    let directory = device_a_summary(dir.path());

    // Then: each sample has its shares, the first none
    assert_eq!(
        rows_of(&directory, CPU_VALUES),
        [
            "Time_seconds System_pct User_pct Nice_pct SoftIRQ_pct IRQ_pct IOWait_pct Steal_pct \
             Idle_pct Total_CPU_Load Uptime_Seconds",
            "0.00 NaN NaN NaN NaN NaN NaN NaN NaN NaN 20.00",
            "4.00 6.25 12.50 2.50 0.31 0.31 2.50 0.62 75.00 25.00 24.00",
            "12.50 8.82 32.35 2.94 0.88 0.59 2.94 1.47 50.00 50.00 32.50",
            "16.50 0.38 0.62 0.00 0.00 0.00 0.00 0.00 99.00 1.00 36.50",
        ]
    );
}

/// The middles of the runs of `colour` in the column `x`, from the top down.
fn runs(picture: &Picture, x: u32, colour: u32) -> Vec<f64> {
    let rows: Vec<u32> = (0..picture.height)
        .filter(|&y| picture.at(x, y) == colour)
        .collect();
    rows.chunk_by(|one, next| one + 1 == *next)
        .map(|run| f64::from(run[0] + run[run.len() - 1]) / 2.0)
        .collect()
}

/// @verifies: REQ-KPI-014 -- trigger "a recording holds memory samples", asserts response "draw in
///     Memory.png the used memory, the really used memory and the used swap over the time of the
///     plotted memory samples"
///
/// STATEMENT: When a recording holds memory samples, the KPI summary shall draw in Memory.png the
/// used memory, the really used memory and the used swap over the time of the plotted memory
/// samples.
#[test]
fn req_req_kpi_014_memory_plot() {
    // Given: a recording whose used memory and used swap grow after 12.5 seconds
    let dir = TempDir::new().expect("temporary directory");

    // When: it is summarised
    let directory = device_a_summary(dir.path());

    // Then: at each time, every line lies at the height of its value
    let plot = picture(&directory.join(MEMORY_PLOT));
    assert_eq!((plot.width, plot.height), (1200, 1000));
    let memory = |mb: f64| 519.0 - 464.0 * mb / 8400.0;
    let swap = |mb: f64| 919.0 - 264.0 * mb / 2100.0;
    for (time, used, really_used, used_swap) in [
        (2.0, 2000.0, 1000.0, 1000.0),
        (14.5, 4000.0, 2000.0, 1500.0),
    ] {
        let x = (120.0 + 850.0 * time / 16.5_f64).round() as u32;
        for (colour, expected) in [
            (TOTAL_LINE, vec![memory(8000.0), swap(2000.0)]),
            (USED, vec![memory(used), swap(used_swap)]),
            (REALLY_USED, vec![memory(really_used)]),
        ] {
            let found = runs(&plot, x, colour);
            assert!(
                found.len() == expected.len()
                    && found
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| (a - b).abs() <= 3.0),
                "{time} s, {colour:06x}: {found:?}, expected {expected:?}"
            );
        }
    }
}

/// @verifies: REQ-KPI-015 -- trigger "a recording holds memory samples", asserts response "give in
///     Memory.txt the used memory, the really used memory and the used swap of each plotted memory
///     sample"
///
/// STATEMENT: When a recording holds memory samples, the KPI summary shall give in Memory.txt the
/// used memory, the really used memory and the used swap of each plotted memory sample.
#[test]
fn req_req_kpi_015_values_of_the_memory_plot() {
    // Given: a recording of four memory samples with swap
    let dir = TempDir::new().expect("temporary directory");

    // When: it is summarised
    let directory = device_a_summary(dir.path());

    // Then: each sample has its values in MB
    assert_eq!(
        rows_of(&directory, MEMORY_VALUES),
        [
            "Time_seconds MemTotal_MB MemUsed_MB MemReallyUsed_MB MemFree_MB \
             MemReallyAvailable_MB Buffers_MB Cached_MB SwapTotal_MB SwapFree_MB SwapUsed_MB \
             Uptime_Seconds",
            "0.00 8000.00 2000.00 1000.00 6000.00 7000.00 100.00 1000.00 2000.00 1000.00 1000.00 20.00",
            "4.00 8000.00 2000.00 1000.00 6000.00 7000.00 100.00 1000.00 2000.00 1000.00 1000.00 24.00",
            "12.50 8000.00 4000.00 2000.00 4000.00 6000.00 100.00 1000.00 2000.00 500.00 1500.00 32.50",
            "16.50 8000.00 4000.00 2000.00 4000.00 6000.00 100.00 1000.00 2000.00 500.00 1500.00 36.50",
        ]
    );
}

/// Whether a dark pixel, as of a text, lies in the area.
fn holds_text(
    picture: &Picture,
    columns: std::ops::Range<u32>,
    rows: std::ops::Range<u32>,
) -> bool {
    rows.into_iter().any(|y| {
        columns.clone().any(|x| {
            let [_, red, green, blue] = picture.at(x, y).to_be_bytes();
            [red, green, blue].iter().all(|&part| part < 0x80)
        })
    })
}

/// Claims: none (internal contract).
#[test]
fn the_colours_and_the_axes_of_the_plots_are_named() {
    let dir = TempDir::new().expect("temporary directory");
    let directory = device_a_summary(dir.path());
    let cpu = picture(&directory.join(CPU_PLOT));
    let memory = picture(&directory.join(MEMORY_PLOT));

    // Beside each colour of the legend, right of the axes, stands its name
    let entries: [(&Picture, std::ops::Range<u32>, &[u32]); 3] = [
        (&cpu, 0..800, &STACK),
        (&memory, 0..600, &[TOTAL_LINE, USED, REALLY_USED]),
        (&memory, 600..1000, &[TOTAL_LINE, USED]),
    ];
    for (plot, rows, colours) in entries {
        for &colour in colours {
            let (columns, rows): (Vec<u32>, Vec<u32>) = rows
                .clone()
                .flat_map(|y| (971..1200).map(move |x| (x, y)))
                .filter(|&(x, y)| plot.at(x, y) == colour)
                .unzip();
            let ends = |all: &[u32]| Some((*all.iter().min()?, *all.iter().max()?));
            let (Some((left, right)), Some((top, bottom))) = (ends(&columns), ends(&rows)) else {
                panic!("no square of {colour:06x}");
            };
            let sides = (right - left, bottom - top);
            assert!(
                (10..=16).contains(&sides.0) && (10..=16).contains(&sides.1),
                "{colour:06x}: {sides:?}"
            );
            // The name stands close to the right of the square, level with its middle
            assert!(
                holds_text(plot, right + 1..right + 14, top + 5..bottom - 4),
                "{colour:06x}"
            );
        }
    }
    // The name of the value axis stands left of its numbers, that of the time axis below them
    for (plot, axis, rows) in [
        (&cpu, 100, 0..800),
        (&memory, 120, 0..600),
        (&memory, 120, 600..1000),
    ] {
        assert!(holds_text(plot, 0..45, rows.clone()), "{rows:?}");
        assert!(holds_text(plot, 50..axis - 8, rows.clone()), "{rows:?}");
        assert!(
            holds_text(plot, 300..800, rows.end - 45..rows.end),
            "{rows:?}"
        );
    }
}

#[test]
fn one_sample_is_drawn_as_dots() {
    // Claims: none (internal contract)
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    for file in ["sysStat.csv", "sysMem.csv"] {
        cut(&directory.join(file), 2);
    }

    let (code, _, err) = summary(&directory);

    assert_eq!((code, err.as_str()), (0, ""));
    for file in PLOT_FILES {
        assert!(directory.join(file).exists(), "{file}");
    }
    let memory = picture(&directory.join(MEMORY_PLOT));
    for colour in [TOTAL_LINE, USED, REALLY_USED] {
        assert_eq!(runs(&memory, 120, colour).len(), 1, "{colour:06x}");
    }
    let cpu = picture(&directory.join(CPU_PLOT));
    let stacked = (55..720)
        .flat_map(|y| (100..971).map(move |x| (x, y)))
        .any(|(x, y)| STACK.contains(&cpu.at(x, y)));
    assert!(!stacked);
}

/// The pixels of the title of the swap.
fn swap_title(directory: &Path) -> Vec<u32> {
    let plot = picture(&directory.join(MEMORY_PLOT));
    (600..655)
        .flat_map(|y| (0..970).map(move |x| (x, y)))
        .map(|(x, y)| plot.at(x, y))
        .collect()
}

#[test]
fn a_device_without_swap_has_another_title() {
    // Claims: none (internal contract)
    // A kernel that lacks the fields of swap, and one that reports none
    let none = NEW_KERNEL.map(|memory| format!("{memory}SwapTotal: 0 kB\nSwapFree: 0 kB\n"));
    let dir = TempDir::new().expect("temporary directory");
    let with = device_a_summary(&dir.path().join("with"));
    let without = recording(&dir.path().join("without"), 10, NEW_KERNEL);
    let zero = recording(&dir.path().join("zero"), 10, [&none[0], &none[1]]);

    let codes = [&without, &zero].map(|directory| summary(directory).0);

    assert_eq!(codes, [0, 0]);
    assert_eq!(swap_title(&zero), swap_title(&without));
    assert_ne!(swap_title(&with), swap_title(&without));
}

#[test]
fn the_plots_end_where_the_device_restarts() {
    // Claims: none (internal contract)
    // The CSV files in which the uptime falls; one of the two is enough for the note
    for restarted in [
        &["sysStat.csv", "sysMem.csv"][..],
        &["sysStat.csv"],
        &["sysMem.csv"],
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let directory = recording(dir.path(), 10, NEW_KERNEL);
        for file in restarted {
            change(&directory, file, ";1012.00;", ";5.00;");
            change(&directory, file, ";1016.00;", ";9.00;");
        }

        let (code, _, err) = summary(&directory);

        let note = "note: the device restarted: CpuLoad2 and Memory end before that\n";
        assert_eq!((code, err.as_str()), (0, note), "{restarted:?}");
        for (source, file) in [("sysStat.csv", CPU_VALUES), ("sysMem.csv", MEMORY_VALUES)] {
            let rows = fields(&directory.join(file));
            let expected = if restarted.contains(&source) { 2 } else { 4 };
            assert_eq!(rows.len(), 1 + expected, "{restarted:?}: {file}");
        }
    }
}

/// A line drawn as one shape would have corners far from the samples when several samples share a
/// pixel column.
#[test]
fn a_long_recording_is_drawn_where_its_values_are() {
    // Claims: none (internal contract)
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    let file = directory.join("sysMem.csv");
    let lines = lines_of(&file);
    let header: Vec<&str> = lines[0].split(';').collect();
    let index = |name: &str| {
        header
            .iter()
            .position(|column| *column == name)
            .expect("the column")
    };
    let mut row: Vec<String> = lines[1].split(';').map(str::to_owned).collect();
    let total: u32 = 8000 * 1024;
    row[index("MemTotal")] = total.to_string();
    let mut text = format!("{}\n", lines[0]);
    for sample in 0..2000_u32 {
        let used = if sample % 2 == 0 { 2000 } else { 4000 } * 1024;
        row[index("uptime")] = format!("{}.00", 1000 + 4 * sample);
        row[index("MemFree")] = (total - used).to_string();
        row[index("MemAvailable")] = (total - used / 2).to_string();
        text.push_str(&format!("{}\n", row.join(";")));
    }
    fs::write(&file, text).expect("own directory");

    assert_eq!(summary(&directory).0, 0);

    let plot = picture(&directory.join(MEMORY_PLOT));
    for (colour, lowest, highest) in [(USED, 298, 409), (REALLY_USED, 409, 464)] {
        let rows: Vec<u32> = (55..520)
            .filter(|&y| (121..=970).any(|x| plot.at(x, y) == colour))
            .collect();
        let (first, last) = (rows.first().copied(), rows.last().copied());
        assert!(
            first.is_some_and(|y| y >= lowest - 3) && last.is_some_and(|y| y <= highest + 3),
            "{colour:06x}: {first:?} to {last:?}"
        );
    }
}

#[test]
fn an_older_file_that_cannot_be_removed_is_an_error() {
    // Claims: none (internal contract)
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    let older = directory.join(STARTUP_60);
    fs::create_dir(&older).expect("own directory");

    let (code, out, err) = summary(&directory);

    assert_eq!((code, out.as_str()), (1, ""));
    let start = format!("error: {}: ", older.display());
    assert!(err.starts_with(&start), "{err}");
}

#[test]
fn a_summary_that_cannot_calculate_leaves_the_older_files() {
    // Claims: none (internal contract)
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    assert_eq!(summary(&directory).0, 0);
    let read_all = || -> Vec<(String, Vec<u8>)> {
        kpi_files(&directory)
            .into_iter()
            .map(|name| {
                let content = fs::read(directory.join(&name)).expect("a KPI file");
                (name, content)
            })
            .collect()
    };
    let before = read_all();
    cut(&directory.join("sysMem.csv"), 1);
    change(&directory, "sysStat.csv", ";2300;40;530;", ";2300;530;");

    let (code, _, err) = summary(&directory);

    assert_eq!(code, 1, "{err}");
    assert_eq!(read_all(), before);
}

#[test]
fn a_recording_without_any_sample() {
    // Claims: none (internal contract)
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    for file in ["sysStat.csv", "sysMem.csv", "sysProc.csv", "sysSmaps.csv"] {
        cut(&directory.join(file), 1);
    }

    let (code, out, err) = summary(&directory);

    let error = format!("error: {}: holds no sample\n", directory.display());
    assert_eq!((code, out.as_str(), err), (1, "", error));
}

#[test]
fn an_unfinished_last_row_is_left_out() {
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    let file = directory.join("sysStat.csv");
    let text = fs::read_to_string(&file).expect("a CSV file");
    // The last row ends within its last field
    fs::write(&file, text.strip_suffix("0;\n").expect("a last row")).expect("own directory");

    let (code, _, err) = summary(&directory);

    assert_eq!((code, err.as_str()), (0, ""));
    // (25 * 4 + 75 * 8) / 12; 1400 / 2400
    assert_eq!(
        fields(&directory.join(CPU))[1],
        ["Test_Main", "58.33", "58.33", "25.00", "75.00", "3"]
    );
}

#[test]
fn a_blank_line_at_the_end_is_ignored() {
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    append(&directory, "sysStat.csv", b"\n");

    let (code, _, err) = summary(&directory);

    assert_eq!((code, err.as_str()), (0, ""));
}

/// Appends `bytes` to the file `name` of a recording.
fn append(directory: &Path, name: &str, bytes: &[u8]) {
    let file = directory.join(name);
    let mut content = fs::read(&file).expect("a file of the recording");
    content.extend_from_slice(bytes);
    fs::write(&file, content).expect("own directory");
}

#[test]
fn a_last_row_cut_inside_a_character_is_left_out() {
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    // The first of the two bytes of 'ö' ends each file
    for name in ["sysStat.csv", "sysMem.csv", "sysProc.csv", "sysSmaps.csv"] {
        append(
            &directory,
            name,
            b"06:33:44;Test_End;420681.0;1.0;90;77;gr\xc3",
        );
    }

    let (code, _, err) = summary(&directory);

    assert_eq!((code, err.as_str()), (0, ""));
}

#[test]
fn a_log_cut_inside_a_character() {
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    append(
        &directory,
        "test.log",
        b"2026-01-02 03:04:05 INFO     gr\xc3",
    );

    let (code, _, err) = summary(&directory);

    assert_eq!(
        (code, err.as_str()),
        (
            0,
            "note: the recording is incomplete: test.log does not say how it ended\n"
        )
    );
}

/// @verifies: REQ-KPI-005 -- trigger "a row of a CSV file cannot be read", asserts response "fail
///     with an error naming the file and the line"
///
/// STATEMENT: If a row of a CSV file cannot be read, the KPI summary shall fail with an error naming
/// the file and the line.
#[test]
fn req_req_kpi_005_row_that_is_not_text() {
    // Given: a good recording with a complete row, the fourth line, that is not UTF-8
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    let file = directory.join("sysStat.csv");
    let mut content = Vec::new();
    for (line, text) in (1..).zip(lines_of(&file)) {
        content.extend_from_slice(text.as_bytes());
        if line == 4 {
            content.push(0xc3);
        }
        content.push(b'\n');
    }
    fs::write(&file, content).expect("own directory");

    // When: it is summarised
    let (code, _, err) = summary(&directory);

    // Then: one line names file and line, and no KPI file is written
    let written = directory.join(CPU).exists() || directory.join(MEMORY).exists();
    assert_eq!((code, written), (1, false));
    assert_eq!(
        err,
        format!("error: {}, line 4: expected UTF-8 text\n", file.display())
    );
}

#[test]
fn a_kpi_file_that_cannot_be_written() {
    let dir = TempDir::new().expect("temporary directory");
    let directory = recording(dir.path(), 10, NEW_KERNEL);
    let file = directory.join(MEMORY);
    fs::create_dir(&file).expect("own directory");

    let (code, _, err) = summary(&directory);

    assert_eq!(
        (code, err),
        (
            1,
            format!("error: {}: Is a directory (os error 21)\n", file.display())
        )
    );
}

/// Process samples at uptime 1000, 1010 and 1020.
///
/// | ID, start | `CPU_%` | Ticks of user + system | Seconds |
/// |---|---|---|---|
/// | 1, 5 | 1.50 | 20 + 10 | 20 |
/// | 42, 900 | 200.00 | 3000 + 1000 | 20 |
/// | 77, 910 | not listed | none | |
/// | 90, 920 | 1.00 | 10 + 0 | 10 |
/// | 90, 101500 | not listed: one sample | | |
/// | 95, 930, renamed | 10.00 | 150 + 50 | 20 |
/// | 100, 100500 | 5.00 | 40 + 10 | 10 |
const PROCESS_SAMPLES: [&[Listed]; 3] = [
    &[
        (1, 5, "init", 100, 50),
        (42, 900, "Web Content", 1000, 0),
        (77, 910, "sshd", 9, 4),
        (90, 920, "job", 10, 0),
        (95, 930, "sh", 0, 0),
    ],
    &[
        (1, 5, "init", 110, 55),
        (42, 900, "Web Content", 2500, 500),
        (77, 910, "sshd", 9, 4),
        (90, 920, "job", 20, 0),
        (95, 930, "worker", 100, 0),
        (100, 100_500, "late", 0, 0),
    ],
    &[
        (1, 5, "init", 120, 60),
        (42, 900, "Web Content", 4000, 1000),
        (77, 910, "sshd", 9, 4),
        (90, 101_500, "job", 500, 0),
        (95, 930, "worker", 150, 50),
        (100, 100_500, "late", 40, 10),
    ],
];

const LIBC: &str = "/usr/lib/libc.so.6";

/// The memory of the first and of the last snapshot, for the processes of the first and the last
/// of [`PROCESS_SAMPLES`].
fn process_memory() -> [String; 2] {
    [
        smaps(&[
            (
                1,
                &[
                    ("[heap]", 100, 20, 100),
                    ("", 40, 10, 40),
                    (LIBC, 300, 0, 8),
                ],
            ),
            (42, &[(LIBC, 300, 0, 0)]),
            (77, &[("[heap]", 10, 0, 10)]),
            (90, &[("[heap]", 15, 0, 15)]),
            (95, &[(LIBC, 20, 0, 0)]),
        ]),
        smaps(&[
            (
                1,
                &[("[heap]", 150, 30, 150), ("", 60, 0, 60), (LIBC, 300, 0, 8)],
            ),
            (42, &[("[heap]", 80, 0, 80), (LIBC, 300, 0, 0)]),
            (77, &[]),
            (90, &[("[heap]", 35, 0, 35)]),
            (95, &[(LIBC, 50, 0, 0)]),
            (100, &[("[heap]", 25, 0, 25)]),
        ]),
    ]
}

/// Records process samples with these `stat` lines; `memory` answers the memory commands.
fn process_recording(
    dir: &Path,
    args: &[&str],
    processes: [String; 3],
    memory: &[String],
) -> PathBuf {
    let samples = ["1000.00 500.00", "1010.00 505.00", "1020.00 510.00"]
        .into_iter()
        .zip(&processes)
        .map(|(uptime, lines)| process_sample(uptime, lines));
    let counters = format!(
        "1000.00 500.00\ncpu 1 2 3 4\ncpu0 1 2 3 4\n{}",
        NEW_KERNEL[0]
    );
    fs::create_dir_all(dir).expect("own directory");
    let device = FakeDevice::new([Ok(counters)])
        .answering("=== processes", samples)
        .answering("/smaps", memory.iter().cloned().map(Ok));
    let mut all = vec!["-t", "13"];
    all.extend(args);
    let outcome = record(dir, &all, &device, &FakeClock::new());
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    without_kpi_files(outcome.result())
}

/// A recording of [`PROCESS_SAMPLES`] and [`process_memory`].
fn sample_processes(dir: &Path) -> PathBuf {
    process_recording(dir, &[], PROCESS_SAMPLES.map(stat_lines), &process_memory())
}

const PROCESS_TOP_HEADER: &str =
    "PID Command CPU_% TotalTime_Delta UserTime_Delta SystemTime_Delta Samples";

fn memory_header(name: &str) -> String {
    format!("ProcId ProcName {name}_Start {name}_End {name}_Delta")
}

/// @verifies: REQ-KPI-006 -- asserts response "list in KPI_ProcTop.txt the 20 processes with the
///     highest process load in a recording"
///
/// STATEMENT: The KPI summary shall list in KPI_ProcTop.txt the 20 processes with the highest
/// process load in a recording.
#[test]
fn req_req_kpi_006_busiest_processes() {
    // Given: a recording of a few processes, and one of 21, the ID 200 + n using n ticks a sample
    let dir = TempDir::new().expect("temporary directory");
    let few = sample_processes(&dir.path().join("few"));
    let many = [1, 2, 3].map(|sample| {
        let processes: Vec<Listed> = (1..=21)
            .map(|n| (200 + n, 7, "job", u64::from(n) * sample, 0))
            .collect();
        stat_lines(&processes)
    });
    let many = process_recording(&dir.path().join("many"), &["--no-memory"], many, &[]);

    // When: both are summarised
    let codes = [&few, &many].map(|directory| summary(directory).0);

    // Then: the processes with load by falling load, at most the 20 highest
    assert_eq!(codes, [0, 0]);
    assert_eq!(
        rows_of(&few, PROCESS_TOP),
        [
            PROCESS_TOP_HEADER,
            "42 Web_Content 200.00 4000 3000 1000 3",
            "95 worker 10.00 200 150 50 3",
            "100 late 5.00 50 40 10 2",
            "1 init 1.50 30 20 10 3",
            "90 job 1.00 10 10 0 2",
        ]
    );
    let listed = column(&fields(&many.join(PROCESS_TOP)), "PID");
    let expected: Vec<String> = (202..=221).rev().map(|pid| pid.to_string()).collect();
    assert_eq!(listed, expected);
}

/// @verifies: REQ-KPI-007 -- asserts response "give in KPI_MemoryTop_Total.txt the memory of each
///     process in the first and in the last snapshot of a recording"
///
/// STATEMENT: The KPI summary shall give in KPI_MemoryTop_Total.txt the memory of each process in
/// the first and in the last snapshot of a recording.
#[test]
fn req_req_kpi_007_memory_of_the_processes() {
    // Given: a recording in which processes grow, start, end and reuse an ID
    let dir = TempDir::new().expect("temporary directory");
    let directory = sample_processes(dir.path());

    // When: it is summarised
    let code = summary(&directory).0;

    // Then: each process has its memory in both snapshots and the difference
    assert_eq!(code, 0);
    assert_eq!(
        rows_of(&directory, "KPI_MemoryTop_Total.txt"),
        [
            memory_header("MemTotal").as_str(),
            "1 init 470 540 70",
            "42 Web_Content 300 380 80",
            "77 sshd 10 NaN NaN",
            "90 job 15 NaN NaN",
            "90 job NaN 35 NaN",
            "95 worker 20 50 30",
            "100 late NaN 25 NaN",
        ]
    );
}

/// @verifies: REQ-KPI-008 -- asserts response "give in separate KPI files the heap memory and the
///     anonymous memory of each process in the first and in the last snapshot of a recording"
///
/// STATEMENT: The KPI summary shall give in separate KPI files the heap memory and the anonymous
/// memory of each process in the first and in the last snapshot of a recording.
#[test]
fn req_req_kpi_008_heap_and_anonymous_memory() {
    // Given: a recording of processes with and without heap and anonymous memory
    let dir = TempDir::new().expect("temporary directory");
    let directory = sample_processes(dir.path());

    // When: it is summarised
    let code = summary(&directory).0;

    // Then: four files, each with one column of one of the two libraries
    assert_eq!(code, 0);
    let heap = |first: &str, others: [&str; 5]| {
        std::iter::once(first)
            .chain(others)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let unchanged = [
        "77 sshd 10 NaN NaN",
        "90 job 15 NaN NaN",
        "90 job NaN 35 NaN",
        "100 late NaN 25 NaN",
    ];
    let [a, b, c, d] = unchanged;
    let expected = [
        heap("1 init 120 180 60", ["42 Web_Content 0 80 80", a, b, c, d]),
        heap("1 init 100 150 50", ["42 Web_Content 0 80 80", a, b, c, d]),
        vec!["1 init 50 60 10".to_owned()],
        vec!["1 init 40 60 20".to_owned()],
    ];
    for ((file, name), rows) in PROCESS_MEMORY.into_iter().zip(expected) {
        let written = rows_of(&directory, file);
        assert_eq!(written[0], memory_header(name), "{file}");
        assert_eq!(written[1..], rows, "{file}");
    }
}

/// Records the startup of a device that lists these processes at these uptimes, one entry per
/// process sample; the last one is repeated for the remaining samples.
fn startup_recording(dir: &Path, samples: &[(&str, &[Listed])]) -> PathBuf {
    let cpu = format!(
        "1000.00 500.00\ncpu 1 2 3 4\ncpu0 1 2 3 4\n{}",
        NEW_KERNEL[0]
    );
    let processes: Vec<String> = samples
        .iter()
        .map(|(uptime, listed)| {
            format!(
                "{uptime} 1.00\ncpu 1 2 3 4\ncpu0 1 2 3 4\n=== processes\n{}",
                stat_lines(listed)
            )
        })
        .collect();
    record_scenario(dir, &["startup", "-t", "31"], &[cpu], &processes, &[])
}

/// | ID, start | Name | 20.00 | 60.00 | 120.00 | 120.01 |
/// |---|---|---|---|---|---|
/// | 1, 5 | init | 100/50 | 200/70 | 240/90 | 900/90 |
/// | 2, 5 | kthreadd | 0/0 | 0/0 | 0/0 | |
/// | 30, 300 | Web Content | 1000/200 | 5000/1000 | 14000/4000 | 20000/4000 |
/// | 40, 1000 | oneshot | 240/60 | | | |
/// | 40, 9000 | oneshot | | | 36/0 | |
/// | 50, 5000 | sh, late, other | | 0/0 | 600/0 | 700/0 |
/// | 60, 6001 | new | | 3/0 | 10/2 | |
/// | 70, 12000 | after | | | | 1/0 |
const STARTUP_SAMPLES: [(&str, &[Listed]); 4] = [
    (
        "20.00",
        &[
            (1, 5, "init", 100, 50),
            (2, 5, "kthreadd", 0, 0),
            (30, 300, "Web Content", 1000, 200),
            (40, 1000, "oneshot", 240, 60),
        ],
    ),
    (
        "60.00",
        &[
            (1, 5, "init", 200, 70),
            (2, 5, "kthreadd", 0, 0),
            (30, 300, "Web Content", 5000, 1000),
            (50, 5000, "sh", 0, 0),
            (60, 6001, "new", 3, 0),
        ],
    ),
    (
        "120.00",
        &[
            (1, 5, "init", 240, 90),
            (2, 5, "kthreadd", 0, 0),
            (30, 300, "Web Content", 14000, 4000),
            (40, 9000, "oneshot", 36, 0),
            (50, 5000, "late", 600, 0),
            (60, 6001, "new", 10, 2),
        ],
    ),
    (
        "120.01",
        &[
            (1, 5, "init", 900, 90),
            (30, 300, "Web Content", 20000, 4000),
            (50, 5000, "other", 700, 0),
            (70, 12000, "after", 1, 0),
        ],
    ),
];

/// @verifies: REQ-KPI-009 -- trigger "a recording holds process samples of a startup window",
///     asserts response "list in the KPI_StartupTop file of that window the 20 processes with the
///     highest startup load"
///
/// STATEMENT: When a recording holds process samples of a startup window, the KPI summary shall list
/// in the KPI_StartupTop file of that window the 20 processes with the highest startup load.
#[test]
fn req_req_kpi_009_busiest_processes_of_the_startup() {
    // Given: a startup with processes that start, end, idle and reuse an ID, and one of 21
    // processes, the ID 200 + n using n ticks
    let dir = TempDir::new().expect("temporary directory");
    let few = startup_recording(&dir.path().join("few"), &STARTUP_SAMPLES);
    let processes: Vec<Listed> = (1..=21)
        .map(|n| (200 + n, 7, "job", u64::from(n), 0))
        .collect();
    let many = startup_recording(&dir.path().join("many"), &[("20.00", &processes)]);

    // When: both are summarised
    let codes = [&few, &many].map(|directory| summary(directory).0);

    // Then: per window the processes by falling startup load, at most the 20 highest
    assert_eq!(codes, [0, 0]);
    assert_eq!(
        rows_of(&few, STARTUP_60),
        [
            STARTUP_HEADER,
            "30 Web_Content 17.00 300 100.00 6000 60.00",
            "40 oneshot 10.00 1000 5.00 300 60.00",
            "1 init 19.95 5 4.50 270 60.00",
            "60 new 0.00 6001 0.05 3 60.00",
        ]
    );
    assert_eq!(
        rows_of(&few, STARTUP_120),
        [
            STARTUP_HEADER,
            "30 Web_Content 17.00 300 150.00 18000 120.00",
            "50 late 10.00 5000 5.00 600 120.00",
            "1 init 19.95 5 2.75 330 120.00",
            "40 oneshot 10.00 1000 2.50 300 120.00",
            "40 oneshot 30.00 9000 0.30 36 120.00",
            "60 new 0.00 6001 0.10 12 120.00",
        ]
    );
    let expected: Vec<String> = (202..=221).rev().map(|pid| pid.to_string()).collect();
    for file in [STARTUP_60, STARTUP_120] {
        let listed = column(&fields(&many.join(file)), "PID");
        assert_eq!(listed, expected, "{file}");
    }
}

/// Claims: none (internal contract).
#[test]
fn a_slow_device_without_a_sample_in_the_first_minute() {
    let dir = TempDir::new().expect("temporary directory");
    let listed: &[Listed] = &[(1, 5, "init", 100, 50)];
    let directory = startup_recording(
        dir.path(),
        &[("60.01", listed), ("100.00", listed), ("120.01", listed)],
    );

    let (code, out, err) = summary(&directory);

    assert_eq!((code, err.as_str()), (0, ""));
    assert!(!directory.join(STARTUP_60).exists());
    assert!(!out.contains(STARTUP_60), "{out}");
    assert!(out.contains(STARTUP_120), "{out}");
    assert_eq!(
        rows_of(&directory, STARTUP_120),
        [STARTUP_HEADER, "1 init 59.96 5 1.50 150 100.00"]
    );
}

#[test]
fn snapshots_of_one_uptime_differ_by_their_marker() {
    let dir = TempDir::new().expect("temporary directory");
    let directory = sample_processes(dir.path());
    for name in ["sysProc.csv", "sysSmaps.csv"] {
        change(&directory, name, ";1020.00;", ";1000.00;");
    }

    assert_eq!(summary(&directory).0, 0);

    let rows = rows_of(&directory, "KPI_MemoryTop_Total.txt");
    assert_eq!(rows[1], "1 init 470 540 70");
    assert_eq!(rows[4..6], ["90 job 15 NaN NaN", "90 job NaN 35 NaN"]);
}

#[test]
fn process_memory_left_out_of_the_recording() {
    let dir = TempDir::new().expect("temporary directory");
    let processes = PROCESS_SAMPLES.map(stat_lines);
    let directory = process_recording(dir.path(), &["--no-memory"], processes, &[]);

    let (code, out, err) = summary(&directory);

    assert_eq!((code, err.as_str()), (0, ""));
    let charts = [MEMORY_CHART, PROCESS_CHART, "report.md"];
    let paths: String = [&[CPU, MEMORY, PROCESS_TOP][..], &PLOT_FILES, &charts]
        .concat()
        .iter()
        .map(|name| format!("{}\n", directory.join(name).display()))
        .collect();
    assert_eq!(out, paths);
    assert_eq!(rows_of(&directory, PROCESS_TOP).len(), 6);
    for (file, _) in PROCESS_MEMORY {
        assert!(!directory.join(file).exists(), "{file}");
    }
}

#[test]
fn an_idle_device_without_heap_and_anonymous_memory() {
    let dir = TempDir::new().expect("temporary directory");
    let idle = stat_lines(&[(1, 5, "init", 100, 50)]);
    let memory = smaps(&[(1, &[(LIBC, 300, 0, 8)])]);
    let processes = [idle.clone(), idle.clone(), idle];
    let directory = process_recording(dir.path(), &[], processes, &[memory]);

    assert_eq!(summary(&directory).0, 0);

    assert_eq!(rows_of(&directory, PROCESS_TOP), [PROCESS_TOP_HEADER]);
    let [others @ .., (total, _)] = PROCESS_MEMORY;
    for (file, name) in others {
        assert_eq!(rows_of(&directory, file), [memory_header(name)], "{file}");
    }
    assert_eq!(rows_of(&directory, total)[1..], ["1 init 300 300 0"]);
}

#[test]
fn a_process_row_that_cannot_be_read() {
    // File, text to replace, replacement, line and what was expected
    for (name, from, to, line, expected) in [
        (
            "sysProc.csv",
            ";1;init;",
            ";x;init;",
            2,
            "a whole number in the column 'pid', found 'x'",
        ),
        (
            "sysProc.csv",
            ";1;init;",
            ";;init;",
            2,
            "a whole number in the column 'pid', found none",
        ),
        (
            "sysSmaps.csv",
            ";42;Web Content;",
            ";43;Web Content;",
            5,
            "a process of sysProc.csv with the ID 43 in this snapshot",
        ),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        let directory = sample_processes(dir.path());
        let file = change(&directory, name, from, to);

        let (code, _, err) = summary(&directory);

        assert_eq!(
            (code, err),
            (
                1,
                format!(
                    "error: {}, line {line}: expected {expected}\n",
                    file.display()
                )
            )
        );
        assert!(!directory.join(CPU).exists());
    }
}

/// Records `/proc/uptime` and the counters of a device with 1 core, one pair per sample.
fn one_core(dir: &Path, samples: &[(&str, &str)]) -> PathBuf {
    let time = (4 * (samples.len() - 1) + 1).to_string();
    let answers = samples.iter().map(|(uptime, ticks)| {
        let memory = NEW_KERNEL[0];
        Ok(format!("{uptime}\ncpu  {ticks}\ncpu0 1 1 1 1\n{memory}"))
    });
    let device = FakeDevice::new(answers);
    let outcome = record(dir, &["-t", &time], &device, &FakeClock::new());
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    without_kpi_files(outcome.result())
}

/// The note about an unreliable CPU load with the largest difference `points`.
fn unreliable(points: &str) -> String {
    format!(
        "note: CpuLoad.mean, CpuLoad.min and CpuLoad.max are unreliable: idle time and CPU counters \
         differ by up to {points} percentage points; use CpuLoad2.mean\n"
    )
}

/// The exit code and standard error of a summary of the samples of [`one_core`].
fn cpu_notes(samples: &[(&str, &str)]) -> (u8, String) {
    let dir = TempDir::new().expect("temporary directory");
    let (code, _, err) = summary(&one_core(dir.path(), samples));
    (code, err)
}

/// @verifies: REQ-KPI-016 -- trigger "a recording holds an unreliable CPU load", asserts response
///     "give a note that names CpuLoad2.mean as the value to use"
///
/// STATEMENT: If a recording holds an unreliable CPU load, the KPI summary shall give a note that
/// names CpuLoad2.mean as the value to use.
#[test]
fn req_req_kpi_016_unreliable_cpu_load() {
    // Given: idle shares of 100 % and 40 % where the counters say 25 % and 60 % idle
    let samples = [
        ("1000.00 500.00", "0 0 0 1000"),
        ("1004.00 504.00", "300 0 0 1100"),
        ("1008.00 505.60", "460 0 0 1340"),
    ];

    // When: it is summarised
    let (code, notes) = cpu_notes(&samples);

    // Then: a note gives the largest difference, 75, and the value to use
    assert_eq!((code, notes), (0, unreliable("75")));
}

#[test]
fn a_difference_up_to_10_points_or_a_single_sample_gives_no_note() {
    // Idle share 60 % where the counters say 50 % idle
    let limit = [
        ("1000.00 500.00", "0 0 0 1000"),
        ("1004.00 502.40", "200 0 0 1200"),
    ];
    // 4 % against 14 %: 10 points that come out a little above 10 as floats
    let rounded = [
        ("1000.00 500.00", "0 0 0 1000"),
        ("1004.00 503.84", "56 0 0 1344"),
    ];
    for samples in [&limit[..], &limit[..1], &rounded[..]] {
        assert_eq!(cpu_notes(samples), (0, String::new()), "{samples:?}");
    }
}

#[test]
fn an_interval_under_a_second_gives_no_note() {
    // Both sources say 25 % load in 4 s; then 0 % against 100 % in 0.5 s
    let samples = [
        ("1000.00 500.00", "0 0 0 1000"),
        ("1004.00 503.00", "100 0 0 1300"),
        ("1004.50 503.50", "150 0 0 1300"),
    ];

    assert_eq!(cpu_notes(&samples), (0, String::new()));
}

/// @verifies: REQ-KPI-017 -- asserts response "give in report.md the verdict on the recorded
///     device"
///
/// STATEMENT: The KPI summary shall give in report.md the verdict on the recorded device.
#[test]
fn req_req_kpi_017_verdict() {
    // Given: all below the limits; load 80 % for exactly 30 s; 4 % of the memory available; a
    // failed recording without an exceeded limit; a restart of the device without one
    let healthy = Recording::idle(20);
    let mut busy = Recording::idle(20);
    // Intervals of 4 s, then one of 2 s: 30 s in all
    for sample in &mut busy.system[1..8] {
        sample.load = 80.0;
    }
    for sample in &mut busy.system[8..] {
        sample.uptime -= 2.0;
    }
    busy.system[8].load = 80.0;
    let mut full = Recording::idle(20);
    full.system[5].available = 40_000;
    let mut failed = Recording::idle(20);
    failed.log = vec!["ERROR    Recording failed: connection lost".to_owned()];
    let mut restarted = Recording::idle(20);
    let mut after = restarted.system[0];
    after.uptime = 10.0;
    restarted.system.push(after);

    for (case, recording, expected) in [
        ("healthy", healthy, "**✔ Healthy**"),
        ("load", busy, "**⚠ Needs attention**"),
        ("memory", full, "**✖ Unhealthy**"),
        ("failed", failed, "**? Unclear**"),
        ("restart", restarted, "**⚠ Needs attention**"),
    ] {
        // When: it is summarised
        let dir = TempDir::new().expect("temporary directory");
        let report = recording.report(dir.path());

        // Then: the report gives the verdict
        assert_eq!(verdict(&report), expected, "{case}\n{report}");
    }
}

/// @verifies: REQ-KPI-018 -- asserts response "list in report.md the 5 most urgent findings"
///
/// STATEMENT: The KPI summary shall list in report.md the 5 most urgent findings of a recording.
#[test]
fn req_req_kpi_018_findings() {
    // Given: short memory, one leak, high load, disk wait, grown swap and two busy processes
    let dir = TempDir::new().expect("temporary directory");
    let mut recording = Recording::idle(101);
    for sample in &mut recording.system {
        sample.load = 90.0;
        sample.iowait = 20.0;
    }
    recording.system[50].available = 150_000;
    recording.system[100].swap = 100_000;
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        let i = i as u64;
        // 512 pages of 4 kB more in each sample: 2 MB every 20 s
        *tasks = vec![
            task(1, "leaking", 1000 * i, 1000 + 512 * i),
            task(2, "busy", 500 * i, 1000),
        ];
    }

    // When: it is summarised
    let report = recording.report(dir.path());

    // Then: the 5 most urgent findings, in their order, and the number of the others
    assert_eq!(
        findings(&report),
        [
            "Available memory fell to 15.0 %",
            "`leaking` keeps growing: suspected leak",
            "CPU load at or above 80 % for 400 s",
            "The CPU waits for the disk 20.0 % of the time",
            "Swap use grew by 97.7 MB",
        ],
        "{report}"
    );
    assert!(report.contains("\n1 more: see Health.\n"), "{report}");
}

/// @verifies: REQ-KPI-019 -- asserts response "list in report.md the 20 processes with the highest
///     memory growth"
///
/// STATEMENT: The KPI summary shall list in report.md the 20 processes with the highest memory
/// growth.
#[test]
fn req_req_kpi_019_memory_growth() {
    // Given: 21 processes, pages of 16 kB; process n grows by 64 n pages, that is n MB
    let dir = TempDir::new().expect("temporary directory");
    let mut recording = Recording::idle(10);
    recording.page_kb = Some(16);
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        *tasks = (1..=21)
            .map(|n| task(n, &format!("p{n}"), 1, 640 + 64 * u64::from(n) * i as u64))
            .collect();
    }

    // When: it is summarised
    let report = recording.report(dir.path());

    // Then: 20 of them, the highest growth first, in MB
    let rows = section(&report, "Processes by memory");
    let found: Vec<String> = rows
        .iter()
        .filter(|line| line.starts_with("| `"))
        .map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            format!("{} {} {} {}", cells[1], cells[3], cells[4], cells[5])
        })
        .collect();
    let expected: Vec<String> = (2..=21)
        .rev()
        .map(|n| format!("`p{n}` 10.0 {}.0 +{n}.0", 10 + n))
        .collect();
    assert_eq!(found, expected, "{report}");
    assert_eq!(rows.last(), Some(&"1 more process is left out."));
}

/// @verifies: REQ-KPI-027 -- asserts response "list in report.md the 10 processes with the highest
///     peak memory, each with its peak memory and the time of it"
///
/// STATEMENT: The KPI summary shall list in report.md the 10 processes with the highest peak memory,
/// each with its peak memory and the time of it.
#[test]
fn req_req_kpi_027_peak_memory() {
    // Given: pages of 16 kB, so 64 are 1 MB. p1 to p21 grow by 9n MB to 10 + 9n MB; `big` is large
    // and reaches its peak in one sample; `once` is seen once; `kthread` has no memory; s1 to s9 are
    // steady at 200 + 10n MB
    let dir = TempDir::new().expect("temporary directory");
    let mut recording = Recording::idle(50);
    recording.page_kb = Some(16);
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        let i = i as u64;
        *tasks = (1..=21)
            .map(|n| task(n, &format!("p{n}"), 1, 640 + 64 * u64::from(n) * i))
            .collect();
        tasks.push(task(30, "big", 1, if i == 4 { 99_968 } else { 25_600 }));
        if i == 6 {
            tasks.push(task(31, "once", 1, 19_200));
        }
        tasks.push(task(40, "kthread", 1, 0));
        tasks.extend(
            (1..=9).map(|n| task(40 + n, &format!("s{n}"), 1, (200 + 10 * u64::from(n)) * 64)),
        );
    }

    // When: it is summarised
    let report = recording.report(dir.path());

    // Then: beside a suspected leak, the 10 largest are listed with their peak and its time
    assert!(
        findings(&report)[0].ends_with("keeps growing: suspected leak"),
        "{report}"
    );
    let rows = section(&report, "Processes by memory");
    let found: Vec<String> = rows
        .iter()
        .filter(|line| line.starts_with("| `"))
        .map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            // Program, start, end, growth, peak, its time, MB per minute
            [1, 3, 4, 5, 6, 7, 8].map(|i| cells[i]).join(" ")
        })
        .collect();
    let growing = (2..=21).rev().map(|n| {
        let (growth, peak) = (9 * n, 10 + 9 * n);
        format!("`p{n}` 10.0 {peak}.0 +{growth}.0 {peak}.0 180 s")
    });
    let steady = (2..=9).rev().map(|n| {
        let mb = 200 + 10 * n;
        format!("`s{n}` {mb}.0 {mb}.0 +0.0 {mb}.0 0 s")
    });
    // The 10 highest peaks are those of `big`, `once` and s9 to s2; s1 has the eleventh
    let largest: Vec<String> = found
        .iter()
        .filter(|row| {
            ["`big`", "`once`", "`s"]
                .iter()
                .any(|name| row.starts_with(name))
        })
        .map(|row| {
            let cells: Vec<&str> = row.split(' ').collect();
            // Program, peak, its time
            [0, 4, 5, 6].map(|i| cells[i]).join(" ")
        })
        .collect();
    let ten: Vec<String> = ["`big` 1562.0 80 s".to_owned()]
        .into_iter()
        .chain(
            (2..=9)
                .rev()
                .map(|n| format!("`s{n}` {}.0 0 s", 200 + 10 * n)),
        )
        .chain(["`once` 300.0 120 s".to_owned()])
        .collect();
    assert_eq!(largest, ten, "{report}");
    // The table as a whole: above them the 20 processes that grew most (REQ-KPI-019), none of
    // which is among the 10 largest.
    // MB per minute is not part of the statement: compared without it
    let without_slope: Vec<&str> = found
        .iter()
        .map(|row| row.rsplit_once(' ').expect("cells").0)
        .collect();
    let expected: Vec<String> = growing
        .chain(["`big` 400.0 400.0 +0.0 1562.0 80 s".to_owned()])
        .chain(steady)
        .chain(["`once` – – – 300.0 120 s".to_owned()])
        .collect();
    assert_eq!(without_slope, expected, "{report}");
    assert!(found[29].ends_with(" –"), "{report}");
    assert_eq!(rows.last(), Some(&"2 more processes are left out."));
}

/// @verifies: REQ-KPI-020 -- asserts response "name in report.md the missing report part and the
///     reason"
///
/// STATEMENT: If a recording lacks the samples for a report part, the KPI summary shall name in
/// report.md the missing report part and the reason.
#[test]
fn req_req_kpi_020_missing_parts() {
    // Given: recordings that lack the samples for a report part
    let mut one_snapshot = Recording::idle(60);
    one_snapshot.snapshots = vec![0];
    let mut no_memory = Recording::idle(60);
    no_memory.page_kb = None;
    let mut no_stat = Recording::idle(60);
    no_stat.system.clear();
    let mut no_processes = Recording::idle(60);
    no_processes.processes.clear();
    let page = "process memory and its chart, suspected leaks: the page size is not known, because the recording \
                holds no process memory (left out with `--no-memory`, not readable, or not reached)";

    for (case, recording, expected) in [
        (
            "one snapshot",
            one_snapshot,
            &["change of memory with swap and heap: only one snapshot with process memory"][..],
        ),
        ("no process memory", no_memory, &[page]),
        (
            "no CPU and memory sample",
            no_stat,
            &[
                "CPU load and its chart, disk wait: `sysStat.csv` holds no sample, or only one, or its counters \
                 did not grow",
                "available memory and its chart, swap: `sysMem.csv` holds no sample",
            ],
        ),
        (
            "no process sample",
            no_processes,
            &[
                "process load and its chart, process memory and its chart, suspected leaks: `sysProc.csv` holds no sample",
            ],
        ),
    ] {
        // When: it is summarised
        let dir = TempDir::new().expect("temporary directory");
        let report = recording.report(dir.path());

        // Then: the report names each missing part with its reason
        let missing = section(&report, "Not in this report");
        for line in expected {
            let line = format!("- {line}");
            assert!(missing.contains(&line.as_str()), "{case}\n{report}");
        }
    }
}

/// @verifies: REQ-KPI-021 -- asserts response "draw each report chart for which a recording holds
///     the samples"
///
/// STATEMENT: The KPI summary shall draw each report chart for which a recording holds the samples.
#[test]
fn req_req_kpi_021_report_charts() {
    // Given: 76 s with load 10 %, 50 % once, a quarter of the memory available once; two processes
    // over 60 s, one with 30 % of a core in the mean and 45 % at its peak whose rss grows to 16 MB,
    // one with 15 %. And the same without memory samples.
    let mut recording = Recording::idle(20);
    recording.system[10].load = 50.0;
    recording.system[10].available = 250_000;
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        let ticks = [0, 900, 1200, 1800][i];
        let calm = 300 * i as u64;
        *tasks = vec![
            task(1, "busy", ticks, 1024 * (i as u64 + 1)),
            task(2, "calm", calm, 2048),
        ];
    }
    let dir = TempDir::new().expect("temporary directory");
    let without = TempDir::new().expect("temporary directory");
    recording.write(without.path());
    fs::write(
        without.path().join("sysMem.csv"),
        "marker;uptime;MemTotal;MemFree;MemAvailable;Buffers;Cached;SwapTotal;SwapFree\n",
    )
    .expect("own directory");

    // When: they are summarised
    let report = recording.report(dir.path());
    let report_without = report_of(without.path());

    // Then: the four charts show the values, and report.md shows them
    let chart = |name: &str| fs::read_to_string(dir.path().join(name)).expect("a chart");
    for (name, marks) in [
        (
            "report-cpu-load.svg",
            &["d=\"M64.0,255.6 L", " L696.0,255.6\""][..],
        ),
        (
            "report-memory-available.svg",
            &["cx=\"396.6\" cy=\"225.0\""],
        ),
        (
            "report-process-cpu.svg",
            &["H510.0 Q514.0,", "<line x1=\"646.0\""],
        ),
        (
            "report-process-memory.svg",
            &[" L439.8,112.8\"", "cx=\"439.8\" cy=\"112.8\""],
        ),
    ] {
        let svg = chart(name);
        for mark in marks {
            assert!(svg.contains(mark), "{name}: {mark}\n{svg}");
        }
        assert!(report.contains(&format!("]({name})")), "{report}");
    }
    // And without memory samples the three others
    let charts: Vec<bool> = [
        "report-cpu-load.svg",
        "report-memory-available.svg",
        "report-process-cpu.svg",
        "report-process-memory.svg",
    ]
    .iter()
    .map(|name| without.path().join(name).exists())
    .collect();
    assert_eq!(charts, [true, false, true, true], "{report_without}");
}

/// @verifies: REQ-KPI-022 -- trigger "a recording holds an output of top", asserts response "list
///     in report.md the program names of the first 10 processes in the busiest output of top"
///
/// STATEMENT: When a recording holds an output of top, the KPI summary shall list in report.md the
/// program names of the first 10 processes in the busiest output of top.
#[test]
fn req_req_kpi_022_output_of_top() {
    // `top` of procps gives shares of one core, that of BusyBox shares of all of the 2 cores.
    for (busybox, cores, unit) in [(false, 1, "one core"), (true, 2, "all cores")] {
        // Given: 11 processes, process n of which uses n % of one core around the busier output
        // and nothing else, and two outputs of top
        let mut recording = Recording::idle(20);
        recording.cores = cores;
        // The row after the one of the busier output
        recording.system[7].load = 60.0;
        for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
            *tasks = (1..=11)
                .map(|pid| {
                    task(
                        pid,
                        &format!("proc{pid}"),
                        20 * u64::from(pid) * u64::from(i > 1),
                        10,
                    )
                })
                .collect();
        }
        let dir = TempDir::new().expect("temporary directory");
        recording.write(dir.path());
        let quiet: Vec<(u32, u32)> = (1..=11).map(|pid| (pid, 1)).collect();
        let busy: Vec<(u32, u32)> = (1..=11).rev().map(|pid| (pid, pid + 20)).collect();
        let top = top_output(1004.0, busybox, 80, &quiet) + &top_output(1024.0, busybox, 40, &busy);
        fs::write(dir.path().join("top.txt"), top).expect("own directory");

        // When
        let report = report_of(dir.path());

        // Then: the first 10 rows of the busier output, by the names of the recording
        let top = section(&report, "top");
        let rows: Vec<&str> = top
            .iter()
            .filter(|line| line.starts_with("| `"))
            .copied()
            .collect();
        let expected: Vec<String> = (2..=11)
            .rev()
            .map(|pid| {
                let load = f64::from(pid) / f64::from(cores);
                format!("| `proc{pid}` | {pid} | {}.0 | 2.0 | {load:.1} |", pid + 20)
            })
            .collect();
        assert_eq!(rows, expected, "{report}");
        let text = top.join("\n");
        for part in [
            format!("% of {unit}"),
            "Output 2 of 2, of 00:17:04".to_owned(),
            "by `top` 60.0 %, by the counters 60.0 %".to_owned(),
        ] {
            assert!(text.contains(&part), "{part}\n{report}");
        }
        assert!(!report.contains("cmd"), "{report}");
    }
}

/// @verifies: REQ-KPI-023 -- trigger "two recordings are compared", asserts response "name in
///     comparison.md each compared figure that got worse"
#[test]
fn a_comparison_names_each_figure_that_got_worse() {
    let dir = TempDir::new().expect("a temporary directory");
    let (before, after) = pair(&AT_THE_LIMITS);
    let below = Changes {
        load: 14.5,
        iowait: 4.5,
        available: 451_000,
        swap: 51_100,
        app_ticks_per_step: 398,
        app_pages: 30_700,
        // 0.1 MB and 10 MB: a leak only later, with 9.9 MB more growth.
        leak_pages: (26, 2560),
        restart: false,
    };
    let (same_before, little_after) = pair(&below);

    let worse = compare(&dir.path().join("worse"), &before, &after);
    let little = compare(&dir.path().join("little"), &same_before, &little_after);

    for figure in [
        "Restart of the device",
        "Lowest available memory",
        "Mean CPU load",
        "Disk wait",
        "Swap growth",
        "Suspected leaks",
    ] {
        let row = table_row(&worse, figure);
        assert!(row.ends_with("| ⚠ worse |"), "{row}");
    }
    for heading in ["Programs by memory", "Programs by CPU"] {
        let rows = section(&worse, heading);
        assert!(
            rows.iter()
                .any(|row| row.starts_with("| `app` |") && row.ends_with("| ⚠ worse |")),
            "{worse}"
        );
    }
    assert!(
        worse.contains("\nWorse suspected leak: `leaky`\n"),
        "{worse}"
    );
    assert_eq!(verdict(&little), "**✔ Nothing got worse**", "{little}");
    assert!(!little.contains('⚠'), "{little}");
}

/// @verifies: REQ-KPI-024 -- trigger "the recordings given for a comparison are not comparable",
///     asserts response "name in comparison.md each reason"
#[test]
fn a_comparison_names_each_reason_that_rules_it_out() {
    let dir = TempDir::new().expect("a temporary directory");
    let before = Recording::idle(101);
    type Change = fn(&mut Recording);
    let cases: [(&str, Change, &[&str]); 6] = [
        (
            "startup",
            |later| shift(later, -980.0),
            &["only the recording after begins with the start of the device"],
        ),
        (
            "memory",
            |later| later.page_kb = None,
            &["only the recording before holds process memory, and reading it uses CPU time"],
        ),
        (
            "cores",
            |later| later.cores = 2,
            &["different number of cores: 1 and 2"],
        ),
        (
            "total",
            |later| later.total = 2_000_000,
            &["different total memory: 977 and 1953 MB"],
        ),
        (
            "length",
            |later| later.system.truncate(90),
            &["different length: 400 and 356 s"],
        ),
        (
            "two",
            |later| {
                later.cores = 2;
                later.total = 2_000_000;
            },
            &[
                "different number of cores: 1 and 2",
                "different total memory: 977 and 1953 MB",
            ],
        ),
    ];
    for (name, change, reasons) in cases {
        let mut after = Recording::idle(101);
        change(&mut after);
        // The process samples of a shorter recording end with it.
        let end = after.system.last().expect("a sample").uptime;
        after.processes.retain(|(uptime, _)| *uptime <= end);

        let text = compare(&dir.path().join(name), &before, &after);

        assert_eq!(verdict(&text), "**? Not comparable**", "{text}");
        let listed: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix("- "))
            .skip(2)
            .collect();
        assert_eq!(listed, reasons, "{text}");
        assert!(!text.contains('|'), "{text}");
    }
    let dir = dir.path().join("top");
    let (first, second) = (dir.join("before"), dir.join("after"));
    before.write(&first);
    before.write(&second);
    fs::write(second.join("top.txt"), "").expect("own directory");

    let text = compare_of(&first, &second, &[]);

    assert!(
        text.contains("\n- only the recording after ran top, which itself uses CPU time\n"),
        "{text}"
    );
}

/// @verifies: REQ-KPI-025 -- trigger "a startup recording is summarised", asserts response "give in
///     report.md the settling time of the device"
///
/// STATEMENT: When a startup recording is summarised, the KPI summary shall give in report.md the
/// settling time of the device.
#[test]
fn req_req_kpi_025_settling_time() {
    // Given: startup recordings from 20 to 136 s: one busy until 80 s but for one interval of 10 %
    // at 64 s, one with a load of exactly 50 % to the end, one idle from the start
    let dir = TempDir::new().expect("temporary directory");
    let late = Recording::startup(30).busy_where(|uptime| uptime <= 80.0 && uptime != 64.0);
    let mut never = Recording::startup(30);
    for sample in &mut never.system {
        sample.load = 50.0;
    }
    let early = Recording::startup(30);

    // When: each is summarised
    let reports = [("late", late), ("never", never), ("early", early)]
        .map(|(name, recording)| recording.report(&dir.path().join(name)));

    // Then: the report gives the settling time, in the sentence and in the section Startup
    for (report, sentence, line) in [
        (
            &reports[0],
            "The load settled 80 s after the start.",
            "- Settled after 80 s: from then on the load stayed below 50 % for at least 30 s.",
        ),
        (
            &reports[1],
            "The load had not settled by 136 s after the start.",
            "- Not settled by 136 s: the load was at or above 50 % until 136 s, and less than 30 s \
             were recorded after that.",
        ),
        (
            &reports[2],
            "The load had settled before the recording began, 20 s after the start.",
            "- Settled before the recording began: from 20 s on the load stayed below 50 % for at \
             least 30 s.",
        ),
    ] {
        assert!(report.contains(sentence), "{sentence}\n{report}");
        assert!(
            section(report, "Startup").contains(&line),
            "{line}\n{report}"
        );
    }
}

/// @verifies: REQ-KPI-026 -- trigger "a startup recording is summarised", asserts response "list in
///     report.md the 10 processes with the highest startup load in the first 120 seconds"
///
/// STATEMENT: When a startup recording is summarised, the KPI summary shall list in report.md the 10
/// processes with the highest startup load in the first 120 seconds.
#[test]
fn req_req_kpi_026_processes_of_the_startup() {
    // Given: a startup recording with process samples at 20, 40, ... 140 s: the processes 101 to
    // 110, the ID 100 + n using n ticks per second since its start at n s, one that starts at 72 s
    // and uses the most, and one that only the sample after 120 s lists, with more still
    let mut recording = Recording::startup(31);
    for (uptime, tasks) in &mut recording.processes {
        let time = *uptime as u64;
        *tasks = (1..=10)
            .map(|n: u32| {
                let ticks = u64::from(n) * time;
                let mut process = task(100 + n, &format!("p{n}"), ticks, 10);
                process.start = u64::from(n) * 100;
                process
            })
            .collect();
        if time > 60 {
            let mut late = task(111, "late", 2000, 10);
            late.start = 7200;
            tasks.push(late);
        }
        if time > 120 {
            tasks.push(task(112, "after", 99_999, 10));
        }
    }
    let dir = TempDir::new().expect("temporary directory");

    // When: it is summarised
    let report = recording.report(dir.path());

    // Then: the 10 with the most CPU time up to 120 s, each with its start and both CPU times
    let lines = section(&report, "Startup");
    let rows: Vec<&str> = lines
        .iter()
        .filter(|line| line.starts_with('|'))
        .copied()
        .collect();
    let mut expected = vec![
        "| Program | PID | Started after | CPU time until 60 s | CPU time until 120 s |".to_owned(),
        "|---|---|---|---|---|".to_owned(),
        "| `late` | 111 | 72 s | – | 20.0 s |".to_owned(),
    ];
    expected.extend((2..=10).rev().map(|n| {
        let (first, second) = (f64::from(n) * 0.6, f64::from(n) * 1.2);
        format!(
            "| `p{n}` | {} | {n} s | {first:.1} s | {second:.1} s |",
            100 + n
        )
    }));
    assert_eq!(rows, expected, "{report}");
}
