//! Component tests of the restart of a device; every device is a fake.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use sysperf_recorder::{Clock, ConnectionError, DeviceConnection, Interrupt, Interrupted, restart};

use crate::support::{FakeClock, FakeDevice, UPTIME_COMMAND};

type Connected = Result<Box<dyn DeviceConnection>, ConnectionError>;

fn host() -> String {
    "192.0.2.1".to_owned()
}

fn interrupted() -> Interrupted {
    let interrupt = Interrupt::default();
    interrupt.trigger();
    interrupt.check().expect_err("a triggered interrupt")
}

/// A device, up for 20 s, whose `reboot` ends with `reboot`.
fn device(clock: &FakeClock, reboot: Result<String, ConnectionError>) -> FakeDevice {
    FakeDevice::new([])
        .running(clock, 20.0)
        .answering("reboot", [reboot])
}

/// Restarts a device whose `reboot` ends with `reboot`, which keeps running for `running` and then
/// has restarted; returns the outcome and the time it took.
fn restart_after(
    reboot: Result<String, ConnectionError>,
    running: Duration,
) -> (Result<(), ConnectionError>, Duration) {
    let clock = FakeClock::new();
    let old = device(&clock, reboot);
    let reconnect = || -> Connected {
        if clock.elapsed() <= running {
            return Ok(Box::new(old.clone()));
        }
        let new = FakeDevice::new([]).with_uptimes([Ok("1.00 1.00\n".to_owned())]);
        Ok(Box::new(new))
    };

    let result = restart(Box::new(old.clone()), &reconnect, &clock);

    (result.map(|_| ()), clock.elapsed())
}

/// Restarts a device that answers the first new connection with `error` and the second one as
/// restarted; returns the outcome and the time it took.
fn restart_meeting(error: ConnectionError) -> (Result<(), ConnectionError>, Duration) {
    let clock = FakeClock::new();
    let old = device(&clock, Ok(String::new()));
    let failed = Cell::new(false);
    let reconnect = || -> Connected {
        if !failed.replace(true) {
            return Err(error.clone());
        }
        let new = FakeDevice::new([]).with_uptimes([Ok("1.00 1.00\n".to_owned())]);
        Ok(Box::new(new))
    };

    let result = restart(Box::new(old), &reconnect, &clock);

    (result.map(|_| ()), clock.elapsed())
}

#[test]
fn a_command_ended_by_the_shutdown_is_no_refusal() {
    let killed = ConnectionError::CommandFailed {
        host: host(),
        status: "exit status: 143".to_owned(),
        message: String::new(),
    };

    let (result, time) = restart_after(Err(killed), Duration::from_secs(3));

    assert_eq!((result, time), (Ok(()), Duration::from_secs(4)));
}

#[test]
fn what_a_device_that_goes_down_does_to_the_command_is_no_refusal() {
    for error in [
        ConnectionError::Lost { host: host() },
        ConnectionError::NoExitStatus { host: host() },
        ConnectionError::Unreachable {
            host: host(),
            cause: "no end line".to_owned(),
        },
        ConnectionError::TimeLimit {
            host: host(),
            limit: Duration::from_secs(30),
        },
    ] {
        // Longer than a device that refused gets.
        let (result, time) = restart_after(Err(error.clone()), Duration::from_secs(12));

        assert_eq!((result, time), (Ok(()), Duration::from_secs(13)), "{error}");
    }
}

#[test]
fn a_refusal_is_reported_when_the_device_still_runs_after_10_seconds() {
    for error in [
        ConnectionError::CommandFailed {
            host: host(),
            status: "exit status: 127".to_owned(),
            message: "reboot: not found".to_owned(),
        },
        ConnectionError::CommandRefused {
            host: host(),
            cause: "no channel".to_owned(),
        },
        ConnectionError::Start {
            host: host(),
            cause: "no adb".to_owned(),
        },
    ] {
        let (result, time) = restart_after(Err(error.clone()), Duration::from_secs(12));

        let limit = Duration::from_secs(10);
        let cause = error.to_string();
        let expected = ConnectionError::NotRestarted { limit, cause };
        assert_eq!((result, time), (Err(expected), limit));
    }
}

#[test]
fn an_error_that_waiting_can_heal_does_not_end_the_wait() {
    for error in [
        ConnectionError::LoginRefused {
            host: host(),
            username: "root".to_owned(),
            skipped_keys: Vec::new(),
        },
        ConnectionError::TimeLimit {
            host: host(),
            limit: Duration::from_secs(20),
        },
    ] {
        let (result, time) = restart_meeting(error.clone());

        assert_eq!((result, time), (Ok(()), Duration::from_secs(2)), "{error}");
    }
}

#[test]
fn an_error_that_waiting_cannot_heal_ends_the_wait_at_once() {
    let file = PathBuf::from("known_hosts");
    for error in [
        ConnectionError::ChangedHostKey {
            host: host(),
            file: file.clone(),
        },
        ConnectionError::UnknownHostKey {
            host: host(),
            fingerprint: "SHA256:x".to_owned(),
        },
        ConnectionError::KnownHosts {
            file,
            cause: "not readable".to_owned(),
        },
        ConnectionError::Interrupted(interrupted()),
    ] {
        let (result, time) = restart_meeting(error.clone());

        // One second passes before the first attempt.
        assert_eq!((result, time), (Err(error), Duration::from_secs(1)));
    }
}

/// A clock on which an interrupt signal arrives during the first wait.
struct InterruptedClock(FakeClock);

impl Clock for InterruptedClock {
    fn now(&self) -> jiff::civil::DateTime {
        self.0.now()
    }

    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, _: Duration) -> Result<(), Interrupted> {
        Err(interrupted())
    }
}

#[test]
fn an_interrupt_ends_the_restart_at_once() {
    let signal = ConnectionError::Interrupted(interrupted());
    let never = || -> Connected { panic!("no attempt after an interrupt") };
    let clock = FakeClock::new();

    let waiting = device(&clock, Ok(String::new()));
    let result = restart(Box::new(waiting), &never, &InterruptedClock(clock.clone()));
    assert_eq!(result.map(|_| ()), Err(signal.clone()));

    let rebooting = device(&clock, Err(signal.clone()));
    let result = restart(Box::new(rebooting), &never, &clock);
    assert_eq!(result.map(|_| ()), Err(signal));
    assert_eq!(clock.elapsed(), Duration::ZERO);
}

#[test]
fn a_device_without_a_readable_uptime_is_not_restarted() {
    for (answer, message) in [
        (
            Ok("soon\n".to_owned()),
            "unexpected uptime of the device: expected the uptime and the idle time, found 'soon'",
        ),
        (
            Err(ConnectionError::Lost { host: host() }),
            "192.0.2.1: connection lost",
        ),
    ] {
        let old = FakeDevice::new([]).with_uptimes([answer]);
        let never = || -> Connected { panic!("nothing to wait for") };

        let result = restart(Box::new(old.clone()), &never, &FakeClock::new());

        let error = result.map(|_| ()).expect_err("no uptime");
        assert_eq!(error.to_string(), message);
        assert_eq!(old.commands(), [UPTIME_COMMAND]);
    }
}

/// A connection that holds a count while it is open.
struct Counted {
    device: FakeDevice,
    _open: Rc<()>,
}

impl DeviceConnection for Counted {
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        self.device.execute(command)
    }
}

#[test]
fn a_connection_is_closed_before_the_next_one_is_opened() {
    let clock = FakeClock::new();
    let open = Rc::new(());
    let counted = |device: FakeDevice| -> Box<dyn DeviceConnection> {
        let open = Rc::clone(&open);
        Box::new(Counted {
            device,
            _open: open,
        })
    };
    let old = device(&clock, Ok(String::new()));
    let reconnect = || -> Connected {
        assert_eq!(Rc::strong_count(&open), 1, "a connection is still open");
        if clock.elapsed() < Duration::from_secs(3) {
            return Ok(counted(old.clone()));
        }
        let new = FakeDevice::new([]).with_uptimes([Ok("1.00 1.00\n".to_owned())]);
        Ok(counted(new))
    };

    let result = restart(counted(old.clone()), &reconnect, &clock);

    assert!(result.is_ok());
    assert_eq!(clock.elapsed(), Duration::from_secs(3));
}

/// The outcome of a restart of a device that never restarts.
fn still_runs() -> ConnectionError {
    ConnectionError::NotRestarted {
        limit: Duration::from_secs(300),
        cause: "it still runs".to_owned(),
    }
}

#[test]
fn the_time_an_answer_takes_does_not_count_as_time_the_device_ran() {
    let clock = FakeClock::new();
    let old = device(&clock, Ok(String::new()));
    let reconnect = || -> Connected {
        // The uptime of when the question is sent, answered 5 s later.
        let uptime = 20 + clock.elapsed().as_secs();
        let new = FakeDevice::new([])
            .with_uptimes([Ok(format!("{uptime}.00 1.00\n"))])
            .delaying(&clock, UPTIME_COMMAND, Duration::from_secs(5));
        Ok(Box::new(new))
    };

    let result = restart(Box::new(old), &reconnect, &clock);

    assert_eq!(result.map(|_| ()), Err(still_runs()));
}

#[test]
fn the_time_without_a_restart_counts_from_the_first_answer() {
    let clock = FakeClock::new();
    let old =
        device(&clock, Ok(String::new())).delaying(&clock, UPTIME_COMMAND, Duration::from_secs(5));
    let reconnect = || -> Connected {
        let same = FakeDevice::new([]).running(&clock, 20.0);
        Ok(Box::new(same))
    };

    let result = restart(Box::new(old), &reconnect, &clock);

    assert_eq!(result.map(|_| ()), Err(still_runs()));
}

#[test]
fn the_300_seconds_run_from_the_reboot_command_to_the_end_of_an_attempt() {
    // How long `reboot` and each answer of an attempt take, and when the wait ends.
    for (reboot, answer, end) in [(20, 0, 300), (0, 10, 308)] {
        let clock = FakeClock::new();
        let old = device(&clock, Ok(String::new())).delaying(
            &clock,
            "reboot",
            Duration::from_secs(reboot),
        );
        let reconnect = || -> Connected {
            let same = FakeDevice::new([]).running(&clock, 20.0).delaying(
                &clock,
                UPTIME_COMMAND,
                Duration::from_secs(answer),
            );
            Ok(Box::new(same))
        };

        let result = restart(Box::new(old), &reconnect, &clock);

        let expected = (Err(still_runs()), Duration::from_secs(end));
        assert_eq!((result.map(|_| ()), clock.elapsed()), expected);
    }
}

#[test]
fn a_new_connection_without_a_readable_uptime_is_tried_again() {
    for first in [
        Err(ConnectionError::Lost { host: host() }),
        Ok(String::new()),
    ] {
        let clock = FakeClock::new();
        let old = device(&clock, Ok(String::new()));
        let new = FakeDevice::new([]).with_uptimes([first.clone(), Ok("1.00 1.00\n".to_owned())]);
        let reconnect = || -> Connected { Ok(Box::new(new.clone())) };

        let result = restart(Box::new(old), &reconnect, &clock);

        let time = clock.elapsed();
        let expected = (Ok(()), Duration::from_secs(2));
        assert_eq!((result.map(|_| ()), time), expected, "{first:?}");
    }
}
