//! Whether a chat only now put on screen can be drawn whole.

use super::{State, Transcript};

/// How much of a chat is there to be drawn for the first time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    /// Its newest page is still being read. What streams in meanwhile would
    /// stand alone and be moved by the page.
    Page,
    /// The page is there, and something that goes between or under its rows
    /// is still on its way: the reply being written, or what came with a
    /// call's result.
    Rest,
    Whole,
}

impl Transcript {
    pub fn opening(&self) -> Opening {
        if self.state == State::Loading && self.messages.is_empty() {
            return Opening::Page;
        }
        let stream = self.in_turn() && !self.streaming && self.live.is_none();
        let records = self.wake_reading.is_some()
            || !self.wake_pending.is_empty()
            || self.reading_notices.is_some()
            || !self.notices_due.is_empty();
        if stream || records {
            Opening::Rest
        } else {
            Opening::Whole
        }
    }
}
