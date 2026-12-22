//! Turns `/proc` text into values and calculates from them; no input or output.

use std::collections::HashMap;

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

/// One reading of `/proc/uptime` and the cpu lines of `/proc/stat`.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuSample {
    /// Seconds since the device started.
    pub uptime: f64,
    /// Seconds spent idle, summed over all cores.
    pub idle: f64,
    /// Number of `cpu<N>` lines.
    pub cores: usize,
    /// Counters of the `cpu` line in the kernel's order, `user` to `guest_nice`; `None` for one
    /// the kernel does not provide.
    pub counters: [Option<u64>; 10],
}

impl CpuSample {
    /// Parses the output of `cat /proc/uptime` followed by the cpu lines of `/proc/stat`.
    ///
    /// # Errors
    ///
    /// [`ProcDataError`] unless the first line has two numbers, a `cpu` line has at least four
    /// counters, every counter read is a number and there is at least one `cpu<N>` line.
    pub fn parse(text: &str) -> Result<Self, ProcDataError> {
        let mut lines = text.lines();
        let first = lines.next().unwrap_or_default();
        let times: Vec<Option<f64>> = first
            .split_whitespace()
            .map(|word| word.parse().ok().filter(|time: &f64| time.is_finite()))
            .collect();
        let [Some(uptime), Some(idle)] = times[..] else {
            return Err(ProcDataError::new("the uptime and the idle time", first));
        };

        let mut total = None;
        let mut cores = 0;
        for line in lines {
            let mut words = line.split_whitespace();
            match words.next().and_then(|name| name.strip_prefix("cpu")) {
                Some("") => total = Some((line, words)),
                Some(number) if number.bytes().all(|byte| byte.is_ascii_digit()) => cores += 1,
                _ => {}
            }
        }
        let Some((line, mut words)) = total else {
            return Err(ProcDataError::new("a 'cpu' line", text));
        };
        let mut counters = [None; 10];
        for (counter, word) in counters.iter_mut().zip(&mut words) {
            let value = word
                .parse()
                .map_err(|_| ProcDataError::new("a number as CPU counter", word))?;
            *counter = Some(value);
        }
        if counters[3].is_none() {
            return Err(ProcDataError::new("at least four CPU counters", line));
        }
        if cores == 0 {
            return Err(ProcDataError::new("a 'cpu<N>' line per core", text));
        }
        Ok(Self {
            uptime,
            idle,
            cores,
            counters,
        })
    }

    /// The share of time the cores were idle since `previous`, in whole percent from 0 to 100;
    /// `None` when the uptime did not grow.
    pub fn idle_share_since(&self, previous: &CpuSample) -> Option<u8> {
        let passed = self.uptime - previous.uptime;
        if passed <= 0.0 {
            return None;
        }
        // The idle time is summed over all cores, the uptime is not.
        let share = (self.idle - previous.idle) / passed / self.cores as f64 * 100.0;
        Some(share.clamp(0.0, 100.0).round() as u8)
    }
}

/// One reading of `/proc/meminfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySample {
    values: HashMap<String, u64>,
}

impl MemorySample {
    /// Reads the lines `<name>: <number>[ kB]` of `text`; other lines are ignored.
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

    fn parse(total: &str) -> Result<CpuSample, ProcDataError> {
        CpuSample::parse(&format!("10.50 20.25\n{total}\ncpu0 1\ncpu1 1\n"))
    }

    #[test]
    fn parses_the_counters_the_kernel_provides() {
        for count in [4, 7, 10, 12] {
            let words: Vec<String> = (1..=count).map(|n| n.to_string()).collect();
            let sample = parse(&format!("cpu  {}", words.join(" "))).expect("a valid sample");

            let expected: [Option<u64>; 10] =
                std::array::from_fn(|i| (i < count).then_some(i as u64 + 1));
            assert_eq!((sample.uptime, sample.idle, sample.cores), (10.5, 20.25, 2));
            assert_eq!(sample.counters, expected, "{count}");
        }
    }

    #[test]
    fn parses_this_machine() {
        let uptime = std::fs::read_to_string("/proc/uptime").expect("a Linux machine");
        let stat = std::fs::read_to_string("/proc/stat").expect("a Linux machine");
        let cpu: Vec<&str> = stat.lines().filter(|l| l.starts_with("cpu")).collect();

        let sample = CpuSample::parse(&format!("{uptime}{}\n", cpu.join("\n")))
            .expect("the kernel's own format");

        assert_eq!(sample.cores, cpu.len() - 1);
    }

    #[test]
    fn rejects_text_that_is_no_sample() {
        for text in [
            "",
            "10.0\ncpu 1 2 3 4\ncpu0 1\n",
            "10.0 x\ncpu 1 2 3 4\ncpu0 1\n",
            "10.0 2.0\ncpu 1 2 3\ncpu0 1\n",
            "10.0 2.0\ncpu 1 2 3 4\n",
            "10.0 2.0\ncpu0 1 2 3 4\n",
            "10.0 2.0\ncpu 1 2 3 4 five\ncpu0 1\n",
        ] {
            let error = CpuSample::parse(text).expect_err(text);

            assert_eq!(error.to_string().lines().count(), 1, "{error}");
        }
    }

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

    #[test]
    fn idle_share_is_per_core_and_limited() {
        let sample = |uptime, idle, cores| CpuSample {
            uptime,
            idle,
            cores,
            counters: [None; 10],
        };
        for (uptime, idle, cores, expected) in [
            (104.0, 203.0, 1, Some(75)),
            (104.0, 212.0, 4, Some(75)),
            (100.0, 201.0, 1, None),
            (99.0, 201.0, 1, None),
            (104.0, 220.0, 1, Some(100)),
            (104.0, 190.0, 1, Some(0)),
        ] {
            let share = sample(uptime, idle, cores).idle_share_since(&sample(100.0, 200.0, cores));

            assert_eq!(share, expected, "{uptime} {idle} {cores}");
        }
    }
}
