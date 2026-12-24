//! The course of each process over its process samples: CPU time and resident memory.

use std::collections::BTreeMap;

use super::memory::KB_PER_MB;
use super::processes::{CLOCK_TICKS, Process, ProcessRow};

/// A process in one process sample.
pub(super) struct Sample {
    /// Seconds since the first sample of the recording.
    pub(super) time: f64,
    /// Seconds since the device started.
    pub(super) uptime: f64,
    user: u64,
    system: u64,
    /// Resident memory in MB; `None` without a page size or a readable `rss`.
    pub(super) rss: Option<f64>,
}

/// The samples of one process, in the order of the recording.
pub(super) struct Course {
    pub(super) process: Process,
    /// The name in the last sample.
    pub(super) name: String,
    pub(super) samples: Vec<Sample>,
}

/// How the resident memory changed over some samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Trend {
    /// The first and the last value in MB.
    pub(super) start: f64,
    pub(super) end: f64,
    /// The times of the first and the last value.
    pub(super) from: f64,
    pub(super) to: f64,
    /// The slope of the least-squares line in MB per minute.
    pub(super) per_minute: f64,
    /// The share of the steps between samples in which the value rises, in percent.
    pub(super) rising: f64,
}

impl Trend {
    pub(super) fn growth(&self) -> f64 {
        self.end - self.start
    }
}

/// The course of each process, in the order of ID and start time. `rows` are those before a
/// restart, `start` is the uptime that counts as time 0.
pub(super) fn courses(rows: &[ProcessRow], start: f64, page_kb: Option<u64>) -> Vec<Course> {
    let mut courses: BTreeMap<Process, Course> = BTreeMap::new();
    for row in rows {
        let course = courses.entry(row.process).or_insert_with(|| Course {
            process: row.process,
            name: String::new(),
            samples: Vec::new(),
        });
        course.name.clone_from(&row.name);
        course.samples.push(Sample {
            time: row.uptime - start,
            uptime: row.uptime,
            user: row.user,
            system: row.system,
            rss: row
                .rss
                .zip(page_kb)
                .map(|(pages, page_kb)| pages as f64 * page_kb as f64 / KB_PER_MB),
        });
    }
    courses.into_values().collect()
}

impl Course {
    /// The CPU time in clock ticks between the first and the last sample; `None` where a counter
    /// fell.
    pub(super) fn ticks(&self) -> Option<u64> {
        let (first, last) = self.samples.first().zip(self.samples.last())?;
        let user = last.user.checked_sub(first.user)?;
        let system = last.system.checked_sub(first.system)?;
        Some(user.saturating_add(system))
    }

    /// The CPU time in clock ticks from the start of the process to its last sample.
    pub(super) fn total_ticks(&self) -> u64 {
        self.samples
            .last()
            .map_or(0, |last| last.user.saturating_add(last.system))
    }

    /// The load between the first and the last sample, in percent of one core.
    pub(super) fn mean(&self) -> Option<f64> {
        let (first, last) = self.samples.first().zip(self.samples.last())?;
        let seconds = last.uptime - first.uptime;
        let ticks = self.ticks()?;
        (seconds > 0.0).then(|| ticks as f64 / CLOCK_TICKS / seconds * 100.0)
    }

    /// The highest load between two samples at least 1 s apart, and the time it ends; the first of
    /// equal ones.
    pub(super) fn peak(&self) -> Option<(f64, f64)> {
        let mut peak: Option<(f64, f64)> = None;
        for (before, after) in self.samples.iter().zip(self.samples.iter().skip(1)) {
            let seconds = after.uptime - before.uptime;
            let ticks = (after.user.saturating_add(after.system))
                .checked_sub(before.user.saturating_add(before.system));
            // In hundredths: as a float, 1 s can come out a little short.
            let Some(ticks) = ticks.filter(|_| (seconds * 100.0).round() >= 100.0) else {
                continue;
            };
            let load = ticks as f64 / CLOCK_TICKS / seconds * 100.0;
            if peak.is_none_or(|(highest, _)| load > highest) {
                peak = Some((load, after.time));
            }
        }
        peak
    }

    /// The highest resident memory in MB and its time, the first of equal ones; `None` without a
    /// readable `rss` or page size.
    pub(super) fn peak_rss(&self) -> Option<(f64, f64)> {
        let mut peak: Option<(f64, f64)> = None;
        for sample in &self.samples {
            let Some(rss) = sample.rss else {
                continue;
            };
            if peak.is_none_or(|(highest, _)| rss > highest) {
                peak = Some((rss, sample.time));
            }
        }
        peak
    }

    /// The trend over the samples with resident memory from the uptime `from` on; `None` with
    /// fewer than `least` of them, or fewer than 2.
    pub(super) fn trend(&self, from: f64, least: usize) -> Option<Trend> {
        let points: Vec<(f64, f64)> = self
            .samples
            .iter()
            .filter(|sample| sample.uptime - from > -1e-6)
            .filter_map(|sample| Some((sample.time, sample.rss?)))
            .collect();
        if points.len() < least.max(2) {
            return None;
        }
        let (&(from, start), &(to, end)) = points.first().zip(points.last())?;
        let count = points.len() as f64;
        let mean_time = points.iter().map(|point| point.0).sum::<f64>() / count;
        let mean = points.iter().map(|point| point.1).sum::<f64>() / count;
        let spread: f64 = points.iter().map(|p| (p.0 - mean_time).powi(2)).sum();
        let product: f64 = points
            .iter()
            .map(|p| (p.0 - mean_time) * (p.1 - mean))
            .sum();
        let rises = points
            .iter()
            .zip(points.iter().skip(1))
            .filter(|(before, after)| after.1 > before.1)
            .count();
        Some(Trend {
            start,
            end,
            from,
            to,
            per_minute: if spread > 0.0 {
                product / spread * 60.0
            } else {
                0.0
            },
            rising: rises as f64 / (count - 1.0) * 100.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::processes::Snapshot;
    use super::*;

    fn row(uptime: f64, user: u64, rss: u64) -> ProcessRow {
        ProcessRow {
            uptime,
            user,
            rss: Some(rss),
            ..ProcessRow::of(Snapshot::of("1", "a"), Process { pid: 1, start: 1 })
        }
    }

    #[test]
    fn mean_peak_and_trend_of_a_process() {
        // Pages of 1024 kB: the rss is in MB
        let rows = [
            row(100.0, 0, 10),
            row(160.0, 600, 16),
            // Less than 1 s later: not for the peak
            row(160.5, 700, 16),
            row(220.0, 1890, 22),
        ];

        let found = courses(&rows, 100.0, Some(1024));
        let course = &found[0];

        assert_eq!(course.ticks(), Some(1890));
        assert_eq!(course.mean(), Some(15.75));
        assert_eq!(course.peak(), Some((20.0, 120.0)));
        let trend = course.trend(0.0, 4).expect("a trend");
        assert_eq!((trend.start, trend.end, trend.to), (10.0, 22.0, 120.0));
        assert_eq!(trend.growth(), 12.0);
        assert!((trend.per_minute - 6.0).abs() < 0.1);
        assert!((trend.rising - 200.0 / 3.0).abs() < 1e-9);
        assert_eq!(course.trend(160.0, 4), None);
        assert_eq!(course.trend(160.0, 3).map(|trend| trend.from), Some(60.0));
    }

    #[test]
    fn what_cannot_be_measured_is_missing() {
        let fallen = courses(&[row(100.0, 9, 1), row(160.0, 5, 1)], 0.0, None);
        let one = courses(&[row(100.0, 9, 1)], 0.0, Some(4));

        assert_eq!((fallen[0].ticks(), fallen[0].peak()), (None, None));
        assert_eq!(fallen[0].trend(0.0, 2), None);
        assert_eq!((one[0].mean(), one[0].trend(0.0, 0)), (None, None));
    }

    #[test]
    fn peak_of_the_resident_memory() {
        // Pages of 1024 kB: the rss is in MB
        let rows = [row(100.0, 0, 10), row(160.0, 0, 16), row(220.0, 0, 16)];

        let peak = |rows: &[ProcessRow], page_kb| courses(rows, 100.0, page_kb)[0].peak_rss();

        assert_eq!(peak(&rows, Some(1024)), Some((16.0, 60.0)));
        assert_eq!(peak(&rows[..1], Some(1024)), Some((10.0, 0.0)));
        assert_eq!(peak(&rows, None), None);
    }
}
