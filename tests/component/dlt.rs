//! The receiver of DLT messages, against fake `dlt-receive` and `adb` programs.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use sysperf_recorder::{
    AdbHost, ConnectOptions, ConnectionError, DltReceiver, Host, Interrupt, SshHost, dlt_receiver,
};
use tempfile::TempDir;

use crate::support::adb::{HEALTHY, calls as adb_calls, fake_adb};
use crate::support::dlt::{RECEIVING, calls, fake_dlt};

/// Each kind of device and the address its messages come from.
fn hosts() -> [(Host, &'static str); 3] {
    let ssh = SshHost {
        name: "192.0.2.1".to_owned(),
        port: 2222,
        username: "root".to_owned(),
        password: None,
        accept_new_host_key: false,
    };
    let serial = Some("emulator-5554".to_owned());
    [
        (Host::Local, "localhost"),
        (Host::Ssh(ssh), "192.0.2.1"),
        (Host::Adb(AdbHost { serial }), "localhost"),
    ]
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "not in time: {what}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn options(dir: &Path, body: &str) -> ConnectOptions {
    fake_dlt(dir, fake_adb(dir, HEALTHY), body)
}

/// A program that notes its process in `pid`, for [`wait_for_end`].
const NOTE_PID: &str = "echo $$ > \"$here/pid.new\"; mv \"$here/pid.new\" \"$here/pid\"";

/// Waits until the program that ran [`NOTE_PID`] has ended and is not yet reaped: a zombie.
fn wait_for_end(dir: &Path) {
    wait("an end", || {
        let pid = fs::read_to_string(dir.join("pid")).unwrap_or_default();
        fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .is_ok_and(|stat| stat.contains(") Z "))
    });
}

/// Calls `check` until it fails.
fn failure(receiver: &mut dyn DltReceiver) -> ConnectionError {
    let mut result = Ok(());
    wait("a failed check", || {
        result = receiver.check();
        result.is_err()
    });
    result.expect_err("a failure")
}

#[test]
fn a_connection_that_ends_without_a_message_is_made_again_and_the_forwarding_stays() {
    for (host, address) in hosts() {
        let dir = TempDir::new().expect("temporary directory");
        let dir = dir.path();
        let body = format!(
            // A refused try leaves its file behind, still empty.
            "if [ $(wc -l < \"$here/dlt.log\") -lt 3 ]; then : > \"$3\"; echo refused >&2; exit 0; fi\n{RECEIVING}"
        );
        let mut receiver = dlt_receiver(&host, &options(dir, &body)).expect("a program");
        let file = dir.join("a.dlt");

        receiver.start(&file).expect("a start");
        wait("a message", || {
            receiver.check().expect("no failure");
            dir.join("dlt.ready").exists()
        });
        receiver.stop().expect("an end");

        assert_eq!(fs::read_to_string(&file).expect("a file"), "first last");
        let call = format!("{address} -o {}", file.display());
        assert_eq!(calls(dir), [call.as_str(); 3], "{host}");
        let adb = adb_calls(dir);
        let expected: &[&[&str]] = if matches!(host, Host::Adb(_)) {
            &[
                &[
                    "-s",
                    "emulator-5554",
                    "forward",
                    "--no-rebind",
                    "tcp:3490",
                    "tcp:3490",
                ],
                &["-s", "emulator-5554", "forward", "--remove", "tcp:3490"],
            ]
        } else {
            &[]
        };
        assert_eq!(adb, expected, "{host}");
    }
}

#[test]
fn a_connection_that_ends_after_a_message_is_an_error() {
    for (host, _) in hosts() {
        let dir = TempDir::new().expect("temporary directory");
        let body = "printf first > \"$3\"; echo 'lost it' >&2; exit 0";
        let mut receiver = dlt_receiver(&host, &options(dir.path(), body)).expect("a program");
        receiver.start(&dir.path().join("a.dlt")).expect("a start");

        let error = failure(receiver.as_mut());

        let expected =
            format!("{host}: no DLT recording: dlt-receive ended (exit status: 0): lost it");
        assert_eq!(error.to_string(), expected);
        assert_eq!(calls(dir.path()).len(), 1);
        assert_eq!(receiver.stop(), Ok(()));
    }
}

#[test]
fn a_device_that_never_accepts_is_an_error_at_the_end() {
    for (host, _) in hosts() {
        let dir = TempDir::new().expect("temporary directory");
        let body = format!(": > \"$3\"; echo refused >&2; {NOTE_PID}; exit 3");
        let mut receiver = dlt_receiver(&host, &options(dir.path(), &body)).expect("a program");
        receiver.start(&dir.path().join("a.dlt")).expect("a start");
        wait_for_end(dir.path());

        let error = receiver.stop().expect_err("no message");

        assert!(
            error
                .to_string()
                .ends_with("no message received; dlt-receive ended (exit status: 3): refused"),
            "{error}"
        );
    }
}

#[test]
fn a_connection_lost_after_a_message_and_noticed_only_at_the_end_is_an_error() {
    let dir = TempDir::new().expect("temporary directory");
    let body = format!("printf first > \"$3\"; echo 'lost it' >&2; {NOTE_PID}; exit 0");
    let mut receiver = dlt_receiver(&Host::Local, &options(dir.path(), &body)).expect("a program");
    receiver.start(&dir.path().join("a.dlt")).expect("a start");
    wait_for_end(dir.path());

    let error = receiver.stop().expect_err("a lost connection");

    assert_eq!(
        error.to_string(),
        "this machine: no DLT recording: dlt-receive ended (exit status: 0): lost it"
    );
}

#[test]
fn a_program_that_ignores_the_end_is_killed() {
    let dir = TempDir::new().expect("temporary directory");
    let body = "trap '' TERM; echo $$ > \"$here/pid.new\"; mv \"$here/pid.new\" \"$here/pid\"\n\
                while :; do sleep 0.01; done";
    let options = ConnectOptions {
        command_limit: Duration::from_millis(500),
        ..options(dir.path(), body)
    };
    let mut receiver = dlt_receiver(&Host::Local, &options).expect("a program");
    receiver.start(&dir.path().join("a.dlt")).expect("a start");
    wait("the program", || dir.path().join("pid").exists());

    let error = receiver.stop().expect_err("a killed program");

    assert!(error.to_string().contains("did not end"), "{error}");
    let pid = fs::read_to_string(dir.path().join("pid")).expect("a pid");
    wait("its end", || !Path::new("/proc").join(pid.trim()).exists());
}

#[test]
fn a_missing_program_is_noticed_before_the_start() {
    for (host, _) in hosts() {
        let options = ConnectOptions {
            dlt_receive: "/none/dlt-receive".into(),
            ..ConnectOptions::default()
        };

        let error = dlt_receiver(&host, &options).err().expect("no program");

        assert!(
            error.to_string().contains("dlt-receive: No such file"),
            "{error}"
        );
    }
}

#[test]
fn a_refused_forwarding_is_an_error_and_not_removed() {
    let dir = TempDir::new().expect("temporary directory");
    let options = options(dir.path(), RECEIVING);
    fs::write(dir.path().join("no-forward"), "").expect("writable test directory");
    let host = Host::Adb(AdbHost { serial: None });
    let mut receiver = dlt_receiver(&host, &options).expect("a program");

    let error = receiver
        .start(&dir.path().join("a.dlt"))
        .expect_err("no forwarding");

    assert_eq!(
        error.to_string(),
        "adb device: no DLT recording: adb forward: adb: no forward"
    );
    assert_eq!(receiver.stop(), Ok(()));
    assert_eq!(
        adb_calls(dir.path()),
        [["forward", "--no-rebind", "tcp:3490", "tcp:3490"]]
    );
    assert_eq!(calls(dir.path()), [""; 0]);
}

#[test]
fn the_end_is_clean_after_an_interrupt() {
    let dir = TempDir::new().expect("temporary directory");
    let interrupt = Interrupt::default();
    let options = ConnectOptions {
        interrupt: interrupt.clone(),
        ..options(dir.path(), RECEIVING)
    };
    let host = Host::Adb(AdbHost { serial: None });
    let mut receiver = dlt_receiver(&host, &options).expect("a program");
    let file = dir.path().join("a.dlt");
    receiver.start(&file).expect("a start");
    wait("a message", || dir.path().join("dlt.ready").exists());
    interrupt.trigger();

    assert_eq!(receiver.stop(), Ok(()));

    assert_eq!(fs::read_to_string(&file).expect("a file"), "first last");
    let last = adb_calls(dir.path()).pop().expect("a call");
    assert_eq!(last, ["forward", "--remove", "tcp:3490"]);
}

#[test]
fn a_forwarding_made_while_an_interrupt_arrives_is_removed() {
    let dir = TempDir::new().expect("temporary directory");
    let interrupt = Interrupt::default();
    let options = ConnectOptions {
        interrupt: interrupt.clone(),
        ..options(dir.path(), RECEIVING)
    };
    // `adb` ends only well after the interrupt.
    let hold = dir.path().join("hold-forward");
    fs::write(&hold, "").expect("writable test directory");
    let forwarding = dir.path().join("forwarding");
    let mut receiver =
        dlt_receiver(&Host::Adb(AdbHost { serial: None }), &options).expect("a program");
    let watcher = thread::spawn(move || {
        wait("adb", || forwarding.exists());
        interrupt.trigger();
        thread::sleep(Duration::from_millis(200));
        fs::remove_file(&hold).expect("writable test directory");
    });

    let result = receiver.start(&dir.path().join("a.dlt"));

    watcher.join().expect("the watcher");
    assert!(
        matches!(result, Err(ConnectionError::Interrupted(_))),
        "{result:?}"
    );
    assert_eq!(receiver.stop(), Ok(()));
    let last = adb_calls(dir.path()).pop().expect("a call");
    assert_eq!(last, ["forward", "--remove", "tcp:3490"]);
}

#[test]
fn no_message_while_the_program_still_runs_is_an_error_without_a_cause() {
    for (host, _) in hosts() {
        let dir = TempDir::new().expect("temporary directory");
        // As with a port that a firewall drops: the try goes on.
        let body = ": > \"$here/dlt.ready\"; while :; do sleep 0.01; done";
        let mut receiver = dlt_receiver(&host, &options(dir.path(), body)).expect("a program");
        receiver.start(&dir.path().join("a.dlt")).expect("a start");
        wait("the program", || dir.path().join("dlt.ready").exists());
        receiver.check().expect("no failure");

        let error = receiver.stop().expect_err("no message");

        let expected = format!("{host}: no DLT recording: no message received");
        assert_eq!(error.to_string(), expected);
    }
}

#[test]
fn a_forwarding_without_an_answer_is_an_error_and_is_not_removed() {
    let dir = TempDir::new().expect("temporary directory");
    let options = ConnectOptions {
        command_limit: Duration::from_secs(2),
        ..options(dir.path(), RECEIVING)
    };
    fs::write(dir.path().join("hold-forward"), "").expect("writable test directory");
    let host = Host::Adb(AdbHost { serial: None });
    let mut receiver = dlt_receiver(&host, &options).expect("a program");

    let error = receiver
        .start(&dir.path().join("a.dlt"))
        .expect_err("no answer");

    assert_eq!(
        error.to_string(),
        "adb device: no DLT recording: adb forward: no answer; if the port stays forwarded, \
         run adb forward --remove tcp:3490"
    );
    assert_eq!(receiver.stop(), Ok(()));
    assert_eq!(
        adb_calls(dir.path()),
        [["forward", "--no-rebind", "tcp:3490", "tcp:3490"]]
    );
}

#[test]
fn a_forwarding_that_cannot_be_removed_is_an_error_after_a_good_recording() {
    let dir = TempDir::new().expect("temporary directory");
    let host = Host::Adb(AdbHost { serial: None });
    let mut receiver = dlt_receiver(&host, &options(dir.path(), RECEIVING)).expect("a program");
    let file = dir.path().join("a.dlt");
    receiver.start(&file).expect("a start");
    wait("a message", || dir.path().join("dlt.ready").exists());
    fs::write(dir.path().join("no-forward"), "").expect("writable test directory");

    let error = receiver.stop().expect_err("a forwarding left behind");

    assert_eq!(
        error.to_string(),
        "adb device: no DLT recording: adb forward: adb: no forward"
    );
    assert_eq!(fs::read_to_string(&file).expect("a file"), "first last");
}

#[test]
fn a_program_that_ends_without_a_word_gives_a_cause_without_a_colon() {
    let dir = TempDir::new().expect("temporary directory");
    let body = "printf first > \"$3\"; exit 1";
    let mut receiver = dlt_receiver(&Host::Local, &options(dir.path(), body)).expect("a program");
    receiver.start(&dir.path().join("a.dlt")).expect("a start");

    let error = failure(receiver.as_mut());

    assert_eq!(
        error.to_string(),
        "this machine: no DLT recording: dlt-receive ended (exit status: 1)"
    );
}
