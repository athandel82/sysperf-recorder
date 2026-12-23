//! Writes a table as text: columns aligned to the right, separated by spaces.

/// The lines of a table: the header, then the rows.
pub(super) fn render<const N: usize>(
    header: [&str; N],
    rows: impl IntoIterator<Item = [String; N]>,
) -> String {
    let lines: Vec<[String; N]> = std::iter::once(header.map(str::to_owned))
        .chain(rows)
        .collect();
    let mut widths = [0; N];
    for line in &lines {
        for (width, field) in widths.iter_mut().zip(line) {
            *width = field.chars().count().max(*width);
        }
    }
    lines
        .iter()
        .map(|line| {
            let fields: Vec<String> = line
                .iter()
                .zip(widths)
                .map(|(field, width)| format!("{field:>width$}"))
                .collect();
            format!("{}\n", fields.join("  "))
        })
        .collect()
}

/// A process name as one field: white space would shift the columns that follow.
pub(super) fn name(name: &str) -> String {
    if name.is_empty() {
        return "-".to_owned();
    }
    name.replace(char::is_whitespace, "_")
}

/// A number with two decimals; `NaN`, as the Python tool writes it, for a missing one.
pub(super) fn decimal(value: Option<f64>) -> String {
    value.map_or_else(|| "NaN".to_owned(), |value| format!("{value:.2}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_as_wide_as_their_widest_field() {
        let rows = [
            ["Test_Main".to_owned(), decimal(Some(1.005_1))],
            ["ü".to_owned(), decimal(None)],
        ];

        let text = render(["marker", "load.mean"], rows);

        assert_eq!(
            text,
            "   marker  load.mean\nTest_Main       1.01\n        ü        NaN\n"
        );
    }
}
