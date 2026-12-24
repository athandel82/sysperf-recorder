//! Records and summarises the samples of `tests/samples/`, one load in the form of five kernels.
//! It also runs `tools/collect-sample.sh`, which makes such a sample on a device. It carries no
//! requirement link.
//!
//! The load has 2 cores and three moments, 4 seconds apart. In the first interval 200 of 800 clock
//! ticks are busy, in the second 400 of 800. Where the idle time of `/proc/uptime` is right, the
//! cores are idle for 6 of 8 and for 4 of 8 seconds; where it lags, for 0.5 of 8 and then for 9.5
//! of 8 seconds, which is limited to 100 % (D0017).

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

use crate::sample_device::{SampleDevice, busybox, moments};
use crate::support;

use support::kpi::rows_of;
use support::{FakeClock, fake_program, lines_of, local_config, run_config};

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
    err: String,
}

/// The note about an idle time that the counters contradict by up to `points` percentage points.
fn unreliable(points: &str) -> String {
    format!(
        "note: CpuLoad.mean, CpuLoad.min and CpuLoad.max are unreliable: idle time and CPU counters \
         differ by up to {points} percentage points; use CpuLoad2.mean\n"
    )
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
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    Recording {
        result: outcome.result().to_owned(),
        out: outcome.out,
        err: outcome.err,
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
        let note = if form.idle_late {
            unreliable("69")
        } else {
            String::new()
        };
        assert_eq!(recording.err, note, "{name} with {top_file:?}");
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
    // A further sample may lag, by any number of points; nothing else is said.
    let (start, end) = (unreliable("#"), "percentage points; use CpuLoad2.mean\n");
    let start = start.split('#').next().expect("a first part");
    let err = recording.err.as_str();
    assert!(
        err.is_empty()
            || (err.lines().count() == 1 && err.starts_with(start) && err.ends_with(end)),
        "{sample:?}: {err}"
    );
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

/// The programs the script needs beside the shell's own.
const SCRIPT_PROGRAMS: [&str; 9] = [
    "cat", "grep", "id", "mkdir", "rm", "sed", "sleep", "top", "uname",
];

fn collect_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/collect-sample.sh")
}

/// A shell for the script that finds `fakes`, pairs of name and script, before the real programs.
/// With `SAMPLE_BUSYBOX` the shell and the real programs are that BusyBox.
fn shell(dir: &Path, fakes: &[(&str, &str)]) -> Command {
    let mut path = vec![dir.join("bin")];
    let mut shell = match &busybox() {
        Some(busybox) => {
            for name in SCRIPT_PROGRAMS {
                let body = format!("exec '{}' {name} \"$@\"", busybox.display());
                fake_program(dir, name, &body);
            }
            let mut shell = Command::new(busybox);
            shell.arg("sh");
            shell
        }
        None => {
            path.extend(env::split_paths(&env::var_os("PATH").expect("a PATH")));
            Command::new("/bin/sh")
        }
    };
    for (name, body) in fakes {
        fake_program(dir, name, body);
    }
    shell
        .env_clear()
        .env("PATH", env::join_paths(path).expect("a PATH"));
    shell
}

fn text_of(file: &Path) -> String {
    fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

fn assert_saved(output: &Output) {
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!((output.status.code(), err.as_ref()), (Some(0), ""));
}

/// Every file beneath `folder`.
fn files_of(folder: &Path) -> Vec<PathBuf> {
    support::directories(folder)
        .into_iter()
        .flat_map(|entry| {
            if entry.is_dir() {
                files_of(&entry)
            } else {
                vec![entry]
            }
        })
        .collect()
}

/// A process the test started, ended with it.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_script_saves_a_sample_of_this_machine() {
    let dir = TempDir::new().expect("temporary directory");
    let program = dir.path().join("Geheim42");
    // A child writes it: a file opened here could be inherited by another test's child.
    let copied = Command::new("sh")
        .args(["-c", "cp \"$(command -v sleep)\" \"$0\""])
        .arg(&program)
        .status()
        .expect("sh runs");
    assert!(copied.success());
    let secret = Started(Command::new(&program).arg("61").spawn().expect("it starts"));
    let sample = dir.path().join("sample");
    let home = dir.path().join("home");
    fs::create_dir(&home).expect("writable");

    // A folder named from the current one, as in the README's command for a device.
    let output = shell(dir.path(), &[])
        .arg(collect_script())
        .arg("sample")
        .current_dir(dir.path())
        .env("HOME", &home)
        .output()
        .expect("sh runs");

    assert_saved(&output);
    let mode = fs::metadata(&sample).expect("the folder").permissions();
    assert_eq!(mode.mode() & 0o777, 0o700);
    // Nothing is written beside the sample, and nothing of `top` stays in it.
    assert!(support::directories(&home).is_empty());
    assert!(!sample.join("procps").exists());
    let pid = secret.0.id();
    let stat = text_of(&sample.join(format!("1/proc/{pid}/stat")));
    assert!(stat.starts_with(&format!("{pid} (xxxxxx00) ")), "{stat}");
    for file in files_of(&sample) {
        let text = String::from_utf8_lossy(&fs::read(&file).expect("a file")).into_owned();
        assert!(!text.contains("Geheim"), "{}", file.display());
    }
    check_sample(&sample);
}

/// The fields of a `stat` line after the name and the state.
const STAT_FIELDS: &str = "1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1";

#[test]
fn the_script_masks_names_and_keeps_forms() {
    let dir = TempDir::new().expect("temporary directory");
    let root = dir.path().join("root");
    let write = |file: &str, text: &str| {
        let file = root.join(file);
        fs::create_dir_all(file.parent().expect("a folder")).expect("writable");
        fs::write(file, text).expect("writable");
    };
    write("etc/issue", "Geheim OS 12\n");
    write("proc/uptime", "100.00 50.00\n");
    write("proc/stat", "cpu  1 2 3 4\ncpu0 1 2 3 4\nctxt 5\n");
    write("proc/meminfo", "MemTotal:  1024 kB\n");
    let stats = [
        ("700", "(Sec ret9)", "(xxx xxx0)"),
        ("701", "(a) S 1 (Geheim7)", "(x) x 0 (xxxxxx0)"),
        ("702", "(Geh\neim)", "(xxx\nxxx)"),
    ];
    for (pid, name, _) in stats {
        write(
            &format!("proc/{pid}/stat"),
            &format!("{pid} {name} S {STAT_FIELDS}\n"),
        );
    }
    let start = "1f00-2f00 r-xp 00000000 08:02 12   ";
    let mappings = [
        (
            "/opt/Geheim9/a b.so (deleted)",
            "/xxx/xxxxxx0/x x.xx (deleted)",
        ),
        ("[anon:Geheim1]", "[anon:xxxxxx0]"),
        ("[anon_shmem:Geheim]", "[anon_shmem:xxxxxx]"),
        ("[heap]", "[heap]"),
        ("[stack:421]", "[stack:421]"),
        ("", ""),
        ("[geheim]", "[xxxxxx]"),
    ];
    let mut smaps = String::new();
    let mut masked = String::new();
    for (name, saved) in mappings {
        smaps += &format!("{start}{name}\n");
        masked += &format!("{start}{saved}\n");
    }
    // The last two lines are no mapping of the kernel: nothing of them is kept.
    smaps += "Rss:        4 kB\nVmFlags: rd wr \n1f-2f Geheim\nGeheim\n";
    masked += "Rss:        4 kB\nVmFlags: rd wr \n0x-0x xxxxxx\nxxxxxx\n";
    write("proc/700/smaps", &smaps);
    let sample = dir.path().join("sample");

    let output = shell(dir.path(), &[("top", "echo Geheim")])
        .arg(collect_script())
        .arg(&sample)
        .env("SYSPERF_ROOT", &root)
        .output()
        .expect("sh runs");

    assert_saved(&output);
    let saved = |file: &str| text_of(&sample.join(file));
    assert_eq!(saved("1/etc/issue"), "xxxxxx xx 00\n");
    assert_eq!(saved("top.txt"), "x\n");
    for moment in ["1", "2"] {
        let proc = |file: &str| saved(&format!("{moment}/proc/{file}"));
        assert_eq!(proc("uptime"), "100.00 50.00\n");
        assert_eq!(proc("stat"), "cpu  1 2 3 4\ncpu0 1 2 3 4\n");
        assert_eq!(proc("meminfo"), "MemTotal:  1024 kB\n");
        for (pid, _, name) in stats {
            let expected = format!("{pid} {name} S {STAT_FIELDS}\n");
            assert_eq!(proc(&format!("{pid}/stat")), expected);
        }
        assert_eq!(proc("700/smaps"), masked);
    }
}

/// A `top` that first reads its standard input to the end and then prints two blocks with rows
/// that try to get a text out.
const HOSTILE_TOP: &str = r#"[ -z "$(cat)" ] || exit 1   # it was given the rest of the script
[ "$1" = -V ] && { echo 'top from procps-ng 4.0.2'; exit; }
i=0
while [ $i -lt 2 ]; do i=$((i+1))
cat <<'E'
top - 10:00:01 up 1 day,  1:02,  2 users,  load average: 0.50, 0.20, 0.10
Tasks:   3 total,   1 running,   2 sleeping,   0 stopped,   0 zombie
Mem: Geheim

  PID USER      PR  NI    VIRT    RES    SHR S  %CPU %MEM     TIME+ COMMAND
  420 joe42     20   0   10240   3600    400 S  40.0  0.4   0:05.00 app --pin 4711 PID COMMAND
    7 4711      20   0   10240   3600    400 S  40.0  0.4   0:05.00 Geheim
    8 4joe-1    20   0   10240   3600    400 S  40.0  0.4   0:05.00 PID USER COMMAND
Mem: Geheim
Tasks: Geheim
CPU: 4711
Geheim 4711
    5 root      20   0   10240   3600    400 S  40.0  0.4   0:05.00 Geheim7 b
PID                                                                      COMMAND
PID Geheim COMMAND
    9 root      20   0   10240   3600    400 S  40.0  0.4   0:05.00 Geheim

E
done"#;

/// What is saved of one block of `HOSTILE_TOP`.
const MASKED_BLOCK: &str = "\
top - 10:00:01 up 1 day,  1:02,  2 users,  load average: 0.50, 0.20, 0.10
Tasks:   3 total,   1 running,   2 sleeping,   0 stopped,   0 zombie
x

  PID USER      PR  NI    VIRT    RES    SHR S  %CPU %MEM     TIME+ COMMAND
  420 xxxxx     20   0   10240   3600    400 x  40.0  0.4   0:05.00 x
    7 4711      20   0   10240   3600    400 x  40.0  0.4   0:05.00 x
    8 xxxxxx    20   0   10240   3600    400 x  40.0  0.4   0:05.00 x
x
x
x
x
    5 xxxx      20   0   10240   3600    400 x  40.0  0.4   0:05.00 x
x
x
    9 xxxx      20   0   10240   3600    400 x  40.0  0.4   0:05.00 x

";

#[test]
fn hostile_rows_of_top_are_masked() {
    let dir = TempDir::new().expect("temporary directory");
    let sample = dir.path().join("sample");

    // The script comes from standard input, as over SSH. What follows it is more than a shell reads
    // ahead, so a `top` that is given this input finds some.
    let input = dir.path().join("input");
    let rest = "# rest\n".repeat(10_000);
    fs::write(&input, text_of(&collect_script()) + &rest).expect("writable");
    let output = shell(dir.path(), &[("top", HOSTILE_TOP)])
        .arg("-s")
        .arg(&sample)
        .stdin(File::open(&input).expect("the input"))
        .output()
        .expect("sh runs");

    assert_saved(&output);
    assert_eq!(text_of(&sample.join("top.txt")), MASKED_BLOCK.repeat(2));
    let about = text_of(&sample.join("about.txt"));
    assert!(about.contains("\ntools: procps-ng 4.0.2\n"), "{about}");
}

#[test]
fn the_script_saves_nothing_when_sed_cannot_mask() {
    let dir = TempDir::new().expect("temporary directory");
    let sample = dir.path().join("sample");

    let output = shell(dir.path(), &[("sed", "exec cat")])
        .arg(collect_script())
        .arg(&sample)
        .output()
        .expect("sh runs");

    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(!sample.exists());
}
