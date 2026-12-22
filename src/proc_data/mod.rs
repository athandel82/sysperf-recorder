//! Turns `/proc` text into values and calculates from them; no input or output.

mod cpu;
mod memory;
mod process;

pub use cpu::CpuSample;
pub use memory::MemorySample;
pub use process::{ProcessSample, ProcessStat};

/// A `/proc` text does not hold what was expected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected {expected}, found '{found}'")]
pub struct ProcDataError {
    expected: &'static str,
    found: String,
}

impl ProcDataError {
    fn new(expected: &'static str, found: &str) -> Self {
        Self {
            expected,
            // One line is enough to find the fault, and keeps the message on one line.
            found: found.lines().next().unwrap_or_default().to_owned(),
        }
    }
}
