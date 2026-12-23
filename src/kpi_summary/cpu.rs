//! The CPU load of each phase.

use super::csv_table::Row;
use super::{by_phase, text_table};

/// The counters that add up to the CPU time besides `idle`, and that every kernel has. `guest` and
/// `guest_nice` are left out: the kernel counts them in `user` and `nice` too.
const BUSY: [&str; 3] = ["user", "nice", "system"];

/// The further counters; an old kernel lacks some, and their fields are empty.
const LATER_BUSY: [&str; 4] = ["iowait", "irq", "softirq", "steal"];

/// What a row of `sysStat.csv` says about the CPU load.
pub(super) struct CpuRow {
    marker: String,
    /// Seconds since the device started.
    uptime: f64,
    /// The idle share since the previous row, in percent.
    idle_share: Option<f64>,
    /// The counter `idle`.
    idle: f64,
    /// The CPU time of all counters.
    total: f64,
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

/// Sums over the intervals of a phase; an interval belongs to the phase it ends in.
#[derive(Default)]
struct Sums {
    loads: Vec<f64>,
    /// Load times seconds, and seconds.
    weighted: f64,
    seconds: f64,
    /// CPU time not idle, and all CPU time.
    busy: f64,
    total: f64,
}

impl CpuRow {
    pub(super) fn read(row: &Row) -> Result<Self, String> {
        let idle = row.number("idle")?;
        let mut total = idle;
        for counter in BUSY {
            total += row.number(counter)?;
        }
        for counter in LATER_BUSY {
            total += row.optional(counter)?.unwrap_or(0.0);
        }
        Ok(Self {
            marker: row.text("marker")?.to_owned(),
            uptime: row.number("uptime")?,
            idle_share: row.optional("idle_proc")?,
            idle,
            total,
        })
    }
}

/// The CPU load of each phase, in the order of the recording.
///
/// @satisfies: REQ-KPI-001 -- response "the mean, the smallest and the largest CPU load of each
///     phase with CPU samples"
pub(super) fn cpu_loads(rows: &[CpuRow]) -> Vec<CpuLoad> {
    let previous = std::iter::once(None).chain(rows.iter().map(Some));
    let intervals = rows.iter().zip(previous);
    by_phase(intervals.map(|(row, previous)| (row.marker.as_str(), (previous, row))))
        .into_iter()
        .map(|(marker, intervals)| {
            let mut sums = Sums::default();
            for (previous, row) in &intervals {
                if let Some(previous) = previous {
                    sums.add(previous, row);
                }
            }
            CpuLoad {
                marker: marker.to_owned(),
                mean: (sums.seconds > 0.0).then(|| sums.weighted / sums.seconds),
                counter_mean: (sums.total > 0.0).then(|| sums.busy / sums.total * 100.0),
                min: sums.loads.iter().copied().reduce(f64::min),
                max: sums.loads.iter().copied().reduce(f64::max),
                samples: intervals.len(),
            }
        })
        .collect()
}

impl Sums {
    /// Adds the interval between two rows, weighted by its length, so that an interval made
    /// longer by a skipped sample counts for the time it covers.
    ///
    /// @satisfies: REQ-KPI-002 -- response "the counter load of each phase with CPU samples"
    fn add(&mut self, previous: &CpuRow, row: &CpuRow) {
        let seconds = row.uptime - previous.uptime;
        if let Some(share) = row.idle_share.filter(|_| seconds > 0.0) {
            let load = 100.0 - share;
            self.loads.push(load);
            self.weighted += load * seconds;
            self.seconds += seconds;
        }
        let total = row.total - previous.total;
        // Counters restart with the device.
        if total > 0.0 {
            // The kernel may set a counter back a little.
            self.busy += (total - (row.idle - previous.idle)).clamp(0.0, total);
            self.total += total;
        }
    }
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
            uptime,
            idle_share: share,
            idle,
            total,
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
}
