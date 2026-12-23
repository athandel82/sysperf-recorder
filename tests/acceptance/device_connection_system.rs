//! Acceptance tests of the device connection: this machine, with the built program and the real
//! `/proc`, an SSH host, against a server in the test process, and an ADB device, against a fake
//! `adb` program.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use russh::keys::Algorithm;
use russh::keys::ssh_key::LineEnding;
use rustix::process::{Pid, Signal, kill_process};
use sysperf_recorder::{
    AdbHost, Clock, ConnectOptions, ConnectionError, DeviceConnection, Host, connect, dlt_receiver,
};
use tempfile::TempDir;

use crate::program;
use crate::support;

use program::{Program, first_in_path, until};
use support::adb::{HEALTHY, calls, fake_adb};
use support::dlt::{RECEIVING, calls as dlt_calls, fake_dlt};
use support::ssh_server::{
    Credential, Login, PASSWORD, Reply, Setup, SshServer, USER, new_key, options, write_ssh_file,
};
use support::{
    FakeClock, FakeDevice, Outcome, UPTIME_COMMAND, directories, fake_program, lines_of,
    local_config, process_sample, run_config, run_dlt, sample, ssh_config,
};

/// The setting under which the first error of the connection ends a recording.
const NO_RECONNECT: &str = "  reconnect: false\n";

fn uptime() -> f64 {
    let text = fs::read_to_string("/proc/uptime").expect("a Linux machine");
    let first = text.split_whitespace().next().expect("the uptime");
    first.parse().expect("a number")
}

/// @verifies: REQ-CON-001 -- precondition "the connection type is local", asserts response "run
/// device commands on the machine the program runs on"
///
/// STATEMENT: While the connection type is local, the device connection shall run device commands
/// on the machine the program runs on.
#[test]
fn req_req_con_001_local_device() {
    // Given: a configuration with a local connection, found by its default name
    let dir = TempDir::new().expect("temporary directory");
    fs::write(
        dir.path().join("config.yaml"),
        "host:\n  connection: local\n",
    )
    .expect("writable test directory");

    // When: the program records this machine
    let before = uptime();
    let output = Command::new(env!("CARGO_BIN_EXE_sysperf-recorder"))
        .args(["test", "base_load", "-t", "1"])
        .current_dir(dir.path())
        .output()
        .expect("the built program runs");
    let after = uptime();

    // Then: the recorded uptime is this machine's
    let results = directories(&dir.path().join("result"));
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(results.len(), 1, "{err}");
    assert!(results[0].display().to_string().ends_with("_BASE_LOAD"));
    let row = lines_of(&results[0].join("sysStat.csv")).remove(1);
    let recorded: f64 = row
        .split(';')
        .nth(2)
        .expect("uptime")
        .parse()
        .expect("a number");
    assert!(
        (before..=after).contains(&recorded),
        "{before} {recorded} {after}"
    );
}

/// @verifies: REQ-CON-009 -- trigger "a device command on the machine the program runs on does not
/// end in time", asserts response "fail with an error naming the machine and the time limit"
///
/// STATEMENT: If a device command on the machine the program runs on does not end in time, the
/// device connection shall fail with an error naming the machine and the time limit.
#[test]
fn req_req_con_009_hanging_local_command() {
    // Given: a local connection with a short time limit
    let options = ConnectOptions {
        command_limit: Duration::from_millis(200),
        ..ConnectOptions::default()
    };
    let mut device = connect(&Host::Local, &options).expect("this machine");

    // When: a command takes longer
    let result = device.execute("sleep 5");

    // Then: the error names the machine and the limit
    let error = result.expect_err("no answer in time").to_string();
    assert_eq!(error, "this machine: no answer within 200ms");
}

/// Kills a process that the program should have ended, so that a failed test leaves none.
struct Leftover(Pid);

impl Drop for Leftover {
    fn drop(&mut self) {
        // Fails when the process has ended, as it should.
        let _ = kill_process(self.0, Signal::KILL);
    }
}

/// @verifies: REQ-CON-010 -- trigger "an interrupt signal arrives", asserts response "end the
/// device command that is running on the machine the program runs on"
///
/// STATEMENT: When an interrupt signal arrives, the device connection shall end the device
/// command that is running on the machine the program runs on.
#[test]
fn req_req_con_010_interrupted_local_command() {
    // Given: the program with a device command that hangs
    let dir = TempDir::new().expect("temporary directory");
    let file = dir.path().join("pid");
    let script = format!(
        "echo $$ > '{0}.new'; mv '{0}.new' '{0}'; exec sleep 60",
        file.display()
    );
    let path = first_in_path(&fake_program(dir.path(), "cat", &script));
    let program = Program::start(dir.path(), &path, "base_load", &[]);
    until("the command runs", || file.exists());
    let text = fs::read_to_string(&file).expect("the process ID");
    let id = text.trim().parse().expect("a process ID");
    let _leftover = Leftover(Pid::from_raw(id).expect("a process ID"));

    // When: the program is interrupted
    program.signal(Signal::INT);
    let output = program.end();

    // Then: the program ends for the signal, and the command's process is gone or a zombie
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("interrupted by SIGINT"), "{err}");
    let stat = format!("/proc/{id}/stat");
    until("the command ends", || {
        fs::read_to_string(&stat).map_or(true, |text| text.contains(") Z "))
    });
}

/// @verifies: REQ-CON-002 -- precondition "the connection type is ssh", asserts response "run
/// device commands on the configured host"
///
/// STATEMENT: While the connection type is ssh, the device connection shall run device commands on
/// the configured host.
#[test]
fn req_req_con_002_ssh_device() {
    // Given: an SSH host whose values no real machine has
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup {
        reply: Box::new(|command, number| {
            if !command.contains("/proc/meminfo") {
                return Reply::healthy(command);
            }
            Reply::Output {
                stdout: format!(
                    "{number}.25 0.50\ncpu 11 12 13 14\ncpu0 1\nMemTotal: 1 kB\nMemFree: 1 kB\nMemAvailable: 1 kB\n"
                ),
                stderr: String::new(),
                status: 0,
            }
        }),
        ..Setup::default()
    });
    server.trust(dir.path());

    // When: two samples are recorded over SSH
    let outcome = server.record(dir.path(), "", &["-t", "5"], &options(dir.path()));

    // Then: the rows hold that host's values, and it ran the sample command twice between the
    // two process samples
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    let rows = outcome.stat_lines().split_off(1);
    assert_eq!(
        rows,
        [
            "03:04:05;Test_Main;1.25;0.50;;11;12;13;14;;;;;;;",
            "03:04:09;Test_Main;2.25;0.50;0;11;12;13;14;;;;;;;",
        ]
    );
    let sample = "cat /proc/uptime && grep '^cpu' /proc/stat && cat /proc/meminfo";
    let processes = "cat /proc/uptime && grep '^cpu' /proc/stat && echo '=== processes' && \
                     { cat /proc/[0-9]*/stat 2>/dev/null || [ $? -eq 1 ]; }";
    let memory = "for pid in 1 42 77; do echo \"=== $pid\"; cat \"/proc/$pid/smaps\" 2>/dev/null; case $? in \
                  0) read -r _ 2>/dev/null <\"/proc/$pid/smaps\" || echo '=== ended';; \
                  1) if [ -e \"/proc/$pid\" ]; then echo '=== unreadable'; else echo '=== ended'; fi;; \
                  *) exit 1;; esac; done";
    assert_eq!(
        server.commands(),
        [
            "if [ -r /etc/issue ]; then cat /etc/issue; fi",
            processes,
            memory,
            sample,
            sample,
            processes,
            memory
        ]
    );
}

/// @verifies: REQ-CON-003 -- trigger "a password is configured", asserts response "log in to the
/// SSH host with the configured user name and password"
///
/// STATEMENT: When a password is configured, the device connection shall log in to the SSH host
/// with the configured user name and password.
#[test]
fn req_req_con_003_password_login() {
    // Given: a host that accepts one user with one password
    let dir = TempDir::new().expect("temporary directory");
    let server = SshServer::start(Setup::default());
    server.trust(dir.path());

    // When: a recording is made with both configured
    let outcome = server.record(dir.path(), "", &["-t", "1"], &options(dir.path()));

    // Then: the host accepted exactly that login
    let login = Login {
        user: USER.to_owned(),
        credential: Credential::Password(PASSWORD.to_owned()),
        accepted: true,
    };
    assert_eq!(server.logins(), [login]);
    assert_eq!(outcome.code, 0, "{}", outcome.err);
}

/// @verifies: REQ-CON-004 -- trigger "the SSH host has not accepted a password", asserts response
/// "log in with the user's SSH key files"
///
/// STATEMENT: When the SSH host has not accepted a password, the device connection shall log in
/// with the user's SSH key files.
#[test]
fn req_req_con_004_key_login() {
    // Given: a host that refuses the password and accepts the key of one of the user's key files
    let dir = TempDir::new().expect("temporary directory");
    let key = new_key(Algorithm::Ed25519);
    let text = key.to_openssh(LineEnding::LF).expect("a printable key");
    write_ssh_file(dir.path(), "id_ed25519", &text);
    let server = SshServer::start(Setup {
        password: None,
        public_key: Some(key.public_key().clone()),
        ..Setup::default()
    });
    server.trust(dir.path());

    // When: a recording is made
    let outcome = server.record(dir.path(), "", &["-t", "1"], &options(dir.path()));

    // Then: the host refused the password and accepted the key
    let logins: Vec<(bool, bool)> = server
        .logins()
        .iter()
        .map(|login| {
            let by_key = matches!(&login.credential, Credential::Key(used)
                if used.key_data() == key.public_key().key_data());
            (by_key, login.accepted)
        })
        .collect();
    assert_eq!(logins, [(false, false), (true, true)]);
    assert_eq!(outcome.code, 0, "{}", outcome.err);
}

/// @verifies: REQ-CON-008 -- trigger "a device command does not end with exit status 0 and complete
/// output on the SSH host", asserts response "fail with an error naming the host and the cause"
///
/// STATEMENT: If a device command does not end with exit status 0 and complete output on the SSH
/// host, the device connection shall fail with an error naming the host and the cause.
#[test]
fn req_req_con_008_incomplete_device_command() {
    // Given: hosts whose first or second command does not end with exit status 0 and complete output
    let failed = || Reply::Output {
        stdout: "1000.00 500.00\n".to_owned(),
        stderr: "grep: broken\n".to_owned(),
        status: 3,
    };
    // Complete, so that only the missing exit status or end of the channel tells that it is not.
    fn complete() -> String {
        let Reply::Output { stdout, .. } = Reply::sample() else {
            unreachable!("a sample is an output");
        };
        stdout
    }
    let cut_off = || Reply::CutOff(complete());
    let lost_after_status = || Reply::LostAfterStatus(complete());
    let short = Duration::from_millis(200);
    let long = ConnectOptions::default().command_limit;
    type Failing = fn() -> Reply;
    let cases: [(Failing, usize, Duration, &str); 5] = [
        (|| Reply::Disconnect, 2, long, "connection lost"),
        (lost_after_status, 2, long, "connection lost"),
        (failed, 2, long, "exit status: 3): grep: broken"),
        (cut_off, 2, long, "without an exit status"),
        (|| Reply::Silence, 1, short, "no answer within 200ms"),
    ];
    for (reply, failing, command_limit, cause) in cases {
        let dir = TempDir::new().expect("temporary directory");
        let server = SshServer::start(Setup {
            reply: Box::new(move |command, number| {
                if command.contains("/proc/meminfo") && number == failing {
                    reply()
                } else {
                    Reply::healthy(command)
                }
            }),
            ..Setup::default()
        });
        server.trust(dir.path());
        let options = ConnectOptions {
            command_limit,
            ..options(dir.path())
        };

        // When: a longer recording is made
        let outcome = server.record(dir.path(), NO_RECONNECT, &["-t", "60"], &options);

        // Then: it fails with the host and the cause, and only complete samples are recorded
        assert_eq!(outcome.code, 1, "{cause}");
        assert!(outcome.err.contains("127.0.0.1"), "{}", outcome.err);
        assert!(outcome.err.contains(cause), "{cause}: {}", outcome.err);
        assert_eq!(outcome.stat_lines().len(), failing, "{cause}");
        assert_eq!(server.sample_commands().len(), failing, "{cause}");
    }
}

#[test]
fn a_connection_lost_in_a_process_sample_records_no_row_of_it() {
    // Complete, so that only the missing end of the channel tells that it is not.
    fn lost_after_status() -> Reply {
        let processes = "=== processes";
        let Reply::Output { stdout, .. } = Reply::healthy(processes) else {
            unreachable!("a healthy answer is an output");
        };
        Reply::LostAfterStatus(stdout)
    }
    type Failing = fn() -> Reply;
    let cases: [(Failing, usize); 4] = [
        (|| Reply::Disconnect, 1),
        (|| Reply::Disconnect, 2),
        (lost_after_status, 1),
        (lost_after_status, 2),
    ];
    for (reply, failing) in cases {
        // Given: a host that drops the connection at the first or the second process sample
        let dir = TempDir::new().expect("temporary directory");
        let server = SshServer::start(Setup {
            reply: Box::new(move |command, number| {
                if command.contains("=== processes") && number == failing {
                    reply()
                } else {
                    Reply::healthy(command)
                }
            }),
            ..Setup::default()
        });
        server.trust(dir.path());

        // When: a recording is made
        let outcome = server.record(dir.path(), NO_RECONNECT, &["-t", "1"], &options(dir.path()));

        // Then: it fails, and only the three rows of each complete process sample are there
        assert_eq!(outcome.code, 1, "{failing}");
        assert!(outcome.err.contains("connection lost"), "{}", outcome.err);
        let lines = lines_of(&outcome.result().join("sysProc.csv"));
        assert_eq!(lines.len(), 1 + 3 * (failing - 1), "{failing}: {lines:?}");
    }
}

#[test]
fn a_connection_lost_in_a_later_group_of_process_memory_keeps_the_rows_before() {
    // Given: a host with 25 processes that drops the connection, after exit status 0, when their
    // second group of memory is read
    let dir = TempDir::new().expect("temporary directory");
    let processes: String = (1..=25)
        .map(|pid| format!("{pid} (p) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n"))
        .collect();
    let server = SshServer::start(Setup {
        reply: Box::new(move |command, _| {
            if command.contains("=== processes") {
                return Reply::Output {
                    stdout: process_sample("1000.00 500.00", &processes).expect("an output"),
                    stderr: String::new(),
                    status: 0,
                };
            }
            match Reply::healthy(command) {
                Reply::Output { stdout, .. } if command.starts_with("for pid in 21 ") => {
                    Reply::LostAfterStatus(stdout)
                }
                reply => reply,
            }
        }),
        ..Setup::default()
    });
    server.trust(dir.path());

    // When: a recording is made
    let outcome = server.record(dir.path(), NO_RECONNECT, &["-t", "1"], &options(dir.path()));

    // Then: it fails, the log says why, and the rows of the first group stay
    assert_eq!(outcome.code, 1);
    assert!(outcome.err.contains("connection lost"), "{}", outcome.err);
    let rows = lines_of(&outcome.result().join("sysSmaps.csv"));
    assert_eq!(rows.len(), 21, "{rows:?}");
    let log = lines_of(&outcome.result().join("test.log"));
    let last = log.last().expect("a line");
    assert!(
        last.contains("Recording failed: ") && last.ends_with("connection lost"),
        "{last}"
    );
}

/// A configuration that records an ADB device into `<dir>/result`; `settings` are further lines of
/// the section `host`.
fn adb_config(dir: &Path, settings: &str) -> String {
    format!(
        "host:\n  connection: adb\n{settings}result_dir: {}\n",
        dir.join("result").display()
    )
}

/// @verifies: REQ-CON-011 -- precondition "the connection type is adb", asserts response "run
/// device commands on the configured ADB device"
///
/// STATEMENT: While the connection type is adb, the device connection shall run device commands on
/// the configured ADB device.
#[test]
fn req_req_con_011_adb_device() {
    // Given: a configuration that names one ADB device, and an `adb` that notes its calls
    let dir = TempDir::new().expect("temporary directory");
    let options = fake_adb(dir.path(), HEALTHY);
    let config = adb_config(dir.path(), "  serial: emulator-5554\n");

    // When: a recording is made
    let before = uptime();
    let outcome = run_config(
        dir.path(),
        &config,
        &["test", "base_load", "-t", "1"],
        &|host: &Host| connect(host, &options),
        &FakeClock::new(),
    );
    let after = uptime();

    // Then: every command went to that device, the sample among them, and the values are its own
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    let calls = calls(dir.path());
    for call in &calls {
        assert_eq!(call.len(), 4, "{call:?}");
        assert_eq!(call[..3], ["-s", "emulator-5554", "shell"], "{call:?}");
    }
    assert!(
        calls.iter().any(|call| call[3].contains("/proc/meminfo")),
        "{calls:?}"
    );
    let row = outcome.stat_lines().remove(1);
    let field = row.split(';').nth(2).expect("uptime");
    let recorded: f64 = field.parse().expect("a number");
    assert!(
        (before..=after).contains(&recorded),
        "{before} {recorded} {after}"
    );
    let log = lines_of(&outcome.result().join("test.log"));
    assert!(
        log.iter()
            .any(|line| line.ends_with("Device: adb device emulator-5554")),
        "{log:?}"
    );
}

/// The body of a fake `adb` that answers the second sample command with `answer`.
fn failing_second_sample(dir: &Path, answer: &str) -> String {
    let count = dir.join("samples");
    format!(
        "case $command in *meminfo*)\n\
         echo >> '{0}'\n\
         if [ \"$(wc -l < '{0}')\" -eq 2 ]; then\n{answer}\nfi;;\n\
         esac\n{HEALTHY}",
        count.display()
    )
}

/// @verifies: REQ-CON-012 -- trigger "a device command does not end with exit status 0 and complete
/// output on the ADB device", asserts response "fail with an error naming the device and the cause"
///
/// STATEMENT: If a device command does not end with exit status 0 and complete output on the ADB
/// device, the device connection shall fail with an error naming the device and the cause.
#[test]
fn req_req_con_012_incomplete_adb_command() {
    // Given: devices whose second sample does not end with exit status 0 and complete output; all
    // but the last give the whole sample, so that only the ending tells
    let cases = [
        (
            "sh -c \"$command\" | sed '$d'; exit 0",
            "without an exit status",
        ),
        (
            "sh -c \"$command\" | sed '$d'\n\
             printf '* daemon started successfully\\nerror: closed\\n' >&2; exit 1",
            "error: closed",
        ),
        (
            "sh -c \"$command\" | sed '$d'; echo '=== exit 3'; echo 'grep: broken' >&2; exit 0",
            "exit status: 3): grep: broken",
        ),
        (
            "sh -c \"$command\" | head -c 40; exit 0",
            "without an exit status",
        ),
    ];
    for (answer, cause) in cases {
        let dir = TempDir::new().expect("temporary directory");
        let options = fake_adb(dir.path(), &failing_second_sample(dir.path(), answer));

        // When: a longer recording is made
        let outcome = run_config(
            dir.path(),
            &adb_config(dir.path(), NO_RECONNECT),
            &["test", "base_load", "-t", "60"],
            &|host: &Host| connect(host, &options),
            &FakeClock::new(),
        );

        // Then: it fails with the device and the cause, and only the complete sample is recorded
        assert_eq!(outcome.code, 1, "{cause}");
        assert!(outcome.err.contains("adb device"), "{}", outcome.err);
        assert!(outcome.err.contains(cause), "{cause}: {}", outcome.err);
        assert_eq!(outcome.stat_lines().len(), 2, "{cause}");
        let samples = calls(dir.path())
            .iter()
            .filter(|call| call[1].contains("/proc/meminfo"))
            .count();
        assert_eq!(samples, 2, "{cause}");
    }

    // Given: a device that does not answer in time; asked without a recording, whose healthy
    // commands could pass the short limit on a loaded machine
    let dir = TempDir::new().expect("temporary directory");
    let body = format!("case $command in *meminfo*) sleep 60;; esac\n{HEALTHY}");
    let options = ConnectOptions {
        command_limit: Duration::from_millis(200),
        ..fake_adb(dir.path(), &body)
    };
    let host = Host::Adb(AdbHost {
        serial: None,
        reconnect: true,
    });
    let mut device = connect(&host, &options).expect("a device");

    // When: a command takes longer
    let result = device.execute("cat /proc/meminfo");

    // Then: the error names the device and the limit
    let error = result.expect_err("no answer in time").to_string();
    assert_eq!(error, "adb device: no answer within 200ms");
}

/// The error of an SSH connection that ends.
fn lost() -> ConnectionError {
    ConnectionError::Lost {
        host: "192.0.2.1".to_owned(),
    }
}

/// The error of a device that cannot be reached for `cause`.
fn unreachable(cause: &str) -> ConnectionError {
    ConnectionError::Unreachable {
        host: "192.0.2.1".to_owned(),
        cause: cause.to_owned(),
    }
}

/// @verifies: REQ-CON-013 -- trigger "a restart is requested", asserts response "restart the device
/// and connect to it again"
///
/// STATEMENT: When a restart is requested, the device connection shall restart the device and
/// connect to it again.
#[test]
fn req_req_con_013_device_restart() {
    // Given: an SSH host, up for 20 s, that still runs at the first new connection, refuses two and
    // then answers with an uptime of 21 s, which is too small for a device that kept running
    let dir = TempDir::new().expect("temporary directory");
    let clock = FakeClock::new();
    let uptime = |text: &str| Ok(format!("{text} 1.00\n"));
    let before = FakeDevice::new([])
        .with_uptimes([uptime("20.00")])
        .answering("reboot", [Err(lost())]);
    let running = FakeDevice::new([]).with_uptimes([uptime("21.00")]);
    let sample =
        "21.50 1.00\ncpu 1 2 3 4\ncpu0 1\nMemTotal: 1 kB\nMemFree: 1 kB\nMemAvailable: 1 kB\n"
            .to_owned();
    let restarted = FakeDevice::new([Ok(sample)]).with_uptimes([uptime("21.00")]);
    let times = RefCell::new(Vec::new());
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        times.borrow_mut().push(clock.elapsed().as_secs());
        match times.borrow().len() {
            1 => Ok(Box::new(before.clone())),
            2 => Ok(Box::new(running.clone())),
            3 | 4 => Err(unreachable("connection refused")),
            _ => Ok(Box::new(restarted.clone())),
        }
    };

    // When: the scenario startup is recorded
    let config = ssh_config(dir.path());
    let args = ["test", "startup", "-t", "4"];
    let outcome = run_config(dir.path(), &config, &args, &connect, &clock);

    // Then: the device was told once to restart, and what is recorded is the restarted device
    assert_eq!((outcome.code, outcome.err.as_str()), (0, ""));
    assert_eq!(before.commands(), [UPTIME_COMMAND, "reboot"]);
    assert_eq!(running.commands(), [UPTIME_COMMAND]);
    assert_eq!(*times.borrow(), [0, 1, 2, 3, 4]);
    let commands = restarted.commands();
    assert!(!commands.iter().any(|one| one == "reboot"), "{commands:?}");
    assert_eq!(
        outcome.stat_lines().split_off(1),
        ["03:04:09;Test_Main;21.50;1.00;;1;2;3;4;;;;;;;"]
    );
}

/// @verifies: REQ-CON-014 -- trigger "the device does not answer as restarted in time", asserts
/// response "fail with an error naming the cause"
///
/// STATEMENT: If the device does not answer as restarted in time, the device connection shall fail
/// with an error naming the cause.
#[test]
fn req_req_con_014_failed_restart() {
    let refused = || {
        Err(ConnectionError::CommandFailed {
            host: "192.0.2.1".to_owned(),
            status: "exit status: 1".to_owned(),
            message: "Operation not permitted".to_owned(),
        })
    };
    let done = || Ok(String::new());
    let last = "192.0.2.1: cannot connect: no route to host";
    // The answer to `reboot`, whether the device answers afterwards, the seconds until the error,
    // and its cause
    for (reboot, answers, seconds, cause) in [
        (
            refused(),
            true,
            10,
            "exit status: 1): Operation not permitted",
        ),
        (done(), true, 300, "it still runs"),
        (done(), false, 300, last),
    ] {
        // Given: a device that refuses to restart, one that keeps running, or one that stays away
        let dir = TempDir::new().expect("temporary directory");
        let clock = FakeClock::new();
        let device = FakeDevice::new([])
            .running(&clock, 20.0)
            .answering("reboot", [reboot]);
        let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
            if clock.elapsed().is_zero() || answers {
                Ok(Box::new(device.clone()))
            } else {
                Err(unreachable("no route to host"))
            }
        };

        // When: the scenario startup is given
        let config = ssh_config(dir.path());
        let args = ["test", "startup", "-t", "4"];
        let outcome = run_config(dir.path(), &config, &args, &connect, &clock);

        // Then: it fails with the cause after that time, and nothing is recorded
        assert_eq!(outcome.code, 1, "{cause}");
        let start = format!("error: the device has not restarted within {seconds}s: ");
        assert!(outcome.err.starts_with(&start), "{}", outcome.err);
        assert!(outcome.err.contains(cause), "{cause}: {}", outcome.err);
        assert_eq!(clock.elapsed(), Duration::from_secs(seconds), "{cause}");
        assert!(outcome.results.is_empty(), "{:?}", outcome.results);
    }
}

/// How a device behaves until its DLT messages are there.
#[derive(Clone, Copy)]
enum Hold {
    /// Its first sample waits for the file `dlt.ready`.
    Sample,
    /// Every sample takes 10 ms until then: time for `dlt-receive` to end and be started again.
    Slow,
    /// Its first sample waits until the process named in the file `pid` has ended.
    Ended,
}

/// A device that holds the recording for `dlt-receive`, so that no outcome depends on a race
/// although the clock is a fake.
struct Holding {
    device: FakeDevice,
    ready: PathBuf,
    hold: Hold,
}

impl DeviceConnection for Holding {
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        if command.contains("/proc/meminfo") && !self.ready.exists() {
            match self.hold {
                Hold::Sample => until("the DLT messages", || self.ready.exists()),
                Hold::Ended => until("the end of dlt-receive", || {
                    let pid = fs::read_to_string(self.ready.with_file_name("pid"));
                    pid.is_ok_and(|pid| {
                        // Not yet reaped, or reaped by an earlier check.
                        fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
                            .map_or(true, |stat| stat.contains(") Z "))
                    })
                }),
                Hold::Slow => thread::sleep(Duration::from_millis(10)),
            }
        }
        self.device.execute(command)
    }
}

/// Each kind of device: its configuration, the address its DLT messages come from, its name in
/// errors and the number of `adb forward` calls.
fn dlt_devices(dir: &Path) -> [(String, &'static str, &'static str, usize); 3] {
    let local = local_config(dir);
    let adb = local.replace("connection: local", "connection: adb");
    [
        (local, "localhost", "this machine", 0),
        (ssh_config(dir), "192.0.2.1", "root@192.0.2.1", 0),
        (adb, "localhost", "adb device", 2),
    ]
}

/// Records `startup --dlt` for `time` seconds with a fake `dlt-receive` of `body`, from a fake
/// device that restarts.
fn startup_with_dlt(dir: &Path, config: &str, body: &str, hold: Hold, time: &str) -> Outcome {
    let device = FakeDevice::new([sample()])
        .with_uptimes([Ok("900.00 1.00\n".to_owned()), Ok("1.00 1.00\n".to_owned())])
        .answering("reboot", [Ok(String::new())]);
    let options = fake_dlt(dir, fake_adb(dir, HEALTHY), body);
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(Holding {
            device: device.clone(),
            ready: dir.join("dlt.ready"),
            hold,
        }))
    };
    let file = dir.join("config.yaml");
    fs::write(&file, config).expect("writable test directory");
    let file = file.to_str().expect("UTF-8 path");
    let args = ["test", "startup", "--dlt", "-t", time, "-c", file];
    let (code, out, err) = run_dlt(
        &args,
        &connect,
        &|host| dlt_receiver(host, &options),
        &FakeClock::new(),
    );
    Outcome {
        code,
        out,
        err,
        results: directories(&dir.join("result")),
    }
}

/// Shell text that notes the process ID of a fake, for [`Hold::Ended`].
const NOTE_PID: &str = "echo $$ > \"$here/pid.new\"; mv \"$here/pid.new\" \"$here/pid\"";

/// @verifies: REQ-CON-015 -- precondition "a recording with DLT messages runs", asserts response
/// "write the DLT messages of the device to the DLT file"
///
/// STATEMENT: While a recording with DLT messages runs, the device connection shall write the DLT
/// messages of the device to the DLT file.
#[test]
fn req_req_con_015_dlt_messages() {
    for number in 0..3 {
        // Given: a device and a `dlt-receive` that gets one message at once and one when it is ended
        let dir = TempDir::new().expect("temporary directory");
        let dir = dir.path();
        let (config, address, _, forwards) = dlt_devices(dir)[number].clone();

        // When: a startup is recorded with DLT messages
        let outcome = startup_with_dlt(dir, &config, RECEIVING, Hold::Sample, "1");

        // Then: the DLT file holds both, from one program asked at the address of that device
        assert_eq!(outcome.code, 0, "{}", outcome.err);
        let file = outcome.result().join("Startup_Log.dlt");
        assert_eq!(lines_of(&file), ["first last"], "{address}");
        assert_eq!(dlt_calls(dir), [format!("{address} -o {}", file.display())]);
        assert_eq!(calls(dir).len(), forwards, "{address}");
    }
}

/// @verifies: REQ-CON-016 -- trigger "the DLT connection is lost before a DLT message has been
/// received", asserts response "connect to the DLT daemon again"
///
/// STATEMENT: If the DLT connection is lost before a DLT message has been received, the device
/// connection shall connect to the DLT daemon again.
#[test]
fn req_req_con_016_late_dlt_daemon() {
    for number in 0..3 {
        // Given: a `dlt-receive` that ends twice without a message and receives the third time
        let dir = TempDir::new().expect("temporary directory");
        let dir = dir.path();
        let (config, address, _, _) = dlt_devices(dir)[number].clone();
        let body =
            format!("if [ $(wc -l < \"$here/dlt.log\") -lt 3 ]; then exit 1; fi\n{RECEIVING}");

        // When: a startup is recorded with DLT messages
        let outcome = startup_with_dlt(dir, &config, &body, Hold::Slow, "4000");

        // Then: it was started three times and the messages are there
        assert_eq!(outcome.code, 0, "{}", outcome.err);
        assert_eq!(dlt_calls(dir).len(), 3, "{address}");
        let file = outcome.result().join("Startup_Log.dlt");
        assert_eq!(lines_of(&file), ["first last"], "{address}");
    }
}

/// @verifies: REQ-CON-017 -- trigger "the DLT connection is lost after a DLT message has been
/// received", asserts response "fail with an error naming the device and the cause"
///
/// STATEMENT: If the DLT connection is lost after a DLT message has been received, the device
/// connection shall fail with an error naming the device and the cause.
#[test]
fn req_req_con_017_lost_dlt_connection() {
    for number in 0..3 {
        // Given: a `dlt-receive` that gets a message and ends
        let dir = TempDir::new().expect("temporary directory");
        let dir = dir.path();
        let (config, _, device, _) = dlt_devices(dir)[number].clone();
        let body = format!("{NOTE_PID}\nprintf first > \"$3\"; echo gone >&2; exit 1");

        // When: a startup is recorded with DLT messages
        let outcome = startup_with_dlt(dir, &config, &body, Hold::Ended, "20");

        // Then: it fails with the device and the cause, keeps its rows and the message
        assert_eq!(outcome.code, 1, "{}", outcome.err);
        let error = format!("{device}: no DLT recording: dlt-receive ended (exit status: 1): gone");
        assert!(outcome.err.contains(&error), "{}", outcome.err);
        assert_eq!(outcome.stat_lines().len(), 2, "{device}");
        assert_eq!(dlt_calls(dir).len(), 1, "{device}");
        let file = outcome.result().join("Startup_Log.dlt");
        assert_eq!(lines_of(&file), ["first"], "{device}");
    }
}

/// @verifies: REQ-CON-018 -- trigger "no DLT message has been received when the recording ends",
/// asserts response "fail with an error naming the device"
///
/// STATEMENT: If no DLT message has been received when the recording ends, the device connection
/// shall fail with an error naming the device.
#[test]
fn req_req_con_018_no_dlt_message() {
    for number in 0..3 {
        // Given: a `dlt-receive` that is refused every time
        let dir = TempDir::new().expect("temporary directory");
        let dir = dir.path();
        let (config, _, device, _) = dlt_devices(dir)[number].clone();
        let body = format!("{NOTE_PID}\necho refused >&2; exit 1");

        // When: a startup is recorded with DLT messages
        let outcome = startup_with_dlt(dir, &config, &body, Hold::Ended, "20");

        // Then: it fails with the device and the last cause, after the whole recording
        assert_eq!(outcome.code, 1, "{}", outcome.err);
        let error = format!(
            "{device}: no DLT recording: no message received; \
             dlt-receive ended (exit status: 1): refused"
        );
        assert!(outcome.err.contains(&error), "{}", outcome.err);
        let rows = outcome.stat_lines();
        assert!(
            rows.iter().any(|row| row.contains(";Test_Main;")),
            "{rows:?}"
        );
    }
}
