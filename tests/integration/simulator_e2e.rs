//! The built program records each scenario from a simulated device in a separate process, over SSH,
//! and every KPI is compared with the load that device simulates.
//!
//! The expected values are calculated from the uptimes at which the device answered, so that a
//! loaded machine cannot fail a test.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use tempfile::TempDir;

use crate::device_model::{
    CORES, LIBRARY_RSS, MEM_TOTAL, Memory, PROCESSES, Process, cpu, files, mem_available, mem_free,
    top_list, uptime_file,
};
use crate::file_tree::confined;
use crate::program::Program;
use crate::simulator::SimulatedDevice;
use crate::support::kpi::fields;
use crate::support::{directories, fake_program, lines_of};

const LIMIT: Duration = Duration::from_secs(120);

/// The commands of the CPU samples, the process samples and the process memory.
const SAMPLES: &str = "/proc/meminfo";
const PROCESS_SAMPLES: &str = "=== processes";
const MEMORY_SAMPLES: &str = "/smaps";

struct Recording {
    dir: TempDir,
    device: SimulatedDevice,
    output: Output,
}

impl Recording {
    fn new(args: &[&str], fault: Option<&str>) -> Self {
        let dir = TempDir::new().expect("temporary directory");
        let device = SimulatedDevice::start(dir.path(), fault);
        let output = program(dir.path(), &device, args);
        Self {
            dir,
            device,
            output,
        }
    }

    fn result(&self) -> PathBuf {
        let results = directories(&self.dir.path().join("result"));
        assert_eq!(results.len(), 1, "one result directory: {}", self.err());
        results[0].clone()
    }

    fn err(&self) -> String {
        String::from_utf8_lossy(&self.output.stderr).into_owned()
    }
}

/// Runs the built program with `args`, configured for `device`.
fn program(dir: &Path, device: &SimulatedDevice, args: &[&str]) -> Output {
    // First in `PATH`: a program that by a fault runs the device commands here must not restart this
    // machine or drop its page cache.
    let host = dir.join("host");
    for name in ["reboot", "sync", "tee", "dd", "top"] {
        fake_program(&host, name, "exit 1");
    }
    let mut path = host.join("bin").into_os_string();
    path.push(":");
    path.push(env::var_os("PATH").expect("a PATH"));
    Program::start_as(dir, &device.config(), &path, dir, args).end_within(LIMIT)
}

/// Records `scenario` without a fault and checks what every scenario must show.
fn record(args: &[&str]) -> Recording {
    let mut all = vec!["test"];
    all.extend(args);
    let recording = Recording::new(&all, None);
    assert_eq!(
        recording.output.status.code(),
        Some(0),
        "{}",
        recording.err()
    );
    assert_eq!(recording.err(), "");
    check_kpis(&recording.result(), &recording.device);
    recording
}

/// Records a scenario that neither restarts the device nor reads it as a starting one.
fn record_running(args: &[&str]) -> Recording {
    let recording = record(args);
    for name in ["KPI_StartupTop_60.txt", "KPI_StartupTop_120.txt"] {
        assert!(!recording.result().join(name).exists(), "{name}");
    }
    assert!(recording.device.answered(SAMPLES)[0] >= 100_000);
    recording
}

/// The column `uptime` of a CSV file, in hundredths of a second.
fn uptimes(file: &Path) -> Vec<u64> {
    let lines = lines_of(file);
    let column = lines[0]
        .split(';')
        .position(|name| name == "uptime")
        .expect("a column uptime");
    lines[1..]
        .iter()
        .map(|line| {
            let value = line.split(';').nth(column).expect("an uptime");
            (value.parse::<f64>().expect("a number") * 100.0).round() as u64
        })
        .collect()
}

#[track_caller]
fn assert_near(found: &str, expected: f64, tolerance: f64, what: &str) {
    let found: f64 = found.parse().expect("a number");
    // The file has two decimals.
    assert!(
        (found - expected).abs() <= tolerance + 1e-9,
        "{what}: {found}, expected {expected}"
    );
}

/// The lines of a KPI file without its header.
fn rows(result: &Path, name: &str) -> Vec<Vec<String>> {
    fields(&result.join(name)).split_off(1)
}

/// The CPU load from `from` to `to` in percent of all cores.
fn load(from: u64, to: u64) -> f64 {
    let idle = cpu(to).idle - cpu(from).idle;
    (1.0 - idle as f64 / (CORES * (to - from)) as f64) * 100.0
}

fn check_cpu_load(result: &Path, device: &SimulatedDevice) {
    let samples = device.answered(SAMPLES);
    let rows = rows(result, "KPI_CpuLoad.txt");
    assert_eq!(rows.len(), 1);
    let [marker, mean, counter_mean, min, max, len] = &rows[0][..] else {
        panic!("six columns: {rows:?}");
    };
    assert_eq!(marker, "Test_Main");
    let whole = load(samples[0], samples[samples.len() - 1]);
    let intervals = samples.windows(2).map(|pair| load(pair[0], pair[1]));
    assert_near(counter_mean, whole, 0.01, "CpuLoad2.mean");
    // `idle_proc` holds whole percent.
    assert_near(mean, whole, 0.51, "CpuLoad.mean");
    let smallest = intervals.clone().fold(f64::INFINITY, f64::min);
    assert_near(min, smallest, 0.51, "CpuLoad.min");
    assert_near(max, intervals.fold(0.0, f64::max), 0.51, "CpuLoad.max");
    assert_eq!(len, &samples.len().to_string());
}

fn check_memory_usage(result: &Path, samples: &[u64]) {
    let rows = rows(result, "KPI_MemoryUsage.txt");
    assert_eq!(rows.len(), 1);
    let count = samples.len() as f64;
    let mean =
        |value: fn(u64) -> u64| samples.iter().map(|&t| value(t) as f64).sum::<f64>() / count;
    let used = mean(|t| MEM_TOTAL - mem_free(t));
    let really = mean(|t| MEM_TOTAL - mem_available(t));
    let total = MEM_TOTAL as f64;
    let expected = [
        used / total * 100.0,
        really / total * 100.0,
        used / 1024.0,
        really / 1024.0,
        total / 1024.0,
    ];
    assert_eq!(rows[0][0], "Test_Main");
    for (found, expected) in rows[0][1..6].iter().zip(expected) {
        assert_near(found, expected, 0.01, "KPI_MemoryUsage.txt");
    }
    assert_eq!(rows[0][6], samples.len().to_string());
}

fn check_process_loads(result: &Path, samples: &[u64]) {
    let mut expected: Vec<(&Process, u64, u64, u64, usize, f64)> = PROCESSES
        .iter()
        .filter_map(|process| {
            let seen: Vec<u64> = samples
                .iter()
                .copied()
                .filter(|&t| process.started(t))
                .collect();
            let (&first, &last) = (seen.first()?, seen.last()?);
            let total = process.ticks(last) - process.ticks(first);
            let user = process.user_ticks(last) - process.user_ticks(first);
            let system = process.system_ticks(last) - process.system_ticks(first);
            let load = total as f64 / (last - first) as f64 * 100.0;
            (total > 0).then_some((process, total, user, system, seen.len(), load))
        })
        .collect();
    expected.sort_by(|one, other| other.5.total_cmp(&one.5));
    let rows = rows(result, "KPI_ProcTop.txt");
    assert_eq!(rows.len(), expected.len(), "{rows:?}");
    for (row, (process, total, user, system, count, load)) in rows.iter().zip(expected) {
        assert_eq!(row[0], process.pid.to_string(), "{rows:?}");
        assert_eq!(row[1], process.name);
        assert_near(&row[2], load, 0.01, process.name);
        let counts = [total, user, system, count as u64].map(|value| value.to_string());
        assert_eq!(row[3..], counts, "{}", process.name);
    }
}

/// The value of a process at an uptime, in a file of the largest processes by memory.
type Content = fn(&Memory, u64) -> u64;

fn check_process_memory(result: &Path, samples: &[u64]) {
    let files: [(&str, Content); 5] = [
        ("HeapTotal", |memory, t| {
            memory.heap_rss_at(t) + memory.heap_swap
        }),
        ("HeapDelta", |memory, t| memory.heap_rss_at(t)),
        ("AnonTotal", |memory, _| memory.anonymous),
        ("AnonDelta", |memory, _| memory.anonymous),
        ("Total", |memory, t| {
            memory.heap_rss_at(t) + memory.heap_swap + memory.anonymous + LIBRARY_RSS
        }),
    ];
    let first = samples[0];
    let last = (samples.len() > 1).then(|| samples[samples.len() - 1]);
    for (name, value) in files {
        let rows = rows(result, &format!("KPI_MemoryTop_{name}.txt"));
        let expected: Vec<Vec<String>> = PROCESSES
            .iter()
            .filter(|process| process.started(last.unwrap_or(first)))
            .filter_map(|process| {
                let memory = process.memory.as_ref()?;
                let at = |t: u64| process.started(t).then(|| value(memory, t) as i64);
                let (start, end) = (at(first), last.and_then(at));
                let delta = end.zip(start).map(|(end, start)| end - start);
                let number = |value: Option<i64>| {
                    value.map_or_else(|| "NaN".to_owned(), |value| value.to_string())
                };
                Some(vec![
                    process.pid.to_string(),
                    process.name.to_owned(),
                    number(start),
                    number(end),
                    number(delta),
                ])
            })
            .collect();
        assert_eq!(rows, expected, "{name}");
    }
    if let Some(last) = last {
        let app = PROCESSES.iter().find(|one| one.name == "app").expect("app");
        let memory = app.memory.as_ref().expect("memory");
        assert!(memory.heap_rss_at(last) > memory.heap_rss_at(first));
    }
}

/// Compares the rows and every KPI file with what the device simulated when it answered.
fn check_kpis(result: &Path, device: &SimulatedDevice) {
    let samples = device.answered(SAMPLES);
    let processes = device.answered(PROCESS_SAMPLES);
    assert!(samples.len() >= 2 && processes.len() >= 2);
    assert_eq!(uptimes(&result.join("sysStat.csv")), samples);
    assert_eq!(uptimes(&result.join("sysMem.csv")), samples);
    let mut listed = uptimes(&result.join("sysProc.csv"));
    listed.dedup();
    assert_eq!(listed, processes);
    check_cpu_load(result, device);
    check_memory_usage(result, &samples);
    check_process_loads(result, &processes);
    check_process_memory(result, &device.answered(MEMORY_SAMPLES));
}

#[test]
fn the_model_gives_the_values_calculated_by_hand() {
    // t, logger, app, late_job, user, system, iowait, idle, uptime line, MemFree, app heap
    for (t, ticks, counters, line, free, heap) in [
        (
            1700,
            [155, 880, 320],
            [1017, 338, 85, 5360],
            "17.00 53.60\n",
            1_022_600,
            21_400,
        ),
        (
            2500,
            [235, 1240, 640],
            [1587, 528, 125, 7760],
            "25.00 77.60\n",
            1_021_800,
            22_200,
        ),
    ] {
        assert_eq!([2, 3, 4].map(|at: usize| PROCESSES[at].ticks(t)), ticks);
        let all = cpu(t);
        assert_eq!([all.user, all.system, all.iowait, all.idle], counters);
        assert_eq!(uptime_file(t), line);
        assert_eq!(mem_free(t), free);
        let app = PROCESSES[3].memory.as_ref().expect("memory");
        assert_eq!(app.heap_rss_at(t), heap);
    }
    // 2400 of 3200 ticks idle.
    assert_eq!(load(1700, 2500), 25.0);
    let list = top_list(2000, 1700);
    let app = list.lines().find(|line| line.ends_with(" app"));
    assert!(app.is_some_and(|line| line.contains(" 86.7 ")), "{list}");
    let written = files(800);
    assert!(written.iter().any(|(path, _)| path == "proc/300/smaps"));
    assert!(!written.iter().any(|(path, _)| path == "proc/400/stat"));
}

#[test]
fn a_command_that_leaves_the_tree_is_refused() {
    for command in [
        "cat /etc/passwd",
        "cat '/sys/x'",
        "dd of=/dev/sda",
        "cat </dev/nullx",
        "cat ../x",
        "cat ~/x",
        "cd ~root && cat x",
        "cd; cat x",
        "cat $x/etc/passwd",
        "cat $pid/etc/passwd",
        "cat ${PWD}x",
        "cat .''./x",
        "cat .*/.*/x",
        "cat \\/etc/passwd",
        "command -p sync",
        "pid=.; cat $pid./x",
        "pid=.; cat \"$pid\"./x",
    ] {
        assert!(!confined(command), "{command}");
    }
    for command in [
        "cat proc/[0-9]*/stat 2>/dev/null",
        "cat \"proc/$pid/smaps\"",
        "echo \"=== $pid\"; case $? in 0) echo ended;; esac",
    ] {
        assert!(confined(command), "{command}");
    }
}

#[test]
fn base_load() {
    record_running(&["base_load", "-t", "13"]);
}

#[test]
fn short() {
    record_running(&["short", "-t", "13"]);
}

#[test]
fn startup() {
    let recording = record(&["startup", "-t", "13"]);
    let first = recording.device.answered(SAMPLES)[0];
    assert!((500..=6000).contains(&first), "{first}");
    let processes = recording.device.answered(PROCESS_SAMPLES);
    for (name, window) in [
        ("KPI_StartupTop_60.txt", 6000),
        ("KPI_StartupTop_120.txt", 12_000),
    ] {
        let end = *processes
            .iter()
            .rfind(|&&t| t <= window)
            .expect("a sample in the window");
        let rows = rows(&recording.result(), name);
        let running: Vec<&Process> = PROCESSES.iter().filter(|one| one.ticks(end) > 0).collect();
        assert_eq!(rows.len(), running.len(), "{rows:?}");
        for process in running {
            let row = rows
                .iter()
                .find(|row| row[0] == process.pid.to_string())
                .unwrap_or_else(|| panic!("{} in {rows:?}", process.name));
            assert_eq!(row[3], process.start.to_string());
            let load = process.ticks(end) as f64 / end as f64 * 100.0;
            assert_near(&row[4], load, 0.01, process.name);
            assert_eq!(row[5], process.ticks(end).to_string());
        }
    }
}

#[test]
fn top_compare() {
    let recording = record_running(&["top_compare", "-t", "13"]);
    let top = fs::read_to_string(recording.result().join("top.txt")).expect("top.txt");
    let blocks: Vec<&str> = top.split("=== ").skip(1).collect();
    let answered = recording.device.answered("top -b");
    assert_eq!(blocks.len(), recording.device.answered(SAMPLES).len());
    assert_eq!(blocks.len(), answered.len());
    let app = PROCESSES.iter().find(|one| one.name == "app").expect("app");
    for (block, t) in blocks.iter().zip(answered) {
        let second = block
            .lines()
            .filter(|line| line.ends_with(" app"))
            .nth(1)
            .expect("app in both lists");
        let found = second.split_whitespace().rev().nth(1).expect("%CPU");
        let expected = (app.ticks(t + 300) - app.ticks(t)) as f64 / 300.0 * 100.0;
        assert_near(found, expected, 0.05, "%CPU of app");
    }
}

#[test]
fn fsread_stress() {
    let recording = record_running(&["fsread_stress", "-t", "13", "--file", "/data/file"]);
    assert!(!recording.device.answered("/data/file").is_empty());
}

#[test]
fn a_lost_connection_leaves_a_gap_and_right_kpis() {
    let recording = Recording::new(&["test", "base_load", "-t", "21"], Some("lost"));
    assert_eq!(
        recording.output.status.code(),
        Some(0),
        "{}",
        recording.err()
    );
    let result = recording.result();
    let log = fs::read_to_string(result.join("test.log")).expect("test.log");
    assert!(log.contains("Connected again after"), "{log}");
    let samples = uptimes(&result.join("sysStat.csv"));
    assert!(samples.is_sorted_by(|one, next| one < next), "{samples:?}");
    let gap = samples.windows(2).position(|pair| pair[1] - pair[0] >= 500);
    assert!(gap.is_some(), "{samples:?}");
    check_kpis(&result, &recording.device);
}

#[test]
fn a_restart_during_a_recording_ends_it_and_keeps_its_rows() {
    let recording = Recording::new(&["test", "base_load", "-t", "17"], Some("restarted"));
    let err = recording.err();
    assert_eq!(recording.output.status.code(), Some(1), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(
        err.contains("the device restarted while the connection was lost"),
        "{err}"
    );
    let result = recording.result();
    assert_eq!(uptimes(&result.join("sysStat.csv")).len(), 2);
    let directory = result.to_str().expect("UTF-8 path");
    let summary = program(
        recording.dir.path(),
        &recording.device,
        &["summary", directory],
    );
    let err = String::from_utf8_lossy(&summary.stderr);
    assert_eq!(summary.status.code(), Some(0), "{err}");
    check_cpu_load(&result, &recording.device);
    let report = fs::read_to_string(result.join("report.md")).expect("a report");
    assert!(report.contains("**⚠ Needs attention**"), "{report}");
    assert!(
        report.contains(". **The device restarted during the recording**"),
        "{report}"
    );
}
