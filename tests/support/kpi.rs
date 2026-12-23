//! Shared by the tests of the summary: fake `/proc` answers, recordings and the KPI files.

use std::fs;
use std::path::{Path, PathBuf};

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};

use super::{FakeClock, FakeDevice, directories, lines_of, local_config, run_args, run_config};

/// A process in one process sample: ID, start time, name, `utime` and `stime`.
pub type Listed = (u32, u64, &'static str, u64, u64);

/// The `stat` lines of processes that have memory of their own.
pub fn stat_lines(processes: &[Listed]) -> String {
    processes
        .iter()
        .map(|(pid, start, name, user, system)| {
            // The fields from `state` on: `utime` is the 12th, `starttime` the 20th, then `vsize`.
            let mut fields = vec!["0".to_owned(); 22];
            fields[0] = "S".to_owned();
            fields[11] = user.to_string();
            fields[12] = system.to_string();
            fields[19] = start.to_string();
            fields[20] = "4096".to_owned();
            format!("{pid} ({name}) {}\n", fields.join(" "))
        })
        .collect()
}

/// A mapping of `smaps`: the path as the kernel writes it, `Rss`, `Swap` and `Anonymous` in kB.
pub type Mapping = (&'static str, u64, u64, u64);

/// The answer to the memory command; a process without mappings cannot be read.
pub fn smaps(processes: &[(u32, &[Mapping])]) -> String {
    let mut text = String::new();
    for (pid, mappings) in processes {
        text.push_str(&format!("=== {pid}\n"));
        if mappings.is_empty() {
            text.push_str("=== unreadable\n");
        }
        for (path, rss, swap, anonymous) in *mappings {
            text.push_str(&format!(
                "55d0c0000000-55d0c0001000 rw-p 00000000 00:00 0 {path}\nRss: {rss} kB\nSwap: {swap} kB\nAnonymous: {anonymous} kB\n"
            ));
        }
    }
    text
}

pub fn summary(directory: &Path) -> (u8, String, String) {
    let connect = |_: &_| panic!("a summary needs no device");
    let directory = directory.to_str().expect("UTF-8 path");
    run_args(&["summary", directory], &connect, &FakeClock::new())
}

/// Removes the KPI files that `test` wrote, so that a test sees only those of its own summary.
pub fn without_kpi_files(directory: &Path) -> PathBuf {
    for file in directories(directory) {
        let name = file.file_name().expect("a name").to_string_lossy();
        if name.starts_with("KPI_") {
            fs::remove_file(&file).expect("own directory");
        }
    }
    directory.to_owned()
}

/// The fields of the lines of a KPI file.
pub fn fields(file: &Path) -> Vec<Vec<String>> {
    lines_of(file)
        .iter()
        .map(|line| line.split_whitespace().map(str::to_owned).collect())
        .collect()
}

/// The lines of a KPI file as their fields, joined by one space.
pub fn rows_of(directory: &Path, name: &str) -> Vec<String> {
    fields(&directory.join(name))
        .iter()
        .map(|line| line.join(" "))
        .collect()
}

/// Runs `test` with `args`, the scenario first, on a local connection to a fake device and returns
/// the result directory. `cpu_samples` and `process_samples` are whole answers of the sample and of
/// the process command; `memory` answers the memory commands, the fake's own answer if empty.
pub fn record_scenario(
    dir: &Path,
    args: &[&str],
    cpu_samples: &[String],
    process_samples: &[String],
    memory: &[String],
) -> PathBuf {
    fs::create_dir_all(dir).expect("own directory");
    let mut device = FakeDevice::new(cpu_samples.iter().cloned().map(Ok))
        .answering("=== processes", process_samples.iter().cloned().map(Ok));
    if !memory.is_empty() {
        device = device.answering("/smaps", memory.iter().cloned().map(Ok));
    }
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    let mut all = vec!["test"];
    all.extend(args);
    let outcome = run_config(dir, &local_config(dir), &all, &connect, &FakeClock::new());
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    without_kpi_files(outcome.result())
}
