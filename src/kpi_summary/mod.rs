//! Calculates the KPI files of a recording from its CSV files.

mod cpu;
mod csv_table;
mod memory;
mod text_table;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cpu::{CpuRow, cpu_loads};
use csv_table::CsvTable;
use memory::{MemoryRow, memory_usages};

/// The program name in the first line of a `test.log` of this program.
const PROGRAM: &str = "sysperf-recorder";

/// A recording cannot be summarised.
#[derive(Debug, thiserror::Error)]
pub enum SummaryError {
    /// A file cannot be read or written.
    #[error("{}: {source}", path.display())]
    File {
        /// The file.
        path: PathBuf,
        /// The system's cause.
        source: io::Error,
    },
    /// The directory holds a recording of another program, such as the Python tool.
    #[error("{}: not written by sysperf-recorder; only its own recordings can be summarised", .0.display())]
    Foreign(PathBuf),
    /// A CSV file holds no sample.
    #[error("{}: holds no sample", .0.display())]
    Empty(PathBuf),
    /// A line of a CSV file is not as this program writes it.
    #[error("{}, line {line}: expected {expected}", path.display())]
    Line {
        /// The CSV file.
        path: PathBuf,
        /// The number of the line, from 1.
        line: usize,
        /// What the line should hold.
        expected: String,
    },
}

/// Writes the KPI files of the recording in `directory` into it, replacing older ones, and
/// returns their paths. Nothing is written unless all values can be calculated.
///
/// # Errors
///
/// [`SummaryError`] when the directory holds no recording of this program, a CSV file cannot be
/// read or holds no sample, or a KPI file cannot be written.
pub fn summarise(directory: &Path) -> Result<Vec<PathBuf>, SummaryError> {
    check_origin(&directory.join("test.log"))?;
    let samples = CsvTable::read(&directory.join("sysStat.csv"))?.rows(CpuRow::read)?;
    let load = cpu::table(&cpu_loads(&samples));
    let samples = CsvTable::read(&directory.join("sysMem.csv"))?.rows(MemoryRow::read)?;
    let usage = memory::table(&memory_usages(&samples));
    [("KPI_CpuLoad.txt", load), ("KPI_MemoryUsage.txt", usage)]
        .into_iter()
        .map(|(name, text)| {
            let path = directory.join(name);
            fs::write(&path, text).map_err(file_error(&path))?;
            Ok(path)
        })
        .collect()
}

/// Whether this program wrote the log: its first message begins with the program's name. The
/// version that follows it is not checked, so recordings of every version are accepted.
///
/// @satisfies: REQ-KPI-004 -- trigger "a directory holds no recording of sysperf-recorder",
///     response "fail with an error naming its test.log"
fn check_origin(log: &Path) -> Result<(), SummaryError> {
    let text = fs::read_to_string(log).map_err(file_error(log))?;
    // Date, time and level come first.
    let first = text.lines().next().unwrap_or_default();
    if first.split_whitespace().nth(3) == Some(PROGRAM) {
        Ok(())
    } else {
        Err(SummaryError::Foreign(log.to_owned()))
    }
}

/// The items of each phase, given with their marker. The phases keep the order in which they begin.
fn by_phase<'m, T>(items: impl IntoIterator<Item = (&'m str, T)>) -> Vec<(&'m str, Vec<T>)> {
    let mut phases: Vec<(&str, Vec<T>)> = Vec::new();
    for (marker, item) in items {
        match phases.iter_mut().find(|(name, _)| *name == marker) {
            Some((_, items)) => items.push(item),
            None => phases.push((marker, vec![item])),
        }
    }
    phases
}

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> SummaryError {
    let path = path.to_owned();
    |source| SummaryError::File { path, source }
}
