//! Whether what this computer has installed lets a review's change go out,
//! checked again at the press that approves it.
//!
//! The list of what's installed is Fonsos and Projects' own read
//! (`catalog.installed`), kept apart from the review. A change is approved
//! only against a list that is known now: read over the connection the
//! review is prepared over, with no change reported since. Adding needs the
//! package known to be absent; updating needs the version the review moves
//! from known to be the fleet's selection, not merely a version still
//! active here. A list not read yet, failed, out of date, lost, or that
//! doesn't say clearly which version is selected blocks both.

use super::Operation;
use crate::panes::catalog::{Selection, selection};
use crate::wire::projects::kinds::{Answer, Installed, Local};

/// What the app holds of this computer's installed list, for one press.
#[derive(Clone, Copy, Debug)]
pub struct Inventory<'a> {
    /// The last list read, and how the read ended; none before one has.
    pub answer: Option<&'a Answer<Vec<Installed>>>,
    /// The list was read over the connection that is up now, and nothing
    /// since says it changed. A list kept from an earlier connection, or
    /// one a change notice has made out of date, is not current.
    pub current: bool,
    /// Moves on every time the list, or whether it is current, changes, so
    /// a press drawn before a change is refused even when the list changed
    /// back before the next draw.
    pub revision: u64,
}

impl Inventory<'_> {
    /// The caller sets `current` only after a complete local read, so a
    /// retained list cannot establish approval marks or parent links.
    pub(super) fn current_rows(&self) -> Option<&[Installed]> {
        self.answer
            .filter(|_| self.current)
            .and_then(Answer::read)
            .map(Vec::as_slice)
    }

    /// Whether the list lets `operation` of `package` go out: for an add,
    /// the package known to be absent; for an update, `from` known to be
    /// the fleet's selection.
    pub fn allows(&self, operation: Operation, package: &str, from: Option<&str>) -> bool {
        if !self.current {
            return false;
        }
        match (operation, selection(package, self.answer)) {
            (Operation::Add, Selection::Absent) => true,
            // A row from before selections were reported says nothing about
            // which version is selected, so only a selected row counts.
            (Operation::Update, Selection::Selected(row)) => {
                matches!(row.local, Local::Selected(_)) && Some(row.version.as_str()) == from
            }
            _ => false,
        }
    }
}
