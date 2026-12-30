use std::cell::Cell;

use alfonso_core::wire::outbox::{ID_FOR_SIZE, size};
use rune::{Color, El, Tx, row, text};

use super::chat_ref::ChatRef;
use crate::state::{App, InWindow};
use crate::ui::scale::{CHAT_BOX_NOTE, CHAT_BOX_NOTE_INSET, RADIUS_CONTROL, S4, S6, S8};

const ATTACH: &str = "Attach it as a file";

/// Cache just the encoded text, so a change of destination, limit or files
/// needs no second encoding of the same words.
#[derive(Default)]
pub(crate) struct Measure(Cell<Option<(u64, u64)>>);

impl Measure {
    pub(crate) fn bytes(&self, revision: u64, message: impl FnOnce() -> String) -> u64 {
        if let Some((seen, bytes)) = self.0.get()
            && seen == revision
        {
            return bytes;
        }
        let bytes = size::escaped_bytes(&message());
        self.0.set(Some((revision, bytes)));
        bytes
    }
}

/// A quote can add two prefix bytes per line and an ellipsis. Joining it
/// to the surrounding text adds at most four more bytes.
pub(crate) fn text_bound(after: usize, quotes: impl Iterator<Item = (usize, usize)>) -> u64 {
    quotes.fold(after as u64, |sum, (before, quote)| {
        sum.saturating_add(before as u64)
            .saturating_add((quote as u64).saturating_mul(3))
            .saturating_add(7)
    })
}

pub(crate) fn agent(s: &App, agent: &str, steer: bool) -> Option<size::TooLong> {
    let chat = s.composer(agent)?;
    let key = s.data.chat_of(agent)?;
    let steer = steer
        && s.data
            .chat_stands(agent, &key)
            .is_some_and(|chat| chat.takes_steer);
    let draft = chat.draft.draft();
    let bound = text_bound(
        draft.text.len(),
        draft.quotes.iter().map(|q| (q.before.len(), q.quote.len())),
    );
    size::preview(
        (&key.0, &key.1),
        ID_FOR_SIZE,
        steer,
        bound,
        s.data.fonso_chat_limit(agent, s.clock.now()),
        || {
            chat.measure
                .bytes(chat.draft.words_revision(), || draft.message())
        },
    )
}

pub(crate) fn notice(over: size::TooLong, tx: &mut Tx) {
    tx.announce(over.in_box(), rune::LiveRegion::Polite);
    tx.instant();
}

pub(super) fn line(
    s: &InWindow,
    pane: u64,
    chat: ChatRef,
    over: size::TooLong,
    danger: Color,
) -> El {
    let words = text(over.in_box())
        .font(CHAT_BOX_NOTE)
        .color(danger)
        .key("chat-length-note")
        .w_full()
        .min_w(0.)
        .shrink()
        .wrap_anywhere();
    let line = row()
        .key("chat-length-line")
        .w_full()
        .px(CHAT_BOX_NOTE_INSET)
        .pt(S6)
        .gap(S8)
        .center_y()
        .child(words);
    let chat = chat.owned();
    let button = row()
        .key("chat-length-attach")
        .role("button")
        .label(ATTACH)
        .focusable(true)
        .preserve_focus_on_press(true)
        .radius(RADIUS_CONTROL)
        .px(S8)
        .py(S4)
        .hover(s.palette.sheet_2)
        .child(
            text(ATTACH)
                .font(crate::ui::scale::TEXT)
                .color(s.palette.ink_2)
                .nowrap(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| attach(s, pane, chat.as_ref(), tx));
    line.child(button)
}

fn attach(s: &mut App, pane: u64, chat: ChatRef, tx: &mut Tx) {
    // A look-only window cannot save a draft.
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    let words = match chat {
        ChatRef::Agent(agent) => {
            if !s.showed_chat_draft(which, agent) || self::agent(s, agent, true).is_none() {
                return;
            }
            s.composer(agent).map(|chat| chat.draft.draft().copied())
        }
        ChatRef::Quick(chat) => {
            use crate::source::quick_sessions::chats;
            if chats::send::too_long(s, which, chat).is_none() {
                return;
            }
            s.data
                .quick_sessions
                .chats
                .draft(s.windows.number(which), chat)
                .map(|draft| draft.words.saved().copied())
        }
    };
    if !words.is_some_and(|words| super::files::stage_message_text(s, which, chat, words)) {
        return;
    }
    if let Some(history) = super::files::history_mut(s, which, chat) {
        history.clear();
    }
    match chat {
        ChatRef::Agent(agent) => {
            s.set_chat_draft(agent, Default::default());
            s.save_chat_draft(agent);
        }
        ChatRef::Quick(chat) => {
            use crate::source::quick_sessions::chats;
            if let Some(words) = chats::quoting(s, which, chat) {
                *words = Default::default();
                chats::keep(s, which, chat);
            }
        }
    }
    crate::ui::focus(tx, super::composer::chat_words_key(pane, chat));
}
