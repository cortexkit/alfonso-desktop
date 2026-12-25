//! A chat made in every way it can be, for the tests here and in the crates
//! above: whole, and with the part before each message kept from an earlier
//! making. The two must give the same items.

use std::collections::HashMap;

use super::*;
use crate::reveal::Reveal;

/// The items of an Alfonso's chat. `name_of` looks up other Alfonsos
/// mentioned in it.
pub fn items(held: &Held, agent: &str, name_of: &dyn Fn(&str) -> Option<String>) -> Vec<Item> {
    assert_splits(held, agent, name_of);
    items_with_origins(held, agent, name_of).0
}

/// Rebuild without the kept prefix, retaining the source of each page.
pub fn stored_items_with_facts(
    held: &Held,
    simple: &[Message],
    identity: &Identity<'_>,
    name_of: &dyn Fn(&str) -> Option<String>,
    history: &History,
    read_only: bool,
    marks: Option<&Marks<'_>>,
) -> (Vec<Item>, Origins) {
    let newest = held
        .live
        .then(|| {
            newest_assistant(held.messages)
                .map(|at| simple.len() + at)
                .or_else(|| newest_assistant(simple))
        })
        .flatten();
    Projection {
        held,
        simple,
        identity,
        name_of,
        ask_cards: !read_only,
        chat: Some(&history.key),
        marks,
        says: uses_say(
            history.says(&[]),
            speaks_with_say(held.messages) || speaks_with_say(simple),
            held.writing,
        ),
        newest,
    }
    .complete(&mut Prefix::default(), 0)
}

impl History {
    /// The history of a chat that holds `messages` and no older
    /// conversation, before anything in it changed.
    pub fn of(key: Key, messages: &[Message]) -> Self {
        let full = MessageIndex::new(messages);
        Self {
            key,
            revision: 0,
            says: full.says,
            full,
            simple: MessageIndex::new(&[]),
        }
    }
}

/// A reply being written of one text block holding `text`.
pub(super) fn text_reply(id: &str, text: &str, written: bool) -> Live {
    Live::of_blocks(id, vec![Block::passage(0, BlockKind::Text, text)], written)
}

/// `reply` as the chat holds it: with its stored `copy`, and paced by
/// `reveal` when that is its own.
pub(super) fn writing<'a>(
    reply: &'a Live,
    copy: Option<&'a Message>,
    reveal: Option<&Reveal>,
) -> Writing<'a> {
    Writing::new(reply, copy, reveal, true)
}

pub(super) fn assert_splits(held: &Held, speaker: &str, name_of: &dyn Fn(&str) -> Option<String>) {
    let chat: Key = ("broca".into(), "recorded".into());
    let history = History::of(chat.clone(), held.messages);
    let after = text_reply("new-stream-reply", "New words are coming in.", false);
    let appended = [writing(&after, None, None)];
    let replacement = held
        .messages
        .iter()
        .find(|message| message.role == Role::Assistant)
        .map(|message| [writing(&after, Some(message), None)]);
    for writing in [
        Some(held.writing),
        Some(&[][..]),
        Some(&appended[..]),
        replacement.as_ref().map(<[_; 1]>::as_slice),
    ]
    .into_iter()
    .flatten()
    {
        let held = Held { writing, ..*held };
        let identity = Identity::alfonso(speaker);
        let projection = history.project(&held, &[], &identity, name_of, &chat, false);
        let whole = build(&held, &identity, name_of, true, Some(&chat), None, false);
        let cut = history.cut(&projection);
        assert_eq!(
            projection.finish(&mut projection.prefix(cut), cut),
            whole,
            "chosen cut {cut}"
        );
        for cut in 0..=held.messages.len() {
            // Arbitrary cuts can put a live replacement before the cut.
            // Process both slices with live substitutions in that case;
            // the reusable prefix above must never need to do so.
            let mut prefix = Prefix::default();
            projection.visit(&mut prefix, |b| projection.messages(b, 0..cut));
            assert_eq!(projection.finish(&mut prefix, cut), whole, "cut {cut}");
        }
    }
}

/// The items of `messages` as a read-only reader under `identity` makes
/// them, checked against every place a kept part could end: the part
/// before the cut and the rest give the same items as one whole build.
pub fn read_at_every_cut(
    messages: &[Message],
    identity: &Identity,
    chat: &Key,
) -> (Vec<Item>, Origins) {
    let (wakes, notice_records, rode) = (HashMap::new(), HashMap::new(), HashMap::new());
    let held = Held {
        zone: Zone::Utc,
        now: 0,
        messages,
        wakes: &wakes,
        notice_records: &notice_records,
        rode: &rode,
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    let whole = build(&held, identity, &|_| None, false, Some(chat), None, false);
    let projection = Projection {
        held: &held,
        simple: &[],
        identity,
        name_of: &|_| None,
        ask_cards: false,
        chat: Some(chat),
        marks: None,
        says: false,
        newest: None,
    };
    for cut in 0..=messages.len() {
        let mut prefix = Prefix::default();
        projection.visit(&mut prefix, |b| projection.messages(b, 0..cut));
        assert_eq!(projection.finish(&mut prefix, cut), whole, "cut {cut}");
    }
    whole
}
