//! Component tests: each component through its public interface.

#[path = "../support/mod.rs"]
mod support;

mod ssh_connection;

mod device_connection {
    use sysperf_recorder::{ConnectOptions, ConnectionError, Host, connect};

    #[test]
    fn execute_returns_the_output() {
        let mut device = connect(&Host::Local, &ConnectOptions::default()).expect("this machine");

        let output = device.execute("echo one; cat").expect("the command runs");

        assert_eq!(output, "one\n");
    }

    #[test]
    fn a_failing_command_is_an_error_with_status_and_text() {
        let mut device = connect(&Host::Local, &ConnectOptions::default()).expect("this machine");

        let result = device.execute("echo broken >&2; echo more >&2; exit 3");

        assert_eq!(
            result,
            Err(ConnectionError::CommandFailed {
                host: "this machine".to_owned(),
                status: "exit status: 3".to_owned(),
                message: "broken".to_owned(),
            })
        );
    }
}

mod capture_session {
    use std::fs;
    use std::time::Duration;

    use sysperf_recorder::{
        CaptureError, CaptureSession, ConnectOptions, ConnectionError, Host, connect,
    };
    use tempfile::TempDir;

    use crate::support::{FakeClock, FakeDevice, lines_of, process_sample, record, sample};

    #[test]
    fn a_slow_process_sample_delays_and_skips_cpu_samples() {
        // Recording time, seconds of the CPU rows
        for (time, rows) in [
            (30, &["05", "09", "13", "24", "25", "29", "33"][..]),
            (15, &["05", "09", "13"][..]),
        ] {
            let dir = TempDir::new().expect("temporary directory");
            let clock = FakeClock::new();
            // The process sample due at 10 seconds ends at 19.
            let mut device = FakeDevice::new([sample()]).delaying(
                &clock,
                "=== processes",
                Duration::from_secs(9),
            );
            let mut session =
                CaptureSession::create(dir.path(), "SLOW", "a device", &mut device, &clock)
                    .expect("a new recording");

            session
                .record_cyclic(Duration::from_secs(time))
                .expect("the recording");

            let times: Vec<String> = lines_of(&session.directory().join("sysStat.csv"))
                .iter()
                .skip(1)
                .map(|row| row[6..8].to_owned())
                .collect();
            assert_eq!(times, rows, "{time}");
            let log = lines_of(&session.directory().join("test.log"));
            let warnings: Vec<&str> = log
                .iter()
                .filter_map(|line| line.split_once("WARNING  "))
                .map(|(_, message)| message)
                .collect();
            assert_eq!(
                warnings,
                ["Samples skipped, the device answered too late: 1 (sysStat.csv, sysMem.csv)"],
                "{time}"
            );
        }
    }

    #[test]
    fn a_slow_cpu_sample_delays_and_skips_process_samples() {
        // Recording time, skipped process samples, rows of the process samples
        for (time, skipped, rows) in [(30, 1, 0), (31, 2, 0), (60, 1, 6)] {
            let dir = TempDir::new().expect("temporary directory");
            let clock = FakeClock::new();
            // The first CPU sample ends at 35 seconds, past the process times 10 and 30.
            let mut device = FakeDevice::slow(
                &clock,
                [
                    (sample(), Duration::from_secs(35)),
                    (sample(), Duration::ZERO),
                ],
            );
            let mut session =
                CaptureSession::create(dir.path(), "SLOW", "a device", &mut device, &clock)
                    .expect("a new recording");

            session
                .record_cyclic(Duration::from_secs(time))
                .expect("the recording");

            let log = fs::read_to_string(session.directory().join("test.log")).expect("test.log");
            let warning = format!("too late: {skipped} (sysProc.csv)\n");
            assert_eq!(log.matches(&warning).count(), 1, "{time}: {log}");
            assert_eq!(log.matches("(sysProc.csv)").count(), 1, "{time}: {log}");
            let processes = lines_of(&session.directory().join("sysProc.csv"));
            assert_eq!(processes.len(), rows + 1, "{time}: {processes:?}");
        }
    }

    #[test]
    fn a_failing_process_sample_ends_the_recording_and_keeps_the_rows() {
        let one = "1 (a) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n";
        let ok = || process_sample("1000.00 500.00", one);
        let failure = || {
            Err(ConnectionError::Lost {
                host: "the host".to_owned(),
            })
        };
        // Process samples, recording time, CPU rows, process rows, last marker
        for (samples, time, cpu, processes, marker) in [
            (vec![failure(), ok()], "60", 0, 0, "Test_Start"),
            (vec![ok(), failure(), ok()], "60", 3, 1, "Test_Main"),
            (vec![ok(), failure()], "8", 2, 1, "Test_End"),
        ] {
            let dir = TempDir::new().expect("temporary directory");
            let device = FakeDevice::new([sample()]).answering("=== processes", samples);

            let outcome = record(dir.path(), &["-t", time], &device, &FakeClock::new());

            assert_eq!(outcome.code, 1, "{marker}");
            assert_eq!(outcome.stat_lines().len(), cpu + 1, "{marker}");
            let rows = lines_of(&outcome.result().join("sysProc.csv"));
            assert_eq!(rows.len(), processes + 1, "{marker}: {rows:?}");
            let log = lines_of(&outcome.result().join("test.log"));
            let markers: Vec<&String> = log.iter().filter(|l| l.contains("Marker: ")).collect();
            let last_marker = markers.last().expect("a marker");
            assert!(last_marker.ends_with(marker), "{marker}: {log:?}");
            let last = log.last().expect("a line");
            assert!(
                last.ends_with("Recording failed: the host: connection lost"),
                "{last}"
            );
        }
    }

    #[test]
    fn process_lines_that_are_not_understood_are_logged() {
        let dir = TempDir::new().expect("temporary directory");
        let processes =
            "1 (a) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n2 (broken\nname) S 1\n";
        let device = FakeDevice::new([sample()]).answering(
            "=== processes",
            [process_sample("1000.00 500.00", processes)],
        );

        let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

        assert_eq!(outcome.code, 0, "{}", outcome.err);
        let log = fs::read_to_string(outcome.result().join("test.log")).expect("test.log");
        let warnings = log
            .matches("WARNING  Process lines not understood: 2\n")
            .count();
        assert_eq!(warnings, 2, "{log}");
    }

    #[test]
    fn a_snapshot_of_this_machine_holds_the_test_process() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let mut device = connect(&Host::Local, &ConnectOptions::default()).expect("this machine");
        let mut session =
            CaptureSession::create(dir.path(), "HERE", "this machine", device.as_mut(), &clock)
                .expect("a new recording");

        session.record_snapshot().expect("a process sample");

        let own = std::process::id().to_string();
        let lines = lines_of(&session.directory().join("sysProc.csv"));
        assert!(
            lines
                .iter()
                .skip(1)
                .any(|row| row.split(';').nth(5) == Some(own.as_str()))
        );
    }

    #[test]
    fn a_slow_sample_skips_the_missed_times() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let mut device = FakeDevice::slow(
            &clock,
            [
                (sample(), Duration::from_secs(9)),
                (sample(), Duration::ZERO),
            ],
        );
        let mut session =
            CaptureSession::create(dir.path(), "SLOW", "a device", &mut device, &clock)
                .expect("a new recording");

        session
            .record_cyclic(Duration::from_secs(13))
            .expect("the recording");

        let times: Vec<String> = lines_of(&session.directory().join("sysStat.csv"))
            .iter()
            .skip(1)
            .map(|row| row[..8].to_owned())
            .collect();
        assert_eq!(times, ["03:04:05", "03:04:17"]);
        assert_eq!(
            device.commands()[0],
            "cat /proc/uptime && grep '^cpu' /proc/stat && cat /proc/meminfo"
        );
    }

    #[test]
    fn a_device_without_etc_issue_has_an_unknown_baseline() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let mut device = FakeDevice::new([sample()]).answering("/etc/issue", [Ok(String::new())]);
        let mut session = CaptureSession::create(dir.path(), "X", "a device", &mut device, &clock)
            .expect("a new recording");

        session.record_test_info().expect("the description");

        let text = fs::read_to_string(session.directory().join("testinfo.yaml"));
        let text = text.expect("testinfo.yaml");
        assert!(text.starts_with("baseline: unknown\n"), "{text}");
    }

    #[test]
    fn a_failing_issue_command_ends_the_recording_and_is_logged() {
        let dir = TempDir::new().expect("temporary directory");
        let failure = Err(ConnectionError::Lost {
            host: "the host".to_owned(),
        });
        let device = FakeDevice::new([sample()]).answering("/etc/issue", [failure]);

        let outcome = record(dir.path(), &["-t", "60"], &device, &FakeClock::new());

        assert_eq!(outcome.code, 1);
        assert_eq!(outcome.stat_lines().len(), 1, "no sample is taken");
        let log = lines_of(&outcome.result().join("test.log"));
        let last = log.last().expect("a line");
        assert!(
            last.ends_with("ERROR    Recording failed: the host: connection lost"),
            "{last}"
        );
    }

    #[test]
    fn a_name_that_is_no_file_name_is_rejected() {
        let dir = TempDir::new().expect("temporary directory");
        for name in ["", "a/b"] {
            let mut device = FakeDevice::new([sample()]);
            let clock = FakeClock::new();

            let result = CaptureSession::create(dir.path(), name, "a device", &mut device, &clock);

            assert!(
                matches!(&result, Err(CaptureError::Name(rejected)) if rejected == name),
                "{name}"
            );
        }
        assert_eq!(fs::read_dir(dir.path()).expect("directory").count(), 0);
    }

    #[test]
    fn an_unwritable_parent_is_named() {
        let dir = TempDir::new().expect("temporary directory");
        // A regular file as the parent: permissions would not stop tests run as root.
        let parent = dir.path().join("file");
        fs::write(&parent, "").expect("writable test directory");
        let mut device = FakeDevice::new([sample()]);
        let clock = FakeClock::new();

        let result = CaptureSession::create(&parent, "X", "a device", &mut device, &clock);

        assert!(matches!(&result, Err(CaptureError::File { path, .. }) if *path == parent));
    }
}

mod configuration {
    use std::fs;

    use sysperf_recorder::{Configuration, Host, SshHost};
    use tempfile::TempDir;

    #[test]
    fn the_result_directory_has_a_default() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("config.yaml");
        fs::write(&file, "host:\n  connection: local\n").expect("writable test directory");

        let configuration = Configuration::load(&file).expect("a valid file");

        assert_eq!(configuration.host, Host::Local);
        assert_eq!(configuration.result_dir.as_os_str(), "./result/");
    }

    #[test]
    fn an_error_shows_no_other_line_of_the_file() {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("config.yaml");
        for text in [
            "host:\n  connection: local\n  passphrase: s3cret\n",
            "host:\n  username: tester\n  password: [s3cret]\n",
            "host:\n  username: tester\n  password: s3cret\n  port: 0\n",
            "host:\n  connection: local\nresult_dir: \"x\npassword: s3cret\n",
        ] {
            fs::write(&file, text).expect("writable test directory");

            let error = Configuration::load(&file).expect_err("an invalid file");

            let message = error.to_string();
            assert!(!message.contains("s3cret"), "{message}");
            assert_eq!(message.lines().count(), 1, "{message}");
        }
    }

    /// Loads a file whose section `host` holds `settings`; an error comes as its text.
    fn load(settings: &str) -> Result<Configuration, String> {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("config.yaml");
        fs::write(&file, format!("host:\n{settings}")).expect("writable test directory");
        Configuration::load(&file).map_err(|error| error.to_string())
    }

    fn load_ssh(settings: &str) -> Result<SshHost, String> {
        match load(&format!("  username: tester\n{settings}"))?.host {
            Host::Ssh(host) => Ok(host),
            Host::Local => panic!("ssh is the default"),
        }
    }

    #[test]
    fn the_text_form_of_a_device_never_holds_the_password() {
        for (port, expected) in [(22, "tester@localhost"), (2222, "tester@localhost:2222")] {
            let host = load_ssh(&format!("  password: s3cret\n  port: {port}\n"));

            let text = Host::Ssh(host.expect("a valid file")).to_string();

            assert_eq!(text, expected);
        }
        assert_eq!(Host::Local.to_string(), "this machine");
    }

    #[test]
    fn ssh_settings_have_defaults() {
        let host = load_ssh("").expect("a valid file");

        assert_eq!(
            host,
            SshHost {
                name: "localhost".to_owned(),
                port: 22,
                username: "tester".to_owned(),
                password: None,
                accept_new_host_key: false,
            }
        );
    }

    #[test]
    fn a_port_is_a_number_quoted_or_not() {
        for (port, expected) in [
            ("2222", Some(2222)),
            ("\"2222\"", Some(2222)),
            ("65535", Some(65535)),
            ("0", None),
            ("70000", None),
            ("ssh", None),
        ] {
            let host = load_ssh(&format!("  port: {port}\n"));

            match expected {
                Some(expected) => assert_eq!(host.expect("a valid file").port, expected),
                None => {
                    let error = host.expect_err("an invalid file");
                    assert!(
                        error.contains("host.port") && error.contains(port),
                        "{error}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_password_of_digits_stays_as_written() {
        let host = load_ssh("  password: 0123\n").expect("a valid file");

        assert_eq!(host.password.expect("a password").expose(), "0123");
    }

    #[test]
    fn ssh_needs_a_user_name_and_local_does_not() {
        let error = load("  connection: ssh\n").expect_err("an invalid file");
        let local = load("  connection: local\n  port: none\n").expect("a valid file");

        assert!(error.contains("host.username"), "{error}");
        assert_eq!(local.host, Host::Local);
    }

    #[test]
    fn debug_output_hides_the_password() {
        let configuration = load("  username: tester\n  password: s3cret\n");

        let text = format!("{:?}", configuration.expect("a valid file"));

        assert!(text.contains("tester") && text.contains("***"), "{text}");
        assert!(!text.contains("s3cret"), "{text}");
    }

    #[test]
    fn the_template_of_the_python_tool_loads() {
        let template = "    connection: \"ssh\"\n    name: \"localhost\"\n    \
                        username: \"test\"\n    password: \"test\"\n    port: \"22\"\n\n\
                        result_dir: \"../result/\"\n";

        let configuration = load(template).expect("a valid file");

        assert!(matches!(configuration.host, Host::Ssh(host) if host.port == 22));
        assert_eq!(configuration.result_dir.as_os_str(), "../result/");
    }
}
