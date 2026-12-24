//! The comparison of two recordings as data: what got worse beyond limits, or why the two cannot
//! be compared.

use std::collections::{BTreeMap, BTreeSet};

use super::super::programs::{self, Program, programs};
use super::super::recording::Recording;
use super::health::{Figures, LEAK_FROM, LEAK_SAMPLES, Swap, is_below, reaches};
use super::startup::{self, Settling, Startup};
use super::{Block, Finding, LISTED_FINDINGS, Report, Text, meta, name};
use crate::configuration::{ComparisonLimits, Limits};

/// The share of the larger one by which the total memory of the same device can differ.
const SAME_MEMORY: f64 = 0.05;

/// The share of the length of the longer recording that the shorter one needs.
const SAME_LENGTH: f64 = 0.9;

/// The most rows of a program table, unless more programs got worse or were not compared.
const LISTED_ROWS: usize = 10;

/// What stands for a value that is missing.
const MISSING: &str = "–";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Judgement {
    Worse,
    Better,
    Same,
    NotCompared,
}

impl Judgement {
    fn label(self) -> &'static str {
        match self {
            Self::Worse => "⚠ worse",
            Self::Better => "✔ better",
            Self::Same => "✔ ok",
            Self::NotCompared => "– not compared",
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Outcome {
    GotWorse,
    NotComparable,
    Unclear,
    NothingGotWorse,
}

impl Outcome {
    fn label(self) -> &'static str {
        match self {
            Self::GotWorse => "⚠ Got worse",
            Self::NotComparable => "? Not comparable",
            Self::Unclear => "? Unclear",
            Self::NothingGotWorse => "✔ Nothing got worse",
        }
    }

    /// The words without the symbol.
    fn words(self) -> &'static str {
        match self {
            Self::GotWorse => "Got worse",
            Self::NotComparable => "Not comparable",
            Self::Unclear => "Unclear",
            Self::NothingGotWorse => "Nothing got worse",
        }
    }
}

/// Judges a change in the direction of worse: it counts from `limit` and from `relative` on, and
/// must be above 0 also when both are 0.
fn judge(rise: f64, limit: f64, relative: f64) -> Judgement {
    let size = rise.abs();
    if is_below(size, limit) || is_below(size, relative) || size <= 1e-6 {
        Judgement::Same
    } else if rise > 0.0 {
        Judgement::Worse
    } else {
        Judgement::Better
    }
}

/// One of the two recordings.
struct Side<'r> {
    recording: &'r Recording,
    /// The name of its result directory.
    directory: String,
    figures: Figures<'r>,
    programs: BTreeMap<String, Program>,
    /// The growth in MB of the judged processes of each program, and whether one of them has a
    /// suspected leak; `None` when leaks were not judged.
    leaks: Option<BTreeMap<String, (f64, bool)>>,
}

impl<'r> Side<'r> {
    fn of(recording: &'r Recording, directory: String, limits: &'r Limits) -> Self {
        let figures = Figures::of(recording, limits);
        let programs = programs(&figures.courses, figures.process_rows, figures.page_kb);
        let leaks = figures.leaks_judged.then(|| {
            let mut leaks: BTreeMap<String, (f64, bool)> = BTreeMap::new();
            for course in &figures.courses {
                if let Some(trend) = course.trend(LEAK_FROM, LEAK_SAMPLES) {
                    let program = programs::name(&course.name).to_owned();
                    leaks.entry(program).or_default().0 += trend.growth();
                }
            }
            for leak in &figures.leaks {
                let program = programs::name(&leak.name).to_owned();
                leaks.entry(program).or_default().1 = true;
            }
            leaks
        });
        Self {
            recording,
            directory,
            figures,
            programs,
            leaks,
        }
    }

    /// The growth of the used swap in MB.
    fn swap_growth(&self) -> Option<f64> {
        match self.figures.swap {
            Swap::None => Some(0.0),
            _ => self.figures.swap.growth(),
        }
    }
}

/// A row about a figure of the device.
struct DeviceFigure {
    /// The name in the table.
    name: &'static str,
    /// The name in a sentence; none for the leaks, which are counted as programs.
    short: Option<&'static str>,
    before: String,
    after: String,
    change: String,
    limit: String,
    judgement: Judgement,
    finding: Option<Finding>,
}

/// A change of +0.0 or -0.0 is written `+0.0`.
fn signed(value: f64) -> String {
    let text = format!("{value:+.1}");
    if text == "-0.0" {
        "+0.0".to_owned()
    } else {
        text
    }
}

/// A figure of the device that is compared as a number, where a recording gives one.
struct Measure {
    name: &'static str,
    short: &'static str,
    values: [Option<f64>; 2],
    unit: &'static str,
    change_unit: &'static str,
    limit: f64,
    /// Whether the figure gets worse when it falls.
    falls: bool,
}

impl Measure {
    fn figure(self, finding: impl FnOnce(f64, f64) -> (String, String)) -> DeviceFigure {
        let value = |value: Option<f64>| {
            value.map_or_else(
                || MISSING.to_owned(),
                |value| format!("{value:.1}{}", self.unit),
            )
        };
        let [before, after] = self.values;
        let both = before.zip(after);
        let judgement = both.map_or(Judgement::NotCompared, |(before, after)| {
            let rise = if self.falls {
                before - after
            } else {
                after - before
            };
            judge(rise, self.limit, 0.0)
        });
        DeviceFigure {
            name: self.name,
            short: Some(self.short),
            before: value(before),
            after: value(after),
            change: both.map_or_else(
                || MISSING.to_owned(),
                |(before, after)| format!("{}{}", signed(after - before), self.change_unit),
            ),
            limit: format!("{}{}", self.limit, self.change_unit),
            judgement,
            finding: both
                .filter(|_| judgement == Judgement::Worse)
                .map(|(before, after)| {
                    let (title, evidence) = finding(before, after);
                    Finding {
                        title: Text::plain(title),
                        evidence: Text::plain(evidence),
                    }
                }),
        }
    }
}

fn restart(before: &Side, after: &Side) -> DeviceFigure {
    // As in the report: a recording that did not end well may have missed a restart.
    let seen = |side: &Side| match (&side.figures.restart, &side.figures.failure) {
        (Some(_), _) => Some(true),
        (None, Some(_)) => None,
        (None, None) => Some(false),
    };
    let (before, after) = (seen(before), seen(after));
    let judgement = match (before, after) {
        (Some(false) | None, Some(true)) => Judgement::Worse,
        (Some(true), Some(false)) => Judgement::Better,
        (None, _) | (_, None) => Judgement::NotCompared,
        _ => Judgement::Same,
    };
    let value = |restarted| {
        match restarted {
            Some(true) => "yes",
            Some(false) => "no",
            None => MISSING,
        }
        .to_owned()
    };
    DeviceFigure {
        name: "Restart of the device",
        short: Some("restart"),
        before: value(before),
        after: value(after),
        change: MISSING.to_owned(),
        limit: MISSING.to_owned(),
        judgement,
        finding: (judgement == Judgement::Worse).then(|| Finding {
            title: Text::plain("The device restarted during the recording"),
            evidence: Text::plain(
                "None is seen before. Next: look for the cause in the log of the device.",
            ),
        }),
    }
}

/// The programs whose suspected leak got worse, each with its growth before and after: a new leak
/// that grows by at least the limit more than before, or one of both recordings that grows by more
/// than the limit more.
fn worse_leaks(before: &Side, after: &Side, limit: f64) -> Vec<(String, f64, f64)> {
    let (Some(before), Some(after)) = (&before.leaks, &after.leaks) else {
        return Vec::new();
    };
    let mut found: Vec<(String, f64, f64)> = after
        .iter()
        .filter(|(_, (_, leak))| *leak)
        .filter_map(|(program, &(growth, _))| {
            let (earlier, leaked) = before.get(program).copied().unwrap_or_default();
            let rise = growth - earlier;
            let worse = if leaked {
                // Exactly the limit is no change: a leak of both varies from run to run.
                !reaches(limit, rise)
            } else {
                judge(rise, limit, 0.0) == Judgement::Worse
            };
            worse.then(|| (program.clone(), earlier, growth))
        })
        .collect();
    // Stable: equal ones stay in the order of their names.
    found.sort_by(|one, other| (other.2 - other.1).total_cmp(&(one.2 - one.1)));
    found
}

fn leak_figure(before: &Side, after: &Side, limit: f64, worse: bool) -> DeviceFigure {
    let count = |side: &Side| {
        side.leaks
            .as_ref()
            .map(|leaks| leaks.values().filter(|(_, leak)| *leak).count())
    };
    let counts = count(before).zip(count(after));
    // A leak that is gone, with a growth lower by the limit.
    let gone = before
        .leaks
        .iter()
        .flatten()
        .any(|(program, &(growth, leak))| {
            let later = after.leaks.as_ref().and_then(|leaks| leaks.get(program));
            let (later, still) = later.copied().unwrap_or_default();
            leak && !still && judge(later - growth, limit, 0.0) == Judgement::Better
        });
    let judgement = match counts {
        None => Judgement::NotCompared,
        Some(_) if worse => Judgement::Worse,
        Some(_) if gone => Judgement::Better,
        Some(_) => Judgement::Same,
    };
    let value =
        |count: Option<usize>| count.map_or_else(|| MISSING.to_owned(), |count| count.to_string());
    DeviceFigure {
        name: "Suspected leaks",
        short: None,
        before: value(count(before)),
        after: value(count(after)),
        change: counts.map_or_else(
            || MISSING.to_owned(),
            |(before, after)| {
                let change = after as i64 - before as i64;
                format!("{change:+}")
            },
        ),
        limit: format!("{limit} MB more growth"),
        judgement,
        finding: None,
    }
}

/// Names every program whose suspected leak got worse: its finding can be among those not listed.
fn leak_names(leaks: &[(String, f64, f64)]) -> Option<Block> {
    let (first, rest) = leaks.split_first()?;
    let line = rest.iter().fold(
        Text::plain("Worse suspected leak: ").then_device(&first.0),
        |line, (program, ..)| line.then(", ").then_device(program),
    );
    Some(Block::Paragraph(line))
}

/// Judges two settling times by the ranges in which they can lie: a bound taken for a value would
/// give false results.
fn judge_settling(before: &Startup, after: &Startup, limit: f64) -> Judgement {
    let Some(((earliest, latest), (first, last))) = before.range.zip(after.range) else {
        return Judgement::NotCompared;
    };
    let exact = earliest >= latest && first >= last;
    let settled_before =
        [before, after].map(|side| matches!(side.settling, Some(Settling::Before(_))));
    if judge(first - latest, limit, 0.0) == Judgement::Worse {
        Judgement::Worse
    } else if judge(last - earliest, limit, 0.0) == Judgement::Better {
        Judgement::Better
    } else if exact || settled_before == [true, true] {
        Judgement::Same
    } else {
        Judgement::NotCompared
    }
}

/// The row about the settling time; `None` unless both recordings are startup recordings.
fn settling_figure(before: &Side, after: &Side, limit: f64) -> Option<DeviceFigure> {
    let [before, after] = [before, after].map(|side| side.figures.startup.as_ref());
    let (before, after) = (before?, after?);
    let judgement = judge_settling(before, after, limit);
    let value = |side: &Startup| side.range.map_or_else(|| MISSING.to_owned(), startup::cell);
    let both = before.range.zip(after.range);
    let exact = both.filter(|(before, after)| before.0 >= before.1 && after.0 >= after.1);
    let change = exact.map_or_else(
        || MISSING.to_owned(),
        |((before, _), (after, _))| format!("{} s", signed(after - before)),
    );
    let finding = both
        .filter(|_| judgement == Judgement::Worse)
        .map(|(before, after)| {
            let later = after.0 - before.1;
            let (least, span) = if exact.is_some() {
                ("", format!("{:.0} to {:.0} s", before.0, after.0))
            } else {
                (
                    "at least ",
                    format!("{} to {}", startup::cell(before), startup::cell(after)),
                )
            };
            Finding {
                title: Text::plain(format!("The load settles {least}{later:.0} s later")),
                evidence: Text::plain(format!(
                    "From {span} after the start. Next: compare the section Startup of both \
                     reports."
                )),
            }
        });
    Some(DeviceFigure {
        name: "Load settled after",
        short: Some("settling time"),
        before: value(before),
        after: value(after),
        change,
        limit: format!("{limit} s"),
        judgement,
        finding,
    })
}

/// The figures of the device, in the order of their findings.
fn device_figures(
    before: &Side,
    after: &Side,
    worse: &ComparisonLimits,
    leaking: bool,
) -> Vec<DeviceFigure> {
    let both = |value: fn(&Side) -> Option<f64>| [value(before), value(after)];
    let next = "Next: see which program grew.";
    let mut figures = vec![
        restart(before, after),
        Measure {
            name: "Lowest available memory",
            short: "available memory",
            values: both(|side| side.figures.memory.as_ref().map(|m| m.percent)),
            unit: " %",
            change_unit: " points",
            limit: worse.available_memory_points,
            falls: true,
        }
        .figure(|before, after| {
            (
                format!(
                    "Lowest available memory fell by {:.1} points",
                    before - after
                ),
                format!("From {before:.1} to {after:.1} % of the total. {next}"),
            )
        }),
        Measure {
            name: "Mean CPU load",
            short: "CPU load",
            values: both(|side| side.figures.cpu.as_ref().map(|cpu| cpu.mean)),
            unit: " %",
            change_unit: " points",
            limit: worse.cpu_load_points,
            falls: false,
        }
        .figure(|before, after| {
            (
                format!("Mean CPU load rose by {:.1} points", after - before),
                format!("From {before:.1} to {after:.1} % of all cores. {next}"),
            )
        }),
        Measure {
            name: "Disk wait",
            short: "disk wait",
            values: both(|side| side.figures.cpu.as_ref().map(|cpu| cpu.iowait)),
            unit: " %",
            change_unit: " points",
            limit: worse.disk_wait_points,
            falls: false,
        }
        .figure(|before, after| {
            (
                format!("Disk wait rose by {:.1} points", after - before),
                format!("From {before:.1} to {after:.1} % of all cores. {next}"),
            )
        }),
    ];
    figures.extend(settling_figure(before, after, worse.settling_seconds));
    figures.extend([
        Measure {
            name: "Swap growth",
            short: "swap growth",
            values: both(|side| side.swap_growth()),
            unit: " MB",
            change_unit: " MB",
            limit: worse.swap_growth_mb,
            falls: false,
        }
        .figure(|before, after| {
            (
                format!("Swap grew by {:.1} MB more", after - before),
                format!("By {after:.1} instead of {before:.1} MB. {next}"),
            )
        }),
        leak_figure(before, after, worse.leak_growth_mb, leaking),
    ]);
    figures
}

/// A kind of figure that each program has.
#[derive(Clone, Copy)]
enum Kind {
    Memory,
    Cpu,
}

impl Kind {
    fn value(self, program: &Program) -> Option<f64> {
        match self {
            Self::Memory => program.memory,
            Self::Cpu => program.cpu,
        }
    }

    fn known(self, side: &Side) -> bool {
        side.programs
            .values()
            .any(|program| self.value(program).is_some())
    }
}

/// A row of a program table.
struct ProgramRow {
    name: String,
    /// `None` where the recording does not hold the program or does not give its figure.
    before: Option<f64>,
    after: Option<f64>,
    change: Option<f64>,
    judgement: Judgement,
}

/// The rows of a program table, the worse ones first, then those not compared; `None` when the figure is not known in both
/// recordings.
fn program_rows(
    kind: Kind,
    before: &Side,
    after: &Side,
    worse: &ComparisonLimits,
) -> Option<Vec<ProgramRow>> {
    if !kind.known(before) || !kind.known(after) {
        return None;
    }
    let limit = match kind {
        Kind::Memory => worse.program_memory_mb,
        Kind::Cpu => worse.program_cpu_points,
    };
    let names: BTreeSet<&String> = before
        .programs
        .keys()
        .chain(after.programs.keys())
        .collect();
    let mut rows: Vec<ProgramRow> = names
        .into_iter()
        .filter_map(|name| {
            let held = |side: &Side| side.programs.get(name).map(|program| kind.value(program));
            let (earlier, later) = (held(before), held(after));
            // Without any value there is nothing to show.
            if earlier.flatten().is_none() && later.flatten().is_none() {
                return None;
            }
            // A program that a recording does not hold counts as 0 there.
            let counted = |value: Option<Option<f64>>| value.unwrap_or(Some(0.0));
            let both = counted(earlier).zip(counted(later));
            Some(ProgramRow {
                name: name.clone(),
                before: earlier.flatten(),
                after: later.flatten(),
                change: both.map(|(earlier, later)| later - earlier),
                judgement: both.map_or(Judgement::NotCompared, |(earlier, later)| {
                    let relative = earlier * worse.program_percent / 100.0;
                    judge(later - earlier, limit, relative)
                }),
            })
        })
        .collect();
    // Stable: equal ones stay in the order of their names.
    rows.sort_by(|one, other| {
        let size = |row: &ProgramRow| row.change.map_or(0.0, f64::abs);
        let rank = |row: &ProgramRow| match row.judgement {
            Judgement::Worse => 0,
            Judgement::NotCompared => 1,
            Judgement::Better | Judgement::Same => 2,
        };
        rank(one)
            .cmp(&rank(other))
            .then_with(|| size(other).total_cmp(&size(one)))
    });
    Some(rows)
}

fn program_finding(kind: Kind, row: &ProgramRow) -> Option<Finding> {
    let change = row.change.filter(|_| row.judgement == Judgement::Worse)?;
    let after = row.after?;
    let share = row
        .before
        .filter(|&before| before > 0.0)
        .map_or_else(String::new, |before| {
            format!(" (+{:.0} %)", change / before * 100.0)
        });
    let (title, unit, next) = match kind {
        Kind::Memory => (
            format!(" uses {change:.1} MB more memory"),
            "MB",
            "compare its heap in both reports",
        ),
        Kind::Cpu => (
            format!(" uses {change:.1} points more CPU"),
            "% of one core",
            "compare its load in both reports",
        ),
    };
    let evidence = match row.before {
        Some(before) => format!("From {before:.1} to {after:.1} {unit}{share}. Next: {next}."),
        None => format!("New program. {after:.1} {unit}."),
    };
    Some(Finding {
        title: Text::device(&row.name).then(title),
        evidence: Text::plain(evidence),
    })
}

fn program_section(kind: Kind, rows: Option<&[ProgramRow]>) -> Vec<Block> {
    let paragraph = |text: &str| Block::Paragraph(Text::plain(text));
    let Some(rows) = rows else {
        return vec![paragraph("Not compared: not known in both recordings.")];
    };
    if rows.is_empty() {
        return vec![paragraph("No program to list.")];
    }
    // A program that was not compared must not be missing without a word.
    let needed = rows
        .iter()
        .filter(|row| matches!(row.judgement, Judgement::Worse | Judgement::NotCompared))
        .count();
    let listed = rows.len().min(LISTED_ROWS.max(needed));
    let value = |value: Option<f64>| {
        value.map_or_else(|| MISSING.to_owned(), |value| format!("{value:.1}"))
    };
    let sentence = match kind {
        Kind::Memory => {
            "Mean resident memory (rss) over the process samples, in MB; the processes of one name \
             added up."
        }
        Kind::Cpu => {
            "CPU time between the first and the last process sample, in percent of one core; the \
             processes of one name added up."
        }
    };
    let mut blocks = vec![
        paragraph(sentence),
        Block::Table {
            header: ["Program", "Before", "After", "Change", "Result"]
                .map(Text::plain)
                .into(),
            rows: rows
                .iter()
                .take(listed)
                .map(|row| {
                    vec![
                        Text::device(&row.name),
                        Text::plain(value(row.before)),
                        Text::plain(value(row.after)),
                        Text::plain(row.change.map_or_else(|| MISSING.to_owned(), signed)),
                        Text::plain(row.judgement.label()),
                    ]
                })
                .collect(),
        },
    ];
    match rows.len() - listed {
        0 => {}
        1 => blocks.push(paragraph("1 more program is left out.")),
        more => blocks.push(paragraph(&format!("{more} more programs are left out."))),
    }
    blocks
}

/// Why the two recordings cannot be compared, one line each.
fn reasons(before: &Side, after: &Side, any_figure: bool) -> Vec<String> {
    let mut reasons = Vec::new();
    let one_only = |of: fn(&Side) -> bool| match (of(before), of(after)) {
        (true, false) => Some("before"),
        (false, true) => Some("after"),
        _ => None,
    };
    if let Some(which) = one_only(|side| side.figures.startup.is_some()) {
        reasons.push(format!(
            "only the recording {which} begins with the start of the device"
        ));
    }
    if let Some(which) = one_only(|side| side.recording.has_top) {
        reasons.push(format!(
            "only the recording {which} ran top, which itself uses CPU time"
        ));
    }
    if let Some(which) = one_only(|side| !side.recording.libraries.is_empty()) {
        reasons.push(format!(
            "only the recording {which} holds process memory, and reading it uses CPU time"
        ));
    }
    let cores = |side: &Side| side.figures.cpu.as_ref().and_then(|cpu| cpu.cores);
    if let Some((one, other)) = cores(before).zip(cores(after))
        && one != other
    {
        reasons.push(format!("different number of cores: {one} and {other}"));
    }
    let total = |side: &Side| side.figures.memory.as_ref().map(|m| m.total_mb);
    if let Some((one, other)) = total(before).zip(total(after))
        && (one - other).abs() > one.max(other) * SAME_MEMORY
    {
        reasons.push(format!(
            "different total memory: {one:.0} and {other:.0} MB"
        ));
    }
    if let Some((one, other)) = before.figures.duration.zip(after.figures.duration)
        && !reaches(one.min(other), one.max(other) * SAME_LENGTH)
    {
        reasons.push(format!("different length: {one:.0} and {other:.0} s"));
    }
    if !any_figure {
        reasons.push("no figure is known in both recordings".to_owned());
    }
    reasons
}

/// What the recordings themselves say about how far they can be trusted. The cause of a failure is
/// left out, as it can hold text of the device.
fn endings(sides: [&Side; 2]) -> Vec<String> {
    let mut sentences = Vec::new();
    for (which, side) in ["Before", "After"].into_iter().zip(sides) {
        match side.figures.other_failure() {
            Some(Some(_)) => sentences.push(format!("{which}: the recording failed.")),
            Some(None) => sentences.push(format!("{which}: the recording is incomplete.")),
            None => {}
        }
        if side.figures.restart.is_some() {
            sentences.push(format!(
                "{which}: the device restarted, only what came before it counts."
            ));
        }
    }
    sentences
}

/// The names of the figures that could not be compared; not the restart, as `endings` names the
/// failure that hides it.
fn not_compared(figures: &[DeviceFigure], memory: bool, cpu: bool) -> Vec<&'static str> {
    let unknown = |figure: &&DeviceFigure| {
        figure.judgement == Judgement::NotCompared && figure.short != Some("restart")
    };
    let mut names: Vec<&str> = figures
        .iter()
        .filter(unknown)
        .filter_map(|f| f.short)
        .collect();
    match (memory, cpu) {
        (false, false) => names.push("programs"),
        (false, true) => names.push("memory of programs"),
        (true, false) => names.push("CPU load of programs"),
        (true, true) => {}
    }
    if figures
        .iter()
        .filter(unknown)
        .any(|figure| figure.short.is_none())
    {
        names.push("suspected leaks");
    }
    names
}

fn limits_used(worse: &ComparisonLimits, startup: bool) -> Vec<Block> {
    let relative = worse.program_percent;
    let mut rows: Vec<(&str, String)> = vec![
        (
            "Lowest available memory",
            format!(
                "fell by at least {} points of the total",
                worse.available_memory_points
            ),
        ),
        (
            "Mean CPU load",
            format!("rose by at least {} points", worse.cpu_load_points),
        ),
        (
            "Disk wait",
            format!("rose by at least {} points", worse.disk_wait_points),
        ),
        (
            "Swap growth",
            format!("higher by at least {} MB", worse.swap_growth_mb),
        ),
        (
            "Suspected leaks",
            format!(
                "a new one whose growth is higher by at least {0} MB, or one of both by more than \
                 {0} MB",
                worse.leak_growth_mb
            ),
        ),
        (
            "Programs by CPU",
            format!(
                "rose by at least {} points of one core and by {relative} % of the earlier value",
                worse.program_cpu_points
            ),
        ),
        (
            "Programs by memory",
            format!(
                "rose by at least {} MB and by {relative} % of the earlier value",
                worse.program_memory_mb
            ),
        ),
    ];
    if startup {
        rows.insert(
            3,
            (
                "Load settled after",
                format!("later by at least {} s", worse.settling_seconds),
            ),
        );
    }
    let rows = rows
        .into_iter()
        .map(|(figure, limit)| vec![Text::plain(figure), Text::plain(limit)])
        .collect();
    let mut blocks = vec![Block::Table {
        header: ["Figure", "Worse when"].map(Text::plain).into(),
        rows,
    }];
    if *worse == ComparisonLimits::default() {
        blocks.push(Block::Paragraph(Text::plain(
            "Defaults, not yet checked on real devices; set your own under `comparison` in the \
             configuration file.",
        )));
    }
    blocks
}

fn how_to_read(all_compared: bool) -> Vec<Block> {
    let mut items = vec![
        "One recording each: a difference can be chance. Record both again before you call it a \
         regression.",
        "The CPU load is compared by its mean: a short peak does not show.",
    ];
    if !all_compared {
        items.push(
            "The report.md that summary writes for each recording says why a figure is missing.",
        );
    }
    vec![Block::List(items.into_iter().map(Text::plain).collect())]
}

/// The line about one recording below the title.
fn about(which: &str, side: &Side) -> Text {
    let mut line = Text::plain(format!("{which}: ")).then_device(&side.directory);
    let meta = meta(side.recording, &side.figures);
    if !meta.0.is_empty() {
        line = line.then(" · ");
        line.0.extend(meta.0);
    }
    line
}

/// The comparison of the recording before with the one after, each with the name of its directory,
/// and the note about its outcome, which holds no text of the device.
///
/// @satisfies: REQ-KPI-023 -- response "name in comparison.md each compared figure that got worse"
/// @satisfies: REQ-KPI-024 -- trigger "the recordings given for a comparison are not comparable",
///     response "name in comparison.md each reason" via `reasons`
pub(in super::super) fn build(
    recordings: [&Recording; 2],
    directories: [String; 2],
    limits: &Limits,
    worse: &ComparisonLimits,
) -> (Report, String) {
    let [before, after] = recordings;
    let [before_directory, after_directory] = directories;
    let before = Side::of(before, before_directory, limits);
    let after = Side::of(after, after_directory, limits);

    let leaks = worse_leaks(&before, &after, worse.leak_growth_mb);
    let figures = device_figures(&before, &after, worse, !leaks.is_empty());
    let memory = program_rows(Kind::Memory, &before, &after, worse);
    let cpu = program_rows(Kind::Cpu, &before, &after, worse);
    let any_figure = memory.is_some()
        || cpu.is_some()
        || figures
            .iter()
            .skip(1)
            .any(|figure| figure.judgement != Judgement::NotCompared);
    let reasons = reasons(&before, &after, any_figure);
    let comparable = reasons.is_empty();
    let restarted = before.figures.restart.is_none() && after.figures.restart.is_some();

    // Of recordings that are not comparable, only the restart is a compared figure.
    let listed = |figure: &&DeviceFigure| comparable || figure.short == Some("restart");
    let mut names: Vec<String> = figures
        .iter()
        .filter(listed)
        .filter(|figure| figure.judgement == Judgement::Worse)
        .filter_map(|figure| figure.short.map(str::to_owned))
        .collect();
    let mut grown: BTreeSet<&str> = leaks.iter().map(|(program, ..)| program.as_str()).collect();
    for rows in [&memory, &cpu].into_iter().flatten() {
        grown.extend(
            rows.iter()
                .filter(|row| row.judgement == Judgement::Worse)
                .map(|row| row.name.as_str()),
        );
    }
    if comparable {
        match grown.len() {
            0 => {}
            1 => names.push("1 program".to_owned()),
            count => names.push(format!("{count} programs")),
        }
    }

    let unclear = [&before, &after]
        .iter()
        .any(|side| side.figures.failure.is_some())
        || figures
            .iter()
            .filter(|figure| matches!(figure.short, Some("available memory" | "CPU load")))
            .any(|figure| figure.judgement == Judgement::NotCompared)
        || (memory.is_none() && cpu.is_none());
    let outcome = if restarted || (comparable && !names.is_empty()) {
        Outcome::GotWorse
    } else if !comparable {
        Outcome::NotComparable
    } else if unclear {
        Outcome::Unclear
    } else {
        Outcome::NothingGotWorse
    };

    let mut sentences = endings([&before, &after]);
    let found = names.join(", ");
    sentences.push(match (outcome, comparable) {
        (Outcome::GotWorse, true) => format!("Worse: {found}."),
        (Outcome::GotWorse, false) => {
            format!("Worse: {found}. Nothing else was compared, see the reasons below.")
        }
        (_, false) => "See the reasons below.".to_owned(),
        _ => "No compared figure got worse beyond its limit.".to_owned(),
    });
    let missing = not_compared(&figures, memory.is_some(), cpu.is_some());
    if comparable && !missing.is_empty() {
        sentences.push(format!("Not compared: {}.", missing.join(", ")));
    }
    let sentence = sentences.join(" ");
    let said = match outcome {
        Outcome::GotWorse => &found,
        Outcome::NotComparable => &reasons.join("; "),
        Outcome::Unclear | Outcome::NothingGotWorse => &sentence,
    };
    let note = format!("{}: {said}", outcome.words());

    let mut findings = Vec::new();
    let mut table = Vec::new();
    for figure in figures.into_iter().filter(|figure| listed(&figure)) {
        table.push(
            [
                figure.name.to_owned(),
                figure.before,
                figure.after,
                figure.change,
                figure.limit,
                figure.judgement.label().to_owned(),
            ]
            .map(Text::plain)
            .into(),
        );
        findings.extend(figure.finding);
    }
    let mut below = Vec::new();
    let mut sections = Vec::new();
    if comparable {
        findings.extend(leaks.iter().map(|(program, earlier, growth)| Finding {
            title: Text::device(program).then(" has a suspected leak"),
            evidence: Text::plain(format!(
                "It grew by {growth:.1} MB, before by {earlier:.1} MB. Next: see its course in \
                 report.md."
            )),
        }));
        for (kind, rows) in [(Kind::Memory, &memory), (Kind::Cpu, &cpu)] {
            findings.extend(
                rows.iter()
                    .flatten()
                    .filter_map(|row| program_finding(kind, row)),
            );
        }
        let mut details = vec![Block::Table {
            header: ["Figure", "Before", "After", "Change", "Limit", "Result"]
                .map(Text::plain)
                .into(),
            rows: table,
        }];
        details.extend(leak_names(&leaks));
        sections = [
            ("Details", details),
            (
                "Programs by memory",
                program_section(Kind::Memory, memory.as_deref()),
            ),
            (
                "Programs by CPU",
                program_section(Kind::Cpu, cpu.as_deref()),
            ),
            (
                "Limits used",
                limits_used(
                    worse,
                    before.figures.startup.is_some() && after.figures.startup.is_some(),
                ),
            ),
            ("How to read this", how_to_read(missing.is_empty())),
        ]
        .map(|(heading, blocks)| (Text::plain(heading), blocks))
        .into();
    } else {
        below = vec![
            Block::List(reasons.iter().map(Text::plain).collect()),
            Block::Paragraph(Text::plain(
                "Record the same scenario for the same time on the same device, then compare again.",
            )),
        ];
    }
    let more = findings.len().saturating_sub(LISTED_FINDINGS);
    findings.truncate(LISTED_FINDINGS);

    let report = Report {
        title: Text::plain("Comparison of ")
            .then_device(name(&before.recording.log))
            .then(" and ")
            .then_device(name(&after.recording.log)),
        meta: Block::List(vec![about("Before", &before), about("After", &after)]),
        verdict: outcome.label(),
        sentence: Text::plain(sentence),
        findings,
        more: (more > 0).then(|| Text::plain(format!("{more} more: see Details."))),
        below,
        charts: Vec::new(),
        sections,
    };
    (report, note)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_counts_from_its_limit_on() {
        use Judgement::{Better, Same, Worse};
        for (rise, limit, relative, expected) in [
            (5.0, 5.0, 0.0, Worse),
            (4.9, 5.0, 0.0, Same),
            (-5.0, 5.0, 0.0, Better),
            (0.0, 0.0, 0.0, Same),
            (0.1, 0.0, 0.0, Worse),
            // Large enough, but not for the earlier value.
            (20.0, 20.0, 40.0, Same),
            // A new program, and one that is gone: 20 % of 30.
            (30.0, 20.0, 0.0, Worse),
            (-30.0, 20.0, 6.0, Better),
        ] {
            assert_eq!(judge(rise, limit, relative), expected, "{rise} {limit}");
        }
        assert_eq!(signed(-0.04), "+0.0");
        assert_eq!(signed(-0.06), "-0.1");
    }
}
