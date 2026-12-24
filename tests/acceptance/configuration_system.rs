//! Acceptance tests of the configuration file.

use std::cell::RefCell;
use std::fs;

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

use crate::compare_support::{AT_THE_LIMITS, compare_of, pair, table_row};
use crate::support;

use support::report::{Recording, report_of, section, verdict};
use support::{FakeClock, FakeDevice, directories, run_args, run_config, sample};

fn fake(_: &Host) -> Result<Box<dyn DeviceConnection>, ConnectionError> {
    Ok(Box::new(FakeDevice::new([sample()])))
}

/// @verifies: REQ-CFG-001 -- asserts response "take the connection type and the parent directory of
/// the results from the configuration file"
///
/// STATEMENT: The configuration shall take the connection type and the parent directory of the
/// results from the configuration file.
#[test]
fn req_req_cfg_001_settings_from_the_file() {
    type Expected = fn(&Host) -> bool;
    let cases: [(&str, Expected); 2] = [
        ("local", |host| matches!(host, Host::Local)),
        ("ssh\n  username: tester", |host| {
            matches!(host, Host::Ssh(_))
        }),
    ];
    for (connection, expected) in cases {
        // Given: a file that names a connection type and a result directory
        let dir = TempDir::new().expect("temporary directory");
        let parent = dir.path().join("elsewhere/results");
        let config = format!(
            "host:\n  connection: {connection}\nresult_dir: {}\n",
            parent.display()
        );

        // When: a recording is made with it
        let used = RefCell::new(None);
        let connect = |host: &Host| {
            used.replace(Some(host.clone()));
            fake(host)
        };
        let args = ["test", "base_load", "-t", "1"];
        let outcome = run_config(dir.path(), &config, &args, &connect, &FakeClock::new());

        // Then: that type of connection is used, and the result lies in that directory
        let host = used.take().expect("a connection");
        assert!(expected(&host), "{connection}: {host:?}");
        let results = directories(&parent);
        assert_eq!(results.len(), 1, "{}", outcome.err);
        assert_eq!(outcome.out, format!("{}\n", results[0].display()));
    }
}

/// @verifies: REQ-CFG-002 -- trigger "the configuration file is missing or invalid", asserts
/// response "an error naming the file and the cause"
///
/// STATEMENT: If the configuration file is missing or invalid, the configuration shall fail with
/// an error naming the file and the cause.
#[test]
fn req_req_cfg_002_invalid_configuration() {
    // Given: a missing file and files that are invalid, each with the cause to be named
    let cases: [(Option<&str>, &str); 8] = [
        (None, "No such file"),
        (Some("host: [\n"), "line"),
        (
            Some("host:\n  connection: local\nresult_dri: x\n"),
            "result_dri",
        ),
        (Some("result_dir: x\n"), "host"),
        (Some("host:\n  connection: telnet\n"), "telnet"),
        (Some("host: {}\n"), "username"),
        (
            Some("host:\n  name: ''\n  username: tester\n"),
            "host.name is empty",
        ),
        (
            Some("host:\n  connection: local\nresult_dir: ''\n"),
            "result_dir is empty",
        ),
    ];
    for (config, cause) in cases {
        let dir = TempDir::new().expect("temporary directory");

        // When: the test command is given with it
        let (code, err) = match config {
            Some(config) => {
                let args = ["test", "base_load", "-t", "1"];
                let outcome = run_config(dir.path(), config, &args, &fake, &FakeClock::new());
                assert!(outcome.results.is_empty(), "{config}");
                (outcome.code, outcome.err)
            }
            None => {
                let file = dir.path().join("config.yaml").display().to_string();
                let args = ["test", "base_load", "-c", &file];
                let (code, _, err) = run_args(&args, &fake, &FakeClock::new());
                (code, err)
            }
        };

        // Then: it fails with the file and the cause on one line
        let file = dir.path().join("config.yaml").display().to_string();
        assert_eq!(code, 1, "{config:?}");
        assert_eq!(err.lines().count(), 1, "{err}");
        assert!(err.contains(&file) && err.contains(cause), "{cause}: {err}");
    }
}

/// @verifies: REQ-CFG-003 -- asserts response "take the report limits from the configuration file"
///
/// STATEMENT: The configuration shall take the report limits from the configuration file.
#[test]
fn req_req_cfg_003_report_limits() {
    // Given: a recording with load 50 %, disk wait 5 %, 30 % of the memory available, 20 MB more
    // swap and a process that grows by 0.25 MB every 20 s, below the default limits
    let dir = TempDir::new().expect("temporary directory");
    let mut recording = Recording::idle(101);
    for sample in &mut recording.system {
        sample.load = 50.0;
        sample.iowait = 5.0;
        sample.available = 300_000;
    }
    recording.system[100].swap = 20_480;
    for (i, (_, tasks)) in recording.processes.iter_mut().enumerate() {
        tasks[0].rss = (1000 + 64 * i as u64).to_string();
    }
    let result = dir.path().join("recording");
    recording.write(&result);
    let summarise = |limits: &str| {
        let file = dir.path().join("config.yaml");
        std::fs::write(
            &file,
            format!("host:\n  connection: local\nlimits:\n{limits}"),
        )
        .expect("writable test directory");
        let args = [
            "summary",
            "-c",
            file.to_str().expect("UTF-8 path"),
            result.to_str().expect("UTF-8 path"),
        ];
        let (code, _, err) = run_args(&args, &|_| panic!("no device"), &FakeClock::new());
        assert_eq!(code, 0, "{err}");
        std::fs::read_to_string(result.join("report.md")).expect("a report")
    };
    let default = report_of(&result);
    assert_eq!(verdict(&default), "**✔ Healthy**", "{default}");

    // When: each limit is changed in the file so that its check turns
    for (limits, expected) in [
        ("  cpu_load_percent: 50\n", "**⚠ Needs attention**"),
        (
            "  cpu_load_percent: 50\n  cpu_load_seconds: 401\n",
            "**✔ Healthy**",
        ),
        ("  memory_available_percent: 31\n", "**⚠ Needs attention**"),
        (
            "  memory_available_percent: 31\n  memory_critical_percent: 31\n",
            "**✖ Unhealthy**",
        ),
        ("  swap_growth_mb: 20\n", "**⚠ Needs attention**"),
        ("  disk_wait_percent: 5\n", "**⚠ Needs attention**"),
        (
            "  leak_growth_mb: 5\n  leak_growth_mb_per_minute: 0.5\n",
            "**⚠ Needs attention**",
        ),
        (
            "  leak_growth_mb: 5\n  leak_growth_mb_per_minute: 0.5\n  leak_rising_steps_percent: \
             100\n",
            "**⚠ Needs attention**",
        ),
    ] {
        let report = summarise(limits);

        // Then: the verdict and the limits used follow the file
        assert_eq!(verdict(&report), expected, "{limits}\n{report}");
        assert_ne!(
            section(&report, "Limits used"),
            section(&default, "Limits used"),
            "{limits}"
        );
    }
    // And without a file the defaults count again
    assert_eq!(report_of(&result), default);

    // And the load counts as settled below the value of the file
    let startup = dir.path().join("startup");
    let mut idle = Recording::startup(30);
    for sample in &mut idle.system {
        sample.load = 40.0;
    }
    idle.write(&startup);
    let file = dir.path().join("settled.yaml");
    std::fs::write(
        &file,
        "host:\n  connection: local\nlimits:\n  settled_load_percent: 30\n",
    )
    .expect("writable test directory");
    let config = file.to_str().expect("UTF-8 path");
    let directory = startup.to_str().expect("UTF-8 path");
    let default = report_of(&startup);
    assert!(default.contains("The load had settled before"), "{default}");
    let args = ["summary", "-c", config, directory];
    let (code, _, err) = run_args(&args, &|_| panic!("no device"), &FakeClock::new());
    assert_eq!(code, 0, "{err}");
    let report = std::fs::read_to_string(startup.join("report.md")).expect("a report");
    assert!(report.contains("The load had not settled by"), "{report}");

    // And a recording is judged by the limits of its configuration file
    let config = format!(
        "{}limits:\n  cpu_load_seconds: 7\n",
        support::local_config(dir.path())
    );
    let outcome = run_config(
        dir.path(),
        &config,
        &["test", "base_load", "-t", "1"],
        &fake,
        &FakeClock::new(),
    );
    let report = std::fs::read_to_string(outcome.result().join("report.md")).expect("a report");
    assert!(report.contains("add up to at least 7 s"), "{report}");
}

/// @verifies: REQ-CFG-004 -- asserts response "take the comparison limits from the configuration
///     file"
#[test]
fn the_comparison_limits_come_from_the_configuration_file() {
    let dir = TempDir::new().expect("a temporary directory");
    let (before, after) = pair(&AT_THE_LIMITS);
    let (first, second) = (dir.path().join("before"), dir.path().join("after"));
    before.write(&first);
    after.write(&second);
    let file = dir.path().join("config.yaml");
    let config = file.to_str().expect("UTF-8 path");

    let defaults = compare_of(&first, &second, &[]);

    for (key, value, row) in [
        ("available_memory_points", 6, "Lowest available memory"),
        ("cpu_load_points", 6, "Mean CPU load"),
        ("disk_wait_points", 6, "Disk wait"),
        ("swap_growth_mb", 51, "Swap growth"),
        ("leak_growth_mb", 11, "Suspected leaks"),
        ("program_cpu_points", 11, "Programs by CPU"),
        ("program_memory_mb", 21, "Programs by memory"),
        ("program_percent", 21, "Programs by memory"),
    ] {
        let text = format!("host:\n  connection: local\ncomparison:\n  {key}: {value}\n");
        fs::write(&file, text).expect("writable test directory");

        let changed = compare_of(&first, &second, &["-c", config]);

        let result = |text: &str| {
            let row = if row.starts_with("Programs") {
                let rows = section(text, row);
                let app = rows.iter().find(|line| line.starts_with("| `app` |"));
                app.expect("a row of app").to_string()
            } else {
                table_row(text, row).to_owned()
            };
            row.ends_with("| ⚠ worse |")
        };
        assert!(result(&defaults), "{key}: {defaults}");
        assert!(!result(&changed), "{key}: {changed}");
        let limits = section(&changed, "Limits used").join("\n");
        assert!(limits.contains(&value.to_string()), "{key}: {limits}");
        assert!(!limits.contains("Defaults"), "{limits}");
    }
    assert!(
        section(&defaults, "Limits used")
            .join("\n")
            .contains("Defaults"),
        "{defaults}"
    );

    // And the limit for the settling time of two startups, which settle 20 s apart
    for (recording, until, directory) in [
        (Recording::startup(50), 60.0, &first),
        (Recording::startup(50), 80.0, &second),
    ] {
        recording
            .busy_where(|uptime| uptime <= until)
            .write(directory);
    }
    fs::write(
        &file,
        "host:\n  connection: local\ncomparison:\n  settling_seconds: 21\n",
    )
    .expect("writable test directory");
    let by_default = compare_of(&first, &second, &[]);
    let changed = compare_of(&first, &second, &["-c", config]);
    let row = |text: &str| table_row(text, "Load settled after").to_owned();
    assert!(row(&by_default).ends_with("| ⚠ worse |"), "{by_default}");
    assert!(row(&changed).ends_with("| 21 s | ✔ ok |"), "{changed}");
}
