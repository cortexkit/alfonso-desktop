//! What an update of a held chat changed.

use std::collections::BTreeSet;
use std::sync::Arc;

/// What is new in a held chat since its one reader last asked, so that what
/// was made from the chat is made again only where it has to be.
///
/// Naming more than changed is allowed and costs a little. Naming less is a
/// fault: the chat would go on showing what it no longer holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Another chat, or its history was rewritten: nothing made from the
    /// earlier one can be kept.
    pub all: bool,
    /// The messages that came, changed, moved or went, by id. A message whose
    /// record of a wake or a notice, name on the display stream, or turn's
    /// report changed counts as changed too.
    pub messages: BTreeSet<Arc<str>>,
    /// The calls whose notices came or changed, by their key in the chat.
    pub calls: BTreeSet<String>,
    /// Whether the Fonso works changed, or which message is its newest.
    pub turn: bool,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}
