//! The memory usage of each phase.

use super::csv_table::Row;
use super::{by_phase, text_table};

/// kB in a MB of the KPI files.
pub(super) const KB_PER_MB: f64 = 1024.0;

/// The memory of a row of `sysMem.csv`, in kB.
pub(super) struct MemoryRow {
    marker: String,
    /// Seconds since the device started.
    pub(super) uptime: f64,
    pub(super) total: f64,
    pub(super) used: f64,
    /// Used and not available to programs: caches that can be dropped are left out.
    pub(super) really_used: f64,
    pub(super) buffers: Option<f64>,
    pub(super) cached: Option<f64>,
    pub(super) swap_total: Option<f64>,
    pub(super) swap_free: Option<f64>,
}

/// The memory usage of a phase.
#[derive(Debug, PartialEq)]
pub(super) struct MemoryUsage {
    marker: String,
    used_percent: f64,
    really_used_percent: f64,
    used_mb: f64,
    really_used_mb: f64,
    total_mb: f64,
    samples: usize,
}

impl MemoryRow {
    pub(super) fn read(row: &Row) -> Result<Self, String> {
        let total = row.number("MemTotal")?;
        if total <= 0.0 {
            return Err("a 'MemTotal' above 0".to_owned());
        }
        let free = row.number("MemFree")?;
        let available = match row.optional("MemAvailable")? {
            Some(available) => available,
            // Kernels before 3.14: shared memory is counted in `Cached` but cannot be dropped.
            None => free + row.number("Buffers")? + row.number("Cached")? - row.number("Shmem")?,
        };
        Ok(Self {
            marker: row.text("marker")?.to_owned(),
            uptime: row.number("uptime")?,
            total,
            used: total - free,
            really_used: total - available,
            buffers: row.optional("Buffers")?,
            cached: row.optional("Cached")?,
            swap_total: row.optional("SwapTotal")?,
            swap_free: row.optional("SwapFree")?,
        })
    }
}

/// The memory usage of each phase, in the order of the recording: means over its samples.
///
/// @satisfies: REQ-KPI-003 -- response "the mean used memory and the mean really used memory of
///     each phase with memory samples"
pub(super) fn memory_usages(rows: &[MemoryRow]) -> Vec<MemoryUsage> {
    by_phase(rows.iter().map(|row| (row.marker.as_str(), row)))
        .into_iter()
        .map(|(marker, rows)| {
            let samples = rows.len();
            // A phase has at least the row that opened it.
            let mean = |value: fn(&MemoryRow) -> f64| {
                rows.iter().map(|row| value(row)).sum::<f64>() / samples as f64
            };
            MemoryUsage {
                marker: marker.to_owned(),
                used_percent: mean(|row| row.used / row.total * 100.0),
                really_used_percent: mean(|row| row.really_used / row.total * 100.0),
                used_mb: mean(|row| row.used) / KB_PER_MB,
                really_used_mb: mean(|row| row.really_used) / KB_PER_MB,
                total_mb: mean(|row| row.total) / KB_PER_MB,
                samples,
            }
        })
        .collect()
}

/// The content of `KPI_MemoryUsage.txt`.
pub(super) fn table(usages: &[MemoryUsage]) -> String {
    let header = [
        "marker",
        "MemUsed.mean(%)",
        "MemReallyUsed.mean(%)",
        "MemUsed.mean(MB)",
        "MemReallyUsed.mean(MB)",
        "MemTotal(MB)",
        "count",
    ];
    let rows = usages.iter().map(|usage| {
        [
            usage.marker.clone(),
            text_table::decimal(Some(usage.used_percent)),
            text_table::decimal(Some(usage.really_used_percent)),
            text_table::decimal(Some(usage.used_mb)),
            text_table::decimal(Some(usage.really_used_mb)),
            text_table::decimal(Some(usage.total_mb)),
            usage.samples.to_string(),
        ]
    });
    text_table::render(header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_phase_has_its_own_mean() {
        let row = |marker: &str, used, really_used| MemoryRow {
            marker: marker.to_owned(),
            uptime: 0.0,
            total: 4096.0,
            used,
            really_used,
            buffers: None,
            cached: None,
            swap_total: None,
            swap_free: None,
        };

        let usages = memory_usages(&[
            row("a", 1024.0, 0.0),
            row("b", 4096.0, 2048.0),
            row("a", 3072.0, 1024.0),
        ]);

        let usage = |marker: &str, percent: [f64; 2], mb: [f64; 2], samples| MemoryUsage {
            marker: marker.to_owned(),
            used_percent: percent[0],
            really_used_percent: percent[1],
            used_mb: mb[0],
            really_used_mb: mb[1],
            total_mb: 4.0,
            samples,
        };
        assert_eq!(
            usages,
            [
                usage("a", [50.0, 12.5], [2.0, 0.5], 2),
                usage("b", [100.0, 50.0], [4.0, 2.0], 1),
            ]
        );
    }
}
