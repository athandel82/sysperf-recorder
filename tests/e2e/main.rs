//! The built program on this machine, without a fake: needs `/proc` and about 15 seconds.

// End-to-end tests are no measured level: never run with coverage, their lines would only count as untested.
// `cargo llvm-cov` sets `coverage`; allowed here and on `renewing` in `integration/examples_system.rs`
// only, so that no other file can be left out unnoticed.
#![allow(unexpected_cfgs)]
#![cfg(not(coverage))]

use std::fs;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

/// A process of the test that keeps one core busy; dropping it ends it.
struct Busy(Child);

impl Drop for Busy {
    fn drop(&mut self) {
        // Fails only when it has ended.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The CPU time of a process in clock ticks.
fn ticks(pid: u32) -> u64 {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).expect("a running process");
    let (_, fields) = text.rsplit_once(')').expect("a name");
    let fields: Vec<&str> = fields.split_whitespace().collect();
    let number = |index: usize| fields[index].parse::<u64>().expect("a number");
    number(11) + number(12)
}

/// The number of cores that count in `/proc/uptime`.
fn cores() -> usize {
    let text = fs::read_to_string("/proc/stat").expect("a Linux machine");
    text.lines()
        .filter(|line| line.starts_with("cpu") && !line.starts_with("cpu "))
        .count()
}

/// `Rss` and `Swap` of a process in kB.
fn process_memory(pid: u32) -> f64 {
    let text = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).expect("a running process");
    let value = |name: &str| {
        let line = text.lines().find(|line| line.starts_with(name));
        let value = line.and_then(|line| line.split_whitespace().nth(1));
        value.expect("the field").parse::<f64>().expect("a number")
    };
    value("Rss:") + value("Swap:")
}

/// A field of `/proc/meminfo` in MB.
fn memory(name: &str) -> f64 {
    let text = fs::read_to_string("/proc/meminfo").expect("a Linux machine");
    let line = text
        .lines()
        .find(|line| line.starts_with(&format!("{name}:")));
    let value = line.and_then(|line| line.split_whitespace().nth(1));
    value.expect("the field").parse::<f64>().expect("a number") / 1024.0
}

/// The rows of a KPI file as their fields, without the header.
fn rows(directory: &Path, name: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(directory.join(name)).expect("the KPI file");
    let rows = text.lines().skip(1);
    rows.map(|row| row.split_whitespace().map(str::to_owned).collect())
        .collect()
}

fn number(row: &[String], column: usize) -> f64 {
    row[column].parse().expect("a number, not NaN")
}

#[test]
#[ignore = "records this machine for about 15 seconds"]
fn a_recording_of_this_machine_has_plausible_kpis() {
    // Given: a process that keeps one core busy, and the memory of this machine, read all the time
    let dir = TempDir::new().expect("temporary directory");
    let result = dir.path().join("result");
    let config = format!(
        "host:\n  connection: local\nresult_dir: {}\n",
        result.display()
    );
    fs::write(dir.path().join("config.yaml"), config).expect("own directory");
    let busy = Command::new("sh")
        .args(["-c", "while :; do :; done"])
        .spawn();
    let busy = Busy(busy.expect("sh runs"));
    let pid = busy.0.id();
    let cores = cores();
    let ticks_before = ticks(pid);
    let done = AtomicBool::new(false);

    // When: the built program records this machine
    let (output, used) = thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut used = Vec::new();
            while !done.load(Ordering::Relaxed) {
                let total = memory("MemTotal");
                used.push([total - memory("MemFree"), total - memory("MemAvailable")]);
                thread::sleep(Duration::from_millis(200));
            }
            used
        });
        let output = Command::new(env!("CARGO_BIN_EXE_sysperf-recorder"))
            .args(["test", "short", "-t", "13"])
            .current_dir(dir.path())
            .output();
        done.store(true, Ordering::Relaxed);
        (
            output.expect("the built program runs"),
            reader.join().expect("the memory"),
        )
    });
    let ticks_after = ticks(pid);

    // Then: it succeeds without a note, and prints where the files are
    let error = String::from_utf8_lossy(&output.stderr);
    assert_eq!((output.status.code(), error.as_ref()), (Some(0), ""));
    let directory = String::from_utf8(output.stdout).expect("UTF-8 path");
    let directory = Path::new(directory.trim_end());

    let report = fs::read_to_string(directory.join("report.md")).expect("a report");
    assert!(report.starts_with("# `"), "{report}");

    // The load of all cores is a percentage, and the busy process has its part in it
    let load = rows(directory, "KPI_CpuLoad.txt");
    let [load] = load.as_slice() else {
        panic!("one phase: {load:?}")
    };
    let [mean, counters, min, max] = [1, 2, 3, 4].map(|column| number(load, column));
    assert!(
        0.0 <= min && min <= mean && mean <= max && max <= 100.0,
        "{load:?}"
    );
    assert!((0.0..=100.0).contains(&counters), "{load:?}");
    assert_eq!(load[5], "4", "{load:?}");

    // The plots are pictures, and their values end with a percentage
    for name in ["CpuLoad2.png", "Memory.png"] {
        let content = fs::read(directory.join(name)).expect("a picture");
        assert!(content.starts_with(b"\x89PNG\r\n\x1a\n"), "{name}");
    }
    let shares = rows(directory, "CpuLoad2.txt");
    let last = shares.last().expect("a sample");
    assert!((0.0..=100.0).contains(&number(last, 9)), "{last:?}");

    // The memory is what the kernel reported meanwhile
    let memory_row = rows(directory, "KPI_MemoryUsage.txt").remove(0);
    let total = memory("MemTotal");
    assert_eq!(memory_row[5], format!("{total:.2}"));
    for (percent, mb, index) in [(1, 3, 0), (2, 4, 1)] {
        assert!(
            (0.0..=100.0).contains(&number(&memory_row, percent)),
            "{memory_row:?}"
        );
        // The program reads at other moments than this test
        let slack = total * 0.02;
        let seen = used.iter().map(|one| one[index]);
        let low = seen.clone().fold(f64::INFINITY, f64::min) - slack;
        let high = seen.fold(0.0, f64::max) + slack;
        assert!(
            (low..=high).contains(&number(&memory_row, mb)),
            "{memory_row:?}: {low} to {high}"
        );
    }

    // No process uses more than all cores, and the busy one what the kernel counted
    let top = rows(directory, "KPI_ProcTop.txt");
    // Ticks are counted whole
    let whole = 100.0 * cores as f64 + 1.0;
    assert!(
        top.iter()
            .all(|row| (0.0..=whole).contains(&number(row, 2))),
        "{top:?}"
    );
    let row = top
        .iter()
        .find(|row| row[0] == pid.to_string())
        .expect("the busy process");
    let ticks = number(row, 3);
    assert!(
        0.0 < ticks && ticks <= (ticks_after - ticks_before) as f64,
        "{row:?}"
    );
    let used_by_one = number(row, 2);
    assert!(used_by_one <= 101.0, "one thread: {row:?}");
    // What one process used is part of the load of the machine
    assert!(mean * cores as f64 >= used_by_one * 0.8, "{load:?} {row:?}");

    // And its memory is known in both snapshots
    let memories = rows(directory, "KPI_MemoryTop_Total.txt");
    let row = memories
        .iter()
        .find(|row| row[0] == pid.to_string())
        .expect("the busy process");
    let kernel = process_memory(pid);
    for column in [2, 3] {
        let memory = number(row, column);
        assert!(
            (kernel * 0.8..=kernel * 1.2).contains(&memory),
            "{row:?}: {kernel} kB"
        );
    }
}
