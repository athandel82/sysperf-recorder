//! The memory sample: `/proc/meminfo`.

use std::collections::HashMap;

use super::ProcDataError;

/// One reading of `/proc/meminfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySample {
    values: HashMap<String, u64>,
}

impl MemorySample {
    /// Reads the lines `<name>: <number>[ kB]` of `text`; lines without `:` are ignored.
    ///
    /// # Errors
    ///
    /// [`ProcDataError`] when a value is no number or there is no `MemTotal`.
    pub fn parse(text: &str) -> Result<Self, ProcDataError> {
        let mut values = HashMap::new();
        for line in text.lines() {
            let Some((name, rest)) = line.split_once(':') else {
                continue;
            };
            let value = rest
                .split_whitespace()
                .next()
                .and_then(|word| word.parse().ok())
                .ok_or_else(|| ProcDataError::new("a number as memory value", line))?;
            values.insert(name.to_owned(), value);
        }
        if !values.contains_key("MemTotal") {
            return Err(ProcDataError::new("a 'MemTotal' line", text));
        }
        Ok(Self { values })
    }

    /// The value of a field, named as the kernel names it; `None` when it did not give it.
    pub fn value(&self, field: &str) -> Option<u64> {
        self.values.get(field).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_memory_of_this_machine() {
        let text = std::fs::read_to_string("/proc/meminfo").expect("a Linux machine");

        let sample = MemorySample::parse(&text).expect("the kernel's own format");

        assert!(sample.value("MemTotal") > Some(0));
        assert!(sample.value("Active(anon)").is_some());
    }

    #[test]
    fn the_lines_of_the_cpu_sample_are_no_memory_values() {
        let text = "10.0 2.0\ncpu 1 2 3 4\ncpu0 1\nMemTotal: 8 kB\nHugePages_Total: 3\n";

        let sample = MemorySample::parse(text).expect("a valid sample");

        let values = (sample.value("MemTotal"), sample.value("HugePages_Total"));
        assert_eq!(values, (Some(8), Some(3)));
        assert_eq!(sample.values.len(), 2);
    }

    #[test]
    fn rejects_text_that_is_no_memory_sample() {
        for text in [
            "",
            "MemFree: 1 kB\n",
            "MemTotal: much kB\n",
            "MemTotal: 1 kB\nMemFree: much kB\n",
            "MemTotal: 1 kB\nMemFree:\n",
        ] {
            let error = MemorySample::parse(text).expect_err(text);

            assert_eq!(error.to_string().lines().count(), 1, "{error}");
        }
    }
}
