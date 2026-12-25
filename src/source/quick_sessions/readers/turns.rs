//! When a turn of a quick session has ended, for the panes that read again
//! once one has.
//!
//! A turn has ended when a message the chat holds is marked as its end and
//! was not before. The marks come with the history: on the page the chat is
//! first read from, on the answer that says what changed while it wasn't
//! read, and on older pages. Those say what had ended by then, so they are
//! only noted. What a reply being written says of itself is no mark.

use std::collections::HashSet;

use alfonso_core::wire::transcript::{Transcript, TurnEnd, Update};

/// The longest two parts of one answer lie apart, in milliseconds. They are
/// sent together and taken in one poll or the next.
const ONE_ANSWER: i64 = 1_000;

/// Which messages of a chat are known to end their turn.
#[derive(Default)]
pub(crate) struct Turns {
    /// The claim the chat is read under. Another one means it wasn't read
    /// for a while.
    claim: Option<u64>,
    /// When the first facts of the session came under it, which every answer
    /// opens with: whether it is in a turn, its last run and the like.
    facts_at: Option<i64>,
    /// The first history under it is in.
    answered: bool,
    /// The messages known to end their turn, once that history is.
    ended: Option<HashSet<String>>,
    /// The first message held at the last look. One before it since then came
    /// with an older page.
    first: Option<String>,
    /// The transcript's revision at the last look.
    looked: Option<u64>,
}

/// What an update of the chat's follow says.
enum Says {
    Facts,
    /// Part of what the history is, or with `true` the last part of it.
    History(bool),
    Other,
}

fn says(update: &Update) -> Says {
    match update {
        Update::Run(_)
        | Update::Sender(_)
        | Update::Activity(_)
        | Update::Model(_)
        | Update::Intake
        | Update::HostUnknown(_)
        | Update::Queued(_)
        | Update::Running(_)
        | Update::Fallback(_) => Says::Facts,
        Update::Held(_) | Update::ClaimHistory(_) => Says::History(true),
        Update::Page(_)
        | Update::Turns(_)
        | Update::Rewritten(_)
        | Update::Replaced(..)
        | Update::LiveIds(_) => Says::History(false),
        _ => Says::Other,
    }
}

impl Turns {
    /// The follow under `claim` received `update` at `received`, which
    /// `held`, the transcript, doesn't hold yet.
    pub(crate) fn arriving(
        &mut self,
        claim: u64,
        update: &Update,
        received: i64,
        held: Option<&Transcript>,
    ) {
        if self.claim != Some(claim) {
            *self = Self {
                claim: Some(claim),
                ..Self::default()
            };
        }
        match says(update) {
            Says::Facts => {
                self.facts_at.get_or_insert(received);
            }
            Says::History(last) => {
                // A chat in which nothing changed is answered with facts
                // alone. What it held then stands, and history that comes
                // later is news.
                if !self.answered
                    && self.facts_at.is_some_and(|at| received - at > ONE_ANSWER)
                    && let Some(held) = held.filter(|held| !held.messages.is_empty())
                {
                    self.note(held);
                }
                self.answered |= last;
            }
            Says::Other => {}
        }
    }

    /// Whether a turn ended since this was last asked, by the marks
    /// `transcript` holds now, read under `claim`.
    pub(super) fn ended_since(&mut self, claim: u64, transcript: &Transcript) -> bool {
        if self.claim != Some(claim) {
            return false;
        }
        if self.ended.is_none() {
            // Messages can wait for records of their own before the
            // transcript holds them, and their marks with them.
            if self.answered && transcript.caught_up() {
                self.note(transcript);
            }
            return false;
        }
        if self.looked == Some(transcript.revision()) {
            return false;
        }
        self.note(transcript)
    }

    /// Notes every mark `transcript` holds. Returns whether one of them is
    /// new, on a message that didn't come with an older page.
    fn note(&mut self, transcript: &Transcript) -> bool {
        let messages = &transcript.messages;
        let older = self
            .first
            .as_ref()
            .and_then(|first| messages.iter().position(|row| row.message_id == *first))
            .unwrap_or(0);
        let known = self.ended.get_or_insert_default();
        let mut news = false;
        for (at, row) in messages.iter().enumerate() {
            let id = &row.message_id;
            if transcript.turn_end(id) == TurnEnd::Ended && !known.contains(id) {
                known.insert(id.clone());
                news |= at >= older;
            }
        }
        self.first = messages.first().map(|row| row.message_id.clone());
        self.looked = Some(transcript.revision());
        news
    }
}
