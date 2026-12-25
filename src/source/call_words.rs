//! The views and records a chat's stretch lines are worded from, read
//! while the lines are in sight.
//!
//! A stretch's line words each call whose view serves a `summary` the way
//! the shared chat library does ([`crate::chat::tools::summarised`]): from
//! the summary, and the call's final record, or its start record while it
//! runs. Without a call dialog open, nothing else reads them, so the poll
//! reads them here for the lines that windows on screen show:
//!
//! - `display.views` for each pin those lines' calls name whose view isn't
//!   held yet, up to [`MAX_PINS`] a request. A view is kept in the call
//!   reader's cache by its pin and revision ([`Cache::summary`]), where a
//!   call dialog's reads keep theirs too, and is read again only when the
//!   chat's watch says it grew.
//! - `session.tool_records` for the calls of those lines whose view serves
//!   a summary and whose final record isn't held, up to [`MAX_CALLS`] a
//!   request. A final record is kept for good; a running call's start
//!   record comes from the same answer. A call still running is read again
//!   only when the chat's watch names it, or asks to catch up.
//!
//! The chat's one watch (`session.tool_records_watch`, shared with its call
//! dialogs and within their budget, [`super::call_dialog::live`]) is asked
//! for while a line in sight waits for a call's final record. A line above
//! or below the screen reads nothing until it scrolls into sight, and a
//! window that is hidden, or that only looks, asks for nothing.
//!
//! [`Cache::summary`]: alfonso_core::panes::call_dialog::cache::Cache::summary

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Weak};

use alfonso_core::wire::tool_display::{self, MAX_CALLS, MAX_PINS, Read};
use alfonso_core::wire::transcript::Key;

use crate::chat::call_facts::HeldFacts;
use crate::chat::items::{Entry, Item, Pinned};
use crate::chat::subject::Subject;
use crate::shown::ShownBy;
use crate::source::{Data, Live};
use crate::state::App;

/// What one chat's stretch lines read, and what came of it.
#[derive(Default)]
struct ChatWords {
    /// The link generation the reads below were sent on.
    link: u64,
    /// Each call's final record, kept for good, and each running call's
    /// start record, by the call's key. Its summaries stay empty: the views
    /// are kept in the call reader's cache.
    held: HeldFacts,
    /// Rises each time `held` changes.
    revision: u64,
    /// The pins whose views were asked for, on their way or answered. A
    /// pin here is not asked for again until the watch says its view grew.
    pins: BTreeSet<String>,
    /// The pins whose views the watch said grew since they were read.
    grown: BTreeSet<String>,
    /// The calls whose records were asked for. One with no final record yet
    /// is asked for again only when the watch names it.
    calls: BTreeSet<String>,
    /// The calls whose records read hasn't answered yet. The watch is asked
    /// for only once a call's answer came without its final record.
    in_flight: BTreeSet<String>,
}

/// What every chat's stretch lines read ([`Live::read_call_words`]).
#[derive(Default)]
pub(crate) struct CallWords {
    chats: HashMap<Key, ChatWords>,
}

impl CallWords {
    /// The chat can no longer be read: what its lines read goes.
    pub(crate) fn forget(&mut self, chat: &Key) {
        self.chats.remove(chat);
    }

    /// Marks a record of `chat` as asked for, as a read that starts does.
    #[cfg(test)]
    pub(crate) fn begin_for_test(&mut self, chat: &Key) {
        let words = self.chats.entry(chat.clone()).or_default();
        words.calls.insert("ck".into());
        words.in_flight.insert("ck".into());
    }

    /// Whether anything is held or asked for `chat`.
    #[cfg(test)]
    pub(crate) fn holds(&self, chat: &Key) -> bool {
        self.chats.contains_key(chat)
    }

    /// Takes the answer to `read`, sent for `chat` on link generation
    /// `link`. An answer from an earlier link, or for a chat forgotten
    /// since, is no answer.
    fn landed(
        data: &mut Data,
        chat: &Key,
        link: u64,
        read: &Read,
        answer: Result<Vec<u8>, String>,
    ) {
        let Some(words) = data
            .call_words
            .chats
            .get_mut(chat)
            .filter(|words| words.link == link)
        else {
            return;
        };
        match read {
            // A refused or unreadable answer is not asked again until the
            // watch says the views grew: a failure never loops.
            Read::Views(..) => {
                if let Ok(bytes) = answer
                    && tool_display::views(&bytes).is_ok()
                {
                    data.call_cache.keep_page(chat, read, bytes.into());
                }
            }
            Read::Records(_, keys) => {
                for key in keys {
                    words.in_flight.remove(key);
                }
                let Some(records) = answer
                    .ok()
                    .and_then(|bytes| tool_display::records(&bytes).ok())
                else {
                    return;
                };
                if words.held.take_records(&records) {
                    words.revision += 1;
                }
            }
            Read::Template(_) | Read::Detail(..) => {}
        }
    }
}

/// What a chat's line facts were last gathered from
/// ([`crate::chat::pane::Chat::worded`]): its items, the cache's revision,
/// and the revision of what its lines read.
#[derive(Default)]
pub(crate) struct Stamp(Option<(Weak<Vec<Item>>, u64, u64)>);

impl Stamp {
    fn holds(&self, items: &Arc<Vec<Item>>, cache: u64, words: u64) -> bool {
        self.0.as_ref().is_some_and(|(from, at, read)| {
            std::ptr::eq(from.as_ptr(), Arc::as_ptr(items)) && *at == cache && *read == words
        })
    }
}

/// Whether `chat`'s cache holds a view of `pin`, and whether that view
/// serves a summary.
fn view_of(data: &Data, chat: &Key, pin: &str) -> Option<bool> {
    data.call_cache
        .summary(chat, pin)
        .map(|(_, summary)| summary.is_some())
}

impl Live {
    /// Reads the views and records the stretch lines in sight wait for
    /// (`lines`, each chat's calls in them), and takes what each chat's
    /// watch said for them. Returns the chats whose lines wait for a call's
    /// final record, for which the chat's watch stays open.
    pub(crate) fn read_call_words(
        &self,
        data: &mut Data,
        lines: &[(Key, Vec<Arc<Pinned>>)],
    ) -> Vec<Key> {
        let link = data.call_live.link();
        let mut waiting = Vec::new();
        for (chat, calls) in lines {
            let hints = data.call_live.take_words(chat);
            let words = data.call_words.chats.entry(chat.clone()).or_default();
            if words.link != link {
                // What was on its way went with the link it was sent on.
                words.link = link;
                words.pins.clear();
                words.calls.clear();
                words.in_flight.clear();
            }
            for pin in hints.pins {
                words.grown.insert(pin);
            }
            if hints.catch_up {
                words.calls.clear();
            }
            for call in &hints.calls {
                words.calls.remove(call);
            }
            let views = self.due_views(data, chat, calls);
            for read in views {
                let Read::Views(pins, _) = &read else {
                    continue;
                };
                let pins = pins.clone();
                if self.send(data, chat, read) {
                    let words = data.call_words.chats.get_mut(chat).unwrap();
                    for pin in pins {
                        words.grown.remove(&pin);
                        words.pins.insert(pin);
                    }
                }
            }
            let (records, wait) = due_records(data, chat, calls);
            if wait {
                waiting.push(chat.clone());
            }
            for read in records {
                let Read::Records(_, keys) = &read else {
                    continue;
                };
                let keys = keys.clone();
                if self.send(data, chat, read) {
                    let words = data.call_words.chats.get_mut(chat).unwrap();
                    words.in_flight.extend(keys.iter().cloned());
                    words.calls.extend(keys);
                }
            }
        }
        waiting
    }

    /// The views reads due for `calls` of `chat`: each pin not yet asked
    /// for whose view the cache doesn't hold, and each whose view grew,
    /// naming the revision held.
    fn due_views(&self, data: &Data, chat: &Key, calls: &[Arc<Pinned>]) -> Vec<Read> {
        let words = &data.call_words.chats[chat];
        let mut due: Vec<String> = Vec::new();
        for call in calls {
            let pin = &call.pin;
            let grown = words.grown.contains(pin);
            let unread = !words.pins.contains(pin) && view_of(data, chat, pin).is_none();
            if (grown || unread) && !due.contains(pin) {
                due.push(pin.clone());
            }
        }
        due.chunks(MAX_PINS)
            .map(|pins| {
                let held: BTreeMap<String, u64> = pins
                    .iter()
                    .filter_map(|pin| {
                        let (revision, _) = data.call_cache.summary(chat, pin)?;
                        Some((pin.clone(), revision))
                    })
                    .collect();
                Read::Views(pins.to_vec(), held)
            })
            .collect()
    }

    /// Sends `read` for `chat` over the connection that reaches it; the
    /// answer lands at a later poll ([`CallWords::landed`]). False when the
    /// chat can't be reached now, so it is tried again at a later poll.
    fn send(&self, data: &mut Data, chat: &Key, read: Read) -> bool {
        let Some(reached) = self.reach_chat(data, chat) else {
            return false;
        };
        let link = data.call_live.link();
        let (out, key, conn) = (self.out.clone(), chat.clone(), reached.conn.clone());
        let task = async move {
            let answer = read.fetch(&conn).await;
            out.change(move |data| CallWords::landed(data, &key, link, &read, answer));
        };
        self.spawn_reached(data, &reached, task);
        true
    }
}

/// The records reads due for `calls` of `chat`, and whether any of them
/// waits for its final record. Only a call whose view serves a summary
/// is read: no other call's words come from its record. A final record a
/// call dialog already kept is taken from the cache instead.
fn due_records(data: &mut Data, chat: &Key, calls: &[Arc<Pinned>]) -> (Vec<Read>, bool) {
    let mut due: Vec<String> = Vec::new();
    let mut wait = false;
    for call in calls {
        if view_of(data, chat, &call.pin) != Some(true) {
            continue;
        }
        let kept = data.call_cache.kept_record(chat, &call.key, &call.pin);
        let words = data.call_words.chats.get_mut(chat).unwrap();
        if words.held.records.contains_key(&call.key) {
            continue;
        }
        if let Some(record) = kept {
            words.held.starts.remove(&call.key);
            words.held.records.insert(call.key.clone(), record);
            words.revision += 1;
            continue;
        }
        if !words.calls.contains(&call.key) {
            if !due.contains(&call.key) {
                due.push(call.key.clone());
            }
        } else if !words.in_flight.contains(&call.key) {
            // Answered without its final record: it runs still, and the
            // chat's watch says when its record lands.
            wait = true;
        }
    }
    let reads = due
        .chunks(MAX_CALLS)
        .map(|keys| Read::Records(chat.clone(), keys.to_vec()))
        .collect();
    (reads, wait)
}

/// The stored calls among `items` that name a view.
fn pinned(items: &[Item]) -> impl Iterator<Item = &Pinned> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Work { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .filter_map(|entry| match entry {
            Entry::Call(call) => call.pinned.as_deref(),
            _ => None,
        })
}

/// Has each chat in `shown` word its stretch lines from what the app holds
/// of its calls: the cache's views of the pins its calls name, and what
/// its lines read of their records. Gathered again only when the chat's
/// items, the cache or those records changed. Returns whether any chat's
/// words changed.
pub(crate) fn publish(s: &mut App, shown: &[(Subject, Key)]) -> bool {
    let mut changed = false;
    for (subject, chat) in shown {
        let name = subject.key();
        let Some(held) = ShownBy::peek(&s.chats).get(name) else {
            continue;
        };
        let items = held.items();
        let cache = s.data.call_cache.revision();
        let read = s.data.call_words.chats.get(chat);
        let revision = read.map_or(0, |read| read.revision);
        if held.worded.holds(items, cache, revision) {
            continue;
        }
        let mut facts = HeldFacts::default();
        for call in pinned(items) {
            if facts.summaries.contains_key(&call.pin) {
                continue;
            }
            if let Some((_, Some(summary))) = s.data.call_cache.summary(chat, &call.pin) {
                facts.summaries.insert(call.pin.clone(), summary.clone());
            }
        }
        if let Some(read) = read {
            facts.records.clone_from(&read.held.records);
            facts.starts.clone_from(&read.held.starts);
        }
        let stamp = Stamp(Some((Arc::downgrade(items), cache, revision)));
        if !held.shows_call_facts(&facts) {
            changed = true;
            ShownBy::apply_key(&mut s.chats, name, |store| {
                store.get_mut(name).unwrap().set_call_facts(facts);
                true
            });
        }
        if let Some(held) = ShownBy::quiet(&mut s.chats).get_mut(name) {
            held.worded = stamp;
        }
    }
    changed
}
