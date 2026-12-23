//! One CSV file of a recording: a header, then rows.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use super::{CaptureError, file_error};

/// A new CSV file that holds its header.
pub(super) struct CsvFile {
    path: PathBuf,
    file: File,
    /// The size of the file up to its last complete row.
    complete: u64,
}

impl CsvFile {
    /// Writes `header` as the first line of the new, empty file.
    pub(super) fn create(
        (path, mut file): (PathBuf, File),
        header: &str,
    ) -> Result<Self, CaptureError> {
        let line = format!("{header}\n");
        file.write_all(line.as_bytes()).map_err(file_error(&path))?;
        let complete = line.len() as u64;
        Ok(Self {
            path,
            file,
            complete,
        })
    }

    /// Writes one row; every field, the last one too, ends with a separator, as in the header.
    /// A `;` or control character in a field becomes `_`.
    pub(super) fn write_row(&mut self, fields: &[String]) -> Result<(), CaptureError> {
        self.write(&row(fields))
    }

    /// Writes rows that belong together, as [`CsvFile::write_row`] does: all of them or none.
    ///
    /// @satisfies: REQ-CAP-023 -- trigger "the rows of a process in a process memory sample cannot
    ///     all be written", response "remove all of them from sysSmaps.csv" via `write`
    pub(super) fn write_rows(&mut self, rows: &[Vec<String>]) -> Result<(), CaptureError> {
        self.write(&rows.iter().map(|fields| row(fields)).collect::<String>())
    }

    /// Writes complete lines; on a failure none of them stays.
    ///
    /// @satisfies: REQ-CAP-020 -- trigger "a row cannot be written completely", response "remove
    ///     the incomplete row from its CSV file" via `File::set_len`
    fn write(&mut self, lines: &str) -> Result<(), CaptureError> {
        // Unbuffered: a crash loses at most the sample being written.
        if let Err(error) = self.file.write_all(lines.as_bytes()) {
            // The first error says more than one of the clean-up.
            let _ = self.file.set_len(self.complete);
            return Err(file_error(&self.path)(error));
        }
        self.complete += lines.len() as u64;
        Ok(())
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
