//! The figures of a recording, the checks against the limits, the verdict and the findings.

use std::collections::{BTreeMap, HashSet};

use super::super::courses::{Course, Trend, courses};
use super::super::cpu::{CpuRow, Load, counter_loads};
use super::super::memory::KB_PER_MB;
use super::super::process_memory::{Content, changes};
use super::super::processes::{Process, ProcessRow};
use super::super::recording::Recording;
use super::super::timeline::before_restart;
use super::super::{Ending, ending};
use super::startup::{self, Startup};
use super::{Finding, Text, failure};
use crate::configuration::Limits;

/// The uptime from which on memory growth is judged: processes grow while they start.
pub(super) const LEAK_FROM: f64 = 120.0;

/// The process samples a process needs for that: one or two steps prove nothing.
pub(super) const LEAK_SAMPLES: usize = 10;

/// The most suspected leaks with a finding of their own.
const LEAK_FINDINGS: usize = 2;

/// The most processes that the finding about short memory names.
const NAMED_PROCESSES: usize = 3;

/// The failure that `recorder` writes into the log when the device restarted: the usual sign of a
/// restart, as the connection is lost with the device and no later sample shows it.
const RESTART_FAILURE: &str = "the device restarted while the connection was lost";

/// Whether `value` is at or above `limit`, with a tolerance: exactly the limit can come out a
/// little below it as a float.
pub(super) fn reaches(value: f64, limit: f64) -> bool {
    value - limit > -1e-6
}

pub(super) fn is_below(value: f64, limit: f64) -> bool {
    !reaches(value, limit)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in super::super) enum Verdict {
    Healthy,
    NeedsAttention,
    Unhealthy,
    Unclear,
}

impl Verdict {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Healthy => "✔ Healthy",
            Self::NeedsAttention => "⚠ Needs attention",
            Self::Unhealthy => "✖ Unhealthy",
            Self::Unclear => "? Unclear",
        }
    }
}

/// What the counters say about the CPU load.
pub(super) struct CpuFigures {
    /// In percent of all cores.
    pub(super) mean: f64,
    pub(super) iowait: f64,
    /// The first highest load and the time of its end.
    pub(super) highest: (f64, f64),
    pub(super) cores: Option<f64>,
    /// The seconds at or above the limit.
    pub(super) high_seconds: f64,
    /// The ends of the first and the last interval at or above the limit.
    pub(super) high_times: Option<(f64, f64)>,
}

/// The sample with the least available memory.
pub(super) struct MemoryFigures {
    pub(super) percent: f64,
    pub(super) mb: f64,
    pub(super) total_mb: f64,
    pub(super) time: f64,
}

pub(super) enum Swap {
    /// `sysMem.csv` holds no sample.
    NoSample,
    /// The kernel gives no swap values.
    Unknown,
    /// The device has no swap space.
    None,
    Used {
        first: f64,
        last: f64,
        highest: f64,
        /// The time of the highest value.
        time: f64,
    },
}

impl Swap {
    pub(super) fn growth(&self) -> Option<f64> {
        match self {
            Self::Used { first, last, .. } => Some(last - first),
            _ => None,
        }
    }
}

/// A process with a suspected leak.
pub(super) struct Leak {
    pub(super) process: Process,
    pub(super) name: String,
    pub(super) trend: Trend,
}

/// All that is calculated from a recording before it is judged.
pub(super) struct Figures<'r> {
    pub(super) limits: &'r Limits,
    /// The CPU samples before a restart.
    pub(super) cpu_rows: &'r [CpuRow],
    /// The rows of the process samples before a restart.
    pub(super) process_rows: &'r [ProcessRow],
    /// The uptime of the first sample.
    pub(super) start: f64,
    /// `None` unless the first sample has an uptime of at most 120 s.
    pub(super) startup: Option<Startup>,
    /// Seconds from the first sample to the last.
    pub(super) duration: Option<f64>,
    pub(super) cpu: Option<CpuFigures>,
    /// From, to and CPU load in percent of each interval, in seconds since the first sample.
    pub(super) cpu_course: Vec<(f64, f64, f64)>,
    /// Time and available memory in MB of each memory sample.
    pub(super) memory_course: Vec<(f64, f64)>,
    pub(super) memory: Option<MemoryFigures>,
    pub(super) swap: Swap,
    pub(super) page_kb: Option<u64>,
    pub(super) courses: Vec<Course>,
    /// The number of process samples before a restart.
    pub(super) process_samples: usize,
    /// The snapshots with process memory before a restart.
    pub(super) memory_snapshots: usize,
    /// Whether a process had enough samples to be judged.
    pub(super) leaks_judged: bool,
    /// The highest growth first.
    pub(super) leaks: Vec<Leak>,
    /// The growth of the memory with swap between the snapshots, in MB.
    pub(super) with_swap: BTreeMap<Process, f64>,
    /// The growth of the heap between the snapshots, in MB.
    pub(super) heap: BTreeMap<Process, f64>,
    /// The seconds from the first sample to the last one before a restart of the device; `None`
    /// without a sign of one.
    pub(super) restart: Option<f64>,
    /// Whether the log names the restart as the cause of the failure.
    restart_in_log: bool,
    /// `None` for a success; else the cause, `None` when the log does not say how it ended.
    pub(super) failure: Option<Option<String>>,
}

impl<'r> Figures<'r> {
    pub(super) fn of(recording: &'r Recording, limits: &'r Limits) -> Self {
        let kept = |uptimes: Vec<f64>| before_restart(uptimes.iter().copied()).min(uptimes.len());
        let cpu_kept = kept(recording.cpu.iter().map(|row| row.uptime).collect());
        let memory_kept = kept(recording.memory.iter().map(|row| row.uptime).collect());
        let process_kept = kept(recording.processes.iter().map(|row| row.uptime).collect());
        let cpu = recording.cpu.get(..cpu_kept).unwrap_or_default();
        let memory = recording.memory.get(..memory_kept).unwrap_or_default();
        let processes = recording.processes.get(..process_kept).unwrap_or_default();

        let firsts = [
            cpu.first().map(|row| row.uptime),
            memory.first().map(|row| row.uptime),
            processes.first().map(|row| row.uptime),
        ];
        let start = firsts.into_iter().flatten().reduce(f64::min).unwrap_or(0.0);
        let lasts = [
            cpu.last().map(|row| row.uptime),
            memory.last().map(|row| row.uptime),
            processes.last().map(|row| row.uptime),
        ];
        let duration = lasts.into_iter().flatten().reduce(f64::max);
        // Only of the files whose uptime falls.
        let fallen = [
            (cpu_kept < recording.cpu.len(), lasts[0]),
            (memory_kept < recording.memory.len(), lasts[1]),
            (process_kept < recording.processes.len(), lasts[2]),
        ]
        .into_iter()
        .filter_map(|(falls, last)| last.filter(|_| falls))
        .reduce(f64::min);
        let restart_in_log =
            matches!(ending(&recording.log), Ending::Failed(cause) if cause == RESTART_FAILURE);
        let restart = fallen
            .or_else(|| duration.filter(|_| restart_in_log))
            .map(|last| last - start);

        let snapshots: HashSet<_> = processes.iter().map(|row| &row.snapshot).collect();
        let libraries_kept = recording
            .libraries
            .iter()
            .take_while(|row| snapshots.contains(&row.snapshot))
            .count();
        let libraries = recording
            .libraries
            .get(..libraries_kept)
            .unwrap_or_default();
        let memory_snapshots: HashSet<_> = libraries.iter().map(|row| &row.snapshot).collect();
        // The smallest: huge pages have a larger one.
        let page_kb = recording
            .libraries
            .iter()
            .filter_map(|row| row.page_kb)
            .min();
        let courses = courses(processes, start, page_kb);

        let mut leaks_judged = false;
        let mut leaks = Vec::new();
        for course in &courses {
            let Some(trend) = course.trend(LEAK_FROM, LEAK_SAMPLES) else {
                continue;
            };
            leaks_judged = true;
            if reaches(trend.rising, limits.leak_rising_steps_percent)
                && reaches(trend.growth(), limits.leak_growth_mb)
                && reaches(trend.per_minute, limits.leak_growth_mb_per_minute)
            {
                leaks.push(Leak {
                    process: course.process,
                    name: course.name.clone(),
                    trend,
                });
            }
        }
        // Stable: equal ones stay in the order of their IDs.
        leaks.sort_by(|one, other| other.trend.growth().total_cmp(&one.trend.growth()));

        let grown = |content| {
            changes(content, libraries)
                .into_iter()
                .filter_map(|change| {
                    let (first, last) = change.first.zip(change.last)?;
                    Some((change.process, (last as f64 - first as f64) / KB_PER_MB))
                })
                .collect()
        };
        let (with_swap, heap) = if memory_snapshots.len() > 1 {
            (grown(Content::Total), grown(Content::HeapTotal))
        } else {
            (BTreeMap::new(), BTreeMap::new())
        };

        let loads = counter_loads(cpu);
        let cpu_course = loads
            .iter()
            .map(|load| {
                let to = load.end - start;
                (to - load.seconds, to, load.not_idle / load.all * 100.0)
            })
            .collect();
        let memory_course = memory
            .iter()
            .map(|row| {
                let available = row.total - row.really_used;
                (row.uptime - start, available / KB_PER_MB)
            })
            .collect();

        Self {
            limits,
            cpu_rows: cpu,
            process_rows: processes,
            cpu_course,
            memory_course,
            start,
            startup: Startup::of(start, cpu, limits.settled_load_percent),
            duration: duration.map(|last| last - start),
            cpu: cpu_figures(&loads, start, limits),
            memory: memory
                .iter()
                .map(|row| {
                    let available = row.total - row.really_used;
                    MemoryFigures {
                        percent: available / row.total * 100.0,
                        mb: available / KB_PER_MB,
                        total_mb: row.total / KB_PER_MB,
                        time: row.uptime - start,
                    }
                })
                .reduce(|low, next| {
                    if next.percent < low.percent {
                        next
                    } else {
                        low
                    }
                }),
            swap: swap(memory, start),
            page_kb,
            courses,
            process_samples: snapshots.len(),
            memory_snapshots: memory_snapshots.len(),
            leaks_judged,
            leaks,
            with_swap,
            heap,
            restart,
            restart_in_log,
            failure: failure(&recording.log),
        }
    }

    /// The failure to report beside a restart: none when it is that restart.
    pub(super) fn other_failure(&self) -> Option<&Option<String>> {
        self.failure.as_ref().filter(|_| !self.restart_in_log)
    }

    /// The largest processes, highest first, of the last process sample with a readable `rss` at or
    /// before `time`, else of the first one with it; with the time of that sample. A later one can
    /// miss a process that was ended for lack of memory.
    fn largest(&self, time: f64) -> Option<(f64, Vec<(f64, &Course)>)> {
        let times = || {
            self.courses
                .iter()
                .flat_map(|course| &course.samples)
                .filter(|sample| sample.rss.is_some())
                .map(|sample| sample.time)
        };
        let at = times()
            .filter(|&sample| reaches(time, sample))
            .reduce(f64::max)
            .or_else(|| times().reduce(f64::min))?;
        let mut largest: Vec<(f64, &Course)> = self
            .courses
            .iter()
            .filter_map(|course| {
                let sample = course
                    .samples
                    .iter()
                    .find(|sample| sample.time.total_cmp(&at).is_eq())?;
                Some((sample.rss?, course))
            })
            .collect();
        // Stable: equal ones stay in the order of their IDs.
        largest.sort_by(|one, other| other.0.total_cmp(&one.0));
        largest.truncate(NAMED_PROCESSES);
        Some((at, largest))
    }

    fn critical(&self) -> bool {
        self.memory
            .as_ref()
            .is_some_and(|m| is_below(m.percent, self.limits.memory_critical_percent))
    }

    /// Whether each check is exceeded, `None` when it could not be made.
    pub(super) fn checks(&self) -> [(Check, Option<bool>); 5] {
        let limits = self.limits;
        [
            (
                Check::CpuLoad,
                self.cpu
                    .as_ref()
                    .map(|cpu| reaches(cpu.high_seconds, limits.cpu_load_seconds)),
            ),
            (
                Check::Memory,
                self.memory
                    .as_ref()
                    .map(|m| is_below(m.percent, limits.memory_available_percent)),
            ),
            (
                Check::Swap,
                match self.swap {
                    Swap::None => Some(false),
                    _ => self
                        .swap
                        .growth()
                        .map(|growth| reaches(growth, limits.swap_growth_mb)),
                },
            ),
            (
                Check::DiskWait,
                self.cpu
                    .as_ref()
                    .map(|cpu| reaches(cpu.iowait, limits.disk_wait_percent)),
            ),
            (
                Check::Leak,
                self.leaks_judged.then_some(!self.leaks.is_empty()),
            ),
        ]
    }

    /// The two processes with the most CPU time, and their share of that of all processes.
    fn busiest(&self) -> Option<(Vec<&Course>, f64)> {
        let mut busy: Vec<(u64, &Course)> = self
            .courses
            .iter()
            .filter_map(|course| Some((course.ticks()?, course)))
            .filter(|&(ticks, _)| ticks > 0)
            .collect();
        let all: f64 = busy.iter().map(|&(ticks, _)| ticks as f64).sum();
        // Stable: equal ones stay in the order of their IDs.
        busy.sort_by_key(|&(ticks, _)| std::cmp::Reverse(ticks));
        busy.truncate(2);
        let most: f64 = busy.iter().map(|&(ticks, _)| ticks as f64).sum();
        (all > 0.0).then(|| {
            let courses = busy.into_iter().map(|(_, course)| course).collect();
            (courses, most / all * 100.0)
        })
    }
}

/// What is checked against the limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Check {
    CpuLoad,
    Memory,
    Swap,
    DiskWait,
    Leak,
}

impl Check {
    /// The name in the table; in a sentence it begins in lower case, unless with `CPU`.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::CpuLoad => "CPU load high",
            Self::Memory => "Memory short",
            Self::Swap => "Swap grows",
            Self::DiskWait => "Disk wait",
            Self::Leak => "Suspected leak",
        }
    }

    fn in_sentence(self) -> &'static str {
        match self {
            Self::CpuLoad => "CPU load high",
            Self::Memory => "memory short",
            Self::Swap => "swap grows",
            Self::DiskWait => "disk wait",
            Self::Leak => "suspected leak",
        }
    }
}

fn cpu_figures(loads: &[Load], start: f64, limits: &Limits) -> Option<CpuFigures> {
    let sum = |value: fn(&Load) -> f64| loads.iter().map(value).sum::<f64>();
    let all = sum(|load| load.all);
    let seconds = sum(|load| load.seconds);
    let percent = |load: &Load| load.not_idle / load.all * 100.0;
    let highest = loads
        .iter()
        .map(|load| (percent(load), load.end - start))
        .reduce(|highest, next| if next.0 > highest.0 { next } else { highest })?;
    let high: Vec<&Load> = loads
        .iter()
        .filter(|load| reaches(percent(load), limits.cpu_load_percent))
        .collect();
    Some(CpuFigures {
        mean: sum(|load| load.not_idle) / all * 100.0,
        iowait: sum(|load| load.iowait) / all * 100.0,
        highest,
        // 100 ticks per second and core.
        cores: (seconds > 0.0).then(|| (all / 100.0 / seconds).round().max(1.0)),
        high_seconds: high
            .iter()
            .map(|load| load.seconds)
            .fold(0.0, |sum, next| sum + next),
        high_times: high
            .first()
            .zip(high.last())
            .map(|(first, last)| (first.end - start, last.end - start)),
    })
}

fn swap(rows: &[super::super::memory::MemoryRow], start: f64) -> Swap {
    if rows.is_empty() {
        return Swap::NoSample;
    }
    let used: Vec<(f64, f64, f64)> = rows
        .iter()
        .filter_map(|row| {
            let (total, free) = row.swap_total.zip(row.swap_free)?;
            Some((total, (total - free) / KB_PER_MB, row.uptime - start))
        })
        .collect();
    let Some((&(_, first, _), &(_, last, _))) = used.first().zip(used.last()) else {
        return Swap::Unknown;
    };
    if used.iter().all(|&(total, _, _)| total <= 0.0) {
        return Swap::None;
    }
    let (highest, time) =
        used.iter()
            .map(|&(_, mb, time)| (mb, time))
            .fold(
                (first, 0.0),
                |high, next| {
                    if next.0 > high.0 { next } else { high }
                },
            );
    Swap::Used {
        first,
        last,
        highest,
        time,
    }
}

/// The verdict on the device.
///
/// @satisfies: REQ-KPI-017 -- response "give in report.md the verdict on the recorded device"
pub(super) fn verdict(figures: &Figures) -> Verdict {
    if figures.critical() {
        Verdict::Unhealthy
    } else if figures.restart.is_some()
        || figures
            .checks()
            .iter()
            .any(|&(_, exceeded)| exceeded == Some(true))
    {
        Verdict::NeedsAttention
    } else if figures.failure.is_some() || figures.cpu.is_none() || figures.memory.is_none() {
        Verdict::Unclear
    } else {
        Verdict::Healthy
    }
}

/// The words beside the verdict.
pub(super) fn sentence(figures: &Figures) -> Text {
    let mut words = Vec::new();
    if figures.restart.is_some() {
        words.push("The device restarted during the recording.".to_owned());
    }
    match figures.other_failure() {
        Some(Some(_)) => words.push("The recording failed.".to_owned()),
        Some(None) => words.push("The recording is incomplete.".to_owned()),
        None => {}
    }
    let named = |wanted: Option<bool>| {
        figures
            .checks()
            .iter()
            .filter(|(_, exceeded)| *exceeded == wanted)
            .map(|(check, _)| check.in_sentence())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let exceeded = named(Some(true));
    words.push(if exceeded.is_empty() {
        "No limit is exceeded.".to_owned()
    } else {
        format!("Exceeded: {exceeded}.")
    });
    let mut known = Vec::new();
    if let Some(cpu) = &figures.cpu {
        known.push(format!("mean CPU load {:.1} %", cpu.mean));
    }
    if let Some(memory) = &figures.memory {
        known.push(format!(
            "lowest available memory {:.1} MB ({:.1} %)",
            memory.mb, memory.percent
        ));
    }
    if !known.is_empty() {
        let known = known.join(", ");
        let mut letters = known.chars();
        let first = letters.next().map(|letter| letter.to_ascii_uppercase());
        words.push(format!(
            "{}{}.",
            first.map(String::from).unwrap_or_default(),
            letters.as_str()
        ));
    }
    if let Some(settling) = figures
        .startup
        .as_ref()
        .and_then(|startup| startup.settling)
    {
        words.push(startup::sentence(settling));
    }
    let missed = named(None);
    if !missed.is_empty() {
        words.push(format!("Not checked: {missed}."));
    }
    Text::plain(words.join(" "))
}

/// All findings, the most urgent first.
///
/// @satisfies: REQ-KPI-018 -- response "list in report.md the 5 most urgent findings" via the order
///     in which they are added; `build` keeps the first 5
pub(super) fn findings(figures: &Figures) -> Vec<Finding> {
    let limits = figures.limits;
    let mut findings = Vec::new();
    let memory = figures
        .memory
        .as_ref()
        .filter(|m| is_below(m.percent, limits.memory_available_percent))
        .map(|memory| memory_finding(figures, memory));
    let (critical, short) = if figures.critical() {
        (memory, None)
    } else {
        (None, memory)
    };
    findings.extend(critical);
    if let Some(time) = figures.restart {
        findings.push(Finding {
            title: Text::plain("The device restarted during the recording"),
            evidence: Text::plain(format!(
                "Last sample before it at {time:.0} s; only what came before counts. Next: look \
                 for the cause in the log of the device."
            )),
        });
    }
    match figures.other_failure() {
        Some(Some(cause)) => findings.push(Finding {
            title: Text::plain("The recording failed"),
            evidence: Text::device(cause).then(". Next: see what is missing below."),
        }),
        Some(None) => findings.push(Finding {
            title: Text::plain("The recording is incomplete"),
            evidence: Text::plain(
                "test.log does not say how it ended. Next: see what is missing below.",
            ),
        }),
        None => {}
    }
    findings.extend(short);
    findings.extend(
        figures
            .leaks
            .iter()
            .take(LEAK_FINDINGS)
            .map(|leak| leak_finding(figures, leak)),
    );
    let further = figures.leaks.len().saturating_sub(LEAK_FINDINGS);
    if further > 0 {
        let (title, evidence) = if further == 1 {
            (
                "1 more process keeps growing".to_owned(),
                "A suspected leak, see Processes by memory. Next: record longer, look at its heap.",
            )
        } else {
            (
                format!("{further} more processes keep growing"),
                "Suspected leaks, see Processes by memory. Next: record longer, look at their heap.",
            )
        };
        findings.push(Finding {
            title: Text::plain(title),
            evidence: Text::plain(evidence),
        });
    }
    if let Some(cpu) = &figures.cpu
        && reaches(cpu.high_seconds, limits.cpu_load_seconds)
    {
        // Without an interval at the limit only when the limit is 0 seconds.
        let between = cpu.high_times.map_or_else(String::new, |(first, last)| {
            format!(", between {first:.0} and {last:.0} s")
        });
        findings.push(Finding {
            title: Text::plain(format!(
                "CPU load at or above {} % for {:.0} s",
                limits.cpu_load_percent, cpu.high_seconds
            )),
            evidence: Text::plain(format!(
                "Highest {:.1} % at {:.0} s{between}; disk wait {:.1} %. Next: see what ran then.",
                cpu.highest.0, cpu.highest.1, cpu.iowait
            )),
        });
    }
    if let Some(cpu) = &figures.cpu
        && reaches(cpu.iowait, limits.disk_wait_percent)
    {
        findings.push(Finding {
            title: Text::plain(format!(
                "The CPU waits for the disk {:.1} % of the time",
                cpu.iowait
            )),
            evidence: Text::plain(format!(
                "Mean over the recording, limit {} %. Next: see which process reads or writes.",
                limits.disk_wait_percent
            )),
        });
    }
    if let Swap::Used {
        first,
        last,
        highest,
        time,
    } = figures.swap
        && reaches(last - first, limits.swap_growth_mb)
    {
        findings.push(Finding {
            title: Text::plain(format!("Swap use grew by {:.1} MB", last - first)),
            evidence: Text::plain(format!(
                "From {first:.1} to {last:.1} MB, highest {highest:.1} MB at {time:.0} s. \
                 Next: check the swappiness of the device."
            )),
        });
    }
    findings.extend(busiest_finding(figures));
    findings
}

fn memory_finding(figures: &Figures, memory: &MemoryFigures) -> Finding {
    let mut evidence = Text::plain(format!(
        "{:.1} MB of {:.1} MB at {:.0} s. ",
        memory.mb, memory.total_mb, memory.time
    ));
    if let Some((time, largest)) = figures.largest(memory.time) {
        let (noun, them) = if largest.len() == 1 {
            ("process", "it")
        } else {
            ("processes", "them")
        };
        evidence = evidence.then(format!("Largest {noun} at {time:.0} s: "));
        for (i, (mb, course)) in largest.into_iter().enumerate() {
            if i > 0 {
                evidence = evidence.then(", ");
            }
            evidence = evidence
                .then_device(&course.name)
                .then(format!(" {mb:.1} MB"));
        }
        evidence = evidence.then(format!(". Next: start with {them}."));
    } else {
        evidence =
            evidence.then("Which process held the most is not known, see Not in this report.");
    }
    Finding {
        title: Text::plain(format!("Available memory fell to {:.1} %", memory.percent)),
        evidence,
    }
}

fn leak_finding(figures: &Figures, leak: &Leak) -> Finding {
    let trend = &leak.trend;
    let mut evidence = format!(
        "{:+.1} MB in {:.0} minutes, {:.1} MB/min, from {:.0} s on",
        trend.growth(),
        (trend.to - trend.from) / 60.0,
        trend.per_minute,
        trend.from
    );
    if let Some(with_swap) = figures.with_swap.get(&leak.process) {
        evidence += &format!("; between the snapshots {with_swap:+.1} MB with swap");
        if let Some(heap) = figures.heap.get(&leak.process) {
            evidence += &format!(", of it heap {heap:+.1} MB");
        }
    }
    evidence += ". Next: record longer, look at its heap.";
    Finding {
        title: Text::device(&leak.name).then(" keeps growing: suspected leak"),
        evidence: Text::plain(evidence),
    }
}

fn busiest_finding(figures: &Figures) -> Option<Finding> {
    let (courses, share) = figures.busiest()?;
    let mut title = Text::default();
    for (i, course) in courses.iter().enumerate() {
        if i > 0 {
            title = title.then(" and ");
        }
        title = title.then_device(&course.name);
    }
    let verb = if courses.len() == 1 { "uses" } else { "use" };
    let peaks: Vec<String> = courses
        .iter()
        .filter_map(|course| course.peak())
        .map(|(load, _)| format!("{load:.1} %"))
        .collect();
    let peaks = match peaks.len() {
        0 => String::new(),
        1 => format!("Peak {} of one core. ", peaks.join("")),
        _ => format!("Peaks {} of one core. ", peaks.join(" and ")),
    };
    Some(Finding {
        title: title.then(format!(
            " {verb} {share:.1} % of the CPU time of all processes"
        )),
        evidence: Text::plain(format!(
            "{peaks}Next: start here if the load has to go down."
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_at_a_limit_reaches_it_also_as_an_inexact_float() {
        // 0.1 + 0.2 is a little above 0.3, and 1024.07 - 1023.07 a little below 1
        for (value, limit) in [(0.1 + 0.2, 0.3), (1024.07 - 1023.07, 1.0), (20.0, 20.0)] {
            assert!(reaches(value, limit), "{value} {limit}");
            assert!(!is_below(value, limit), "{value} {limit}");
        }
        assert!(is_below(19.999, 20.0));
    }
}
