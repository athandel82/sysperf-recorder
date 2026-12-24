//! Calculates the KPI files of a recording from its CSV files.

mod courses;
mod cpu;
mod csv_table;
mod memory;
mod plot;
mod process_memory;
mod processes;
mod report;
mod startup;
mod text_table;
mod timeline;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::configuration::Limits;
use cpu::{CpuRow, cpu_loads, largest_difference};
use csv_table::CsvTable;
use memory::{MemoryRow, memory_usages};
use process_memory::{LibraryRow, Processes};
use processes::{ProcessRow, process_loads};
use startup::startup_loads;

/// The program name in the first line of a `test.log` of this program.
const PROGRAM: &str = "sysperf-recorder";

/// The files about the startup, each with its window: seconds of the device's uptime.
const STARTUP_WINDOWS: [(&str, f64); 2] = [
    ("KPI_StartupTop_60.txt", 60.0),
    ("KPI_StartupTop_120.txt", 120.0),
];

/// The name of the report.
const REPORT: &str = "report.md";

/// The difference between CPU load and counter load, in percentage points, above which the CPU load
/// of a recording is unreliable: where both sources are right, they agree within rounding.
const UNRELIABLE_DIFFERENCE: f64 = 10.0;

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
    /// No CSV file of the result directory holds a sample.
    #[error("{}: holds no sample", .0.display())]
    Empty(PathBuf),
    /// A plot cannot be drawn.
    #[error("cannot draw {name}: {cause}")]
    Plot {
        /// The file.
        name: &'static str,
        /// What the drawing library says.
        cause: String,
    },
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

/// What [`summarise`] made of a recording.
#[derive(Debug)]
pub struct Summary {
    /// The paths of the KPI files written.
    pub files: Vec<PathBuf>,
    /// What a reader of the files has to know, one line each: the recording is not complete, a KPI
    /// file is missing because there is no sample for it, or a value is not reliable.
    pub notes: Vec<String>,
}

/// Writes the KPI files of the recording in `directory` into it, the report judged by `limits`
/// among them, replacing older ones. A KPI file
/// without a sample to calculate it from is left out, and an older one of that name is removed.
/// Nothing is written unless all values can be calculated.
///
/// # Errors
///
/// [`SummaryError`] when the directory holds no recording of this program, a CSV file cannot be
/// read, none holds a sample, a plot cannot be drawn, or a KPI file cannot be written.
///
/// @satisfies: REQ-KPI-010 -- trigger "a CSV file of a recording holds no sample", response "write
///     the KPI files that need only the other CSV files"
/// @satisfies: REQ-KPI-011 -- trigger "a summary leaves out a KPI file", response "remove the one
///     of an earlier summary from the result directory"
/// @satisfies: REQ-KPI-016 -- trigger "a recording holds an unreliable CPU load", response "give a
///     note that names CpuLoad2.mean as the value to use" via `largest_difference`
pub fn summarise(directory: &Path, limits: &Limits) -> Result<Summary, SummaryError> {
    let log = directory.join("test.log");
    // The recording may have ended inside a character of the last line.
    let log_bytes = fs::read(&log).map_err(file_error(&log))?;
    let log_text = String::from_utf8_lossy(&log_bytes);
    check_origin(&log, &log_text)?;
    let read = |name: &str| CsvTable::read(&directory.join(name));
    let cpu_rows = read("sysStat.csv")?.rows(CpuRow::read)?;
    let memory_rows = read("sysMem.csv")?.rows(MemoryRow::read)?;
    let process_rows = read("sysProc.csv")?.rows(ProcessRow::read)?;
    let processes = Processes::of(&process_rows);
    let libraries = read("sysSmaps.csv")?;
    // Without a row when the process memory was left out of the recording. Its rows mean nothing
    // without those of the processes.
    let libraries = if process_rows.is_empty() {
        Vec::new()
    } else {
        libraries.rows(|row| LibraryRow::read(row, &processes))?
    };

    let mut notes: Vec<String> = unfinished(&log_text).into_iter().collect();
    let mut tables = Vec::new();
    for (source, name, missing, empty, table) in [
        (
            "sysStat.csv",
            "KPI_CpuLoad.txt",
            "KPI_CpuLoad.txt, CpuLoad2.txt or CpuLoad2.png",
            cpu_rows.is_empty(),
            cpu::table(&cpu_loads(&cpu_rows)),
        ),
        (
            "sysMem.csv",
            "KPI_MemoryUsage.txt",
            "KPI_MemoryUsage.txt, Memory.txt or Memory.png",
            memory_rows.is_empty(),
            memory::table(&memory_usages(&memory_rows)),
        ),
        (
            "sysProc.csv",
            "KPI_ProcTop.txt",
            "KPI_ProcTop.txt, KPI_StartupTop or KPI_MemoryTop file",
            process_rows.is_empty(),
            processes::table(&process_loads(&process_rows)),
        ),
    ] {
        if empty {
            notes.push(format!(
                "{source} holds no sample, so there is no {missing}"
            ));
        } else {
            tables.push((name, table));
        }
    }
    if tables.is_empty() {
        return Err(SummaryError::Empty(directory.to_owned()));
    }
    // No file for a window without a sample.
    let startup_tables: Vec<(&str, String)> = STARTUP_WINDOWS
        .iter()
        .filter_map(|&(name, window)| {
            let loads = startup_loads(&process_rows, window)?;
            Some((name, startup::table(&loads)))
        })
        .collect();
    let startup_files: Vec<&str> = startup_tables.iter().map(|(name, _)| *name).collect();
    tables.extend(startup_tables);
    tables.extend(process_memory::tables(&libraries, &processes));

    let mut contents: Vec<(&str, Vec<u8>)> = tables
        .into_iter()
        .map(|(name, text)| (name, text.into_bytes()))
        .collect();
    let cpu = timeline::cpu(&cpu_rows);
    if !cpu.is_empty() {
        contents.push(("CpuLoad2.txt", timeline::cpu_table(&cpu).into_bytes()));
        contents.push(("CpuLoad2.png", plot::cpu("CpuLoad2.png", &cpu)?));
    }
    let memory = timeline::memory(&memory_rows);
    if !memory.is_empty() {
        contents.push(("Memory.txt", timeline::memory_table(&memory).into_bytes()));
        contents.push(("Memory.png", plot::memory("Memory.png", &memory)?));
    }
    let difference = largest_difference(&cpu_rows);
    // With a tolerance: exactly the limit can come out a little above it as a float.
    if let Some(points) = difference.filter(|&points| points - UNRELIABLE_DIFFERENCE > 1e-6) {
        notes.push(format!(
            "CpuLoad.mean, CpuLoad.min and CpuLoad.max are unreliable: idle time and CPU counters \
             differ by up to {points:.0} percentage points; use CpuLoad2.mean"
        ));
    }
    if cpu.len() < cpu_rows.len() || memory.len() < memory_rows.len() {
        notes.push("the device restarted: CpuLoad2 and Memory end before that".to_owned());
    }

    let top = top_text(directory);
    let report = report::build(&report::Input {
        cpu: &cpu_rows,
        memory: &memory_rows,
        processes: &process_rows,
        libraries: &libraries,
        limits,
        log: &log_text,
        baseline: baseline(directory),
        top: top.as_deref(),
        startup_files: &startup_files,
    });
    let markdown = report::markdown::render(&report);
    for chart in report.charts {
        contents.push((chart.file, chart.svg.into_bytes()));
    }
    contents.push((REPORT, markdown.into_bytes()));

    // An older file beside the new ones would be taken for one of them.
    for name in file_names().filter(|name| !contents.iter().any(|(written, _)| written == name)) {
        let path = directory.join(name);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(file_error(&path)(error));
            }
            _ => {}
        }
    }
    let mut files = Vec::new();
    for (name, content) in contents {
        let path = directory.join(name);
        fs::write(&path, content).map_err(file_error(&path))?;
        files.push(path);
    }
    Ok(Summary { files, notes })
}

/// The names of all files a summary can write.
fn file_names() -> impl Iterator<Item = &'static str> {
    ["KPI_CpuLoad.txt", "KPI_MemoryUsage.txt", "KPI_ProcTop.txt"]
        .into_iter()
        .chain(STARTUP_WINDOWS.iter().map(|(name, _)| *name))
        .chain(process_memory::file_names())
        .chain(["CpuLoad2.txt", "CpuLoad2.png", "Memory.txt", "Memory.png"])
        .chain(report::CHART_FILES)
        .chain([REPORT])
}

/// The baseline in `testinfo.yaml`; `None` when the file is missing or unreadable.
fn baseline(directory: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct TestInfo {
        baseline: Option<String>,
    }
    let text = fs::read_to_string(directory.join("testinfo.yaml")).ok()?;
    serde_saphyr::from_str::<TestInfo>(&text).ok()?.baseline
}

/// The content of `top.txt`, with invalid characters replaced; `None` without the file. What
/// cannot be read is empty: only the report needs it.
fn top_text(directory: &Path) -> Option<String> {
    match fs::read(directory.join("top.txt")) {
        Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(String::new()),
    }
}

/// The message of a line of `test.log`, after its date, time and level; the level is padded.
fn message(line: &str) -> &str {
    line.splitn(3, ' ')
        .nth(2)
        .and_then(|rest| rest.split_once(' '))
        .map_or("", |(_, message)| message.trim_start())
}

/// How a recording ended, by the last line of its log.
enum Ending<'l> {
    Success,
    Failed(&'l str),
    Unknown,
}

fn ending(log: &str) -> Ending<'_> {
    let message = message(log.lines().last().unwrap_or_default());
    if message == "Recording ended" {
        Ending::Success
    } else if let Some(cause) = message.strip_prefix("Recording failed: ") {
        Ending::Failed(cause)
    } else {
        Ending::Unknown
    }
}

/// What to say about a recording whose log does not end with its success.
///
/// @satisfies: REQ-CLI-011 -- trigger "a failed or incomplete recording"
fn unfinished(log: &str) -> Option<String> {
    match ending(log) {
        Ending::Success => None,
        Ending::Failed(cause) => Some(format!("the recording failed: {cause}")),
        Ending::Unknown => {
            Some("the recording is incomplete: test.log does not say how it ended".to_owned())
        }
    }
}

/// Whether this program wrote the log: its first message begins with the program's name. The
/// version that follows it is not checked, so recordings of every version are accepted.
///
/// @satisfies: REQ-KPI-004 -- trigger "a directory holds no recording of sysperf-recorder",
///     response "fail with an error naming its test.log"
fn check_origin(log: &Path, text: &str) -> Result<(), SummaryError> {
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
