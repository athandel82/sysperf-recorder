//! Restarts a device and waits until it answers again.

use std::time::Duration;

use super::{ConnectionError, DeviceConnection};
use crate::clock::Clock;
use crate::proc_data::uptime;

/// Time from the reboot command to the last attempt to find the device restarted.
const LIMIT: Duration = Duration::from_secs(300);

/// Time a device whose reboot command failed gets to restart all the same: the shutdown itself can
/// end the command while the device still answers.
const REFUSAL_LIMIT: Duration = Duration::from_secs(10);

/// Time before each attempt.
const PAUSE: Duration = Duration::from_secs(1);

/// How much smaller than without a restart the uptime must be, in seconds: more than the rounding
/// of the uptime and the time a question takes.
const TOLERANCE: f64 = 1.0;

const UPTIME_COMMAND: &str = "cat /proc/uptime";

const REBOOT_COMMAND: &str = "reboot";

/// Restarts the device of `connection`, waits until its uptime shows that it has restarted and
/// returns a new connection, made with `reconnect`. The time limit of 300 seconds is checked
/// between the attempts, so the last one can pass it by its own time limits.
///
/// @satisfies: REQ-CON-013 -- trigger "a restart is requested", response "restart the device and
///     connect to it again"
/// @satisfies: REQ-CON-014 -- trigger "the device does not answer as restarted in time", response
///     "fail with an error naming the cause"
///
/// # Errors
///
/// [`ConnectionError::NotRestarted`] when the device does not answer as restarted within 300
/// seconds, or still runs 10 seconds after a reboot command that failed. At once: any error of the
/// question for the uptime before the restart, an interrupt signal and an error of the host key.
pub fn restart(
    mut connection: Box<dyn DeviceConnection>,
    reconnect: &dyn Fn() -> Result<Box<dyn DeviceConnection>, ConnectionError>,
    clock: &dyn Clock,
) -> Result<Box<dyn DeviceConnection>, ConnectionError> {
    let before = uptime(&connection.execute(UPTIME_COMMAND)?)?;
    let answered = clock.elapsed();
    let refusal = match connection.execute(REBOOT_COMMAND) {
        Err(error @ ConnectionError::Interrupted(_)) => return Err(error),
        Ok(_) => None,
        // What a device that goes down does to the command.
        Err(error) if error.is_loss() => None,
        Err(error) => Some(error.to_string()),
    };
    drop(connection);
    loop {
        clock.sleep(PAUSE)?;
        let attempt = reconnect().and_then(|mut connection| {
            let passed = clock.elapsed().saturating_sub(answered);
            let restarted = has_restarted(connection.as_mut(), before, passed)?;
            Ok((connection, restarted))
        });
        let waited = clock.elapsed().saturating_sub(answered);
        let cause = match attempt {
            Ok((connection, true)) => return Ok(connection),
            Ok((_, false)) => match &refusal {
                Some(refusal) if waited >= REFUSAL_LIMIT => {
                    return Err(ConnectionError::NotRestarted {
                        limit: REFUSAL_LIMIT,
                        cause: refusal.clone(),
                    });
                }
                _ => "it still runs".to_owned(),
            },
            Err(error) if error.is_final() => return Err(error),
            Err(error) => error.to_string(),
        };
        if waited >= LIMIT {
            return Err(ConnectionError::NotRestarted {
                limit: LIMIT,
                cause,
            });
        }
    }
}

/// Asks a device for its uptime and says whether it has restarted since it had the uptime `before`,
/// `passed` ago. Take `passed` before the call: the time the answer takes would look like a restart.
///
/// # Errors
///
/// [`ConnectionError`] when the device does not answer with an uptime.
pub(crate) fn has_restarted(
    connection: &mut dyn DeviceConnection,
    before: f64,
    passed: Duration,
) -> Result<bool, ConnectionError> {
    let now = uptime(&connection.execute(UPTIME_COMMAND)?)?;
    Ok(restarted(before, passed, now))
}

/// Whether a device has restarted that had the uptime `before` and, `passed` later, has the uptime
/// `now`. A smaller uptime alone would miss the restart of a device that had just started.
fn restarted(before: f64, passed: Duration, now: f64) -> bool {
    now < before + passed.as_secs_f64() - TOLERANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_uptime_smaller_than_without_a_restart_shows_one() {
        for (before, passed, now, expected) in [
            (20.0, 40, 60.0, false),
            (20.0, 40, 59.5, false),
            (20.0, 40, 59.0, false),
            (20.0, 40, 58.9, true),
            (20.0, 40, 21.0, true),
            (20.0, 2, 22.0, false),
            (20.0, 2, 1.0, true),
        ] {
            let found = restarted(before, Duration::from_secs(passed), now);

            assert_eq!(found, expected, "{before} {passed} {now}");
        }
    }
}
