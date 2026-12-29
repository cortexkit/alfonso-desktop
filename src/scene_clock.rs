//! Chooses the wall clock and calendar when a window is created.

use alfonso_core::clock::Zone;

// 24 Oct 2026, 12:00 UTC: the design sample's own instant. Ages in the
// sample are already measured against it, and noon keeps nearby times today.
const SCENE_NOW: i64 = 1_792_843_200_000;

#[derive(Clone)]
pub(crate) struct Clock {
    pinned: Option<i64>,
    wall: fn() -> i64,
}

impl Clock {
    pub(crate) fn new(pinned: bool, wall: fn() -> i64) -> Self {
        Self {
            pinned: pinned.then_some(SCENE_NOW),
            wall,
        }
    }

    pub(crate) fn pin_sample_at(&mut self, at: i64) {
        self.pinned = Some(at);
    }

    pub(crate) fn now(&self) -> i64 {
        self.pinned.unwrap_or_else(self.wall)
    }

    pub(crate) fn zone(&self) -> Zone {
        if self.pinned.is_some() {
            Zone::Utc
        } else {
            Zone::Local
        }
    }

    /// Whether it stands still, as in the design's samples and in pictures.
    pub(crate) fn is_pinned(&self) -> bool {
        self.pinned.is_some()
    }
}
