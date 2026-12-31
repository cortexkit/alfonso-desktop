//! Reread a computer whose module directory isn't complete yet.

use std::time::{Duration, Instant};

use crate::wire::ask_again::AskAgain;

pub(super) struct Starting {
    pub(super) since: i64,
    again: AskAgain<(), Instant>,
}

impl Starting {
    pub(super) fn new(now: Instant, since: i64) -> Self {
        let mut again = AskAgain::pausing(Duration::from_secs(5), Duration::from_secs(60));
        again.failed((), now);
        Self { since, again }
    }

    pub(super) fn begin(&mut self, now: Instant) {
        // A read owed for another reason doesn't consume a pause that isn't over.
        if self.again.is_due(&(), now) {
            self.again.begin(&());
        }
    }

    pub(super) fn answered(&mut self, now: Instant) {
        if self.again.pause_ends(&()).is_none() {
            self.again.failed((), now);
        }
    }

    pub(super) fn next(&self) -> Instant {
        self.again.pause_ends(&()).expect("no read is on its way")
    }
}
