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
            "CPU load at or above 80 % for 44 s",
            "Swap use grew by 127.1 MB",
            "`media_server` and `nav_engine` use 71.9 % of the CPU time of all processes",
        ],
        "{report}"
    );
    for text in [
        "600 s · 4 cores",
        "Mean CPU load 40.0 %, lowest available memory 3045.3 MB (79.3 %)",
        "+85.2 MB in 10 minutes",
        "+24.5 MB in 10 minutes, 2.5 MB/min",
        "Highest 91.0 % at 356 s",
        "| 1.4 % (limit 10 %) | 2 (processes) |",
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
        "Mean CPU load 41.1 %, lowest available memory 3205.2 MB (83.5 %)",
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
        [
            RESTARTED,
            "`b` and `a` use 100.0 % of the CPU time of all processes"
        ]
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

    assert_eq!(verdict(&report(&recording)), "**⚠ Needs attention**");
}

const RESTARTED: &str = "The device restarted during the recording";

/// The last line of a log that names the restart, as `recorder` writes it.
const LOST_BY_RESTART: &str =
    "ERROR    Recording failed: the device restarted while the connection was lost";

/// Appends a CPU and memory sample of another start of the device.
fn restart(recording: &mut Recording) {
    let mut after = recording.system[0];
    after.uptime = 10.0;
    recording.system.push(after);
}

#[test]
fn a_restart_is_a_finding_said_once_with_a_row_in_health() {
    let by_uptime = {
        let mut recording = Recording::idle(20);
        restart(&mut recording);
        recording
    };
    let by_log = {
        let mut recording = Recording::idle(20);
        recording.log = vec![LOST_BY_RESTART.to_owned()];
        recording
    };
    let other_failure = {
        let mut recording = Recording::idle(20);
        restart(&mut recording);
        recording.log = vec!["ERROR    Recording failed: interrupted by SIGINT".to_owned()];
        recording
    };
    let critical = {
        let mut recording = Recording::idle(20);
        recording.system[5].available = 40_000;
        recording.log = vec![LOST_BY_RESTART.to_owned()];
        recording
    };

    for (case, recording, expected, sentence, first) in [
        (
            "by uptime",
            by_uptime,
            "**⚠ Needs attention**",
            "** — The device restarted during the recording. No limit is exceeded.",
            &[RESTARTED][..],
        ),
        (
            "by log",
            by_log,
            "**⚠ Needs attention**",
            "** — The device restarted during the recording. No limit is exceeded.",
            &[RESTARTED],
        ),
        (
            "with another failure",
            other_failure,
            "**⚠ Needs attention**",
            "** — The device restarted during the recording. The recording failed. No limit",
            &[RESTARTED, "The recording failed"],
        ),
        (
            "with critical memory",
            critical,
            "**✖ Unhealthy**",
            "** — The device restarted during the recording. Exceeded: memory short.",
            &["Available memory fell to 4.0 %", RESTARTED],
        ),
    ] {
        let report = report(&recording);

        assert_eq!(verdict(&report), expected, "{case}\n{report}");
        has(&report, sentence);
        let titles = findings(&report);
        assert_eq!(titles.get(..first.len()), Some(first), "{case}\n{report}");
        let failed = titles.contains(&"The recording failed");
        assert_eq!(failed, first.contains(&"The recording failed"), "{case}");
        has(
            &report,
            "Last sample before it at 76 s; only what came before counts. Next: look for the \
             cause in the log of the device.",
        );
        has(
            &report,
            "| Restart | restarted | none allowed | ⚠ restarted |",
        );
        has(
            &report,
            "- what came after a restart: the device restarted during the recording",
        );
    }
    has(
        &report(&Recording::idle(20)),
        "| Restart | none | none allowed | ✔ ok |",
    );
}

#[test]
fn a_restart_that_may_be_unseen_is_not_checked() {
    let failed = |log: &str| {
        let mut recording = Recording::idle(20);
        recording.log = vec![log.to_owned()];
        recording
    };
    let mut restarted = failed("ERROR    Recording failed: connection lost");
    restart(&mut restarted);

    for (case, recording, row) in [
        (
            "lost connection",
            failed("ERROR    Recording failed: connection lost"),
            "| Restart | – | none allowed | – not checked |",
        ),
        (
            "incomplete",
            failed("INFO     Marker: Test_Main"),
            "| Restart | – | none allowed | – not checked |",
        ),
        (
            "failed after a restart",
            restarted,
            "| Restart | restarted | none allowed | ⚠ restarted |",
        ),
    ] {
        let report = report(&recording);

        has(&report, row);
        let sentence = report
            .lines()
            .find(|line| line.contains("** — "))
            .expect("a verdict");
        assert!(
            !sentence.to_lowercase().contains("not checked: restart"),
            "{case}\n{report}"
        );
    }
}

#[test]
fn the_time_of_a_restart_is_that_of_the_earliest_file() {
    let mut recording = Recording::idle(61);
    restart(&mut recording);
    recording.processes.truncate(11);
    recording
        .processes
        .push((30.0, vec![task(1, "init", 5, 10)]));

    has(&report(&recording), "Last sample before it at 200 s;");
}

/// Short memory at 200 s. `a` is the largest until it ends after 200 s; `d` grows most.
fn short_memory() -> Recording {
    let mut recording = Recording::idle(101);
    recording.page_kb = Some(1024);
    recording.system[50].available = 150_000;
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        *tasks = vec![
            task(2, "b", 0, 200),
            task(3, "c", 0, 100),
            task(4, "d", 0, 10 + 5 * i as u64),
        ];
        if i <= 10 {
            tasks.push(task(5, "a", 0, 300));
        }
    }
    recording
}

#[test]
fn short_memory_names_the_largest_processes_of_that_time() {
    let at_200 = short_memory();
    let mut unreadable = short_memory();
    for task in &mut unreadable.processes[10].1 {
        task.rss = "?".to_owned();
    }
    let mut early = short_memory();
    early.system[50].available = 500_000;
    early.system[0].available = 150_000;
    for task in &mut early.processes[0].1 {
        task.rss = "?".to_owned();
    }

    for (recording, expected) in [
        (
            at_200,
            "at 200 s. Largest processes at 200 s: `a` 300.0 MB, `b` 200.0 MB, `c` 100.0 MB. \
             Next: start with them.",
        ),
        (
            unreadable,
            "at 200 s. Largest processes at 180 s: `a` 300.0 MB, `b` 200.0 MB, `c` 100.0 MB.",
        ),
        (
            early,
            "at 0 s. Largest processes at 20 s: `a` 300.0 MB, `b` 200.0 MB, `c` 100.0 MB.",
        ),
    ] {
        has(&report(&recording), expected);
    }
}

#[test]
fn short_memory_with_one_or_no_known_process() {
    let mut one = Recording::idle(20);
    one.page_kb = Some(1024);
    one.system[5].available = 150_000;
    let mut none = Recording::idle(20);
    none.page_kb = None;
    none.system[5].available = 150_000;

    has(
        &report(&one),
        "Largest process at 20 s: `init` 10.0 MB. Next: start with it.",
    );
    has(
        &report(&none),
        "at 20 s. Which process held the most is not known, see Not in this report.",
    );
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

/// The lines of the list of the section `Startup`.
fn startup_list(report: &str) -> Vec<&str> {
    section(report, "Startup")
        .into_iter()
        .filter(|line| line.starts_with("- "))
        .collect()
}

#[test]
fn the_startup_example_says_how_the_startup_went() {
    let copy = copy_of("startup");

    let report = report_of(copy.path());

    has(&report, "The load settled 57 s after the start.");
    assert_eq!(
        startup_list(&report),
        [
            "- The recording began 13 s after the start of the device; what came before is not in \
             it.",
            "- Settled after 57 s: from then on the load stayed below 50 % for at least 30 s.",
            "- Of the processes below, `ota_agent` started last, after 72 s.",
        ]
    );
    let rows: Vec<&str> = section(&report, "Startup")
        .into_iter()
        .filter(|line| line.starts_with('|'))
        .collect();
    assert_eq!(rows.len(), 12, "{report}");
    assert_eq!(
        rows[0],
        "| Program | PID | Started after | CPU time until 43 s | CPU time until 103 s |"
    );
    assert_eq!(rows[2], "| `nav_engine` | 561 | 34 s | 16.6 s | 57.5 s |");
    assert_eq!(rows[5], "| `ota_agent` | 702 | 72 s | – | 15.6 s |");
    has(
        &report,
        "CPU time after the last process sample of the first 60 and 120 s is not counted. \
         Processes that ended between two samples are not listed.",
    );
    has(&report, "`KPI_StartupTop_60.txt`");
    let order: Vec<usize> = ["### Health", "### Startup", "### Processes by CPU"]
        .map(|heading| report.find(heading).expect(heading))
        .into();
    assert!(order.is_sorted(), "{report}");
    assert!(!report.contains("settled_load_percent"), "{report}");
}

#[test]
fn a_recording_that_is_no_startup_says_nothing_of_one() {
    let copy = copy_of("load");

    let report = report_of(copy.path());

    for word in ["Startup", "startup", "settl"] {
        assert!(!report.contains(word), "{word}\n{report}");
    }
}

#[test]
fn a_startup_part_without_samples_is_named_with_the_reason() {
    let mut without_cpu = Recording::startup(30);
    without_cpu.system.truncate(1);
    let mut late_processes = Recording::startup(40);
    late_processes
        .processes
        .retain(|(uptime, _)| *uptime > 120.0);

    let (without_cpu, late_processes) = (report(&without_cpu), report(&late_processes));

    has(
        &without_cpu,
        "- settling time: `sysStat.csv` holds no sample, or only one, or its counters did not grow",
    );
    assert!(!without_cpu.contains("load had"), "{without_cpu}");
    assert_eq!(startup_list(&without_cpu).len(), 2, "{without_cpu}");
    has(
        &late_processes,
        "- processes of the startup: no process sample in the first 120 s of uptime",
    );
    has(
        &late_processes,
        "The load had settled before the recording began",
    );
    assert_eq!(startup_list(&late_processes).len(), 2, "{late_processes}");
    assert!(
        !late_processes.contains("Started after"),
        "{late_processes}"
    );
}

#[test]
fn a_load_that_did_not_settle_is_named_with_the_reason() {
    let still_busy = Recording::startup(30).busy_where(|_| true);
    let quiet_for_20_s = Recording::startup(30).busy_where(|uptime| uptime <= 116.0);
    let quiet_but_short = Recording::startup(6);
    let mut far_apart = Recording::startup(4);
    for (i, sample) in far_apart.system.iter_mut().enumerate() {
        sample.uptime = 20.0 + 40.0 * i as f64;
    }
    for (recording, expected) in [
        (
            still_busy,
            "- Not settled by 136 s: the load was at or above 50 % until 136 s, and less than 30 s \
             were recorded after that.",
        ),
        (
            quiet_for_20_s,
            "- Not settled by 136 s: the load was at or above 50 % until 116 s, and less than 30 s \
             were recorded after that.",
        ),
        (
            quiet_but_short,
            "- Not settled by 40 s: less than 30 s were recorded.",
        ),
        (
            far_apart,
            "- Not settled by 140 s: samples are more than 30 s apart.",
        ),
    ] {
        let report = report(&recording);

        assert!(
            startup_list(&report).contains(&expected),
            "{expected}\n{report}"
        );
    }
}

#[test]
fn a_gap_of_more_than_30_s_proves_nothing() {
    let mut recording = Recording::startup(30);
    recording
        .system
        .retain(|sample| sample.uptime <= 40.0 || sample.uptime >= 80.0);

    let report = report(&recording);

    has(&report, "- Settled after 80 s: ");
}

#[test]
fn a_busy_phase_after_the_settling_time_is_named() {
    let recording = Recording::startup(40)
        .busy_where(|uptime| uptime <= 40.0 || (uptime > 100.0 && uptime <= 124.0));

    let report = report(&recording);

    has(&report, "- Settled after 40 s: ");
    has(
        &report,
        "- Later it was at or above 50 % again, first at 104 s, for 24 s in all.",
    );
}

#[test]
fn one_column_of_cpu_time_without_an_earlier_sample() {
    // No process sample in the first 60 s, and only one in the first 60 and 120 s.
    let mut late = Recording::startup(30);
    late.processes.retain(|(uptime, _)| *uptime > 60.0);
    let mut single = Recording::startup(30);
    single.processes.truncate(1);
    for (recording, header) in [
        (
            late,
            "| Program | PID | Started after | CPU time until 120 s |",
        ),
        (
            single,
            "| Program | PID | Started after | CPU time until 20 s |",
        ),
    ] {
        let report = report(&recording);

        has(&report, header);
        has(&report, "| `init` | 1 | 0 s | 0.1 s |");
    }
}

#[test]
fn only_the_startup_before_a_restart_counts() {
    let mut recording = Recording::startup(25);
    let mut after = recording.system[0];
    (after.uptime, after.load) = (10.0, 90.0);
    recording.system.push(after);
    after.uptime = 50.0;
    recording.system.push(after);
    recording
        .processes
        .push((50.0, vec![task(9, "reborn", 9_000, 10)]));

    let report = report(&recording);

    has(
        &report,
        "The load had settled before the recording began, 20 s after the start.",
    );
    assert!(!report.contains("Later it was"), "{report}");
    assert!(
        !section(&report, "Startup").join("\n").contains("reborn"),
        "{report}"
    );
}
