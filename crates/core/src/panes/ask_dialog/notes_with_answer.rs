//! The person's unsent notes on the documents a question carries, which go
//! with the answer: what goes, in which words the question says so, and
//! where each receipt leads.
//!
//! A note written on a question's document is a draft until it is sent
//! ([`crate::wire::notes`]). An answer sent alone would leave it behind, and
//! the Fonso would act without the notes that explain the answer. So one
//! press sends both: first a round of notes for each document, in the
//! question's order, then the answer, because the answer is what wakes the
//! Fonso to go on. A round that isn't taken holds the answer back.
//!
//! The app holds the drafts, makes the calls and keeps the time; this file
//! only decides.

use std::collections::{HashSet, VecDeque};

use crate::drafts::notes_key;
use crate::gate::Operation;
use crate::model::{Ask, Attached, Attachment};
use crate::panes::document::notes::sending::Failed;
use crate::panes::review_send::{Tone, counts};
use crate::wire::notes::{Notes, Waiting};
use crate::wire::reviews::{Draft, Mark, NotSent, ReplyDraft, Sent, Subject};

// ---------------------------------------------------------------------------
// Which notes.

/// The name the notes on `attachment` of question `ask` are kept under;
/// none for a link, which takes no notes. A replaced file is a new stored
/// copy, so the notes on it are kept under another name than those on the
/// copy before it ([`Behind`]).
pub fn key(ask: &str, attachment: &Attachment) -> Option<String> {
    let Attached::File { artifact, .. } = &attachment.what else {
        return None;
    };
    // The name holds neither the content's checksum nor a computer: a
    // question is on one alone.
    let subject = Subject::Artifact {
        artifact: artifact.clone(),
        ask: ask.to_owned(),
        sha256: String::new(),
    };
    Some(notes_key(&subject, None))
}

/// The names of the notes on every document of `ask` as it is now, in the
/// question's order, each once.
pub fn keys(ask: &Ask) -> Vec<String> {
    let mut seen = HashSet::new();
    ask.attachments
        .iter()
        .filter_map(|attachment| key(&ask.id, attachment))
        .filter(|key| seen.insert(key.clone()))
        .collect()
}

/// What of `notes` goes with an answer: each new note that says something,
/// each reply and each mark. One whose passage isn't found in the text goes
/// too, as it does with the document's own Send.
pub fn ready(notes: Option<&Notes>) -> Waiting {
    notes.map_or(Waiting::default(), |notes| {
        let waiting = notes.waiting();
        Waiting {
            notes: waiting.notes - waiting.empty,
            empty: 0,
            ..waiting
        }
    })
}

/// What goes from several documents together.
pub fn together(each: impl IntoIterator<Item = Waiting>) -> Waiting {
    each.into_iter()
        .fold(Waiting::default(), |sum, one| Waiting {
            notes: sum.notes + one.notes,
            replies: sum.replies + one.replies,
            marks: sum.marks + one.marks,
            empty: sum.empty + one.empty,
        })
}

/// How many of all kinds `waiting` counts.
pub fn items(waiting: Waiting) -> usize {
    waiting.notes + waiting.replies + waiting.marks
}

/// The unsent notes on the copies of a question's documents that it no
/// longer carries. They were written on another text, so they never go with
/// the answer; they stay the person's until sent or deleted from that copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Behind {
    /// Those on a copy that a document the question still carries replaced,
    /// by that document's place in the question's list.
    replaced: Vec<(usize, OnEarlier)>,
    /// Those on a document that was taken out of the question, which has no
    /// row left to say so.
    pub taken_out: Waiting,
}

/// The notes on the copies one document replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnEarlier {
    waiting: Waiting,
    /// The newest copy that holds some, by its stored file's id, and its
    /// place among the document's earlier copies.
    pub artifact: String,
    at: usize,
}

impl Behind {
    /// Those among `held`, the person's notes on any document, that are on
    /// question `ask`.
    pub fn of<'a>(ask: &Ask, held: impl IntoIterator<Item = &'a Notes>) -> Self {
        let mut behind = Self::default();
        for notes in held {
            let Subject::Artifact {
                artifact,
                ask: of,
                sha256,
            } = &notes.subject
            else {
                continue;
            };
            let waiting = ready(Some(notes));
            let carried = ask.attachments.iter().any(|attachment| {
                matches!(&attachment.what, Attached::File { artifact: now, .. } if now == artifact)
            });
            if *of != ask.id || items(waiting) == 0 || carried {
                continue;
            }
            // A file attached again with the same content is a new copy that
            // the list of earlier ones leaves out, so the content is compared
            // too.
            let place = ask.attachments.iter().enumerate().find_map(|(row, now)| {
                let Attached::File { earlier, .. } = &now.what else {
                    return None;
                };
                let at = earlier.iter().rposition(|old| {
                    old.artifact == *artifact || old.sha256.as_ref() == Some(sha256)
                })?;
                Some((row, at))
            });
            let Some((row, at)) = place else {
                behind.taken_out = together([behind.taken_out, waiting]);
                continue;
            };
            match behind.replaced.iter_mut().find(|(held, _)| *held == row) {
                Some((_, on)) => {
                    on.waiting = together([on.waiting, waiting]);
                    // The order the notes are held in says nothing, so two
                    // copies of one content are told apart by their ids.
                    if (at, artifact) > (on.at, &on.artifact) {
                        (on.at, on.artifact) = (at, artifact.clone());
                    }
                }
                None => behind.replaced.push((
                    row,
                    OnEarlier {
                        waiting,
                        artifact: artifact.clone(),
                        at,
                    },
                )),
            }
        }
        behind
    }

    /// Those on the copies that the document at `row` replaced.
    pub fn replaced_by(&self, row: usize) -> Option<&OnEarlier> {
        let (_, on) = self.replaced.iter().find(|(held, _)| *held == row)?;
        Some(on)
    }

    /// The line under the answer for the notes that no row in sight names:
    /// those on a document that was taken out, and those on a replaced copy
    /// while an open file stands in the place of the rows (`file_open`).
    pub fn line(&self, file_open: bool) -> Option<String> {
        let replaced = self.replaced.iter().filter(|_| file_open);
        let left = together(replaced.map(|(_, on)| on.waiting).chain([self.taken_out]));
        on_earlier(left).map(|words| format!("{words} of a document. {WITHOUT}"))
    }
}

/// "2 notes are on an earlier version"; none for no notes.
fn on_earlier(waiting: Waiting) -> Option<String> {
    let are = match items(waiting) {
        0 => return None,
        1 => "is",
        _ => "are",
    };
    Some(format!("{} {are} on an earlier version", counts(waiting)))
}

/// What a screen reader says for the words on the row of the document
/// `title` that open the earlier copy the notes are on.
pub fn open_earlier_label(title: &str, words: &str) -> String {
    format!("Show the earlier version of {title} \u{b7} {words}")
}

// ---------------------------------------------------------------------------
// The words.

/// What a document's row says of the notes on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowWords {
    /// "2 notes not sent": what goes with the answer.
    pub unsent: Option<String>,
    /// "1 note can't be sent": one that says nothing yet, which stays behind
    /// whatever the person presses.
    pub stays: Option<String>,
    /// "2 notes are on an earlier version": those written before the Fonso
    /// replaced the file. They can still be sent from that version.
    pub earlier: Option<String>,
}

/// The words for a row whose document holds `now`, while the copies it
/// replaced hold `earlier`.
pub fn row_words(now: Option<&Notes>, earlier: Option<&OnEarlier>) -> RowWords {
    let some = |words: String| (!words.is_empty()).then_some(words);
    let empty = now.map_or(0, |notes| notes.waiting().empty);
    RowWords {
        unsent: some(crate::panes::review_send::waiting(ready(now))),
        stays: (empty > 0).then(|| {
            let what = counts(Waiting {
                notes: empty,
                ..Waiting::default()
            });
            format!("{what} can\u{2019}t be sent")
        }),
        earlier: earlier.and_then(|on| on_earlier(on.waiting)),
    }
}

impl RowWords {
    /// `label`, a row's spoken label, with these words after it.
    pub fn spoken(&self, label: String) -> String {
        self.unsent
            .iter()
            .chain(&self.stays)
            .chain(&self.earlier)
            .fold(label, |label, words| format!("{label} \u{b7} {words}"))
    }
}

/// The line under the answer: "2 notes go with your answer". None when
/// nothing goes.
pub fn goes_with(going: Waiting) -> Option<String> {
    let go = match items(going) {
        0 => return None,
        1 => "goes",
        _ => "go",
    };
    Some(format!("{} {go} with your answer", counts(going)))
}

/// `words`, a control's words for sending an answer, naming the notes that
/// go with it: "Send answer with 2 notes", or "… with your notes" when
/// replies or marks are among them, whose counts the line under the answer
/// has. As they are when nothing goes.
pub fn with_notes(words: &str, going: Waiting) -> String {
    if items(going) == 0 {
        words.to_owned()
    } else if going.replies == 0 && going.marks == 0 {
        format!("{words} with {}", counts(going))
    } else {
        format!("{words} with your notes")
    }
}

/// `asks`, the words of an option that wait for its second press, naming
/// what that press leaves behind and what it takes along: "… without your
/// text" while the box for an answer in the person's own words holds some
/// (`text`), which only that box's button sends, and the notes that go.
pub fn readied(asks: &str, text: bool, going: Waiting) -> String {
    let words = with_notes(asks, going);
    match (text, items(going)) {
        (false, _) => words,
        (true, 0) => format!("{words} without your text"),
        (true, _) => format!("{words}, not your text"),
    }
}

/// Said while the notes couldn't be sent for now.
pub const NOT_YET: &str =
    "Your notes couldn\u{2019}t be sent yet, so your answer isn\u{2019}t sent either. Try again.";
/// Said once the notes are held back: they were refused, or the person chose
/// so.
pub const WITHOUT: &str = "Your answer goes without these notes.";
/// Said when the notes went and the answer didn't.
pub const NOTES_SENT: &str = "Your notes are sent. Your answer isn\u{2019}t yet.";
/// Said when the notes went and the answer may have arrived: the kept answer
/// above says that itself.
pub const NOTES_WENT: &str = "Your notes are sent.";
/// The control under [`NOT_YET`]. Pressing it sends nothing.
pub const ANSWER_WITHOUT: &str = "Answer without the notes";

// ---------------------------------------------------------------------------
// How the last try stands.

/// How the last try to send the notes and the answer stands, once it ended
/// with the answer unsent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The notes couldn't be sent for now.
    NotYet,
    /// They were refused for good, with why, in words for the person.
    Refused(String),
    /// The person chose to answer without them.
    Without,
    /// They went, and the answer didn't.
    NotesSent,
    /// They went, and no reply came for the answer, so it may have arrived.
    NotesWent,
}

impl Standing {
    /// Whether the next answer goes without the notes.
    pub fn leaves_notes(&self) -> bool {
        matches!(self, Standing::Refused(_) | Standing::Without)
    }

    /// What the question says while this stands and `going` is what the next
    /// answer would take along. None once the notes it was about are gone,
    /// or new ones were written since the others went.
    pub fn words(&self, going: Waiting) -> Option<String> {
        let some = items(going) > 0;
        match self {
            Standing::NotYet => some.then(|| NOT_YET.to_owned()),
            Standing::Refused(reason) => Some(format!("{} {WITHOUT}", sentence(reason))),
            Standing::Without => Some(WITHOUT.to_owned()),
            Standing::NotesSent => (!some).then(|| NOTES_SENT.to_owned()),
            Standing::NotesWent => (!some).then(|| NOTES_WENT.to_owned()),
        }
    }

    /// How the words read: as a refusal, as something another press can
    /// still mend, or as what the person knows already.
    pub fn tone(&self) -> Tone {
        match self {
            Standing::NotYet | Standing::NotesSent => Tone::Unknown,
            Standing::Refused(_) => Tone::Refused,
            Standing::Without | Standing::NotesWent => Tone::Plain,
        }
    }

    /// Whether [`ANSWER_WITHOUT`] stands under the words: only after a try
    /// that failed for now, never before one.
    pub fn offers_without(&self, going: Waiting) -> bool {
        *self == Standing::NotYet && items(going) > 0
    }
}

/// `reason` ending as a sentence does, so another can follow it.
fn sentence(reason: &str) -> String {
    let reason = reason.trim();
    if reason.ends_with(['.', '!', '?', '\u{2026}']) {
        reason.to_owned()
    } else {
        format!("{reason}.")
    }
}

/// What the end of one round means for the answer behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Receipt {
    /// The notes are sent: the next round goes, or the answer.
    Went,
    /// They couldn't be sent for now, or no answer came: nothing more goes.
    NotYet,
    /// They were refused for good, with why: nothing more goes.
    Refused(String),
}

/// What `result`, how a round ended, means for the answer behind it.
pub fn receipt(result: &Result<Sent, Failed>) -> Receipt {
    match result {
        Ok(_) => Receipt::Went,
        Err(
            Failed::Unsent(_)
            | Failed::Round(
                NotSent::NotNow(_)
                | NotSent::Moved(_)
                | NotSent::MoveRefusal(..)
                | NotSent::Unknown(_),
            ),
        ) => Receipt::NotYet,
        Err(Failed::Round(
            NotSent::Refused(reason)
            | NotSent::NoReview(reason)
            | NotSent::RefusedItem { reason, .. },
        )) => Receipt::Refused(reason.clone()),
    }
}

// ---------------------------------------------------------------------------
// The rounds of one press.

/// The drafts one round is made of, as they stood at the press.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    drafts: Vec<Draft>,
    replies: Vec<ReplyDraft>,
    marks: Vec<Mark>,
}

/// How one round of a press goes.
#[derive(Clone, Debug, PartialEq)]
pub enum How {
    /// It is on its way from the document's own Send already; its receipt is
    /// waited for.
    Running,
    /// It was built before and no answer came: the same request goes again,
    /// so the service takes it once.
    Again,
    /// The drafts as they stand at the press.
    Fresh,
    /// The drafts a round on its way, or one kept from before, doesn't
    /// carry. They go in a round of their own after it.
    Rest(Picked),
}

/// One round of a press: whose notes it carries and how it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub key: String,
    pub how: How,
    /// What it carries, as the gate's record names it.
    pub carries: Waiting,
}

/// The rounds one press sends for the document whose notes are kept under
/// `key`, in order. `running` says that a round of it is on its way.
pub fn rounds(key: &str, notes: Option<&Notes>, running: bool) -> Vec<Round> {
    let Some(notes) = notes.filter(|notes| items(ready(Some(notes))) > 0) else {
        return Vec::new();
    };
    let round = |how, carries| Round {
        key: key.to_owned(),
        how,
        carries,
    };
    let built = notes.round.is_some() || running;
    if !built && notes.reviews().len() < 2 {
        return vec![round(How::Fresh, ready(Some(notes)))];
    }
    let rest = Picked {
        drafts: notes
            .sendable()
            .into_iter()
            .filter(|draft| !notes.in_flight(&draft.client_id))
            .cloned()
            .collect(),
        replies: notes
            .replies
            .iter()
            .filter(|reply| !notes.reply_in_flight(&reply.id))
            .cloned()
            .collect(),
        marks: notes
            .marks
            .iter()
            .filter(|mark| !notes.mark_in_flight(&mark.review, &mark.note))
            .cloned()
            .collect(),
    };
    if !built {
        return rest.by_review().map(|rest| round_of(key, rest)).collect();
    }
    let (all, left) = (ready(Some(notes)), rest.counts());
    let first = Waiting {
        notes: all.notes - left.notes,
        replies: all.replies - left.replies,
        marks: all.marks - left.marks,
        empty: 0,
    };
    let how = if running { How::Running } else { How::Again };
    let mut rounds = vec![round(how, first)];
    if items(left) > 0 {
        rounds.extend(rest.by_review().map(|rest| round_of(key, rest)));
    }
    rounds
}

/// The round of document `key` that carries `rest`.
fn round_of(key: &str, rest: Picked) -> Round {
    Round {
        key: key.to_owned(),
        carries: rest.counts(),
        how: How::Rest(rest),
    }
}

impl Picked {
    /// The rounds these go in. A round goes to one review, so the replies and
    /// marks on several go in one each, and the new notes after them, to the
    /// document's newest review. Otherwise all go together.
    fn by_review(self) -> impl Iterator<Item = Self> {
        let mut reviews: Vec<String> = Vec::new();
        let replies = self.replies.iter().map(|reply| &reply.review);
        for review in replies.chain(self.marks.iter().map(|mark| &mark.review)) {
            if !reviews.contains(review) {
                reviews.push(review.clone());
            }
        }
        if reviews.len() < 2 {
            return vec![self].into_iter();
        }
        let on = |review: &String| Self {
            drafts: Vec::new(),
            replies: self
                .replies
                .iter()
                .filter(|reply| reply.review == *review)
                .cloned()
                .collect(),
            marks: self
                .marks
                .iter()
                .filter(|mark| mark.review == *review)
                .cloned()
                .collect(),
        };
        let mut rounds: Vec<Self> = reviews.iter().map(on).collect();
        if !self.drafts.is_empty() {
            rounds.push(Self {
                drafts: self.drafts,
                replies: Vec::new(),
                marks: Vec::new(),
            });
        }
        rounds.into_iter()
    }

    fn counts(&self) -> Waiting {
        Waiting {
            notes: self.drafts.len(),
            replies: self.replies.len(),
            marks: self.marks.len(),
            empty: 0,
        }
    }

    /// Commits `notes` to a round of exactly these drafts, leaving out what
    /// was written since the press. False, and nothing is committed, when one
    /// of them changed or went since, or another round holds the notes.
    pub fn freeze(&self, notes: &mut Notes) -> bool {
        let same =
            notes.round.is_none()
                && self.drafts.iter().all(|draft| {
                    notes.drafts.contains(draft) && !notes.in_flight(&draft.client_id)
                })
                && self.replies.iter().all(|reply| {
                    notes.replies.contains(reply) && !notes.reply_in_flight(&reply.id)
                })
                && self.marks.iter().all(|mark| {
                    notes.marks.contains(mark) && !notes.mark_in_flight(&mark.review, &mark.note)
                });
        if !same {
            return false;
        }
        // A round takes every draft that is ready, so the later ones step
        // aside while these are taken.
        let all = (
            std::mem::replace(&mut notes.drafts, self.drafts.clone()),
            std::mem::replace(&mut notes.replies, self.replies.clone()),
            std::mem::replace(&mut notes.marks, self.marks.clone()),
        );
        let on = notes.reviews().first().map(|review| (*review).to_owned());
        notes.freeze_round(on.as_deref());
        (notes.drafts, notes.replies, notes.marks) = all;
        true
    }
}

/// The kind of the operation that sends notes and an answer on one press.
pub const KIND: &str = "ask.answer_with_notes";

/// The operation that authorises `rounds` and then `answer`, the answer's own
/// operation: each document's key with what its round carries, and the
/// answer. `answer` itself when no notes go.
pub fn operation(answer: Operation, rounds: &[Round]) -> Operation {
    if rounds.is_empty() {
        return answer;
    }
    let notes: String = rounds
        .iter()
        .map(|round| format!("{}: {}\n", round.key, counts(round.carries)))
        .collect();
    Operation {
        kind: KIND,
        target: answer.target,
        choice: format!("{notes}\n{}", answer.choice),
    }
}

/// What the step now under way of a press waits for or does next.
#[derive(Clone, Debug, PartialEq)]
pub enum Next<'a> {
    /// This round goes, or for [`How::Running`] is waited for from now on.
    Start(&'a Round),
    /// A round is out, and its receipt hasn't come.
    Wait,
    /// Every round went: the answer goes.
    Answer,
    /// Nothing more goes, and the question says why.
    Stop(Standing),
}

/// How long a round may take, from when it starts, before the answer behind
/// it is given back to the person, in seconds.
pub const PATIENCE: f64 = 60.;

/// The rounds of one press, in order, each started once the one before it was
/// taken.
#[derive(Clone, Debug)]
pub struct Order {
    left: VecDeque<Round>,
    /// When the round under way stops being waited for, on the clock the
    /// calls below are given: the same one at every call, whichever window
    /// makes it.
    until: Option<f64>,
}

impl Order {
    pub fn new(rounds: Vec<Round>) -> Self {
        Self {
            left: rounds.into(),
            until: None,
        }
    }

    /// The round under way, or the next to start.
    pub fn current(&self) -> Option<&Round> {
        self.left.front()
    }

    /// The rounds not taken yet.
    pub fn left(&self) -> impl Iterator<Item = &Round> {
        self.left.iter()
    }

    /// Whether the round [`Order::current`] names was started.
    pub fn started(&self) -> bool {
        self.until.is_some()
    }

    /// When to look again although nothing arrived.
    pub fn until(&self) -> Option<f64> {
        self.until
    }

    /// The current round starts at `now`.
    pub fn start(&mut self, now: f64) {
        self.until = Some(now + PATIENCE);
    }

    /// What comes next at `now`, when `receipt` is how the current round
    /// ended, if it did.
    pub fn next(&mut self, receipt: Option<Receipt>, now: f64) -> Next<'_> {
        match (self.until, receipt) {
            (Some(_), Some(Receipt::Went)) => {
                self.left.pop_front();
                self.until = None;
            }
            (Some(_), Some(Receipt::NotYet)) => return Next::Stop(Standing::NotYet),
            (Some(_), Some(Receipt::Refused(reason))) => {
                return Next::Stop(Standing::Refused(reason));
            }
            (Some(until), None) if now >= until => return Next::Stop(Standing::NotYet),
            (Some(_), None) => return Next::Wait,
            (None, _) => {}
        }
        match self.left.front() {
            Some(round) => Next::Start(round),
            None => Next::Answer,
        }
    }
}

#[cfg(test)]
mod tests;
