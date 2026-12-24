//! How the startup went: when the load settled, and which processes used the CPU time.

use super::super::STARTUP_WINDOWS;
use super::super::cpu::{CpuRow, Load, counter_loads};
use super::super::processes::{CLOCK_TICKS, ProcessRow};
use super::super::startup::processes_in;
use super::health::{is_below, reaches};
use super::{Block, Text};

/// The uptime up to which the first sample of a startup recording lies.
const STARTUP_UNTIL: f64 = 120.0;

/// The seconds for which the load stays below the limit once it has settled. A longer interval
/// proves nothing: its mean can hide a busy time.
const QUIET_SECONDS: f64 = 30.0;

/// The most processes of the table.
const LISTED_ROWS: usize = 10;

/// What stands for a value that is missing.
const MISSING: &str = "–";

/// Why the load did not settle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Cause {
    /// An interval at or above the limit ended too shortly before the recording did.
    Busy,
    /// Samples too far apart to say anything about the time between them.
    Apart,
    /// The recording is too short.
    Short,
}

/// When the load settled, in seconds since the device started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Settling {
    At(f64),
    /// The load was below the limit from the beginning of the recording on, which is given here.
    Before(f64),
    Not {
        /// The first time from which it can still have settled.
        from: f64,
        /// The end of the recording.
        by: f64,
        cause: Cause,
    },
}

/// What a startup recording says about the load.
pub(super) struct Startup {
    /// `None` without an interval with a CPU load.
    pub(super) settling: Option<Settling>,
    /// The lowest and the highest value the settling time can have, for a comparison; the highest
    /// is infinite for a load that did not settle. `None` as for `settling`.
    pub(super) range: Option<(f64, f64)>,
    /// The end of the first interval at or above the limit after the settling time, and the seconds
    /// of all of them.
    later: Option<(f64, f64)>,
}

impl Startup {
    /// `None` for a recording that does not begin with the start of the device: its first sample
    /// has the uptime `start`. `cpu` are the samples before a restart.
    pub(super) fn of(start: f64, cpu: &[CpuRow], limit: f64) -> Option<Self> {
        (!is_below(STARTUP_UNTIL, start)).then(|| {
            let loads = counter_loads(cpu);
            let settling = settling(&loads, limit);
            let range = settling.map(|settling| range(&loads, settling, limit));
            let later = match settling {
                Some(Settling::At(time)) => later(&loads, time, limit),
                Some(Settling::Before(_)) => later(&loads, 0.0, limit),
                _ => None,
            };
            Self {
                settling,
                range,
                later,
            }
        })
    }
}

fn is_busy(load: &Load, limit: f64) -> bool {
    reaches(load.not_idle / load.all * 100.0, limit)
}

/// The first time from which on the load stays below `limit` percent for [`QUIET_SECONDS`];
/// `None` without an interval.
fn settling(loads: &[Load], limit: f64) -> Option<Settling> {
    let first = loads.first()?;
    let beginning = first.end - first.seconds;
    let (mut from, mut by) = (beginning, beginning);
    let mut moved = None;
    for load in loads {
        // Nothing is known of a time for which the counters did not grow.
        let begin = load.end - load.seconds;
        if !reaches(by, begin) {
            (from, moved) = (begin, Some(Cause::Apart));
        }
        by = load.end;
        if is_busy(load, limit) {
            (from, moved) = (by, Some(Cause::Busy));
        } else if !reaches(QUIET_SECONDS, load.seconds) {
            (from, moved) = (by, Some(Cause::Apart));
        } else if reaches(by - from, QUIET_SECONDS) {
            return Some(match moved {
                Some(_) => Settling::At(from),
                None => Settling::Before(from),
            });
        }
    }
    Some(Settling::Not {
        from,
        by,
        cause: moved.unwrap_or(Cause::Short),
    })
}

/// The lowest and the highest value of the settling time. The lowest is the end of the last busy
/// interval of at most [`QUIET_SECONDS`] up to the highest, else 0: nothing else proves that the
/// load had not settled before.
fn range(loads: &[Load], settling: Settling, limit: f64) -> (f64, f64) {
    let highest = match settling {
        Settling::At(time) | Settling::Before(time) => time,
        Settling::Not { .. } => f64::INFINITY,
    };
    let lowest = loads
        .iter()
        .take_while(|load| reaches(highest, load.end))
        .filter(|load| reaches(QUIET_SECONDS, load.seconds) && is_busy(load, limit))
        .last()
        .map_or(0.0, |load| load.end);
    (lowest, highest)
}

/// A range of the settling time as a cell of a comparison.
pub(super) fn cell((lowest, highest): (f64, f64)) -> String {
    match (lowest > 0.0, highest.is_finite()) {
        (true, true) if lowest < highest => format!("{lowest:.0} to {highest:.0} s"),
        (true, true) => format!("{highest:.0} s"),
        (false, true) => format!("at most {highest:.0} s"),
        (true, false) => format!("at least {lowest:.0} s"),
        (false, false) => MISSING.to_owned(),
    }
}

/// The end of the first interval from `time` on at or above `limit`, and the seconds of all.
fn later(loads: &[Load], time: f64, limit: f64) -> Option<(f64, f64)> {
    let mut busy = loads
        .iter()
        .filter(|load| reaches(load.end - load.seconds, time) && is_busy(load, limit));
    let first = busy.next()?;
    let seconds = busy.fold(first.seconds, |sum, load| sum + load.seconds);
    Some((first.end, seconds))
}

/// The words about the settling time beside the verdict.
pub(super) fn sentence(settling: Settling) -> String {
    match settling {
        Settling::At(time) => format!("The load settled {time:.0} s after the start."),
        Settling::Before(beginning) => format!(
            "The load had settled before the recording began, {beginning:.0} s after the start."
        ),
        Settling::Not { by, .. } => {
            format!("The load had not settled by {by:.0} s after the start.")
        }
    }
}

/// The line of the list about the settling time.
///
/// @satisfies: REQ-KPI-025 -- trigger "a startup recording is summarised", response "give in
///     report.md the settling time of the device"
fn settled_line(settling: Settling, limit: f64) -> String {
    let stayed = format!("the load stayed below {limit} % for at least {QUIET_SECONDS} s.");
    match settling {
        Settling::At(time) => format!("Settled after {time:.0} s: from then on {stayed}"),
        Settling::Before(beginning) => {
            format!("Settled before the recording began: from {beginning:.0} s on {stayed}")
        }
        Settling::Not { from, by, cause } => {
            let reason = match cause {
                Cause::Busy => format!(
                    "the load was at or above {limit} % until {from:.0} s, and less than \
                     {QUIET_SECONDS} s were recorded after that."
                ),
                Cause::Apart => format!("samples are more than {QUIET_SECONDS} s apart."),
                Cause::Short => format!("less than {QUIET_SECONDS} s were recorded."),
            };
            format!("Not settled by {by:.0} s: {reason}")
        }
    }
}

/// The CPU time of a process up to the end of the startup windows.
struct Row<'r> {
    name: &'r str,
    pid: u64,
    /// Seconds after the start of the device.
    started: f64,
    /// In seconds, one value for each column of the table; `None` where the sample of the column
    /// does not know the process.
    times: Vec<Option<f64>>,
}

/// The uptimes of the columns and the rows, the most CPU time first; `None` without a process
/// sample in the last window.
fn processes(rows: &[ProcessRow]) -> Option<(Vec<f64>, Vec<Row<'_>>)> {
    let [(_, early), (_, late)] = STARTUP_WINDOWS;
    let (end, all) = processes_in(rows, late)?;
    // Without a sample of its own, the earlier window says nothing further.
    let first = processes_in(rows, early).filter(|&(first_end, _)| first_end < end);
    let columns = first
        .iter()
        .map(|&(first_end, _)| first_end)
        .chain([end])
        .collect();
    let seconds = |row: &ProcessRow| row.user.saturating_add(row.system) as f64 / CLOCK_TICKS;
    let mut listed: Vec<Row> = all
        .iter()
        .filter_map(|(process, &(_, last))| {
            let total = seconds(last);
            let earlier = first
                .as_ref()
                .map(|(_, known)| known.get(process).map(|&(_, last)| seconds(last)));
            (total > 0.0).then(|| Row {
                name: &last.name,
                pid: process.pid,
                started: process.start as f64 / CLOCK_TICKS,
                times: earlier.into_iter().chain([Some(total)]).collect(),
            })
        })
        .collect();
    // Stable: equal ones stay in the order of their IDs and start times. The startup load divides
    // all by the same uptime, so this is its order.
    let total = |row: &Row| row.times.last().copied().flatten().unwrap_or(0.0);
    listed.sort_by(|one, other| total(other).total_cmp(&total(one)));
    listed.truncate(LISTED_ROWS);
    Some((columns, listed))
}

/// The table of the processes with what it leaves out.
///
/// @satisfies: REQ-KPI-026 -- response "list in report.md the 10 processes with the highest startup
///     load in the first 120 seconds" via `processes`
fn process_blocks(columns: &[f64], rows: &[Row]) -> Vec<Block> {
    let paragraph = |text: String| Block::Paragraph(Text::plain(text));
    if rows.is_empty() {
        return vec![paragraph("No process to list.".to_owned())];
    }
    let header = ["Program", "PID", "Started after"]
        .map(Text::plain)
        .into_iter()
        .chain(
            columns
                .iter()
                .map(|uptime| Text::plain(format!("CPU time until {uptime:.0} s"))),
        )
        .collect();
    let rows = rows
        .iter()
        .map(|row| {
            let times = row.times.iter().map(|time| {
                Text::plain(time.map_or_else(|| MISSING.to_owned(), |time| format!("{time:.1} s")))
            });
            [
                Text::device(row.name),
                Text::plain(row.pid.to_string()),
                Text::plain(format!("{:.0} s", row.started)),
            ]
            .into_iter()
            .chain(times)
            .collect()
        })
        .collect();
    let [(_, early), (_, late)] = STARTUP_WINDOWS;
    vec![
        Block::Table { header, rows },
        paragraph(format!(
            "CPU time after the last process sample of the first {early} and {late} s is not \
             counted. Processes that ended between two samples are not listed."
        )),
    ]
}

/// The blocks of the section `Startup`. `start` is the uptime of the first sample, `process_rows`
/// those before a restart.
pub(super) fn section(
    startup: &Startup,
    start: f64,
    process_rows: &[ProcessRow],
    limit: f64,
) -> Vec<Block> {
    let processes = processes(process_rows);
    let mut list = vec![Text::plain(format!(
        "The recording began {start:.0} s after the start of the device; what came before is not \
         in it."
    ))];
    if let Some(settling) = startup.settling {
        list.push(Text::plain(settled_line(settling, limit)));
    }
    if let Some((time, seconds)) = startup.later {
        list.push(Text::plain(format!(
            "Later it was at or above {limit} % again, first at {time:.0} s, for {seconds:.0} s in \
             all."
        )));
    }
    if let Some((_, rows)) = &processes {
        // Of equal ones the first in the table.
        let last = rows.iter().reduce(|last, row| {
            if row.started > last.started {
                row
            } else {
                last
            }
        });
        if let Some(row) = last {
            list.push(
                Text::plain("Of the processes below, ")
                    .then_device(row.name)
                    .then(format!(" started last, after {:.0} s.", row.started)),
            );
        }
    }
    let mut blocks = vec![Block::List(list)];
    if let Some((columns, rows)) = &processes {
        blocks.extend(process_blocks(columns, rows));
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intervals from 0 s on, each with its seconds and load in percent.
    fn loads(intervals: &[(f64, f64)]) -> Vec<Load> {
        let mut end = 0.0;
        intervals
            .iter()
            .map(|&(seconds, percent)| {
                end += seconds;
                Load {
                    end,
                    seconds,
                    not_idle: percent,
                    iowait: 0.0,
                    all: 100.0,
                }
            })
            .collect()
    }

    fn not(from: f64, by: f64, cause: Cause) -> Option<Settling> {
        Some(Settling::Not { from, by, cause })
    }

    #[test]
    fn the_settling_time_is_the_beginning_of_the_first_quiet_30_seconds() {
        use Settling::{At, Before};
        for (case, intervals, expected) in [
            ("no interval", &[][..], None),
            ("exactly 30 s", &[(30.0, 10.0)], Some(Before(0.0))),
            (
                "a little less",
                &[(29.0, 10.0)],
                not(0.0, 29.0, Cause::Short),
            ),
            (
                "one interval of 31 s",
                &[(31.0, 10.0)],
                not(31.0, 31.0, Cause::Apart),
            ),
            (
                "quiet after a long interval",
                &[(31.0, 10.0), (30.0, 10.0)],
                Some(At(31.0)),
            ),
            (
                "exactly the limit",
                &[(10.0, 50.0), (10.0, 10.0)],
                not(10.0, 20.0, Cause::Busy),
            ),
            (
                "busy again within 30 s",
                &[(20.0, 10.0), (10.0, 90.0), (15.0, 10.0), (15.0, 10.0)],
                Some(At(30.0)),
            ),
        ] {
            assert_eq!(settling(&loads(intervals), 50.0), expected, "{case}");
        }
    }

    #[test]
    fn time_without_counters_is_not_quiet() {
        let mut loads = loads(&[(20.0, 10.0), (10.0, 10.0), (30.0, 10.0)]);
        loads.remove(1);

        assert_eq!(settling(&loads, 50.0), Some(Settling::At(30.0)));
    }
}
