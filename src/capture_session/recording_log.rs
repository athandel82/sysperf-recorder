//! `test.log`: what happened during a recording. A result file, not the program's logging.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use super::{CaptureError, file_error};

/// How much a line of the log matters.
#[derive(Debug, Clone, Copy)]
pub(super) enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

/// The open log of one recording.
pub(super) struct RecordingLog {
    path: PathBuf,
    file: File,
}

impl RecordingLog {
    /// Creates the empty log.
    pub(super) fn create(path: PathBuf) -> Result<Self, CaptureError> {
        let file = File::create_new(&path).map_err(file_error(&path))?;
        Ok(Self { path, file })
    }

    /// Appends one line; line breaks in `message` become spaces.
    pub(super) fn write(
        &mut self,
        time: jiff::civil::DateTime,
        level: Level,
        message: &str,
    ) -> Result<(), CaptureError> {
        let time = time.strftime("%Y-%m-%d %H:%M:%S");
        let message = message.replace(['\r', '\n'], " ");
        let line = format!("{time} {:<8} {message}\n", level.name());
        self.file
            .write_all(line.as_bytes())
            .map_err(file_error(&self.path))
    }
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;

    use super::*;

    #[test]
    fn a_log_that_cannot_be_written_is_an_error_naming_the_file() {
        // A full device: permissions would not stop tests run as root.
        let path = PathBuf::from("/dev/full");
        let file = OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("a Linux machine");
        let mut log = RecordingLog {
            path: path.clone(),
            file,
        };
        let time = jiff::civil::date(2026, 1, 2).at(3, 4, 5, 0);

        let result = log.write(time, Level::Info, "lost");

        assert!(matches!(&result, Err(CaptureError::File { path: named, .. }) if *named == path));
    }
}
