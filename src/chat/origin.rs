//! Whose words the rows of a chat are, for the links in them.

use alfonso_core::panes::words::LinkOrigin;
use rune::Tx;

use super::subject::Subject;
use crate::state::App;

/// Whose words stand in the chat `chat`, the key of its subject, which the
/// window `tx` runs in shows.
pub(crate) fn of_chat(s: &App, chat: &str, tx: &Tx) -> LinkOrigin {
    if s.agent(chat).is_some() {
        return s.data.fonso_words(chat);
    }
    let which = tx.window_key();
    let quick = s.shown_quick_chats(which).into_iter();
    let quick = quick.map(|(subject, key)| (subject, key.listed()));
    let mut shown = s.shown_chats(which).into_iter().chain(quick);
    let Some((subject, key)) = shown.find(|(subject, _)| subject.key() == chat) else {
        return LinkOrigin::default();
    };
    LinkOrigin {
        chat: Some(key),
        // A worker works on its Fonso's computer. A run or a chart's step may
        // have ended before its Fonso moved to another, so only its own chat
        // says where it was.
        agent: match subject {
            Subject::Alfonso(agent) | Subject::Work { agent, .. } => Some(agent),
            _ => None,
        },
        ..LinkOrigin::default()
    }
}
