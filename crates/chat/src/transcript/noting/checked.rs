//! Every update of a transcript in this crate's tests, compared before and
//! after: whatever differs must have been named. So each test of what an
//! update does is a test of what it says it did, too.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use super::super::Live;
use super::super::TurnEnd;
use super::{Changes, Transcript};
use crate::notices::{Notice, NoticeRecord};
use crate::transcript::{Message, Role};
use crate::wake::WakeRecord;

/// What a reader draws from, as it was before an update.
pub(super) struct Before {
    held: Option<Held>,
    /// What the reader hasn't taken yet, kept aside so that the update is
    /// checked against its own names alone.
    noted: Changes,
}

struct Held {
    messages: Vec<Message>,
    simple: Vec<Message>,
    /// The records there are. A row found to have none reads as one not
    /// asked about.
    wakes: HashMap<String, WakeRecord>,
    notice_records: HashMap<String, Option<NoticeRecord>>,
    notices: HashMap<String, Vec<Notice>>,
    names: HashMap<String, String>,
    ends: HashMap<String, (TurnEnd, Option<bool>)>,
    replies: Vec<(String, u64, bool)>,
    turn: (bool, bool, Option<String>),
}

impl Held {
    fn of(chat: &Transcript) -> Self {
        Self {
            messages: chat.messages.clone(),
            simple: chat.simple.messages.clone(),
            wakes: chat
                .wakes
                .iter()
                .filter_map(|(id, record)| Some((id.clone(), record.clone()?)))
                .collect(),
            notice_records: chat.notice_records.clone(),
            notices: chat.notices.clone(),
            names: chat.aliases.names().clone(),
            ends: chat
                .turn_ends
                .ids()
                .map(|id| (id.clone(), (chat.turn_end(id), chat.turn_said(id))))
                .collect(),
            replies: replies(chat),
            turn: (
                chat.in_turn(),
                chat.calls_run(),
                chat.simple
                    .messages
                    .iter()
                    .chain(&chat.messages)
                    .rfind(|row| row.role == Role::Assistant)
                    .map(|row| row.message_id.clone()),
            ),
        }
    }
}

fn replies(chat: &Transcript) -> Vec<(String, u64, bool)> {
    let mark = |live: &Live| (live.message_id.clone(), live.epoch, live.written);
    chat.live.iter().chain(&chat.finished).map(mark).collect()
}

/// The keys whose values differ, one that is in only one of them included.
fn differing<'a, K: Eq + Hash, V: PartialEq>(
    one: &'a HashMap<K, V>,
    two: &'a HashMap<K, V>,
) -> impl Iterator<Item = &'a K> {
    one.keys()
        .chain(two.keys())
        .filter(|key| one.get(key) != two.get(key))
}

/// `rows` without the messages `named`: what a reader keeps as it was.
fn kept<'a>(rows: &'a [Message], named: &BTreeSet<Arc<str>>) -> Vec<&'a Message> {
    rows.iter()
        .filter(|row| !named.contains(row.message_id.as_str()))
        .collect()
}

impl Before {
    pub(super) fn of(chat: &mut Transcript) -> Self {
        Self {
            held: (!chat.noted.unchecked).then(|| Held::of(chat)),
            noted: std::mem::take(&mut chat.noted.changes),
        }
    }

    pub(super) fn check(self, chat: &mut Transcript) {
        if let Some(was) = self.held {
            check(&was, chat);
        }
        let new = std::mem::replace(&mut chat.noted.changes, self.noted);
        if new.all {
            chat.noted.all();
        }
        for id in &new.messages {
            chat.noted.message(id);
        }
        for call in &new.calls {
            chat.noted.call(call);
        }
        chat.noted.changes.turn |= new.turn;
    }
}

fn check(was: &Held, chat: &Transcript) {
    let named = &chat.noted.changes;
    let now = Held::of(chat);
    check_places(chat);
    assert!(
        was.turn == now.turn || named.turn,
        "the turn changed from {:?} to {:?}, and wasn't named",
        was.turn,
        now.turn
    );
    if named.all {
        return;
    }
    for (what, before, after) in [
        ("message", &was.messages, &now.messages),
        (
            "message of the older conversation",
            &was.simple,
            &now.simple,
        ),
    ] {
        let (before, after) = (kept(before, &named.messages), kept(after, &named.messages));
        let at = before
            .iter()
            .zip(&after)
            .position(|(before, after)| before != after)
            .unwrap_or(before.len().min(after.len()));
        assert!(
            before == after,
            "a {what} changed and wasn't named: {:?} became {:?}",
            before.get(at).map(|row| &row.message_id),
            after.get(at).map(|row| &row.message_id),
        );
    }
    let named_message = |what: &str, id: &str| {
        assert!(
            named.messages.contains(id),
            "the {what} of {id} changed, and it wasn't named"
        );
    };
    for id in differing(&was.wakes, &now.wakes) {
        named_message("wake record", id);
    }
    for id in differing(&was.notice_records, &now.notice_records) {
        named_message("notice record", id);
    }
    for id in differing(&was.names, &now.names) {
        named_message("name on the stream", id);
    }
    for id in differing(&was.ends, &now.ends) {
        named_message("turn's report", id);
    }
    for call in differing(&was.notices, &now.notices) {
        assert!(
            named.calls.contains(call),
            "the notices of {call} changed, and it wasn't named"
        );
    }
    for (id, _, _) in was.replies.iter().filter(|one| !now.replies.contains(one)) {
        named_message("reply being written", id);
    }
}

/// The index answers what a walk of the list would.
fn check_places(chat: &Transcript) {
    let mut seen = HashSet::new();
    for (at, row) in chat.messages.iter().enumerate() {
        if seen.insert(row.message_id.as_str()) {
            assert_eq!(
                chat.places.at(&row.message_id),
                Some(at),
                "{}",
                row.message_id
            );
            assert_eq!(chat.place(&row.message_id), Some(at), "{}", row.message_id);
        }
    }
    assert_eq!(
        chat.places.ids(),
        seen.len(),
        "a message gone keeps no place"
    );
    assert_eq!(chat.place("no such message"), None);
}
