//! A result file that takes a text completely or not at all.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use super::{RecorderError, file_error};

/// A new file that is written block by block.
pub(super) struct BlockFile {
    path: PathBuf,
    file: File,
    /// The size of the file up to its last complete block.
    complete: u64,
}

impl BlockFile {
    /// The blocks of the new, empty file.
    pub(super) fn new((path, file): (PathBuf, File)) -> Self {
        Self {
            path,
            file,
            complete: 0,
        }
    }

    /// Appends `block`; on a failure nothing of it stays.
    ///
    /// @satisfies: REQ-REC-020 -- trigger "a row cannot be written completely", response "remove
    ///     the incomplete row from its CSV file" via `File::set_len`
    /// @satisfies: REQ-REC-026 -- trigger "an output of top cannot be written completely", response
    ///     "remove that output from top.txt" via `File::set_len`
    pub(super) fn write(&mut self, block: &str) -> Result<(), RecorderError> {
        // Unbuffered: a crash loses at most the sample being written.
        if let Err(error) = self.file.write_all(block.as_bytes()) {
            // The first error says more than one of the clean-up.
            let _ = self.file.set_len(self.complete);
            return Err(file_error(&self.path)(error));
        }
        self.complete += block.len() as u64;
        Ok(())
    }
}
