//! A report as Markdown.

use super::health::Verdict;
use super::{Block, Part, Report, Text};

/// The content of `report.md`.
pub(in super::super) fn render(report: &Report) -> String {
    let mut blocks = vec![
        format!("# {}", text(&report.title, false)),
        text(&report.meta, false),
    ];
    let verdict = match report.verdict {
        Verdict::Healthy => "✔ Healthy",
        Verdict::NeedsAttention => "⚠ Needs attention",
        Verdict::Unhealthy => "✖ Unhealthy",
        Verdict::Unclear => "? Unclear",
    };
    blocks.push(format!("**{verdict}** — {}", text(&report.sentence, false)));
    let findings: Vec<String> = report
        .findings
        .iter()
        .zip(1..)
        .map(|(finding, number)| {
            format!(
                "{number}. **{}**  \n   {}",
                text(&finding.title, false),
                text(&finding.evidence, false)
            )
        })
        .collect();
    if !findings.is_empty() {
        blocks.push(findings.join("\n"));
    }
    if report.more_findings > 0 {
        blocks.push(format!("{} more: see Health.", report.more_findings));
    }
    blocks.extend(
        report
            .charts
            .iter()
            .map(|chart| format!("![{}]({})", text(&chart.title, false), chart.file)),
    );
    for (i, (heading, content)) in report.sections.iter().enumerate() {
        let level = if i == 0 { "##" } else { "###" };
        blocks.push(format!("{level} {}", text(heading, false)));
        blocks.extend(content.iter().map(block));
    }
    blocks.retain(|block| !block.is_empty());
    blocks.join("\n\n") + "\n"
}

fn block(block: &Block) -> String {
    match block {
        Block::Paragraph(line) => text(line, false),
        Block::List(items) => items
            .iter()
            .map(|item| format!("- {}", text(item, false)))
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Table { header, rows } => {
            let line = |cells: &[Text]| {
                let cells: Vec<String> = cells.iter().map(|cell| text(cell, true)).collect();
                format!("| {} |", cells.join(" | "))
            };
            let mut lines = vec![line(header), format!("|{}", "---|".repeat(header.len()))];
            lines.extend(rows.iter().map(|row| line(row)));
            lines.join("\n")
        }
    }
}

/// A line; what comes from the device stands in a code span, where nothing is markup.
fn text(text: &Text, in_table: bool) -> String {
    text.0
        .iter()
        .map(|part| match part {
            Part::Plain(words) => words.clone(),
            Part::Device(words) => code_span(words, in_table),
        })
        .collect()
}

fn code_span(words: &str, in_table: bool) -> String {
    let mut inner: String = words
        .chars()
        .map(|letter| match letter {
            // It would end the span.
            '`' => '\'',
            '\u{2028}' | '\u{2029}' => '_',
            letter if letter.is_control() => '_',
            letter => letter,
        })
        .collect();
    if inner.is_empty() {
        inner.push('-');
    }
    // A table splits its cells before it reads the spans.
    if in_table {
        inner = inner.replace('|', "\\|");
    }
    format!("`{inner}`")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_the_device_cannot_leave_its_code_span() {
        for (words, in_table, expected) in [
            ("a|b", true, "`a\\|b`"),
            ("a|b", false, "`a|b`"),
            ("a`b", false, "`a'b`"),
            ("a\nb\tc\u{2028}", false, "`a_b_c_`"),
            ("<img> [x](y) &", false, "`<img> [x](y) &`"),
            ("", true, "`-`"),
        ] {
            assert_eq!(code_span(words, in_table), expected, "{words:?}");
        }
    }
}
