//! What each program used: the processes of one name together. IDs differ between recordings, so
//! a comparison goes by names.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::courses::Course;
use super::memory::KB_PER_MB;
use super::processes::{CLOCK_TICKS, Process, ProcessRow};

/// The figures of a program; `None` where the recording does not give one.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct Program {
    /// CPU load between the first and the last process sample, in percent of one core.
    pub(super) cpu: Option<f64>,
    /// The mean resident memory over the process samples, in MB.
    pub(super) memory: Option<f64>,
}

/// The program of a process with this name. Of the kernel's workers the rest of the name is chance.
pub(super) fn name(process: &str) -> &str {
    if process.starts_with("kworker/") {
        "kworker"
    } else {
        process
    }
}

/// The figures of each program. `rows` are those of the process samples before a restart,
/// `courses` those of the same rows.
pub(super) fn programs(
    courses: &[Course],
    rows: &[ProcessRow],
    page_kb: Option<u64>,
) -> BTreeMap<String, Program> {
    let mut programs: BTreeMap<String, Program> = courses
        .iter()
        .map(|course| (name(&course.name).to_owned(), Program::default()))
        .collect();
    cpu(courses, rows, &mut programs);
    if let Some(page_kb) = page_kb {
        memory(courses, rows, page_kb, &mut programs);
    }
    programs
}

fn cpu(courses: &[Course], rows: &[ProcessRow], programs: &mut BTreeMap<String, Program>) {
    let Some((first, last)) = rows.first().zip(rows.last()) else {
        return;
    };
    // Also 0 with one process sample only.
    let seconds = last.uptime - first.uptime;
    if seconds <= 0.0 {
        return;
    }
    for course in courses {
        // What a new process used before the first sample that lists it was used in this time too.
        let ticks = if course.process.start as f64 / CLOCK_TICKS > first.uptime {
            Some(course.total_ticks())
        } else {
            course.ticks()
        };
        if let Some((ticks, program)) = ticks.zip(programs.get_mut(name(&course.name))) {
            let load = ticks as f64 / CLOCK_TICKS / seconds * 100.0;
            program.cpu = Some(program.cpu.unwrap_or(0.0) + load);
        }
    }
}

fn memory(
    courses: &[Course],
    rows: &[ProcessRow],
    page_kb: u64,
    programs: &mut BTreeMap<String, Program>,
) {
    let names: HashMap<Process, &str> = courses
        .iter()
        .map(|course| (course.process, name(&course.name)))
        .collect();
    let mut samples = 0_usize;
    // For each program the pages of all samples, and the samples left out.
    let mut sums: BTreeMap<&str, (f64, usize)> = BTreeMap::new();
    let mut readable: HashSet<&str> = HashSet::new();
    for sample in rows.chunk_by(|one, other| one.snapshot == other.snapshot) {
        samples += 1;
        let mut here: BTreeMap<&str, Option<u64>> = BTreeMap::new();
        for row in sample {
            let Some(&program) = names.get(&row.process) else {
                continue;
            };
            if row.rss.is_some() {
                readable.insert(program);
            }
            let sum = here.entry(program).or_insert(Some(0));
            *sum = sum
                .zip(row.rss)
                .map(|(sum, pages)| sum.saturating_add(pages));
        }
        for (program, pages) in here {
            let (sum, left_out) = sums.entry(program).or_default();
            match pages {
                Some(pages) => *sum += pages as f64,
                None => *left_out += 1,
            }
        }
    }
    for (program, (pages, left_out)) in sums {
        let counted = samples.saturating_sub(left_out);
        if let Some(found) = programs.get_mut(program)
            && readable.contains(program)
            && counted > 0
        {
            found.memory = Some(pages / counted as f64 * page_kb as f64 / KB_PER_MB);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::courses::courses;
    use super::super::processes::Snapshot;
    use super::*;

    fn row(uptime: f64, pid: u64, name: &str, ticks: u64, rss: Option<u64>) -> ProcessRow {
        ProcessRow {
            uptime,
            name: name.to_owned(),
            user: ticks,
            rss,
            ..ProcessRow::of(
                Snapshot::of(&uptime.to_string(), "a"),
                Process { pid, start: 1 },
            )
        }
    }

    #[test]
    fn the_processes_of_a_name_are_added_up() {
        // Pages of 1024 kB: one page of rss is 1 MB
        let rows = [
            row(100.0, 1, "kworker/0:1", 0, Some(2)),
            row(100.0, 2, "kworker/u8:3", 0, Some(4)),
            row(100.0, 3, "job", 0, Some(8)),
            row(200.0, 1, "kworker/0:1", 100, Some(2)),
            row(200.0, 2, "kworker/u8:3", 200, Some(4)),
            row(200.0, 3, "job", 0, None),
        ];
        let courses = courses(&rows, 100.0, Some(1024));

        let found = programs(&courses, &rows, Some(1024));

        let program = |cpu, memory| Program {
            cpu: Some(cpu),
            memory: Some(memory),
        };
        assert_eq!(found["kworker"], program(3.0, 6.0));
        // The sample without a readable rss is left out.
        assert_eq!(found["job"], program(0.0, 8.0));
    }

    #[test]
    fn with_one_process_sample_there_is_no_cpu_load() {
        let rows = [row(100.0, 1, "job", 5, Some(1))];

        let found = programs(&courses(&rows, 100.0, None), &rows, None);

        assert_eq!(found["job"], Program::default());
    }
}
