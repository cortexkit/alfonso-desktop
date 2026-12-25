//! What a paired action was reviewed on, checked again before it goes on.
//!
//! A press, a finished hold and the moment of sending each compare the
//! dialog as it is now with what it showed when the person acted. Any
//! difference means the person did not see what would be sent, so the
//! action stops unsent and needs a fresh review.

use super::super::shown_source::ShownSource;

/// The dialog as the person saw it when acting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review<W> {
    /// The window the dialog was in.
    pub window: W,
    /// The dialog's opening; a dialog opened again is another review.
    pub opening: String,
    /// The dialog's page visit; another page is another review.
    pub phase: usize,
    /// How many times the opening was moved to another connection. Each
    /// move drops choices not yet confirmed, reads and holds made before it.
    pub epoch: u64,
    /// The Alfonso the dialog is about.
    pub agent: String,
    /// The computer it was shown from, with the agent binding.
    pub source: ShownSource,
    /// The project it belonged to.
    pub project: Option<String>,
}

/// What changed since the review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lapse {
    /// The dialog is gone from the window, or another one was opened.
    Closed,
    /// The dialog shows another page.
    Page,
    /// The opening was moved to another connection.
    Rebound,
    /// The dialog is about another Alfonso.
    Alfonso,
    /// The Alfonso is shown from another computer or connection, or from
    /// none that can be named.
    Holder,
    /// The Alfonso's project changed.
    Project,
}

impl<W: PartialEq> Review<W> {
    /// Why the review no longer holds against the dialog as it is `now`,
    /// if it doesn't. Whether its holder can be named is the destination's
    /// question: a change to the holder needs one, and a stop sent to the
    /// computer an operation started on doesn't.
    pub fn lapse(&self, now: Option<&Self>) -> Option<Lapse> {
        let Some(now) = now else {
            return Some(Lapse::Closed);
        };
        if now.window != self.window || now.opening != self.opening {
            Some(Lapse::Closed)
        } else if now.agent != self.agent {
            Some(Lapse::Alfonso)
        } else if now.epoch != self.epoch {
            Some(Lapse::Rebound)
        } else if now.source != self.source {
            Some(Lapse::Holder)
        } else if now.project != self.project {
            Some(Lapse::Project)
        } else if now.phase != self.phase {
            Some(Lapse::Page)
        } else {
            None
        }
    }
}
