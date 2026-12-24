//! The tables and lists below the findings.

use super::super::courses::{Course, Trend};
use super::charts::{Chart, PROCESS_CPU, PROCESS_MEMORY};
use super::health::{Check, Figures, Swap};
use super::{Block, Input, Text, cut};
use crate::configuration::Limits;

/// The most rows of a process table.
const LISTED_ROWS: usize = 20;

/// The most warnings and errors of the log that are listed.
const LISTED_LOG_LINES: usize = 5;

/// What stands for a value that is missing.
const MISSING: &str = "–";

/// The sections below the findings, each with its heading; `Details` comes first.
pub(super) fn sections(
    input: &Input,
    figures: &Figures,
    charts: &[Chart],
) -> Vec<(Text, Vec<Block>)> {
    let mut sections = vec![("Details", vec![key_figures(figures)])];
    let missing = missing(figures, charts);
    if !missing.is_empty() {
        sections.push(("Not in this report", vec![Block::List(missing)]));
    }
    sections.push(("Health", vec![health(figures)]));
    sections.push(("Processes by CPU", processes_by_cpu(figures)));
    sections.push(("Processes by memory", processes_by_memory(figures)));
    if !input.startup_files.is_empty() {
        let text = format!(
            "The processes that used the most CPU time while the device started: {}.",
            input
                .startup_files
                .iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        sections.push(("Startup", vec![Block::Paragraph(Text::plain(text))]));
    }
    sections.push(("Limits used", limits_used(figures.limits)));
    sections.push(("About the recording", about(input, figures)));
    sections
        .into_iter()
        .map(|(heading, blocks)| (Text::plain(heading), blocks))
        .collect()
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
fn missing(figures: &Figures, charts: &[Chart]) -> Vec<Text> {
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
    if figures.restarted {
        add(
            "what came after a restart",
            "the device restarted during the recording",
        );
    }
    missing
}

/// `count` processes, in words.
fn processes(count: usize) -> String {
    let noun = if count == 1 { "process" } else { "processes" };
    format!("{count} {noun}")
}

fn health(figures: &Figures) -> Block {
    let limits = figures.limits;
    let rows = figures
        .checks()
        .into_iter()
        .map(|(check, exceeded)| {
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
        })
        .collect();
    table(["Check", "Figure", "Limit", "Result"], rows)
}

/// A process table with its sentence, cut to [`LISTED_ROWS`].
fn process_table<const N: usize>(
    sentence: &str,
    header: [&str; N],
    mut rows: Vec<Vec<Text>>,
) -> Vec<Block> {
    if rows.is_empty() {
        return vec![Block::Paragraph(Text::plain("No process to list."))];
    }
    let left_out = rows.len().saturating_sub(LISTED_ROWS);
    rows.truncate(LISTED_ROWS);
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
    )
}

/// @satisfies: REQ-KPI-019 -- response "list in report.md the 20 processes with the highest memory
///     growth" via the sort and `process_table`
fn processes_by_memory(figures: &Figures) -> Vec<Block> {
    let mut grown: Vec<(Trend, &Course)> = figures
        .courses
        .iter()
        .filter_map(|course| Some((course.trend(0.0, 2)?, course)))
        .collect();
    // Stable: equal ones stay in the order of their IDs.
    grown.sort_by(|one, other| other.0.growth().total_cmp(&one.0.growth()));
    let change = |value: Option<&f64>| {
        value.map_or_else(|| MISSING.to_owned(), |value| format!("{value:+.1}"))
    };
    let rows = grown
        .into_iter()
        .map(|(trend, course)| {
            process_row(
                course,
                [
                    format!("{:.1}", trend.start),
                    format!("{:.1}", trend.end),
                    format!("{:+.1}", trend.growth()),
                    format!("{:.1}", trend.per_minute),
                    change(figures.with_swap.get(&course.process)),
                    change(figures.heap.get(&course.process)),
                ],
            )
        })
        .collect();
    process_table(
        "Start, end, growth: rss. With swap and heap: the memory maps at the start and the end.",
        [
            "Program",
            "PID",
            "Start MB",
            "End MB",
            "Growth MB",
            "MB per minute",
            "With swap MB",
            "Of it heap MB",
        ],
        rows,
    )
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
    let samples: std::collections::HashSet<_> =
        input.processes.iter().map(|row| &row.snapshot).collect();
    let mut items = vec![
        Text::plain(format!("{} CPU samples", input.cpu.len())),
        Text::plain(format!("{} memory samples", input.memory.len())),
        Text::plain(format!("{} process samples", samples.len())),
        Text::plain(figures.page_kb.map_or_else(
            || "page size not known".to_owned(),
            |page| format!("page size {page} kB, taken from the memory maps"),
        )),
    ];
    let unreadable = input.processes.iter().filter(|r| r.rss.is_none()).count();
    if unreadable > 0 {
        items.push(Text::plain(format!(
            "{unreadable} rows of sysProc.csv without a readable rss"
        )));
    }
    if input.baseline.is_none() {
        items.push(Text::plain(
            "no baseline: testinfo.yaml is missing or not readable",
        ));
    }
    // Date and time come before the level.
    let notable: Vec<&str> = input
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
