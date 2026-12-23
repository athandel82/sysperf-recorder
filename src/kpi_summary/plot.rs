//! Draws the plots as PNG files, with a font of its own, so that they look alike on every host.

use std::error::Error;

use plotters::coord::Shift;
use plotters::prelude::*;

use super::SummaryError;
use super::cpu::COUNTERS;
use super::timeline::{CpuPoint, MemoryPoint};

/// Roboto 2.138 under the Apache License 2.0; later versions have another licence.
static FONT: &[u8] = include_bytes!("../../assets/Roboto-Regular.ttf");

/// The name under which the drawing library knows the font.
const FONT_NAME: &str = "plot";

const WIDTH: u32 = 1200;
const CPU_HEIGHT: u32 = 800;
const MEMORY_HEIGHT: u32 = 1000;

/// Room right of the axes, so that the legend hides no data.
const LEGEND_WIDTH: u32 = 230;

const INK: RGBColor = RGBColor(0x19, 0x19, 0x19);
const GRID: RGBColor = RGBColor(0xe4, 0xe4, 0xe4);
/// The colour of a total.
const LIMIT: RGBColor = RGBColor(0x66, 0x66, 0x66);
const BLUE: RGBColor = RGBColor(0x25, 0x7d, 0xe0);
const ORANGE: RGBColor = RGBColor(0xf4, 0x72, 0x30);
const AQUA: RGBColor = RGBColor(0x00, 0xb8, 0x94);

/// The parts of the CPU load from the bottom up, in the order of [`Shares::busy`]. Neighbours
/// differ for colour-blind readers too.
///
/// [`Shares::busy`]: super::cpu::Shares::busy
const PARTS: [(&str, RGBColor); COUNTERS] = [
    ("System", BLUE),
    ("User", ORANGE),
    ("Nice", AQUA),
    ("SoftIRQ", RGBColor(0xf2, 0xa6, 0x00)),
    ("IRQ", RGBColor(0xee, 0x7f, 0xac)),
    ("IOWait", RGBColor(0x00, 0x8a, 0x17)),
    ("Steal", RGBColor(0x6a, 0x4c, 0xe2)),
];

type Drawn = Result<(), Box<dyn Error>>;

/// A line of a plot: name, colour, and time and value of each sample.
type Line = (&'static str, RGBColor, Vec<(f64, f64)>);

/// The CPU load as a stack of its parts; each interval is as wide as the time it covers.
///
/// @satisfies: REQ-KPI-012 -- response "draw … the CPU shares over the time of the plotted CPU
///     samples"
pub(super) fn cpu(name: &'static str, points: &[CpuPoint]) -> Result<Vec<u8>, SummaryError> {
    image(name, CPU_HEIGHT, |area| {
        let mut chart = ChartBuilder::on(area)
            .caption("CPU load", (FONT_NAME, 32, &INK))
            .margin(20)
            .margin_right(LEGEND_WIDTH)
            .x_label_area_size(60)
            .y_label_area_size(80)
            .build_cartesian_2d(0.0..end(points.last().map(|point| point.time)), 0.0..100.0)?;
        mesh(&mut chart, "Percent of all cores")?;
        for (part, (_, color)) in PARTS.into_iter().enumerate() {
            let bars = points
                .iter()
                .zip(points.iter().skip(1))
                .filter_map(|(from, to)| {
                    let shares = to.shares.as_ref()?;
                    let below: f64 = shares.busy.iter().take(part).sum();
                    let height = shares.busy.get(part)?;
                    Some(Rectangle::new(
                        [(from.time, below), (to.time, (below + height).min(100.0))],
                        color.filled(),
                    ))
                });
            chart.draw_series(bars)?;
        }
        legend(area, PARTS)
    })
}

/// The memory above and the swap below.
///
/// @satisfies: REQ-KPI-014 -- response "draw … the used memory, the really used memory and the used
///     swap over the time of the plotted memory samples"
pub(super) fn memory(name: &'static str, points: &[MemoryPoint]) -> Result<Vec<u8>, SummaryError> {
    let line = |value: fn(&MemoryPoint) -> Option<f64>| -> Vec<(f64, f64)> {
        let samples = points.iter();
        samples
            .filter_map(|point| Some((point.time, value(point)?)))
            .collect()
    };
    let last = end(points.last().map(|point| point.time));
    let memory = [
        ("Total", LIMIT, line(|point| Some(point.total))),
        (
            "Used, caches included",
            BLUE,
            line(|point| Some(point.used)),
        ),
        ("Really used", ORANGE, line(|point| Some(point.really_used))),
    ];
    let swap = [
        (
            "Total",
            LIMIT,
            line(|point| point.swap.map(|(total, _)| total)),
        ),
        (
            "Used",
            BLUE,
            line(|point| point.swap.map(|(total, free)| total - free)),
        ),
    ];
    image(name, MEMORY_HEIGHT, |area| {
        let (upper, lower) = area.split_vertically(MEMORY_HEIGHT * 3 / 5);
        lines(&upper, "Memory", last, memory)?;
        let has_swap = points
            .iter()
            .any(|point| point.swap.is_some_and(|(total, _)| total > 0.0));
        let title = if has_swap {
            "Swap"
        } else {
            "Swap: none reported"
        };
        lines(&lower, title, last, swap)
    })
}

/// One set of axes with lines, a single sample as a dot.
fn lines<const N: usize>(
    area: &DrawingArea<BitMapBackend, Shift>,
    title: &str,
    last: f64,
    lines: [Line; N],
) -> Drawn {
    let values = lines.iter().flat_map(|(_, _, samples)| samples);
    let top = values.map(|(_, value)| *value).fold(1.0, f64::max) * 1.05;
    let mut chart = ChartBuilder::on(area)
        .caption(title, (FONT_NAME, 32, &INK))
        .margin(20)
        .margin_right(LEGEND_WIDTH)
        .x_label_area_size(60)
        .y_label_area_size(100)
        .build_cartesian_2d(0.0..last, 0.0..top)?;
    mesh(&mut chart, "MB")?;
    let names = lines.each_ref().map(|(label, color, _)| (*label, *color));
    for (_, color, samples) in lines {
        if let [only] = samples.as_slice() {
            chart.draw_series([Circle::new(*only, 3, color.filled())])?;
        }
        // Each pair on its own: the library draws a long thick line as one shape, whose corners
        // land far from the samples when several share a pixel column.
        let pairs = samples.iter().zip(samples.iter().skip(1));
        chart.draw_series(
            pairs.map(|(from, to)| PathElement::new([*from, *to], color.stroke_width(2))),
        )?;
    }
    legend(area, names)
}

/// The end of the time axis: at least one second, as an axis needs a length.
fn end(last: Option<f64>) -> f64 {
    last.unwrap_or_default().max(1.0)
}

type Chart<'a, 'b> = ChartContext<
    'a,
    BitMapBackend<'b>,
    Cartesian2d<plotters::coord::types::RangedCoordf64, plotters::coord::types::RangedCoordf64>,
>;

fn mesh(chart: &mut Chart, unit: &str) -> Drawn {
    chart
        .configure_mesh()
        .x_desc("Seconds since the first sample")
        .y_desc(unit)
        .label_style((FONT_NAME, 18, &INK))
        .axis_desc_style((FONT_NAME, 20, &INK))
        .bold_line_style(GRID)
        .light_line_style(WHITE)
        .x_label_formatter(&tick)
        .y_label_formatter(&tick)
        .draw()?;
    Ok(())
}

/// A number of an axis, without the rounding error of the steps.
fn tick(value: &f64) -> String {
    ((value * 100.0).round() / 100.0).to_string()
}

/// The names of the colours, right of the axes.
fn legend<const N: usize>(
    area: &DrawingArea<BitMapBackend, Shift>,
    names: [(&str, RGBColor); N],
) -> Drawn {
    let left = (WIDTH - LEGEND_WIDTH) as i32 + 16;
    let style = (FONT_NAME, 18).into_font().color(&INK);
    for ((name, color), top) in names.into_iter().zip((60..).step_by(26)) {
        area.draw(&Rectangle::new(
            [(left, top), (left + 14, top + 14)],
            color.filled(),
        ))?;
        area.draw(&Text::new(name, (left + 22, top), style.clone()))?;
    }
    Ok(())
}

/// Draws with `draw` on a white picture and returns it as the content of a PNG file.
fn image(
    name: &'static str,
    height: u32,
    draw: impl FnOnce(&DrawingArea<BitMapBackend, Shift>) -> Drawn,
) -> Result<Vec<u8>, SummaryError> {
    // An unreadable font makes every text an error below.
    let _ = plotters::style::register_font(FONT_NAME, FontStyle::Normal, FONT);
    let drawn = || -> Result<Vec<u8>, Box<dyn Error>> {
        let mut pixels = vec![0; (WIDTH * height * 3) as usize];
        {
            let area = BitMapBackend::with_buffer(&mut pixels, (WIDTH, height)).into_drawing_area();
            area.fill(&WHITE)?;
            draw(&area)?;
            area.present()?;
        }
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, WIDTH, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
        Ok(file)
    };
    drawn().map_err(|error| SummaryError::Plot {
        name,
        cause: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_numbers_carry_no_rounding_error_of_the_steps() {
        assert_eq!(tick(&0.0), "0");
        assert_eq!(tick(&(0.1 + 0.2)), "0.3");
        assert_eq!(tick(&1500.0), "1500");
    }
}
