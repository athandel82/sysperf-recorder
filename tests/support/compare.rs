//! Runs `compare` on recordings of `report`, and a pair of them that differs in each figure. Only the
//! targets that compare include it, so that coverage does not count it where nothing calls it.

// No test target uses every helper.
#![allow(dead_code)]

use std::fs;
use std::path::Path;

use crate::support::report::{Recording, task};
use crate::support::{FakeClock, run_args};

/// Writes both recordings into `dir` and compares them, which must succeed; returns
/// `comparison.md`.
pub fn compare(dir: &Path, before: &Recording, after: &Recording) -> String {
    let (before_dir, after_dir) = (dir.join("before"), dir.join("after"));
    before.write(&before_dir);
    after.write(&after_dir);
    compare_of(&before_dir, &after_dir, &[])
}

/// Runs `compare` on two result directories with the further arguments `args`; returns the exit
/// code, standard output and standard error.
pub fn run_compare(before: &Path, after: &Path, args: &[&str]) -> (u8, String, String) {
    let path = |directory: &Path| directory.to_str().expect("UTF-8 path").to_owned();
    let (before, after) = (path(before), path(after));
    let mut all = vec!["compare", &before, &after];
    all.extend(args);
    run_args(
        &all,
        &|_| panic!("a comparison needs no device"),
        &FakeClock::new(),
    )
}

/// As [`run_compare`], which must succeed; returns `comparison.md`.
pub fn compare_of(before: &Path, after: &Path, args: &[&str]) -> String {
    let (code, _, err) = run_compare(before, after, args);
    assert_eq!(code, 0, "{err}");
    fs::read_to_string(after.join("comparison.md")).expect("a comparison")
}

/// Moves the recording by `seconds` in the time since the device started.
pub fn shift(recording: &mut Recording, seconds: f64) {
    for sample in &mut recording.system {
        sample.uptime += seconds;
    }
    for (uptime, _) in &mut recording.processes {
        *uptime += seconds;
    }
}

/// The row of a table of `text` whose first cell is `first`.
pub fn table_row<'r>(text: &'r str, first: &str) -> &'r str {
    let start = format!("| {first} |");
    text.lines()
        .find(|line| line.starts_with(&start))
        .unwrap_or_else(|| panic!("no row {first}:\n{text}"))
}

/// A recording and a later one in which each compared figure changed by `changes`.
pub fn pair(changes: &Changes) -> (Recording, Recording) {
    let recording = |later: bool| {
        let pick = |before: u64, after: u64| if later { after } else { before };
        let mut recording = Recording::idle(101);
        for (i, sample) in recording.system.iter_mut().enumerate() {
            if later {
                sample.load = changes.load;
                sample.iowait = changes.iowait;
                if i == 50 {
                    sample.available = changes.available;
                }
                if i == 100 {
                    sample.swap = changes.swap;
                }
            }
        }
        for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
            let i = i as u64;
            let ticks = i * pick(200, changes.app_ticks_per_step);
            tasks.push(task(2, "app", ticks, pick(25_600, changes.app_pages)));
            let growth = pick(changes.leak_pages.0, changes.leak_pages.1);
            tasks.push(task(3, "leaky", 0, 2560 + i * growth / 20));
        }
        recording
    };
    let mut later = recording(true);
    if changes.restart {
        let mut sample = later.system[0];
        sample.uptime = 10.0;
        later.system.push(sample);
    }
    (recording(false), later)
}

/// The later values of [`pair`]; before: load 10 %, no `iowait`, 500 000 kB available, no swap,
/// `app` with 200 ticks in each of 20 steps and 25 600 pages.
pub struct Changes {
    pub load: f64,
    pub iowait: f64,
    pub available: u64,
    pub swap: u64,
    pub app_ticks_per_step: u64,
    pub app_pages: u64,
    /// The growth of `leaky` in pages over the recording, before and later.
    pub leak_pages: (u64, u64),
    pub restart: bool,
}

/// Each figure changed exactly by its default limit.
pub const AT_THE_LIMITS: Changes = Changes {
    load: 15.0,
    iowait: 5.0,
    available: 450_000,
    swap: 51_200,
    app_ticks_per_step: 400,
    app_pages: 30_720,
    leak_pages: (0, 2560),
    restart: true,
};
