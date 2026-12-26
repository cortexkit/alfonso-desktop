//! The time the chats' follower counts by, and the one read of this
//! computer's clocks for it.

use std::time::{Duration, Instant, SystemTime};

use alfonso_chat::list::follow::Millis;

/// Counts on while the computer sleeps and never goes back, so that a watch
/// that fell silent during sleep is seen to be silent right after it.
pub(super) struct Clock {
    steady: Instant,
    wall: SystemTime,
    passed: Duration,
    #[cfg(test)]
    paused: bool,
}

impl Default for Clock {
    fn default() -> Self {
        let (steady, wall) = read();
        Self {
            steady,
            wall,
            passed: Duration::ZERO,
            #[cfg(test)]
            paused: false,
        }
    }
}

impl Clock {
    pub(super) fn now(&mut self) -> Millis {
        #[cfg(test)]
        if self.paused {
            return self.passed.as_millis() as Millis;
        }
        let (steady, wall) = read();
        self.moved_to(steady, wall)
    }

    /// The date, for how old a file on disk is.
    pub(super) fn wall(&self) -> SystemTime {
        self.wall
    }

    /// The steady clock stands still during sleep on some systems, and the
    /// wall clock can be set back, so the longer of the two steps counts.
    fn moved_to(&mut self, steady: Instant, wall: SystemTime) -> Millis {
        let by_wall = wall.duration_since(self.wall).unwrap_or_default();
        self.passed += steady.saturating_duration_since(self.steady).max(by_wall);
        (self.steady, self.wall) = (steady, wall);
        self.passed.as_millis() as Millis
    }

    /// Lets time pass, for a test of what is due later.
    #[cfg(test)]
    pub(super) fn pass(&mut self, time: Duration) {
        self.passed += time;
    }

    /// Holds test time at the current reading until the test advances it.
    #[cfg(test)]
    pub(super) fn pause(&mut self) {
        self.now();
        self.paused = true;
    }
}

fn read() -> (Instant, SystemTime) {
    (Instant::now(), SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_counts_and_a_wall_clock_set_back_does_not() {
        let mut clock = Clock::default();
        let (steady, wall) = (clock.steady, clock.wall);
        let after = |steady_ms, wall_ms| {
            (
                steady + Duration::from_millis(steady_ms),
                wall + Duration::from_millis(wall_ms),
            )
        };
        let mut at = |(steady, wall)| clock.moved_to(steady, wall);
        assert_eq!(at(after(5, 5)), 5);
        assert_eq!(at(after(6, 3_600_005)), 3_600_005, "the computer slept");
        assert_eq!(at(after(16, 0)), 3_600_015, "the wall clock was set back");
        assert_eq!(at(after(16, 0)), 3_600_015);
    }
}
