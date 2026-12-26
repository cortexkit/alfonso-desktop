//! Finding the chat message that sent a notice.

use crate::wire::transcript::Key;

/// A notice's time bounds the reads of older messages. It doesn't establish that
/// the step containing the `say` has been saved yet.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub session: Key,
    pub call_key: String,
    pub notice_ms: i64,
}
