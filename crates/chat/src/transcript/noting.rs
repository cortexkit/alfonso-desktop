//! What changed in a held chat since its one reader last asked.
//!
//! Every update runs inside [`Transcript::noting`]. Messages, records and
//! notices are named where they are written. Three things change in many
//! places and are few, so they are compared with what the last update left
//! instead: the replies being written, whether the agent works, and which
//! message is its newest. Two stores keep a list of what they touched, read
//! here at the end: what the reader said of each turn's end
//! ([`super::turn_ends`]), and the id each stored message streamed under
//! ([`super::identity`]).

use std::sync::Arc;

use super::{Changes, Key, Role, Transcript, Transcripts};

#[cfg(test)]
mod checked;
#[cfg(test)]
mod tests;

/// How many names are kept for a reader who doesn't ask. Past it the reader
/// starts over, which costs it about as much as that many names would.
const NAMES_KEPT: usize = 4096;

/// The changes noted since the reader last asked, and how the replies and
/// the turn stood after the last update, which the next one is compared with.
pub(super) struct Noted {
    changes: Changes,
    /// An update is running, so one inside it is a part of it.
    within: bool,
    /// The list of messages, or of the older conversation, changed in this
    /// update, so the agent's newest message may be another one.
    pub(super) rows_changed: bool,
    replies: Vec<Reply>,
    turn: Turn,
    /// Turns off the comparison of everything before and after each update,
    /// for a test of a chat too long for it.
    #[cfg(test)]
    pub(super) unchecked: bool,
}

/// A reply being written, or kept until it is stored, as an update left it.
struct Reply {
    message: String,
    epoch: u64,
    written: bool,
}

#[derive(Default, PartialEq, Eq)]
struct Turn {
    in_turn: bool,
    calls_run: bool,
    newest: Option<String>,
}

impl Default for Noted {
    /// Nobody has asked yet. The first answer is that everything is new, so
    /// until then no single name is kept.
    fn default() -> Self {
        Self {
            changes: Changes {
                all: true,
                ..Changes::default()
            },
            within: false,
            rows_changed: false,
            replies: Vec::new(),
            turn: Turn::default(),
            #[cfg(test)]
            unchecked: false,
        }
    }
}

impl Noted {
    /// Nothing held before can be kept, so no single name says more.
    pub(super) fn all(&mut self) {
        self.changes.all = true;
        self.changes.messages.clear();
        self.changes.calls.clear();
    }

    pub(super) fn message(&mut self, id: &str) {
        if !self.changes.all && !self.changes.messages.contains(id) {
            self.changes.messages.insert(Arc::from(id));
            self.bound();
        }
    }

    pub(super) fn call(&mut self, key: &str) {
        if !self.changes.all && !self.changes.calls.contains(key) {
            self.changes.calls.insert(key.to_owned());
            self.bound();
        }
    }

    fn bound(&mut self) {
        if self.changes.messages.len() + self.changes.calls.len() > NAMES_KEPT {
            self.all();
        }
    }
}

impl Transcripts {
    /// What the updates since the last call changed in `key`'s chat, for the
    /// app that holds its chats only through here. `None` when no such chat
    /// is held. [`Transcript::take_changes`] says what one reader means.
    pub fn take_changes(&mut self, key: &Key) -> Option<Changes> {
        self.by.get_mut(key).map(Transcript::take_changes)
    }
}

impl Transcript {
    /// What changed since the last call. The chat has one reader: a second
    /// one would take names from the first.
    pub fn take_changes(&mut self) -> Changes {
        // What was written from outside since the last update counts too.
        self.noting(|_| ());
        std::mem::take(&mut self.noted.changes)
    }

    /// Runs `update`, one whole change of the chat, and notes what it did.
    /// Everything that writes what a reader draws from runs in here.
    pub(super) fn noting<T>(&mut self, update: impl FnOnce(&mut Self) -> T) -> T {
        if self.noted.within {
            return update(self);
        }
        self.noted.within = true;
        self.adopt_rows();
        #[cfg(test)]
        let before = checked::Before::of(self);
        let out = update(self);
        self.note_what_was_touched();
        self.note_replies();
        self.note_turn();
        #[cfg(test)]
        before.check(self);
        self.noted.within = false;
        out
    }

    fn note_what_was_touched(&mut self) {
        for id in self.turn_ends.take_touched() {
            self.noted.message(&id);
        }
        for id in self.aliases.take_touched() {
            self.noted.message(&id);
        }
    }

    /// Names each reply that ended, went, or was begun anew. Its reader gets
    /// the words themselves with each update, so a reply that only grew is
    /// left out. One that took its stored id is named under both: the id it
    /// had is gone, and the stored one has a name on the stream now.
    fn note_replies(&mut self) {
        let lives = || self.live.iter().chain(&self.finished);
        let same = lives().count() == self.noted.replies.len()
            && lives().zip(&self.noted.replies).all(|(live, was)| {
                live.message_id == was.message
                    && live.epoch == was.epoch
                    && live.written == was.written
            });
        if same {
            return;
        }
        let now: Vec<Reply> = lives()
            .map(|live| Reply {
                message: live.message_id.clone(),
                epoch: live.epoch,
                written: live.written,
            })
            .collect();
        let was = std::mem::replace(&mut self.noted.replies, now);
        let stands = |among: &[Reply], one: &Reply| {
            among.iter().any(|other| {
                (&other.message, other.epoch, other.written)
                    == (&one.message, one.epoch, one.written)
            })
        };
        let named: Vec<String> = was
            .iter()
            .filter(|one| !stands(&self.noted.replies, one))
            .chain(
                self.noted
                    .replies
                    .iter()
                    .filter(|one| one.written && !stands(&was, one)),
            )
            .map(|one| one.message.clone())
            .collect();
        for id in named {
            self.noted.message(&id);
        }
    }

    fn note_turn(&mut self) {
        let (in_turn, calls_run) = (self.in_turn(), self.calls_run());
        if std::mem::take(&mut self.noted.rows_changed) {
            let newest = self.newest_assistant();
            if self.noted.turn.newest.as_deref() != newest {
                self.noted.turn.newest = newest.map(str::to_owned);
                self.noted.changes.turn = true;
            }
        }
        let turn = &mut self.noted.turn;
        if (turn.in_turn, turn.calls_run) != (in_turn, calls_run) {
            (turn.in_turn, turn.calls_run) = (in_turn, calls_run);
            self.noted.changes.turn = true;
        }
    }

    /// The agent's newest message, of the older conversation when the
    /// messages held none.
    fn newest_assistant(&self) -> Option<&str> {
        self.simple
            .messages
            .iter()
            .chain(&self.messages)
            .rev()
            .inspect(|_| look(1))
            .find(|row| row.role == Role::Assistant)
            .map(|row| row.message_id.as_str())
    }
}

/// Counts messages of a held chat that an update read, for the tests of what
/// an update costs. Whatever goes over the list says so here.
#[cfg(not(test))]
pub(super) fn look(_: usize) {}

#[cfg(test)]
pub(super) fn look(count: usize) {
    LOOKED.with(|looked| looked.set(looked.get() + count));
}

#[cfg(test)]
thread_local! {
    static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
