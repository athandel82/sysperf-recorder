//! Component tests: each component through its public interface.

#[path = "../support/mod.rs"]
mod support;

mod device_connection {
    use sysperf_recorder::{ConnectionError, Host, connect};

    #[test]
    fn execute_returns_the_output() {
        let mut device = connect(&Host::Local).expect("this machine");

        let output = device.execute("echo one; cat").expect("the command runs");

        assert_eq!(output, "one\n");
    }

    #[test]
    fn a_failing_command_is_an_error_with_status_and_text() {
        let mut device = connect(&Host::Local).expect("this machine");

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

    use sysperf_recorder::{CaptureError, CaptureSession};
    use tempfile::TempDir;

    use crate::support::{FakeClock, FakeDevice, lines_of, sample};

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
        let mut session = CaptureSession::create(dir.path(), "SLOW", &mut device, &clock)
            .expect("a new recording");

        session
            .record_cyclic("Test_Main", Duration::from_secs(13))
            .expect("the recording");

        let times: Vec<String> = lines_of(&session.directory().join("sysStat.csv"))
            .iter()
            .skip(1)
            .map(|row| row[..8].to_owned())
            .collect();
        assert_eq!(times, ["03:04:05", "03:04:17"]);
        assert_eq!(
            device.commands()[0],
            "cat /proc/uptime && grep '^cpu' /proc/stat"
        );
    }

    #[test]
    fn a_name_that_is_no_file_name_is_rejected() {
        let dir = TempDir::new().expect("temporary directory");
        for name in ["", "a/b"] {
            let mut device = FakeDevice::new([sample()]);
            let clock = FakeClock::new();

            let result = CaptureSession::create(dir.path(), name, &mut device, &clock);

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

        let result = CaptureSession::create(&parent, "X", &mut device, &clock);

        assert!(matches!(&result, Err(CaptureError::File { path, .. }) if *path == parent));
    }
}

mod configuration {
    use std::fs;

    use sysperf_recorder::{Configuration, Host};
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
            "host:\n  connection: local\n  password: s3cret\n",
            "host:\n  connection: local\nresult_dir: \"x\npassword: s3cret\n",
        ] {
            fs::write(&file, text).expect("writable test directory");

            let error = Configuration::load(&file).expect_err("an invalid file");

            let message = error.to_string();
            assert!(!message.contains("s3cret"), "{message}");
            assert_eq!(message.lines().count(), 1, "{message}");
        }
    }
}
