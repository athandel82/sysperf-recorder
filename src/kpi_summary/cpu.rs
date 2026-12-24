//! The CPU load of each phase.

use super::csv_table::Row;
use super::{by_phase, text_table};

/// The counters that add up to the CPU time besides `idle`, from the bottom of the plot up, and
/// whether every kernel has them. The `sysStat.csv` field of one an old kernel lacks is empty and
/// is read as 0. `guest` and `guest_nice` are left out: the kernel counts them in `user` and `nice`
/// too.
const BUSY: [(&str, bool); COUNTERS] = [
    ("system", true),
    ("user", true),
    ("nice", true),
    ("softirq", false),
    ("irq", false),
    ("iowait", false),
    ("steal", false),
];

/// The number of counters besides `idle`.
pub(super) const COUNTERS: usize = 7;

/// The seconds an interval needs to be compared: in a shorter one, rounding to hundredths of a
/// second and to clock ticks alone makes the two sources differ widely.
const COMPARABLE_SECONDS: f64 = 1.0;

/// What a row of `sysStat.csv` says about the CPU load.
pub(super) struct CpuRow {
    marker: String,
    /// The time of day of the sample, empty without the column: only the report needs it.
    pub(super) host_time: String,
    /// Seconds since the device started.
    pub(super) uptime: f64,
    /// The idle share since the previous row, in percent.
    idle_share: Option<f64>,
    /// The counter `idle`.
    idle: f64,
    /// The counters of [`BUSY`].
    busy: [f64; COUNTERS],
}

/// What a row says about the time since the previous one.
#[derive(Debug, PartialEq)]
pub(super) struct Interval<'r> {
    marker: &'r str,
    /// The CPU load in percent of all cores, and the seconds it covers.
    load: Option<(f64, f64)>,
    ticks: Option<Ticks>,
}

/// The CPU time of an interval in clock ticks.
#[derive(Debug, PartialEq)]
struct Ticks {
    busy: [f64; COUNTERS],
    not_idle: f64,
    all: f64,
}

/// The shares of an interval in percent of the CPU time of all cores.
#[derive(Debug, PartialEq)]
pub(super) struct Shares {
    pub(super) busy: [f64; COUNTERS],
    pub(super) load: f64,
}

/// The CPU load of a phase in percent of all cores; `None` without an interval to measure.
#[derive(Debug, PartialEq)]
pub(super) struct CpuLoad {
    marker: String,
    mean: Option<f64>,
    counter_mean: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
    samples: usize,
}

impl CpuRow {
    #[cfg(test)]
    pub(super) fn at(host_time: &str) -> Self {
        Self {
            marker: String::new(),
            host_time: host_time.to_owned(),
            uptime: 0.0,
            idle_share: None,
            idle: 0.0,
            busy: [0.0; COUNTERS],
        }
    }

    pub(super) fn read(row: &Row) -> Result<Self, String> {
        let mut busy = [0.0; COUNTERS];
        for (value, (counter, always)) in busy.iter_mut().zip(BUSY) {
            *value = if always {
                row.number(counter)?
            } else {
                row.optional(counter)?.unwrap_or(0.0)
            };
        }
        Ok(Self {
            marker: row.text("marker")?.to_owned(),
            host_time: row.text("host_time").map(str::to_owned).unwrap_or_default(),
            uptime: row.number("uptime")?,
            idle_share: row.optional("idle_proc")?,
            idle: row.number("idle")?,
            busy,
        })
    }

    fn total(&self) -> f64 {
        self.idle + self.busy.iter().sum::<f64>()
    }
}

/// The CPU time of the interval between two rows, by the counters.
pub(super) struct Load {
    /// The uptime at its end.
    pub(super) end: f64,
    pub(super) seconds: f64,
    pub(super) not_idle: f64,
    pub(super) iowait: f64,
    pub(super) all: f64,
}

/// The intervals in which the counters grew.
pub(super) fn counter_loads(rows: &[CpuRow]) -> Vec<Load> {
    rows.iter()
        .zip(rows.iter().skip(1))
        .filter_map(|(previous, row)| {
            let ticks = Ticks::between(previous, row)?;
            let [_, _, _, _, _, iowait, _] = ticks.busy;
            Some(Load {
                end: row.uptime,
                seconds: row.uptime - previous.uptime,
                not_idle: ticks.not_idle,
                iowait,
                all: ticks.all,
            })
        })
        .collect()
}

/// The interval that ends at each row; the one of the first row measures nothing.
pub(super) fn intervals(rows: &[CpuRow]) -> Vec<Interval<'_>> {
    let previous = std::iter::once(None).chain(rows.iter().map(Some));
    rows.iter()
        .zip(previous)
        .map(|(row, previous)| Interval {
            marker: &row.marker,
            load: previous.and_then(|previous| {
                let seconds = row.uptime - previous.uptime;
                let share = row.idle_share.filter(|_| seconds > 0.0)?;
                Some((100.0 - share, seconds))
            }),
            ticks: previous.and_then(|previous| Ticks::between(previous, row)),
        })
        .collect()
}

impl Ticks {
    fn between(previous: &CpuRow, row: &CpuRow) -> Option<Self> {
        let all = row.total() - previous.total();
        // Counters restart with the device.
        if all <= 0.0 {
            return None;
        }
        // The kernel may set a counter back a little.
        let mut busy = row.busy;
        for (value, before) in busy.iter_mut().zip(previous.busy) {
            *value = (*value - before).clamp(0.0, all);
        }
        Some(Self {
            busy,
            not_idle: (all - (row.idle - previous.idle)).clamp(0.0, all),
            all,
        })
    }
}

impl Interval<'_> {
    /// The shares of the counters, `None` when they did not grow.
    pub(super) fn shares(&self) -> Option<Shares> {
        let ticks = self.ticks.as_ref()?;
        Some(Shares {
            busy: ticks.busy.map(|value| value / ticks.all * 100.0),
            load: ticks.not_idle / ticks.all * 100.0,
        })
    }
}

/// The largest difference between the CPU load and the counter load of one interval, in percentage
/// points; `None` without an interval of at least [`COMPARABLE_SECONDS`] that has both.
pub(super) fn largest_difference(rows: &[CpuRow]) -> Option<f64> {
    intervals(rows)
        .iter()
        .filter_map(|interval| {
            let (load, seconds) = interval.load?;
            let counter_load = interval.shares()?.load;
            // The difference of two uptimes is compared in their hundredths: as a float, 1 s can
            // come out a little short.
            ((seconds * 100.0).round() >= COMPARABLE_SECONDS * 100.0)
                .then(|| (load - counter_load).abs())
        })
        .reduce(f64::max)
}

/// The CPU load of each phase, in the order of the recording. An interval belongs to the phase it
/// ends in and counts for the time it covers, so that one made longer by a skipped sample does too.
///
/// @satisfies: REQ-KPI-001 -- response "the mean, the smallest and the largest CPU load of each
///     phase with CPU samples"
/// @satisfies: REQ-KPI-002 -- response "the counter load of each phase with CPU samples"
pub(super) fn cpu_loads(rows: &[CpuRow]) -> Vec<CpuLoad> {
    let intervals = intervals(rows);
    by_phase(intervals.iter().map(|interval| (interval.marker, interval)))
        .into_iter()
        .map(|(marker, intervals)| {
            let loads: Vec<(f64, f64)> = intervals.iter().filter_map(|one| one.load).collect();
            let seconds: f64 = loads.iter().map(|(_, seconds)| seconds).sum();
            let weighted: f64 = loads.iter().map(|(load, seconds)| load * seconds).sum();
            let ticks = || intervals.iter().filter_map(|one| one.ticks.as_ref());
            let not_idle: f64 = ticks().map(|ticks| ticks.not_idle).sum();
            let all: f64 = ticks().map(|ticks| ticks.all).sum();
            CpuLoad {
                marker: marker.to_owned(),
                mean: (seconds > 0.0).then(|| weighted / seconds),
                counter_mean: (all > 0.0).then(|| not_idle / all * 100.0),
                min: loads.iter().map(|(load, _)| *load).reduce(f64::min),
                max: loads.iter().map(|(load, _)| *load).reduce(f64::max),
                samples: intervals.len(),
            }
        })
        .collect()
}

/// The content of `KPI_CpuLoad.txt`.
pub(super) fn table(loads: &[CpuLoad]) -> String {
    let header = [
        "marker",
        "CpuLoad.mean",
        "CpuLoad2.mean",
        "CpuLoad.min",
        "CpuLoad.max",
        "CpuLoad.len",
    ];
    let rows = loads.iter().map(|load| {
        [
            load.marker.clone(),
            text_table::decimal(load.mean),
            text_table::decimal(load.counter_mean),
            text_table::decimal(load.min),
            text_table::decimal(load.max),
            load.samples.to_string(),
        ]
    });
    text_table::render(header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(marker: &str, uptime: f64, share: Option<f64>, idle: f64, total: f64) -> CpuRow {
        CpuRow {
            marker: marker.to_owned(),
            host_time: String::new(),
            uptime,
            idle_share: share,
            idle,
            busy: [total - idle, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        }
    }

    fn load(marker: &str, values: [Option<f64>; 4], samples: usize) -> CpuLoad {
        let [mean, counter_mean, min, max] = values;
        CpuLoad {
            marker: marker.to_owned(),
            mean,
            counter_mean,
            min,
            max,
            samples,
        }
    }

    #[test]
    fn an_interval_belongs_to_the_phase_it_ends_in() {
        let rows = [
            row("a", 10.0, None, 100.0, 200.0),
            // 4 s, 80 % idle by uptime; 100 of 400 ticks idle
            row("b", 14.0, Some(80.0), 200.0, 600.0),
            // 4 s, 40 % idle; 300 of 400 ticks idle
            row("a", 18.0, Some(40.0), 500.0, 1000.0),
        ];

        let loads = cpu_loads(&rows);

        assert_eq!(
            loads,
            [
                load("a", [60.0, 25.0, 60.0, 60.0].map(Some), 2),
                load("b", [20.0, 75.0, 20.0, 20.0].map(Some), 1),
            ]
        );
    }

    #[test]
    fn an_interval_that_measures_nothing_is_left_out() {
        for (case, second) in [
            ("one sample", None),
            ("a restarted device", Some(row("a", 2.0, None, 5.0, 9.0))),
            (
                "no time passed",
                Some(row("a", 10.0, Some(50.0), 100.0, 200.0)),
            ),
        ] {
            let rows: Vec<CpuRow> = std::iter::once(row("a", 10.0, None, 100.0, 200.0))
                .chain(second)
                .collect();

            let loads = cpu_loads(&rows);

            assert_eq!(loads, [load("a", [None; 4], rows.len())], "{case}");
        }
    }

    #[test]
    fn the_largest_difference_is_of_the_intervals_with_both_loads_and_long_enough() {
        // Every interval has 100 ticks more idle and 100 more busy than the one before: 50 % load
        let ends = |second: f64, share: Option<f64>| {
            [
                row("a", 10.0, None, 100.0, 200.0),
                row("a", second, share, 200.0, 400.0),
            ]
        };
        let both = [
            row("a", 10.0, None, 100.0, 200.0),
            row("a", 14.0, Some(70.0), 200.0, 400.0),
            row("a", 18.0, Some(10.0), 300.0, 600.0),
        ];
        let across = [
            row("a", 1023.07, None, 100.0, 200.0),
            row("a", 1024.07, Some(90.0), 200.0, 400.0),
        ];
        for (case, rows, expected) in [
            ("1 s, a little less as a float", &across[..], Some(40.0)),
            ("the larger of 20 and 40 points", &both[..], Some(40.0)),
            ("1 s", &ends(11.0, Some(90.0)), Some(40.0)),
            ("under 1 s", &ends(10.5, Some(90.0)), None),
            ("no CPU load", &ends(14.0, None), None),
            ("one sample", &both[..1], None),
        ] {
            assert_eq!(largest_difference(rows), expected, "{case}");
        }
    }

    #[test]
    fn a_load_stays_between_0_and_100() {
        // Idle time set back by the kernel, and idle time beyond the whole
        for (idle, expected) in [(90.0, 100.0), (400.0, 0.0)] {
            let rows = [
                row("a", 10.0, None, 100.0, 200.0),
                row("a", 14.0, None, idle, 300.0),
            ];

            let loads = cpu_loads(&rows);

            assert_eq!(loads, [load("a", [None, Some(expected), None, None], 2)]);
        }
    }

    #[test]
    fn a_counter_set_back_counts_0() {
        let mut first = row("a", 10.0, None, 100.0, 200.0);
        first.busy = [100.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut second = row("a", 14.0, None, 100.0, 200.0);
        // All ticks grew by 100: 'system' fell by 20, 'user' and 'nice' grew by 60 each
        second.busy = [80.0, 60.0, 60.0, 0.0, 0.0, 0.0, 0.0];
        let rows = [first, second];

        let shares = intervals(&rows)[1].shares().expect("an interval");

        // The parts then add up to more than the whole; the plot ends them at 100
        assert_eq!(
            shares,
            Shares {
                busy: [0.0, 60.0, 60.0, 0.0, 0.0, 0.0, 0.0],
                load: 100.0,
            }
        );
    }
}
