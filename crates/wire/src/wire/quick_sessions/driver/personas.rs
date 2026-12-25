//! When one computer's persona choices are read on its current link. A read
//! starts when a window first shows the choices on that link, and again for
//! each refresh the app asks for; refreshes asked while a read is on its way
//! fold into one read that follows it. A failed read is never repeated on
//! its own.

use super::PersonaStatus;
use crate::quick_sessions::{ReadOutcome, ReadTicket};

/// The reads on one link. A new link starts from the default.
#[derive(Default)]
pub(super) struct Read {
    /// Whether a window has shown the choices since this link was accepted.
    noticed: bool,
    in_flight: Option<ReadTicket>,
    /// Whether a refresh arrived while a read was on its way.
    follow_up: bool,
    last: Option<Finished>,
}

#[derive(Clone, Copy)]
enum Finished {
    Applied,
    Failed,
}

impl Read {
    pub(super) fn status(&self) -> PersonaStatus {
        match (&self.in_flight, self.last) {
            (Some(_), _) => PersonaStatus::Reading,
            (None, Some(Finished::Applied)) => PersonaStatus::Ready,
            (None, Some(Finished::Failed)) => PersonaStatus::Failed,
            (None, None) => PersonaStatus::NotRequested,
        }
    }

    /// For a computer a window shows, whether to start a read now. Only the
    /// first interest on a link reads by itself; a refresh asked in the same
    /// call joins that read.
    pub(super) fn wants_read(&mut self, refresh: bool) -> bool {
        if !self.noticed {
            self.noticed = true;
            return true;
        }
        if !refresh {
            return false;
        }
        if self.in_flight.is_some() {
            self.follow_up = true;
            return false;
        }
        true
    }

    /// No window shows the choices any more: a read on its way still
    /// applies, but the one that would have followed it is not sent.
    pub(super) fn lose_interest(&mut self) {
        self.follow_up = false;
    }

    pub(super) fn started(&mut self, ticket: ReadTicket) {
        self.in_flight = Some(ticket);
    }

    /// Whether this is the answer the link is waiting for.
    pub(super) fn awaits(&self, ticket: &ReadTicket) -> bool {
        self.in_flight.as_ref() == Some(ticket)
    }

    /// Record what the engine made of the awaited answer. `None` means the
    /// engine no longer wanted it, which leaves the last result in place.
    /// Returns whether the read that follows it must start now.
    pub(super) fn finished(&mut self, outcome: Option<&ReadOutcome>) -> bool {
        self.in_flight = None;
        match outcome {
            Some(ReadOutcome::Applied) => self.last = Some(Finished::Applied),
            Some(ReadOutcome::Failed(_)) => self.last = Some(Finished::Failed),
            None => {}
        }
        std::mem::take(&mut self.follow_up)
    }
}
