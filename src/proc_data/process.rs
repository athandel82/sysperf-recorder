//! The process sample: a CPU sample and `/proc/[pid]/stat` of every process.

use super::{CpuSample, ProcDataError};

/// The line between the CPU sample and the processes.
const SEPARATOR: &str = "\n=== processes\n";

/// Number of fields of `/proc/[pid]/stat` from `state` to `exit_code`.
const FIELDS: usize = 50;

/// The fields a line must reach, from `state` to `rss`.
const REQUIRED_FIELDS: usize = 22;

/// The most bytes of a name a program can choose; the kernel cuts off the rest.
const NAME_LENGTH: usize = 15;

/// One reading of the CPU sample and of every process.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessSample {
    /// The CPU sample read with the processes.
    pub cpu: CpuSample,
    /// The processes whose lines were understood, in the order of the text.
    pub processes: Vec<ProcessStat>,
    /// Number of lines skipped: those that are no `stat` line, and all lines of a process whose
    /// name holds a line break.
    pub not_understood: usize,
}

impl ProcessSample {
    /// Parses the output of a CPU sample, the line `=== processes` and the `stat` lines.
    ///
    /// # Errors
    ///
    /// [`ProcDataError`] when the line `=== processes` is missing, the text before it is no CPU
    /// sample or no line after it is understood.
    pub fn parse(text: &str) -> Result<Self, ProcDataError> {
        // Split first: a process name must never be read as a cpu line.
        let Some((head, lines)) = text.split_once(SEPARATOR) else {
            return Err(ProcDataError::missing("a line '=== processes'"));
        };
        let cpu = CpuSample::parse(head)?;
        let mut processes = Vec::new();
        let mut not_understood = 0;
        let mut in_broken_name = false;
        for line in lines.lines() {
            // The rest of a broken name can look like a process line of its own.
            if in_broken_name || opens_a_broken_name(line) {
                // The opening line always leaves the name open; it also holds the process ID.
                in_broken_name = !in_broken_name || is_within_a_name(line);
                not_understood += 1;
                continue;
            }
            match ProcessStat::parse(line) {
                Some(process) => processes.push(process),
                None => not_understood += 1,
            }
        }
        if processes.is_empty() {
            return Err(ProcDataError::new("a process line", lines));
        }
        Ok(Self {
            cpu,
            processes,
            not_understood,
        })
    }
}

/// Whether `line` starts a process name that holds a line break.
fn opens_a_broken_name(line: &str) -> bool {
    line.split_once(" (")
        .is_some_and(|(pid, name)| pid.parse::<u32>().is_ok() && is_within_a_name(name))
}

/// Whether `text`, which a line break ends, is part of a process name: the fields that follow a
/// name are longer than any name. What the name holds says nothing, as a program chooses it.
fn is_within_a_name(text: &str) -> bool {
    text.chars().count() < NAME_LENGTH
}

/// One line of `/proc/[pid]/stat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessStat {
    /// The process ID.
    pub pid: u32,
    /// The process name, without the parentheses of the kernel.
    pub name: String,
    fields: [String; FIELDS],
}

impl ProcessStat {
    /// The fields `state` to `exit_code` in the kernel's order, as the kernel wrote them; empty
    /// for one the kernel does not provide.
    pub fn fields(&self) -> &[String; FIELDS] {
        &self.fields
    }

    /// Whether the process has memory of its own: kernel threads and zombies have none.
    pub fn has_memory(&self) -> bool {
        // `vsize`, field 23 of the line; the fields start with field 3.
        self.fields[20] != "0"
    }

    /// `None` for a line that is not understood.
    fn parse(line: &str) -> Option<Self> {
        let (pid, rest) = line.split_once(" (")?;
        // The name may hold spaces and parentheses itself; only the last one ends it.
        let (name, rest) = rest.rsplit_once(')')?;
        let pid = pid.parse().ok()?;
        let mut words = rest.split_whitespace();
        let state = words.next().filter(|state| state.chars().count() == 1)?;
        let mut fields: [String; FIELDS] = std::array::from_fn(|_| String::new());
        state.clone_into(&mut fields[0]);
        let mut count = 1;
        for (field, word) in fields.iter_mut().skip(1).zip(words) {
            // Wide enough for the unsigned 64-bit values and for the negative ones.
            word.parse::<i128>().ok()?;
            word.clone_into(field);
            count += 1;
        }
        (count >= REQUIRED_FIELDS).then(|| Self {
            pid,
            name: name.to_owned(),
            fields,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    const CPU: &str = "10.0 2.0\ncpu 1 2 3 4\ncpu0 1 2 3 4\n=== processes\n";

    fn parse(lines: &str) -> Result<ProcessSample, ProcDataError> {
        ProcessSample::parse(&format!("{CPU}{lines}"))
    }

    /// A line with `count` fields after the name: the state, then 1, 2, ...
    fn line(pid: u32, name: &str, count: usize) -> String {
        let numbers: Vec<String> = (1..count).map(|n| n.to_string()).collect();
        format!("{pid} ({name}) S {}\n", numbers.join(" "))
    }

    #[test]
    fn parses_this_machine() {
        let command = "cat /proc/uptime && grep '^cpu' /proc/stat && echo '=== processes' && \
                       { cat /proc/[0-9]*/stat 2>/dev/null || [ $? -eq 1 ]; }";
        let output = Command::new("sh")
            .args(["-c", command])
            .output()
            .expect("a shell");
        assert!(output.status.success());

        let sample = ProcessSample::parse(&String::from_utf8_lossy(&output.stdout))
            .expect("the kernel's own format");

        assert_eq!(sample.not_understood, 0);
        let own = std::process::id();
        assert!(sample.processes.iter().any(|process| process.pid == own));
    }

    #[test]
    fn a_name_is_everything_between_the_outer_parentheses() {
        for name in ["Web Content", "a) S 1 (b", ")", "(", ""] {
            let sample = parse(&line(5, name, 50)).expect(name);

            let process = &sample.processes[0];
            assert_eq!((process.pid, process.name.as_str()), (5, name));
            assert_eq!(process.fields()[..2], ["S", "1"], "{name}");
        }
    }

    #[test]
    fn lines_that_are_not_understood_are_counted_and_the_others_kept() {
        let good = line(1, "a", 50);
        for (bad, count) in [
            (line(2, "broken\nname", 50), 2),
            // Longer than any name, so no name broken by a line break
            ("2 (abcdefghijklmno\n".to_owned(), 1),
            (line(2, "x\n1 (init", 50), 2),
            (line(2, "a)\n7 (b", 50), 2),
            (line(723_718, "abcdefg\n7 (b", 50), 2),
            (line(723_718, "abcdefg)\n7 (b", 50), 2),
            (line(2, "a) S\n7 (b", 50), 2),
            (line(2, "a)\n)\n7 (b", 50), 3),
            (line(2, "\n7 (b", 50), 2),
            (line(2, ") S 1 2 3 4 5 \n", 50), 2),
            (line(2, "a", 50).replace(" 7 ", " seven "), 1),
            (line(2, "a", 50).replace(" S ", " SS "), 1),
            (line(2, "a", 50).replace("2 (", "two ("), 1),
            (line(2, "a", 21), 1),
            ("\n".to_owned(), 1),
        ] {
            let sample = parse(&format!("{bad}{good}")).expect("one good line");

            assert_eq!(sample.not_understood, count, "{bad}");
            assert_eq!(sample.processes.len(), 1, "{bad}");
            assert_eq!(sample.processes[0].pid, 1, "{bad}");
        }
    }

    #[test]
    fn a_name_left_open_at_the_end_takes_only_its_own_lines() {
        let text = format!("{}2 (open\n1 init\n", line(1, "a", 50));

        let sample = parse(&text).expect("one good line");

        assert_eq!(sample.cpu.cores, 1);
        assert_eq!(sample.processes.len(), 1);
        assert_eq!(sample.not_understood, 2);
    }

    #[test]
    fn a_line_after_the_separator_is_never_read_as_a_cpu_line() {
        let text = format!("cpu 9 9 9 9\ncpu1 9 9 9 9\n{}", line(1, "a", 50));

        let sample = parse(&text).expect("one process");

        assert_eq!(sample.cpu.cores, 1);
        assert_eq!(sample.cpu.counters[..4], [1, 2, 3, 4].map(Some));
        assert_eq!(sample.not_understood, 2);
    }

    #[test]
    fn a_process_with_a_vsize_of_0_has_no_memory_of_its_own() {
        for (vsize, has_memory) in [("0", false), ("1", true), ("18446744073709551615", true)] {
            let numbers = format!("{}{vsize} 1", "7 ".repeat(19));

            let sample = parse(&format!("5 (a) S {numbers}\n")).expect("a valid line");

            assert_eq!(sample.processes[0].has_memory(), has_memory, "{vsize}");
        }
    }

    #[test]
    fn keeps_values_as_written() {
        let text =
            "3 (a) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1000 100 18446744073709551615\n";

        let sample = parse(text).expect("a valid line");

        let fields = sample.processes[0].fields();
        assert_eq!(fields[5], "-1");
        assert_eq!(fields[22], "18446744073709551615");
    }

    #[test]
    fn the_fields_reach_from_at_least_rss_to_exit_code() {
        // Fields after the name, number of filled fields
        for (count, filled) in [(22, 22), (50, 50), (58, 50)] {
            let sample = parse(&line(1, "a", count)).expect("a valid line");

            let fields = sample.processes[0].fields();
            let found = fields.iter().filter(|field| !field.is_empty()).count();
            assert_eq!(found, filled, "{count}");
        }
        assert!(parse(&line(1, "a", 21)).is_err());
    }

    #[test]
    fn rejects_text_that_is_no_process_sample() {
        let good = line(1, "a", 50);
        for (text, cause) in [
            (CPU.to_owned(), "a process line"),
            (format!("{CPU}nothing\n"), "a process line"),
            (
                format!("10.0 2.0\ncpu 1 2 3 4\ncpu0 1\n{good}"),
                "'=== processes'",
            ),
            (
                format!("10.0 2.0\ncpu0 1\n=== processes\n{good}"),
                "a 'cpu' line",
            ),
        ] {
            let error = ProcessSample::parse(&text).expect_err(&text).to_string();

            assert!(error.contains(cause), "{cause}: {error}");
            assert_eq!(error.lines().count(), 1, "{error}");
        }
    }
}
