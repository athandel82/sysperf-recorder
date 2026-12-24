//! `report.md` of the examples, of failed, interrupted and partial recordings and with hostile
//! names. It carries no requirement link.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::support;

use support::report::{ENDED, Recording, findings, report_of, section, task, top_output, verdict};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
}

/// A copy of the recording of an example, without what `summary` wrote.
fn copy_of(name: &str) -> TempDir {
    let copy = TempDir::new().expect("a temporary directory");
    for file in [
        "sysStat.csv",
        "sysMem.csv",
        "sysProc.csv",
        "sysSmaps.csv",
        "testinfo.yaml",
        "test.log",
    ] {
        fs::copy(example(name).join(file), copy.path().join(file)).expect("a recording file");
    }
    copy
}

fn has(report: &str, text: &str) {
    assert!(report.contains(text), "{text}\n{report}");
}

#[test]
fn the_load_example_has_the_expected_figures_and_findings() {
    let copy = copy_of("load");

    let report = report_of(copy.path());

    assert_eq!(verdict(&report), "**⚠ Needs attention**", "{report}");
    assert_eq!(
        findings(&report),
        [
            "`media_server` keeps growing: suspected leak",
            "`nav_engine` keeps growing: suspected leak",
            "CPU load at or above 80 % for 48 s",
            "Swap use grew by 127.0 MB",
            "`media_server` and `nav_engine` use 71.4 % of the CPU time of all processes",
        ],
        "{report}"
    );
    for text in [
        "600 s · 4 cores",
        "Mean CPU load 44.7 %, lowest available memory 1588.5 MB (41.4 %)",
        "+85.2 MB in 10 minutes",
        "+24.5 MB in 10 minutes, 2.0 MB/min",
        "Highest 85.3 % at 344 s",
        "| 1.3 % (limit 10 %) | 2 (processes) |",
    ] {
        has(&report, text);
    }
}

#[test]
fn the_startup_example_is_healthy_and_judges_no_leak() {
    let copy = copy_of("startup");

    let report = report_of(copy.path());

    assert_eq!(verdict(&report), "**✔ Healthy**", "{report}");
    has(
        &report,
        "Mean CPU load 45.9 %, lowest available memory 2768.3 MB (72.1 %)",
    );
    has(
        &report,
        "- suspected leaks: fewer than 10 process samples after the first 120 s of uptime",
    );
    has(&report, "`KPI_StartupTop_60.txt`");
}

#[test]
fn the_other_files_of_the_examples_are_as_committed() {
    for name in ["load", "startup"] {
        let copy = copy_of(name);

        report_of(copy.path());

        for entry in fs::read_dir(example(name)).expect("the example") {
            let file = entry.expect("an entry").file_name();
            let read = |directory: &Path| fs::read(directory.join(&file)).expect("a file");
            assert_eq!(read(copy.path()), read(&example(name)), "{name}/{file:?}");
        }
    }
}

/// The report of `recording`, written into a new directory.
fn report(recording: &Recording) -> String {
    let dir = TempDir::new().expect("temporary directory");
    recording.report(dir.path())
}

#[test]
fn a_recording_that_did_not_end_well_has_a_report_with_the_cause() {
    for (case, log, expected, finding) in [
        (
            "failed",
            "ERROR    Recording failed: root@device: connection lost",
            "The recording failed. No limit is exceeded.",
            "The recording failed",
        ),
        (
            "interrupted",
            "ERROR    Recording failed: interrupted by SIGINT",
            "The recording failed.",
            "The recording failed",
        ),
        (
            "no end",
            "INFO     Marker: Test_Main",
            "The recording is incomplete.",
            "The recording is incomplete",
        ),
    ] {
        let mut recording = Recording::idle(20);
        recording.log = vec![log.to_owned()];

        let report = report(&recording);

        assert_eq!(verdict(&report), "**? Unclear**", "{case}");
        has(&report, expected);
        assert_eq!(findings(&report).first(), Some(&finding), "{case}");
    }
}

#[test]
fn a_partial_recording_has_a_report_that_says_what_is_missing() {
    let mut one_sample = Recording::idle(1);
    one_sample.processes.truncate(1);
    let mut no_memory = Recording::idle(20);
    no_memory.system.clear();
    for (case, recording, missing, checked) in [
        (
            "one sample of each",
            one_sample,
            "- process loads and their chart, memory growth and the chart of the process memory: only one process sample",
            "**? Unclear**",
        ),
        (
            "no CPU and memory sample",
            no_memory,
            "- available memory and its chart, swap: `sysMem.csv` holds no sample",
            "**? Unclear**",
        ),
    ] {
        let report = report(&recording);

        assert_eq!(verdict(&report), checked, "{case}\n{report}");
        has(&report, missing);
    }
}

#[test]
fn a_failed_command_shows_its_status_and_no_more() {
    for status in ["exit status: 1", "signal: 9 (SIGKILL)"] {
        let mut recording = Recording::idle(20);
        recording.log = vec![format!(
            "ERROR    Recording failed: adb device: command failed ({status}): /opt/app \
             --password=secret"
        )];

        let report = report(&recording);

        let cut = format!("adb device: command failed ({status}); see test.log");
        has(&report, &format!("`{cut}`. Next:"));
        has(&report, &format!("ERROR    Recording failed: {cut}`"));
        assert!(!report.contains("secret"), "{report}");
    }
}

#[test]
fn a_failure_text_from_the_device_or_adb_is_not_shown() {
    for (cause, cut) in [
        (
            "adb device: cannot connect: /opt/app --password=secret",
            "adb device: cannot connect; see test.log",
        ),
        (
            "unexpected /proc data: expected a process line, found '/opt/app --password=secret'",
            "unexpected /proc data: expected a process line; see test.log",
        ),
        (
            "unexpected uptime of the device: expected the uptime and the idle time, found \
             '--password=secret'",
            "unexpected uptime of the device: expected the uptime and the idle time; see test.log",
        ),
    ] {
        let mut recording = Recording::idle(20);
        recording.log = vec![
            format!("WARNING  Connection lost, connecting again: {cause}"),
            format!("ERROR    Recording failed: {cause}"),
        ];

        let report = report(&recording);

        has(&report, &format!("`{cut}`. Next:"));
        has(&report, &format!("ERROR    Recording failed: {cut}`"));
        has(&report, &format!("connecting again: {cut}`"));
        assert!(!report.contains("secret"), "{report}");
    }
}

#[test]
fn only_the_rows_before_a_restart_count() {
    let mut recording = Recording::idle(20);
    recording.processes = vec![
        (1000.0, vec![task(1, "a", 0, 100), task(2, "b", 0, 100)]),
        (1020.0, vec![task(1, "a", 100, 100), task(2, "b", 300, 100)]),
        // Another start of the device
        (30.0, vec![task(1, "a", 90_000, 90_000)]),
    ];
    recording.log = vec![ENDED.to_owned()];

    let report = report(&recording);

    has(
        &report,
        "- what came after a restart: the device restarted during the recording",
    );
    assert_eq!(
        findings(&report),
        ["`b` and `a` use 100.0 % of the CPU time of all processes"]
    );
    has(&report, "| `a` | 1 | 0.4 | 0.4 | +0.0 |");
}

#[test]
fn the_share_of_the_busiest_two_is_of_all_processes() {
    let mut recording = Recording::idle(20);
    recording.processes = [0, 1]
        .map(|i| {
            let tasks = (1..=25)
                .map(|pid| task(pid, &format!("p{pid}"), i * 100, 10))
                .collect();
            (1000.0 + 20.0 * i as f64, tasks)
        })
        .into();

    let report = report(&recording);

    // 2 of 25 equal processes
    assert_eq!(
        findings(&report),
        ["`p1` and `p2` use 8.0 % of the CPU time of all processes"]
    );
    let rows = section(&report, "Processes by CPU");
    assert_eq!(
        rows.iter().filter(|line| line.starts_with("| `")).count(),
        20
    );
    assert_eq!(rows.last(), Some(&"5 more processes are left out."));
}

#[test]
fn text_from_the_device_is_no_markup() {
    let mut recording = Recording::idle(20);
    let names = ["a|b", "a`b", "<img>", "[x](y)", "&"];
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        *tasks = names
            .iter()
            .zip(1..)
            .map(|(name, pid)| task(pid, name, 100 * i as u64, 10))
            .collect();
    }
    recording.log = vec!["ERROR    Recording failed: **bad** <b> `x`".to_owned()];

    let report = report(&recording);

    for name in ["`a\\|b`", "`a'b`", "`<img>`", "`[x](y)`", "`&`"] {
        has(&report, &format!("| {name} |"));
    }
    has(&report, "`**bad** <b> 'x'`");
}

#[test]
fn what_only_the_report_needs_does_not_fail_a_summary() {
    let mut recording = Recording::idle(20);
    for (_, tasks) in &mut recording.processes {
        tasks[0].rss = "1.5".to_owned();
    }
    let dir = TempDir::new().expect("temporary directory");
    recording.write(dir.path());
    fs::remove_file(dir.path().join("testinfo.yaml")).expect("own directory");

    let report = report_of(dir.path());

    has(
        &report,
        "- process memory and its chart, suspected leaks: `sysProc.csv` holds no readable `rss`",
    );
    has(
        &report,
        "- no baseline: testinfo.yaml is missing or not readable",
    );
    assert!(!report.contains("Baseline"), "{report}");
}

#[test]
fn an_idle_device_has_no_second_of_high_load() {
    has(&report(&Recording::idle(20)), "| CPU load high | 0 s at");
}

#[test]
fn swap_space_added_during_the_recording_counts() {
    let mut recording = Recording::idle(20);
    recording.system[19].swap = 102_400;
    let dir = TempDir::new().expect("temporary directory");
    recording.write(dir.path());
    let file = dir.path().join("sysMem.csv");
    let text = fs::read_to_string(&file).expect("own file");
    // The first sample is from before `swapon`.
    fs::write(&file, text.replacen(";500000;500000\n", ";0;0\n", 1)).expect("own file");

    has(&report_of(dir.path()), "| Swap grows | +100.0 MB |");
}

#[test]
fn a_leak_is_judged_from_10_samples_after_120_s_of_uptime() {
    for (count, figure) in [(15, "–"), (16, "1 process")] {
        let mut recording = Recording::idle(20);
        // The seventh sample is the first one at 120 s or later.
        recording.processes = (0..count)
            .map(|i| (20.0 * i as f64, vec![task(1, "a", 0, 1000 * i)]))
            .collect();

        has(
            &report(&recording),
            &format!("| Suspected leak | {figure} |"),
        );
    }
}

#[test]
fn cpu_and_memory_samples_after_a_restart_do_not_count() {
    let mut recording = Recording::idle(20);
    let mut after = recording.system[0];
    (after.uptime, after.load, after.available) = (1070.0, 100.0, 10_000);
    recording.system.push(after);
    after.uptime = 1110.0;
    recording.system.push(after);

    assert_eq!(verdict(&report(&recording)), "**✔ Healthy**");
}

/// The charts in `directory`, by the name after `report-`.
fn charts(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .expect("the result directory")
        .filter_map(|entry| {
            let name = entry.expect("an entry").file_name().into_string();
            let name = name.expect("a UTF-8 name");
            Some(name.strip_prefix("report-")?.to_owned())
        })
        .collect();
    names.sort();
    names
}

#[test]
fn a_missing_chart_is_named_with_the_reason_and_has_no_file() {
    let mut one_sample = Recording::idle(20);
    one_sample.processes.truncate(1);
    let mut no_memory = Recording::idle(20);
    no_memory.page_kb = None;
    let mut no_processes = Recording::idle(20);
    no_processes.processes.clear();
    let mut no_system = Recording::idle(20);
    no_system.system.clear();
    let mut no_time = Recording::idle(20);
    for (_, tasks) in &mut no_time.processes {
        tasks[0].ticks = 0;
    }
    let all = [
        "cpu-load.svg",
        "memory-available.svg",
        "process-cpu.svg",
        "process-memory.svg",
    ];
    // Ticks of the idle process stay the same
    let mut busy = Recording::idle(20);
    for (i, (_, tasks)) in busy.processes.iter_mut().enumerate() {
        tasks[0].ticks = 100 * i as u64;
    }

    for (case, recording, written, missing) in [
        ("all", busy, &all[..], &[][..]),
        (
            "one process sample",
            one_sample,
            &all[..2],
            &[
                "process loads and their chart, memory growth and the chart of the process memory: \
               only one process sample",
            ],
        ),
        (
            "no CPU time",
            no_time,
            &["cpu-load.svg", "memory-available.svg", "process-memory.svg"],
            &["chart of the process load: no process used CPU time"],
        ),
        (
            "no process memory",
            no_memory,
            &["cpu-load.svg", "memory-available.svg"],
            &[
                "chart of the process load: no process used CPU time",
                "process memory and its chart, suspected leaks: the page size",
            ],
        ),
        (
            "no process sample",
            no_processes,
            &all[..2],
            &["process load and its chart, process memory and its chart, suspected leaks:"],
        ),
        (
            "no CPU and memory sample",
            no_system,
            &["process-memory.svg"],
            &[
                "CPU load and its chart, disk wait:",
                "available memory and its chart, swap:",
            ],
        ),
    ] {
        let dir = TempDir::new().expect("temporary directory");

        let report = recording.report(dir.path());

        assert_eq!(charts(dir.path()), written, "{case}\n{report}");
        assert_eq!(report.matches("](report-").count(), written.len(), "{case}");
        for line in missing {
            has(&report, &format!("- {line}"));
        }
    }
}

#[test]
fn a_name_from_the_device_is_no_markup_in_a_chart() {
    let mut recording = Recording::idle(20);
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        let ticks = 100 * i as u64;
        *tasks = vec![
            task(1, "<img>&\"'", 2 * ticks, 20),
            task(2, "a\u{1}b", ticks, 10),
        ];
    }
    let dir = TempDir::new().expect("temporary directory");

    recording.report(dir.path());

    for name in ["report-process-cpu.svg", "report-process-memory.svg"] {
        let svg = fs::read_to_string(dir.path().join(name)).expect("a chart");
        has(&svg, "&lt;img&gt;&amp;&quot;&apos;");
        has(&svg, ">a_b</text>");
        assert!(!svg.contains("<img>") && !svg.contains('\u{1}'), "{svg}");
    }
}

#[test]
fn a_chart_of_an_earlier_summary_is_removed() {
    let dir = TempDir::new().expect("temporary directory");
    Recording::idle(20).report(dir.path());
    assert!(dir.path().join("report-cpu-load.svg").exists());
    let mut recording = Recording::idle(20);
    recording.system.clear();

    recording.report(dir.path());

    assert_eq!(charts(dir.path()), ["process-memory.svg"]);
}

#[test]
fn no_argument_of_a_command_line_of_top_is_passed_on() {
    let mut recording = Recording::idle(20);
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        *tasks = vec![task(1, "init", 100 * i as u64, 10)];
    }
    let dir = TempDir::new().expect("temporary directory");
    recording.write(dir.path());
    // Process 7 is not in sysProc.csv and its command line begins with the password.
    let top = top_output(1024.0, true, 40, &[(1, 30), (7, 20)])
        .replace("/usr/bin/cmd1\n", "init --password=secret\n")
        .replace("/usr/bin/cmd7\n", "secret --password=secret\n");
    fs::write(dir.path().join("top.txt"), top).expect("own directory");

    let report = report_of(dir.path());

    has(&report, "| `init` | 1 | 30.0 | 2.0 |");
    has(&report, "| – | 7 | 20.0 | 2.0 | – |");
    assert!(!report.contains("secret"), "{report}");
    for name in charts(dir.path()) {
        let svg = fs::read_to_string(dir.path().join(format!("report-{name}"))).expect("a chart");
        assert!(!svg.contains("secret"), "{svg}");
    }
}

#[test]
fn an_output_of_top_that_shows_nothing_is_named_with_the_reason() {
    let without_cpu = "=== 00:16:44\nCPU:  1% usr 99% idle\n  PID  PPID USER  STAT  VSZ %VSZ COMMAND\n\n\
                       CPU:  1% usr 99% idle\n  PID  PPID USER  STAT  VSZ %VSZ COMMAND\n    1     0 root  S  1024  2% init\n";
    for (content, reason) in [
        (
            Some(without_cpu.as_bytes()),
            "the `top` of the device prints no `%CPU` (BusyBox built without it)",
        ),
        (
            Some(&b"=== 00:16:44\n\xff\x00 PID COMMAND\nnonsense\n"[..]),
            "no output of `top.txt` was understood; the file holds what the device printed",
        ),
        (Some(&b""[..]), "`top.txt` is empty or cannot be read"),
        // A directory cannot be read as a file.
        (None, "`top.txt` is empty or cannot be read"),
    ] {
        let dir = TempDir::new().expect("temporary directory");
        Recording::idle(20).write(dir.path());
        let top = dir.path().join("top.txt");
        match content {
            Some(content) => fs::write(top, content).expect("own directory"),
            None => fs::create_dir(top).expect("own directory"),
        }

        let report = report_of(dir.path());

        has(&report, &format!("- output of `top`: {reason}"));
        assert!(section(&report, "top").is_empty(), "{report}");
    }
}
