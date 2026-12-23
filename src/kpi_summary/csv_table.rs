//! Reads the CSV files of a recording by their column names.

use std::fs;
use std::path::{Path, PathBuf};

use super::{SummaryError, file_error};

/// A CSV file of a recording.
pub(super) struct CsvTable {
    path: PathBuf,
    text: String,
}

/// One row, with the names of its columns.
pub(super) struct Row<'t> {
    columns: &'t [&'t str],
    fields: Vec<&'t str>,
}

impl CsvTable {
    pub(super) fn read(path: &Path) -> Result<Self, SummaryError> {
        let text = fs::read_to_string(path).map_err(file_error(path))?;
        Ok(Self {
            path: path.to_owned(),
            text,
        })
    }

    /// As [`CsvTable::all_rows`], of a file that holds at least one row.
    pub(super) fn rows<T>(
        &self,
        read: impl Fn(&Row) -> Result<T, String>,
    ) -> Result<Vec<T>, SummaryError> {
        let rows = self.all_rows(read)?;
        if rows.is_empty() {
            return Err(SummaryError::Empty(self.path.clone()));
        }
        Ok(rows)
    }

    /// The value `read` makes of each row; its error says what the row should hold. A last line
    /// without its line break is left out: the recording ended while it was written.
    ///
    /// @satisfies: REQ-KPI-005 -- trigger "a row of a CSV file cannot be read", response "fail with
    ///     an error naming the file and the line"
    pub(super) fn all_rows<T>(
        &self,
        read: impl Fn(&Row) -> Result<T, String>,
    ) -> Result<Vec<T>, SummaryError> {
        let complete = self.text.rsplit_once('\n').map_or("", |(lines, _)| lines);
        let mut lines = complete.lines();
        let columns: Vec<&str> = lines.next().unwrap_or_default().split(';').collect();
        lines
            .zip(2..)
            .map(|(text, line)| {
                let fields: Vec<&str> = text.split(';').collect();
                let row = if fields.len() == columns.len() {
                    read(&Row {
                        columns: &columns,
                        fields,
                    })
                } else {
                    Err("one field per column".to_owned())
                };
                row.map_err(|expected| SummaryError::Line {
                    path: self.path.clone(),
                    line,
                    expected,
                })
            })
            .collect()
    }
}

impl Row<'_> {
    /// The text of a column. Of two columns of one name it is the last: in `sysStat.csv` the
    /// counter `idle` comes after the idle time.
    pub(super) fn text(&self, column: &str) -> Result<&str, String> {
        self.columns
            .iter()
            .zip(&self.fields)
            .rfind(|(name, _)| **name == column)
            .map(|(_, field)| *field)
            .ok_or_else(|| format!("a column '{column}'"))
    }

    /// The number in a column, `None` for an empty field.
    pub(super) fn optional(&self, column: &str) -> Result<Option<f64>, String> {
        let text = self.text(column)?;
        if text.is_empty() {
            return Ok(None);
        }
        text.parse()
            .ok()
            .filter(|number: &f64| number.is_finite())
            .map(Some)
            .ok_or_else(|| format!("a number in the column '{column}', found '{text}'"))
    }

    /// The whole number in a column, `None` for an empty field.
    pub(super) fn optional_integer(&self, column: &str) -> Result<Option<u64>, String> {
        let text = self.text(column)?;
        if text.is_empty() {
            return Ok(None);
        }
        text.parse()
            .map(Some)
            .map_err(|_| format!("a whole number in the column '{column}', found '{text}'"))
    }

    /// The whole number in a column that is never empty.
    pub(super) fn integer(&self, column: &str) -> Result<u64, String> {
        self.optional_integer(column)?
            .ok_or_else(|| format!("a whole number in the column '{column}', found none"))
    }

    /// The number in a column that is never empty.
    pub(super) fn number(&self, column: &str) -> Result<f64, String> {
        self.optional(column)?
            .ok_or_else(|| format!("a number in the column '{column}', found none"))
    }
}
