//! The messages that quick sessions' computers took, until the chats' lists
//! have them.
//!
//! A message leaves the box when its computer has accepted it, and its entry
//! comes with the chat's next notice, a moment later or a long one over a slow
//! network. In between it stands at the end of the chat as one that is on its
//! way, by the same code as a Fonso's. The first message of a session, which is
//! sent before there is a chat, does the same once the chat opens. From row to
//! entry nothing but the message's id decides.
//!
//! They are held in an [`Outbox`], for how a message stands and what its entry
//! changes about that ([`crate::source::chat_outbox`]). Each has its chat's
//! [`listed`](QuickChatKey::listed) name for a session, because two computers can
//! have sessions with the same id. Nothing here is ever sent again: what a press
//! sent, [`super::send`] settled.
//!
//! One that waits behind a running turn offers Send now ([`send_now`]), where the
//! chat says that this app may do that.

use alfonso_core::attachments::Staged;
use alfonso_core::gate::Operation;
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::outbox::{self, Behind, Promoted, SendState};
use alfonso_core::wire::quick_chat::QuickChatKey;
use rune::Tx;

use super::send::target;
use super::{Chats, area, authority};
use crate::chat::subject::Subject;
use crate::shown::Shown;
use crate::state::App;

impl Chats {
    /// `chat`'s computer took the message `id`, which the person sent at `at`.
    pub(crate) fn took(
        &mut self,
        chat: &QuickChatKey,
        id: String,
        text: String,
        files: Vec<Staged>,
        at: i64,
    ) {
        let subject = Subject::quick(chat);
        let listed = chat.listed();
        let mut sent = outbox::new_sent(subject.key(), &listed, text, files, at, false, None);
        sent.id = id;
        sent.state = SendState::Taken;
        self.sent.sent.push(sent);
    }

    /// Lets go of the messages of `chat`, which nobody reads any more.
    pub(super) fn let_sent_go(&mut self, chat: &QuickChatKey) {
        let listed = chat.listed();
        let is_its = |sent: &outbox::Sent| (&sent.harness, &sent.session) == (&listed.0, &listed.1);
        Shown::apply(&mut self.sent, |held| {
            let before = held.sent.len();
            held.sent.retain(|sent| !is_its(sent));
            held.sent.len() != before
        });
    }
}

/// What a press on Send now authorises: moving this one message of `chat` into
/// the turn that runs there.
pub(crate) fn operation(chat: &QuickChatKey, message: &str) -> Operation {
    Operation {
        kind: "session.promote_send",
        target: target(chat),
        choice: message.to_owned(),
    }
}

/// Whether message `id` of `chat` can be moved into the turn that runs.
fn offered(s: &App, chat: &QuickChatKey, id: &str) -> bool {
    let Some(sent) = s.data.quick_sessions.chats.sent.get(id) else {
        return false;
    };
    let listed = chat.listed();
    let held = s.data.held_chat_list(&listed).map(|follow| follow.held());
    let entry = held.and_then(|held| held.entry(id));
    let may_move = s
        .data
        .chat_now(&listed)
        .is_some_and(|now| now.in_turn() && now.promotable_ids(entry.into_iter()).next().is_some());
    let behind = Behind {
        name: String::new(),
        send_now: may_move,
    };
    (&sent.harness, &sent.session) == (&listed.0, &listed.1)
        && sent.state == SendState::Taken
        && outbox::offers_send_now(&sent, &behind)
}

/// A press on Send now under message `id`, on `control` in pane `pane` of the
/// window `tx` runs in. It passes the input gate once and sends one request over
/// the session's proven link. An answer that is lost is said as uncertain under
/// the message, and only another press asks again, as the same request.
pub(crate) fn send_now(
    s: &mut App,
    pane: u64,
    chat: &QuickChatKey,
    id: &str,
    control: &str,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    let is_drawn = area::visit(s, which).is_some_and(|visit| visit.chat_shown() == Some(pane));
    let Some((_, route)) = authority(s, which, chat).filter(|_| is_drawn) else {
        return;
    };
    if s.live.is_none() || !offered(s, chat, id) {
        return;
    }
    if !s.allows(control, &operation(chat, id), tx) {
        return;
    }
    let Some(request) = s.data.quick_sessions.chats.sent.begin_promote(id) else {
        return;
    };
    tx.instant();
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let write = Write::new(route.conn.clone(), Default::default());
    let (out, key, id) = (live.out.clone(), chat.pair(), id.to_owned());
    live.runtime.spawn(async move {
        let result: Result<Promoted, _> = outbox::send_promote(&write, &key, &id, &request).await;
        out.change(move |data| data.quick_sessions.chats.sent.promoted(&id, result));
    });
    s.sync_chat_panes(which);
}
