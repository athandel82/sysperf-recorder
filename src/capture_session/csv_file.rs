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
    /// A `;` or control character in a field becomes `_`.
    pub(super) fn write_row(&mut self, fields: &[String]) -> Result<(), CaptureError> {
        // Unbuffered: a crash loses at most the sample being written.
        self.file
            .write_all(row(fields).as_bytes())
            .map_err(file_error(&self.path))
    }
}

fn row(fields: &[String]) -> String {
    let fields: Vec<String> = fields
        .iter()
        // Either would shift the fields that follow.
        .map(|field| field.replace(|c: char| c == ';' || c.is_control(), "_"))
        .collect();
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

    #[test]
    fn a_separator_or_control_character_in_a_field_is_replaced() {
        let fields = ["a;b\nc\rd\te f".to_owned()];

        assert_eq!(row(&fields), "a_b_c_d_e f;\n");
    }
}
