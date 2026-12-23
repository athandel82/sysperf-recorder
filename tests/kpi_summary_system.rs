//! Acceptance tests of the summary: a recording is made from known /proc data, then summarised.
//! The expected values are calculated by hand from that data.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

mod support;

use support::{FakeClock, FakeDevice, lines_of, record, run_args};

const CPU: &str = "KPI_CpuLoad.txt";
const MEMORY: &str = "KPI_MemoryUsage.txt";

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
    outcome.result().to_owned()
}

fn summary(directory: &Path) -> (u8, String, String) {
    let connect = |_: &_| panic!("a summary needs no device");
    let directory = directory.to_str().expect("UTF-8 path");
    run_args(&["summary", directory], &connect, &FakeClock::new())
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

/// The fields of the lines of a KPI file.
fn fields(file: &Path) -> Vec<Vec<String>> {
    lines_of(file)
        .iter()
        .map(|line| line.split_whitespace().map(str::to_owned).collect())
        .collect()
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

#[test]
fn a_file_without_samples() {
    for keep in [0, 1] {
        let dir = TempDir::new().expect("temporary directory");
        let directory = recording(dir.path(), 10, NEW_KERNEL);
        let file = directory.join("sysMem.csv");
        let text: String = lines_of(&file)
            .iter()
            .take(keep)
            .map(|l| format!("{l}\n"))
            .collect();
        fs::write(&file, text).expect("own directory");

        let (code, _, err) = summary(&directory);

        assert_eq!(
            (code, err),
            (1, format!("error: {}: holds no sample\n", file.display()))
        );
        assert!(!directory.join(CPU).exists());
    }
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
