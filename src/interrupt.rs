//! Notices the signals that ask the program to end.

use std::fs;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

/// How often a wait looks for a signal.
pub(crate) const POLL: Duration = Duration::from_millis(50);

/// The interrupt signals.
const SIGNALS: [(i32, &str); 3] = [(SIGINT, "SIGINT"), (SIGTERM, "SIGTERM"), (SIGHUP, "SIGHUP")];

/// An interrupt signal arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("interrupted by {signal}")]
pub struct Interrupted {
    /// The name of the signal.
    pub signal: &'static str,
}

/// Whether an interrupt signal has arrived; clones share the answer.
#[derive(Debug, Clone, Default)]
pub struct Interrupt {
    /// The number of the last signal, 0 before the first.
    arrived: Arc<AtomicUsize>,
}

impl Interrupt {
    /// Notices SIGINT, SIGTERM and SIGHUP from now on, instead of ending the program. A signal
    /// that the program was started to ignore, as with `nohup`, stays ignored.
    ///
    /// # Errors
    ///
    /// The system's cause when a signal cannot be handled.
    pub fn on_signals() -> io::Result<Self> {
        let interrupt = Self::default();
        let ignored = ignored(&fs::read_to_string("/proc/self/status")?);
        for (number, _) in SIGNALS {
            if ignored & (1 << (number - 1)) == 0 {
                let arrived = Arc::clone(&interrupt.arrived);
                signal_hook::flag::register_usize(number, arrived, number.unsigned_abs() as usize)?;
            }
        }
        Ok(interrupt)
    }

    /// Does what the arrival of SIGINT does.
    pub fn trigger(&self) {
        self.arrived
            .store(SIGINT.unsigned_abs() as usize, Ordering::SeqCst);
    }

    /// Whether the program may go on.
    ///
    /// # Errors
    ///
    /// [`Interrupted`] once a signal has arrived.
    pub fn check(&self) -> Result<(), Interrupted> {
        let arrived = self.arrived.load(Ordering::SeqCst);
        SIGNALS
            .iter()
            .find(|(number, _)| number.unsigned_abs() as usize == arrived)
            .map_or(Ok(()), |(_, signal)| Err(Interrupted { signal }))
    }

    /// Waits for `time`.
    ///
    /// # Errors
    ///
    /// [`Interrupted`] as soon as a signal has arrived.
    pub fn sleep(&self, time: Duration) -> Result<(), Interrupted> {
        let start = Instant::now();
        loop {
            self.check()?;
            let left = time.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(());
            }
            thread::sleep(left.min(POLL));
        }
    }
}

/// The signals ignored according to the text of `/proc/self/status`: bit 0 is signal 1.
fn ignored(status: &str) -> u64 {
    status
        .lines()
        .find_map(|line| line.strip_prefix("SigIgn:"))
        .and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ignored_signals_are_read_from_the_status_of_the_process() {
        for (status, signals) in [
            ("SigIgn:\t0000000000000000\n", 0),
            (
                "Name:\ta\nSigIgn:\t0000000000000001\nSigCgt:\t0000000000000002\n",
                1,
            ),
            ("SigIgn:\t0000000000000003\n", 3),
            ("Name:\ta\n", 0),
        ] {
            assert_eq!(ignored(status), signals, "{status}");
        }
    }
}
