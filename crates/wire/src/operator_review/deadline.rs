//! Review time is fixed at receipt, not when a staged snapshot reaches a window.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use super::{ReviewFacts, ReviewIdentity};

/// A driver samples both clocks as soon as it receives an open review. Keeping
/// them together lets a delayed snapshot or window update use the same sample.
#[derive(Clone, Copy)]
pub struct ReceiptClock {
    wall_ms: i64,
    monotonic: Instant,
}

impl ReceiptClock {
    pub fn new(wall_ms: i64, monotonic: Instant) -> Self {
        Self { wall_ms, monotonic }
    }

    /// A paired computer says how long its review is still open. Its end by
    /// the clock is not compared with the clock here: one that is ahead would
    /// drop an open review at once. The other computer alone decides whether
    /// an answer came in time. A review of this computer's own service has
    /// only its end, by the same clock.
    fn deadline(self, expires_at_ms: u64, remaining_ms: Option<u64>) -> ReviewDeadline {
        let bound = remaining_ms.unwrap_or_else(|| {
            if self.wall_ms < 0 {
                expires_at_ms.saturating_add(self.wall_ms.unsigned_abs())
            } else {
                expires_at_ms.saturating_sub(self.wall_ms as u64)
            }
        });
        // An unrepresentable bound must not grant more time to answer.
        ReviewDeadline(
            self.monotonic
                .checked_add(Duration::from_millis(bound))
                .unwrap_or(self.monotonic),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReviewDeadline(Instant);

impl ReviewDeadline {
    pub fn is_expired(self, now: Instant) -> bool {
        now >= self.0
    }

    pub fn remaining(self, now: Instant) -> Duration {
        self.0.saturating_duration_since(now)
    }
}

/// The service keeps one ledger across watch replacements. Only an authoritative
/// end clears a floor: even an expired relative bound must survive replay.
/// The ledger records time, not whether a request is live or can be answered.
#[derive(Default)]
pub struct ReviewDeadlines(HashMap<ReviewIdentity, ReviewDeadline>);

impl ReviewDeadlines {
    pub fn observe(&mut self, review: &ReviewFacts, receipt: ReceiptClock) -> ReviewDeadline {
        let candidate =
            receipt.deadline(review.presentation().expires_at_ms(), review.remaining_ms);
        let current = self.0.entry(review.identity().clone()).or_insert(candidate);
        *current = (*current).min(candidate);
        *current
    }

    /// Fetch afresh when drawing either countdown or checking a handoff: a
    /// replay since the last lookup may have shortened the bound.
    pub fn get(&self, identity: &ReviewIdentity) -> Option<ReviewDeadline> {
        self.0.get(identity).copied()
    }

    pub fn end(&mut self, identity: &ReviewIdentity) {
        self.0.remove(identity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_review_uses_the_wall_delta_without_grace() {
        let received_at = Instant::now();
        let receipt = ReceiptClock::new(1_000, received_at);
        let live = receipt.deadline(1_250, None);
        assert_eq!(live.remaining(received_at), Duration::from_millis(250));
        assert!(live.is_expired(received_at + Duration::from_millis(250)));
        assert!(receipt.deadline(999, None).is_expired(received_at));
    }

    #[test]
    fn a_paired_review_counts_down_whatever_the_clock_here_says() {
        let received_at = Instant::now();
        for clock in [-5, 0, 1_000, i64::MAX] {
            let open = ReceiptClock::new(clock, received_at).deadline(1_250, Some(9_000));
            assert_eq!(open.remaining(received_at), Duration::from_secs(9));
        }
    }
}
