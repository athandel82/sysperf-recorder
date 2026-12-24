//! Component tests: each component through its public interface.

#[path = "../support/mod.rs"]
mod support;

mod adb_connection;
mod dlt;
mod reconnect;
mod restart;
mod ssh_connection;

mod device_connection {
    use std::fs;
    use std::time::{Duration, Instant};

    use sysperf_recorder::{ConnectOptions, ConnectionError, Host, Interrupt, connect};
    use tempfile::TempDir;

    #[test]
    fn execute_returns_the_output() {
        let mut device = connect(&Host::Local, &ConnectOptions::default()).expect("this machine");

        let output = device.execute("echo one; cat").expect("the command runs");

        assert_eq!(output, "one\n");
    }

    #[test]
    fn this_machine_has_no_connection_to_make_anew() {
        let mut device = connect(&Host::Local, &ConnectOptions::default()).expect("this machine");

        assert_eq!(device.reconnect(), Ok(false));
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

    #[test]
    fn after_an_interrupt_no_command_is_started() {
        let interrupt = Interrupt::default();
        let options = ConnectOptions {
            interrupt: interrupt.clone(),
            ..ConnectOptions::default()
        };
        let mut device = connect(&Host::Local, &options).expect("this machine");
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("made");
        interrupt.trigger();

        let result = device.execute(&format!("touch '{}'", file.display()));

        assert!(
            matches!(result, Err(ConnectionError::Interrupted(_))),
            "{result:?}"
        );
        assert!(!file.exists());
    }

    #[test]
    fn a_command_that_fails_as_a_signal_arrives_is_an_interrupt() {
        let interrupt = Interrupt::on_signals().expect("signal handling");
        let options = ConnectOptions {
            interrupt: interrupt.clone(),
            ..ConnectOptions::default()
        };
        let mut device = connect(&Host::Local, &options).expect("this machine");
        let dir = TempDir::new().expect("temporary directory");
        let noted = dir.path().join("noted");
        let watcher = std::thread::spawn({
            let noted = noted.clone();
            move || {
                let start = Instant::now();
                while interrupt.check().is_ok() && start.elapsed() < Duration::from_secs(30) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                fs::write(noted, "").expect("writable test directory");
            }
        });

        // The command signals the test process and fails once the signal has been noted, as when
        // Ctrl-C ends a command in the program's process group. A fixed delay would not do: on a
        // loaded machine the signal handler runs late.
        let result = device.execute(&format!(
            "kill -TERM $PPID; while [ ! -e '{}' ]; do sleep 0.01; done; exit 1",
            noted.display()
        ));

        watcher.join().expect("the watcher");
        assert!(
            matches!(result, Err(ConnectionError::Interrupted(_))),
            "{result:?}"
        );
    }

    /// Whether the process `pid` runs; a zombie has ended.
    fn runs(pid: u32) -> bool {
        fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| !stat.contains(") Z "))
    }

    #[test]
    fn a_command_over_the_limit_is_an_error_and_its_processes_are_ended() {
        let dir = TempDir::new().expect("temporary directory");
        // The shell waits; the shell has ended and its child keeps the output open; the output is
        // closed and the command goes on.
        for (number, script) in [
            "sleep 60 & echo $! > FILE.new; mv FILE.new FILE; wait",
            "sleep 60 & echo $! > FILE.new; mv FILE.new FILE",
            "exec >&- 2>&-; sleep 60 & echo $! > FILE.new; mv FILE.new FILE; wait",
        ]
        .into_iter()
        .enumerate()
        {
            let file = dir.path().join(format!("pid{number}"));
            let command = script.replace("FILE", &file.display().to_string());
            // On a loaded machine the limit can pass before the shell has started its child; the
            // command then runs again with a longer one.
            let mut limit = Duration::from_millis(500);
            let (pid, start) = loop {
                let options = ConnectOptions {
                    command_limit: limit,
                    ..ConnectOptions::default()
                };
                let mut device = connect(&Host::Local, &options).expect("this machine");
                let start = Instant::now();

                let result = device.execute(&command);

                assert_eq!(
                    result,
                    Err(ConnectionError::TimeLimit {
                        host: "this machine".to_owned(),
                        limit,
                    }),
                    "{script}"
                );
                assert!(start.elapsed() < Duration::from_secs(10), "{script}");
                if let Ok(pid) = fs::read_to_string(&file) {
                    break (pid, start);
                }
                limit *= 2;
                assert!(limit <= Duration::from_secs(4), "no child: {script}");
            };
            let pid: u32 = pid.trim().parse().expect("the child's ID");
            while runs(pid) {
                assert!(start.elapsed() < Duration::from_secs(10), "{script}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

mod recorder {
    use std::cell::RefCell;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::time::Duration;

    use sysperf_recorder::{
        Activity, Clock, ConnectOptions, ConnectionError, DltReceiver, Host, Interrupt,
        Interrupted, Recorder, RecorderError, SystemClock, connect,
    };
    use tempfile::TempDir;

    use crate::support::{FakeClock, FakeDevice, lines_of, process_sample, record, sample};

    /// A receiver of DLT messages that notes its calls and fails where it is told to.
    struct Receiver {
        calls: Rc<RefCell<Vec<&'static str>>>,
        start_fails: bool,
    }

    fn dlt_error(cause: &str) -> ConnectionError {
        ConnectionError::Dlt {
            host: "the host".to_owned(),
            cause: cause.to_owned(),
        }
    }

    impl DltReceiver for Receiver {
        fn start(&mut self, _file: &Path) -> Result<(), ConnectionError> {
            self.calls.borrow_mut().push("start");
            if self.start_fails {
                return Err(dlt_error("no start"));
            }
            Ok(())
        }

        fn check(&mut self) -> Result<(), ConnectionError> {
            self.calls.borrow_mut().push("check");
            Ok(())
        }

        fn stop(&mut self) -> Result<(), ConnectionError> {
            self.calls.borrow_mut().push("stop");
            Err(dlt_error("no end"))
        }
    }

    #[test]
    fn dlt_receiving_is_stopped_after_a_failure_and_the_first_error_is_reported() {
        let lost = ConnectionError::Lost {
            host: "the host".to_owned(),
        };
        // Whether the start fails, the calls, the error
        for (start_fails, expected, error) in [
            (true, &["start", "stop"][..], dlt_error("no start")),
            (false, &["start", "stop"][..], lost.clone()),
        ] {
            let dir = TempDir::new().expect("temporary directory");
            let clock = FakeClock::new();
            let mut device = FakeDevice::new([Err(lost.clone())]);
            let calls = Rc::new(RefCell::new(Vec::new()));
            let receiver = Receiver {
                calls: calls.clone(),
                start_fails,
            };
            let mut recorder = Recorder::create(dir.path(), "DLT", "a device", &mut device, &clock)
                .expect("a new recording");

            let recorded = recorder
                .receive_dlt(Box::new(receiver))
                .and_then(|()| recorder.record_cyclic(Duration::from_secs(5), &Activity::None));
            let result = recorder.close(recorded);

            assert!(
                matches!(&result, Err(RecorderError::Connection(found)) if *found == error),
                "{result:?}"
            );
            assert_eq!(*calls.borrow(), expected);
        }
    }

    #[test]
    fn the_time_of_the_machine_passes_while_its_clock_sleeps() {
        let clock = SystemClock::new(Interrupt::default());
        let time = Duration::from_millis(20);
        let before = clock.elapsed();

        clock.sleep(time).expect("no interrupt");

        assert!(clock.elapsed() - before >= time);
    }

    /// A clock by which 5 seconds pass when `file` is created, as on a storage that is slow.
    struct SlowStorage {
        clock: FakeClock,
        file: PathBuf,
    }

    impl Clock for SlowStorage {
        fn now(&self) -> jiff::civil::DateTime {
            self.clock.now()
        }

        fn elapsed(&self) -> Duration {
            let taken = if self.file.exists() { 5 } else { 0 };
            self.clock.elapsed() + Duration::from_secs(taken)
        }

        fn sleep(&self, time: Duration) -> Result<(), Interrupted> {
            self.clock.sleep(time)
        }
    }

    #[test]
    fn the_time_to_create_top_txt_is_not_part_of_the_recording_time() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = SlowStorage {
            clock: FakeClock::new(),
            // The name of the recording's directory: its start time by `FakeClock` and its name.
            file: dir.path().join("20260102030405_TOP/top.txt"),
        };
        let mut device = FakeDevice::new([sample()]);
        let mut recorder = Recorder::create(dir.path(), "TOP", "a device", &mut device, &clock)
            .expect("a new recording");

        recorder
            .record_cyclic(Duration::from_secs(1), &Activity::Top)
            .expect("the recording");

        assert!(clock.file.exists());
        let rows = lines_of(&recorder.directory().join("sysStat.csv"));
        assert_eq!(rows.len(), 2, "{rows:?}");
    }

    #[test]
    fn a_slow_process_sample_delays_and_skips_cpu_samples() {
        // Recording time, skipped CPU samples, seconds of the CPU rows
        for (time, skipped, rows) in [
            (30, 1, &["05", "09", "13", "24", "25", "29", "33"][..]),
            (15, 1, &["05", "09", "13"][..]),
            // The recording time ends with the process sample: the samples due at 12 and 16 are not made up.
            (19, 2, &["05", "09", "13"][..]),
        ] {
            let dir = TempDir::new().expect("temporary directory");
            let clock = FakeClock::new();
            // The process sample due at 10 seconds ends at 19.
            let mut device = FakeDevice::new([sample()]).delaying(
                &clock,
                "=== processes",
                Duration::from_secs(9),
            );
            let mut recorder =
                Recorder::create(dir.path(), "SLOW", "a device", &mut device, &clock)
                    .expect("a new recording");

            recorder
                .record_cyclic(Duration::from_secs(time), &Activity::None)
                .expect("the recording");

            let times: Vec<String> = lines_of(&recorder.directory().join("sysStat.csv"))
                .iter()
                .skip(1)
                .map(|row| row[6..8].to_owned())
                .collect();
            assert_eq!(times, rows, "{time}");
            let log = lines_of(&recorder.directory().join("test.log"));
            let warnings: Vec<&str> = log
                .iter()
                .filter_map(|line| line.split_once("WARNING  "))
                .map(|(_, message)| message)
                .collect();
            assert_eq!(
                warnings,
                [format!(
                    "Samples skipped, their time had passed: {skipped} (sysStat.csv, sysMem.csv)"
                )],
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
            let mut recorder =
                Recorder::create(dir.path(), "SLOW", "a device", &mut device, &clock)
                    .expect("a new recording");

            recorder
                .record_cyclic(Duration::from_secs(time), &Activity::None)
                .expect("the recording");

            let log = fs::read_to_string(recorder.directory().join("test.log")).expect("test.log");
            let warning = format!("had passed: {skipped} (sysProc.csv)\n");
            assert_eq!(log.matches(&warning).count(), 1, "{time}: {log}");
            assert_eq!(log.matches("(sysProc.csv)").count(), 1, "{time}: {log}");
            let processes = lines_of(&recorder.directory().join("sysProc.csv"));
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
        let mut recorder =
            Recorder::create(dir.path(), "HERE", "this machine", device.as_mut(), &clock)
                .expect("a new recording");

        recorder.record_snapshot(false).expect("a process sample");

        let own = std::process::id().to_string();
        let lines = lines_of(&recorder.directory().join("sysProc.csv"));
        assert!(
            lines
                .iter()
                .skip(1)
                .any(|row| row.split(';').nth(5) == Some(own.as_str()))
        );
    }

    /// The process sample of `count` processes with the IDs 1, 2, ...
    fn many_processes(count: u32) -> Result<String, ConnectionError> {
        let lines: String = (1..=count)
            .map(|pid| format!("{pid} (p{pid}) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n"))
            .collect();
        process_sample("1000.00 500.00", &lines)
    }

    #[test]
    fn process_memory_is_read_in_groups_of_20_processes() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let mut device =
            FakeDevice::new([sample()]).answering("=== processes", [many_processes(45)]);
        let mut recorder = Recorder::create(dir.path(), "MANY", "a device", &mut device, &clock)
            .expect("a new recording");

        recorder.record_snapshot(true).expect("a snapshot");

        let rows = lines_of(&recorder.directory().join("sysSmaps.csv"));
        let pids: Vec<String> = rows
            .iter()
            .skip(1)
            .map(|row| row.split(';').nth(5).expect("an ID").to_owned())
            .collect();
        let expected: Vec<String> = (1..=45).map(|pid: u32| pid.to_string()).collect();
        assert_eq!(pids, expected);
        let groups: Vec<usize> = device
            .commands()
            .iter()
            .filter_map(|command| command.strip_prefix("for pid in "))
            .map(|rest| rest.split(';').next().expect("IDs").split(' ').count())
            .collect();
        assert_eq!(groups, [20, 20, 5]);
    }

    /// A clock that moves on by a second each time the date is read.
    struct TickingClock(FakeClock);

    impl Clock for TickingClock {
        fn now(&self) -> jiff::civil::DateTime {
            self.0.advance(Duration::from_secs(1));
            self.0.now()
        }

        fn elapsed(&self) -> Duration {
            self.0.elapsed()
        }

        fn sleep(&self, time: Duration) -> Result<(), sysperf_recorder::Interrupted> {
            self.0.sleep(time)
        }
    }

    #[test]
    fn the_process_memory_rows_of_a_snapshot_start_as_its_process_rows() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = TickingClock(FakeClock::new());
        let mut device =
            FakeDevice::new([sample()]).answering("=== processes", [many_processes(1)]);
        let mut recorder = Recorder::create(dir.path(), "TIME", "a device", &mut device, &clock)
            .expect("a new recording");

        recorder.record_snapshot(true).expect("a snapshot");

        // `host_time`, `marker`, `uptime` and `idle`
        let leading = |file: &str| {
            let row = lines_of(&recorder.directory().join(file)).remove(1);
            row.split(';').take(4).collect::<Vec<_>>().join(";")
        };
        assert_eq!(leading("sysSmaps.csv"), leading("sysProc.csv"));
    }

    #[test]
    fn unreadable_processes_are_counted_over_all_groups() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        // The processes `from` to `to`, of which `hidden` cannot be read.
        let group = |from: u32, to: u32, hidden: u32| -> Result<String, ConnectionError> {
            Ok((from..=to)
                .map(|pid| {
                    if pid == hidden {
                        format!("=== {pid}\n=== unreadable\n")
                    } else {
                        format!("=== {pid}\n{}", crate::support::MAPPING)
                    }
                })
                .collect())
        };
        let mut device = FakeDevice::new([sample()])
            .answering("=== processes", [many_processes(45)])
            .answering(
                "/smaps",
                [group(1, 20, 3), group(21, 40, 0), group(41, 45, 42)],
            );
        let mut recorder = Recorder::create(dir.path(), "HIDDEN", "a device", &mut device, &clock)
            .expect("a new recording");

        recorder.record_snapshot(true).expect("a snapshot");

        let log = fs::read_to_string(recorder.directory().join("test.log")).expect("test.log");
        assert!(
            log.contains("WARNING  Process memory not readable: 2 of 45 processes\n"),
            "{log}"
        );
    }

    #[test]
    fn an_answer_that_does_not_match_the_processes_asked_for_ends_the_recording() {
        let one = |pid: u32| format!("=== {pid}\n{}", crate::support::MAPPING);
        // Missing, additional, another, repeated and unordered processes, and no memory at all
        for answer in [
            one(1),
            one(1) + &one(2) + &one(3),
            one(1) + &one(3),
            one(1) + &one(1),
            one(2) + &one(1),
            String::new(),
            "=== 1\ngarbage: x kB\n=== 2\n".to_owned(),
        ] {
            let dir = TempDir::new().expect("temporary directory");
            let device = FakeDevice::new([sample()])
                .answering("=== processes", [many_processes(2)])
                .answering("/smaps", [Ok(answer.clone())]);

            let outcome = record(dir.path(), &["-t", "60"], &device, &FakeClock::new());

            assert_eq!(outcome.code, 1, "{answer}");
            assert!(
                outcome.err.starts_with("error: unexpected /proc data: "),
                "{}",
                outcome.err
            );
            let rows = lines_of(&outcome.result().join("sysSmaps.csv"));
            assert_eq!(rows.len(), 1, "{answer}: {rows:?}");
            let log = lines_of(&outcome.result().join("test.log"));
            let last = log.last().expect("a line");
            assert!(last.contains("Recording failed: unexpected"), "{last}");
        }
    }

    #[test]
    fn a_process_name_with_line_breaks_or_marks_adds_no_process_memory_row() {
        let stat = |pid: u32, name: &str| {
            format!("{pid} ({name}) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n")
        };
        // Names, the names in the rows of the processes 1 and 2
        for (second, rows) in [
            (stat(2, "=== 9"), &["1;init", "2;=== 9"][..]),
            (stat(2, "x\n=== 9"), &["1;init"][..]),
            (stat(2, "x\n=== unreadable"), &["1;init"][..]),
            // Looks like a second line of process 1.
            (stat(2, "a)\n1 (b"), &["1;init"][..]),
        ] {
            let dir = TempDir::new().expect("temporary directory");
            let processes = stat(1, "init") + &second;
            let device = FakeDevice::new([sample()]).answering(
                "=== processes",
                [process_sample("1000.00 500.00", &processes)],
            );

            let outcome = record(dir.path(), &["-t", "1"], &device, &FakeClock::new());

            assert_eq!(outcome.code, 0, "{second}: {}", outcome.err);
            let found: Vec<String> = lines_of(&outcome.result().join("sysSmaps.csv"))
                .iter()
                .skip(1)
                .filter(|row| row.contains(";Test_Start;"))
                .map(|row| row.split(';').skip(5).take(2).collect::<Vec<_>>().join(";"))
                .collect();
            assert_eq!(found, rows, "{second}");
        }
    }

    #[test]
    fn a_snapshot_of_this_machine_holds_the_memory_of_the_test_process() {
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let mut device = connect(&Host::Local, &ConnectOptions::default()).expect("this machine");
        let mut recorder =
            Recorder::create(dir.path(), "HERE", "this machine", device.as_mut(), &clock)
                .expect("a new recording");

        recorder.record_snapshot(true).expect("a snapshot");

        let own = std::process::id().to_string();
        let total: u64 = lines_of(&recorder.directory().join("sysSmaps.csv"))
            .iter()
            .skip(1)
            .map(|row| row.split(';').collect::<Vec<_>>())
            .filter(|fields| fields[5] == own)
            .filter_map(|fields| fields[28].parse::<u64>().ok())
            .sum();
        assert!(total > 0);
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
        let mut recorder = Recorder::create(dir.path(), "SLOW", "a device", &mut device, &clock)
            .expect("a new recording");

        recorder
            .record_cyclic(Duration::from_secs(13), &Activity::None)
            .expect("the recording");

        let times: Vec<String> = lines_of(&recorder.directory().join("sysStat.csv"))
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
        let mut recorder = Recorder::create(dir.path(), "X", "a device", &mut device, &clock)
            .expect("a new recording");

        recorder.record_test_info().expect("the description");

        let text = fs::read_to_string(recorder.directory().join("testinfo.yaml"));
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

            let result = Recorder::create(dir.path(), name, "a device", &mut device, &clock);

            assert!(
                matches!(&result, Err(RecorderError::Name(rejected)) if rejected == name),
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

        let result = Recorder::create(&parent, "X", "a device", &mut device, &clock);

        assert!(matches!(&result, Err(RecorderError::File { path, .. }) if *path == parent));
    }

    #[test]
    fn the_target_check_accepts_a_name_exactly_when_a_recording_does() {
        // Around the 255 bytes that most file systems allow, of which the start time takes 15.
        for length in [1, 239, 240, 241, 255] {
            let dir = TempDir::new().expect("temporary directory");
            let name = "X".repeat(length);

            let checked = sysperf_recorder::check_target(dir.path(), &name);

            let left = fs::read_dir(dir.path()).expect("a directory").count();
            assert_eq!(left, 0, "{length}");
            let mut device = FakeDevice::new([]);
            let clock = FakeClock::new();
            let created = Recorder::create(dir.path(), &name, "a", &mut device, &clock);
            assert_eq!(checked.is_ok(), created.is_ok(), "{length}");
        }
    }
}

mod configuration {
    use std::fs;

    use sysperf_recorder::{AdbHost, Configuration, Host, SshHost};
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
            Host::Local | Host::Adb(_) => panic!("ssh is the default"),
        }
    }

    /// Loads `text` as the whole file; an error comes as its cause alone.
    fn load_file(text: &str) -> Result<Configuration, String> {
        let dir = TempDir::new().expect("temporary directory");
        let file = dir.path().join("config.yaml");
        fs::write(&file, text).expect("writable test directory");
        Configuration::load(&file).map_err(|error| {
            let message = error.to_string();
            let prefix = format!("{}: ", file.display());
            message.strip_prefix(&prefix).unwrap_or(&message).to_owned()
        })
    }

    #[test]
    fn an_invalid_limit_is_an_error_that_names_its_key() {
        let file = |limits: &str| format!("host:\n  connection: local\nlimits:\n{limits}");
        for (limits, key) in [
            ("  cpu_load_percnt: 1\n", "cpu_load_percnt"),
            ("  cpu_load_seconds: soon\n", "limits.cpu_load_seconds"),
            ("  swap_growth_mb: -1\n", "limits.swap_growth_mb"),
            ("  leak_growth_mb: .inf\n", "limits.leak_growth_mb"),
            (
                "  leak_growth_mb_per_minute: .nan\n",
                "limits.leak_growth_mb_per_minute",
            ),
            ("  cpu_load_percent: 101\n", "limits.cpu_load_percent"),
            ("  disk_wait_percent: 101\n", "limits.disk_wait_percent"),
            (
                "  leak_rising_steps_percent: 101\n",
                "limits.leak_rising_steps_percent",
            ),
            (
                "  memory_available_percent: 101\n",
                "limits.memory_available_percent",
            ),
            (
                "  memory_critical_percent: 21\n",
                "limits.memory_critical_percent",
            ),
        ] {
            let error = load_file(&file(limits)).expect_err(limits);

            assert!(error.contains(key), "{limits}: {error}");
        }
        let defaults = load_file("host:\n  connection: local\n").expect("a valid file");
        let empty = load_file(&file("  cpu_load_percent:\n")).expect("a valid file");
        assert_eq!(empty, defaults);
        let exact = load_file(&file(
            "  cpu_load_percent: 100\n  memory_critical_percent: 20\n",
        ));
        assert!(exact.is_ok(), "{exact:?}");
    }

    #[test]
    fn a_key_without_a_value_counts_as_left_out() {
        let file = "host:\n  username: tester\n";
        let expected = load_file(file).expect("a valid file");
        for line in [
            "  connection:\n",
            "  name:\n",
            "  port:\n",
            "  accept_new_host_key:\n",
            "  reconnect:\n",
            "result_dir:\n",
        ] {
            let configuration = load_file(&format!("{file}{line}"));

            assert_eq!(configuration.as_ref(), Ok(&expected), "{line}");
        }
        assert_eq!(
            load_file("host:\n"),
            Err("host is missing, it is mandatory".to_owned())
        );
    }

    #[test]
    fn adb_takes_an_optional_serial_number_and_looks_at_no_ssh_setting() {
        for (settings, serial, text) in [
            ("", None, "adb device"),
            (
                "  serial: emulator-5554\n",
                Some("emulator-5554"),
                "adb device emulator-5554",
            ),
            (
                "  port: none\n  username: tester\n  password: s3cret\n  name: a\n",
                None,
                "adb device",
            ),
        ] {
            let configuration = load(&format!("  connection: adb\n{settings}"));

            let host = configuration.expect("a valid file").host;

            let serial = serial.map(str::to_owned);
            let expected = AdbHost {
                serial,
                reconnect: true,
            };
            assert_eq!(host, Host::Adb(expected), "{settings}");
            assert_eq!(host.to_string(), text);
        }
    }

    #[test]
    fn an_empty_serial_number_is_refused_for_adb_only() {
        let error = load("  connection: adb\n  serial: ''\n").expect_err("an invalid file");
        let local = load("  connection: local\n  serial: ''\n").expect("a valid file");

        assert!(error.ends_with("host.serial is empty"), "{error}");
        assert_eq!(local.host, Host::Local);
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
                reconnect: true,
            }
        );
    }

    #[test]
    fn a_lost_connection_is_made_anew_unless_that_is_switched_off() {
        for (line, expected) in [
            ("", true),
            ("  reconnect:\n", true),
            ("  reconnect: true\n", true),
            ("  reconnect: false\n", false),
        ] {
            let ssh = load_ssh(line).expect("a valid file");
            let adb = load(&format!("  connection: adb\n{line}")).expect("a valid file");
            let local = load(&format!("  connection: local\n{line}")).expect("a valid file");

            assert_eq!(ssh.reconnect, expected, "{line}");
            let expected = AdbHost {
                serial: None,
                reconnect: expected,
            };
            assert_eq!(adb.host, Host::Adb(expected), "{line}");
            assert_eq!(local.host, Host::Local, "{line}");
        }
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

mod comparison_limits {
    use std::fs;

    use sysperf_recorder::Configuration;
    use tempfile::TempDir;

    fn load(comparison: &str) -> Result<Configuration, String> {
        let dir = TempDir::new().expect("a temporary directory");
        let file = dir.path().join("config.yaml");
        let text = format!("host:\n  connection: local\ncomparison:\n  {comparison}\n");
        fs::write(&file, text).expect("writable test directory");
        Configuration::load(&file).map_err(|error| error.to_string())
    }

    #[test]
    fn an_invalid_value_is_refused_by_its_key() {
        for key in [
            "available_memory_points",
            "cpu_load_points",
            "disk_wait_points",
            "swap_growth_mb",
            "leak_growth_mb",
            "program_cpu_points",
            "program_memory_mb",
            "program_percent",
        ] {
            for value in ["-1", "many", ".inf", ".nan"] {
                let error = load(&format!("{key}: {value}")).expect_err("invalid");

                assert!(error.contains(&format!("comparison.{key}: ")), "{error}");
            }
        }
        let error = load("cpu_points: 1").expect_err("unknown");
        assert!(error.contains("cpu_points"), "{error}");
    }

    #[test]
    fn the_relative_part_may_exceed_100() {
        let configuration = load("program_percent: 150").expect("valid");

        assert_eq!(configuration.comparison.program_percent, 150.0);
    }
}
