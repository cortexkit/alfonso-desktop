//! What stands in for `ck` in a window test of GitHub's connection.

use std::collections::VecDeque;

/// What a window test plays in place of `ck`, and what the app asked of it.
#[derive(Default)]
pub(super) struct Script {
    /// The answers of the status reads in order. Once they run out, a read
    /// stays unanswered.
    pub(super) statuses: VecDeque<&'static str>,
    pub(super) status_reads: usize,
    /// The arguments of every run started.
    pub(super) started: Vec<Vec<String>>,
    /// How many runs the app ended.
    pub(super) ended: usize,
    pub(super) disconnects: usize,
    /// The repositories Service Connections was asked about, by question.
    pub(super) asked: Vec<Vec<String>>,
}
