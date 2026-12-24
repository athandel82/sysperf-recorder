//! Records and summarises the samples of `tests/samples/`, one load in the form of five kernels.
//! It carries no requirement link.
//!
//! The load has 2 cores and three moments, 4 seconds apart. In the first interval 200 of 800 clock
//! ticks are busy, in the second 400 of 800. Where the idle time of `/proc/uptime` is right, the
//! cores are idle for 6 of 8 and for 4 of 8 seconds; where it lags, for 0.5 of 8 and then for 9.5
//! of 8 seconds, which is limited to 100 % (D0017).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

use crate::sample_device::{SampleDevice, moments};
use crate::support;

use support::kpi::rows_of;
use support::{FakeClock, lines_of, local_config, run_config};

/// What differs between the samples.
struct Form {
    /// Whether the idle time of `/proc/uptime` lags.
    idle_late: bool,
    /// Whether `/proc/meminfo` has `MemAvailable`.
    available: bool,
    worker: &'static str,
    /// Start, end and delta of `[anonymous]` in the column `Total` and in `Anonymous`.
    anonymous: [&'static str; 2],
}

/// The result of one recording of a sample.
struct Recording {
    _dir: TempDir,
    result: PathBuf,
    out: String,
}

fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples")
}

/// Records `top_compare` over all moments of `sample`, whose `top` prints `top_file`: one CPU
/// sample per moment, and one process and process memory sample at the first and at the last.
fn record(sample: &Path, top_file: &Path) -> Recording {
    let dir = TempDir::new().expect("temporary directory");
    let time = (4 * (moments(sample) - 1) + 1).to_string();
    let bin = dir.path().to_owned();
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(SampleDevice::new(sample, top_file, &bin)))
    };
    let outcome = run_config(
        dir.path(),
        &local_config(dir.path()),
        &["test", "top_compare", "-t", &time],
        &connect,
        &FakeClock::new(),
    );
    assert_eq!((outcome.code, outcome.err.as_str()), (0, ""));
    Recording {
        result: outcome.result().to_owned(),
        out: outcome.out,
        _dir: dir,
    }
}

/// The values of a column of a CSV file, row by row, found by its name in the header.
fn columns(result: &Path, file: &str, names: &[&str]) -> Vec<Vec<String>> {
    let lines = lines_of(&result.join(file));
    let header: Vec<&str> = lines[0].split(';').collect();
    let places: Vec<usize> = names
        .iter()
        .map(|name| {
            header
                .iter()
                .position(|column| column == name)
                .unwrap_or_else(|| panic!("no column {name} in {file}"))
        })
        .collect();
    lines[1..]
        .iter()
        .map(|line| {
            let fields: Vec<&str> = line.split(';').collect();
            places.iter().map(|&at| fields[at].to_owned()).collect()
        })
        .collect()
}

/// Every CPU sample has in `top.txt` a heading with its time and the sample's output of `top`.
fn check_top(result: &Path, top_file: &Path) {
    let top = fs::read_to_string(top_file).expect("a file of top");
    let expected: String = columns(result, "sysStat.csv", &["host_time"])
        .iter()
        .map(|time| format!("=== {}\n{top}", time[0]))
        .collect();
    let written = fs::read_to_string(result.join("top.txt")).expect("top.txt");
    assert_eq!(written, expected);
}

/// The lines of every KPI file of a sample of `form`, calculated by hand.
fn expected(form: &Form) -> Vec<(&'static str, Vec<String>)> {
    let cpu_load = if form.idle_late {
        "Test_Main 47.00 37.50 0.00 94.00 3"
    } else {
        "Test_Main 37.50 37.50 25.00 50.00 3"
    };
    // Without `MemAvailable` free + buffers + cached − shared counts as available.
    let memory_usage = if form.available {
        "Test_Main 53.33 33.33 533.33 333.33 1000.00 3"
    } else {
        "Test_Main 53.33 30.33 533.33 303.33 1000.00 3"
    };
    let worker = form.worker;
    let [anonymous_total, anonymous_delta] = form.anonymous;
    let memory = if form.available {
        [
            "300.00 500.00 700.00",
            "300.00 500.00 700.00",
            "400.00 400.00 600.00",
        ]
    } else {
        [
            "270.00 500.00 730.00",
            "270.00 500.00 730.00",
            "370.00 400.00 630.00",
        ]
    };
    // `MemUsed_MB`, then `MemReallyUsed_MB`, `MemFree_MB`, `MemReallyAvailable_MB`.
    let memory_line = |time: &str, used: &str, values: &str, uptime: &str| {
        format!("{time} 1000.00 {used} {values} 50.00 200.00 200.00 100.00 100.00 {uptime}")
    };
    let startup = [
        "PID Command Age_Seconds StartTime_Ticks CPU_% TotalTime_Ticks Uptime_Seconds".to_owned(),
        "420 my_app 85.00 1500 7.59 820 108.00".to_owned(),
        "1 init 99.98 2 1.39 150 108.00".to_owned(),
        format!("57 {worker} 99.95 5 0.26 28 108.00"),
    ];
    let memory_top = |name: &str, rows: &[&str]| {
        let header = format!("ProcId ProcName {name}_Start {name}_End {name}_Delta");
        let mut lines = vec![header];
        lines.extend(rows.iter().map(|&row| row.to_owned()));
        lines
    };
    let lines = |lines: &[&str]| lines.iter().map(|&line| line.to_owned()).collect();
    vec![
        (
            "KPI_CpuLoad.txt",
            lines(&[
                "marker CpuLoad.mean CpuLoad2.mean CpuLoad.min CpuLoad.max CpuLoad.len",
                cpu_load,
            ]),
        ),
        (
            "KPI_MemoryUsage.txt",
            lines(&[
                "marker MemUsed.mean(%) MemReallyUsed.mean(%) MemUsed.mean(MB) \
                 MemReallyUsed.mean(MB) MemTotal(MB) count",
                memory_usage,
            ]),
        ),
        (
            "KPI_ProcTop.txt",
            vec![
                "PID Command CPU_% TotalTime_Delta UserTime_Delta SystemTime_Delta Samples"
                    .to_owned(),
                "420 my_app 40.00 320 240 80 2".to_owned(),
                format!("57 {worker} 1.00 8 0 8 2"),
            ],
        ),
        ("KPI_StartupTop_120.txt", startup.to_vec()),
        (
            "KPI_MemoryTop_HeapTotal.txt",
            memory_top(
                "HeapTotal",
                &["1 init 100 100 0", "420 my_app 2100 2700 600"],
            ),
        ),
        (
            "KPI_MemoryTop_HeapDelta.txt",
            memory_top(
                "HeapDelta",
                &["1 init 100 100 0", "420 my_app 2000 2600 600"],
            ),
        ),
        (
            "KPI_MemoryTop_AnonTotal.txt",
            memory_top("AnonTotal", &[anonymous_total]),
        ),
        (
            "KPI_MemoryTop_AnonDelta.txt",
            memory_top("AnonDelta", &[anonymous_delta]),
        ),
        (
            "KPI_MemoryTop_Total.txt",
            memory_top(
                "MemTotal",
                &["1 init 400 400 0", "420 my_app 3112 3752 640"],
            ),
        ),
        (
            "CpuLoad2.txt",
            lines(&[
                "Time_seconds System_pct User_pct Nice_pct SoftIRQ_pct IRQ_pct IOWait_pct \
                 Steal_pct Idle_pct Total_CPU_Load Uptime_Seconds",
                "0.00 NaN NaN NaN NaN NaN NaN NaN NaN NaN 100.00",
                "4.00 7.50 15.00 0.00 1.00 0.25 1.25 0.00 75.00 25.00 104.00",
                "8.00 10.00 37.50 0.00 1.00 0.25 1.25 0.00 50.00 50.00 108.00",
            ]),
        ),
        (
            "Memory.txt",
            vec![
                "Time_seconds MemTotal_MB MemUsed_MB MemReallyUsed_MB MemFree_MB \
                 MemReallyAvailable_MB Buffers_MB Cached_MB SwapTotal_MB SwapFree_MB \
                 SwapUsed_MB Uptime_Seconds"
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
                memory_line("0.00", "500.00", memory[0], "100.00"),
                memory_line("4.00", "500.00", memory[1], "104.00"),
                memory_line("8.00", "600.00", memory[2], "108.00"),
            ],
        ),
    ]
}

/// Records the sample once per output of `top` and compares every line of every KPI file.
fn check_form(name: &str, form: &Form) {
    let sample = samples().join(name);
    let mut tops: Vec<PathBuf> = support::directories(&sample)
        .into_iter()
        .filter(|file| {
            let name = file.file_name().expect("a name").to_string_lossy();
            name.starts_with("top") && name.ends_with(".txt")
        })
        .collect();
    tops.sort();
    assert!(tops.len() >= 2, "{tops:?}");
    for top_file in tops {
        let recording = record(&sample, &top_file);

        let result = &recording.result;
        let log = fs::read_to_string(result.join("test.log")).expect("test.log");
        assert!(!log.contains(" WARNING "), "{log}");
        let printed = format!("{}\n", result.display());
        assert_eq!(recording.out, printed);
        for (file, lines) in expected(form) {
            assert_eq!(rows_of(result, file), lines, "{file} with {top_file:?}");
        }
        assert!(!result.join("KPI_StartupTop_60.txt").exists());
        check_top(result, &top_file);
    }
}

#[test]
fn linux_3_0() {
    check_form(
        "linux-3.0",
        &Form {
            idle_late: false,
            available: false,
            worker: "kworker/0:1",
            anonymous: ["420 my_app 596 636 40", "420 my_app 576 616 40"],
        },
    );
}

#[test]
fn linux_3_10() {
    check_form(
        "linux-3.10",
        &Form {
            idle_late: true,
            available: false,
            worker: "kworker/0:1",
            anonymous: ["420 my_app 532 572 40", "420 my_app 512 552 40"],
        },
    );
}

#[test]
fn linux_4_4() {
    check_form(
        "linux-4.4",
        &Form {
            idle_late: true,
            available: true,
            worker: "kworker/0:1",
            anonymous: ["420 my_app 532 572 40", "420 my_app 512 552 40"],
        },
    );
}

#[test]
fn linux_5_10() {
    check_form(
        "linux-5.10",
        &Form {
            idle_late: true,
            available: true,
            worker: "kworker/0:1-events",
            anonymous: ["420 my_app 596 636 40", "420 my_app 576 616 40"],
        },
    );
}

#[test]
fn linux_6_12() {
    check_form(
        "linux-6.12",
        &Form {
            idle_late: false,
            available: true,
            worker: "kworker/0:1-events",
            anonymous: ["420 my_app 564 604 40", "420 my_app 544 584 40"],
        },
    );
}

/// The content of a file of a moment of a sample, if it has it.
fn file_of(sample: &Path, moment: usize, file: &str) -> Option<String> {
    fs::read_to_string(sample.join(moment.to_string()).join("proc").join(file)).ok()
}

/// The sum of the values of the lines `<name>: <number> kB`.
fn sum(text: &str, name: &str) -> u64 {
    text.lines()
        .filter_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        .map(|rest| {
            let number = rest.split_whitespace().next().expect("a value");
            number.parse::<u64>().expect("a number")
        })
        .sum()
}

/// Compares the CSV files of a recording with the files of the sample, read here by a few lines of
/// their own: it holds for any sample, whatever its values.
fn check_sample(sample: &Path) {
    let count = moments(sample);
    assert!((2..=3).contains(&count), "{sample:?}: {count} moments");
    let recording = record(sample, &sample.join("top.txt"));
    let result = &recording.result;
    check_counters(sample, result);
    check_memory(sample, result);
    check_processes(sample, result);
    check_process_memory(sample, result);
    check_top(result, &sample.join("top.txt"));
    for row in rows_of(result, "KPI_CpuLoad.txt").iter().skip(1) {
        let mean = row.split(' ').nth(2).expect("CpuLoad2.mean");
        let mean: f64 = mean.parse().expect("a number");
        assert!((0.0..=100.0).contains(&mean), "{sample:?}: {row}");
    }
}

fn check_counters(sample: &Path, result: &Path) {
    let lines = lines_of(&result.join("sysStat.csv"));
    assert_eq!(lines.len() - 1, moments(sample), "{sample:?}");
    for (moment, line) in (1..).zip(&lines[1..]) {
        let stat = file_of(sample, moment, "stat").expect("proc/stat");
        let total = stat.lines().find_map(|line| line.strip_prefix("cpu "));
        let counters: Vec<&str> = total.expect("a cpu line").split_whitespace().collect();
        // After the five leading columns.
        let written: Vec<&str> = line.split(';').skip(5).take(counters.len()).collect();
        assert_eq!(written, counters, "{sample:?} {moment}");
    }
}

fn check_memory(sample: &Path, result: &Path) {
    const FIELDS: [(&str, &str); 8] = [
        ("MemTotal", "MemTotal"),
        ("MemFree", "MemFree"),
        ("MemAvailable", "MemAvailable"),
        ("Buffers", "Buffers"),
        ("Cached", "Cached"),
        ("Active_anon", "Active(anon)"),
        ("Shmem", "Shmem"),
        ("SwapFree", "SwapFree"),
    ];
    let written = columns(result, "sysMem.csv", &FIELDS.map(|(column, _)| column));
    assert_eq!(written.len(), moments(sample), "{sample:?}");
    for (moment, row) in (1..).zip(written) {
        let meminfo = file_of(sample, moment, "meminfo").expect("proc/meminfo");
        let values = FIELDS.map(|(_, field)| {
            let line = meminfo
                .lines()
                .find_map(|line| line.strip_prefix(field)?.strip_prefix(':'));
            line.and_then(|rest| rest.split_whitespace().next())
                .unwrap_or_default()
                .to_owned()
        });
        assert_eq!(row, values, "{sample:?} {moment}");
    }
}

/// The processes of a moment that have a `stat` file: ID and the fields after the name.
fn listed(sample: &Path, moment: usize) -> BTreeMap<u32, Vec<String>> {
    let folder = sample.join(moment.to_string()).join("proc");
    support::directories(&folder)
        .iter()
        .filter_map(|process| {
            let pid = process.file_name()?.to_str()?.parse().ok()?;
            let stat = fs::read_to_string(process.join("stat")).ok()?;
            let (_, rest) = stat.rsplit_once(')').expect("a name");
            Some((pid, rest.split_whitespace().map(str::to_owned).collect()))
        })
        .collect()
}

/// The moments of the two snapshots, with the marker of their rows.
fn snapshots(sample: &Path) -> [(&'static str, usize); 2] {
    [("Test_Start", 1), ("Test_End", moments(sample))]
}

fn check_processes(sample: &Path, result: &Path) {
    let names = ["marker", "pid", "utime", "stime", "starttime"];
    let written = columns(result, "sysProc.csv", &names);
    for (marker, moment) in snapshots(sample) {
        let found: BTreeMap<u32, Vec<String>> = written
            .iter()
            .filter(|row| row[0] == marker)
            .map(|row| (row[1].parse().expect("a PID"), row[2..].to_vec()))
            .collect();
        // `utime`, `stime` and `starttime`, counted from `state`.
        let expected: BTreeMap<u32, Vec<String>> = listed(sample, moment)
            .into_iter()
            .map(|(pid, fields)| (pid, [11, 12, 19].map(|at| fields[at].clone()).to_vec()))
            .collect();
        assert_eq!(found, expected, "{sample:?} {marker}");
    }
    let log = fs::read_to_string(result.join("test.log")).expect("test.log");
    assert!(!log.contains("Process lines not understood"), "{log}");
}

fn check_process_memory(sample: &Path, result: &Path) {
    let written = columns(
        result,
        "sysSmaps.csv",
        &["marker", "ProcId", "Rss", "Total"],
    );
    let mut unreadable_lines = Vec::new();
    for (marker, moment) in snapshots(sample) {
        let processes = listed(sample, moment);
        // `vsize`: 0 for a process without memory of its own.
        let with_memory: Vec<u32> = processes
            .iter()
            .filter(|(_, fields)| fields[20] != "0")
            .map(|(&pid, _)| pid)
            .collect();
        let mut unreadable = 0;
        for &pid in &with_memory {
            let rows: Vec<&Vec<String>> = written
                .iter()
                .filter(|row| row[0] == marker && row[1] == pid.to_string())
                .collect();
            let Some(smaps) = file_of(sample, moment, &format!("{pid}/smaps")) else {
                unreadable += 1;
                assert!(rows.is_empty(), "{sample:?} {marker} {pid}");
                continue;
            };
            let added = |column: usize| -> u64 {
                rows.iter()
                    .map(|row| row[column].parse::<u64>().unwrap_or(0))
                    .sum()
            };
            let rss = sum(&smaps, "Rss");
            let expected = (rss, rss + sum(&smaps, "Swap"));
            assert_eq!((added(2), added(3)), expected, "{sample:?} {marker} {pid}");
        }
        if unreadable > 0 {
            let count = with_memory.len();
            unreadable_lines.push(format!(
                "Process memory not readable: {unreadable} of {count} processes"
            ));
        }
    }
    let log = fs::read_to_string(result.join("test.log")).expect("test.log");
    let found: Vec<&str> = log
        .lines()
        .filter_map(|line| {
            let at = line.find("Process memory not readable")?;
            line.get(at..)
        })
        .collect();
    assert_eq!(found, unreadable_lines, "{sample:?}");
}

#[test]
fn every_sample_is_recorded_as_it_is() {
    let found = support::directories(&samples());
    assert!(!found.is_empty());
    for sample in found {
        check_sample(&sample);
    }
}
