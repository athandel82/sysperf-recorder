//! The outputs of `top` in `top.txt`: which one is the busiest, and what its CPU sample was.
//!
//! Only numbers leave this module: the column `COMMAND` holds command lines, which can hold
//! passwords.

use super::super::cpu::CpuRow;

/// A process of an output of `top`.
#[derive(Debug, PartialEq)]
pub(super) struct TopRow {
    pub(super) pid: u64,
    /// `%CPU`: of one core for procps, of all cores for BusyBox.
    pub(super) cpu: f64,
    /// `%MEM`, or `%VSZ` of BusyBox.
    pub(super) memory: Option<f64>,
}

/// What an output of `top` says, from its second list.
#[derive(Debug, PartialEq)]
pub(super) struct Output {
    /// The position among all outputs of the file, from 1.
    pub(super) number: usize,
    /// The `host_time` in the line before the output.
    pub(super) time: String,
    pub(super) busybox: bool,
    /// The heading of the memory column.
    pub(super) memory_column: Option<&'static str>,
    /// The idle share of the device line.
    pub(super) idle: Option<f64>,
    /// The processes in the order of `top`.
    pub(super) rows: Vec<TopRow>,
    /// The rows without a number as `PID` or `%CPU`.
    pub(super) skipped: usize,
}

/// Why `top.txt` shows nothing.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum Unusable {
    /// No text, also when the file cannot be read.
    Empty,
    /// BusyBox built without the CPU use of the processes.
    WithoutCpu,
    NotUnderstood,
}

/// The busiest output of `top`, and the row of `sysStat.csv` with its time.
#[derive(Debug, PartialEq)]
pub(super) struct Busiest {
    pub(super) output: Output,
    /// The number of outputs in the file.
    pub(super) outputs: usize,
    /// The index of the CPU sample `top` ran after.
    pub(super) sample: Option<usize>,
}

/// The output whose second list shows the lowest idle share, the first of equal ones; without
/// an idle share, the last output with a second list.
pub(super) fn busiest(text: &str, cpu: &[CpuRow]) -> Result<Busiest, Unusable> {
    if text.trim().is_empty() {
        return Err(Unusable::Empty);
    }
    let blocks = blocks(text);
    let outputs = blocks.len();
    let mut without_cpu = false;
    // Searched forward from the output before, so that a time of the next day is found there.
    let mut next = 0;
    let mut found: Vec<(Output, Option<usize>)> = Vec::new();
    for ((time, lines), number) in blocks.into_iter().zip(1..) {
        let sample = cpu
            .iter()
            .enumerate()
            .skip(next)
            .find_map(|(i, row)| (row.host_time == time).then_some(i));
        next = sample.map_or(next, |sample| sample + 1);
        match output(number, time, &lines) {
            Ok(Some(output)) => found.push((output, sample)),
            Ok(None) => {}
            Err(WithoutCpu) => without_cpu = true,
        }
    }
    // `min_by` takes the first of equal ones.
    let lowest = found
        .iter()
        .enumerate()
        .filter_map(|(i, (output, _))| Some((i, output.idle?)))
        .min_by(|one, other| one.1.total_cmp(&other.1))
        .map(|(i, _)| i);
    let chosen = lowest.or_else(|| found.len().checked_sub(1));
    let (output, sample) = chosen.and_then(|i| found.into_iter().nth(i)).ok_or({
        if without_cpu {
            Unusable::WithoutCpu
        } else {
            Unusable::NotUnderstood
        }
    })?;
    Ok(Busiest {
        output,
        outputs,
        sample,
    })
}

/// The time and the lines of each output.
fn blocks(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut blocks: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in text.lines() {
        if let Some(time) = line.strip_prefix("=== ").filter(|time| is_time(time)) {
            blocks.push((time, Vec::new()));
        } else if let Some((_, lines)) = blocks.last_mut() {
            lines.push(line);
        }
    }
    blocks
}

/// Whether `text` has the form `HH:MM:SS`.
fn is_time(text: &str) -> bool {
    text.len() == 8
        && text.bytes().enumerate().all(|(i, byte)| {
            if i == 2 || i == 5 {
                byte == b':'
            } else {
                byte.is_ascii_digit()
            }
        })
}

/// The error for a list of BusyBox that has no `%CPU`.
struct WithoutCpu;

fn is_heading(line: &str) -> bool {
    let has = |name| line.split_whitespace().any(|word| word == name);
    // A row of a process whose command line holds both words starts with its ID.
    has("PID") && has("COMMAND") && line.split_whitespace().all(|w| w.parse::<u64>().is_err())
}

/// What the second list of an output says; `None` without one that is understood.
fn output(number: usize, time: &str, lines: &[&str]) -> Result<Option<Output>, WithoutCpu> {
    let mut headings = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_heading(line));
    let Some(((first, _), (second, heading))) = headings.next().zip(headings.next()) else {
        return Ok(None);
    };
    let device = lines
        .get(first + 1..second)
        .unwrap_or_default()
        .iter()
        .rev()
        .map(|line| line.trim_start())
        .find(|line| {
            ["%Cpu(s)", "Cpu(s)", "CPU:"]
                .iter()
                .any(|start| line.starts_with(start))
        });
    let names: Vec<&str> = heading.split_whitespace().collect();
    let column = |name: &str| names.iter().position(|&found| found == name);
    // BusyBox can be built without the device line, but not print `%VSZ` as another `top`.
    let busybox = device.is_some_and(|line| line.starts_with("CPU:")) || column("%VSZ").is_some();
    let Some((pid, cpu)) = column("PID").zip(column("%CPU")) else {
        return if busybox { Err(WithoutCpu) } else { Ok(None) };
    };
    let (memory, memory_column) = match (column("%MEM"), column("%VSZ")) {
        (Some(at), _) => (Some(at), Some("%MEM")),
        (None, Some(at)) => (Some(at), Some("%VSZ")),
        (None, None) => (None, None),
    };
    let state = column("STAT");
    // `%MEM`, and `%CPU` of BusyBox, end at 100: more is a field of another column. `%CPU` of
    // procps is of one core, and `%VSZ` counts memory that is only reserved: both can exceed 100.
    let share = |text: Option<&&str>, limit: f64| {
        text.and_then(|text| number_of(text.trim_end_matches('%')))
            .filter(|&value| value <= limit)
    };
    let cpu_limit = if busybox { 100.0 } else { f64::MAX };
    let memory_limit = if memory_column == Some("%VSZ") {
        f64::MAX
    } else {
        100.0
    };
    let mut rows = Vec::new();
    let mut skipped = 0;
    for line in lines.iter().skip(second + 1) {
        let mut fields: Vec<&str> = line.split_whitespace().collect();
        if fields.is_empty() {
            break;
        }
        // BusyBox can print the state as two words, such as `S <`.
        if let Some(after) = state.map(|state| state + 1)
            && matches!(fields.get(after), Some(&("<" | "N")))
        {
            fields.remove(after);
        }
        if busybox {
            split_joined(&mut fields, column("VSZ"), vsz_length);
            split_joined(&mut fields, column("%VSZ"), share_length);
            split_joined(&mut fields, column("CPU"), core_length);
        }
        let id = fields.get(pid).and_then(|text| text.parse().ok());
        match id.zip(share(fields.get(cpu), cpu_limit)) {
            Some((pid, cpu)) => rows.push(TopRow {
                pid,
                cpu,
                memory: share(memory.and_then(|at| fields.get(at)), memory_limit),
            }),
            None => skipped += 1,
        }
    }
    Ok((!rows.is_empty()).then(|| Output {
        number,
        time: time.to_owned(),
        busybox,
        memory_column,
        idle: device.and_then(idle_share),
        rows,
        skipped,
    }))
}

/// Splits the field `at` in two where `length` says that the next one begins in it: BusyBox with
/// decimals prints no blank before a share of 100 or more.
fn split_joined(fields: &mut Vec<&str>, at: Option<usize>, length: fn(&str) -> Option<usize>) {
    let Some(at) = at else { return };
    let parts = fields
        .get(at)
        .and_then(|&text| text.split_at_checked(length(text)?));
    if let Some((one, next)) = parts.filter(|(one, next)| !one.is_empty() && !next.is_empty()) {
        fields.splice(at..=at, [one, next]);
    }
}

/// The length of `VSZ` in `37.8g121.2` or `99999121.2`: it ends with its unit, or has 5 digits.
fn vsz_length(text: &str) -> Option<usize> {
    let unit = text.find(|c: char| c.is_ascii_alphabetic());
    unit.map(|unit| unit + 1)
        .or_else(|| text.contains('.').then_some(5))
}

/// The length of `%VSZ` in `1.7100.0`, where a `%CPU` of 100.0 follows it: it has one decimal.
fn share_length(text: &str) -> Option<usize> {
    text.find('.').map(|point| point + 2)
}

/// The length of `CPU`, the number of a core, in `0100.0`, where a `%CPU` of 100.0 follows it.
fn core_length(text: &str) -> Option<usize> {
    text.strip_suffix("100.0").map(str::len)
}

/// A number of 0 or more, with a decimal point or a decimal comma.
fn number_of(text: &str) -> Option<f64> {
    text.replace(',', ".")
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite() && *value >= 0.0)
}

/// The number before `id` or `idle`: `84.0 id`, `83.0%id`, `ni,100.0 id`, `84,0 id`, `84% idle`.
fn idle_share(line: &str) -> Option<f64> {
    let words = line.match_indices("id").find(|(at, _)| {
        let rest = line.get(at + 2..).unwrap_or_default();
        let rest = rest.strip_prefix("le").unwrap_or(rest);
        !rest.starts_with(|next: char| next.is_alphanumeric())
    })?;
    let before = line.get(..words.0)?.trim_end_matches([' ', '%']);
    let start = before
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',')
        .len();
    // A comma before the number separates it from the one before.
    let number = before.get(start..)?.trim_start_matches([',', '.']);
    number_of(number).filter(|&share| share <= 100.0)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn row(pid: u64, cpu: f64, memory: f64) -> TopRow {
        TopRow {
            pid,
            cpu,
            memory: Some(memory),
        }
    }

    /// An output with a second list of one process and this device line.
    fn block(time: &str, device: &str) -> String {
        let list = "  PID USER  %CPU %MEM COMMAND\n    1 root   5.0  1.0 init\n";
        format!("=== {time}\n{device}\n{list}\n{device}\n{list}")
    }

    fn sample(host_time: &str) -> CpuRow {
        CpuRow::at(host_time)
    }

    #[test]
    fn the_idle_share_of_every_form_of_the_device_line() {
        for (line, expected) in [
            ("%Cpu(s): 12.0 us,  3.0 sy, 84.0 id,  1.0 wa", Some(84.0)),
            ("Cpu(s): 10.0%us,  5.0%sy, 83.0%id,  1.0%wa", Some(83.0)),
            ("%Cpu(s):  0.0 us,  0.0 ni,100.0 id,  0.0 wa", Some(100.0)),
            ("%Cpu(s):100.0 id", Some(100.0)),
            ("%Cpu(s): 12,0 us,  0,0 ni, 84,0 id,  1,0 wa", Some(84.0)),
            ("%Cpu(s):  0,0 ni,100,0 id", Some(100.0)),
            ("CPU:  12% usr   3% sys  84% idle   1% io", Some(84.0)),
            ("CPU:  12% usr   3% sys", None),
            ("%Cpu(s): id", None),
            ("%Cpu(s): 120 id", None),
        ] {
            assert_eq!(idle_share(line), expected, "{line}");
        }
    }

    #[test]
    fn the_first_of_the_busiest_outputs_or_else_the_last_output() {
        let idle = |share| format!("%Cpu(s): {share} id");
        let equal = block("10:00:00", &idle(90))
            + &block("10:00:04", &idle(20))
            + &block("10:00:08", &idle(20));
        let unknown = block("10:00:00", "") + &block("10:00:04", "") + "=== 10:00:08\n";
        for (text, number, outputs) in [(equal, 2, 3), (unknown, 2, 3)] {
            let found = busiest(&text, &[]).expect("an output");

            assert_eq!((found.output.number, found.outputs), (number, outputs));
        }
    }

    #[test]
    fn a_time_is_searched_after_the_row_of_the_output_before() {
        let cpu = ["23:59:59", "10:00:00", "10:00:04", "10:00:00"].map(sample);
        let text = block("10:00:00", "%Cpu(s): 90 id")
            + &block("11:11:11", "%Cpu(s): 90 id")
            + &block("10:00:00", "%Cpu(s): 10 id");

        let found = busiest(&text, &cpu).expect("an output");

        assert_eq!(found.sample, Some(3));
    }

    #[test]
    fn rows_without_a_number_are_counted_and_other_texts_are_not_understood() {
        let heading = "  PID  PPID USER STAT VSZ %VSZ CPU %CPU COMMAND\n";
        let rows = "    7     1 root S N 1.2m  10%   0   5% x\n    8     1 root S 1024   1%   0 x x\n    \
                    9     1 root S 1024   1%   0 500 x\n";
        let text = format!("=== 10:00:00\n{heading}{heading}{rows}");

        let found = busiest(&text, &[]).expect("an output").output;

        assert_eq!((found.rows, found.skipped), (vec![row(7, 5.0, 10.0)], 2));
        assert!(found.busybox);
        for (text, expected) in [
            (" \n", Unusable::Empty),
            ("nonsense", Unusable::NotUnderstood),
            (
                "=== 10:00:00\n  PID %CPU COMMAND\n 1 2 x\n",
                Unusable::NotUnderstood,
            ),
            (
                "=== 10:00:00\n PID %MEM COMMAND\n PID %MEM COMMAND\n 1 2 x\n",
                Unusable::NotUnderstood,
            ),
        ] {
            assert_eq!(busiest(text, &[]), Err(expected), "{text}");
        }
    }

    #[test]
    fn fields_that_busybox_joins_are_split() {
        let smp = "  PID  PPID USER     STAT   VSZ %VSZ CPU %CPU COMMAND\n";
        let single = "  PID  PPID USER     STAT   VSZ %VSZ %CPU COMMAND\n";
        for (heading, line, cpu, memory) in [
            (
                smp,
                " 1600  1144 node     S    37.8g121.1  13  7.0 42 x",
                7.0,
                121.1,
            ),
            (
                smp,
                "    7     1 root     S    99999121.1   0  7.0 42 x",
                7.0,
                121.1,
            ),
            (
                smp,
                "    7     1 root     S <   550m  1.7   0100.0 42 x",
                100.0,
                1.7,
            ),
            (
                smp,
                "    7     1 root     S     550m121.1  12100.0 42 x",
                100.0,
                121.1,
            ),
            (
                single,
                "    7     1 root     S     550m  1.7100.0 42 x",
                100.0,
                1.7,
            ),
            (
                single,
                "    7     1 root     S     550m1100.0  7.0 42 x",
                7.0,
                1100.0,
            ),
        ] {
            let text = format!("=== 10:00:00\n{heading}{heading}{line}\n");

            let rows = busiest(&text, &[]).expect("an output").output.rows;

            let found: Vec<_> = rows.iter().map(|row| (row.cpu, row.memory)).collect();
            assert_eq!(found, [(cpu, Some(memory))], "{line}");
        }
    }

    #[test]
    fn the_outputs_of_the_samples_are_understood() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
        let mut read = 0;
        for sample in std::fs::read_dir(samples).expect("the samples") {
            let sample = sample.expect("a sample").path();
            for name in ["top.txt", "top-busybox.txt"] {
                let Ok(top) = std::fs::read_to_string(sample.join(name)) else {
                    continue;
                };
                read += 1;

                let found = busiest(&format!("=== 10:00:00\n{top}"), &[]);

                let output = found.expect("an output").output;
                assert_eq!(output.busybox, name == "top-busybox.txt", "{sample:?}");
                assert_eq!(output.skipped, 0, "{sample:?} {name}");
                // The hand-written ones: the second list of two processes, the first at 40 or 20 %.
                if !sample.ends_with("linux-7.0-container") {
                    let (idle, cpu) = if output.busybox {
                        (75.0, 20.0)
                    } else {
                        (75.0, 40.0)
                    };
                    assert_eq!(output.idle, Some(idle), "{sample:?}");
                    assert_eq!(output.rows.len(), 2, "{sample:?}");
                    assert_eq!(
                        output.rows.first().map(|r| (r.pid, r.cpu)),
                        Some((420, cpu))
                    );
                } else {
                    assert_eq!(output.idle, Some(99.4), "{sample:?}");
                }
            }
        }
        assert!(read >= 11, "{read}");
    }
}
