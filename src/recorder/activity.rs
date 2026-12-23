//! What runs on the device between the samples of the recording time, and its device commands.

/// What the device does between the samples of the recording time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activity {
    /// Nothing: the device does its usual work.
    None,
    /// Reads the file at this path of the device from its storage, again and again. Dropping the
    /// page cache before each read needs root.
    ReadFile(String),
    /// Runs `top` after each CPU sample and keeps its output in `top.txt`.
    Top,
}

/// Two lists of processes, 3 seconds apart: the second covers most of the time to the next CPU
/// sample.
pub(super) const TOP_COMMAND: &str = "top -b -n 2 -d 3";

/// Reads the file at `path` from the storage. Without the dropped cache it would come from memory;
/// `tee` and `&&` make a missing right to drop it an error. The block size is a number because old
/// `dd` programs know no `M`.
pub(super) fn read_command(path: &str) -> String {
    format!(
        "sync && echo 1 | tee /proc/sys/vm/drop_caches >/dev/null && dd if={} of=/dev/null \
         bs=1048576",
        quoted(path)
    )
}

/// `text` as one word of a shell command, whatever it holds.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn a_quoted_name_reaches_a_program_unchanged() {
        for name in ["it's big", "a $HOME;true", "'", "x\\y \"z\" `true`"] {
            let script = format!("printf %s {}", quoted(name));

            let output = Command::new("sh")
                .args(["-c", &script])
                .output()
                .expect("a shell");

            assert_eq!(String::from_utf8_lossy(&output.stdout), name);
        }
    }
}
