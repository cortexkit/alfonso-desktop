//! The window's unsent drafts and its one pending save.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use alfonso_core::drafts::{self, Draft, Drafts, SAVE_AFTER, Store};
use alfonso_core::panes::ask_dialog::unsent::SavedQuestion;
use alfonso_core::wire::notes::Notes;
use alfonso_core::wire::outbox::{SavedFile, SavedMessage};
use alfonso_core::wire::reviews::Subject;
use alfonso_core::wire::rooms::SavedPost;
use rune::{TextEdit, Tx};

use crate::shared_clock::Now;
use crate::shown::Shown;
use crate::snapshot_writer::{AT_QUIT, Queued, Saves};

/// A separate draft key, never a message addressed to a Fonso or a room.
pub(crate) const HIRE_DRAFT: &str = "restart/hire";
use crate::state::App;

/// A reopened field continues writing after its last character.
pub(crate) fn words(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.set_selection(text.len(), text.len());
    edit
}

/// What the status bar says while the disk doesn't take the drafts.
pub(crate) const UNSAVED: &str = "Alfonso can’t save your drafts on this disk right now.";
/// How long the disk may refuse them before it does. Most often another program
/// holds the file for a moment only.
const SAID_AFTER: f64 = 5.;

/// Whether what the person wrote and hasn't sent is on the disk.
#[derive(Default)]
pub(crate) struct Unsaved {
    /// Since when it isn't, on the clock all windows share.
    since: Option<f64>,
    /// The status bar says so.
    pub(crate) said: bool,
}

/// Notes since when the disk owes the person their words, and has the status
/// bar say it after a while. Returns whether the bar changed.
pub(crate) fn follow_disk(s: &mut App, clock: Now, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        // It saves nothing, so a picture keeps the line it was set up with.
        return false;
    }
    let now = clock.seconds();
    let held = Shown::peek(&s.unsaved);
    let owes = Shown::peek(&s.drafts).owes();
    let since = owes.then(|| held.since.unwrap_or(now));
    let due = since.map(|since| since + SAID_AFTER);
    let said = due.is_some_and(|due| due <= now);
    let changed = held.said != said;
    if held.since != since {
        Shown::quiet(&mut s.unsaved).since = since;
    }
    if let Some(due) = due.filter(|_| !said) {
        tx.wake_at(clock.wake(due));
    }
    if changed {
        s.unsaved.said = said;
        if said {
            tx.announce(UNSAVED.to_owned(), rune::LiveRegion::Polite);
        }
    }
    changed
}

/// Saves the drafts one last time and returns whether the person's unsent words
/// would still be lost if Alfonso closed now. It waits for the disk, as closing
/// does, and at most as long. The question before Alfonso closes
/// ([`crate::dialog::before_closing`]) names it when it is true: nothing else
/// would tell the person that the words are gone.
pub(crate) fn lost_by_closing(s: &mut App) -> bool {
    if s.windows.iter().all(|window| window.gate.looks_only()) {
        return false;
    }
    let drafts = Shown::quiet(&mut s.drafts);
    drafts.flush_pending(false);
    (drafts.file.as_ref()).is_some_and(|file| !drafts.saves.last_try(file, AT_QUIT))
}

#[derive(Default)]
pub(crate) struct DraftsFile {
    /// The file, and what writes it. None in a window that saves nothing.
    file: Option<PathBuf>,
    store: Option<Arc<Mutex<Store>>>,
    /// Has the store write away from the window's thread; the app's own
    /// queues, which its quit waits for.
    pub(crate) saves: Saves,
    held: Drafts,
    /// Only a draft read at startup can bring back the Hire form. A save in
    /// progress must never open a second form in this process.
    pub(crate) resume_hire: bool,
    /// A queued snapshot can supersede an earlier one. Only the writer knows
    /// which snapshot reached disk. Keep keys, not a second copy of drafts.
    saved: Arc<AtomicU64>,
    snapshot: u64,
    edited: HashMap<String, u64>,
    changed: bool,
    /// The change waiting to be saved must be saved at once, not after a
    /// pause: it is a post, a message or a question on its way, which a
    /// restart must not lose.
    at_once: bool,
    due: Option<f64>,
    wake: Option<f64>,
    /// The edit revision of each document's notes changed since the app
    /// started, by notes key, kept only while the document has notes. A
    /// press on Send records it, and any change to the notes after it (an
    /// undone edit or a send that changed nothing but its state included)
    /// shows as a different revision. Not saved: it means nothing to a
    /// later run.
    notes_revisions: HashMap<String, u64>,
    /// The last revision given out. Revisions only grow, so notes written
    /// again after they were all sent or removed never take a revision an
    /// earlier press saw.
    notes_edits: u64,
    #[cfg(test)]
    pub(crate) writes: usize,
    #[cfg(test)]
    pub(crate) read_error: Option<String>,
}

impl DraftsFile {
    pub(crate) fn open(config: Option<&Path>) -> Self {
        let Some(config) = config else {
            return Self::default();
        };
        let mut opened = Self::default();
        let (store, read) = Store::open(config);
        let file = store.file();
        match read {
            Ok(held) => {
                opened.resume_hire = held.messages.contains_key(HIRE_DRAFT);
                opened.held = held;
            }
            Err(error) => {
                let message = format!(
                    "{} could not be read ({error}); no drafts kept",
                    file.display()
                );
                alfonso_core::log_line!("{message}");
                #[cfg(test)]
                {
                    opened.read_error = Some(message);
                }
            }
        }
        opened.file = Some(file);
        opened.store = Some(Arc::new(Mutex::new(store)));
        opened
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Draft> {
        self.held.messages.get(key)
    }

    pub(crate) fn keep_hire(&mut self, text: String) -> Option<Queued> {
        self.set_text(HIRE_DRAFT, text);
        self.flush_pending(false);
        self.queued()
    }

    pub(crate) fn notes(&self, key: &str) -> Option<&Notes> {
        self.held.notes.get(key)
    }

    /// The key of the notes on `subject`, whose Fonso is read from the paired
    /// `computer`, or from this one ([`Drafts::notes_key_of`]).
    pub(crate) fn notes_key_of(&self, subject: &Subject, computer: Option<&str>) -> String {
        self.held.notes_key_of(subject, computer)
    }

    /// The person's notes on every document.
    pub(crate) fn all_notes(&self) -> impl Iterator<Item = &Notes> {
        self.held.notes.values()
    }

    /// The edit revision of the notes under `key`: none while they are as
    /// the drafts file held them at the start, or while there are none.
    pub(crate) fn notes_revision(&self, key: &str) -> Option<u64> {
        self.notes_revisions.get(key).copied()
    }

    pub(crate) fn set_notes(&mut self, key: &str, notes: Notes) {
        let save = drafts::notes_save(self.notes(key), &notes);
        let changed = match self.notes(key) {
            Some(held) => *held != notes,
            None => !notes.is_empty(),
        };
        drafts::keep_notes(&mut self.held.notes, key, notes);
        if changed {
            self.notes_edits += 1;
            if self.notes(key).is_some() {
                self.notes_revisions
                    .insert(key.to_owned(), self.notes_edits);
            } else {
                self.notes_revisions.remove(key);
            }
        }
        match save {
            drafts::NotesSave::Soon => self.changed = true,
            drafts::NotesSave::Now => self.write(),
        }
    }

    pub(crate) fn set(&mut self, key: &str, draft: Draft) {
        if self.held.set(key, draft) {
            self.edited(key);
        }
    }

    pub(crate) fn set_text(&mut self, key: &str, text: String) {
        if self.held.set_text(key, text) {
            self.edited(key);
        }
    }

    /// The files added to the unsent message under `key`.
    pub(crate) fn files(&self, key: &str) -> &[SavedFile] {
        self.held.files.get(key).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn set_files(&mut self, key: &str, files: Vec<SavedFile>) {
        if self.held.set_files(key, files) {
            self.edited(key);
        }
    }

    fn edited(&mut self, key: &str) {
        self.changed = true;
        self.edited.insert(key.to_owned(), self.snapshot + 1);
    }

    pub(crate) fn unsaved_keys(&self) -> impl Iterator<Item = &str> {
        let saved = self.saved.load(Ordering::Acquire);
        self.edited.iter().filter_map(move |(key, revision)| {
            (*revision > saved
                && (self.held.messages.contains_key(key) || self.held.files.contains_key(key)))
            .then_some(key.as_str())
        })
    }

    /// Each room's posts the module hasn't taken yet, by room id.
    pub(crate) fn posts(&self) -> &std::collections::HashMap<String, Vec<SavedPost>> {
        &self.held.posts
    }

    /// Keeps `room`'s posts the module hasn't taken yet, saved at the next
    /// poll without the pause typing waits for.
    pub(crate) fn set_posts(&mut self, room: &str, posts: Vec<SavedPost>) {
        if self.held.set_posts(room, posts) {
            self.changed = true;
            self.at_once = true;
        }
    }

    /// Each Alfonso's messages Occipital hasn't taken yet, by its id.
    pub(crate) fn sent(&self) -> &std::collections::HashMap<String, Vec<SavedMessage>> {
        &self.held.sent
    }

    /// Keeps `agent`'s messages Occipital hasn't taken yet, saved at the
    /// next poll without the pause typing waits for.
    pub(crate) fn set_sent(&mut self, agent: &str, sent: Vec<SavedMessage>) {
        if self.held.set_sent(agent, sent) {
            self.changed = true;
            self.at_once = true;
        }
    }

    /// The question about each ask that Agent Coordination hasn't taken yet,
    /// by ask id.
    pub(crate) fn questions(&self) -> &HashMap<String, SavedQuestion> {
        &self.held.questions
    }

    /// Keeps the question about ask `ask` that wasn't taken yet, or forgets
    /// it. A change of the question itself is saved at the next poll without
    /// the pause typing waits for; what is written in its box since waits for
    /// that pause as any typing does.
    pub(crate) fn set_question(&mut self, ask: &str, question: Option<SavedQuestion>) {
        let typed_alone = match (self.held.questions.get(ask), &question) {
            (Some(held), Some(now)) => held.stands_as(now),
            _ => false,
        };
        if self.held.set_question(ask, question) {
            self.changed = true;
            self.at_once |= !typed_alone;
        }
    }

    pub(crate) fn forget_ask(&mut self, ask: &str) {
        self.changed |= drafts::forget_ask(&mut self.held.messages, ask);
        self.changed |= drafts::forget_ask(&mut self.held.files, ask);
        self.set_question(ask, None);
    }

    /// Forgets all the person wrote to ask `ask` but field `kept`.
    pub(crate) fn forget_ask_but(&mut self, ask: &str, kept: &str) {
        self.changed |= drafts::forget_ask_but(&mut self.held.messages, ask, kept);
        self.changed |= drafts::forget_ask_but(&mut self.held.files, ask, kept);
    }

    /// The drafts as core holds them, to look at.
    pub(crate) fn held(&self) -> &Drafts {
        &self.held
    }

    #[cfg(test)]
    pub(crate) fn ask_writing(&self, ask: &str) -> Option<String> {
        self.held.ask_writing(ask)
    }

    /// Whether `poll` would change anything at `now`, on the clock all windows
    /// share ([`crate::shared_clock`]). The window's poll asks
    /// first through a shared borrow: a mutable borrow of the drafts' cell is
    /// a write, and builds again every pane that reads a draft.
    pub(crate) fn has_work(&self, looks_only: bool, now: f64) -> bool {
        !looks_only
            && self.file.is_some()
            && (self.changed
                || self.wake.is_some_and(|wake| wake <= now)
                || self
                    .due
                    .is_some_and(|due| due <= now || self.wake.is_none()))
    }

    pub(crate) fn poll(&mut self, looks_only: bool, clock: Now, tx: &mut Tx) {
        if looks_only {
            return;
        }
        if self.file.is_none() {
            return;
        }
        let now = clock.seconds();
        if std::mem::take(&mut self.changed) {
            let wait = if std::mem::take(&mut self.at_once) {
                0.
            } else {
                SAVE_AFTER.as_secs_f64()
            };
            self.due = Some(now + wait);
        }
        if self.wake.is_some_and(|wake| wake <= now) {
            self.wake = None;
        }
        let Some(due) = self.due else { return };
        if due <= now {
            self.due = None;
            self.write();
        } else if self.wake.is_none() {
            // Let an already requested wake check the new deadline after an
            // edit. Typing doesn't leave a series of wakes behind it.
            tx.wake_at(clock.wake(due));
            self.wake = Some(due);
        }
    }

    /// What the file holds now, read back from disk; null when there is
    /// none or it can't be read.
    #[cfg(test)]
    pub(crate) fn on_disk(&self) -> serde_json::Value {
        self.file
            .as_ref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(serde_json::Value::Null)
    }

    /// Saves a draft even if the window closes before its timer can run.
    pub(crate) fn flush_pending(&mut self, looks_only: bool) {
        if !looks_only && (self.changed || self.due.is_some()) {
            self.changed = false;
            self.at_once = false;
            self.due = None;
            self.write();
        }
    }

    fn write(&mut self) {
        let (Some(file), Some(store)) = (&self.file, &self.store) else {
            return;
        };
        let (held, store) = (self.held.clone(), store.clone());
        let saved = self.saved.clone();
        let done = saved.load(Ordering::Acquire);
        self.edited.retain(|_, rev| *rev > done);
        self.snapshot += 1;
        let snapshot = self.snapshot;
        self.saves.queue(file, move || {
            // A save that panicked left the file as it was, so this goes on.
            let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
            store.save(held.clone())?;
            saved.store(snapshot, Ordering::Release);
            Ok(())
        });
        #[cfg(test)]
        {
            self.writes += 1;
        }
    }

    /// Whether the disk hasn't taken the last save.
    fn owes(&self) -> bool {
        (self.file.as_ref()).is_some_and(|file| self.saves.owes(file))
    }

    /// The writes of the file asked for so far, for a request that must be
    /// in it before it leaves ([`crate::snapshot_writer::before_a_send`]).
    pub(crate) fn queued(&self) -> Option<Queued> {
        self.saves.queued(self.file.as_ref()?)
    }
}
