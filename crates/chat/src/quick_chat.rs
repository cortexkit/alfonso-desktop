//! A quick session's chat, kept apart from every other chat.
//!
//! A quick session is a chat a person starts from the rail's Sessions list,
//! with no Alfonso behind it. Two computers can each hold a session with the
//! same harness and session id, and an ordinary chat read by that same pair
//! is yet another chat. So a quick session's chat is known by the computer
//! that owns it together with the exact runner, harness and session its
//! decoded open receipt or list row names ([`QuickChatKey`]), never by the
//! pair alone.
//!
//! Its transcript is held in a store of its own ([`QuickTranscripts`]), one
//! [`Transcripts`] per chat, beside the ordinary store and never inside it,
//! and saved apart from every other chat. Within its own store a chat is
//! read by its `(harness, session)` pair, as every chat is, so the ordinary
//! reading, watching and claiming code serves it unchanged.

use std::collections::{HashMap, HashSet};

use crate::transcript::{Held, Key, Transcript, Transcripts};

/// A decoded open receipt or list row of a quick session, which alone names
/// a [`QuickChatKey`].
pub trait ChatRow {
    /// The service's id of the computer the row came from.
    fn computer(&self) -> &str;
    fn runner(&self) -> &str;
    fn harness(&self) -> &str;
    fn session(&self) -> &str;
}

/// A quick session's chat: the computer that owns it, by the service's
/// computer id, and the runner, harness and session its row names, exactly
/// as the row gave them.
///
/// It is made only from a decoded row ([`Self::of_row`]), or read back from
/// this app's own saved copy of such a chat. Nothing else (the model picked
/// now, an Alfonso's binding, another computer's row) can name one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QuickChatKey {
    computer: String,
    runner: String,
    harness: String,
    session: String,
}

impl QuickChatKey {
    /// The chat a decoded open receipt or list row names, on the computer
    /// the row names. The caller has already checked that the row came from
    /// that computer's own link.
    pub fn of_row(row: &impl ChatRow) -> Self {
        Self {
            computer: row.computer().to_owned(),
            runner: row.runner().to_owned(),
            harness: row.harness().to_owned(),
            session: row.session().to_owned(),
        }
    }

    /// A chat read back from this app's saved copy of it, which was saved
    /// under a key first made from a row.
    pub fn restored(computer: String, runner: String, harness: String, session: String) -> Self {
        Self {
            computer,
            runner,
            harness,
            session,
        }
    }

    /// The service's id of the computer that owns the chat.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    /// The runner that hosts the chat.
    pub fn runner(&self) -> &str {
        &self.runner
    }

    /// The chat harness within that runner.
    pub fn harness(&self) -> &str {
        &self.harness
    }

    /// The chat's id on that runner and harness.
    pub fn session(&self) -> &str {
        &self.session
    }

    /// The pair the chat is read by inside its own store. It names the chat
    /// only together with this key: never use it to look in the ordinary
    /// store.
    pub fn pair(&self) -> Key {
        (self.harness.clone(), self.session.clone())
    }
}

/// How many quick chats nothing shows are kept, with their messages, after
/// the last holder let them go; past this, the one let go longest ago is
/// forgotten. The ordinary store keeps the same number of its own.
pub const KEPT: usize = 32;

/// Every quick session's chat the app holds, each in its own
/// [`Transcripts`], by its [`QuickChatKey`].
#[derive(Default)]
pub struct QuickTranscripts {
    accept_notice_records: bool,
    by: HashMap<QuickChatKey, Transcripts>,
    /// When each chat nothing holds was let go, by a count of releases, so
    /// the one let go longest ago is forgotten first.
    let_go: HashMap<QuickChatKey, u64>,
    releases: u64,
    /// Chats whose session was deleted or otherwise retired. Their copy stays
    /// readable while something still shows it, but nothing reads, saves or
    /// restores them again.
    retired: HashSet<QuickChatKey>,
    /// How many generations every store has handed its follows, together.
    /// Each store hands its next follow the next one, so no two follows
    /// share a generation, even of a chat forgotten and then held again in a
    /// new store: a late answer to an earlier follow never matches a later
    /// one's.
    generations: u64,
}

impl QuickTranscripts {
    pub fn with_notice_records(accept_notice_records: bool) -> Self {
        Self {
            accept_notice_records,
            ..Self::default()
        }
    }

    /// The transcript of `key`'s chat, while something holds it or it is
    /// kept.
    pub fn of(&self, key: &QuickChatKey) -> Option<&Transcript> {
        self.by.get(key)?.of(&key.pair())
    }

    /// `key`'s own store, for a caller that reads it by [`QuickChatKey::pair`].
    pub fn store(&self, key: &QuickChatKey) -> Option<&Transcripts> {
        self.by.get(key)
    }

    /// Runs `change` on `key`'s own store and the pair it reads the chat by.
    /// A chat with no store (never held, or forgotten since) gets none: a
    /// late answer can't make one. Updates for a retired chat are dropped
    /// too: `None`.
    pub fn update<R>(
        &mut self,
        key: &QuickChatKey,
        change: impl FnOnce(&mut Transcripts, &Key) -> R,
    ) -> Option<R> {
        if self.retired.contains(key) {
            return None;
        }
        let store = self.by.get_mut(key)?;
        store.count_generations_from(self.generations);
        let changed = change(store, &key.pair());
        self.generations = self.generations.max(store.generations());
        Some(changed)
    }

    /// A new store for a chat, handing its follows generations past every
    /// one handed before.
    fn new_store(&self) -> Transcripts {
        let mut store = Transcripts::with_notice_records(self.accept_notice_records);
        store.count_generations_from(self.generations);
        store
    }

    /// Counts one more holder of `key`'s chat, as [`Transcripts::acquire`]
    /// does, making its store first when there is none: returns the follow
    /// to start and the claim to resume from, or `None` while one still
    /// reads it or there is no link. A retired chat is held as it is and
    /// never read again.
    pub fn acquire(&mut self, key: &QuickChatKey, connected: bool) -> Option<Option<Held>> {
        self.let_go.remove(key);
        let connected = connected && !self.retired.contains(key);
        if !self.by.contains_key(key) {
            let store = self.new_store();
            self.by.insert(key.clone(), store);
        }
        self.by.get_mut(key)?.acquire(&key.pair(), connected)
    }

    /// Counts one holder of `key`'s chat less. When none is left its follow
    /// stops at once and the chat is kept with its messages, up to [`KEPT`]
    /// such chats. A retired chat nothing holds is forgotten. Returns whether
    /// the chat is no longer held.
    pub fn release(&mut self, key: &QuickChatKey) -> bool {
        let Some(store) = self.by.get_mut(key) else {
            return false;
        };
        let pair = key.pair();
        let Some(at) = store.release(&pair) else {
            return false;
        };
        store.hide_if_still_let_go(&pair, at);
        store.stop_if_still_let_go(&pair, at);
        if self.retired.contains(key) {
            self.forget(key);
            return true;
        }
        self.releases += 1;
        self.let_go.insert(key.clone(), self.releases);
        self.trim();
        true
    }

    /// Stops `key`'s follow and drops its store, messages and claim.
    pub fn forget(&mut self, key: &QuickChatKey) {
        if let Some(mut store) = self.by.remove(key) {
            store.forget(&key.pair());
        }
        self.let_go.remove(key);
    }

    /// The chat's session is gone: its follow stops now, and it is never
    /// read, saved or read back from disk again. A window still showing it
    /// keeps the copy it holds until it lets go; one nothing holds is
    /// forgotten now.
    pub fn retire(&mut self, key: &QuickChatKey) {
        self.retired.insert(key.clone());
        let held = self.by.get_mut(key).is_some_and(|store| {
            store.stop_reading(&key.pair());
            !store.wanted_sessions().is_empty()
        });
        if !held {
            self.forget(key);
        }
    }

    pub fn is_retired(&self, key: &QuickChatKey) -> bool {
        self.retired.contains(key)
    }

    /// The chats something holds now.
    pub fn held(&self) -> Vec<QuickChatKey> {
        self.by
            .iter()
            .filter(|(_, store)| !store.wanted_sessions().is_empty())
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Every chat the store has, held or kept.
    pub fn keys(&self) -> impl Iterator<Item = &QuickChatKey> {
        self.by.keys()
    }

    pub fn accepts_notice_records(&self) -> bool {
        self.accept_notice_records
    }

    /// Every chat's own store, for saving them; retired chats are left out.
    pub(crate) fn stores_mut(&mut self) -> impl Iterator<Item = (&QuickChatKey, &mut Transcripts)> {
        let retired = &self.retired;
        self.by
            .iter_mut()
            .filter(move |(key, _)| !retired.contains(*key))
    }

    /// Puts a chat read back from disk among the kept ones, unless it is
    /// retired or already held.
    pub fn restore_with(&mut self, key: QuickChatKey, restore: impl FnOnce(&mut Transcripts)) {
        if self.retired.contains(&key) || self.by.contains_key(&key) {
            return;
        }
        let mut store = self.new_store();
        restore(&mut store);
        if store.of(&key.pair()).is_none() {
            return;
        }
        self.releases += 1;
        self.let_go.insert(key.clone(), self.releases);
        self.by.insert(key, store);
        self.trim();
    }

    /// Forgets the kept chats let go longest ago until at most [`KEPT`] are
    /// kept.
    fn trim(&mut self) {
        let mut kept: Vec<(u64, QuickChatKey)> = self
            .let_go
            .iter()
            .map(|(key, at)| (*at, key.clone()))
            .collect();
        kept.sort();
        let forget = kept.len().saturating_sub(KEPT);
        for (_, key) in kept.into_iter().take(forget) {
            self.forget(&key);
        }
    }
}
