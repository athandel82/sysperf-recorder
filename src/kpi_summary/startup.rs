//! The startup load: which processes used the most CPU time after the device started.

use std::collections::BTreeMap;

use super::processes::{CLOCK_TICKS, Process, ProcessRow, busiest};
use super::text_table;

/// The CPU time a process used from its own start to its last sample in a startup window, and that
/// time as a load over the device's uptime at the window's last sample.
#[derive(Debug, PartialEq)]
pub(super) struct StartupLoad {
    pid: u64,
    /// The name in the last sample of the window that lists it.
    name: String,
    /// Its age in seconds in the first sample that lists it.
    age: f64,
    /// The start time, in clock ticks since the device started.
    start: u64,
    /// In percent of one core.
    load: f64,
    total: u64,
    /// The uptime of the last sample of the window.
    uptime: f64,
}

/// The first and the last row of each process.
pub(super) type Seen<'r> = BTreeMap<Process, (&'r ProcessRow, &'r ProcessRow)>;

/// The processes of the first `window` seconds of the device's uptime, with the uptime of the last
/// sample in it. `None` without a sample in the window.
pub(super) fn processes_in(rows: &[ProcessRow], window: f64) -> Option<(f64, Seen<'_>)> {
    // The uptime falls when the device restarts: what follows belongs to another start.
    let mut before = 0.0;
    let in_window = rows
        .iter()
        .take_while(|row| {
            let same_start = row.uptime >= before;
            before = row.uptime;
            same_start
        })
        .take_while(|row| row.uptime <= window);
    // The first and the last row of each process.
    let mut seen: BTreeMap<Process, (&ProcessRow, &ProcessRow)> = BTreeMap::new();
    let mut end = None;
    for row in in_window {
        seen.entry(row.process)
            .and_modify(|(_, last)| *last = row)
            .or_insert((row, row));
        end = Some(row.uptime);
    }
    Some((end?, seen))
}

/// The processes with a load in the first `window` seconds of the device's uptime, the highest
/// first; equal ones in the order of their IDs and start times. `None` without a sample in the
/// window.
///
/// @satisfies: REQ-KPI-009 -- trigger "a recording holds process samples of a startup window",
///     response "the 20 processes with the highest startup load"
pub(super) fn startup_loads(rows: &[ProcessRow], window: f64) -> Option<Vec<StartupLoad>> {
    let (end, seen) = processes_in(rows, window)?;
    let mut loads: Vec<StartupLoad> = seen
        .into_iter()
        .filter_map(|(process, (first, last))| {
            // The counters begin at 0 when the process starts, so all its time counts.
            let total = last.user.saturating_add(last.system);
            (end > 0.0 && total > 0).then(|| StartupLoad {
                pid: process.pid,
                name: last.name.clone(),
                // The uptime is read before the processes, so one can seem to start after it.
                age: (first.uptime - process.start as f64 / CLOCK_TICKS).max(0.0),
                start: process.start,
                load: total as f64 / CLOCK_TICKS / end * 100.0,
                total,
                uptime: end,
            })
        })
        .collect();
    busiest(&mut loads, |load| load.load);
    Some(loads)
}

/// The content of a `KPI_StartupTop` file.
pub(super) fn table(loads: &[StartupLoad]) -> String {
    let header = [
        "PID",
        "Command",
        "Age_Seconds",
        "StartTime_Ticks",
        "CPU_%",
        "TotalTime_Ticks",
        "Uptime_Seconds",
    ];
    let rows = loads.iter().map(|load| {
        [
            load.pid.to_string(),
            text_table::name(&load.name),
            text_table::decimal(Some(load.age)),
            load.start.to_string(),
            text_table::decimal(Some(load.load)),
            load.total.to_string(),
            text_table::decimal(Some(load.uptime)),
        ]
    });
    text_table::render(header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pid: u64, start: u64, uptime: f64, ticks: u64) -> ProcessRow {
        ProcessRow {
            uptime,
            user: ticks,
            ..ProcessRow::of(
                super::super::processes::Snapshot::of(&uptime.to_string(), "a"),
                Process { pid, start },
            )
        }
    }

    /// ID, start time, total ticks and uptime of each listed process.
    fn listed(rows: &[ProcessRow], window: f64) -> Option<Vec<(u64, u64, u64, f64)>> {
        let loads = startup_loads(rows, window)?;
        Some(
            loads
                .iter()
                .map(|load| (load.pid, load.start, load.total, load.uptime))
                .collect(),
        )
    }

    #[test]
    fn equal_loads_are_in_the_order_of_the_ids_and_start_times() {
        let rows = [row(9, 1, 10.0, 5), row(3, 8, 10.0, 5), row(3, 2, 10.0, 5)];

        assert_eq!(
            listed(&rows, 60.0),
            Some(vec![(3, 2, 5, 10.0), (3, 8, 5, 10.0), (9, 1, 5, 10.0)])
        );
    }

    #[test]
    fn samples_after_a_restart_do_not_count() {
        for (case, samples, expected) in [
            (
                "a fall within the window",
                &[(5.0, 40), (30.0, 50), (10.0, 1), (40.0, 2)][..],
                Some(vec![(1, 1, 50, 30.0)]),
            ),
            (
                "a fall after a first sample beyond the window",
                &[(5000.0, 40), (20.0, 1)],
                None,
            ),
            ("no row", &[], None),
        ] {
            let rows: Vec<ProcessRow> = samples
                .iter()
                .map(|&(uptime, ticks)| row(1, 1, uptime, ticks))
                .collect();

            assert_eq!(listed(&rows, 60.0), expected, "{case}");
        }
    }

    #[test]
    fn a_sample_that_measures_nothing_lists_no_process() {
        for (case, uptime, ticks) in [("no CPU time", 20.0, 0), ("no time passed", 0.0, 5)] {
            let rows = [row(1, 1, uptime, ticks)];

            assert_eq!(listed(&rows, 60.0), Some(Vec::new()), "{case}");
        }
    }
}
