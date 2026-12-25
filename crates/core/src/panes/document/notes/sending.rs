//! The document margin's send control and the round it keeps for another press.

use std::collections::{HashMap, HashSet};

use crate::clock::Zone;
use crate::gate::Operation;
use crate::panes::review_send::{self, FIX_ITEM, UNKNOWN};
use crate::wire::notes::{Last, Notes, Waiting};
use crate::wire::reviews::{NotSent, Sent};

use super::super::{NO_NOTES, send_notes};

pub use crate::panes::review_send::Tone;

/// A document's newest review and last round, including reads and sends
/// still waiting for an answer. The drafts themselves have their own file.
#[derive(Default)]
pub struct Activity {
    reviews: HashMap<String, Option<String>>,
    looking: HashSet<String>,
    sending: HashSet<String>,
    /// The documents whose notes a question's answer is taking along, from
    /// its press until it ends: their own Send is off meanwhile.
    held: HashSet<String>,
    /// How many lookups for a round that was given up are still out, whose
    /// answers must send nothing.
    given_up: HashMap<String, usize>,
    last: HashMap<String, Last>,
}

/// What the reader needs to do to show notes that were already sent.
pub enum Lookup<'a> {
    /// Find the newest review for this document.
    Find,
    /// Read the notes from the review already found.
    Read(&'a str),
    /// Nothing to read: no review exists, or a lookup is already on its way.
    Wait,
}

impl Activity {
    /// Which review to show, if already found.
    pub fn review(&self, key: &str) -> Option<&str> {
        self.reviews.get(key)?.as_deref()
    }

    /// Whether to find or read the document's newest review.
    pub fn lookup(&self, key: &str) -> Lookup<'_> {
        match self.reviews.get(key) {
            Some(Some(review)) => Lookup::Read(review),
            Some(None) => Lookup::Wait,
            None if self.looking.contains(key) => Lookup::Wait,
            None => Lookup::Find,
        }
    }

    /// Records that the reader started looking for the document's review.
    pub fn looking(&mut self, key: &str) {
        self.looking.insert(key.to_string());
    }

    /// Finishes a lookup. A failed read doesn't establish whether a review exists.
    pub fn found(&mut self, key: &str, found: &Result<Option<String>, String>) {
        self.looking.remove(key);
        if let Ok(review) = found {
            self.reviews.insert(key.to_string(), review.clone());
        }
    }

    /// Whether the document's notes are on their way, or wait for their turn
    /// before a question's answer.
    pub fn sending(&self, key: &str) -> bool {
        self.sending.contains(key) || self.held.contains(key)
    }

    /// Whether a round of the document, or the lookup before it, is out now.
    pub fn out(&self, key: &str) -> bool {
        self.sending.contains(key)
    }

    /// Turns the document's own Send off while a question's answer takes its
    /// notes along.
    pub fn hold(&mut self, key: &str) {
        self.held.insert(key.to_string());
    }

    /// Ends [`Activity::hold`].
    pub fn let_go(&mut self, key: &str) {
        self.held.remove(key);
    }

    /// Gives up the round of `key` while its review is still being looked
    /// up. The lookup can't be called back, so its answer is told apart
    /// ([`Activity::was_given_up`]).
    pub fn give_up_lookup(&mut self, key: &str) {
        if self.sending.remove(key) {
            *self.given_up.entry(key.to_string()).or_default() += 1;
        }
    }

    /// Whether the answer of a lookup for a round of `key`, just come, is
    /// for one that was given up. Counts it as come.
    pub fn was_given_up(&mut self, key: &str) -> bool {
        let Some(out) = self.given_up.get_mut(key) else {
            return false;
        };
        *out -= 1;
        if *out == 0 {
            self.given_up.remove(key);
        }
        true
    }

    /// How the last round went. Keep saying so even after the last draft is
    /// gone, when the drafts file no longer holds the document's notes.
    pub fn last<'a>(&'a self, key: &str, notes: Option<&'a Notes>) -> Option<&'a Last> {
        match notes {
            Some(notes) => notes.last.as_ref(),
            None => self.last.get(key),
        }
    }

    /// Starts a round of what a press committed ([`Notes::freeze_round`])
    /// and returns the known review, if a lookup isn't needed.
    /// A kept round doesn't look up a review: the saved request names it
    /// already; nor do replies and marks, which go to the review they're on.
    pub fn begin(&mut self, key: &str, notes: &Notes) -> Option<Option<String>> {
        self.sending.insert(key.to_string());
        match notes.round {
            Some(_) => Some(None),
            None => match notes.frozen_on() {
                Some(review) => Some(Some(review.to_owned())),
                None => self.reviews.get(key).cloned(),
            },
        }
    }

    /// Records the review used when preparing a round.
    pub fn prepared(&mut self, key: &str, review: Option<String>) {
        self.reviews.insert(key.to_string(), review);
    }

    /// Stops a send that had no drafts left to put in a round.
    pub fn empty(&mut self, key: &str) {
        self.sending.remove(key);
    }

    /// Updates the margin once the drafts have taken the send's result.
    pub fn settle(&mut self, key: &str, after: &AfterSend) {
        self.sending.remove(key);
        if let Some(last) = &after.last {
            self.last.insert(key.to_string(), last.clone());
        }
        if let Some(review) = &after.review {
            self.reviews.insert(key.to_string(), Some(review.clone()));
        }
    }
}

/// What the margin should show after a send finishes.
pub struct AfterSend {
    /// The review to read again after it took the round.
    pub review: Option<String>,
    last: Option<Last>,
}

/// Takes how a send ended, and leaves drafts and any kept round as they
/// should be. `at` is when the answer came.
pub fn settle_drafts(
    result: Result<Sent, Failed>,
    notes: Option<&mut Notes>,
    at: i64,
) -> AfterSend {
    let review = result.as_ref().ok().map(|sent| sent.review.clone());
    let last = notes.and_then(|notes| {
        match result {
            Ok(sent) => notes.sent(Ok(sent), at),
            Err(Failed::Round(not_sent)) => notes.sent(Err(not_sent), at),
            // No round was built, so the drafts stand as they were.
            Err(Failed::Unsent(reason)) => {
                notes.release_lookup();
                notes.last = Some(Last::Refused(reason));
            }
        }
        notes.last.clone()
    });
    AfterSend { review, last }
}

/// How a send ended when it wasn't taken.
pub enum Failed {
    /// It stopped before a round could be built, with a reason for the person.
    Unsent(String),
    /// A round was built, but was refused or never answered.
    Round(NotSent),
}

/// What the margin says when it couldn't send because the app isn't connected.
pub const NO_LINK: &str = crate::wire::reconnect::THERE_IS_NO_LINK;

/// Why the notes couldn't be sent when the reader couldn't find their review.
pub fn lookup_failure(reason: &str) -> Failed {
    Failed::Unsent(format!(
        "The notes weren\u{2019}t sent: {} couldn\u{2019}t say whether this \
         document has a review yet ({reason}).",
        crate::module_names::PREFRONTAL,
    ))
}

/// The operation one Send press can authorize, including a retry of a kept
/// round: the round of document `key`, with what it carries when sent from
/// review `on`.
pub fn operation(
    key: &str,
    notes: Option<&Notes>,
    on: Option<&str>,
    sending: bool,
) -> Option<Operation> {
    if sending {
        return None;
    }
    let carries = notes.map_or(Waiting::default(), |notes| match &notes.round {
        Some(round) => Waiting {
            notes: round.carries.len(),
            replies: round.replies.len(),
            marks: round.marks.len(),
            empty: 0,
        },
        None => Waiting {
            notes: notes.sendable().len(),
            empty: 0,
            ..notes.waiting_on(on)
        },
    });
    (carries != Waiting::default()).then(|| round(key, carries))
}

/// The operation of one round of document `key` that carries `carries`.
pub fn round(key: &str, carries: Waiting) -> Operation {
    Operation {
        kind: "review.round",
        target: key.to_string(),
        choice: review_send::counts(carries),
    }
}

/// The Send control and the two lines beside it.
pub struct Footer {
    /// What waits to be sent, or the notice before there are any notes.
    pub count: String,
    /// How the last round went, if one was sent.
    pub line: String,
    /// The kind of result the line describes, for its colour.
    pub tone: Tone,
    /// Whether the Send control is available.
    pub enabled: bool,
    /// The words on the Send control.
    pub label: String,
}

/// The footer for the notes margin that shows review `on`, including a kept
/// send or refusal. What waits on another review of the document goes from
/// that review's own view, so it isn't counted here.
pub fn footer(
    notes: Option<&Notes>,
    on: Option<&str>,
    no_cards: bool,
    sending: bool,
    last: Option<&Last>,
    addressee: &str,
    zone: Zone,
) -> Footer {
    let waiting = notes.map(|notes| notes.waiting_on(on)).unwrap_or_default();
    let count = if waiting == Waiting::default() {
        if no_cards {
            NO_NOTES.to_string()
        } else {
            String::new()
        }
    } else if waiting.empty > 0 {
        format!(
            "{} \u{b7} {} still empty",
            review_send::waiting(waiting),
            waiting.empty
        )
    } else {
        review_send::waiting(waiting)
    };
    let (line, tone) = match last {
        Some(Last::Sent { at, .. }) => (review_send::sent_line(addressee, *at, zone), Tone::Plain),
        Some(Last::Refused(reason)) => (reason.clone(), Tone::Refused),
        Some(Last::RefusedItem(_)) => (FIX_ITEM.to_string(), Tone::Refused),
        Some(Last::Unknown(_)) => (UNKNOWN.to_string(), Tone::Unknown),
        None => (String::new(), Tone::Plain),
    };
    let enabled = !sending && notes.is_some_and(|notes| notes.has_sendable(on));
    let label = if sending {
        review_send::SENDING.into()
    } else {
        send_notes(addressee)
    };
    Footer {
        count,
        line,
        tone,
        enabled,
        label,
    }
}
