//! Showing the chat message a notice came from, for the panel's Open in chat
//! and for a click on the notice's system notification.

use alfonso_core::{
    live_context::agent_of_session,
    panes::chat_notice::{Next, Target},
    wire::{transcript::Key, user_notices::Notice},
};
use rune::Tx;

use crate::{
    chat::subject::Subject,
    state::{App, Which},
    views::{Component, NodeView},
};

/// The Alfonso to show and the message to look for in its chat.
pub(crate) struct Place {
    agent: String,
    target: Target,
}

pub(crate) struct Reveal {
    place: Place,
    note: Option<&'static str>,
    /// Once the notice is ahead of the saved page, the normal chat watch
    /// supplies the row. Only scan history again when its contents change.
    following: Option<u64>,
}

impl Reveal {
    pub(crate) fn searching_key(&self) -> Option<&Key> {
        (self.note.is_none() && self.following.is_none()).then_some(&self.place.target.session)
    }

    pub(crate) fn searching(&self, key: &Key) -> bool {
        self.searching_key() == Some(key)
    }

    pub(crate) fn note(&self, agent: &str) -> Option<(&'static str, &str)> {
        (self.place.agent == agent).then_some((self.note?, &self.place.target.call_key))
    }
}

/// A press left over from an earlier notice must not hide a new explanation.
pub(crate) fn dismiss(s: &mut App, tx: &mut Tx, key: &str) {
    let window = s.windows.get_mut(tx.window_key());
    if window
        .said_reveal
        .as_ref()
        .is_some_and(|held| held.note.is_some() && held.place.target.call_key == key)
    {
        *window.said_reveal = None;
        tx.instant();
    }
}

/// Where the message `notice` came from, when it came from one and this
/// window knows the Alfonso that sent it.
pub(crate) fn said_place(s: &App, notice: &Notice) -> Option<Place> {
    let said = notice.message.as_ref()?;
    let agent = (notice.sender.kind == "agent" && s.model.agent(&notice.sender.id).is_some())
        .then(|| notice.sender.id.clone())
        .or_else(|| {
            agent_of_session(
                &said.harness,
                &said.session,
                &s.data.residences,
                &s.data.owners,
            )
        })
        .or_else(|| {
            agent_of_session(
                &said.runner,
                &said.session,
                &s.data.residences,
                &s.data.owners,
            )
        })?;
    Some(Place {
        agent,
        target: Target {
            session: (said.harness.clone(), said.session.clone()),
            call_key: said.call_key.clone(),
            // A notice can be updated by a later `say` with the same notice key.
            notice_ms: notice.updated_ms,
        },
    })
}

/// Opens the chat in this window. Its poll finds the message once the chat can be read.
pub(crate) fn show_said(s: &mut App, place: Place, tx: &mut Tx) {
    show_own_chat(s, &place.agent, tx);
    let window = tx.window_key();
    let state = s.windows.get_mut(window);
    if state.chat_reveals.contains_key(&place.agent) {
        state.chat_reveals.remove(&place.agent);
    }
    *state.said_reveal = Some(Reveal {
        place,
        note: None,
        following: None,
    });
}

/// Shows `agent`'s own chat in this window, on the tab that holds it where
/// another part of the page shows in its place.
pub(crate) fn show_own_chat(s: &mut App, agent: &str, tx: &mut Tx) {
    s.show_alfonso(agent, tx);
    let window = tx.window_key();
    let root = &s.view_of(window).root;
    let panes = s.shown_panes(window);
    if !panes.iter().any(|&(pane, component)| {
        component.is_chat()
            && root
                .pane_subject(pane)
                .is_some_and(|(_, shown)| shown == agent)
    }) && let Some(pane) = panes.into_iter().find_map(|(pane, _)| {
        (root.pane_subject(pane)?.1 == agent && root.pane_tabs(pane)?.1.contains(&Component::Chat))
            .then_some(pane)
    }) {
        s.show_tab(window, pane, Component::Chat);
    }
}

pub(crate) fn cancel_on_scroll(s: &mut App, window: impl Which, agent: &str) {
    let state = s.windows.get_mut(window);
    if state
        .said_reveal
        .as_ref()
        .is_some_and(|reveal| reveal.note.is_none() && reveal.place.agent == agent)
    {
        *state.said_reveal = None;
    }
}

pub(crate) fn cancel_for_pick(s: &mut App, window: impl Which, agent: &str) {
    let state = s.windows.get_mut(window);
    if state
        .said_reveal
        .as_ref()
        .is_some_and(|reveal| reveal.place.agent != agent)
    {
        *state.said_reveal = None;
    }
}

const MISSING: &str = "Couldn’t find this message in the chat.";
const UNAVAILABLE: &str = "Couldn’t read this chat to find the message.";
const EARLIER: &str = "That message is in an earlier chat.";

/// Runs after this window has taken the reads and projected its chat rows.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    // Under a quick session the search waits, reading nothing, for Back.
    if s.covered(window) {
        return;
    }
    let state = s.windows.get(window);
    let Some(reveal) = state.said_reveal.as_ref() else {
        return;
    };
    let agent = &reveal.place.agent;
    let root = &state.view.root;
    let Some(pane) = s
        .shown_panes(window)
        .into_iter()
        .find_map(|(pane, component)| {
            (component.is_chat() && root.pane_subject(pane)?.1 == agent).then_some(pane)
        })
        .filter(|_| *state.focus == *agent)
    else {
        *s.windows.get_mut(window).said_reveal = None;
        return;
    };
    if reveal.note.is_some() {
        return;
    }
    let subject = Subject::Alfonso(agent.clone());
    let key = s.data.chat_of(agent);
    let target = &reveal.place.target;
    let held = key
        .as_ref()
        .filter(|key| **key == target.session)
        .and_then(|key| s.data.transcripts.of(key));
    if let Some(chat) = held {
        if let Some(row) = crate::chat::live::live_notice_row(chat, &target.call_key)
            && let Some(row) = s
                .chat_of(window, pane, &subject)
                .and_then(|shown| shown.row_name(&row))
        {
            let row = format!("rows-{pane}/{row}");
            *s.windows.get_mut(window).said_reveal = None;
            tx.scroll_key_to(row, 0.);
            return;
        }
        if reveal.following == Some(chat.content_revision()) {
            return;
        }
    }
    let next = match &key {
        Some(key) => target.next(
            key,
            &s.data.transcripts,
            s.all_chat_panes_show_no_work(agent),
        ),
        None if matches!(s.data.away(agent), Some(crate::source::reach::Away::Paired)) => {
            Next::Wait
        }
        None => Next::Unavailable,
    };
    // Trimming old pages while following must not restart the search.
    let next = match next {
        Next::ReadOlder if reveal.following.is_some() => Next::Follow,
        next => next,
    };
    let line = match next {
        Next::Wait
            if key
                .as_ref()
                .is_some_and(|key| s.data.transcripts.of(key).is_some())
                || (s.live.is_some() && s.data.link.is_connected()) =>
        {
            return;
        }
        Next::Follow => {
            let first = reveal.following.is_none();
            let revision = held.map(|chat| chat.content_revision());
            s.windows
                .get_mut(window)
                .said_reveal
                .as_mut()
                .unwrap()
                .following = revision;
            if first {
                crate::panes::newest::go(tx, subject.viewport(pane));
            }
            return;
        }
        Next::Wait | Next::Unavailable => UNAVAILABLE,
        Next::EarlierChat => EARLIER,
        Next::ReadOlder => {
            if s.read_older_page(key.as_ref().unwrap(), false) {
                return;
            }
            UNAVAILABLE
        }
        Next::Found {
            message,
            part,
            order,
        } => {
            let row = match order {
                Some(at) => crate::chat::live::ordered_row(
                    held.map_or(message, |chat| chat.streamed_as(message)),
                    at,
                ),
                None => format!("{message}:{part}"),
            };
            if let Some(row) = s
                .chat_of(window, pane, &subject)
                .and_then(|chat| chat.row_name(&row))
            {
                let row = format!("rows-{pane}/{row}");
                *s.windows.get_mut(window).said_reveal = None;
                tx.scroll_key_to(row, 0.);
                return;
            }
            // While the chat is still showing a streamed reply in place of
            // its stored copy, the stored message's row is not built yet.
            if key
                .as_ref()
                .and_then(|key| s.data.transcripts.of(key))
                .is_some_and(|chat| {
                    chat.live.iter().chain(&chat.finished).any(|reply| {
                        reply
                            .stored_copy(&chat.messages)
                            .is_some_and(|stored| stored.message_id == message)
                    })
                })
            {
                return;
            }
            MISSING
        }
    };
    s.windows.get_mut(window).said_reveal.as_mut().unwrap().note = Some(line);
    crate::panes::newest::go(tx, subject.viewport(pane));
}
