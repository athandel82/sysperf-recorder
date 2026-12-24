//! `comparison.md` of the examples and of recordings that differ in one thing. It carries no
//! requirement link.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::compare_support::{
    AT_THE_LIMITS, compare, compare_of, pair, run_compare, shift, table_row,
};
use crate::support;

use support::report::{Recording, Task, findings, section, task, verdict};

const NOTHING: &str = "**✔ Nothing got worse**";
const WORSE: &str = "**⚠ Got worse**";
const UNCLEAR: &str = "**? Unclear**";
const NOT_COMPARABLE: &str = "**? Not comparable**";

/// A copy of the recording of an example, without what `summary` wrote.
fn copy_of(name: &str, directory: &Path) -> PathBuf {
    let copy = directory.join(name);
    fs::create_dir_all(&copy).expect("own directory");
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name);
    for file in [
        "sysStat.csv",
        "sysMem.csv",
        "sysProc.csv",
        "sysSmaps.csv",
        "testinfo.yaml",
        "test.log",
    ] {
        fs::copy(example.join(file), copy.join(file)).expect("a recording file");
    }
    copy
}

fn has(text: &str, part: &str) {
    assert!(text.contains(part), "{part}\n{text}");
}

/// Compares two recordings in a directory of their own.
fn compared(before: &Recording, after: &Recording) -> String {
    let dir = TempDir::new().expect("a temporary directory");
    compare(dir.path(), before, after)
}

/// The same processes in each process sample.
fn each_sample(recording: &mut Recording, tasks: impl Fn(usize) -> Vec<Task>) {
    for (i, (_, sample)) in recording.processes.iter_mut().enumerate() {
        *sample = tasks(i);
    }
}

#[test]
fn the_startup_example_cannot_be_compared_with_the_load_example() {
    let dir = TempDir::new().expect("a temporary directory");
    let (load, startup) = (copy_of("load", dir.path()), copy_of("startup", dir.path()));

    let text = compare_of(&load, &startup, &[]);

    assert_eq!(verdict(&text), NOT_COMPARABLE, "{text}");
    has(
        &text,
        "- only the recording after begins with the start of the device\n",
    );
    has(&text, "- different length: 600 and 136 s\n");
}

#[test]
fn an_example_compared_with_itself_changed_nothing() {
    let dir = TempDir::new().expect("a temporary directory");
    let load = copy_of("load", dir.path());

    let text = compare_of(&load, &load, &[]);

    assert_eq!(verdict(&text), NOTHING, "{text}");
    for row in text.lines().filter(|line| line.contains("| ✔ ")) {
        let change = row.split('|').nth(4).expect("a change").trim();
        assert!(
            ["+0.0", "+0.0 points", "+0.0 MB", "+0", "–"].contains(&change),
            "{row}"
        );
    }
}

#[test]
fn only_the_program_that_grew_is_named() {
    let dir = TempDir::new().expect("a temporary directory");
    let load = copy_of("load", dir.path());
    let grown = dir.path().join("grown");
    fs::rename(copy_of("load", &dir.path().join("copy")), &grown).expect("own directory");
    let file = grown.join("sysProc.csv");
    let text = fs::read_to_string(&file).expect("a recording file");
    let mut lines = text.lines();
    let header = lines.next().expect("the column names");
    let column = |name| header.split(';').position(|field| field == name);
    let (comm, rss) = (column("comm").expect("comm"), column("rss").expect("rss"));
    let rows: Vec<String> = lines
        .map(|line| {
            let mut fields: Vec<String> = line.split(';').map(str::to_owned).collect();
            if fields[comm] == "media_server" {
                let pages: u64 = fields[rss].parse().expect("pages");
                fields[rss] = (pages + 12_800).to_string();
            }
            fields.join(";")
        })
        .collect();
    fs::write(&file, format!("{header}\n{}\n", rows.join("\n"))).expect("own directory");

    let text = compare_of(&load, &grown, &[]);

    assert_eq!(verdict(&text), WORSE, "{text}");
    assert_eq!(
        findings(&text),
        ["`media_server` uses 50.0 MB more memory"],
        "{text}"
    );
}

#[test]
fn a_comparison_without_the_data_is_never_clean() {
    let idle = Recording::idle(101);
    let failed = {
        let mut later = Recording::idle(101);
        later.log = vec!["ERROR    Recording failed: --password=secret".to_owned()];
        later
    };
    let incomplete = {
        let mut later = Recording::idle(101);
        later.log.clear();
        later
    };
    let without_cpu = {
        let mut later = Recording::idle(101);
        later.system.truncate(1);
        later.system[0].uptime = 1400.0;
        later
    };
    for later in [&failed, &incomplete] {
        let text = compared(&idle, later);

        assert_eq!(verdict(&text), UNCLEAR, "{text}");
        assert!(!text.contains("secret"), "{text}");
    }
    let text = compared(&idle, &without_cpu);
    assert_eq!(verdict(&text), UNCLEAR, "{text}");

    let mut restarted = Recording::idle(101);
    let mut sample = restarted.system[0];
    sample.uptime = 10.0;
    restarted.system.push(sample);
    let text = compared(&idle, &restarted);
    assert_eq!(verdict(&text), WORSE, "{text}");
    assert_eq!(
        findings(&text),
        ["The device restarted during the recording"]
    );
    has(
        &text,
        "After: the device restarted, only what came before it counts.",
    );

    let without_processes = || {
        let mut recording = Recording::idle(101);
        recording.processes.clear();
        recording
    };
    let text = compared(&without_processes(), &without_processes());
    assert_eq!(verdict(&text), UNCLEAR, "{text}");
    has(&text, "Not compared: programs, suspected leaks.");
    has(&text, "Not compared: not known in both recordings.");
}

/// A recording that ends after 100 of its 400 seconds, with or without a restart.
fn short(restart: bool) -> Recording {
    let mut recording = Recording::idle(26);
    if restart {
        let mut sample = recording.system[0];
        sample.uptime = 10.0;
        recording.system.push(sample);
    }
    recording
}

#[test]
fn a_restart_named_by_the_log_is_said_once() {
    let mut after = Recording::idle(101);
    after.log = vec![
        "ERROR    Recording failed: the device restarted while the connection was lost".to_owned(),
    ];

    let text = compared(&Recording::idle(101), &after);

    assert_eq!(verdict(&text), WORSE, "{text}");
    assert_eq!(
        findings(&text),
        ["The device restarted during the recording"]
    );
    has(
        &text,
        "After: the device restarted, only what came before it counts.",
    );
    assert!(!text.contains("the recording failed"), "{text}");
}

#[test]
fn a_restart_counts_also_when_nothing_else_can_be_compared() {
    let dir = TempDir::new().expect("a temporary directory");
    let (first, second) = (dir.path().join("before"), dir.path().join("after"));
    Recording::idle(101).write(&first);
    short(true).write(&second);

    let (code, _, err) = run_compare(&first, &second, &[]);

    assert_eq!(code, 0, "{err}");
    assert_eq!(err, "note: Got worse: restart\n");
    let text = fs::read_to_string(second.join("comparison.md")).expect("a comparison");
    assert_eq!(verdict(&text), WORSE, "{text}");
    assert_eq!(
        findings(&text),
        ["The device restarted during the recording"]
    );
    has(
        &text,
        "Worse: restart. Nothing else was compared, see the reasons below.",
    );
    has(&text, "- different length: 400 and 100 s\n");
    assert!(!text.contains('|'), "{text}");

    let mut failed = short(false);
    failed.log = vec!["ERROR    Recording failed: lost".to_owned()];
    let text = compared(&Recording::idle(101), &failed);
    assert_eq!(verdict(&text), NOT_COMPARABLE, "{text}");
    has(&text, "After: the recording failed.");
    has(&text, "- different length: 400 and 100 s\n");

    let mut long = Recording::idle(101);
    let mut sample = long.system[0];
    sample.uptime = 10.0;
    long.system.push(sample);
    let text = compared(&long, &short(true));
    assert_eq!(verdict(&text), NOT_COMPARABLE, "{text}");
}

#[test]
fn a_length_of_90_percent_and_small_variations_are_no_change() {
    let base = |later: bool| {
        let mut recording = Recording::idle(if later { 91 } else { 101 });
        for (i, sample) in recording.system.iter_mut().enumerate() {
            sample.load = if later && i % 2 == 0 { 22.0 } else { 20.0 };
            if later {
                sample.available = 500_000 - 10_000 * (i as u64 % 2);
            }
        }
        each_sample(&mut recording, |i| {
            let i = i as u64;
            let (pid, ticks, rss) = if later {
                (900, i * 210, 25_600 + 500 * (i % 2))
            } else {
                (100, i * 200, 25_600)
            };
            vec![task(pid, "app", ticks, rss)]
        });
        recording
    };

    let text = compared(&base(false), &base(true));

    assert_eq!(verdict(&text), NOTHING, "{text}");
}

/// A startup recording: samples from 20 s of uptime on, in which `loader` starts `from` seconds
/// after the start of the device and uses half a core until 200 s.
fn startup(from: f64) -> Recording {
    let mut recording = Recording::idle(101);
    shift(&mut recording, -980.0);
    for (uptime, tasks) in &mut recording.processes {
        if *uptime >= from {
            let ticks = ((uptime.min(200.0) - from) * 50.0).round() as u64;
            let mut loader = task(7, "loader", ticks, 10_000);
            loader.start = (from * 100.0).round() as u64;
            tasks.push(loader);
        }
    }
    recording
}

#[test]
fn a_program_that_starts_just_before_or_after_a_sample_is_no_change() {
    // The process samples are at 20, 40, ... s.
    for sample in [20.0, 60.0] {
        let (early, late) = (startup(sample - 0.1), startup(sample + 0.1));

        for (before, after) in [(&early, &late), (&late, &early)] {
            let text = compared(before, after);

            assert_eq!(verdict(&text), NOTHING, "{sample}: {text}");
        }
    }
}

#[test]
fn a_new_process_counts_from_its_start_and_one_peak_is_no_growth() {
    let before = Recording::idle(101);
    let mut after = Recording::idle(101);
    each_sample(&mut after, |i| {
        let mut tasks = vec![task(1, "init", 5, 10)];
        // One sample with 100 MB more: the mean of 21 samples rises by under 5 MB.
        let pages = if i == 10 { 51_200 } else { 25_600 };
        tasks.push(task(2, "peak", 0, pages));
        // Its sibling's counters fall.
        tasks.push(task(3, "job", 1000 - 10 * i as u64, 10));
        tasks.push(task(4, "job", 10 * i as u64, 10));
        if i > 0 {
            let mut new = task(5, "new", 300 * i as u64, 10);
            new.start = 100_100;
            tasks.push(new);
        }
        tasks
    });

    let text = compared(&before, &after);

    let cpu = section(&text, "Programs by CPU").join("\n");
    has(&cpu, "| `new` | – | 15.0 | +15.0 | ⚠ worse |");
    has(&cpu, "| `job` | – | 0.5 | +0.5 | ✔ ok |");
    let memory = section(&text, "Programs by memory").join("\n");
    has(&memory, "| `peak` | – | 104.8 | +104.8 | ⚠ worse |");
    let mut steady = Recording::idle(101);
    each_sample(&mut steady, |_| vec![task(2, "peak", 0, 25_600)]);
    let mut spike = Recording::idle(101);
    each_sample(&mut spike, |i| {
        vec![task(2, "peak", 0, if i == 10 { 51_200 } else { 25_600 })]
    });
    let text = compared(&steady, &spike);
    assert_eq!(verdict(&text), NOTHING, "{text}");
}

#[test]
fn a_leak_is_worse_only_when_its_growth_exceeds_the_earlier_one() {
    let leaky = |pages: u64| {
        let mut recording = Recording::idle(101);
        each_sample(&mut recording, |i| {
            vec![task(3, "leaky", 0, 2560 + i as u64 * pages / 20)]
        });
        recording
    };
    // 2560 pages are 10 MB, the growth from which a leak is suspected.
    for (before, after, expected) in [
        (5120, 5120, NOTHING),
        // Just below and just above the leak limits.
        (2534, 2560, NOTHING),
        (26, 2560, NOTHING),
        (0, 2560, WORSE),
        // A leak in both: worse when it grows by more than 10 MB more; 9.9, 10 and 10.1 MB.
        (2560, 5094, NOTHING),
        (2560, 5120, NOTHING),
        (2560, 5146, WORSE),
    ] {
        let text = compared(&leaky(before), &leaky(after));

        assert_eq!(verdict(&text), expected, "{before} {after}: {text}");
    }
}

#[test]
fn programs_are_matched_by_name() {
    let recording = |tasks: &[(u32, &str, u64)]| {
        let mut recording = Recording::idle(101);
        each_sample(&mut recording, |_| {
            tasks
                .iter()
                .map(|&(pid, name, mb)| task(pid, name, 0, mb * 256))
                .collect()
        });
        recording
    };
    let before = recording(&[(1, "two", 30), (2, "two", 30), (3, "kworker/0:1", 30)]);
    let after = recording(&[(9, "two", 60), (8, "kworker/u8:3", 30)]);
    let text = compared(&before, &after);
    assert_eq!(verdict(&text), NOTHING, "{text}");
    has(&text, "| `kworker` | 30.0 | 30.0 | +0.0 | ✔ ok |");

    let gone = recording(&[(1, "old", 30)]);
    let text = compared(&gone, &recording(&[(2, "other", 1)]));
    has(&text, "| `old` | 30.0 | – | -30.0 | ✔ better |");
    let many: Vec<(u32, String)> = (0..12).map(|i| (10 + i, format!("new{i:02}"))).collect();
    let many: Vec<(u32, &str, u64)> = many.iter().map(|(p, n)| (*p, n.as_str(), 30)).collect();
    let text = compared(&gone, &recording(&many));
    assert_eq!(findings(&text).len(), 5, "{text}");
    has(&text, "7 more: see Details.");
    has(&text, "New program. 30.0 MB.");
    has(&text, "Worse: 12 programs.");
    let rows = section(&text, "Programs by memory").join("\n");
    assert_eq!(rows.matches("⚠ worse").count(), 12, "{text}");
    has(&rows, "1 more program is left out.");
}

#[test]
fn names_with_markup_stay_in_code_spans() {
    let before = Recording::idle(101);
    let mut after = Recording::idle(101);
    each_sample(&mut after, |_| vec![task(2, "a|<img>`**", 0, 25_600)]);

    let text = compared(&before, &after);

    has(&text, "| `a\\|<img>'**` | – | 100.0 | +100.0 | ⚠ worse |");
    assert_eq!(
        table_row(&text, "Swap growth").matches('|').count(),
        7,
        "{text}"
    );
}

#[test]
fn what_is_no_recording_is_not_compared() {
    let dir = TempDir::new().expect("a temporary directory");
    let (good, foreign, empty) = (
        dir.path().join("good"),
        dir.path().join("foreign"),
        dir.path().join("empty"),
    );
    Recording::idle(11).write(&good);
    Recording::idle(11).write(&foreign);
    fs::write(foreign.join("test.log"), "a b c other\n").expect("own directory");
    let mut without = Recording::idle(0);
    without.processes.clear();
    without.write(&empty);

    for (before, after, named) in [
        (&foreign, &good, &foreign),
        (&good, &foreign, &foreign),
        (&empty, &good, &empty),
        (&good, &empty, &empty),
    ] {
        let (code, out, err) = run_compare(before, after, &[]);

        assert_eq!(code, 1, "{err}");
        assert_eq!(out, "");
        has(&err, named.to_str().expect("UTF-8 path"));
        assert!(!after.join("comparison.md").exists(), "{err}");
    }
}

#[test]
fn a_later_summary_keeps_the_comparison() {
    let dir = TempDir::new().expect("a temporary directory");
    let (before, after) = pair(&AT_THE_LIMITS);
    compare(dir.path(), &before, &after);
    let second = dir.path().join("after");

    support::report::report_of(&second);

    assert!(second.join("comparison.md").is_file());
}

#[test]
fn a_program_that_was_not_compared_is_always_listed() {
    let recording = |falls: bool| {
        let mut recording = Recording::idle(101);
        each_sample(&mut recording, |i| {
            (0..12)
                .map(|n| {
                    // The counter of the last one falls.
                    let ticks = if falls && n == 11 && i > 0 { 0 } else { 100 };
                    task(10 + n, &format!("p{n:02}"), ticks, 256)
                })
                .collect()
        });
        recording
    };

    let text = compared(&recording(false), &recording(true));

    has(&text, "| `p11` | 0.0 | – | – | – not compared |");
}

#[test]
fn figures_at_the_edges_are_named_or_said_to_be_missing() {
    // Two new leaks and a restart only before.
    let leaky = |pages: u64| {
        let mut recording = Recording::idle(101);
        each_sample(&mut recording, |i| {
            let rss = 2560 + i as u64 * pages / 20;
            vec![task(3, "one", 0, rss), task(4, "two", 0, rss)]
        });
        recording
    };
    let mut before = leaky(0);
    let mut sample = before.system[0];
    sample.uptime = 10.0;
    before.system.push(sample);
    let text = compared(&before, &leaky(2560));
    has(&text, "Worse suspected leak: `one`, `two`\n");
    has(
        &text,
        "| Restart of the device | yes | no | – | – | ✔ better |",
    );

    // A later recording without swap space, as after a `swapoff`.
    let dir = TempDir::new().expect("a temporary directory");
    let (first, second) = (dir.path().join("before"), dir.path().join("after"));
    Recording::idle(101).write(&first);
    Recording::idle(101).write(&second);
    let memory = second.join("sysMem.csv");
    let rows = fs::read_to_string(&memory).expect("a recording file");
    let none = rows.replace(";500000;500000\n", ";0;0\n");
    assert_ne!(rows, none);
    fs::write(&memory, none).expect("own directory");
    let text = compare_of(&first, &second, &[]);
    has(&text, "| Swap growth | 0.0 MB | 0.0 MB | +0.0 MB |");

    // One process sample gives memory but no CPU load of a program.
    let mut single = Recording::idle(101);
    single.processes.truncate(1);
    let text = compared(&Recording::idle(101), &single);
    has(
        &text,
        "Not compared: CPU load of programs, suspected leaks.",
    );

    // Without CPU and process samples in one and without memory samples in the other.
    let mut memory_only = Recording::idle(101);
    memory_only.system.truncate(1);
    memory_only.processes.clear();
    memory_only.system[0].uptime = 1400.0;
    let mut without_memory = Recording::idle(101);
    without_memory.processes.clear();
    let dir = TempDir::new().expect("a temporary directory");
    let (first, second) = (dir.path().join("before"), dir.path().join("after"));
    memory_only.write(&first);
    without_memory.write(&second);
    let memory = second.join("sysMem.csv");
    let text = fs::read_to_string(&memory).expect("a recording file");
    let header = text.lines().next().expect("the column names");
    fs::write(&memory, format!("{header}\n")).expect("own directory");

    let text = compare_of(&first, &second, &[]);

    has(&text, "- no figure is known in both recordings\n");
}

#[test]
fn a_restart_that_may_be_unseen_is_not_called_none() {
    let failed = || {
        let mut recording = Recording::idle(101);
        recording.log = vec!["ERROR    Recording failed: connection lost".to_owned()];
        recording
    };
    let mut restarted = Recording::idle(101);
    let mut sample = restarted.system[0];
    sample.uptime = 10.0;
    restarted.system.push(sample);
    let idle = Recording::idle(101);

    for (before, after, row) in [
        (&idle, &failed(), "| no | – | – | – | – not compared |"),
        (
            &restarted,
            &failed(),
            "| yes | – | – | – | – not compared |",
        ),
        (&failed(), &restarted, "| – | yes | – | – | ⚠ worse |"),
    ] {
        let text = compared(before, after);

        has(&text, &format!("| Restart of the device {row}"));
        assert!(!text.contains("Not compared: restart"), "{text}");
    }
}

/// A startup recording of `count` samples from 20 s on, busy up to `until`.
fn busy_until(count: usize, until: f64) -> Recording {
    Recording::startup(count).busy_where(|uptime| uptime <= until)
}

/// The row about the settling time, without its name.
fn settled(text: &str) -> &str {
    table_row(text, "Load settled after")
}

#[test]
fn a_startup_that_settles_later_by_the_limit_is_worse() {
    // 20 s and 19 s after the 60 s of the earlier one; the sample at 80 s is moved to 79 s.
    let before = busy_until(50, 60.0);
    let at_the_limit = busy_until(50, 80.0);
    let mut below = busy_until(50, 80.0);
    below.system[15].uptime = 79.0;

    let worse = compared(&before, &at_the_limit);
    let same = compared(&before, &below);
    let better = compared(&at_the_limit, &before);

    assert_eq!(
        settled(&worse),
        "| Load settled after | 60 s | 80 s | +20.0 s | 20 s | ⚠ worse |"
    );
    assert!(
        findings(&worse).contains(&"The load settles 20 s later"),
        "{worse}"
    );
    has(
        &worse,
        "From 60 to 80 s after the start. Next: compare the section Startup of both reports.",
    );
    has(&worse, "settling time");
    has(&worse, "| Load settled after | later by at least 20 s |");
    assert_eq!(
        settled(&same),
        "| Load settled after | 60 s | 79 s | +19.0 s | 20 s | ✔ ok |"
    );
    assert!(settled(&better).ends_with("| ✔ better |"), "{better}");
}

#[test]
fn a_settling_time_known_only_as_a_bound_is_compared_as_a_range() {
    let idle = Recording::startup(50);
    let still_busy = busy_until(50, 999.0);
    // The same course, the second recording cut short 12 s after it became quiet.
    let course = |count| busy_until(count, 188.0);
    let mut later_start = Recording::startup(50);
    later_start.system.retain(|sample| sample.uptime >= 36.0);
    later_start.processes.retain(|(uptime, _)| *uptime >= 36.0);
    for (case, before, after, expected) in [
        (
            "62 s against at least",
            busy_until(50, 60.0),
            still_busy,
            "| 60 s | at least 216 s | – | 20 s | ⚠ worse |",
        ),
        (
            "at most against 16 s more",
            Recording::startup(50),
            busy_until(50, 36.0),
            "| at most 20 s | 36 s | – | 20 s | – not compared |",
        ),
        (
            "at most against 24 s more",
            idle,
            busy_until(50, 44.0),
            "| at most 20 s | 44 s | – | 20 s | ⚠ worse |",
        ),
        (
            "both already settled",
            Recording::startup(50),
            later_start,
            "| at most 20 s | at most 36 s | – | 20 s | ✔ ok |",
        ),
        (
            "cut short",
            course(51),
            course(46),
            "| 188 s | at least 188 s | – | 20 s | – not compared |",
        ),
        (
            "both not settled",
            busy_until(50, 999.0),
            busy_until(50, 999.0),
            "| at least 216 s | at least 216 s | – | 20 s | – not compared |",
        ),
    ] {
        let text = compared(&before, &after);

        assert_eq!(
            settled(&text),
            format!("| Load settled after {expected}"),
            "{case}"
        );
        if expected.ends_with("not compared |") {
            has(&text, "Not compared: settling time");
        }
        // A figure that is not compared makes no outcome `Unclear`, and no finding.
        if case == "both not settled" {
            assert_eq!(verdict(&text), NOTHING, "{text}");
        }
        assert_eq!(
            text.contains("The load settles"),
            expected.ends_with("worse |"),
            "{case}: {text}"
        );
    }
}

#[test]
fn time_without_samples_does_not_prove_a_later_settling() {
    // No sample between 40 and 80 s.
    let with_gap = |mut recording: Recording| {
        recording
            .system
            .retain(|sample| sample.uptime <= 40.0 || sample.uptime >= 80.0);
        recording
    };
    let idle = || Recording::startup(50);
    let short = |from: f64, to: f64| {
        let mut recording = idle();
        recording
            .system
            .retain(|sample| sample.uptime >= from && sample.uptime <= to);
        recording
            .processes
            .retain(|(uptime, _)| *uptime >= from && *uptime <= to);
        recording.system.last_mut().expect("a sample").uptime = to;
        recording
    };
    for (case, before, after, expected) in [
        (
            "idle with a gap",
            idle(),
            with_gap(idle()),
            "| at most 20 s | at most 80 s | – | 20 s | – not compared |",
        ),
        (
            "the same the other way round",
            with_gap(idle()),
            idle(),
            "| at most 80 s | at most 20 s | – | 20 s | – not compared |",
        ),
        (
            "busy before the gap",
            idle(),
            with_gap(busy_until(50, 40.0)),
            "| at most 20 s | 40 to 80 s | – | 20 s | ⚠ worse |",
        ),
        (
            "idle for less than 30 s",
            short(20.0, 50.0),
            short(100.0, 128.0),
            "| at most 20 s | – | – | 20 s | – not compared |",
        ),
    ] {
        let text = compared(&before, &after);

        assert_eq!(
            settled(&text),
            format!("| Load settled after {expected}"),
            "{case}"
        );
    }
}

#[test]
fn recordings_that_are_no_startups_have_no_settling_time() {
    let text = compared(&Recording::idle(50), &Recording::idle(50));

    assert!(!text.contains("settl"), "{text}");
}
