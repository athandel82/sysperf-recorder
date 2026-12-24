//! Writes an SVG picture: text, lines, bars and the steps of an axis. It knows nothing of
//! recordings.

use std::fmt::Write;

/// The size of every picture.
pub(super) const WIDTH: f64 = 720.0;
const HEIGHT: f64 = 320.0;

/// The space left free at the right and left edge.
pub(super) const MARGIN: f64 = 16.0;

/// The most characters of a name from the device.
const NAME_LENGTH: usize = 20;

pub(super) const INK: &str = "#191919";
pub(super) const MUTED: &str = "#666666";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}

/// How a text looks.
#[derive(Debug, Clone, Copy)]
pub(super) struct Style {
    pub(super) size: f64,
    pub(super) fill: &'static str,
    pub(super) anchor: Anchor,
    pub(super) bold: bool,
}

impl Style {
    pub(super) fn new(size: f64) -> Self {
        Self {
            size,
            fill: INK,
            anchor: Anchor::Start,
            bold: false,
        }
    }

    pub(super) fn muted(self) -> Self {
        Self {
            fill: MUTED,
            ..self
        }
    }

    pub(super) fn anchored(self, anchor: Anchor) -> Self {
        Self { anchor, ..self }
    }

    pub(super) fn bold(self, bold: bool) -> Self {
        Self { bold, ..self }
    }

    /// The same style, smaller where `text` would be wider than `width`.
    pub(super) fn within(self, text: &str, width: f64) -> Self {
        let needed = self.width(text);
        if needed <= width {
            return self;
        }
        Self {
            size: self.size * width / needed,
            ..self
        }
    }

    /// The width of `text`, estimated rather too wide: the font is that of the reader.
    pub(super) fn width(self, text: &str) -> f64 {
        let ems: f64 = text
            .chars()
            .map(|letter| match letter {
                'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | ' ' => 0.35,
                'm' | 'w' | 'M' | 'W' | '@' | '%' | '…' => 0.95,
                letter if letter.is_ascii_uppercase() => 0.72,
                letter if letter.is_ascii() => 0.6,
                _ => 1.0,
            })
            .sum();
        ems * self.size * if self.bold { 1.2 } else { 1.0 }
    }
}

/// A picture being drawn.
#[derive(Default)]
pub(super) struct Svg {
    body: String,
}

impl Svg {
    fn element(&mut self, element: std::fmt::Arguments) {
        // Writing into a `String` cannot fail.
        let _ = self.body.write_fmt(element);
        self.body.push('\n');
    }

    pub(super) fn text(&mut self, x: f64, y: f64, content: &str, style: Style) {
        let anchor = match style.anchor {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        };
        let weight = if style.bold {
            " font-weight=\"bold\""
        } else {
            ""
        };
        self.element(format_args!(
            "<text x=\"{x:.1}\" y=\"{y:.1}\" font-size=\"{:.1}\" fill=\"{}\" \
             text-anchor=\"{anchor}\"{weight}>{}</text>",
            style.size,
            style.fill,
            escape(content)
        ));
    }

    pub(super) fn line(&mut self, from: (f64, f64), to: (f64, f64), stroke: &str, width: f64) {
        self.element(format_args!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{stroke}\" \
             stroke-width=\"{width}\"/>",
            from.0, from.1, to.0, to.1
        ));
    }

    pub(super) fn dashed(&mut self, from: (f64, f64), to: (f64, f64)) {
        self.element(format_args!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{INK}\" \
             stroke-width=\"1.5\" stroke-dasharray=\"6 5\"/>",
            from.0, from.1, to.0, to.1
        ));
    }

    /// A line through `points`.
    pub(super) fn path(&mut self, points: &[(f64, f64)], stroke: &str, width: f64) {
        let data = path_data(points);
        self.element(format_args!(
            "<path d=\"{data}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{width}\" \
             stroke-linejoin=\"round\"/>"
        ));
    }

    /// The filled shape with the corners `points`.
    pub(super) fn area(&mut self, points: &[(f64, f64)], fill: &str) {
        let data = path_data(points);
        self.element(format_args!("<path d=\"{data} Z\" fill=\"{fill}\"/>"));
    }

    pub(super) fn rect(&mut self, x: f64, y: f64, width: f64, height: f64, fill: &str) {
        self.element(format_args!(
            "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{width:.1}\" height=\"{height:.1}\" \
             fill=\"{fill}\"/>"
        ));
    }

    /// A horizontal bar from `left` to `end` with a rounded end.
    pub(super) fn bar(&mut self, left: f64, end: f64, top: f64, height: f64, fill: &str) {
        let round = (end - left).clamp(0.0, 4.0);
        let bottom = top + height;
        self.element(format_args!(
            "<path d=\"M{left:.1},{top:.1} H{:.1} Q{end:.1},{top:.1} {end:.1},{:.1} V{:.1} \
             Q{end:.1},{bottom:.1} {:.1},{bottom:.1} H{left:.1} Z\" fill=\"{fill}\"/>",
            end - round,
            top + round,
            bottom - round,
            end - round
        ));
    }

    pub(super) fn dot(&mut self, x: f64, y: f64, fill: &str) {
        self.element(format_args!(
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"5\" fill=\"{fill}\" stroke=\"#ffffff\" \
             stroke-width=\"2\"/>"
        ));
    }

    /// The whole file, with `title` at the top.
    pub(super) fn finish(mut self, title: &str) -> String {
        let style = Style::new(18.0).bold(true);
        let drawn = std::mem::take(&mut self.body);
        self.text(
            MARGIN,
            28.0,
            title,
            style.within(title, WIDTH - 2.0 * MARGIN),
        );
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {WIDTH} {HEIGHT}\" \
             width=\"{WIDTH}\" height=\"{HEIGHT}\" font-family=\"system-ui, sans-serif\" \
             stroke=\"none\" role=\"img\">\n<title>{}</title>\n\
             <rect width=\"{WIDTH}\" height=\"{HEIGHT}\" fill=\"#ffffff\"/>\n{}{drawn}</svg>\n",
            escape(title),
            self.body
        )
    }
}

fn path_data(points: &[(f64, f64)]) -> String {
    let points: Vec<String> = points
        .iter()
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect();
    format!("M{}", points.join(" L"))
}

/// `text` as the content of an element; what XML does not allow, and line breaks, become `_`.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\u{fffe}' | '\u{ffff}' => escaped.push('_'),
            letter if letter.is_control() => escaped.push('_'),
            letter => escaped.push(letter),
        }
    }
    escaped
}

/// A name of at most [`NAME_LENGTH`] characters.
pub(super) fn cut_name(name: &str) -> String {
    if name.chars().count() <= NAME_LENGTH {
        return name.to_owned();
    }
    let kept: String = name.chars().take(NAME_LENGTH - 1).collect();
    format!("{kept}…")
}

/// The smallest step of 1, 2 or 5 times a power of ten that reaches `max` in at most 5 steps, so
/// that an axis has at most 6 labels.
pub(super) fn axis_step(max: f64) -> f64 {
    if !(max > 0.0 && max.is_finite()) {
        return 1.0;
    }
    let power = 10_f64.powf((max / 5.0).log10().floor());
    [1.0, 2.0, 5.0]
        .into_iter()
        .map(|factor| factor * power)
        .find(|step| max / step <= 5.0 + 1e-9)
        .unwrap_or(10.0 * power)
}

/// The values of the labels of an axis from 0 to `max`, each with its text.
pub(super) fn ticks(max: f64) -> Vec<(f64, String)> {
    let step = axis_step(max);
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    (0..=5)
        .map(|i| f64::from(i) * step)
        .take_while(|value| value - max <= step * 1e-9)
        .map(|value| (value, format!("{value:.decimals$}")))
        .collect()
}

/// Moves the positions, each at least `gap` from the next and between `low` and `high`, as little
/// as that needs; their order stays.
pub(super) fn apart(positions: &mut [f64], gap: f64, low: f64, high: f64) {
    let mut order: Vec<&mut f64> = positions.iter_mut().collect();
    order.sort_by(|one, other| one.total_cmp(other));
    let mut least = low;
    for position in &mut order {
        **position = position.max(least);
        least = **position + gap;
    }
    let mut most = high;
    for position in order.iter_mut().rev() {
        **position = position.min(most);
        most = **position - gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_axis_steps_by_1_2_or_5_times_a_power_of_ten() {
        for (max, step, labels) in [
            (100.0, 20.0, 6),
            (76.0, 20.0, 4),
            (600.0, 200.0, 4),
            (3840.0, 1000.0, 4),
            (0.3, 0.1, 4),
            (5.0, 1.0, 6),
            (5.1, 2.0, 3),
            (0.0, 1.0, 1),
        ] {
            assert_eq!(axis_step(max), step, "{max}");
            assert_eq!(ticks(max).len(), labels, "{max}");
        }
        assert_eq!(ticks(0.3)[3].1, "0.3");
    }

    #[test]
    fn text_cannot_leave_its_element() {
        assert_eq!(
            escape("<a b=\"c\" d='&'>\u{1}\n\u{ffff}é"),
            "&lt;a b=&quot;c&quot; d=&apos;&amp;&apos;&gt;___é"
        );
    }

    #[test]
    fn a_long_name_is_cut_to_20_characters() {
        assert_eq!(cut_name("abcdefghijklmnopqrst"), "abcdefghijklmnopqrst");
        assert_eq!(cut_name("abcdefghijklmnopqrstu"), "abcdefghijklmnopqrs…");
    }

    #[test]
    fn a_wide_text_gets_a_smaller_font() {
        let style = Style::new(18.0);
        let wide = "W".repeat(60);

        assert_eq!(style.within("short", 100.0).size, 18.0);
        assert!(style.within(&wide, 100.0).width(&wide) <= 100.0 + 1e-9);
    }

    #[test]
    fn positions_that_would_overlap_are_moved_apart() {
        for (from, to) in [
            ([50.0, 52.0], [50.0, 88.0]),
            ([52.0, 50.0], [88.0, 50.0]),
            ([199.0, 200.0], [162.0, 200.0]),
            ([20.0, 120.0], [20.0, 120.0]),
        ] {
            let mut positions = from;
            apart(&mut positions, 38.0, 10.0, 200.0);
            assert_eq!(positions, to, "{from:?}");
        }
    }
}
