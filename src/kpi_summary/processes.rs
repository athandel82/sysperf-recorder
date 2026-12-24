//! The process load: which processes used the most CPU time.

use std::collections::BTreeMap;

use super::csv_table::Row;
use super::text_table;

/// Clock ticks per second of the times in `/proc`: `USER_HZ`, which the kernel gives user space
/// whatever its own rate is.
pub(super) const CLOCK_TICKS: f64 = 100.0;

/// The most processes that are listed, as many as the Python tool lists.
const LISTED: usize = 20;

/// One snapshot: the rows that a process sample wrote, and those of the memory read with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Snapshot {
    /// The text of the column, which the recorder writes alike into both files.
    uptime: String,
    marker: String,
}

/// One process of a recording. The ID alone does not say which: the system reuses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Process {
    pub(super) pid: u64,
    /// The start time, in clock ticks since the device started.
    pub(super) start: u64,
}

/// What a row of `sysProc.csv` says about a process.
pub(super) struct ProcessRow {
    pub(super) snapshot: Snapshot,
    /// Seconds since the device started.
    pub(super) uptime: f64,
    pub(super) process: Process,
    pub(super) name: String,
    /// CPU time in clock ticks.
    pub(super) user: u64,
    pub(super) system: u64,
    /// Resident memory in pages. No KPI file needs it, only the report, so an unreadable value is
    /// missing and no error.
    pub(super) rss: Option<u64>,
}

/// The CPU time a process used between the first and the last process sample that lists it.
#[derive(Debug, PartialEq)]
pub(super) struct ProcessLoad {
    pid: u64,
    /// The name in the last sample.
    name: String,
    /// In percent of one core.
    load: f64,
    total: u64,
    user: u64,
    system: u64,
    samples: usize,
}

impl Snapshot {
    #[cfg(test)]
    pub(super) fn of(uptime: &str, marker: &str) -> Self {
        Self {
            uptime: uptime.to_owned(),
            marker: marker.to_owned(),
        }
    }

    pub(super) fn read(row: &Row) -> Result<Self, String> {
        Ok(Self {
            uptime: row.text("uptime")?.to_owned(),
            marker: row.text("marker")?.to_owned(),
        })
    }
}

impl ProcessRow {
    #[cfg(test)]
    pub(super) fn of(snapshot: Snapshot, process: Process) -> Self {
        Self {
            snapshot,
            uptime: 0.0,
            process,
            name: String::new(),
            user: 0,
            system: 0,
            rss: None,
        }
    }

    pub(super) fn read(row: &Row) -> Result<Self, String> {
        Ok(Self {
            snapshot: Snapshot::read(row)?,
            uptime: row.number("uptime")?,
            process: Process {
                pid: row.integer("pid")?,
                start: row.integer("starttime")?,
            },
            name: row.text("comm")?.to_owned(),
            user: row.integer("utime")?,
            system: row.integer("stime")?,
            rss: row.optional_integer("rss").ok().flatten(),
        })
    }
}

/// The processes with a load, the highest first; equal ones in the order of their IDs.
///
/// @satisfies: REQ-KPI-006 -- response "the 20 processes with the highest process load in a
///     recording"
pub(super) fn process_loads(rows: &[ProcessRow]) -> Vec<ProcessLoad> {
    // The first and the last row of each process, and the number of its rows.
    let mut seen: BTreeMap<Process, (&ProcessRow, &ProcessRow, usize)> = BTreeMap::new();
    for row in rows {
        seen.entry(row.process)
            .and_modify(|(_, last, samples)| {
                *last = row;
                *samples += 1;
            })
            .or_insert((row, row, 1));
    }
    let mut loads: Vec<ProcessLoad> = seen
        .into_iter()
        .filter_map(|(process, (first, last, samples))| {
            // Neither time passes nor counters grow when the device restarted.
            let seconds = last.uptime - first.uptime;
            let user = last.user.checked_sub(first.user)?;
            let system = last.system.checked_sub(first.system)?;
            let total = user.saturating_add(system);
            (seconds > 0.0 && total > 0).then(|| ProcessLoad {
                pid: process.pid,
                name: last.name.clone(),
                load: total as f64 / CLOCK_TICKS / seconds * 100.0,
                total,
                user,
                system,
                samples,
            })
        })
        .collect();
    busiest(&mut loads, |load| load.load);
    loads
}

/// Keeps the [`LISTED`] highest loads, the highest first; equal ones stay in their order.
pub(super) fn busiest<T>(loads: &mut Vec<T>, load: impl Fn(&T) -> f64) {
    // The sort is stable.
    loads.sort_by(|one, other| load(other).total_cmp(&load(one)));
    loads.truncate(LISTED);
}

/// The content of `KPI_ProcTop.txt`.
pub(super) fn table(loads: &[ProcessLoad]) -> String {
    let header = [
        "PID",
        "Command",
        "CPU_%",
        "TotalTime_Delta",
        "UserTime_Delta",
        "SystemTime_Delta",
        "Samples",
    ];
    let rows = loads.iter().map(|load| {
        [
            load.pid.to_string(),
            text_table::name(&load.name),
            text_table::decimal(Some(load.load)),
            load.total.to_string(),
            load.user.to_string(),
            load.system.to_string(),
            load.samples.to_string(),
        ]
    });
    text_table::render(header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pid: u64, uptime: f64, user: u64, system: u64) -> ProcessRow {
        ProcessRow {
            snapshot: Snapshot {
                uptime: uptime.to_string(),
                marker: "a".to_owned(),
            },
            uptime,
            process: Process { pid, start: 1 },
            name: "job".to_owned(),
            user,
            system,
            rss: None,
        }
    }

    fn listed(rows: &[ProcessRow]) -> Vec<u64> {
        process_loads(rows).iter().map(|load| load.pid).collect()
    }

    #[test]
    fn equal_loads_are_in_the_order_of_the_ids() {
        let rows = [
            row(9, 10.0, 0, 0),
            row(3, 10.0, 0, 0),
            row(9, 20.0, 5, 0),
            row(3, 20.0, 0, 5),
        ];

        assert_eq!(listed(&rows), [3, 9]);
    }

    #[test]
    fn a_process_that_measures_nothing_is_left_out() {
        for (case, uptime, user, system) in [
            ("a counter that fell", 20.0, 4, 90),
            ("the other counter fell", 20.0, 90, 4),
            ("no time passed", 10.0, 90, 90),
            ("an uptime that fell", 2.0, 90, 90),
        ] {
            let rows = [row(1, 10.0, 5, 5), row(1, uptime, user, system)];

            assert_eq!(listed(&rows), [0_u64; 0], "{case}");
        }
    }
}
