//! Runs the device commands of a recording and waits for a device whose connection is lost.

use std::time::Duration;

use jiff::civil::DateTime;

use super::recording_log::Level;
use super::{Recorder, RecorderError};
use crate::device_connection::{ConnectionError, has_restarted};

/// Time from the loss of a connection to the last attempt to connect again.
const LIMIT: Duration = Duration::from_secs(300);

/// Time after a failed attempt: it keeps the number of logins at the device low.
const PAUSE: Duration = Duration::from_secs(5);

impl Recorder<'_> {
    /// Runs a device command and returns its output and the time at which it was started. After a
    /// lost connection it connects again and repeats the command; the time is then that of the
    /// repeated one. The time limit of 300 seconds is checked after an attempt, so the last one
    /// can pass it by its own time limits.
    ///
    /// @satisfies: REQ-REC-027 -- trigger "the device answers again after a lost connection",
    ///     response "continue the recording"
    /// @satisfies: REQ-REC-028 -- trigger "the device answers again after a lost connection",
    ///     response "state the length of the gap in test.log" via `note`
    /// @satisfies: REQ-REC-029 -- trigger "the device does not answer again in time", response
    ///     "end the recording with an error naming the device and the cause" via the
    ///     `ConnectionError` in `RecorderError::Gone`, whose text starts with the device
    /// @satisfies: REQ-REC-030 -- trigger "the device has restarted while the connection was
    ///     lost", response "end the recording with an error naming the restart" via
    ///     `restarted_meanwhile`
    /// @satisfies: REQ-REC-031 -- trigger "the connection to the device is lost while reconnecting
    ///     is switched off", response "end the recording with an error naming the device"
    ///
    /// # Errors
    ///
    /// [`RecorderError::Connection`] when the command fails for another reason than a lost
    /// connection, there is no connection to make anew, or waiting cannot heal the error;
    /// [`RecorderError::Gone`] when the device stays away; [`RecorderError::Restarted`] when it
    /// has restarted meanwhile.
    pub(super) fn execute(&mut self, command: &str) -> Result<(DateTime, String), RecorderError> {
        let time = self.clock.now();
        let first = match self.connection.execute(command) {
            Ok(output) => return Ok((time, output)),
            Err(error) if error.is_loss() => error,
            Err(error) => return Err(error.into()),
        };
        let (lost_at, lost_time) = (self.clock.elapsed(), self.clock.now());
        let mut logged = false;
        loop {
            let reconnected = self.connection.reconnect();
            if reconnected == Ok(false) {
                return Err(first.into());
            }
            if !logged {
                let text = format!("Connection lost, connecting again: {first}");
                self.log.write(lost_time, Level::Warning, &text)?;
                logged = true;
            }
            let cause = match reconnected.and_then(|_| self.restarted_meanwhile()) {
                Ok(true) => return Err(RecorderError::Restarted),
                Ok(false) => {
                    let time = self.clock.now();
                    match self.connection.execute(command) {
                        Ok(output) => {
                            let gap = self.clock.elapsed().saturating_sub(lost_at).as_secs();
                            let text = format!("Connected again after {gap} s");
                            self.note(Level::Warning, &text)?;
                            return Ok((time, output));
                        }
                        Err(
                            error @ (ConnectionError::Lost { .. }
                            | ConnectionError::Unreachable { .. }),
                        ) => error,
                        // The device has just answered, so a time limit or a missing exit status
                        // is the fault of the command.
                        Err(error) => return Err(error.into()),
                    }
                }
                Err(error) if error.is_final() => return Err(error.into()),
                Err(error) => error,
            };
            if self.clock.elapsed().saturating_sub(lost_at) >= LIMIT {
                return Err(RecorderError::Gone {
                    limit: LIMIT,
                    cause,
                });
            }
            self.clock.sleep(PAUSE)?;
        }
    }

    /// Whether the device has restarted since the last CPU or process sample; `false` before the
    /// first one, when there are no counters yet that could start again.
    fn restarted_meanwhile(&mut self) -> Result<bool, ConnectionError> {
        let Some((uptime, answered)) = self.last_uptime else {
            return Ok(false);
        };
        let passed = self.clock.elapsed().saturating_sub(answered);
        has_restarted(self.connection, uptime, passed)
    }
}
