//! What the plots show: the CPU load and the memory over the time of the recording.

use super::cpu::{COUNTERS, CpuRow, Shares, intervals};
use super::memory::{KB_PER_MB, MemoryRow};
use super::text_table;

/// The CPU time between a sample and the one before it.
#[derive(Debug, PartialEq)]
pub(super) struct CpuPoint {
    /// Seconds since the first sample.
    pub(super) time: f64,
    uptime: f64,
    /// `None` in the first sample, and when the counters did not grow.
    pub(super) shares: Option<Shares>,
}

/// The memory at a sample, in MB; `None` for a field the kernel lacks.
#[derive(Debug, PartialEq)]
pub(super) struct MemoryPoint {
    /// Seconds since the first sample.
    pub(super) time: f64,
    uptime: f64,
    pub(super) total: f64,
    pub(super) used: f64,
    pub(super) really_used: f64,
    buffers: Option<f64>,
    cached: Option<f64>,
    /// Total and free swap.
    pub(super) swap: Option<(f64, f64)>,
}

/// The number of rows before the uptime falls: later ones belong to another start of the device.
pub(super) fn before_restart(uptimes: impl Iterator<Item = f64> + Clone) -> usize {
    let later = uptimes.clone().skip(1);
    1 + uptimes
        .zip(later)
        .take_while(|(one, next)| next >= one)
        .count()
}

/// The CPU time at each sample up to a restart of the device.
///
/// @satisfies: REQ-KPI-013 -- response "the CPU shares of each plotted CPU sample"
pub(super) fn cpu(rows: &[CpuRow]) -> Vec<CpuPoint> {
    let first = rows.first().map_or(0.0, |row| row.uptime);
    rows.iter()
        .zip(intervals(rows))
        .take(before_restart(rows.iter().map(|row| row.uptime)))
        .map(|(row, interval)| CpuPoint {
            time: row.uptime - first,
            uptime: row.uptime,
            shares: interval.shares(),
        })
        .collect()
}

/// The memory at each sample up to a restart of the device.
///
/// @satisfies: REQ-KPI-015 -- response "the used memory, the really used memory and the used swap of
///     each plotted memory sample"
pub(super) fn memory(rows: &[MemoryRow]) -> Vec<MemoryPoint> {
    let first = rows.first().map_or(0.0, |row| row.uptime);
    let mb = |value: f64| value / KB_PER_MB;
    rows.iter()
        .take(before_restart(rows.iter().map(|row| row.uptime)))
        .map(|row| MemoryPoint {
            time: row.uptime - first,
            uptime: row.uptime,
            total: mb(row.total),
            used: mb(row.used),
            really_used: mb(row.really_used),
            buffers: row.buffers.map(mb),
            cached: row.cached.map(mb),
            swap: row.swap_total.map(mb).zip(row.swap_free.map(mb)),
        })
        .collect()
}

/// The content of `CpuLoad2.txt`; the columns up to `Total_CPU_Load` are those of the Python tool,
/// with `Steal_pct` in addition.
pub(super) fn cpu_table(points: &[CpuPoint]) -> String {
    let header = [
        "Time_seconds",
        "System_pct",
        "User_pct",
        "Nice_pct",
        "SoftIRQ_pct",
        "IRQ_pct",
        "IOWait_pct",
        "Steal_pct",
        "Idle_pct",
        "Total_CPU_Load",
        "Uptime_Seconds",
    ];
    let rows = points.iter().map(|point| {
        let shares = point.shares.as_ref();
        let busy: [Option<f64>; COUNTERS] =
            shares.map_or([None; COUNTERS], |shares| shares.busy.map(Some));
        let [system, user, nice, softirq, irq, iowait, steal] = busy;
        let load = shares.map(|shares| shares.load);
        [
            Some(point.time),
            system,
            user,
            nice,
            softirq,
            irq,
            iowait,
            steal,
            load.map(|load| 100.0 - load),
            load,
            Some(point.uptime),
        ]
        .map(text_table::decimal)
    });
    text_table::render(header, rows)
}

/// The content of `Memory.txt`; the columns up to `SwapUsed_MB` are those of the Python tool.
pub(super) fn memory_table(points: &[MemoryPoint]) -> String {
    let header = [
        "Time_seconds",
        "MemTotal_MB",
        "MemUsed_MB",
        "MemReallyUsed_MB",
        "MemFree_MB",
        "MemReallyAvailable_MB",
        "Buffers_MB",
        "Cached_MB",
        "SwapTotal_MB",
        "SwapFree_MB",
        "SwapUsed_MB",
        "Uptime_Seconds",
    ];
    let rows = points.iter().map(|point| {
        [
            Some(point.time),
            Some(point.total),
            Some(point.used),
            Some(point.really_used),
            Some(point.total - point.used),
            Some(point.total - point.really_used),
            point.buffers,
            point.cached,
            point.swap.map(|(total, _)| total),
            point.swap.map(|(_, free)| free),
            point.swap.map(|(total, free)| total - free),
            Some(point.uptime),
        ]
        .map(text_table::decimal)
    });
    text_table::render(header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_samples_end_where_the_uptime_falls() {
        for (uptimes, kept) in [
            (&[][..], 0),
            (&[10.0], 1),
            (&[10.0, 14.0, 14.0, 18.0], 4),
            (&[10.0, 2.0, 6.0, 20.0], 1),
            (&[10.0, 14.0, 2.0], 2),
        ] {
            let all = uptimes.iter().copied();

            let found = all.clone().take(before_restart(all)).count();

            assert_eq!(found, kept, "{uptimes:?}");
        }
    }

    #[test]
    fn no_row_gives_no_point() {
        assert_eq!((cpu(&[]), memory(&[])), (Vec::new(), Vec::new()));
    }
}
