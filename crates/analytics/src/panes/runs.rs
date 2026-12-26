//! Words and marks shared by the read-only transcripts of runs: a chart
//! step's session, a delegated worker's session and a run opened from
//! Analytics' Runs tab. Each says why it shows no messages yet in the same
//! words, names a harness as the whole app does, and marks a reply with
//! its Alfonso's picture or its runner's initial.

use crate::model::Agent;

/// A harness's name for the person: the one name the whole app uses.
pub fn harness_name(harness: &str) -> String {
    crate::model::harness_name(harness)
}

/// The picture beside a run's replies, or the letter of its runner if its
/// Alfonso is unknown.
pub enum Lead<'a> {
    /// An Alfonso known to the window.
    Avatar(&'a Agent),
    /// A runner's initial for a run with no known Alfonso.
    Initial(char),
}
