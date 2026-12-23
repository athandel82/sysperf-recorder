//! One CSV file of a recording: a header, then rows.

use std::fs::File;
use std::path::PathBuf;

use super::RecorderError;
use super::block_file::BlockFile;

/// A new CSV file that holds its header.
pub(super) struct CsvFile(BlockFile);

impl CsvFile {
    /// Writes `header` as the first line of the new, empty file.
    pub(super) fn create(file: (PathBuf, File), header: &str) -> Result<Self, RecorderError> {
        let mut file = BlockFile::new(file);
        file.write(&format!("{header}\n"))?;
        Ok(Self(file))
    }

    /// Writes one row; every field, the last one too, ends with a separator, as in the header.
    /// A `;` or control character in a field becomes `_`.
    pub(super) fn write_row(&mut self, fields: &[String]) -> Result<(), RecorderError> {
        self.0.write(&row(fields))
    }

    /// Writes rows that belong together, as [`CsvFile::write_row`] does: all of them or none.
    ///
    /// @satisfies: REQ-REC-023 -- trigger "the rows of a process in a process memory sample cannot
    ///     all be written", response "remove all of them from sysSmaps.csv" via `BlockFile::write`
    pub(super) fn write_rows(&mut self, rows: &[Vec<String>]) -> Result<(), RecorderError> {
        self.0
            .write(&rows.iter().map(|fields| row(fields)).collect::<String>())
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
