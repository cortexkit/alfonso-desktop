//! The views a chat's calls are worded with in its stretch lines, read while the
//! lines are in sight.
//!
//! A stretch's line words each call whose view serves a `summary` the way
//! the shared chat library does ([`crate::chat::tools::summarised`]): from
//! the summary, and what the call's entry in the chat's list says of it. Without a
//! call dialog open, nothing else reads the views, so the poll reads them here for
//! the lines that windows on screen show: `display.views` for each pin those lines'
//! calls name whose view isn't held yet, up to [`MAX_PINS`] a request. A view is
//! kept in the call reader's cache by its pin ([`Cache::summary`]), where a call
//! dialog's reads keep theirs too, and is read again when that cache let it go. A
//! read that failed is made again after a pause ([`Again`]). Nothing tells when a
//! view grew. A line above or below the screen reads nothing until it scrolls into
//! sight, and a window that is hidden, or that only looks, asks for nothing.
//!
//! [`Cache::summary`]: alfonso_core::panes::call_dialog::cache::Cache::summary

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::wire::tool_display::{self, MAX_PINS, Read};
use alfonso_core::wire::transcript::Key;

use crate::chat::items::Pinned;
use crate::source::{Data, Live};

/// What one chat's stretch lines read, and what came of it.
#[derive(Default)]
struct ChatWords {
    /// The link generation the reads below were sent on.
    link: u64,
    /// The pins whose views were asked for and are on their way, or whose
    /// answer had no view of them. A pin here is not asked for again.
    pins: BTreeSet<String>,
    /// The pins whose last read failed.
    again: HashMap<String, Again>,
}

/// When a view whose read failed is read again.
#[derive(Clone, Copy)]
struct Again {
    at: Instant,
    pause: Duration,
}

/// How long after a failure a view is read again. Each further failure in a row
/// doubles it.
const PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

impl Again {
    fn after(last: Option<Self>, now: Instant) -> Self {
        let pause = last.map_or(PAUSE, |last| (last.pause * 2).min(LONGEST_PAUSE));
        let at = now + pause;
        Self { at, pause }
    }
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

    /// The chat has another link to the same computer: what was asked for
    /// went with the old one, and what was read stays.
    pub(crate) fn read_over(&mut self, chat: &Key) {
        if let Some(words) = self.chats.get_mut(chat) {
            words.pins.clear();
            words.again.clear();
        }
    }

    /// Marks a view for `chat` as asked for, as a read that starts does.
    #[cfg(test)]
    pub(crate) fn begin_for_test(&mut self, chat: &Key) {
        let words = self.chats.entry(chat.clone()).or_default();
        words.pins.insert("pin".into());
    }

    /// Whether a view for `chat` is waited for.
    #[cfg(test)]
    pub(crate) fn waits(&self, chat: &Key) -> bool {
        let held = self.chats.get(chat);
        held.is_some_and(|words| !words.pins.is_empty())
    }

    /// Whether anything is held or asked for `chat`.
    #[cfg(test)]
    pub(crate) fn holds(&self, chat: &Key) -> bool {
        self.chats.contains_key(chat)
    }

    /// Takes the answer to `read`, sent for `chat` on link generation
    /// `link`. An answer from an earlier link, or for a chat forgotten
    /// since, is no answer. Returns after how long a read that failed is due
    /// again.
    fn landed(
        data: &mut Data,
        chat: &Key,
        link: u64,
        read: &Read,
        answer: Result<Vec<u8>, String>,
        now: Instant,
    ) -> Option<Duration> {
        let words = data.call_words.chats.get_mut(chat);
        let words = words.filter(|words| words.link == link)?;
        let Read::Views(pins, _) = read else {
            return None;
        };
        {
            {
                let answer = answer
                    .ok()
                    .filter(|bytes| tool_display::views(bytes).is_ok());
                let Some(bytes) = answer else {
                    let mut wait = None;
                    for pin in pins {
                        words.pins.remove(pin);
                        let again = Again::after(words.again.remove(pin), now);
                        words.again.insert(pin.clone(), again);
                        wait = wait.max(Some(again.pause));
                    }
                    return wait;
                };
                data.call_cache.keep_page(chat, read, bytes.into());
                for pin in pins {
                    words.again.remove(pin);
                    // From now on the cache says whether it is there. One that
                    // the answer had no view of isn't asked for in each poll.
                    if data.call_cache.summary(chat, pin).is_some() {
                        words.pins.remove(pin);
                    }
                }
            }
        }
        None
    }
}

impl Live {
    /// Reads the views that word the calls of `lines`, each chat's calls in the
    /// stretch lines in sight. A row is made again when a view arrives.
    pub(crate) fn read_call_views(&self, data: &mut Data, lines: &[(Key, Vec<Arc<Pinned>>)]) {
        let link = data.call_link.generation();
        for (chat, calls) in lines {
            let words = data.call_words.chats.entry(chat.clone()).or_default();
            if words.link != link {
                words.link = link;
                words.pins.clear();
                words.again.clear();
            }
            for read in self.due_views(data, chat, calls) {
                let Read::Views(pins, _) = &read else {
                    continue;
                };
                let pins = pins.clone();
                if self.send(data, chat, read)
                    && let Some(words) = data.call_words.chats.get_mut(chat)
                {
                    words.pins.extend(pins);
                }
            }
        }
    }

    /// The views reads due for `calls` of `chat`: each pin not yet asked for whose
    /// view the cache doesn't hold, once the pause after a failure is over.
    fn due_views(&self, data: &Data, chat: &Key, calls: &[Arc<Pinned>]) -> Vec<Read> {
        let words = &data.call_words.chats[chat];
        let now = Instant::now();
        let mut due: Vec<String> = Vec::new();
        for call in calls {
            let pin = &call.pin;
            let rests = words.again.get(pin).is_some_and(|again| again.at > now);
            let is_held = data.call_cache.summary(chat, pin).is_some();
            if !words.pins.contains(pin) && !is_held && !rests && !due.contains(pin) {
                due.push(pin.clone());
            }
        }
        due.chunks(MAX_PINS)
            .map(|pins| Read::Views(pins.to_vec(), BTreeMap::new()))
            .collect()
    }

    /// Sends `read` for `chat` over the connection that reaches it; the
    /// answer lands at a later poll ([`CallWords::landed`]). False when the
    /// chat can't be reached now, so it is tried again at a later poll.
    fn send(&self, data: &mut Data, chat: &Key, read: Read) -> bool {
        let Some(reached) = self.reach_chat(data, chat) else {
            return false;
        };
        let link = data.call_link.generation();
        let (out, key, conn) = (self.out.clone(), chat.clone(), reached.conn.clone());
        let task = async move {
            let answer = read.fetch(&conn).await;
            let (again, wait) = tokio::sync::oneshot::channel();
            out.change(move |data| {
                let now = Instant::now();
                let _ = again.send(CallWords::landed(data, &key, link, &read, answer, now));
            });
            out.wake_after(wait).await;
        };
        self.spawn_reached(data, &reached, task);
        true
    }
}

#[cfg(test)]
#[path = "call_words/views_tests.rs"]
mod views_tests;
