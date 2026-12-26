//! The person's drafts on one document, and the round that sends them.
//!
//! The person writes notes one by one, replies in the threads of notes
//! already sent, and marks sent notes done, won't fix or open again. All of
//! it stays a draft, which the person can edit, remove or take back, until
//! they send it together as one round ([`reviews`]), which wakes the
//! agent once. A document can have several reviews, and the person's replies
//! and marks can wait on more than one of them. A round carries the new notes
//! with those on the review the person sends from; the others go on waiting.
//! A round is sent as one request, built once: to the review
//! its replies and marks are on, else to the document's newest review when
//! it has one, else opening a review. While Prefrontal's answer is unknown
//! the same request is sent again, so Prefrontal takes the round once and
//! the agent hears of it once. Once Prefrontal refuses it, the drafts go
//! back to being edited, and a later round is a new request with a new send
//! id, since Prefrontal keeps its refusal as the answer to the old one.
//!
//! A document's drafts and the round on its way are plain data, saved with
//! the person's other drafts so a restart keeps both.
//!
//! [`reviews`]: super::reviews

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Op;
use super::reviews::{
    Draft, Kind, Mark, MarkState, NotSent, Passage, ReplyDraft, Sent, Subject, round_request,
};
use crate::anchor;

fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// A round on its way: the request every attempt sends, and which drafts it
/// carries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    /// It opens a review (`review.create`), rather than adding a round to
    /// one (`review.round`).
    pub opens: bool,
    /// The request, kept exactly as it first went out.
    pub params: Value,
    /// The new notes it sends, by client id.
    pub carries: Vec<String>,
    /// The replies it sends, by id, in the order sent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<String>,
    /// The notes whose marks it sends, in the order sent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<String>,
}

impl Round {
    /// The daemon operation used to send these notes.
    pub fn op(&self) -> Op {
        if self.opens {
            Op::CoreReviewCreate
        } else {
            Op::CoreReviewRound
        }
    }

    /// The review it goes to, which its replies and marks are on; none when
    /// it opens one.
    pub fn review(&self) -> Option<&str> {
        self.params["review"].as_str()
    }
}

/// How the last round ended, for the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Last {
    /// Sent: how many of each kind of draft, and the review they're in.
    Sent {
        /// How many new notes the round carried.
        notes: usize,
        /// The review that took the round.
        review: String,
        /// How many replies it carried.
        #[serde(default, skip_serializing_if = "is_zero")]
        replies: usize,
        /// How many marks it carried.
        #[serde(default, skip_serializing_if = "is_zero")]
        marks: usize,
        /// When Prefrontal's answer came, in milliseconds since the epoch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<i64>,
    },
    /// Prefrontal turned it down; the drafts are kept.
    Refused(String),
    /// Prefrontal turned it down because of this draft; nothing was saved
    /// and every draft is kept.
    RefusedItem(Item),
    /// No answer came. Sending again sends the same round.
    Unknown(String),
}

/// The draft a refused round was refused for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    /// The mark on this note.
    Mark(String),
    /// The reply with this id, whose note no longer exists.
    Removed(String),
}

/// How many of each kind of draft wait to be sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    /// New notes, including those that say nothing yet.
    pub notes: usize,
    pub replies: usize,
    pub marks: usize,
    /// New notes that say nothing yet, which a send leaves behind.
    pub empty: usize,
}

/// The person's drafts on one document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    /// The document and version these drafts are about.
    pub subject: Subject,
    /// New notes, in the order written.
    pub drafts: Vec<Draft>,
    /// The next draft's number, so client ids are never reused.
    next: u64,
    /// Replies in sent notes' threads, in the order written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<ReplyDraft>,
    /// States given to sent notes, at most one per note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    /// The review the person last wrote a reply or a mark on. Each reply and
    /// mark names its own; an earlier version of the app reads only this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// The round on its way, or waiting to be sent again.
    pub round: Option<Round>,
    /// The last result to show beside Send.
    pub last: Option<Last>,
    /// The review of the draft the last round was refused for
    /// ([`Last::RefusedItem`]). A file of an earlier version names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refused_on: Option<String>,
    // A press has picked these drafts, but the lookup hasn't said where to send them.
    // Only a complete request can be kept for a retry after restart.
    #[serde(skip)]
    frozen: Option<Frozen>,
}

#[derive(Clone, Debug, PartialEq)]
struct Frozen {
    subject: Subject,
    drafts: Vec<Draft>,
    replies: Vec<ReplyDraft>,
    marks: Vec<Mark>,
}

impl Frozen {
    /// The review its replies and marks are on; none without any.
    fn review(&self) -> Option<&str> {
        let reply = self.replies.first().map(|reply| reply.review.as_str());
        reply.or_else(|| self.marks.first().map(|mark| mark.review.as_str()))
    }
}

impl Notes {
    /// Starts with no drafts on this document.
    pub fn new(subject: Subject) -> Self {
        Self {
            subject,
            drafts: Vec::new(),
            next: 1,
            replies: Vec::new(),
            marks: Vec::new(),
            review: None,
            round: None,
            last: None,
            refused_on: None,
            frozen: None,
        }
    }

    /// Whether nothing is left to keep: no draft of any kind and no round.
    pub fn is_empty(&self) -> bool {
        self.drafts.is_empty()
            && self.replies.is_empty()
            && self.marks.is_empty()
            && self.round.is_none()
    }

    /// Moves a draft's passage to the version being read when its new place
    /// is certain. A kept round belongs to its original version and cannot
    /// change. Reports whether the drafts file needs to keep the new version.
    pub fn rebase(&mut self, subject: &Subject, source: &str) -> bool {
        if self.subject == *subject || self.round.is_some() || self.frozen.is_some() {
            return false;
        }
        for draft in &mut self.drafts {
            let Some(passage) = &draft.passage else {
                continue;
            };
            if let anchor::Found::At { range, .. } = anchor::locate(passage, source)
                && let Ok(moved) = anchor::make(source, range)
            {
                draft.passage = Some(moved);
            }
        }
        self.subject = subject.clone();
        true
    }

    /// Adds a draft and returns its client id. A suggested change starts by
    /// replacing the passage with itself, for the person to edit.
    pub fn add(&mut self, kind: Kind, passage: Option<Passage>) -> String {
        let client_id = format!("d{}", self.next);
        self.next += 1;
        let replacement = (kind == Kind::Change).then(|| {
            passage
                .as_ref()
                .map(|p| p.exact.clone())
                .unwrap_or_default()
        });
        self.drafts.push(Draft {
            client_id: client_id.clone(),
            kind,
            passage,
            text: String::new(),
            replacement,
        });
        client_id
    }

    /// Whether a press has committed `client_id` to a round, even if its
    /// destination is still being looked up.
    pub fn in_flight(&self, client_id: &str) -> bool {
        self.round
            .as_ref()
            .is_some_and(|round| round.carries.iter().any(|id| id == client_id))
            || self.frozen.as_ref().is_some_and(|frozen| {
                frozen
                    .drafts
                    .iter()
                    .any(|draft| draft.client_id == client_id)
            })
    }

    /// Whether a press has committed reply `id` to a round.
    pub fn reply_in_flight(&self, id: &str) -> bool {
        self.round
            .as_ref()
            .is_some_and(|round| round.replies.iter().any(|held| held == id))
            || self
                .frozen
                .as_ref()
                .is_some_and(|frozen| frozen.replies.iter().any(|reply| reply.id == id))
    }

    /// Whether a press has committed the mark on note `note` of review
    /// `review` to a round. A review numbers its own notes, so the note alone
    /// doesn't say which one it is.
    pub fn mark_in_flight(&self, review: &str, note: &str) -> bool {
        self.round.as_ref().is_some_and(|round| {
            round.review() == Some(review) && round.marks.iter().any(|held| held == note)
        }) || self
            .frozen
            .as_ref()
            .is_some_and(|frozen| frozen.marks.iter().any(|mark| mark.is_on(review, note)))
    }

    /// Changes a draft's text, or a change's replacement. A draft in the
    /// round on its way can't change, since a retry must send it as it was.
    pub fn edit(
        &mut self,
        client_id: &str,
        text: Option<String>,
        replacement: Option<String>,
    ) -> bool {
        if self.in_flight(client_id) {
            return false;
        }
        let Some(draft) = self.drafts.iter_mut().find(|d| d.client_id == client_id) else {
            return false;
        };
        if let Some(text) = text {
            draft.text = text;
        }
        if let Some(replacement) = replacement.filter(|_| draft.kind == Kind::Change) {
            draft.replacement = Some(replacement);
        }
        true
    }

    /// Removes a draft, unless it is in the round on its way.
    pub fn remove(&mut self, client_id: &str) -> bool {
        if self.in_flight(client_id) {
            return false;
        }
        let before = self.drafts.len();
        self.drafts.retain(|d| d.client_id != client_id);
        self.drafts.len() < before
    }

    /// Has each reply and mark of a file an earlier version wrote name the
    /// one review that version kept for all of them.
    pub fn name_reviews(&mut self) {
        let Some(review) = &self.review else { return };
        let replies = self.replies.iter_mut().map(|reply| &mut reply.review);
        let marks = self.marks.iter_mut().map(|mark| &mut mark.review);
        for held in replies.chain(marks).filter(|held| held.is_empty()) {
            held.clone_from(review);
        }
    }

    /// The reviews that replies and marks wait on, each once, in the order
    /// written.
    pub fn reviews(&self) -> Vec<&str> {
        let replies = self.replies.iter().map(|reply| reply.review.as_str());
        let marks = self.marks.iter().map(|mark| mark.review.as_str());
        let mut reviews = Vec::new();
        for review in replies.chain(marks) {
            if !reviews.contains(&review) {
                reviews.push(review);
            }
        }
        reviews
    }

    /// Whether a reply or a mark waits on review `on`.
    pub fn answers(&self, on: &str) -> bool {
        self.reviews().contains(&on)
    }

    /// Forgets that the last round was refused for `item`, once the person
    /// has removed it or taken it back.
    fn forget_refusal(&mut self, item: &Item) {
        if self.last.as_ref() == Some(&Last::RefusedItem(item.clone())) {
            self.last = None;
        }
    }

    /// Adds a reply to sent note `note` of review `review`, written at `at`,
    /// and returns its id. None when it says nothing.
    pub fn reply(&mut self, review: &str, note: &str, text: &str, at: i64) -> Option<String> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        self.review = Some(review.to_string());
        let id = format!("r{}", self.next);
        self.next += 1;
        self.replies.push(ReplyDraft {
            id: id.clone(),
            review: review.to_string(),
            note: note.to_string(),
            text: text.to_string(),
            at,
        });
        Some(id)
    }

    /// Changes a waiting reply's words. A reply in the round on its way
    /// can't change, and a reply can't be emptied: Delete removes it.
    pub fn edit_reply(&mut self, id: &str, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() || self.reply_in_flight(id) {
            return false;
        }
        let Some(reply) = self.replies.iter_mut().find(|reply| reply.id == id) else {
            return false;
        };
        reply.text = text.to_string();
        true
    }

    /// Puts what a reply field holds into the thread of note `note` of review
    /// `review`: in place of the waiting reply `editing` names, or at its end.
    /// A reply that went, or is on its way, since the field opened on it
    /// can't change any more, so the words become one of their own. False
    /// only when there are none.
    pub fn put_reply(
        &mut self,
        editing: Option<&str>,
        (review, note): (&str, &str),
        text: &str,
        at: i64,
    ) -> bool {
        editing.is_some_and(|id| self.edit_reply(id, text))
            || self.reply(review, note, text, at).is_some()
    }

    /// Removes a waiting reply, unless it is in the round on its way.
    pub fn remove_reply(&mut self, id: &str) -> bool {
        if self.reply_in_flight(id) {
            return false;
        }
        let before = self.replies.len();
        self.replies.retain(|reply| reply.id != id);
        self.forget_refusal(&Item::Removed(id.to_string()));
        self.replies.len() < before
    }

    /// Gives sent note `note` of review `review` a state to send, in place
    /// of any it had waiting. False while its mark is on its way.
    pub fn mark(
        &mut self,
        review: &str,
        note: &str,
        state: MarkState,
        reason: Option<String>,
    ) -> bool {
        if self.mark_in_flight(review, note) {
            return false;
        }
        self.review = Some(review.to_string());
        let mark = Mark {
            review: review.to_string(),
            note: note.to_string(),
            state,
            reason,
        };
        match self.marks.iter_mut().find(|held| held.is_on(review, note)) {
            Some(held) => *held = mark,
            None => self.marks.push(mark),
        }
        self.forget_mark_refusal(review, note);
        true
    }

    /// Takes back the state waiting on note `note` of review `review`, with
    /// its reason, unless it is on its way.
    pub fn unmark(&mut self, review: &str, note: &str) -> bool {
        if self.mark_in_flight(review, note) {
            return false;
        }
        let before = self.marks.len();
        self.marks.retain(|mark| !mark.is_on(review, note));
        self.forget_mark_refusal(review, note);
        self.marks.len() < before
    }

    fn forget_mark_refusal(&mut self, review: &str, note: &str) {
        let refused = Item::Mark(note.to_string());
        if self.refused(review) == Some(&refused) {
            self.last = None;
        }
    }

    /// The draft on review `review` that the last round was refused for, if
    /// it was refused for one.
    pub fn refused(&self, review: &str) -> Option<&Item> {
        match &self.last {
            Some(Last::RefusedItem(item)) => {
                let here = self.refused_on.as_deref().is_none_or(|on| on == review);
                here.then_some(item)
            }
            _ => None,
        }
    }

    /// The state waiting on note `note` of review `review`, if any.
    pub fn mark_on(&self, review: &str, note: &str) -> Option<&Mark> {
        self.marks.iter().find(|mark| mark.is_on(review, note))
    }

    /// The replies waiting in the thread of note `note` of review `review`,
    /// in the order written.
    pub fn replies_on<'a>(
        &'a self,
        review: &'a str,
        note: &'a str,
    ) -> impl Iterator<Item = &'a ReplyDraft> {
        let here = move |reply: &&ReplyDraft| reply.review == review && reply.note == note;
        self.replies.iter().filter(here)
    }

    /// Whether a draft says something: a comment or question needs words, and
    /// a change needs a replacement that differs from its passage.
    pub fn ready(draft: &Draft) -> bool {
        match draft.kind {
            Kind::Change => draft.replacement.as_deref().is_some_and(|replacement| {
                draft
                    .passage
                    .as_ref()
                    .is_none_or(|p| p.exact != replacement)
            }),
            _ => !draft.text.trim().is_empty(),
        }
    }

    /// The new notes the next round would send.
    pub fn sendable(&self) -> Vec<&Draft> {
        self.drafts.iter().filter(|d| Self::ready(d)).collect()
    }

    /// How many drafts of each kind wait on this computer, on any review.
    pub fn waiting(&self) -> Waiting {
        Waiting {
            notes: self.drafts.len(),
            replies: self.replies.len(),
            marks: self.marks.len(),
            empty: self.drafts.len() - self.sendable().len(),
        }
    }

    /// How many drafts of each kind wait where the person sends from review
    /// `on`: the new notes, and the replies and marks on that review.
    pub fn waiting_on(&self, on: Option<&str>) -> Waiting {
        let here = |review: &str| on == Some(review);
        Waiting {
            replies: self.replies.iter().filter(|r| here(&r.review)).count(),
            marks: self.marks.iter().filter(|mark| here(&mark.review)).count(),
            ..self.waiting()
        }
    }

    /// The review a send from review `on` joins, given the document's
    /// `newest`: that one when a reply or a mark on it goes too.
    pub fn joins<'a>(&self, on: Option<&'a str>, newest: Option<&'a str>) -> Option<&'a str> {
        on.filter(|on| self.answers(on)).or(newest)
    }

    /// Whether a send from review `on` has something to carry: the round
    /// kept for another try, a new note that says something, or a reply or a
    /// mark on that review.
    pub fn has_sendable(&self, on: Option<&str>) -> bool {
        self.round.is_some() || !self.sendable().is_empty() || on.is_some_and(|on| self.answers(on))
    }

    fn snapshot(&self, on: Option<&str>) -> Frozen {
        let here = |review: &str| on == Some(review);
        let replies = self.replies.iter().filter(|reply| here(&reply.review));
        let marks = self.marks.iter().filter(|mark| here(&mark.review));
        Frozen {
            subject: self.subject.clone(),
            drafts: self.sendable().into_iter().cloned().collect(),
            replies: replies.cloned().collect(),
            marks: marks.cloned().collect(),
        }
    }

    /// Keeps exactly the subject and drafts the person agreed to send from
    /// review `on`. A retry already has the whole request, so it needs no
    /// snapshot.
    pub fn freeze_round(&mut self, on: Option<&str>) {
        if self.round.is_none() && self.frozen.is_none() {
            self.frozen = Some(self.snapshot(on));
        }
    }

    /// The review that the drafts a press committed have to go to, because
    /// replies or marks on it are among them.
    pub fn frozen_on(&self) -> Option<&str> {
        self.frozen.as_ref()?.review()
    }

    /// Unlocks drafts when the round stops before it can be built.
    pub fn release_lookup(&mut self) {
        self.frozen = None;
    }

    /// The round to send: the one on its way, when there is one, so a retry
    /// sends the same request; else a new round of what the press committed
    /// ([`Self::freeze_round`]), or, without one, of every draft that says
    /// something and what waits on `review`. Replies and marks go to the
    /// review they are on, and new notes with them; new notes alone go to
    /// `review`, the document's newest, when it has one. `send_id` names a
    /// new round and is used only then. None when nothing is ready.
    pub fn round_to_send(&mut self, review: Option<&str>, send_id: &str) -> Option<Round> {
        if let Some(round) = &self.round {
            return Some(round.clone());
        }
        let frozen = self.frozen.take().unwrap_or_else(|| self.snapshot(review));
        // Replies and marks can only join the review they were written on.
        let thread = frozen.review().map(str::to_string);
        let nothing = frozen.drafts.is_empty() && thread.is_none();
        let review = thread.or_else(|| review.map(str::to_string));
        let Frozen {
            subject,
            drafts,
            replies,
            marks,
        } = frozen;
        if nothing {
            return None;
        }
        let (op, params) = round_request(
            &subject,
            review.as_deref(),
            &drafts,
            &replies,
            &marks,
            send_id,
        );
        let round = Round {
            opens: op == Op::CoreReviewCreate,
            params,
            carries: drafts.into_iter().map(|d| d.client_id).collect(),
            replies: replies.into_iter().map(|reply| reply.id).collect(),
            marks: marks.into_iter().map(|mark| mark.note).collect(),
        };
        self.round = Some(round.clone());
        Some(round)
    }

    /// Takes back a round that was built and never left this computer, so
    /// that its drafts can be changed again. Never one kept from an earlier
    /// try, which may have arrived.
    pub fn take_back_round(&mut self) {
        self.round = None;
    }

    /// Whether the round kept here was refused because the Fonso moved, or
    /// was moving: it goes to the computer the Fonso lives on. Any other
    /// answer that refuses it gives the drafts back. A round kept from a lost
    /// answer reads the same after a try that couldn't leave this computer,
    /// and may go there as well: the Fonso's reviews are where it lives.
    pub fn refused_for_a_move(&self) -> bool {
        self.round.is_some() && matches!(self.last, Some(Last::Refused(_)))
    }

    /// Takes how the round on its way ended; `at` is when the answer came.
    pub fn sent(&mut self, result: Result<Sent, NotSent>, at: i64) {
        let Some(round) = self.round.take() else {
            return;
        };
        self.last = Some(match result {
            Ok(sent) => {
                self.drafts
                    .retain(|d| !round.carries.contains(&d.client_id));
                self.replies
                    .retain(|reply| !round.replies.contains(&reply.id));
                let on = round.review().unwrap_or_default();
                self.marks
                    .retain(|mark| mark.review != on || !round.marks.contains(&mark.note));
                Last::Sent {
                    notes: round.carries.len(),
                    review: sent.review,
                    replies: round.replies.len(),
                    marks: round.marks.len(),
                    at: Some(at),
                }
            }
            Err(NotSent::Refused(reason) | NotSent::NotNow(reason) | NotSent::NoReview(reason)) => {
                Last::Refused(reason)
            }
            Err(NotSent::Moved(reason) | NotSent::MoveRefusal(_, reason)) => {
                self.round = Some(round);
                Last::Refused(reason)
            }
            // A mark, or a reply on a note that is gone, is shown under the
            // draft itself; any other item refusal reads as any refusal.
            Err(NotSent::RefusedItem {
                part,
                index,
                code,
                reason,
            }) => {
                self.refused_on = round.review().map(str::to_string);
                match (part.as_str(), code.as_str()) {
                    ("states", _) => round.marks.get(index).cloned().map(Item::Mark),
                    ("replies", "note_not_found") => {
                        round.replies.get(index).cloned().map(Item::Removed)
                    }
                    _ => None,
                }
                .map_or(Last::Refused(reason), Last::RefusedItem)
            }
            Err(NotSent::Unknown(reason)) => {
                // Kept, so the next send repeats it.
                self.round = Some(round);
                Last::Unknown(reason)
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Subject {
        Subject::File {
            path: "/p/plan.md".into(),
            sha256: "a".repeat(64),
            agent: "agent_1".into(),
        }
    }

    fn passage(exact: &str) -> Option<Passage> {
        Some(Passage {
            exact: exact.into(),
            start_line: 1,
            end_line: 1,
            ..Passage::default()
        })
    }

    #[test]
    fn only_drafts_that_say_something_are_sent() {
        let mut notes = Notes::new(file());
        let question = notes.add(Kind::Question, passage("three phases"));
        let change = notes.add(Kind::Change, passage("teh"));
        assert!(
            notes.sendable().is_empty(),
            "an empty question and an unchanged change say nothing"
        );
        notes.edit(&question, Some("Why three?".into()), None);
        notes.edit(&change, None, Some("the".into()));
        let ids: Vec<&str> = notes
            .sendable()
            .iter()
            .map(|d| d.client_id.as_str())
            .collect();
        assert_eq!(ids, [question.as_str(), change.as_str()]);
    }

    #[test]
    fn a_frozen_lookup_locks_only_ready_drafts_without_persisting_the_lock() {
        let mut notes = Notes::new(file());
        let ready = notes.add(Kind::Comment, None);
        let empty = notes.add(Kind::Comment, None);
        assert!(notes.edit(&ready, Some("Ready".into()), None));
        let before = serde_json::to_value(&notes).unwrap();
        notes.freeze_round(None);
        assert_eq!(serde_json::to_value(&notes).unwrap(), before);
        assert!(!notes.remove(&ready));
        assert!(!notes.edit(&ready, Some("Changed".into()), None));
        assert!(notes.edit(&empty, Some("Next time".into()), None));
        let round = notes.round_to_send(Some("rv_1"), "send-1").unwrap();
        assert_eq!(round.carries, [ready]);
        assert_eq!(round.params["notes"][0]["text"], "Ready");
        assert!(!notes.in_flight(&empty));
    }

    fn taken(review: &str, notes: &[(&str, &str)], replayed: bool) -> Sent {
        Sent {
            review: review.into(),
            notes: notes
                .iter()
                .map(|(draft, note)| (draft.to_string(), note.to_string()))
                .collect(),
            replies: Vec::new(),
            states: Vec::new(),
            round: None,
            replayed,
            detail: None,
        }
    }

    #[test]
    fn an_unanswered_round_is_sent_again_as_it_was() {
        let mut notes = Notes::new(file());
        let id = notes.add(Kind::Comment, None);
        notes.edit(&id, Some("Good overview.".into()), None);
        let first = notes.round_to_send(None, "send-1").unwrap();
        assert_eq!(first.op(), Op::CoreReviewCreate);
        notes.sent(Err(NotSent::Unknown("timed out".into())), 1);
        // The draft can't change while its round may have landed.
        assert!(!notes.edit(&id, Some("Changed.".into()), None));
        assert!(!notes.remove(&id));
        // The retry sends the same request, even though the review now exists
        // and a later send id is offered.
        let again = notes.round_to_send(Some("rv_1"), "send-2").unwrap();
        assert_eq!(again, first);
        notes.sent(Ok(taken("rv_1", &[(&id, "n1")], true)), 2);
        assert!(notes.drafts.is_empty());
        assert!(notes.round.is_none());
        assert_eq!(
            notes.last,
            Some(Last::Sent {
                notes: 1,
                review: "rv_1".into(),
                replies: 0,
                marks: 0,
                at: Some(2),
            })
        );
    }

    #[test]
    fn a_refused_round_gives_the_drafts_back_and_the_next_is_new() {
        let mut notes = Notes::new(file());
        let id = notes.add(Kind::Comment, None);
        notes.edit(&id, Some("Too long?".into()), None);
        notes.round_to_send(None, "send-1").unwrap();
        notes.sent(Err(NotSent::Refused("A note is too long.".into())), 1);
        assert!(notes.edit(&id, Some("Shorter.".into()), None));
        let next = notes.round_to_send(None, "send-2").unwrap();
        assert_eq!(
            next.params["sendId"], "send-2",
            "a new round after a refusal"
        );
        assert_eq!(next.params["notes"][0]["text"], "Shorter.");
    }

    #[test]
    fn a_round_that_could_not_go_for_now_leaves_what_a_refused_one_leaves() {
        let end = |refusal: NotSent| {
            let mut notes = Notes::new(file());
            let id = notes.add(Kind::Comment, None);
            notes.edit(&id, Some("Keep this.".into()), None);
            notes.round_to_send(None, "send-1").unwrap();
            notes.sent(Err(refusal), 1);
            notes
        };
        assert_eq!(
            end(NotSent::NotNow("Busy.".into())),
            end(NotSent::Refused("Busy.".into()))
        );
    }

    #[test]
    fn a_draft_written_while_a_round_is_out_waits_for_the_next() {
        let mut notes = Notes::new(file());
        let first = notes.add(Kind::Comment, None);
        notes.edit(&first, Some("One.".into()), None);
        notes.round_to_send(None, "send-1").unwrap();
        let second = notes.add(Kind::Question, passage("x"));
        notes.edit(&second, Some("Two?".into()), None);
        notes.sent(Ok(taken("rv_1", &[(&first, "n1")], false)), 1);
        let ids: Vec<&str> = notes.drafts.iter().map(|d| d.client_id.as_str()).collect();
        assert_eq!(ids, [second.as_str()], "only the round's drafts leave");
        let next = notes.round_to_send(Some("rv_1"), "send-2").unwrap();
        assert_eq!(next.op(), Op::CoreReviewRound);
    }

    /// A document can have several reviews. What waits on one doesn't stand
    /// in the way of a reply on another, goes only from its own review, and
    /// takes no new note there. Each review numbers its own notes.
    #[test]
    fn what_waits_on_one_review_neither_blocks_nor_joins_another() {
        let mut notes = Notes::new(file());
        assert!(notes.reply("rv_old", "n1", "On the old one.", 1).is_some());
        assert!(notes.mark("rv_old", "n1", MarkState::Done, None));
        assert!(notes.reply("rv_new", "n1", "On the new one.", 2).is_some());
        assert!(notes.mark_on("rv_new", "n1").is_none());
        assert_eq!(notes.replies_on("rv_new", "n1").count(), 1);
        let new = notes.add(Kind::Comment, None);
        notes.edit(&new, Some("A new note.".into()), None);
        let counts = |waiting: Waiting| (waiting.notes, waiting.replies, waiting.marks);
        assert_eq!(counts(notes.waiting_on(Some("rv_new"))), (1, 1, 0));
        assert_eq!(counts(notes.waiting_on(Some("rv_old"))), (1, 1, 1));
        assert_eq!(counts(notes.waiting()), (1, 2, 1));

        notes.freeze_round(Some("rv_new"));
        assert_eq!(notes.frozen_on(), Some("rv_new"));
        let round = notes.round_to_send(None, "send-1").unwrap();
        assert_eq!(round.review(), Some("rv_new"));
        assert_eq!(round.params["notes"][0]["text"], "A new note.");
        assert_eq!(round.params["replies"][0]["text"], "On the new one.");
        assert_eq!(round.params["replies"].as_array().unwrap().len(), 1);
        assert!(round.params.get("states").is_none());
        // Another reply can still be written on the review not being sent.
        assert!(notes.mark("rv_old", "n2", MarkState::Open, None));
        assert!(!notes.mark_in_flight("rv_old", "n1"));
        notes.sent(Ok(taken("rv_new", &[(&new, "n2")], false)), 3);
        assert_eq!(counts(notes.waiting()), (0, 1, 2));

        // With only the old review's waiting, new notes still go to the
        // newest review.
        let later = notes.add(Kind::Comment, None);
        notes.edit(&later, Some("A later note.".into()), None);
        notes.freeze_round(Some("rv_new"));
        assert_eq!(notes.frozen_on(), None);
        let round = notes.round_to_send(Some("rv_new"), "send-2").unwrap();
        assert_eq!(round.review(), Some("rv_new"));
        assert!(round.replies.is_empty() && round.marks.is_empty());
    }
}
