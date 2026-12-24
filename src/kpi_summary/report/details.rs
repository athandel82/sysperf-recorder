//! The tables and lists below the findings.

use std::collections::BTreeSet;

use super::super::STARTUP_WINDOWS;
use super::super::courses::{Course, Trend};
use super::super::cpu::intervals;
use super::super::processes::{CLOCK_TICKS, Process, ProcessRow};
use super::super::startup::processes_in;
use super::charts::{Chart, PROCESS_CPU, PROCESS_MEMORY};
use super::health::{Check, Figures, Swap};
use super::startup;
use super::top_output::{self, Busiest, Unusable};
use super::{Block, Input, Text, cut};
use crate::configuration::Limits;

/// The most rows of a process table; the memory table adds the largest to them.
const LISTED_ROWS: usize = 20;

/// The most processes that are listed for their peak memory.
const LARGEST_ROWS: usize = 10;

/// The most warnings and errors of the log that are listed.
const LISTED_LOG_LINES: usize = 5;

/// The most processes of the output of `top` that are listed.
const LISTED_TOP_ROWS: usize = 10;

/// What stands for a value that is missing.
const MISSING: &str = "–";

/// The sections below the findings, each with its heading; `Details` comes first.
pub(super) fn sections(
    input: &Input,
    figures: &Figures,
    charts: &[Chart],
) -> Vec<(Text, Vec<Block>)> {
    let mut sections = vec![("Details", vec![key_figures(figures)])];
    let top = input
        .top
        .map(|text| top_output::busiest(text, figures.cpu_rows));
    let unusable = top.as_ref().and_then(|top| top.as_ref().err().copied());
    let missing = missing(figures, charts, unusable);
    if !missing.is_empty() {
        sections.push(("Not in this report", vec![Block::List(missing)]));
    }
    sections.push(("Health", vec![health(figures)]));
    if let Some(startup) = &figures.startup {
        let limit = figures.limits.settled_load_percent;
        let mut blocks = startup::section(startup, figures.start, figures.process_rows, limit);
        blocks.extend(startup_files(input.startup_files));
        sections.push(("Startup", blocks));
    }
    sections.push(("Processes by CPU", processes_by_cpu(figures)));
    sections.push(("Processes by memory", processes_by_memory(figures)));
    if let Some(Ok(top)) = &top {
        sections.push(("top", top_section(figures, top)));
    }
    sections.push(("Limits used", limits_used(figures.limits)));
    sections.push(("About the recording", about(input, figures)));
    sections
        .into_iter()
        .map(|(heading, blocks)| (Text::plain(heading), blocks))
        .collect()
}

/// The line that names the `KPI_StartupTop` files.
fn startup_files(names: &[&str]) -> Option<Block> {
    let names: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    (!names.is_empty()).then(|| {
        Block::Paragraph(Text::plain(format!(
            "The processes that used the most CPU time while the device started: {}.",
            names.join(", ")
        )))
    })
}

fn table<const N: usize>(header: [&str; N], rows: Vec<Vec<Text>>) -> Block {
    Block::Table {
        header: header.map(Text::plain).into(),
        rows,
    }
}

fn row<const N: usize>(fields: [String; N]) -> Vec<Text> {
    fields.map(Text::plain).into()
}

fn key_figures(figures: &Figures) -> Block {
    let load = figures.cpu.as_ref().map_or_else(
        || MISSING.to_owned(),
        |cpu| format!("{:.1} % (highest {:.1} %)", cpu.mean, cpu.highest.0),
    );
    let memory = figures.memory.as_ref().map_or_else(
        || MISSING.to_owned(),
        |m| {
            format!(
                "{:.1} MB ({:.1} % of {:.1} MB)",
                m.mb, m.percent, m.total_mb
            )
        },
    );
    let disk = figures.cpu.as_ref().map_or_else(
        || MISSING.to_owned(),
        |cpu| {
            format!(
                "{:.1} % (limit {} %)",
                cpu.iowait, figures.limits.disk_wait_percent
            )
        },
    );
    let leaks = if figures.leaks_judged {
        format!("{} (processes)", figures.leaks.len())
    } else {
        MISSING.to_owned()
    };
    table(
        [
            "Mean CPU load",
            "Lowest available memory",
            "Disk wait",
            "Suspected leaks",
        ],
        vec![row([load, memory, disk, leaks])],
    )
}

/// The report parts without the samples they need, each with the reason: the list under "Not in
/// this report" in report.md.
///
/// @satisfies: REQ-KPI-020 -- trigger "a recording lacks the samples for a report part", response
///     "name in report.md the missing report part and the reason"
fn missing(figures: &Figures, charts: &[Chart], top: Option<Unusable>) -> Vec<Text> {
    let drawn = |file| charts.iter().any(|chart| chart.file == file);
    let mut missing = Vec::new();
    let mut add = |part: &str, reason: &str| missing.push(Text::plain(format!("{part}: {reason}")));
    if figures.cpu.is_none() {
        add(
            "CPU load and its chart, disk wait",
            "`sysStat.csv` holds no sample, or only one, or its counters did not grow",
        );
    }
    if figures.memory.is_none() {
        add(
            "available memory and its chart, swap",
            "`sysMem.csv` holds no sample",
        );
    }
    if matches!(figures.swap, Swap::Unknown) {
        add("swap", "the kernel gives no swap values");
    }
    if figures.courses.is_empty() {
        add(
            "process load and its chart, process memory and its chart, suspected leaks",
            "`sysProc.csv` holds no sample",
        );
    } else {
        let readable = figures
            .courses
            .iter()
            .flat_map(|course| &course.samples)
            .any(|sample| sample.rss.is_some());
        let memory = figures.page_kb.is_some() && readable;
        if figures.process_samples == 1 {
            let part = if memory {
                "process loads and their chart, memory growth and the chart of the process memory"
            } else {
                "process loads and their chart, memory growth"
            };
            add(part, "only one process sample");
        } else {
            if !drawn(PROCESS_CPU) {
                add("chart of the process load", "no process used CPU time");
            }
            if memory && !drawn(PROCESS_MEMORY) {
                add(
                    "chart of the process memory",
                    "no process has two samples with a readable `rss`",
                );
            }
        }
        if figures.page_kb.is_none() {
            add(
                "process memory and its chart, suspected leaks",
                "the page size is not known, because the recording holds no process memory (left \
                 out with `--no-memory`, not readable, or not reached)",
            );
        } else if !readable {
            add(
                "process memory and its chart, suspected leaks",
                "`sysProc.csv` holds no readable `rss`",
            );
        } else if !figures.leaks_judged {
            add(
                "suspected leaks",
                "fewer than 10 process samples after the first 120 s of uptime",
            );
        }
        if figures.memory_snapshots == 1 {
            add(
                "change of memory with swap and heap",
                "only one snapshot with process memory",
            );
        }
    }
    if figures.restart.is_some() {
        add(
            "what came after a restart",
            "the device restarted during the recording",
        );
    }
    if let Some(startup) = &figures.startup {
        if startup.settling.is_none() {
            add(
                "settling time",
                "`sysStat.csv` holds no sample, or only one, or its counters did not grow",
            );
        }
        let [_, (_, window)] = STARTUP_WINDOWS;
        if processes_in(figures.process_rows, window).is_none() {
            add(
                "processes of the startup",
                &format!("no process sample in the first {window} s of uptime"),
            );
        }
    }
    if let Some(unusable) = top {
        let reason = match unusable {
            Unusable::Empty => "`top.txt` is empty or cannot be read",
            Unusable::WithoutCpu => {
                "the `top` of the device prints no `%CPU` (BusyBox built without it)"
            }
            Unusable::NotUnderstood => {
                "no output of `top.txt` was understood; the file holds what the device printed"
            }
        };
        add("output of `top`", reason);
    }
    missing
}

/// `count` processes, in words.
fn processes(count: usize) -> String {
    let noun = if count == 1 { "process" } else { "processes" };
    format!("{count} {noun}")
}

/// The row of `Health` about a restart, which has no limit to set.
fn restart_row(figures: &Figures) -> Vec<Text> {
    // A recording that did not end well may have missed a restart.
    let (figure, result) = if figures.restart.is_some() {
        ("restarted", "⚠ restarted")
    } else if figures.failure.is_some() {
        (MISSING, "– not checked")
    } else {
        ("none", "✔ ok")
    };
    row(["Restart", figure, "none allowed", result].map(str::to_owned))
}

fn health(figures: &Figures) -> Block {
    let limits = figures.limits;
    let checks = figures.checks().into_iter().map(|(check, exceeded)| {
        let figure = match check {
            Check::CpuLoad => figures.cpu.as_ref().map(|cpu| {
                format!(
                    "{:.0} s at or above {} %",
                    cpu.high_seconds, limits.cpu_load_percent
                )
            }),
            Check::Memory => figures
                .memory
                .as_ref()
                .map(|m| format!("lowest available {:.1} %", m.percent)),
            Check::Swap => match figures.swap {
                Swap::None => Some("no swap".to_owned()),
                _ => figures.swap.growth().map(|mb| format!("{mb:+.1} MB")),
            },
            Check::DiskWait => figures
                .cpu
                .as_ref()
                .map(|cpu| format!("mean {:.1} %", cpu.iowait)),
            Check::Leak => figures.leaks_judged.then(|| processes(figures.leaks.len())),
        };
        let limit = match check {
            Check::CpuLoad => format!("at least {} s", limits.cpu_load_seconds),
            Check::Memory => format!(
                "below {} % (Unhealthy below {} %)",
                limits.memory_available_percent, limits.memory_critical_percent
            ),
            Check::Swap => format!("at least {} MB", limits.swap_growth_mb),
            Check::DiskWait => format!("at least {} %", limits.disk_wait_percent),
            Check::Leak => format!(
                "rises in at least {} % of the steps, {} MB and {} MB/min",
                limits.leak_rising_steps_percent,
                limits.leak_growth_mb,
                limits.leak_growth_mb_per_minute
            ),
        };
        let result = match exceeded {
            Some(true) => "⚠ exceeded",
            Some(false) => "✔ ok",
            None => "– not checked",
        };
        row([
            check.name().to_owned(),
            figure.unwrap_or_else(|| MISSING.to_owned()),
            limit,
            result.to_owned(),
        ])
    });
    let rows = std::iter::once(restart_row(figures))
        .chain(checks)
        .collect();
    table(["Check", "Figure", "Limit", "Result"], rows)
}

/// A process table with its sentence, and the number of processes that `rows` leaves out.
fn process_table<const N: usize>(
    sentence: &str,
    header: [&str; N],
    rows: Vec<Vec<Text>>,
    left_out: usize,
) -> Vec<Block> {
    if rows.is_empty() {
        return vec![Block::Paragraph(Text::plain("No process to list."))];
    }
    let mut blocks = vec![Block::Paragraph(Text::plain(sentence)), table(header, rows)];
    if left_out > 0 {
        let text = if left_out == 1 {
            "1 more process is left out.".to_owned()
        } else {
            format!("{left_out} more processes are left out.")
        };
        blocks.push(Block::Paragraph(Text::plain(text)));
    }
    blocks
}

/// The program and the ID of a process, then `fields`.
fn process_row<const N: usize>(course: &Course, fields: [String; N]) -> Vec<Text> {
    let mut cells = vec![
        Text::device(&course.name),
        Text::plain(course.process.pid.to_string()),
    ];
    cells.extend(fields.map(Text::plain));
    cells
}

fn processes_by_cpu(figures: &Figures) -> Vec<Block> {
    let mut loads: Vec<(f64, &Course)> = figures
        .courses
        .iter()
        .filter_map(|course| Some((course.mean()?, course)))
        .collect();
    // Stable: equal ones stay in the order of their IDs.
    loads.sort_by(|one, other| other.0.total_cmp(&one.0));
    let left_out = loads.len().saturating_sub(LISTED_ROWS);
    loads.truncate(LISTED_ROWS);
    let rows = loads
        .into_iter()
        .map(|(mean, course)| {
            let peak = course.peak();
            process_row(
                course,
                [
                    format!("{mean:.1}"),
                    peak.map_or_else(|| MISSING.to_owned(), |(load, _)| format!("{load:.1}")),
                    peak.map_or_else(|| MISSING.to_owned(), |(_, time)| format!("{time:.0} s")),
                ],
            )
        })
        .collect();
    process_table(
        "Mean over the recording; peak is the highest value between two process samples.",
        [
            "Program",
            "PID",
            "Mean, % of one core",
            "Peak, % of one core",
            "Peak at",
        ],
        rows,
        left_out,
    )
}

/// @satisfies: REQ-KPI-019 -- response "list in report.md the 20 processes with the highest memory
///     growth" via the sort and the rows kept
/// @satisfies: REQ-KPI-027 -- response "list in report.md the 10 processes with the highest peak
///     memory, each with its peak memory and the time of it" via `Course::peak_rss`
fn processes_by_memory(figures: &Figures) -> Vec<Block> {
    // Without those that never had memory, such as kernel threads.
    let mut listed: Vec<(Option<Trend>, (f64, f64), &Course)> = figures
        .courses
        .iter()
        .filter_map(|course| {
            let peak = course.peak_rss().filter(|peak| peak.0 > 0.0)?;
            Some((course.trend(0.0, 2), peak, course))
        })
        .collect();
    // Stable sorts: equal ones stay in the order of their IDs.
    listed.sort_by(|one, other| other.1.0.total_cmp(&one.1.0));
    let largest: BTreeSet<Process> = listed
        .iter()
        .take(LARGEST_ROWS)
        .map(|(_, _, course)| course.process)
        .collect();
    // By growth, then by peak as sorted above; those without a growth come last.
    let growth = |trend: &Option<Trend>| trend.map_or(f64::NEG_INFINITY, |trend| trend.growth());
    listed.sort_by(|one, other| growth(&other.0).total_cmp(&growth(&one.0)));
    let candidates = listed.len();
    let change = |value: Option<&f64>| {
        value.map_or_else(|| MISSING.to_owned(), |value| format!("{value:+.1}"))
    };
    let rows: Vec<Vec<Text>> = listed
        .into_iter()
        .enumerate()
        .filter(|(i, (trend, _, course))| {
            (trend.is_some() && *i < LISTED_ROWS) || largest.contains(&course.process)
        })
        .map(|(_, (trend, (peak, time), course))| {
            let of_trend = |value: fn(&Trend) -> String| {
                trend.as_ref().map_or_else(|| MISSING.to_owned(), value)
            };
            process_row(
                course,
                [
                    of_trend(|trend| format!("{:.1}", trend.start)),
                    of_trend(|trend| format!("{:.1}", trend.end)),
                    of_trend(|trend| format!("{:+.1}", trend.growth())),
                    format!("{peak:.1}"),
                    format!("{time:.0} s"),
                    of_trend(|trend| format!("{:.1}", trend.per_minute)),
                    change(figures.with_swap.get(&course.process)),
                    change(figures.heap.get(&course.process)),
                ],
            )
        })
        .collect();
    let left_out = candidates.saturating_sub(rows.len());
    process_table(
        "The processes that grew most and the 10 largest. Start, end, growth, peak: rss in the \
         process samples. With swap and heap: the memory maps at the start and the end.",
        [
            "Program",
            "PID",
            "Start MB",
            "End MB",
            "Growth MB",
            "Peak MB",
            "Peak at",
            "MB per minute",
            "With swap MB",
            "Of it heap MB",
        ],
        rows,
        left_out,
    )
}

/// The process samples at or before `uptime` and the next one after it.
fn samples_around(rows: &[ProcessRow], uptime: f64) -> (&[ProcessRow], Option<&[ProcessRow]>) {
    let mut before: &[ProcessRow] = &[];
    for sample in rows.chunk_by(|one, other| one.snapshot == other.snapshot) {
        if sample.first().is_some_and(|row| row.uptime > uptime) {
            return (before, Some(sample));
        }
        before = sample;
    }
    (before, None)
}

/// The load of a process between two process samples, in percent of one core.
fn load_between(before: &ProcessRow, after: &[ProcessRow]) -> Option<f64> {
    let after = after.iter().find(|row| row.process == before.process)?;
    let seconds = after.uptime - before.uptime;
    let ticks = (after.user.saturating_add(after.system))
        .checked_sub(before.user.saturating_add(before.system))?;
    (seconds > 0.0).then(|| ticks as f64 / CLOCK_TICKS / seconds * 100.0)
}

/// A share in percent, or what stands for a missing one.
fn percent(value: Option<f64>) -> String {
    value.map_or_else(|| MISSING.to_owned(), |value| format!("{value:.1}"))
}

/// The busiest output of `top` beside the loads of the recording.
///
/// @satisfies: REQ-KPI-022 -- trigger "a recording holds an output of top", response "list in
///     report.md the program names of the first 10 processes in the busiest output of top"
fn top_section(figures: &Figures, top: &Busiest) -> Vec<Block> {
    let output = &top.output;
    let uptime = top
        .sample
        .and_then(|i| figures.cpu_rows.get(i))
        .map(|row| row.uptime);
    let (before, after) = uptime.map_or((&[][..], None), |uptime| {
        samples_around(figures.process_rows, uptime)
    });
    // The load of BusyBox is a share of all cores, so that of the recording is made one too.
    let divisor = if output.busybox {
        figures.cpu.as_ref().and_then(|cpu| cpu.cores)
    } else {
        Some(1.0)
    };
    let rows = output
        .rows
        .iter()
        .take(LISTED_TOP_ROWS)
        .map(|found| {
            let process = before.iter().find(|row| row.process.pid == found.pid);
            let load = process
                .zip(after)
                .and_then(|(process, after)| load_between(process, after))
                .zip(divisor)
                .map(|(load, divisor)| load / divisor);
            vec![
                process.map_or_else(
                    || Text::plain(MISSING),
                    |process| Text::device(&process.name),
                ),
                Text::plain(found.pid.to_string()),
                Text::plain(format!("{:.1}", found.cpu)),
                Text::plain(percent(found.memory)),
                Text::plain(percent(load)),
            ]
        })
        .collect();
    let unit = if output.busybox {
        "all cores"
    } else {
        "one core"
    };
    let counters = top.sample.and_then(|i| {
        // The row after the one `top` ran after.
        Some(intervals(figures.cpu_rows).get(i + 1)?.shares()?.load)
    });
    let load = |value: Option<f64>| {
        value.map_or_else(|| MISSING.to_owned(), |value| format!("{value:.1} %"))
    };
    let which = if output.idle.is_some() {
        "the busiest one"
    } else {
        "the last one, because `top` gives no load of the device"
    };
    let shown = format!(
        "Output {} of {}, of {}, {which}. Load of the device: by `top` {}, by the \
         counters {}.",
        output.number,
        top.outputs,
        output.time,
        load(output.idle.map(|idle| 100.0 - idle)),
        load(counters),
    );
    let memory = output.memory_column.unwrap_or("%MEM");
    let header = [
        "Program".to_owned(),
        "PID".to_owned(),
        format!("CPU by `top`, % of {unit}"),
        format!("Memory by `top`, {memory}"),
        format!("CPU by the recording, % of {unit}"),
    ];
    let mut difference = format!(
        "`top` measures for 3 seconds, starting after a CPU sample, while the recording takes about \
         4 seconds for the device and up to about 20 seconds for the processes, so short bursts \
         differ. `%CPU` of this `top` is a share of {unit}. The first list of each output is not \
         used, and command lines are left out. {MISSING} as program: the process sample before \
         this output does not list the process."
    );
    if output.skipped > 0 {
        difference.push_str(&format!(
            " Rows without a number as PID or `%CPU`, left out: {}.",
            output.skipped
        ));
    }
    vec![
        Block::Paragraph(Text::plain(shown)),
        Block::Table {
            header: header.map(Text::plain).into(),
            rows,
        },
        Block::Paragraph(Text::plain(difference)),
    ]
}

fn limits_used(limits: &Limits) -> Vec<Block> {
    let rows = [
        (
            Check::CpuLoad,
            format!(
                "intervals at or above {} % of all cores add up to at least {} s",
                limits.cpu_load_percent, limits.cpu_load_seconds
            ),
        ),
        (
            Check::Memory,
            format!(
                "available memory below {} % of the total at any sample; Unhealthy below {} %",
                limits.memory_available_percent, limits.memory_critical_percent
            ),
        ),
        (
            Check::Swap,
            format!(
                "used swap at the end at least {} MB above the start",
                limits.swap_growth_mb
            ),
        ),
        (
            Check::DiskWait,
            format!(
                "mean iowait at least {} % of all cores",
                limits.disk_wait_percent
            ),
        ),
        (
            Check::Leak,
            format!(
                "rss rises in at least {} % of the steps between process samples, by at least {} \
                 MB in all and at least {} MB per minute",
                limits.leak_rising_steps_percent,
                limits.leak_growth_mb,
                limits.leak_growth_mb_per_minute
            ),
        ),
    ]
    .map(|(check, limit)| row([check.name().to_owned(), limit]));
    let mut blocks = vec![table(["Finding", "Limit"], rows.into())];
    if *limits == Limits::default() {
        blocks.push(Block::Paragraph(Text::plain(
            "Defaults, not yet checked on real devices; set your own under `limits` in the \
             configuration file.",
        )));
    }
    blocks
}

fn about(input: &Input, figures: &Figures) -> Vec<Block> {
    let samples: std::collections::HashSet<_> = input
        .recording
        .processes
        .iter()
        .map(|row| &row.snapshot)
        .collect();
    let mut items = vec![
        Text::plain(format!("{} CPU samples", input.recording.cpu.len())),
        Text::plain(format!("{} memory samples", input.recording.memory.len())),
        Text::plain(format!("{} process samples", samples.len())),
        Text::plain(figures.page_kb.map_or_else(
            || "page size not known".to_owned(),
            |page| format!("page size {page} kB, taken from the memory maps"),
        )),
    ];
    let unreadable = input
        .recording
        .processes
        .iter()
        .filter(|r| r.rss.is_none())
        .count();
    if unreadable > 0 {
        items.push(Text::plain(format!(
            "{unreadable} rows of sysProc.csv without a readable rss"
        )));
    }
    if input.recording.baseline.is_none() {
        items.push(Text::plain(
            "no baseline: testinfo.yaml is missing or not readable",
        ));
    }
    // Date and time come before the level.
    let notable: Vec<&str> = input
        .recording
        .log
        .lines()
        .filter(|line| matches!(line.split_whitespace().nth(2), Some("WARNING" | "ERROR")))
        .collect();
    items.push(Text::plain(format!(
        "{} WARNING and ERROR lines in test.log",
        notable.len()
    )));
    let mut blocks = vec![Block::List(items)];
    if !notable.is_empty() {
        let lines = notable
            .iter()
            .take(LISTED_LOG_LINES)
            .map(|line| Text::device(cut(line)))
            .collect();
        blocks.push(Block::List(lines));
    }
    blocks
}
