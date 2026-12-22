//! When the samples of one kind are due: pure arithmetic on the time since the recording started.

use std::time::Duration;

/// Samples due at a first time and then every interval.
pub(super) struct Schedule {
    next: Duration,
    interval: Duration,
}

impl Schedule {
    pub(super) fn new(first: Duration, interval: Duration) -> Self {
        Self {
            next: first,
            interval,
        }
    }

    /// When the next sample is due.
    pub(super) fn next(&self) -> Duration {
        self.next
    }

    /// Moves on after a sample that ended at `passed`, to the first of the following times that
    /// has not passed yet. Returns how many of the times jumped over lie before `time`, the end of
    /// the recording time.
    pub(super) fn advance(&mut self, passed: Duration, time: Duration) -> u128 {
        let following = self.next.saturating_add(self.interval);
        let late = passed.saturating_sub(following);
        let jumped = late.as_nanos().div_ceil(self.interval.as_nanos());
        let jump = self
            .interval
            .saturating_mul(u32::try_from(jumped).unwrap_or(u32::MAX));
        self.next = following.saturating_add(jump);
        self.count(following, self.next.min(time))
    }

    /// How many samples were still due before `time` when the recording time had passed.
    pub(super) fn finish(&mut self, time: Duration) -> u128 {
        let due = self.count(self.next, time);
        self.next = self.next.max(time);
        due
    }

    /// The number of times from `first` in steps of the interval that lie before `end`.
    fn count(&self, first: Duration, end: Duration) -> u128 {
        let span = end.saturating_sub(first);
        span.as_nanos().div_ceil(self.interval.as_nanos())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn advance_goes_to_the_first_time_not_yet_passed() {
        // End of the sample, recording time, next time, skipped; the sample was due at 8
        for (passed, time, next, skipped) in [
            (8, 100, 12, 0),
            (11, 100, 12, 0),
            (12, 100, 12, 0),
            (13, 100, 16, 1),
            (16, 100, 16, 1),
            (23, 100, 24, 3),
            // Times from the end of the recording time on were not missed.
            (23, 16, 24, 1),
            (23, 17, 24, 2),
            (23, 12, 24, 0),
        ] {
            let mut schedule = Schedule::new(seconds(8), seconds(4));

            let counted = schedule.advance(seconds(passed), seconds(time));

            let found = (schedule.next(), counted);
            assert_eq!(found, (seconds(next), skipped), "{passed} {time}");
        }
    }

    #[test]
    fn a_first_time_after_the_start_sets_the_grid() {
        let mut schedule = Schedule::new(seconds(10), seconds(20));
        assert_eq!(schedule.next(), seconds(10));

        let skipped = schedule.advance(seconds(10), seconds(100));

        assert_eq!((schedule.next(), skipped), (seconds(30), 0));
    }

    #[test]
    fn finish_counts_the_times_still_due() {
        // Recording time, times still due of a schedule due at 12
        for (time, due) in [(10, 0), (12, 0), (13, 1), (16, 1), (17, 2)] {
            let mut schedule = Schedule::new(seconds(12), seconds(4));

            assert_eq!(schedule.finish(seconds(time)), due, "{time}");
            assert_eq!(schedule.finish(seconds(time)), 0, "{time}: counted once");
        }
    }
}
