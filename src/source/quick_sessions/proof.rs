//! Whether the session a window shows is still the one its row names.
//!
//! A chat is read and written by its harness and session id alone, and two
//! programs on one computer can each hold a session with the same pair. So
//! nothing of a quick session is read or sent unless the row it was opened
//! from is proved: a page of the list, read under the watch the computer
//! holds now, listed that very row for that very chat, and no other row of
//! the computer names the same pair ([`Sessions::proves`]). The computer's
//! link must be ready as well ([`reach_quick_chat`]).
//!
//! Proof can go and come back between two frames, and what was asked for
//! before it went must not count after. So each time it goes, everything
//! read or pressed for under it is spent ([`Chats::withdraw`]), even when it
//! is back by the end of the same pass.
//!
//! The list and its watch must outlive the rail, which lets both go when it
//! is folded or shows Fonsos. So a computer whose session some window shows,
//! or goes back to, is held here too ([`hold`]).
//!
//! [`Chats::withdraw`]: super::chats::Chats::withdraw

use std::collections::BTreeSet;

use alfonso_core::panes::quick_sessions::{OwnerKey, Sessions};
use alfonso_core::wire::quick_chat::QuickChatKey;

use super::chats::{ShownChat, head};
use super::{App, Host, Shown, Which, area};
use crate::source::reach::{QuickReached, reach_quick_chat};

/// The programs that serve a quick session's chat by its harness and
/// session id, and the harnesses each serves. A row naming any other can't
/// be read or written by that pair without guessing which program answers.
const SERVED: [(&str, &str); 5] = [
    ("broca", "broca"),
    ("thalamus-harness", "opencode2"),
    ("thalamus-harness", "claude-code"),
    ("thalamus-harness", "pi"),
    ("thalamus-harness", "antigravity"),
];

/// Whether the list proves `shown`'s row names its chat, whatever the
/// computer's link.
pub(super) fn listed(engine: &Sessions, shown: &ShownChat) -> bool {
    served(&shown.chat) && engine.proves(&shown.row, &shown.chat)
}

fn served(chat: &QuickChatKey) -> bool {
    SERVED.contains(&(chat.runner(), chat.harness()))
}

/// The harness of `chat`, where one of those programs serves it.
pub(super) fn harness(chat: &QuickChatKey) -> Option<&'static str> {
    let named = (chat.runner(), chat.harness());
    SERVED
        .iter()
        .find(|pair| **pair == named)
        .map(|pair| pair.1)
}

/// The program that serves the chats of `harness`.
pub(super) fn runner_of(harness: &str) -> Option<&'static str> {
    SERVED
        .iter()
        .find(|pair| pair.1 == harness)
        .map(|pair| pair.0)
}

/// Whether the row held for `shown` names its chat, wherever the row came
/// from. This proves nothing by itself: nothing is read or sent on it.
pub(super) fn named(engine: &Sessions, shown: &ShownChat) -> bool {
    served(&shown.chat)
        && engine
            .row(&shown.row)
            .is_some_and(|row| QuickChatKey::of_row(row) == shown.chat)
}

/// The link `shown`'s chat may be read and written over now: its computer's
/// own, while the row the window opened is proved. None otherwise.
pub(crate) fn route(s: &App, shown: &ShownChat) -> Option<QuickReached> {
    listed(&s.data.quick_sessions.engine, shown)
        .then(|| reach_quick_chat(s, &shown.chat))
        .flatten()
}

/// Whether `shown`'s row is proved and its computer's link ready.
pub(crate) fn proved(s: &App, shown: &ShownChat) -> bool {
    route(s, shown).is_some()
}

/// The session every window shows, once for each window.
fn shown(s: &App) -> Vec<ShownChat> {
    s.windows
        .iter()
        .filter_map(|window| Shown::peek(&window.quick_visit).as_ref())
        .map(|visit| visit.shown.clone())
        .collect()
}

/// Keeps what the row of window `which`'s visit says of the session, while
/// that row is proved. Returns whether it changed.
pub(super) fn learn(s: &mut App, which: impl Which) -> bool {
    let known = area::visit(s, which)
        .filter(|visit| proved(s, &visit.shown))
        .and_then(|visit| head(s, &visit.shown));
    let Some(known) = known else {
        return false;
    };
    area::change(s, which, |visit| {
        let changed = visit.known.as_ref() != Some(&known);
        if changed {
            visit.known = Some(known);
        }
        changed
    })
}

/// The proofs that stood at the last look, and the chats whose proof went
/// since the last pass took them.
#[derive(Default)]
pub(super) struct Proofs {
    standing: Vec<ShownChat>,
    withdrawn: BTreeSet<QuickChatKey>,
}

impl Proofs {
    /// Starts watching what `shown` lists. The engine is asked between every
    /// two changes the pass gives it, so a proof that goes and comes back
    /// within one pass is still seen to go.
    pub(super) fn watch(&mut self, engine: &Sessions, shown: Vec<ShownChat>) {
        self.look(engine);
        self.standing = shown;
        self.standing.retain(|shown| listed(engine, shown));
    }

    /// Looks again: each proof standing before that no longer does is noted
    /// as gone.
    pub(super) fn look(&mut self, engine: &Sessions) {
        let withdrawn = &mut self.withdrawn;
        self.standing.retain(|shown| {
            let stands = listed(engine, shown);
            if !stands {
                withdrawn.insert(shown.chat.clone());
            }
            stands
        });
    }

    /// The chats whose proof went since this was last asked.
    pub(super) fn take_withdrawn(&mut self) -> BTreeSet<QuickChatKey> {
        std::mem::take(&mut self.withdrawn)
    }
}

/// What the pass watches for the windows as they stand.
pub(super) fn watched(s: &App) -> Vec<ShownChat> {
    let mut watching = shown(s);
    // A delete review must notice when the list stops confirming which
    // chat belongs to the row, even if no window has opened that chat.
    watching.extend(super::deletes::listed_sheets(s).map(|(_, asked)| asked.shown.clone()));
    watching
}

/// The computers of the sessions the windows show now, leaving out the window
/// numbered `closing`.
pub(super) fn in_sight(s: &App, closing: Option<u64>) -> BTreeSet<OwnerKey> {
    s.windows
        .numbered()
        .filter(|(number, _)| closing != Some(*number))
        .filter_map(|(_, window)| Shown::peek(&window.quick_visit).as_ref())
        .map(|visit| visit.shown.row.owner.clone())
        .collect()
}

/// The computers whose list and watch are held for a session some window
/// shows or goes back to, leaving out the window numbered `closing`.
pub(super) fn owners(s: &App, closing: Option<u64>) -> BTreeSet<OwnerKey> {
    s.windows
        .ids()
        .into_iter()
        .filter(|window| closing != Some(s.windows.number(*window)))
        .flat_map(|window| area::visits(s, window))
        .map(|visit| visit.shown.row.owner.clone())
        .collect()
}

impl Host {
    /// Holds the whole list of each of `owners`, sharing the list and watch
    /// the rail holds where it does. A list already held is asked for
    /// nothing more.
    pub(super) fn hold(&mut self, owners: impl Iterator<Item = OwnerKey>) {
        for owner in owners {
            let engine = &mut self.engine;
            self.holds
                .entry(owner)
                .or_insert_with_key(|owner| engine.acquire(owner, None));
        }
    }

    /// Lets go of every computer's list held here that `wanted` doesn't
    /// name.
    pub(super) fn let_go(&mut self, wanted: &BTreeSet<OwnerKey>) {
        let engine = &mut self.engine;
        self.holds.retain(|owner, consumer| {
            let stays = wanted.contains(owner);
            if !stays {
                engine.release(*consumer);
            }
            stays
        });
    }
}
