//! Reads a quick session's messages from before the first one held: a page at
//! a time, over the chat's own route, shared by every window that shows it.
//!
//! Only a pane in sight asks, by what it last drew: the Chat scrolled near
//! its top, the Step log near its own, or a context map whose messages are
//! all read and still part of the conversation. A page is read for the panes
//! that wanted it. Once none of them is in sight any more, it is dropped when
//! it comes, as it is when the chat was let go of or its row is no longer
//! proved, and it is asked for again only if a pane in sight still wants it.

use alfonso_core::views::Component;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{self, NotReadable, ReadError};

use crate::shown::Shown;
use crate::source::quick_sessions::area;
use crate::state::{App, WindowId};

/// A pane that wants older messages: the window it is in, the pane and what
/// it shows there.
type Reader = (WindowId, u64, Component);

/// A read of an older page that is out.
pub(in crate::source::quick_sessions) struct OlderRead {
    request: u64,
    claim: u64,
    /// The panes still in sight it is read for.
    readers: Vec<Reader>,
    /// Every pane it was read for, which ask no more until it comes.
    asked: Vec<Reader>,
}

/// Asks for the page before each shown chat's first message where a pane in
/// sight wants it, and lets go of a page no such pane waits for any more.
pub(crate) fn read(s: &mut App) {
    let mut chats: Vec<(QuickChatKey, Vec<Reader>)> = Vec::new();
    for window in s.windows.ids() {
        let Some(visit) = area::visit(s, window) else {
            continue;
        };
        let panes = visit
            .tree()
            .panes()
            .into_iter()
            .map(|(pane, component)| (window, pane, component));
        match chats.iter_mut().find(|(chat, _)| *chat == visit.shown.chat) {
            Some((_, readers)) => readers.extend(panes),
            None => chats.push((visit.shown.chat.clone(), panes.collect())),
        }
    }
    let held = s.data.quick_sessions.readers.older.keys().cloned();
    let left: Vec<QuickChatKey> = held
        .filter(|chat| !chats.iter().any(|(shown, _)| shown == chat))
        .collect();
    for chat in left {
        let_go(s, &chat);
    }
    for (chat, in_sight) in chats {
        let wanting: Vec<Reader> = in_sight
            .iter()
            .filter(|reader| wants(s, &chat, reader))
            .copied()
            .collect();
        let host = &mut s.data.quick_sessions;
        let claims = |claim| host.chats.claims(&chat, claim);
        if let Some(out) = host.readers.older.get_mut(&chat) {
            out.readers.retain(|reader| in_sight.contains(reader));
            for reader in &wanting {
                if !out.readers.contains(reader) {
                    out.readers.push(*reader);
                }
            }
            if !out.readers.is_empty() && claims(out.claim) {
                continue;
            }
            let_go(s, &chat);
        }
        if wanting.is_empty() || !ask(s, &chat, &wanting) {
            continue;
        }
        for (window, pane, component) in wanting {
            match component {
                Component::Chat => s.quick_chat_asked_older(window),
                Component::StepLog => {
                    let messages = s
                        .data
                        .quick_sessions
                        .chats
                        .transcripts
                        .of(&chat)
                        .map_or(0, |transcript| transcript.messages.len());
                    Shown::quiet(&mut s.windows.get_mut(window).panes.step_log)
                        .asked_older(pane, messages);
                }
                _ => {}
            }
        }
    }
}

/// Whether the pane `reader`, which is in sight, wants the page before the
/// first message of `chat` held.
fn wants(s: &mut App, chat: &QuickChatKey, reader: &Reader) -> bool {
    let (window, pane, component) = *reader;
    let host = &mut s.data.quick_sessions;
    let Some(transcript) = host.chats.transcripts.of(chat) else {
        return false;
    };
    match component {
        Component::Chat => s.quick_chat_near_top(window),
        Component::StepLog => {
            Shown::peek(&s.windows.get(window).panes.step_log).wants_older(pane, chat, transcript)
        }
        Component::ContextMap => host.readers.map_wants_older(chat, transcript),
        _ => false,
    }
}

/// Drops the older page of `chat` that is out, whose readers have all gone or
/// whose claim no longer stands. Each pane it was read for may ask again.
fn let_go(s: &mut App, chat: &QuickChatKey) {
    let host = &mut s.data.quick_sessions;
    let Some(out) = host.readers.older.remove(chat) else {
        return;
    };
    host.chats
        .transcripts
        .update(chat, |store, pair| store.let_older_go(pair));
    for (window, pane, component) in out.asked {
        let Some(own) = s.windows.live_mut(window) else {
            continue;
        };
        match component {
            Component::StepLog => Shown::quiet(&mut own.panes.step_log).older_let_go(pane),
            Component::Chat => s.quick_chat_let_older_go(window),
            _ => {}
        }
    }
}

/// Reads the page before `chat`'s first held message for `readers`, unless
/// there is none or one is on its way. Returns whether it asked.
fn ask(s: &mut App, chat: &QuickChatKey, readers: &[Reader]) -> bool {
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let host = &mut s.data.quick_sessions;
    let chats = &mut host.chats;
    let claim = chats.claim(chat);
    let Some((route, _)) = chats.reads_over(chat) else {
        return false;
    };
    let asked = chats.transcripts.update(chat, |store, pair| {
        let asked = store.older_request(pair)?;
        store.begin_older(pair);
        Some(asked)
    });
    let Some(Some(asked)) = asked else {
        return false;
    };
    let request = host.readers.older_request();
    host.readers.older.insert(
        chat.clone(),
        OlderRead {
            request,
            claim,
            readers: readers.to_vec(),
            asked: readers.to_vec(),
        },
    );
    let (out, chat) = (live.out.clone(), chat.clone());
    live.runtime.spawn(async move {
        let read = transcript::fetch_older(&route.conn, &chat.pair(), &asked)
            .await
            .map_err(|error| match error {
                ReadError::Failed(reason) => reason,
                ReadError::NotReadable(_) => NotReadable::WORDS.to_owned(),
            });
        out.change(move |data| {
            let current = route.current(data);
            let host = &mut data.quick_sessions;
            let waited = host
                .readers
                .older
                .get(&chat)
                .is_some_and(|out| out.request == request);
            // The next look lets go of a read whose claim no longer stands.
            if !waited || !current || !host.chats.claims(&chat, claim) {
                return;
            }
            host.readers.older.remove(&chat);
            if read.is_err() {
                host.readers.older_failed.insert(chat.clone());
            }
            host.chats
                .transcripts
                .update(&chat, |store, pair| store.apply_older(pair, &asked, read));
        });
    });
    true
}
