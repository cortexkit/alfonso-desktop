//! Live-region feedback for writes, separate from the text drawn on screen.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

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
const ANSWER_WAIT: Duration = Duration::from_secs(1);
// Orca can discard a second announcement event from the same app inside
// 100 ms, even though Rune delivered each one in its own tree update.
#[cfg(target_os = "linux")]
const ANNOUNCEMENT_GAP: Duration = Duration::from_millis(150);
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
    answers: HashMap<(String, u64), Answer>,
    // A window can be behind a system prompt when its write answers.
    lines: VecDeque<(WindowId, String)>,
    #[cfg(target_os = "linux")]
    next_line: Option<Instant>,
    // A request can still be on screen after a refresh, or in a second window.
    approvals: HashSet<(Option<String>, String, u64)>,
}

struct Answer {
    window: WindowId,
    label: String,
    waiting_at: Option<Instant>,
}

/// Follow the submitted round in the window that pressed it, not in the
/// dialog: a watch update or the person can close it before the reply lands.
pub(crate) fn follow_answer(s: &mut App, window: WindowId, id: String, round: u64, label: String) {
    let waiting_at = Some(crate::gate::now(s) + ANSWER_WAIT);
    s.screen_reader.feedback.answers.insert(
        (id, round),
        Answer {
            window,
            label,
            waiting_at,
        },
    );
}

pub(crate) fn finish_answer(s: &mut App, id: &str, round: u64, words: impl FnOnce(&str) -> String) {
    if let Some(answer) = s
        .screen_reader
        .feedback
        .answers
        .remove(&(id.to_owned(), round))
    {
        queue(s, answer.window, words(&answer.label));
    }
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
    s.screen_reader
        .feedback
        .lines
        .push_back((window, words.into()));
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
                held.lines.push_back((*window, words.to_owned()));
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
    let mut waits = Vec::new();
    let now = crate::gate::now(s);
    let mut next_wait = None;
    s.screen_reader.feedback.answers.retain(|_, answer| {
        if !s.windows.has(answer.window) {
            return false;
        }
        if active
            && answer.window == window
            && let Some(at) = answer.waiting_at
        {
            if at <= now {
                waits.push(ANSWER_WAITING.to_owned());
                answer.waiting_at = None;
            } else {
                next_wait = Some(next_wait.map_or(at, |other: Instant| at.min(other)));
            }
        }
        true
    });
    if let Some(at) = next_wait {
        tx.wake_after_key(rune::WakeKey::new(0x4150_5052_5741_4954), at - now);
    }
    let feedback = &mut s.screen_reader.feedback;
    feedback
        .lines
        .extend(waits.into_iter().map(|words| (window, words)));
    feedback.lines.retain(|(owner, _)| s.windows.has(*owner));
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
                queue(
                    s,
                    window,
                    format!(
                        "{name}: approval needed. {} opens it.",
                        crate::approvals_shortcut_label()
                    ),
                );
            }
        }
    }
    if !active {
        return;
    }
    while let Some(at) = s
        .screen_reader
        .feedback
        .lines
        .iter()
        .position(|(owner, _)| *owner == window)
    {
        #[cfg(target_os = "linux")]
        {
            let next_line = &mut s.screen_reader.feedback.next_line;
            if let Some(until) = next_line.filter(|until| *until > now) {
                tx.wake_after_key(rune::WakeKey::new(0x4150_5052_5341_5953), until - now);
                return;
            }
            *next_line = Some(now + ANNOUNCEMENT_GAP);
        }
        let (_, words) = s
            .screen_reader
            .feedback
            .lines
            .remove(at)
            .expect("queued announcement");
        super::announce(s, tx, &words);
    }
}
