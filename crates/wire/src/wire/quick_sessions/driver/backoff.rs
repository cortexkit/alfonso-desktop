//! How long one computer's next subscription waits after its watch ends.
//! Each end waits longer than the last, up to a minute, so a computer that
//! keeps closing or refusing its watch is not asked again at once; a watch
//! that showed a real change, or stayed open a minute after its first
//! notice, starts the waits over.

use std::time::Duration;

use tokio::time::Instant;

/// The successive waits, in seconds. The last one repeats.
const WAITS: [u64; 7] = [1, 2, 4, 8, 16, 32, 60];

/// An end this long after the watch's first notice counts as a watch that
/// worked, and the next wait starts over from the shortest.
const STABLE: Duration = Duration::from_secs(60);

/// The waits of one computer on one link. A new link starts from the
/// default.
#[derive(Default)]
pub(super) struct Backoff {
    /// Which of [`WAITS`] the next end waits for.
    step: usize,
    /// Until when a new subscription waits, set by the last end that left
    /// the engine offering one.
    due: Option<Instant>,
}

impl Backoff {
    /// The watch showed a real change: the next end waits the shortest time.
    pub(super) fn reset(&mut self) {
        self.step = 0;
    }

    /// Count one end of the current watch at `now`. `baseline` is when that
    /// watch delivered its first notice, if it did. `offered` is whether the
    /// engine now offers a new subscription; an end that leaves nothing to
    /// subscribe for sets no wait.
    pub(super) fn ended(&mut self, now: Instant, baseline: Option<Instant>, offered: bool) {
        if baseline.is_some_and(|at| now.duration_since(at) >= STABLE) {
            self.step = 0;
        }
        let wait = Duration::from_secs(WAITS[self.step]);
        self.step = (self.step + 1).min(WAITS.len() - 1);
        self.due = offered.then_some(now + wait);
    }

    /// The moment a subscription offered at `now` still waits for, or `None`
    /// when it may be sent now.
    pub(super) fn holds(&self, now: Instant) -> Option<Instant> {
        self.due.filter(|due| *due > now)
    }
}
