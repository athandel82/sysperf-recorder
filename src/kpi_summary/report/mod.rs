//! The report of a recording as data: what it says, without how a file format lays it out.

mod charts;
pub(super) mod comparison;
mod details;
mod health;
pub(super) mod markdown;
mod startup;
mod svg;
mod top_output;

pub(super) use charts::Chart;

use super::recording::Recording;
use super::{Ending, ending, message};
use crate::configuration::Limits;
use health::Figures;

/// The names of the files of all charts.
pub(super) const CHART_FILES: [&str; 4] = [
    charts::CPU_LOAD,
    charts::MEMORY_AVAILABLE,
    charts::PROCESS_CPU,
    charts::PROCESS_MEMORY,
];

/// The most findings that are listed.
const LISTED_FINDINGS: usize = 5;

/// What a report is made from.
pub(super) struct Input<'r> {
    pub(super) recording: &'r Recording,
    pub(super) limits: &'r Limits,
    /// The content of `top.txt`, empty when it cannot be read; `None` without one.
    pub(super) top: Option<&'r str>,
    /// The names of the `KPI_StartupTop` files written.
    pub(super) startup_files: &'r [&'r str],
}

/// A part of a text.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Part {
    /// Words of this program.
    Plain(String),
    /// Text from the device or the user, which must not become markup.
    Device(String),
}

/// A line of the report.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Text(pub(super) Vec<Part>);

impl Text {
    pub(super) fn plain(text: impl Into<String>) -> Self {
        Self(vec![Part::Plain(text.into())])
    }

    pub(super) fn device(text: impl Into<String>) -> Self {
        Self(vec![Part::Device(text.into())])
    }

    pub(super) fn then(mut self, text: impl Into<String>) -> Self {
        self.0.push(Part::Plain(text.into()));
        self
    }

    pub(super) fn then_device(mut self, text: impl Into<String>) -> Self {
        self.0.push(Part::Device(text.into()));
        self
    }
}

/// A block below a heading.
pub(super) enum Block {
    Paragraph(Text),
    List(Vec<Text>),
    Table {
        header: Vec<Text>,
        rows: Vec<Vec<Text>>,
    },
}

/// Something to look at.
pub(super) struct Finding {
    pub(super) title: Text,
    pub(super) evidence: Text,
}

/// The report of a recording, or the comparison of two.
pub(super) struct Report {
    pub(super) title: Text,
    pub(super) meta: Block,
    /// The symbol and words of the verdict.
    pub(super) verdict: &'static str,
    pub(super) sentence: Text,
    pub(super) findings: Vec<Finding>,
    /// The line about the findings that are not listed.
    pub(super) more: Option<Text>,
    /// Blocks below the findings, without a heading.
    pub(super) below: Vec<Block>,
    pub(super) charts: Vec<Chart>,
    /// Each with its heading; the first is `Details`.
    pub(super) sections: Vec<(Text, Vec<Block>)>,
}

/// The report of a recording.
pub(super) fn build(input: &Input) -> Report {
    let figures = Figures::of(input.recording, input.limits);
    let verdict = health::verdict(&figures);
    let mut findings = health::findings(&figures);
    let more_findings = findings.len().saturating_sub(LISTED_FINDINGS);
    findings.truncate(LISTED_FINDINGS);
    let charts = charts::draw(&figures);
    let sections = details::sections(input, &figures, &charts);
    Report {
        title: Text::device(name(&input.recording.log)),
        meta: Block::Paragraph(meta(input.recording, &figures)),
        verdict: verdict.label(),
        sentence: health::sentence(&figures),
        findings,
        more: (more_findings > 0)
            .then(|| Text::plain(format!("{more_findings} more: see Health."))),
        below: Vec::new(),
        charts,
        sections,
    }
}

/// The recording name in `test.log`.
fn name(log: &str) -> &str {
    log.lines()
        .find_map(|line| message(line).strip_prefix("Recording: "))
        .unwrap_or_default()
}

/// The line about a recording below the title; what is unknown is left out.
fn meta(recording: &Recording, figures: &Figures) -> Text {
    let mut items = Vec::new();
    if let Some(baseline) = &recording.baseline {
        items.push(Text::plain("Baseline ").then_device(baseline));
    }
    // Date and time of the first line of the log.
    let mut fields = recording.log.split_whitespace();
    if let Some((date, time)) = fields.next().zip(fields.next()) {
        items.push(Text::plain("start ").then_device(format!("{date} {time}")));
    }
    if let Some(seconds) = figures.duration {
        items.push(Text::plain(format!("{seconds:.0} s")));
    }
    if let Some(cores) = figures.cpu.as_ref().and_then(|cpu| cpu.cores) {
        let unit = if cores == 1.0 { "core" } else { "cores" };
        items.push(Text::plain(format!("{cores:.0} {unit}")));
    }
    let mut meta = Text::default();
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            meta = meta.then(" · ");
        }
        meta.0.extend(item.0);
    }
    meta
}

/// A failure text, without what it quotes of the device or of `adb`: that can be a command line
/// with a password, and a report is passed on. `test.log` keeps the whole text.
fn cut(text: &str) -> String {
    // The text after each of these is quoted; the earliest one in the text counts.
    let quoting = ["command failed (", "cannot connect: ", ", found '"];
    let first = quoting
        .into_iter()
        .filter_map(|mark| {
            text.split_once(mark)
                .map(|(before, after)| (mark, before, after))
        })
        .min_by_key(|(_, before, _)| before.len());
    let Some((mark, before, after)) = first else {
        return text.to_owned();
    };
    let kept = match mark {
        // A status can hold brackets itself, so it ends at the first one before a colon.
        "command failed (" => match after.split_once("): ") {
            Some((status, _)) => format!("command failed ({status})"),
            None => "command failed".to_owned(),
        },
        "cannot connect: " => "cannot connect".to_owned(),
        _ => String::new(),
    };
    format!("{before}{kept}; see test.log")
}

/// How the recording ended, with the cause of a failure ready to show.
fn failure(log: &str) -> Option<Option<String>> {
    match ending(log) {
        Ending::Success => None,
        Ending::Failed(cause) => Some(Some(cut(cause))),
        Ending::Unknown => Some(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_text_ends_before_what_it_quotes() {
        for (text, expected) in [
            ("connection lost", "connection lost"),
            ("command failed", "command failed"),
            (
                "device: command failed (exit status: 1): adb -s x --password=secret",
                "device: command failed (exit status: 1); see test.log",
            ),
            (
                "not restarted: h: command failed (signal: 9 (SIGKILL)): secret): more",
                "not restarted: h: command failed (signal: 9 (SIGKILL)); see test.log",
            ),
            ("command failed (secret", "command failed; see test.log"),
            (
                "h: cannot connect: secret",
                "h: cannot connect; see test.log",
            ),
            (
                "expected a line, found 'cannot connect: secret'",
                "expected a line; see test.log",
            ),
            ("expected a line, found none", "expected a line, found none"),
        ] {
            assert_eq!(cut(text), expected, "{text}");
        }
    }
}
