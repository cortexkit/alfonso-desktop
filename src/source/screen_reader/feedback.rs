//! Live-region feedback for writes, separate from the text drawn on screen.

use std::collections::{HashMap, HashSet};

use alfonso_core::model::AskKind;
use alfonso_core::wire::outbox::{SendState, Sent};
use rune::Tx;

use crate::state::{App, WindowId};

pub(crate) const SENT: &str = "Message sent";
pub(crate) const WAITING: &str = "Message waiting to be sent";
pub(crate) const NOT_SENT: &str = "Message not sent";
pub(crate) const UNKNOWN: &str = "Alfonso can’t tell whether the message was sent";
pub(crate) const ANSWER_WAITING: &str = "Your answer is waiting to be sent";
pub(crate) const ANSWER_UNKNOWN: &str = "Alfonso can’t tell whether your answer arrived";
pub(crate) fn answered(label: &str) -> String {
    let end = if label.ends_with(['.', '?', '!']) {
        ""
    } else {
        "."
    };
    format!("Answered: {label}{end}")
}

pub(crate) fn answer_refused(reason: &str) -> String {
    if reason.is_empty() {
        "Your answer wasn’t accepted.".to_owned()
    } else {
        reason.to_owned()
    }
}

#[derive(Default)]
pub(super) struct Feedback {
    // The origin of a send, and whether its wait has already been spoken.
    messages: HashMap<String, (WindowId, bool)>,
    // A window can be behind a system prompt when its write answers.
    lines: Vec<(WindowId, String)>,
    // A request can still be on screen after a refresh, or in a second window.
    approvals: HashSet<(Option<String>, String, u64)>,
}

pub(crate) fn follow_message(s: &mut App, window: WindowId, id: Option<String>) {
    if let Some(id) = id {
        s.screen_reader
            .feedback
            .messages
            .insert(id, (window, false));
    } else {
        queue(s, window, NOT_SENT);
    }
}

pub(crate) fn queue(s: &mut App, window: WindowId, words: impl Into<String>) {
    s.screen_reader.feedback.lines.push((window, words.into()));
}

/// Observe the outbox before the chat reader drops entries it has filed.
pub(crate) fn observe_messages(s: &mut App) {
    let held = &mut s.screen_reader.feedback;
    if held.messages.is_empty() {
        return;
    }
    held.messages.retain(|id, (window, waited)| {
        if !s.windows.has(*window) {
            return false;
        }
        let sent = s.data.chat_arrived.iter().find(|sent| sent.id == *id);
        let outbox = &crate::shown::Shown::peek(&s.data.outbox).sent;
        let Some(sent) = sent.or_else(|| outbox.iter().find(|sent| sent.id == *id)) else {
            return false;
        };
        if let Some(words) = message_words(sent) {
            if words != WAITING || !*waited {
                held.lines.push((*window, words.to_owned()));
            }
            *waited = words == WAITING;
            return *waited;
        }
        true
    });
}

fn message_words(sent: &Sent) -> Option<&'static str> {
    Some(match sent.state {
        SendState::Sending => return None,
        SendState::Taken => SENT,
        SendState::Held | SendState::DeferredByMove | SendState::TryLater(_) => WAITING,
        SendState::Unknown(_) | SendState::Unconfirmed => UNKNOWN,
        _ => NOT_SENT,
    })
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let active = *s.windows.get(window).window_active;
    let mut lines = Vec::new();
    s.screen_reader.feedback.lines.retain(|(owner, words)| {
        if active && *owner == window {
            lines.push(words.clone());
            false
        } else {
            s.windows.has(*owner)
        }
    });
    if active && !s.covered(window) && s.windows.get(window).dialog.is_none() {
        let chats = s.shown_chat_panes(window);
        let current: Vec<_> = s
            .model
            .asks
            .iter()
            .filter_map(|ask| {
                if ask.kind != AskKind::Approval || !chats.iter().any(|(_, id, _)| *id == ask.agent)
                {
                    return None;
                }
                let agent = s.model.agent(&ask.agent)?;
                s.data.approvals.cards.get(&ask.id)?;
                let info = ask.approval.as_ref()?;
                if !ask
                    .expires
                    .map_or(info.high_priority, |deadline| deadline > s.model.now)
                {
                    return None;
                }
                let computer = info.computer.clone();
                let round = info.round;
                Some(((computer, ask.id.clone(), round), agent.name.clone()))
            })
            .collect();
        for (request, name) in current {
            if s.screen_reader.feedback.approvals.insert(request) {
                lines.push(format!(
                    "{name}: approval needed. {} opens it.",
                    crate::approvals_shortcut_label()
                ));
            }
        }
    }
    for words in lines {
        super::announce(s, tx, &words);
    }
}
