//! An answer whose question the person closed while it was on its way.
//!
//! The dialog holds how its send stands, and a question opened again has a
//! new dialog. So what is still on its way, and why it wasn't taken, is kept
//! here by question for the next opening. An answer that takes notes along
//! has the same in [`super::with_notes`]. One that may have arrived is kept
//! to go again, and the question says so itself.

use std::collections::HashMap;

use alfonso_core::panes::ask_dialog::answer;
use alfonso_core::wire::asks::Refused;

use super::super::{ANSWER, Opened};
use crate::source::AskSend;
use crate::state::App;

/// The answers and dismissals sent from a dialog, by question.
#[derive(Default)]
pub(in crate::panes::ask_dialog) struct Answers {
    /// Those on their way, each with the edition its question had.
    out: HashMap<String, Option<u64>>,
    /// Why one wasn't taken, until the question is opened again.
    turned_away: HashMap<String, Refused>,
}

impl Answers {
    /// Question `id` is over.
    pub(in crate::panes::ask_dialog) fn forget(&mut self, id: &str) {
        self.out.remove(id);
        self.turned_away.remove(id);
    }
}

/// An answer to question `id`, or its dismissal, leaves its dialog.
pub(super) fn leaves(s: &mut App, id: &str, edition: Option<u64>) {
    let answers = &mut s.panes.ask_dialog.after_closing;
    answers.turned_away.remove(id);
    answers.out.insert(id.to_owned(), edition);
}

/// Whether an answer to question `id`, or its dismissal, is on its way.
pub(in crate::panes::ask_dialog) fn out(s: &App, id: &str) -> bool {
    s.panes.ask_dialog.after_closing.out.contains_key(id)
}

/// The reply to `sent` is here. Returns whether a dialog sent it so.
pub(super) fn landed(s: &mut App, sent: &AskSend) -> bool {
    let ours = s.panes.ask_dialog.after_closing.out.get(&sent.ask) == Some(&sent.edition);
    if ours {
        s.panes.ask_dialog.after_closing.out.remove(&sent.ask);
    }
    ours
}

/// No dialog shows question `id`, whose answer in `field` wasn't taken, or
/// whose dismissal, which has no field: the next opening says why.
pub(super) fn unseen(s: &mut App, id: &str, field: Option<&str>, mut refused: Refused) {
    if refused.closed || (field.is_some() && s.panes.ask_dialog.kept_send(id, ANSWER).is_some()) {
        return;
    }
    if field.is_some() {
        refused.reason = answer::not_sent(&refused.reason);
    }
    let asks = &s.model.asks;
    let turned_away = &mut s.panes.ask_dialog.after_closing.turned_away;
    turned_away.retain(|held, _| asks.iter().any(|ask| ask.id == *held));
    turned_away.insert(id.to_owned(), refused);
}

/// A dialog opened on a question shows its answer on its way, or says once
/// why the last one wasn't taken.
pub(in crate::panes::ask_dialog) fn resume(s: &mut App, opened: &mut Opened) {
    let answers = &s.panes.ask_dialog.after_closing;
    if let Some(&edition) = answers.out.get(&opened.id) {
        opened.exchange.start(true);
        opened.answering = edition;
    } else if answers.turned_away.contains_key(&opened.id) {
        let answers = &mut s.panes.ask_dialog.after_closing;
        if let Some(refused) = answers.turned_away.remove(&opened.id) {
            opened.exchange.turned_away(refused);
        }
    }
}
