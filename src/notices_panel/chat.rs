//! Showing the chat message a notice came from, for the panel's Open in chat
//! and for a click on the notice's system notification.

use alfonso_core::{
    live_context::agent_of_session, panes::chat_notice::Target, wire::user_notices::Notice,
};
use rune::Tx;

use crate::{
    chat::{
        going::{self, Request, Ring, Stand, chat_pane},
        subject::Subject,
    },
    state::App,
    views::{Component, NodeView},
};

/// The Alfonso to show and the message to look for in its chat.
pub(crate) struct Place {
    agent: String,
    target: Target,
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

/// Opens the chat in this window and has it go to the message once its rows
/// are there.
pub(crate) fn show_said(s: &mut App, place: Place, tx: &mut Tx) {
    show_own_chat(s, &place.agent, tx);
    let window = s.windows.id_of(tx.window_key());
    let Some(pane) = chat_pane(s, window, &place.agent) else {
        return;
    };
    going::ask(
        s,
        Request {
            window,
            pane,
            subject: Subject::Alfonso(place.agent),
            target: going::Target::Call(place.target),
            stand: Stand::Top,
            ring: Ring::Stays,
        },
    );
}

/// Shows `agent`'s own chat in this window, on the tab that holds it where
/// another part of the page shows in its place.
pub(crate) fn show_own_chat(s: &mut App, agent: &str, tx: &mut Tx) {
    s.show_alfonso(agent, tx);
    let window = s.windows.id_of(tx.window_key());
    if chat_pane(s, window, agent).is_none() {
        let root = &s.view_of(window).root;
        let tabbed = s.shown_panes(window).into_iter().find_map(|(pane, _)| {
            (root.pane_subject(pane)?.1 == agent
                && root.pane_tabs(pane)?.1.contains(&Component::Chat))
            .then_some(pane)
        });
        if let Some(pane) = tabbed {
            s.show_tab(window, pane, Component::Chat);
        }
    }
}
