//! One CSV file of a recording: a header, then rows.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use super::{CaptureError, file_error};

/// A new CSV file that holds its header.
pub(super) struct CsvFile {
    path: PathBuf,
    file: File,
}

impl CsvFile {
    /// Creates the file and writes `header` as its first line.
    pub(super) fn create(path: PathBuf, header: &str) -> Result<Self, CaptureError> {
        let mut file = File::create_new(&path).map_err(file_error(&path))?;
        writeln!(file, "{header}").map_err(file_error(&path))?;
        Ok(Self { path, file })
    }

    /// Writes one row; every field, the last one too, ends with a separator, as in the header.
    pub(super) fn write_row(&mut self, fields: &[String]) -> Result<(), CaptureError> {
        // Unbuffered: a crash loses at most the sample being written.
        self.file
            .write_all(row(fields).as_bytes())
            .map_err(file_error(&self.path))
    }
}

fn row(fields: &[String]) -> String {
    format!("{};\n", fields.join(";"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_last_field_keeps_its_separator() {
        let fields = ["a".to_owned(), String::new()];

        assert_eq!(row(&fields), "a;;\n");
    }
}
