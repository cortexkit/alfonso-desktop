//! How long the reader waits before it asks again.

use super::Millis;
use std::time::Duration;

/// The moment `pause` after `now`.
pub(super) fn after(now: Millis, pause: Duration) -> Millis {
    now + pause.as_millis() as Millis
}

const LONGEST: Duration = Duration::from_secs(60);

/// A pause that doubles each time it is taken, up to a minute.
#[derive(Debug)]
pub(super) struct Pause(Duration);

impl Default for Pause {
    fn default() -> Self {
        Self(Duration::from_secs(1))
    }
}

impl Pause {
    pub(super) fn next(&mut self) -> Duration {
        let now = self.0;
        self.0 = (self.0 * 2).min(LONGEST);
        now
    }

    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Capacity is shared across watches, so give the reader more time for a
/// slot to free up without changing the pause for other endings.
#[derive(Debug, Default)]
pub(super) struct CapacityPause(Option<Pause>);

impl CapacityPause {
    /// Returns the pause and whether this is the first refusal in a row.
    pub(super) fn next(&mut self) -> (Duration, bool) {
        let first = self.0.is_none();
        let pause = self.0.get_or_insert(Pause(Duration::from_secs(5)));
        (pause.next(), first)
    }

    pub(super) fn reset(&mut self) {
        self.0 = None;
    }
}

/// The pauses before a claim the reader could not check yet is asked again.
pub(super) const CLAIM_PAUSES: [Duration; 3] = [
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A transcript watch the reader keeps refusing is asked again after a
    /// pause that grows each time, never at once.
    #[test]
    fn a_refused_watch_waits_longer_each_time_before_asking_again() {
        let mut pause = Pause::default();
        let waits: Vec<u64> = (0..8).map(|_| pause.next().as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
    }
}
