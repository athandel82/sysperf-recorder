//! Turns `/proc` text into values and calculates from them; no input or output.

mod cpu;
mod maps;
mod memory;
mod process;
mod uptime;

pub use cpu::CpuSample;
pub use maps::{LibraryMemory, ProcessMemory};
pub use memory::MemorySample;
pub use process::{ProcessSample, ProcessStat};
pub use uptime::uptime;

/// A `/proc` text does not hold what was expected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected {expected}, found {}", quoted(.found.as_deref()))]
pub struct ProcDataError {
    expected: &'static str,
    /// The faulty line; `None` when a line is missing, as no line is then the faulty one.
    found: Option<String>,
}

impl ProcDataError {
    pub(crate) fn new(expected: &'static str, found: &str) -> Self {
        Self {
            expected,
            // One line is enough to find the fault, and keeps the message on one line.
            found: Some(found.lines().next().unwrap_or_default().to_owned()),
        }
    }

    pub(crate) fn missing(expected: &'static str) -> Self {
        Self {
            expected,
            found: None,
        }
    }
}

fn quoted(found: Option<&str>) -> String {
    found.map_or_else(|| "none".to_owned(), |line| format!("'{line}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_for_a_missing_line_quotes_no_line() {
        let memory = MemorySample::parse("10.0 2.0\ncpu 1 2 3 4\ncpu0 1\n").err();
        let no_total = CpuSample::parse("10.0 2.0\ncpu0 1\n").err();
        let no_core = CpuSample::parse("10.0 2.0\ncpu 1 2 3 4\n").err();
        let no_processes = ProcessSample::parse("10.0 2.0\ncpu 1 2 3 4\ncpu0 1\n").err();

        let messages = [memory, no_total, no_core, no_processes]
            .map(|error| error.expect("a missing line").to_string());

        assert_eq!(
            messages,
            [
                "expected a 'MemTotal' line, found none",
                "expected a 'cpu' line, found none",
                "expected a 'cpu<N>' line per core, found none",
                "expected a line '=== processes', found none",
            ]
        );
    }
}
