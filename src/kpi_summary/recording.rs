//! The files of a recording, read and checked.

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

use super::cpu::CpuRow;
use super::csv_table::CsvTable;
use super::memory::MemoryRow;
use super::process_memory::{LibraryRow, Processes};
use super::processes::ProcessRow;
use super::{SummaryError, check_origin, file_error};

/// What a result directory holds of a recording.
pub(super) struct Recording {
    /// The content of `test.log`.
    pub(super) log: String,
    pub(super) cpu: Vec<CpuRow>,
    pub(super) memory: Vec<MemoryRow>,
    pub(super) processes: Vec<ProcessRow>,
    pub(super) libraries: Vec<LibraryRow>,
    /// The baseline in `testinfo.yaml`; `None` when the file is missing or unreadable.
    pub(super) baseline: Option<String>,
    pub(super) has_top: bool,
}

impl Recording {
    /// Reads the recording in `directory`, which must be one of this program and hold a sample.
    ///
    /// @satisfies: REQ-KPI-010 -- trigger "a CSV file of a recording holds no sample", response
    ///     "write the KPI files that need only the other CSV files"
    pub(super) fn read(directory: &Path) -> Result<Self, SummaryError> {
        let log = directory.join("test.log");
        // The recording may have ended inside a character of the last line.
        let log_bytes = fs::read(&log).map_err(file_error(&log))?;
        let log_text = String::from_utf8_lossy(&log_bytes).into_owned();
        check_origin(&log, &log_text)?;
        let read = |name: &str| CsvTable::read(&directory.join(name));
        let cpu = read("sysStat.csv")?.rows(CpuRow::read)?;
        let memory = read("sysMem.csv")?.rows(MemoryRow::read)?;
        let processes = read("sysProc.csv")?.rows(ProcessRow::read)?;
        let known = Processes::of(&processes);
        let libraries = read("sysSmaps.csv")?;
        // Without a row when the process memory was left out of the recording. Its rows mean
        // nothing without those of the processes.
        let libraries = if processes.is_empty() {
            Vec::new()
        } else {
            libraries.rows(|row| LibraryRow::read(row, &known))?
        };
        if cpu.is_empty() && memory.is_empty() && processes.is_empty() {
            return Err(SummaryError::Empty(directory.to_owned()));
        }
        Ok(Self {
            log: log_text,
            cpu,
            memory,
            processes,
            libraries,
            baseline: baseline(directory),
            has_top: !matches!(
                fs::metadata(directory.join("top.txt")),
                Err(error) if error.kind() == io::ErrorKind::NotFound
            ),
        })
    }
}

fn baseline(directory: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct TestInfo {
        baseline: Option<String>,
    }
    let text = fs::read_to_string(directory.join("testinfo.yaml")).ok()?;
    serde_saphyr::from_str::<TestInfo>(&text).ok()?.baseline
}
