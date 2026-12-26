//! A paired computer's question whose link is lost while it is open. The
//! dialog goes on showing how to answer, with its controls dimmed, and once
//! the computer is back it answers over the new link: only after the list
//! read over that link shows the same question. A press made or begun
//! before counts for nothing, as its control names the link it was drawn
//! for.

use super::{Dialog, Opened, asks_anew, fresh, send};
use crate::source::reach::{ChatAt, WritePlace};
use crate::state::{App, Which, WindowId};

/// How the dialog reaches the computer its question came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// Over the link the dialog's controls were drawn for.
    Ready,
    /// The same computer, but its link is lost, or is a new one the dialog
    /// doesn't answer over yet.
    Between,
    /// The question is listed by another computer now.
    Moved,
}

impl Opened {
    pub(super) fn reach(&self, s: &App) -> Reach {
        let Some(at) = &self.write_at else {
            return Reach::Ready;
        };
        if s.data.ask_ready(&self.id, at) {
            return Reach::Ready;
        }
        if s.data.question_move_pending(&self.id) {
            return Reach::Between;
        }
        // A computer is known by its fingerprint, never by its name or its
        // place among the others.
        let now = s.data.ask_place(&self.id);
        match (at.place.computer(), now.computer()) {
            (Some(was), Some(is)) if was == is => Reach::Between,
            _ => Reach::Moved,
        }
    }
}

impl Opened {
    /// Whether the question waits for its computer's next link. One that
    /// closed is answered no more: what is still written there goes to a
    /// chat, over that chat's own link.
    pub(super) fn between(&self, s: &App) -> bool {
        self.closed.is_none() && self.reach(s) == Reach::Between
    }
}

/// Whether the question open in the window `which` is between two links.
pub(super) fn between(s: &App, which: impl Which) -> bool {
    matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if opened.between(s))
}

/// Has each open question answer over its computer's new link, once that
/// link's own list shows it as the dialog does. Returns whether any did.
pub(super) fn poll(s: &mut App) -> bool {
    let mut followed = false;
    for window in s.windows.ids() {
        let Some((at, after_move)) = confirmed(s, window) else {
            continue;
        };
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog {
            opened.write_at = Some(at);
            opened.armed = None;
            opened.taken_as = fresh();
            if let Some(reason) = after_move {
                opened.exchange.over = None;
                opened
                    .exchange
                    .turned_away(alfonso_core::wire::asks::Refused::new(reason));
            }
        }
        crate::gate::rest_again(s, window);
        followed = true;
    }
    followed
}

/// Where the question open in `window` is answered from now on, when that is
/// a new link that may take the lost one's place.
fn confirmed(s: &App, window: WindowId) -> Option<(ChatAt, Option<String>)> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog else {
        return None;
    };
    // An approval and a proposal are reviews of what one link listed: each
    // says itself what a new link means for it.
    if opened.closed.is_some()
        || opened.is_approval()
        || opened.is_proposal()
        || on_its_way(s, opened)
    {
        return None;
    }
    let id = opened.id.as_str();
    let now = s.data.ask_at(id);
    if let Some((at, revised)) = s.data.moved_question(id) {
        let ask = s.model.asks.iter().find(|ask| ask.id == id)?;
        if opened.write_at.as_ref() == Some(&now)
            || now.place != *at
            || ask.agent != opened.taken.agent
            || ask.at != opened.taken.at
            || asks_anew(s, &opened.taken, ask)
        {
            return None;
        }
        let reason = if revised {
            alfonso_core::wire::asks::REVISED.into()
        } else {
            use alfonso_core::wire::change_move::Refusal;
            let computer = at.computer();
            let refusal = Refusal::Moved { holder: None };
            let name = s
                .model
                .agent(&ask.agent)
                .map(|agent| agent.name.as_str())
                .unwrap_or("This Fonso");
            alfonso_core::panes::change_move::words(
                name,
                &refusal,
                s.data.serving_name(&ask.agent, computer).as_deref(),
            )
        };
        return Some((now, Some(reason)));
    }
    if opened.reach(s) != Reach::Between {
        return None;
    }
    let WritePlace::Paired { fingerprint, .. } = &now.place else {
        return None;
    };
    // Rows held from the lost link prove nothing about the new one.
    if !s.data.proposal_operations.listed_on(&now.place) || !s.data.asks.known_on(Some(fingerprint))
    {
        return None;
    }
    let row = s.data.asks.listed_on(Some(fingerprint), id)?;
    let ask = s.model.asks.iter().find(|ask| ask.id == id)?;
    // A question the agent changed meanwhile is first taken as it reads now,
    // which the dialog says and which keeps the person's words.
    let same = |other: &alfonso_core::model::Ask| {
        other.at == opened.taken.at && !asks_anew(s, &opened.taken, other)
    };
    (!row.settled && ask.agent == opened.taken.agent && same(ask) && same(&row.ask))
        .then_some((now, None))
}

/// Whether an answer, a parking or a question to the Fonso that was sent from
/// here still waits for its reply. The dialog then stays with the link it
/// went over until the reply is here. One whose reply was lost waits for
/// nothing any more: it is kept as it was sent, and only a press sends it
/// again.
fn on_its_way(s: &App, opened: &Opened) -> bool {
    let state = &s.panes.ask_dialog;
    opened.exchange.sending
        || opened.keep.sending
        || state
            .sent_questions
            .get(&opened.id)
            .is_some_and(|question| question.state.trying())
        || send::with_notes::running(s, &opened.id)
}
