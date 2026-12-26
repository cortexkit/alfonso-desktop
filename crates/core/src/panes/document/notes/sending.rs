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
    /// The newest review found of each document. One without an entry may
    /// have one all the same: another device can open it at any time.
    reviews: HashMap<String, String>,
    /// The lookups on their way, each with the review known when it started.
    looking: HashMap<String, Option<String>>,
    sending: HashSet<String>,
    /// The documents whose notes a question's answer is taking along, from
    /// its press until it ends: their own Send is off meanwhile.
    held: HashSet<String>,
    /// How many lookups for a round that was given up are still out, whose
    /// answers must send nothing.
    given_up: HashMap<String, usize>,
    last: HashMap<String, Last>,
}

/// What opening a document needs to show notes that were already sent.
#[derive(Debug, PartialEq, Eq)]
pub struct Opening<'a> {
    /// The review already found, to read its notes from meanwhile.
    pub read: Option<&'a str>,
    /// Whether to find the document's newest review, which may be another by
    /// now. Not while a lookup is on its way.
    pub find: bool,
}

impl Activity {
    /// Which review to show, if already found.
    pub fn review(&self, key: &str) -> Option<&str> {
        self.reviews.get(key).map(String::as_str)
    }

    /// What the document under `key` needs as it opens.
    pub fn opening(&self, key: &str) -> Opening<'_> {
        Opening {
            read: self.review(key),
            find: !self.looking.contains_key(key),
        }
    }

    /// Records that the reader started looking for the document's review.
    pub fn looking(&mut self, key: &str) {
        let known = self.reviews.get(key).cloned();
        self.looking.insert(key.to_string(), known);
    }

    /// Finishes a lookup. A failed read doesn't establish whether a review
    /// exists, and a round that went out meanwhile knows its review better.
    pub fn found(&mut self, key: &str, found: &Result<Option<String>, String>) {
        let before = self.looking.remove(key);
        let Ok(review) = found else { return };
        let known = self.reviews.get(key);
        let superseded = match &before {
            Some(before) => before.as_ref() != known,
            None => known.is_some() && review.is_none(),
        };
        if superseded {
            return;
        }
        match review {
            Some(review) => self.reviews.insert(key.to_string(), review.clone()),
            None => self.reviews.remove(key),
        };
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
    /// and returns the known review, if a lookup isn't needed. New notes on a
    /// document with none known need one each time: they open a review, and
    /// another device may have opened one since the last lookup.
    /// A kept round doesn't look up a review: the saved request names it
    /// already; nor do replies and marks, which go to the review they're on.
    pub fn begin(&mut self, key: &str, notes: &Notes) -> Option<Option<String>> {
        self.sending.insert(key.to_string());
        match notes.round {
            Some(_) => Some(None),
            None => match notes.frozen_on() {
                Some(review) => Some(Some(review.to_owned())),
                None => self.reviews.get(key).cloned().map(Some),
            },
        }
    }

    /// Records the review used when preparing a round. A round that names
    /// none opens one, or is a kept one, which says nothing of the newest.
    pub fn prepared(&mut self, key: &str, review: Option<String>) {
        if let Some(review) = review {
            self.reviews.insert(key.to_string(), review);
        }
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
            self.reviews.insert(key.to_string(), review.clone());
        }
        if after.gone {
            self.reviews.remove(key);
        }
    }
}

/// What the margin should show after a send finishes.
pub struct AfterSend {
    /// The review to read again after it took the round.
    pub review: Option<String>,
    last: Option<Last>,
    /// The review it went to is there no more.
    gone: bool,
}

/// Takes how a send ended, and leaves drafts and any kept round as they
/// should be. `at` is when the answer came.
pub fn settle_drafts(
    result: Result<Sent, Failed>,
    notes: Option<&mut Notes>,
    at: i64,
) -> AfterSend {
    let review = result.as_ref().ok().map(|sent| sent.review.clone());
    let gone = matches!(&result, Err(Failed::Round(NotSent::NoReview(_))));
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
    AfterSend { review, last, gone }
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

/// What the margin says when nothing could be handed to the paired
/// `computer` the notes go to. A round `kept` from an earlier try may have
/// arrived then, so nothing is said of it.
pub fn unreached(computer: &str, kept: bool) -> String {
    let away = format!("{computer} can\u{2019}t be reached right now.");
    if kept {
        away
    } else {
        format!("{away} Your notes weren\u{2019}t sent.")
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::reviews::{Kind, Subject};

    const DOC: &str = "a document";

    /// Notes with one that a press on Send committed.
    fn pressed() -> Notes {
        let mut notes = Notes::new(Subject::File {
            path: "/Work/plan.md".into(),
            sha256: "a".repeat(64),
            agent: "agent_ivo".into(),
        });
        let id = notes.add(Kind::Comment, None);
        assert!(notes.edit(&id, Some("Read this first.".into()), None));
        notes.freeze_round(None);
        notes
    }

    fn found(activity: &mut Activity, review: Option<&str>) {
        activity.found(DOC, &Ok(review.map(str::to_owned)));
    }

    #[test]
    fn a_documents_review_is_looked_up_at_each_opening_and_before_one_is_opened() {
        let mut activity = Activity::default();
        let find = |activity: &Activity| activity.opening(DOC).find;
        assert!(find(&activity));
        activity.looking(DOC);
        assert!(!find(&activity), "one lookup at a time");
        found(&mut activity, None);
        // Someone may open a review on the phone from now on.
        assert!(find(&activity));
        assert_eq!(activity.begin(DOC, &pressed()), None, "look first");
        activity.empty(DOC);
        activity.looking(DOC);
        found(&mut activity, Some("rv_phone"));
        let read = Some("rv_phone");
        assert_eq!(activity.opening(DOC), Opening { read, find: true });
        let known = Some(Some("rv_phone".to_owned()));
        assert_eq!(activity.begin(DOC, &pressed()), known);
    }

    #[test]
    fn a_lookup_that_started_before_a_round_went_doesnt_undo_what_it_said() {
        let mut activity = Activity::default();
        activity.looking(DOC);
        let sent = AfterSend {
            review: Some("rv_new".into()),
            last: None,
            gone: false,
        };
        activity.settle(DOC, &sent);
        found(&mut activity, None);
        assert_eq!(activity.review(DOC), Some("rv_new"));
        // One that started after it does say what became of the review.
        activity.looking(DOC);
        found(&mut activity, None);
        assert_eq!(activity.review(DOC), None);
    }

    #[test]
    fn a_review_answered_as_gone_is_forgotten() {
        let mut activity = Activity::default();
        found(&mut activity, Some("rv_gone"));
        let mut notes = pressed();
        activity.begin(DOC, &notes);
        notes.round_to_send(Some("rv_gone"), "send_1");
        let answer = NotSent::NoReview("This review is gone.".into());
        let after = settle_drafts(Err(Failed::Round(answer)), Some(&mut notes), 0);
        activity.settle(DOC, &after);
        assert_eq!(activity.review(DOC), None);
        notes.freeze_round(None);
        assert_eq!(activity.begin(DOC, &notes), None, "the next press looks");
    }
}
