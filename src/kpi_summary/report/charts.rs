//! The charts of the report: which there are, their titles and what they mark.

use super::super::courses::Course;
use super::super::processes::Process;
use super::Text;
use super::health::{Figures, is_below, reaches};
use super::svg::{
    Anchor, INK, MARGIN, MUTED, Style, Svg, WIDTH, apart, axis_step, cut_name, ticks,
};

pub(super) const CPU_LOAD: &str = "report-cpu-load.svg";
pub(super) const MEMORY_AVAILABLE: &str = "report-memory-available.svg";
pub(super) const PROCESS_CPU: &str = "report-process-cpu.svg";
pub(super) const PROCESS_MEMORY: &str = "report-process-memory.svg";

/// The most bars of the process load.
const BARS: usize = 10;

/// The most lines of the process memory, besides the coloured ones.
const LINES: usize = 20;

/// The most points of a line over time: more samples are drawn as groups of neighbours, so that a
/// day fits into a small file.
const POINTS: usize = 600;

/// The edges of the area of a chart over time.
const LEFT: f64 = 64.0;
const RIGHT: f64 = WIDTH - 24.0;
const TOP: f64 = 72.0;
const BOTTOM: f64 = 276.0;

const BLUE: &str = "#2a78d6";
const ORANGE: &str = "#eb6834";
const GREY: &str = "#c2c2c2";
const CRITICAL: &str = "#dc3c3d";
const GRID: &str = "#e7e7e7";
const FILL: &str = "#dbe9f9";
const CRITICAL_FILL: &str = "#f4b4b4";

/// A chart of the report.
pub(in super::super) struct Chart {
    pub(in super::super) file: &'static str,
    /// Also the text that stands for the picture.
    pub(super) title: Text,
    /// The content of the file.
    pub(in super::super) svg: String,
}

/// The charts for which the recording holds the samples.
///
/// @satisfies: REQ-KPI-021 -- response "draw each report chart for which a recording holds the
///     samples"
pub(super) fn draw(figures: &Figures) -> Vec<Chart> {
    let busy = busiest(figures);
    [
        cpu_load(figures),
        memory_available(figures),
        process_cpu(&busy),
        process_memory(figures, &busy),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A title as it stands in the picture, with names cut.
fn chart(file: &'static str, title: Text, svg: Svg) -> Chart {
    let shown: String = title
        .0
        .iter()
        .map(|part| match part {
            super::Part::Plain(words) => words.clone(),
            super::Part::Device(name) => cut_name(name),
        })
        .collect();
    Chart {
        file,
        svg: svg.finish(&shown),
        title,
    }
}

/// `items` in at most [`POINTS`] groups of neighbours, all of one size or one apart.
fn groups<T>(items: &[T]) -> impl Iterator<Item = &[T]> {
    let count = items.len().min(POINTS);
    (0..count)
        .filter_map(move |i| items.get(i * items.len() / count..(i + 1) * items.len() / count))
}

/// The scales of a chart over the time of the recording.
struct Plane {
    right: f64,
    seconds: f64,
    top_value: f64,
}

impl Plane {
    fn x(&self, time: f64) -> f64 {
        if self.seconds > 0.0 {
            LEFT + (self.right - LEFT) * time / self.seconds
        } else {
            LEFT
        }
    }

    fn y(&self, value: f64) -> f64 {
        BOTTOM - (BOTTOM - TOP) * value / self.top_value
    }

    fn axes(&self, svg: &mut Svg, unit: &str, label: &str) {
        let small = Style::new(14.0).muted();
        for (value, text) in ticks(self.top_value) {
            let y = self.y(value);
            svg.line((LEFT, y), (self.right, y), GRID, 1.0);
            let text = format!("{text}{unit}");
            svg.text(LEFT - 8.0, y + 5.0, &text, small.anchored(Anchor::End));
        }
        for (time, text) in ticks(self.seconds) {
            let x = self.x(time);
            let text = format!("{text} s");
            svg.text(x, BOTTOM + 20.0, &text, small.anchored(Anchor::Middle));
        }
        svg.text(MARGIN, 48.0, label, Style::new(13.0).muted());
    }

    /// The dashed line of a limit, its label at the right end or else at the left.
    fn limit(&self, svg: &mut Svg, value: f64, label: &str, at_right: bool) {
        let y = self.y(value);
        svg.dashed((LEFT, y), (self.right, y));
        let style = Style::new(14.0);
        let (x, anchor) = if at_right {
            (self.right, Anchor::End)
        } else {
            (LEFT + 6.0, Anchor::Start)
        };
        svg.text(x, y - 7.0, label, style.anchored(anchor));
    }
}

fn cpu_load(figures: &Figures) -> Option<Chart> {
    let cpu = figures.cpu.as_ref()?;
    let limit = figures.limits.cpu_load_percent;
    let plane = Plane {
        right: RIGHT,
        seconds: figures.duration.unwrap_or(0.0),
        top_value: 100.0,
    };
    // From, to and load of each step.
    let steps: Vec<(f64, f64, f64)> = groups(&figures.cpu_course)
        .filter_map(|group| {
            let (first, last) = group.first().zip(group.last())?;
            let load = group.iter().map(|step| step.2).fold(0.0, f64::max);
            Some((first.0, last.1, load))
        })
        .collect();
    let &(first_from, _, _) = steps.first()?;
    let &(_, last_to, _) = steps.last()?;
    let line: Vec<(f64, f64)> = steps
        .iter()
        .flat_map(|&(from, to, load)| {
            let y = plane.y(load);
            [(plane.x(from), y), (plane.x(to), y)]
        })
        .collect();
    let high: Vec<(f64, f64, f64)> = steps
        .iter()
        .filter(|step| reaches(step.2, limit))
        .copied()
        .collect();
    let cores = match cpu.cores {
        Some(1.0) => "Load of 1 core".to_owned(),
        Some(cores) => format!("Load of all {cores:.0} cores"),
        None => "Load of all cores".to_owned(),
    };
    let mut svg = Svg::default();
    plane.axes(&mut svg, " %", &cores);
    let mut area = vec![(plane.x(first_from), BOTTOM)];
    area.extend(&line);
    area.push((plane.x(last_to), BOTTOM));
    svg.area(&area, FILL);
    for &(from, to, load) in &high {
        let y = plane.y(load);
        let width = plane.x(to) - plane.x(from) + 0.3;
        svg.rect(plane.x(from), y, width, BOTTOM - y, CRITICAL_FILL);
    }
    svg.path(&line, BLUE, 2.0);
    for &(from, to, load) in &high {
        let y = plane.y(load);
        svg.line((plane.x(from), y), (plane.x(to), y), CRITICAL, 3.0);
    }
    let highest = steps
        .iter()
        .copied()
        .reduce(|highest, next| if next.2 > highest.2 { next } else { highest })?;
    let (x, y) = (plane.x((highest.0 + highest.1) / 2.0), plane.y(highest.2));
    // The label of the limit at the end of its line away from the peak, so that the two cannot meet.
    plane.limit(
        &mut svg,
        limit,
        &format!("{limit} % limit"),
        x < WIDTH / 2.0,
    );
    let dot = if reaches(highest.2, limit) {
        CRITICAL
    } else {
        BLUE
    };
    svg.dot(x, y, dot);
    let label = format!("{:.1} % at {:.0} s", cpu.highest.0, cpu.highest.1);
    let style = Style::new(15.0).bold(true);
    if x + 10.0 + style.width(&label) > WIDTH - MARGIN {
        svg.text(x - 10.0, y - 8.0, &label, style.anchored(Anchor::End));
    } else {
        svg.text(x + 10.0, y - 8.0, &label, style);
    }
    let title = if cpu.high_seconds > 0.0 {
        format!(
            "CPU load was at or above {limit} % for {:.0} s",
            cpu.high_seconds
        )
    } else {
        format!("CPU load stayed below {limit} %")
    };
    Some(chart(CPU_LOAD, Text::plain(title), svg))
}

fn memory_available(figures: &Figures) -> Option<Chart> {
    let memory = figures.memory.as_ref()?;
    let percent = figures.limits.memory_available_percent;
    let plane = Plane {
        right: RIGHT,
        seconds: figures.duration.unwrap_or(0.0),
        top_value: memory.total_mb,
    };
    // Time and available MB of each point.
    let points: Vec<(f64, f64)> = groups(&figures.memory_course)
        .filter_map(|group| {
            group
                .iter()
                .copied()
                .reduce(|low, next| if next.1 < low.1 { next } else { low })
        })
        .collect();
    let lowest = points
        .iter()
        .copied()
        .reduce(|low, next| if next.1 < low.1 { next } else { low })?;
    let line: Vec<(f64, f64)> = points
        .iter()
        .map(|&(time, mb)| (plane.x(time), plane.y(mb)))
        .collect();
    let mut svg = Svg::default();
    let label = format!(
        "Available memory in MB, of {:.0} MB in all",
        memory.total_mb
    );
    plane.axes(&mut svg, "", &label);
    let top = plane.y(memory.total_mb);
    svg.line((LEFT, top), (RIGHT, top), MUTED, 1.0);
    let total = format!("total {:.0} MB", memory.total_mb);
    let small = Style::new(14.0).muted();
    svg.text(RIGHT, top - 6.0, &total, small.anchored(Anchor::End));
    let (first, last) = line.first().zip(line.last())?;
    let mut area = vec![(first.0, BOTTOM)];
    area.extend(&line);
    area.push((last.0, BOTTOM));
    svg.area(&area, FILL);
    svg.path(&line, BLUE, 2.0);
    let (x, y) = (plane.x(lowest.0), plane.y(lowest.1));
    let style = Style::new(15.0).bold(true).anchored(Anchor::Middle);
    let label = format!("lowest {:.1} MB at {:.0} s", memory.mb, memory.time);
    let half = style.width(&label) / 2.0;
    let label_x = x.clamp(LEFT + 6.0 + half, WIDTH - MARGIN - half);
    let limit = memory.total_mb * percent / 100.0;
    let limit_y = plane.y(limit);
    let limit_label = format!("limit: {percent} % available ({limit:.0} MB)");
    // At the right where the two labels would meet at the left, but not where the total stands.
    let left_end = LEFT + 14.0 + Style::new(14.0).width(&limit_label);
    let at_right = label_x - half < left_end && limit_y - top > 24.0;
    plane.limit(&mut svg, limit, &limit_label, at_right);
    svg.dot(x, y, BLUE);
    // Below the point, but not across the limit line, and above the times.
    let mut label_y = y + 24.0;
    if limit_y > y - 2.0 && limit_y < y + 34.0 {
        label_y = limit_y + 18.0;
    }
    if label_y > BOTTOM - 4.0 {
        label_y = y - 12.0;
    }
    svg.text(label_x, label_y, &label, style);
    // Rounded down, so that "at least" stays true and a value just below the limit does not reach it.
    let available = (memory.percent + 1e-6).floor();
    let title = if is_below(memory.percent, percent) {
        format!("Memory is short: only {available} % stayed available")
    } else {
        format!("Memory is not short: at least {available} % stayed available")
    };
    Some(chart(MEMORY_AVAILABLE, Text::plain(title), svg))
}

/// The processes that used CPU time, each with its mean load, the highest first.
fn busiest<'f>(figures: &'f Figures) -> Vec<(f64, &'f Course)> {
    let mut loads: Vec<(f64, &Course)> = figures
        .courses
        .iter()
        .filter_map(|course| Some((course.mean()?, course)))
        .filter(|&(mean, _)| mean > 0.0)
        .collect();
    // Stable: equal ones stay in the order of their IDs.
    loads.sort_by(|one, other| other.0.total_cmp(&one.0));
    loads
}

/// `title` followed by the names, with "and" between them.
fn names(mut title: Text, names: &[&str]) -> Text {
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            title = title.then(" and ");
        }
        title = title.then_device(*name);
    }
    title
}

fn process_cpu(busy: &[(f64, &Course)]) -> Option<Chart> {
    let shown: Vec<(f64, Option<f64>, &Course)> = busy
        .iter()
        .take(BARS)
        .map(|&(mean, course)| (mean, course.peak().map(|peak| peak.0), course))
        .collect();
    let most = shown
        .iter()
        .map(|&(mean, peak, _)| peak.unwrap_or(mean).max(mean))
        .reduce(f64::max)?;
    let step = axis_step(most);
    let end = (most / step - 1e-9).ceil() * step;
    let (left, right) = (250.0, WIDTH - 30.0);
    let x = |value: f64| left + (right - left) * value / end;
    let small = Style::new(14.0).muted();
    let mut svg = Svg::default();
    svg.rect(MARGIN, 41.0, 18.0, 11.0, GREY);
    svg.text(40.0, 52.0, "bar: mean", small);
    svg.line((128.0, 39.0), (128.0, 54.0), INK, 3.0);
    svg.text(138.0, 52.0, "mark: highest between two samples", small);
    svg.text(right, 52.0, "100 % = one core", small.anchored(Anchor::End));
    for (value, text) in ticks(end) {
        let colour = if value > 0.0 { GRID } else { MUTED };
        svg.line((x(value), 60.0), (x(value), 297.0), colour, 1.0);
        let style = Style::new(13.0).muted().anchored(Anchor::Middle);
        svg.text(x(value), 313.0, &format!("{text} %"), style);
    }
    // 10 bars end above the values of the axis.
    let mut top = 62.0;
    for (i, &(mean, peak, course)) in shown.iter().enumerate() {
        let colour = [BLUE, ORANGE].get(i).copied();
        let style = Style::new(14.0)
            .anchored(Anchor::End)
            .bold(colour.is_some());
        let name = cut_name(&course.name);
        svg.text(
            170.0,
            top + 13.0,
            &name,
            style.within(&name, 170.0 - MARGIN),
        );
        svg.text(left - 8.0, top + 13.0, &format!("{mean:.1} %"), style);
        if let Some(peak) = peak {
            svg.line((x(mean), top + 8.0), (x(peak), top + 8.0), MUTED, 1.0);
        }
        svg.bar(left, x(mean), top, 16.0, colour.unwrap_or(GREY));
        if let Some(peak) = peak {
            svg.line((x(peak), top - 1.0), (x(peak), top + 17.0), INK, 3.0);
        }
        top += 23.5;
    }
    let first: Vec<&str> = shown
        .iter()
        .take(2)
        .map(|&(_, _, course)| course.name.as_str())
        .collect();
    let verb = if first.len() == 1 { "uses" } else { "use" };
    let title = names(Text::default(), &first).then(format!(" {verb} the most CPU"));
    Some(chart(PROCESS_CPU, title, svg))
}

/// A line of the process memory.
struct Memory<'f> {
    process: Process,
    name: &'f str,
    /// Time and resident MB, at least 2.
    points: Vec<(f64, f64)>,
    end: f64,
}

fn process_memory(figures: &Figures, busy: &[(f64, &Course)]) -> Option<Chart> {
    let mut lines: Vec<Memory> = figures
        .courses
        .iter()
        .filter_map(|course| {
            let points: Vec<(f64, f64)> = course
                .samples
                .iter()
                .filter_map(|sample| Some((sample.time, sample.rss?)))
                .collect();
            let end = points.last()?.1;
            (points.len() > 1).then_some(Memory {
                process: course.process,
                name: &course.name,
                points,
                end,
            })
        })
        .collect();
    // Stable: equal ones stay in the order of their IDs.
    lines.sort_by(|one, other| other.end.total_cmp(&one.end));
    let leaks: Vec<(&Memory, String)> = figures
        .leaks
        .iter()
        .take(2)
        .filter_map(|leak| {
            let line = lines.iter().find(|line| line.process == leak.process)?;
            Some((line, format!("{:+.1} MB", leak.trend.growth())))
        })
        .collect();
    let leaking = !leaks.is_empty();
    let coloured = if leaking {
        leaks
    } else {
        lines
            .iter()
            .take(2)
            .map(|line| (line, format!("{:.1} MB", line.end)))
            .collect()
    };
    if coloured.is_empty() {
        return None;
    }
    let grey: Vec<&Memory> = lines
        .iter()
        .take(LINES)
        .filter(|line| {
            coloured
                .iter()
                .all(|(other, _)| other.process != line.process)
        })
        .collect();
    let most = grey
        .iter()
        .copied()
        .chain(coloured.iter().map(|&(line, _)| line))
        .flat_map(|line| line.points.iter().map(|point| point.1))
        .fold(0.0, f64::max);
    let step = axis_step(most);
    let plane = Plane {
        right: 540.0,
        seconds: figures.duration.unwrap_or(0.0),
        top_value: ((most / step - 1e-9).ceil() * step).max(step),
    };
    // Each group by its last value.
    let drawn = |line: &Memory| -> Vec<(f64, f64)> {
        groups(&line.points)
            .filter_map(|group| group.last())
            .map(|&(time, mb)| (plane.x(time), plane.y(mb)))
            .collect()
    };
    let mut label = "Memory in RAM (rss) in MB".to_owned();
    match grey.len() {
        0 => {}
        1 => label += "; grey: 1 other process",
        count => label += &format!("; grey: {count} other processes"),
    }
    let mut svg = Svg::default();
    plane.axes(&mut svg, "", &label);
    for line in &grey {
        svg.path(&drawn(line), GREY, 2.0);
    }
    // A process keeps the colour it has among the bars.
    let bar = |process: Process| {
        busy.iter()
            .take(2)
            .position(|(_, course)| course.process == process)
    };
    let mut colours = [BLUE, ORANGE];
    let second_is_blue = match coloured.as_slice() {
        [first, second] => bar(second.0.process) == Some(0) || bar(first.0.process) == Some(1),
        [only] => bar(only.0.process) == Some(1),
        _ => false,
    };
    if second_is_blue {
        colours.reverse();
    }
    // The middle of each label, at the end of its line unless they would overlap.
    let mut middles: Vec<f64> = coloured.iter().map(|(line, _)| plane.y(line.end)).collect();
    apart(&mut middles, 38.0, TOP, BOTTOM - 18.0);
    let label_x = plane.right + 12.0;
    for (((line, figure), colour), middle) in coloured.iter().zip(colours).zip(middles) {
        let points = drawn(line);
        svg.path(&points, colour, 3.0);
        if let Some(&(x, y)) = points.last() {
            svg.dot(x, y, colour);
        }
        let name = cut_name(line.name);
        let style = Style::new(15.0).bold(true);
        let style = style.within(&name, WIDTH - 8.0 - label_x);
        svg.text(label_x, middle - 2.0, &name, style);
        svg.text(label_x, middle + 15.0, figure, Style::new(14.0).muted());
    }
    let first: Vec<&str> = coloured.iter().map(|(line, _)| line.name).collect();
    let title = if leaking {
        names(Text::plain("Memory of "), &first).then(" keeps growing")
    } else {
        let verb = if first.len() == 1 { "holds" } else { "hold" };
        names(Text::default(), &first).then(format!(" {verb} the most memory"))
    };
    Some(chart(PROCESS_MEMORY, title, svg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_than_600_samples_are_drawn_as_600_groups_of_neighbours() {
        for (count, expected) in [(0, 0), (1, 1), (600, 600), (601, 600), (21_600, 600)] {
            let items: Vec<usize> = (0..count).collect();

            let found: Vec<&[usize]> = groups(&items).collect();

            assert_eq!(found.len(), expected, "{count}");
            assert_eq!(found.concat(), items, "{count}");
            assert!(found.iter().all(|group| !group.is_empty()), "{count}");
        }
    }
}
