//! Tells the time and waits.

use std::time::{Duration, Instant};

use crate::interrupt::{Interrupt, Interrupted};

/// The time source; a test replaces it.
pub trait Clock {
    /// The local date and time.
    fn now(&self) -> jiff::civil::DateTime;
    /// Monotonic time since any fixed point.
    fn elapsed(&self) -> Duration;
    /// Waits for `time`.
    ///
    /// # Errors
    ///
    /// [`Interrupted`] as soon as an interrupt signal has arrived.
    fn sleep(&self, time: Duration) -> Result<(), Interrupted>;
}

/// The clock of the machine the program runs on.
pub struct SystemClock {
    start: Instant,
    interrupt: Interrupt,
}

impl SystemClock {
    /// A clock whose [`Clock::elapsed`] counts from now; `interrupt` ends its waits.
    pub fn new(interrupt: Interrupt) -> Self {
        Self {
            start: Instant::now(),
            interrupt,
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> jiff::civil::DateTime {
        jiff::Zoned::now().datetime()
    }

    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    fn sleep(&self, time: Duration) -> Result<(), Interrupted> {
        self.interrupt.sleep(time)
    }
}
