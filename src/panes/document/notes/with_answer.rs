//! What a question's answer does with the notes on its documents, which go
//! before it on the same press
//! (`crate::panes::ask_dialog`, in `send/with_notes.rs`). The rounds
//! themselves go as the margin's own do ([`super::go`]); this file only
//! commits the drafts, keeps the margin's Send off meanwhile, and lets both
//! go again. Every call here follows a press that passed the input gate.

use alfonso_core::panes::ask_dialog::notes_with_answer::Picked;
use alfonso_core::panes::document::notes::sending;
use alfonso_core::wire::notes::{Notes, Waiting};

use super::{go, save};
use crate::source::reach::WritePlace;
use crate::state::{App, Which};

/// Turns Send off for the document under `key` until [`let_go`].
pub(crate) fn hold(s: &mut App, key: &str) {
    s.documents.notes.activity.hold(key);
}

/// Ends [`hold`].
pub(crate) fn let_go(s: &mut App, key: &str) {
    s.documents.notes.activity.let_go(key);
}

/// Whether a round of the document under `key` is out now, from here or
/// from the margin.
pub(crate) fn out(s: &App, key: &str) -> bool {
    s.documents.notes.activity.out(key)
}

/// Commits the drafts under `key` as they stand, so nothing written from now
/// on joins their round.
pub(crate) fn freeze(s: &mut App, which: impl Which, key: &str) {
    if let Some(mut notes) = s.drafts.notes(key).cloned() {
        // A round answers one review. Where notes wait on several, each review
        // gets a round of its own, made of the notes picked for it.
        let on = notes.reviews().first().map(|review| (*review).to_owned());
        notes.freeze_round(on.as_deref());
        save(s, which, key, notes);
    }
}

/// Commits exactly the drafts `picked` under `key`. False when one of them
/// is no longer as it was picked.
pub(crate) fn freeze_picked(s: &mut App, which: impl Which, key: &str, picked: &Picked) -> bool {
    let Some(mut notes) = s.drafts.notes(key).cloned() else {
        return false;
    };
    picked.freeze(&mut notes) && save(s, which, key, notes)
}

/// Gives the drafts under `key` back to editing, when no round of them was
/// built.
pub(crate) fn thaw(s: &mut App, which: impl Which, key: &str) {
    if let Some(mut notes) = s.drafts.notes(key).cloned() {
        notes.release_lookup();
        save(s, which, key, notes);
    }
}

/// Where the round of the drafts `notes` under `key` would go now.
pub(crate) fn place(s: &App, key: &str, notes: &Notes) -> WritePlace {
    let newest = s.documents.notes.activity.review(key);
    let on = notes.reviews().first().copied();
    s.data.draft_round_place(notes, on.or(newest))
}

/// Sends the committed round of the document under `key`, which carries
/// `carries`.
pub(crate) fn start(s: &mut App, which: impl Which, key: &str, carries: Waiting) {
    go(s, which, key.to_owned(), None, sending::round(key, carries));
}

/// Gives up the round of `key` if its review is still being looked up:
/// whatever the lookup answers, nothing goes. A round that left can't be
/// called back, and its receipt settles its drafts as always.
pub(crate) fn give_up(s: &mut App, which: impl Which, key: &str) {
    if out(s, key)
        && s.drafts
            .notes(key)
            .is_some_and(|notes| notes.round.is_none())
    {
        s.documents.notes.activity.give_up_lookup(key);
        thaw(s, which, key);
    }
}
