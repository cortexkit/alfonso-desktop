//! The asks waiting on the person, from Prefrontal, and what the person
//! can do with one: answer it, ask the agent about it, or dismiss it.
//!
//! The list follows `ask.watch_pending_for_user`, one of Prefrontal's snapshot
//! watches: it starts with a full `ask.list_pending_for_user` read, then
//! notices carry the asks that changed, arrived or left, so an answer given
//! elsewhere, a new ask, or the agent's reply to a question about one shows
//! without the app asking again.
//!
//! Records are decoded as prefrontal's `ask-head-agent-v1`, `ask-form-v1.1`
//! and `desktop-operator-v1` vectors pin them, one ask at a time, so one
//! this app cannot read is reported and skipped rather than losing the rest.
//! A record names the session that asked, and for a worker the Alfonso it
//! works for, not the asking Alfonso itself, so the caller places each ask
//! on an Alfonso.
//!
//! An answer is `ask.persist_answer`: one string for a single question,
//! whether an option's label or the person's own words, or for a form a
//! value per question with the revision the person saw. Prefrontal refuses an
//! answer it cannot take in its reply, with a code, and for a form with a
//! reason per question. A question about the ask is
//! `ask.request_clarification`: it joins the ask's thread and the ask stays
//! open. Dismissing is `ask.resolve_user_ask_checked`, which ends the ask with
//! no answer, but only at the revision the person saw: a question the agent
//! changed since is refused as `ask_revised` and stays open. A computer too old
//! to offer it is never sent the unchecked `ask.resolve_user_ask` instead, as
//! that could dismiss a question the person has not seen.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::SubcConsumer;

use super::snapshot::{Keyed, Point, Snapshot, Source, Update};
use super::unsent::{self, Wait};
use super::{Op, call_options, describe_core, request};
use crate::model::{
    Answered, Ask, AskKind, AskOption, Attached, Attachment, Choice, ClosedAsk, Closing, Form,
    Question, QuestionKind, Recipient, ThreadEntry, WITH_FONSO,
};

/// The asks waiting on the person, as last heard: this computer's, and
/// each paired computer's own, listed together. Each ask belongs to the
/// computer whose list holds it, and what the person does with it goes
/// there.
#[derive(Default)]
pub struct Asks {
    /// This computer's list.
    pub pending: Snapshot<Pending>,
    /// How the reads of `pending` have gone lately.
    pub misses: super::misses::Misses,
    /// Each paired computer's list, by fingerprint, as last heard over its
    /// link. A computer's rows stay while its link is down, and go when it
    /// is no longer paired ([`Self::keep_computers`]).
    elsewhere: BTreeMap<String, Snapshot<Pending>>,
    /// A local identity for each listed question. The service's revision
    /// alone doesn't distinguish a replacement filed under the same id.
    editions: HashMap<String, u64>,
    paired_editions: BTreeMap<String, HashMap<String, u64>>,
    next_edition: u64,
    /// The paired computer whose list held each ask seen there, so an ask
    /// that left that list is known to be over once the list is read.
    listed_on: HashMap<String, String>,
    /// A direct read found this question after the computer listing it lost
    /// it. A stale copy from the old list is no longer a destination.
    moved_to: HashMap<String, Option<String>>,
    /// The last answered revision. An old notice must not bring it back, but
    /// a full list can go straight to a follow-up without showing the gap.
    gone: HashMap<String, u64>,
    parking_revisions: HashSet<Option<String>>,
}

impl Asks {
    pub fn knows_parking_revisions(&self, computer: Option<&str>) -> bool {
        self.parking_revisions
            .iter()
            .any(|known| known.as_deref() == computer)
    }

    pub fn note_parking_revisions(&mut self, computer: Option<&str>) -> bool {
        self.parking_revisions.insert(computer.map(str::to_owned))
    }

    pub fn parking_revision(&self, computer: Option<&str>, id: &str) -> Option<u64> {
        let row = self.listed_on(computer, id)?;
        self.knows_parking_revisions(computer)
            .then_some(row.revision)
    }

    /// Every list, this computer's first and then each paired computer's
    /// by fingerprint, with the computer that keeps it: none for this one.
    fn lists(&self) -> impl Iterator<Item = (Option<&str>, &Snapshot<Pending>)> {
        std::iter::once((None, &self.pending)).chain(
            self.elsewhere
                .iter()
                .map(|(computer, list)| (Some(computer.as_str()), list)),
        )
    }

    fn waits_in(list: &Snapshot<Pending>, id: &str) -> bool {
        list.rows.get(id).is_some_and(|p| !p.settled)
    }

    /// The paired computers, by fingerprint, whose lists hold a question
    /// still waiting on the person.
    pub fn paired_with_waiting(&self) -> impl Iterator<Item = &str> {
        self.elsewhere
            .iter()
            .filter(|(_, list)| list.rows.values().any(|row| !row.settled))
            .map(|(computer, _)| computer.as_str())
    }

    /// The asks still waiting, oldest first. An id two computers list is
    /// one ask, the one [`Self::copy_of`] takes.
    pub fn waiting(&self) -> Vec<&Pending> {
        let mut seen = HashSet::new();
        let mut asks: Vec<&Pending> = self
            .lists()
            .flat_map(|(_, list)| list.rows.values())
            .filter(|p| !p.settled && !self.gone.contains_key(&p.ask.id))
            .filter(|p| seen.insert(p.ask.id.as_str()))
            .filter_map(|p| self.copy_of(&p.ask.id).map(|(_, copy)| copy))
            .collect();
        asks.sort_by(|a, b| {
            a.ask
                .at
                .cmp(&b.ask.at)
                .then_with(|| a.ask.id.cmp(&b.ask.id))
        });
        asks
    }

    /// The copy of ask `id` that counts, with the computer that lists it. An
    /// ask moves with its Fonso and keeps its id, so the computer it left can
    /// list an older copy until it hears of the move: the newest revision
    /// counts. Of equal copies, one from a computer that answers now goes
    /// before one from a list that can't be read any more, then the first in
    /// [`Self::lists`].
    fn copy_of(&self, id: &str) -> Option<(Option<&str>, &Pending)> {
        if let Some(computer) = self.moved_to.get(id) {
            return self
                .listed_on(computer.as_deref(), id)
                .map(|row| (computer.as_deref(), row));
        }
        let waiting = self.lists().filter_map(|(computer, list)| {
            let row = list.rows.get(id).filter(|row| !row.settled)?;
            Some(((row.revision, list.failed.is_none()), computer, row))
        });
        let newest = waiting.reduce(|best, next| if next.0 > best.0 { next } else { best });
        newest.map(|(_, computer, row)| (computer, row))
    }

    /// The computer whose list holds ask `id` waiting, the same one
    /// [`Self::waiting`] takes it from: `Some(None)` for this computer,
    /// `Some(Some(fingerprint))` for a paired one, and `None` when no list
    /// holds it waiting.
    pub fn computer_of(&self, id: &str) -> Option<Option<&str>> {
        self.copy_of(id).map(|(computer, _)| computer)
    }

    fn list_on(&self, computer: Option<&str>) -> Option<&Snapshot<Pending>> {
        match computer {
            None => Some(&self.pending),
            Some(computer) => self.elsewhere.get(computer),
        }
    }

    /// What `computer` (none for this one) last listed as pending, before
    /// merging the lists. Two computers can use the same id for different asks.
    /// A failed watch retains the row: check `known_on` before acting.
    pub fn listed_on(&self, computer: Option<&str>, id: &str) -> Option<&Pending> {
        self.list_on(computer)?
            .rows
            .get(id)
            .filter(|row| !row.settled)
    }

    /// Identifies what the listing computer is asking, not its thread or
    /// the delivery of a reply. Returning to earlier words is another edit.
    pub fn edition_on(&self, computer: Option<&str>, id: &str) -> Option<u64> {
        self.listed_on(computer, id)?;
        match computer {
            None => &self.editions,
            Some(id) => self.paired_editions.get(id)?,
        }
        .get(id)
        .copied()
    }

    /// The edition that would receive a write now. Editions come from one
    /// counter across all computers, so a change of issuer also changes it.
    pub fn edition_of(&self, id: &str) -> Option<u64> {
        self.edition_on(self.computer_of(id)?, id)
    }

    /// Whether the list of `computer` (none for this one) has been read in
    /// full, so an ask missing from it is known not to wait there.
    pub fn read_on(&self, computer: Option<&str>) -> bool {
        self.list_on(computer).is_some_and(|list| list.read)
    }

    /// A failed watch keeps its last rows for display, but they cannot give
    /// a current count for a confirmation, not even a count of zero.
    pub fn known_on(&self, computer: Option<&str>) -> bool {
        self.list_on(computer)
            .is_some_and(|list| list.read && list.failed.is_none())
    }

    /// Whether this paired computer lists an open ask, even if another
    /// computer also lists it and wins the tie in [`Self::computer_of`].
    /// Check [`Self::known_on`] before counting the retained rows.
    pub fn waiting_there(&self, computer: &str, id: &str) -> bool {
        !self.gone.contains_key(id)
            && self
                .elsewhere
                .get(computer)
                .is_some_and(|list| Self::waits_in(list, id))
    }

    /// Every ask any list holds, waiting or leaving.
    pub fn held_ids(&self) -> impl Iterator<Item = &str> {
        self.lists()
            .flat_map(|(_, list)| list.rows.keys().map(String::as_str))
    }

    /// The paired computers whose lists are held.
    pub fn computers(&self) -> impl Iterator<Item = &str> {
        self.elsewhere.keys().map(String::as_str)
    }

    /// The paired computers whose lists have been read in full.
    pub fn read_computers(&self) -> impl Iterator<Item = &str> {
        self.elsewhere
            .iter()
            .filter(|(_, list)| list.read)
            .map(|(computer, _)| computer.as_str())
    }

    /// Whether ask `id` no longer waits on the person: this app answered or
    /// dismissed it, or the list of the computer it was seen on has been
    /// read in full and no longer lists it as waiting. An ask of a computer
    /// no longer paired is over. Before the first full read nothing is known
    /// to be over.
    pub fn over(&self, id: &str) -> bool {
        if self.gone.contains_key(id) {
            return true;
        }
        if let Some(computer) = self.moved_to.get(id) {
            return self.copy_of(id).is_none() && self.read_on(computer.as_deref());
        }
        if self.lists().any(|(_, list)| Self::waits_in(list, id)) {
            return false;
        }
        match self.listed_on.get(id) {
            Some(computer) => self.elsewhere.get(computer).is_none_or(|list| list.read),
            None => self.pending.read,
        }
    }

    /// Applies what this computer's watch sent. An ask whose files changed
    /// is logged with what brought the change, a watch notice or a full
    /// read, so a revision the watch never brought shows in the log as one
    /// a full read found. Returns whether held asks or their status changed.
    pub fn apply(&mut self, update: Update<Pending>) -> bool {
        self.apply_on(None, update)
    }

    /// Applies what the watch of paired computer `computer` sent, as
    /// [`Self::apply`] does for this computer's.
    pub fn apply_there(&mut self, computer: &str, update: Update<Pending>) -> bool {
        self.apply_on(Some(computer), update)
    }

    /// Holds the question a direct read found on its new computer until the
    /// watch takes over. A read in flight must not replace a newer revision
    /// the destination already listed.
    pub fn found_after_move(&mut self, computer: Option<&str>, row: Pending) -> bool {
        let id = row.ask.id.clone();
        if !self.found_open(computer, row) {
            return false;
        }
        self.moved_to.insert(id, computer.map(str::to_owned));
        true
    }

    /// Holds an authoritative open record before the list watch catches up.
    pub fn found_open(&mut self, computer: Option<&str>, row: Pending) -> bool {
        if row.ask.reopening.checks_parking() {
            self.note_parking_revisions(computer);
        }
        let id = row.ask.id.clone();
        let list = match computer {
            None => &mut self.pending,
            Some(computer) => self.elsewhere.entry(computer.to_owned()).or_default(),
        };
        if let Some(current) = list.rows.get(&id)
            && (current.revision > row.revision
                || (current.settled && current.revision == row.revision))
        {
            return false;
        }
        self.next_edition = self
            .next_edition
            .checked_add(1)
            .expect("ask editions exhausted");
        let editions = match computer {
            None => &mut self.editions,
            Some(computer) => self.paired_editions.entry(computer.to_owned()).or_default(),
        };
        editions.insert(id.clone(), self.next_edition);
        list.rows.insert(id.clone(), row);
        self.gone.remove(&id);
        if let Some(computer) = computer {
            self.listed_on.insert(id, computer.to_owned());
        }
        true
    }

    fn apply_on(&mut self, computer: Option<&str>, update: Update<Pending>) -> bool {
        let list = match computer {
            None => &mut self.pending,
            Some(computer) => self.elsewhere.entry(computer.to_owned()).or_default(),
        };
        let here = computer.is_none();
        let how = match &update {
            Update::Failed(_) => {
                let lasts = here && self.misses.failed();
                return list.apply(update) || lasts;
            }
            Update::All { .. } => "a full read",
            Update::Changes { .. } => "a watch notice",
        };
        if here && (list.read || matches!(update, Update::All { .. })) {
            self.misses.answered();
        }
        let before = files(list);
        let mut knows_revision = false;
        let editions = match computer {
            None => &mut self.editions,
            Some(id) => self.paired_editions.entry(id.to_owned()).or_default(),
        };
        let changed = list.apply_observing(update, |old, row| {
            knows_revision |= row.ask.reopening.checks_parking();
            if old.is_none_or(|old| !row.same_question(old)) {
                self.next_edition = self
                    .next_edition
                    .checked_add(1)
                    .expect("ask editions exhausted");
                editions.insert(row.ask.id.clone(), self.next_edition);
            }
        });
        if changed {
            editions.retain(|id, _| list.rows.contains_key(id));
            for (id, was, now) in changed_files(&before, &files(list)) {
                log_line!("asks: {how} changed {id}'s files from {was:?} to {now:?}");
            }
        }
        if let Some(computer) = computer {
            for id in list.rows.keys() {
                if !self.listed_on.contains_key(id) {
                    self.listed_on.insert(id.clone(), computer.to_owned());
                }
            }
        }
        let was_gone = self.gone.len();
        self.gone.retain(|id, answered| {
            std::iter::once(&self.pending)
                .chain(self.elsewhere.values())
                .filter_map(|list| list.rows.get(id))
                .filter(|p| !p.settled)
                .map(|p| p.revision)
                .max()
                .is_some_and(|revision| revision <= *answered)
        });
        let new_capability = knows_revision && self.note_parking_revisions(computer);
        changed || new_capability || (!self.pending.read && self.gone.len() != was_gone)
    }

    /// Forgets the lists of the computers no longer paired, `paired` saying
    /// which still are: their asks go. Returns whether any went.
    pub fn keep_computers(&mut self, paired: impl Fn(&str) -> bool) -> bool {
        let before = (self.elsewhere.len(), self.moved_to.len());
        self.elsewhere.retain(|computer, _| paired(computer));
        self.moved_to
            .retain(|_, computer| computer.as_deref().is_none_or(&paired));
        if (self.elsewhere.len(), self.moved_to.len()) == before {
            return false;
        }
        let elsewhere = &self.elsewhere;
        self.paired_editions
            .retain(|id, _| elsewhere.contains_key(id));
        self.listed_on
            .retain(|_, computer| elsewhere.contains_key(computer));
        true
    }

    /// Suppress the answered revision until it leaves or a follow-up appears.
    pub fn gone(&mut self, id: String) {
        if let Some(computer) = self.computer_of(&id)
            && let Some(row) = self.listed_on(computer, &id)
        {
            self.gone.insert(id, row.revision);
        }
    }

    /// The held row of ask `id`, in the list [`Self::waiting`] takes it from.
    fn row_mut(&mut self, id: &str) -> Option<&mut Pending> {
        let computer = self.computer_of(id)?.map(str::to_owned);
        match computer {
            None => self.pending.rows.get_mut(id),
            Some(computer) => self.elsewhere.get_mut(&computer)?.rows.get_mut(id),
        }
    }

    /// Sets whether the person keeps ask `id` for later, as Prefrontal's
    /// reply to keeping it, or to stopping, carries. The watch brings the
    /// same mark later; until then the ask shows it at once.
    pub fn set_kept(&mut self, id: &str, kept: Option<crate::model::KeptForLater>) {
        if let Some(pending) = self.row_mut(id)
            && pending.ask.kept != kept
        {
            pending.ask.kept = kept;
        }
    }

    /// Replaces ask `id`'s thread with `thread`, as Prefrontal's reply to a
    /// question about it carries.
    pub fn set_thread(&mut self, id: &str, thread: Vec<ThreadEntry>) {
        if let Some(pending) = self.row_mut(id) {
            // The reply names no push decisions: those already known stay by
            // their entry's place, and the watch brings the rest.
            pending.reply_deliver.resize(thread.len(), None);
            pending.ask.thread = with_known_files(&pending.ask.thread, thread);
        }
    }
}

/// The artifact ids of each held ask's files, in order.
fn files(list: &Snapshot<Pending>) -> HashMap<String, Vec<String>> {
    list.rows
        .iter()
        .map(|(id, pending)| {
            let files = pending
                .ask
                .attachments
                .iter()
                .filter_map(|attachment| match &attachment.what {
                    Attached::File { artifact, .. } => Some(artifact.clone()),
                    Attached::Link { .. } => None,
                })
                .collect();
            (id.clone(), files)
        })
        .collect()
}

/// `reply`, the thread Prefrontal's reply to a question about an ask carries,
/// with the files of each entry already held in `held`. That reply gives
/// each entry as Prefrontal stores it, naming no entry's files, where a read
/// of the ask or the watch gives them. So an entry it carries with none
/// keeps those held for the same entry (the same writer, words and time, at
/// the same place); without that, an agent's file would leave the thread
/// until the watch's next read brings it back. An entry the reply gives
/// with files keeps its own.
pub fn with_known_files(held: &[ThreadEntry], mut reply: Vec<ThreadEntry>) -> Vec<ThreadEntry> {
    for (entry, known) in reply.iter_mut().zip(held) {
        if entry.attachments.is_empty()
            && entry.who == known.who
            && entry.text == known.text
            && entry.at_ms == known.at_ms
        {
            entry.attachments.clone_from(&known.attachments);
        }
    }
    reply
}

/// The asks held both `before` and `after` whose files differ, with the
/// files each held, by ask id. An ask that came or went isn't a change of
/// files.
fn changed_files(
    before: &HashMap<String, Vec<String>>,
    after: &HashMap<String, Vec<String>>,
) -> Vec<(String, Vec<String>, Vec<String>)> {
    let mut changed: Vec<_> = after
        .iter()
        .filter_map(|(id, now)| {
            let was = before.get(id)?;
            (was != now).then(|| (id.clone(), was.clone(), now.clone()))
        })
        .collect();
    changed.sort();
    changed
}

/// An ask, with what the record says about who asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    /// Its `agent` is empty until the caller places it.
    pub ask: Ask,
    /// The complete served proposal, including fields the card doesn't draw.
    pub hire_decision: Option<Arc<Value>>,
    pub asker_session: Option<String>,
    /// The Alfonso whose session filed it, from that session's registration,
    /// so an ask names its Alfonso even while that Alfonso isn't running.
    pub asker_agent: Option<String>,
    /// For a worker's ask, the Alfonso it works for.
    pub head_agent: Option<String>,
    /// Answered or ended: the watch sends such an ask once as it leaves. Also an
    /// ask that another Fonso has: it doesn't wait for the person.
    pub settled: bool,
    /// Where Prefrontal sent the ask when it arrived; absent on an ask
    /// Prefrontal recorded no decision for, or one this app doesn't know the
    /// word of. Prefrontal overwrites it with each later push of the ask, so
    /// it says where the newest push went, not where each went
    /// ([`Self::reply_deliver`], [`Self::revision_deliver`]).
    pub deliver: Option<super::delivery::Deliver>,
    /// The ask's revision: 1 as created, and one more for each change made
    /// to it in place.
    pub revision: u64,
    /// Where Prefrontal pushed each entry of the thread, by its place there:
    /// set on the agent's replies once Prefrontal decides, never on the
    /// person's questions.
    pub reply_deliver: Vec<Option<super::delivery::Deliver>>,
    /// Where Prefrontal pushed the revision it last pushed: the ask's creation
    /// or a form's further questions. A change in place pushes nothing, so the
    /// revision named can be older than [`Self::revision`].
    pub revision_deliver: Option<(u64, super::delivery::Deliver)>,
    /// What Prefrontal last told the person of their reviews of the ask's files.
    pub review_notice: Option<ReviewNotice>,
}

/// One notice that the asking Fonso answered the person's notes on a file, or
/// replaced the file, or both. Prefrontal tells a burst of answers once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewNotice {
    /// Grows with each notice of the ask.
    pub seq: u64,
    pub deliver: super::delivery::Deliver,
    pub answered: bool,
    pub changed: bool,
}

impl ReviewNotice {
    /// None when there is none, when Prefrontal hasn't decided where it goes, or
    /// when this app can't read it: the ask itself still shows the news.
    fn of(value: &Value) -> Option<Self> {
        let is = |key: &str| value.get(key).and_then(Value::as_bool).unwrap_or(false);
        Some(Self {
            seq: value.get("seq")?.as_u64()?,
            deliver: super::delivery::Deliver::of(value.get("deliver")?.as_str()?)?,
            answered: is("replied"),
            changed: is("changed"),
        })
    }
}

impl Pending {
    fn same_question(&self, other: &Self) -> bool {
        self.revision == other.revision
            && self.settled == other.settled
            && self.asker_session == other.asker_session
            && self.asker_agent == other.asker_agent
            && self.head_agent == other.head_agent
            && self.ask.agent == other.ask.agent
            && self.ask.at == other.ask.at
            && self.ask.kind == other.ask.kind
            && self.ask.kept == other.ask.kept
            && self.ask.answer_photos == other.ask.answer_photos
            && !crate::model::asks_differently(&self.ask, &other.ask)
    }

    /// Where Prefrontal sent the ask as this app first sees it: the decision on
    /// its current revision when Prefrontal recorded one, or else the newest
    /// push, which is all an older Prefrontal records.
    pub fn deliver_on_arrival(&self) -> Option<super::delivery::Deliver> {
        match self.revision_deliver {
            Some((revision, deliver)) if revision == self.revision => Some(deliver),
            _ => self.deliver,
        }
    }
}

impl Keyed for Pending {
    fn key(&self) -> &str {
        &self.ask.id
    }
}

/* ------------------------------------------------------------- records */

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAsk {
    #[serde(rename = "requestID")]
    request_id: String,
    question: String,
    /// A form's own title; the question then repeats it.
    title: Option<String>,
    asked_at: i64,
    #[serde(rename = "askerSessionID")]
    asker_session_id: Option<String>,
    #[serde(rename = "askerAgentID")]
    asker_agent_id: Option<String>,
    head_agent_id: Option<String>,
    why_it_matters: Option<String>,
    /// Background the asking agent gave.
    context: Option<String>,
    scope: Option<String>,
    /// Absent when nothing is attached.
    #[serde(default)]
    attachments: Vec<Value>,
    /// The person's reviews of the attachments; absent while there are none,
    /// and from Prefrontals older than naming them.
    #[serde(default)]
    reviews: Value,
    /// The newest burst of answers and new versions that Prefrontal told the
    /// person of; absent until there is one.
    #[serde(default)]
    review_notice: Value,
    // Older Prefrontals omit the capability; read as false so photos are
    // offered only where Prefrontal says this ask takes them.
    #[serde(default)]
    answer_photos: bool,
    answer: Option<String>,
    /// Older Prefrontals and text-only answers omit photo artifact ids.
    #[serde(default)]
    answer_artifact_ids: Vec<String>,
    /// Older Prefrontals and text-only answers omit photo pointers.
    #[serde(default)]
    answer_attachments: Vec<crate::model::Photo>,
    default_decision: Option<String>,
    /// Absent on a free-text ask.
    #[serde(default)]
    options: Vec<RawOption>,
    silence_policy: Option<RawSilence>,
    /// "form" for a form; a single question's kind otherwise.
    answer_kind: Option<String>,
    /// Omitted for revision 1. Null and zero are not valid revisions.
    revision: Option<u64>,
    reopenable: Option<bool>,
    #[serde(rename = "reopen_blocked")]
    reopen_blocked: Option<String>,
    previous: Option<Value>,
    /// A form's rounds of questions; absent on a single question.
    #[serde(default)]
    rounds: Vec<RawRound>,
    /// Absent while nobody has asked about the ask.
    #[serde(default)]
    thread: Vec<RawThreadEntry>,
    /// Set once the ask is answered or ended.
    answered_at_ms: Option<i64>,
    resolution: Option<String>,
    canceled_at: Option<i64>,
    /// Set when the ask's time to answer ran out and the agent went ahead
    /// with its default.
    auto_proceeded_at: Option<i64>,
    /// Where Prefrontal sent the ask: `desktop`, `phone` or `none`.
    deliver: Option<String>,
    /// Absent until Prefrontal pushes the ask, and from older Prefrontals.
    revision_deliver: Option<RawRevisionDeliver>,
    /// A head's hire or retire proposal; absent on every other ask, and from
    /// a Prefrontal older than proposals.
    hire_decision: Option<Value>,
    /// The person's mark while they keep the question for later; absent or
    /// null while they don't, and absent from Prefrontals older than
    /// keeping. Unlike the rest of the record, Prefrontal spells it with
    /// underscores.
    #[serde(rename = "kept_for_later")]
    kept_for_later: Option<Value>,
    /// Who has the ask when that isn't the person. Only a reply to a read that
    /// asked for it (`with_recipient`) has it.
    recipient: Option<Value>,
}

#[derive(Deserialize)]
struct RawThreadEntry {
    #[serde(flatten)]
    entry: ThreadEntry,
    /// Absent until Prefrontal decides where to push an agent's reply, from
    /// older Prefrontals, and always on the person's own entries.
    deliver: Option<String>,
}

/// When a thread entry reached the asking Alfonso's chat, or none when
/// Prefrontal doesn't say. A time this app can't read is logged and read as
/// not yet there, so the rest of the ask still reads.
pub(crate) fn delivered_ms<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<i64>, D::Error> {
    let value: Option<Value> = Option::deserialize(d)?;
    Ok(value.and_then(|value| {
        let ms = value.as_i64();
        if ms.is_none() {
            log_line!(
                "asks: passed over a thread entry's deliveredMs this app cannot read: {value}"
            );
        }
        ms
    }))
}

#[derive(Deserialize)]
struct RawRevisionDeliver {
    revision: u64,
    deliver: String,
}

#[derive(Deserialize)]
struct RawOption {
    label: String,
    #[serde(default)]
    recommended: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSilence {
    /// "block" waits for the person; "veto_window" applies the default at
    /// `wait_until` unless the person answers first.
    mode: String,
    wait_until: Option<i64>,
}

#[derive(Deserialize)]
struct RawRound {
    questions: Vec<Value>,
    /// What the round was answered with, by question id; absent while it is
    /// open.
    #[serde(default)]
    answers: HashMap<String, RawAnswered>,
}

#[derive(Deserialize)]
struct RawAnswered {
    /// "person", or "recommended" when the person left the question out.
    source: String,
    value: Value,
}

/// One question of a form. A question this app cannot read is kept as a
/// kind it does not know, so Prefrontal takes its recommendation, rather than
/// hiding the whole form.
fn question(value: &Value) -> Question {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let choices = || {
        value
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|option| {
                Some(Choice {
                    id: option.get("id")?.as_str()?.to_string(),
                    label: option.get("label")?.as_str()?.to_string(),
                    detail: option
                        .get("detail")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                })
            })
            .collect()
    };
    let kind = text("kind").unwrap_or_default();
    let number = |key: &str| value.get(key).and_then(Value::as_f64);
    let kind = match kind.as_str() {
        "single" => QuestionKind::Single(choices()),
        "multi" => QuestionKind::Multi(choices()),
        "text" => QuestionKind::Text,
        "long_text" => QuestionKind::LongText,
        "number" => match (number("min"), number("max")) {
            (Some(min), Some(max)) => QuestionKind::Number {
                min,
                max,
                integer: value.get("integer").and_then(Value::as_bool) == Some(true),
                step: number("step"),
                unit: text("unit"),
            },
            _ => QuestionKind::Unknown("number".into()),
        },
        _ => QuestionKind::Unknown(kind),
    };
    Question {
        id: text("id").unwrap_or_default(),
        title: text("title").unwrap_or_default(),
        subtitle: text("subtitle"),
        kind,
        recommended: value.get("recommended").cloned(),
    }
}

/// An ask's attachments that are files or links, each keeping its place
/// among all of them.
fn attachments(values: &[Value]) -> Vec<Attachment> {
    values
        .iter()
        .enumerate()
        .filter_map(|(index, value)| attachment(index, value))
        .collect()
}

/// An ask's reviews. One this app can't read is left out, so it can't hide the
/// question.
fn reviews(value: &Value) -> Vec<crate::model::AskReview> {
    let rows = value.as_array().map(Vec::as_slice).unwrap_or_default();
    rows.iter()
        .filter_map(|row| {
            let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
            Some(crate::model::AskReview {
                id: text("id")?,
                artifact: text("artifact"),
                answered_at: row.get("lastAgentReplyAtMs").and_then(Value::as_i64),
            })
        })
        .collect()
}

/// The attachment at `index` among an ask's, a file or a link; any other
/// kind is left out.
fn attachment(index: usize, value: &Value) -> Option<Attachment> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let what = match value.get("kind").and_then(Value::as_str)? {
        "file" => Attached::File {
            artifact: text("artifactId")?,
            mime: text("mime"),
            bytes: value.get("byteCount").and_then(Value::as_u64),
            source_path: text("sourcePath"),
            attached_at_ms: value.get("attachedAtMs").and_then(Value::as_i64),
            earlier: earlier_files(value),
        },
        "link" => Attached::Link {
            url: text("url")?,
            attached_at_ms: value.get("attachedAtMs").and_then(Value::as_i64),
        },
        _ => return None,
    };
    Some(Attachment {
        index,
        title: text("title").unwrap_or_default(),
        what,
    })
}

/// A malformed history entry must not hide the file the person can still read.
fn earlier_files(value: &Value) -> Vec<crate::model::FileVersion> {
    let Some(earlier) = value.get("earlier") else {
        // Unrevised attachments and older Prefrontals omit lineage.
        return Vec::new();
    };
    let Some(earlier) = earlier.as_array() else {
        log_line!("asks: skipped unreadable attachment history: expected a list");
        return Vec::new();
    };
    earlier
        .iter()
        .filter_map(|entry| match serde_json::from_value(entry.clone()) {
            Ok(version) => Some(version),
            Err(error) => {
                log_line!("asks: skipped unreadable earlier file: {error}");
                None
            }
        })
        .collect()
}

/// A form's open round and its earlier answers, from its rounds.
fn form(raw: &RawAsk) -> Option<Form> {
    if raw.answer_kind.as_deref() != Some("form") && raw.rounds.is_empty() {
        return None;
    }
    let (open, earlier) = match raw.rounds.split_last() {
        Some((last, earlier)) if last.answers.is_empty() => (Some(last), earlier),
        _ => (None, raw.rounds.as_slice()),
    };
    let earlier = earlier
        .iter()
        .flat_map(|round| {
            round.questions.iter().filter_map(|value| {
                let question = question(value);
                let answer = round.answers.get(&question.id)?;
                let answered = Answered {
                    value: answer.value.clone(),
                    recommended: answer.source == "recommended",
                };
                Some((question, answered))
            })
        })
        .collect();
    Some(Form {
        revision: raw.revision.unwrap_or(1),
        questions: open
            .map(|round| round.questions.iter().map(question).collect())
            .unwrap_or_default(),
        earlier,
    })
}

/// Who has an ask instead of the person. Of a kind that this app doesn't know it
/// still says that it isn't the person, so that reads as a Fonso without a name.
fn recipient(value: &Value) -> Recipient {
    let text = |key: &str| {
        let text = value.get(key).and_then(Value::as_str);
        text.filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
    };
    if value.get("kind").and_then(Value::as_str) != Some("agent") {
        log_line!("asks: an ask is with a recipient of a kind this app doesn't know");
        return Recipient::default();
    }
    Recipient {
        agent: text("agentId"),
        name: text("name"),
    }
}

fn pending_ask(raw: RawAsk) -> Pending {
    let deadline = raw
        .silence_policy
        .as_ref()
        .filter(|s| s.mode == "veto_window")
        .and_then(|s| s.wait_until);
    let form = form(&raw);
    let (thread, reply_deliver) = raw
        .thread
        .into_iter()
        .map(|raw| {
            let deliver = raw
                .deliver
                .as_deref()
                .and_then(super::delivery::Deliver::of);
            (raw.entry, deliver)
        })
        .unzip();
    let settled = raw.answered_at_ms.is_some()
        || raw.resolution.is_some()
        || raw.canceled_at.is_some()
        || raw.auto_proceeded_at.is_some();
    let recipient = raw.recipient.as_ref().map(recipient);
    let hire = raw.hire_decision.as_ref().and_then(super::hire::decision);
    let kept = raw
        .kept_for_later
        .as_ref()
        .and_then(super::ask_keep::kept_for_later);
    Pending {
        ask: Ask {
            id: raw.request_id,
            agent: String::new(),
            // This read returns questions only; approvals are not among them.
            kind: AskKind::Ask,
            recipient: recipient.clone(),
            at: raw.asked_at,
            expires: deadline,
            q: raw.title.unwrap_or(raw.question),
            will: None,
            machine: None,
            context: raw.context,
            why: raw.why_it_matters,
            scope: raw.scope,
            attachments: attachments(&raw.attachments),
            reviews: reviews(&raw.reviews),
            answer_photos: raw.answer_photos,
            answer: raw.answer,
            answer_artifact_ids: raw.answer_artifact_ids,
            answer_attachments: raw.answer_attachments,
            options: raw
                .options
                .into_iter()
                .map(|option| AskOption {
                    label: option.label,
                    grant: false,
                    rec: option.recommended,
                    id: None,
                    danger: false,
                    detail: None,
                })
                .collect(),
            default: raw.default_decision,
            form,
            thread,
            facts: Vec::new(),
            author_texts: Vec::new(),
            laid_out: Default::default(),
            approval: None,
            label: None,
            secret: None,
            vault: None,
            hire,
            kept,
            reopening: super::ask_reopen::History {
                revision: raw.revision,
                reopenable: raw.reopenable,
                blocked: raw.reopen_blocked,
                previous: raw
                    .previous
                    .as_ref()
                    .and_then(super::ask_reopen::Previous::read)
                    .map(Box::new),
            },
        },
        hire_decision: raw.hire_decision.map(Arc::new),
        asker_session: raw.asker_session_id,
        asker_agent: raw.asker_agent_id,
        head_agent: raw.head_agent_id,
        settled: settled || recipient.is_some(),
        deliver: raw
            .deliver
            .as_deref()
            .and_then(super::delivery::Deliver::of),
        revision: raw.revision.unwrap_or(1),
        reply_deliver,
        revision_deliver: raw.revision_deliver.and_then(|decided| {
            Some((
                decided.revision,
                super::delivery::Deliver::of(&decided.deliver)?,
            ))
        }),
        review_notice: ReviewNotice::of(&raw.review_notice),
    }
}

/// One ask of a read or a notice, or a line saying why it cannot be read.
fn row(value: Value) -> Result<Pending, String> {
    let id = value
        .get("requestID")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_string();
    if value.get("hireDecision").is_some_and(Value::is_object)
        && value.get("revision").is_some_and(Value::is_null)
    {
        return Err(format!("ask {id}: a proposal revision must not be null"));
    }
    if value
        .get("hireDecision")
        .is_none_or(|hire| !hire.is_object())
        && value
            .get("revision")
            .is_some_and(|v| v.is_null() || v.as_u64() == Some(0))
    {
        return Err(format!("ask {id}: expected a positive revision"));
    }
    serde_json::from_value::<RawAsk>(value)
        .map(pending_ask)
        .map_err(|error| format!("ask {id}: {error}"))
}

/// An ask in an `ask.get` success body that doesn't wait for the person: with how
/// it ended, or that another Fonso has it. `None` when prefrontal no longer keeps
/// the ask: it answers a pruned ask with a null result rather than a refusal. A
/// prefrontal that doesn't know `with_recipient` also answers so when another Fonso
/// has the ask, and nothing tells the two apart.
pub fn closed(body: &[u8]) -> Result<Option<(Ask, Closing)>, String> {
    let value: Value =
        super::decode(body).map_err(|error| format!("an ask this app cannot read: {error}"))?;
    if value.is_null() {
        return Ok(None);
    }
    let raw: RawAsk = serde_json::from_value(value).map_err(|error| format!("ask: {error}"))?;
    // The order prefrontal's own list reads them in: an answer first, so an
    // ask answered and later cancelled still reads as answered.
    let closing = match (raw.answered_at_ms, raw.canceled_at, raw.auto_proceeded_at) {
        (Some(at), _, _) => Closing::Answered {
            at,
            // Prefrontal sets the resolution only once the agent has the
            // answer.
            delivered: raw.resolution.is_some(),
        },
        (None, Some(at), _) if raw.resolution.as_deref() == Some("dismissed") => {
            // The dismissal's note is stored where an answer would be.
            Closing::Dismissed {
                at,
                note: raw.answer.clone(),
            }
        }
        (None, Some(at), _) => Closing::Cancelled {
            at,
            cause: raw.resolution.clone(),
        },
        (None, None, Some(at)) => Closing::Proceeded {
            at,
            with: raw.default_decision.clone(),
        },
        (None, None, None) if raw.recipient.is_some() => Closing::WithFonso,
        (None, None, None) => {
            return Err(format!("ask {} has not closed", raw.request_id));
        }
    };
    let mut ask = pending_ask(raw).ask;
    // Only an answer is an answer; a dismissal's note is kept on its closing.
    if !matches!(closing, Closing::Answered { .. }) {
        ask.answer = None;
    }
    Ok(Some((ask, closing)))
}

/// Closed ask `row` of `agent`'s, as far as its row in the Alfonso's details
/// tells: its question, the answer the person gave, and how it ended, in
/// the list's own words. The list names a cancelled ask `dismissed` and one
/// that went ahead on silence `expired`, so until the ask is read whole
/// ([`get`]) those read as a dismissal and as going ahead without saying
/// with what. A word this app doesn't know reads as a cancellation.
pub fn listed_closed(agent: &str, row: &ClosedAsk) -> (Ask, Closing) {
    let at = row.closed_at;
    let closing = match row.outcome.as_str() {
        "answered" => Closing::Answered {
            at,
            delivered: true,
        },
        "dismissed" => Closing::Dismissed { at, note: None },
        "expired" => Closing::Proceeded { at, with: None },
        WITH_FONSO => Closing::WithFonso,
        _ => Closing::Cancelled { at, cause: None },
    };
    let ask = Ask {
        id: row.id.clone(),
        agent: agent.to_string(),
        kind: AskKind::Ask,
        // The row doesn't say. The read of the ask does.
        recipient: None,
        // When it was asked isn't in the row; the dialog of a closed ask
        // says when it closed instead.
        at,
        expires: None,
        q: row.question.clone(),
        will: None,
        machine: None,
        context: None,
        why: None,
        scope: None,
        attachments: Vec::new(),
        reviews: Vec::new(),
        answer_photos: false,
        answer: row
            .answer
            .clone()
            .filter(|_| matches!(closing, Closing::Answered { .. })),
        answer_artifact_ids: Vec::new(),
        answer_attachments: Vec::new(),
        options: Vec::new(),
        default: None,
        form: None,
        thread: Vec::new(),
        facts: Vec::new(),
        author_texts: Vec::new(),
        laid_out: Default::default(),
        approval: None,
        label: None,
        secret: None,
        vault: None,
        hire: None,
        // The closed list doesn't say, and a closed question is no longer
        // kept for anything.
        kept: None,
        reopening: super::ask_reopen::History {
            revision: row.revision,
            reopenable: row.reopenable,
            blocked: row.reopen_blocked.clone(),
            previous: None,
        },
    };
    (ask, closing)
}

/// The params of an `ask.get` of an ask that anybody may have. `with_recipient`
/// has the answer say who has the ask when that is another Fonso. A prefrontal
/// older than that member passes it over and answers null for such an ask.
pub(super) fn get_params(id: &str) -> Value {
    serde_json::json!({ "requestID": id, "with_recipient": true })
}

/// Reads ask `id` whole, as [`closed`] reads it, or says why it couldn't be
/// read, from the computer `conn` reaches: the one that listed the ask.
pub async fn get(conn: &super::conn::Conn, id: &str) -> Result<Option<(Ask, Closing)>, String> {
    let params = get_params(id);
    match conn.call(Op::CoreAskGet, &params, call_options()).await {
        Ok(bytes) => closed(&bytes),
        Err(error) => Err(describe_core(&error, "this ask", false)),
    }
}

/// Looks for an open question on its Fonso's current computer. A missing
/// or ended question cannot accept an answer there either.
pub async fn get_open(conn: &super::conn::Conn, id: &str) -> Result<Option<Pending>, String> {
    let params = get_params(id);
    let value: Value = match conn.call(Op::CoreAskGet, &params, call_options()).await {
        Ok(bytes) => super::decode(&bytes).map_err(|error| error.to_string())?,
        Err(subc_client_rs::CallError::Module(error))
            if super::change_move::record_missing(&error.code) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(describe_core(&error, "this ask", false)),
    };
    open_record(value)
}

/// Decodes the open case of `ask.get`, which shares its row shape with the list.
pub fn open_reply(body: &[u8]) -> Result<Option<Pending>, String> {
    open_record(super::decode(body).map_err(|error| error.to_string())?)
}

pub enum Record {
    Open(Box<Pending>),
    Closed(Box<(Ask, Closing)>),
    Missing,
}

/// A point read can go either way after a write. Read both cases from the same reply.
pub async fn get_record(conn: &super::conn::Conn, id: &str) -> Result<Record, String> {
    match conn
        .call(Op::CoreAskGet, &get_params(id), call_options())
        .await
    {
        Ok(bytes) => {
            if let Some(row) = open_reply(&bytes)? {
                if row.ask.id != id {
                    return Err("The computer answered with a different question.".into());
                }
                Ok(Record::Open(Box::new(row)))
            } else {
                Ok(closed(&bytes)?
                    .map_or(Record::Missing, |record| Record::Closed(Box::new(record))))
            }
        }
        Err(subc_client_rs::CallError::Module(error))
            if super::change_move::record_missing(&error.code) =>
        {
            Ok(Record::Missing)
        }
        Err(error) => Err(describe_core(&error, "this ask", false)),
    }
}

fn open_record(value: Value) -> Result<Option<Pending>, String> {
    if value.is_null()
        || (value.get("ok").and_then(Value::as_bool) == Some(false)
            && value
                .get("code")
                .and_then(Value::as_str)
                .is_some_and(super::change_move::record_missing))
    {
        return Ok(None);
    }
    row(value).map(|row| (!row.settled).then_some(row))
}

/// The asks in an `ask.list_pending_for_user` success body, and a line for
/// each one this app could not read.
pub fn pending(body: &[u8]) -> Result<(Vec<Pending>, Vec<String>), String> {
    let rows: Vec<Value> =
        super::decode(body).map_err(|error| format!("asks this app cannot read: {error}"))?;
    let mut asks = Vec::new();
    let mut unreadable = Vec::new();
    for value in rows {
        match row(value) {
            Ok(ask) => asks.push(ask),
            Err(line) => unreadable.push(line),
        }
    }
    Ok((asks, unreadable))
}

/// A full read for the watch. Each record carries where in Prefrontal's change
/// feed the read observed it; they share one point, which the read stands at.
fn full(body: &[u8]) -> Result<Update<Pending>, String> {
    let rows: Vec<Value> =
        super::decode(body).map_err(|error| format!("asks this app cannot read: {error}"))?;
    let at = rows
        .first()
        .and_then(|row| serde_json::from_value::<Point>(row.get("asOf")?.clone()).ok());
    let (asks, unreadable) = pending(body)?;
    for line in unreadable {
        log_line!("asks: skipped {line}");
    }
    Ok(Update::All { rows: asks, at })
}

/// Prefrontal’s watch of the asks waiting on the person, for
/// [`super::snapshot::follow`].
pub fn source() -> Source<Pending> {
    Source {
        label: "asks",
        what: "the asks",
        watch: Op::CoreAsksWatch,
        read: Op::CoreAsksPending,
        full,
        row,
        key: "requestID",
    }
}

/* ------------------------------------------------------------- actions */

/// Why Prefrontal did not take an action, in words for the person, with a
/// reason for each form question it refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub reason: String,
    pub move_refusal: Option<Box<super::change_move::Refusal>>,
    /// The computer didn't know the ask. It may have moved with its Fonso.
    pub missing: bool,
    pub questions: Vec<(String, String)>,
    /// The ask is closed: answered first by someone else, dismissed or gone.
    pub closed: bool,
    /// The ask call left without an answer; only an explicit retry may send
    /// its frozen params again, because Prefrontal may already have taken them.
    pub maybe_sent: bool,
    /// Prefrontal answered this attempt. That need not settle an earlier one.
    pub answered: bool,
    /// The ask changed after the person saw it: the answer named an older
    /// revision. The ask stays open, and its current version is the one to
    /// answer.
    pub revised: bool,
    /// The computer doesn't offer the operation, so it can't check the
    /// revision: nothing was written and the ask stays open. The reason
    /// names this computer; for a paired one the caller names it instead
    /// ([`dismiss_needs_update`]).
    pub needs_update: bool,
    /// Prefrontal couldn't take it for now: nothing was taken, and the same
    /// request can go through later. The rule is the one a room's post
    /// waits by ([`unsent::wait_for`]).
    pub wait: Option<Wait>,
}

impl Refused {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            move_refusal: None,
            missing: false,
            questions: Vec::new(),
            closed: false,
            maybe_sent: false,
            answered: false,
            revised: false,
            needs_update: false,
            wait: None,
        }
    }

    /// An answer that named a revision older than the ask's current one.
    fn revised() -> Self {
        Self {
            revised: true,
            ..Self::new(REVISED)
        }
    }
}

/// A reply that may carry Prefrontal's refusal:
/// `{ok: false, code, error, errors}`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    ok: Option<bool>,
    #[serde(default)]
    already_answered: bool,
    code: Option<String>,
    error: Option<String>,
    detail: Option<Value>,
    #[serde(default)]
    errors: Vec<RawQuestionError>,
    /// The thread, in a reply to a question about the ask.
    thread: Option<Vec<ThreadEntry>>,
    /// The ask as Prefrontal holds it, which a refused answer carries back.
    /// Read only for its `answeredAt` ([`taken`]).
    request: Option<Value>,
}

#[derive(Deserialize)]
struct RawQuestionError {
    question_id: Option<String>,
    reason: String,
}

pub const NO_LONGER_OPEN: &str = "This ask is no longer open.";

/// A refusal's code in words for the person.
fn refusal(code: &str, error: Option<&str>, detail: Option<&Value>) -> Refused {
    let closed = |reason: &str| Refused {
        closed: true,
        answered: true,
        ..Refused::new(reason)
    };
    match code {
        "ask_revised" => Refused::revised(),
        "conflict" => closed("Someone already answered this ask differently."),
        "already_answered" => closed("This ask is already answered."),
        "already_resolved" | "canceled" => closed("This ask has already ended."),
        code if super::change_move::record_missing(code) => Refused {
            missing: true,
            ..closed(NO_LONGER_OPEN)
        },
        "ask_not_open" => closed(NO_LONGER_OPEN),
        "option_removed" => Refused::new("That option was taken off the ask. Pick another."),
        "invalid_answers" => {
            Refused::new("Some answers can\u{2019}t be sent. Fix the ones marked above.")
        }
        "answer_not_persisted" => Refused::new(concat!(
            crate::module_name!(PREFRONTAL),
            " could not save the answer. Try again."
        )),
        "attachment_not_image" => Refused::new("Only photos can be attached here."),
        "attachments_not_supported_for_ask" => Refused::new("This ask does not take photos."),
        "ask_answer_authority_required" => {
            Refused::new("Photos can only be attached from your own signed-in device.")
        }
        "invalid_request" if error.is_some_and(|text| text.contains("four photos")) => {
            Refused::new("An answer or question carries up to four photos.")
        }
        // A reply to a declined hire proposal that Prefrontal won't take. The
        // app sends one only with Decline and only within the length
        // Prefrontal allows, so this comes only when Prefrontal's rule for a
        // reply differs from the app's.
        "invalid_request" if error.is_some_and(|text| text.starts_with("A reply goes only")) => {
            Refused::new(
                "Your reply wasn\u{2019}t taken, so nothing was declined. A reply is plain text \
                 of up to 2,000 characters.",
            )
        }
        // The picks on a Catalog persona's hire card. The card sends an
        // approval only once each list has its picks, so these come only
        // when Prefrontal's lists differ from the ones the card shows.
        "hire_catalog_pick_required" => {
            Refused::new("Choose the required install options before you approve this hire.")
        }
        "hire_catalog_pick_invalid" => {
            Refused::new("Those choices don\u{2019}t match the options on this hire card.")
        }
        "attachment_unknown" => {
            Refused::new("A photo upload is no longer available. Attach it again.")
        }
        "attachment_incomplete" => {
            Refused::new("A photo has not finished uploading. Try sending again.")
        }
        "attachment_expired" => Refused::new("A photo upload has expired. Attach it again."),
        "attachment_consumed" => Refused::new("A photo upload was already used. Attach it again."),
        _ => Refused {
            move_refusal: super::change_move::Refusal::from_code(code, detail).map(Box::new),
            ..Refused::new(super::refusal_words(
                detail,
                "This computer refused the answer.",
            ))
        },
    }
}

/// A question's refusal reason in words for the person.
fn question_reason(reason: &str) -> String {
    match reason {
        "not_an_option" => "Pick one of the options.".into(),
        "duplicate_option" => "Each option can be picked once.".into(),
        "off_step" => "Use one of the steps the question allows.".into(),
        "out_of_range" | "below_min" | "above_max" => {
            "The number is outside the allowed range.".into()
        }
        "not_an_integer" => "Use a whole number.".into(),
        "too_long" => "The answer is too long.".into(),
        "wrong_type" => "This answer has the wrong form.".into(),
        "own_answer_empty" => "Write your answer in your own words, or pick an option.".into(),
        "own_answer_too_long" => "Your own words take at most 200 characters.".into(),
        "own_answer_repeated" => "Only one answer in your own words fits here.".into(),
        "unknown_question" => "The form has no such question.".into(),
        other => {
            log_line!("prefrontal refused an answer field: reason={other:?}");
            "This answer was not taken.".into()
        }
    }
}

/// Reads a reply: `Ok` with the thread it carries when Prefrontal took
/// the action.
fn taken(op: Op, body: &[u8]) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    taken_for(op, body, false)
}

fn taken_for(op: Op, body: &[u8], proposal: bool) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    // Nothing in a reply this app can't read says that the question wasn't
    // taken, and a second one would stand in the thread beside it.
    let unreadable = |reason| Refused {
        maybe_sent: proposal || op == Op::CoreAskClarify,
        ..Refused::new(reason)
    };
    let reply: Reply = super::decode(body).map_err(|error| {
        log_line!("prefrontal {}: unreadable reply: {error}", op.name());
        unreadable("A reply this app cannot read.")
    })?;
    if reply.ok == Some(true) || reply.already_answered {
        return Ok(reply.thread);
    }
    if let Some(code) = reply
        .code
        .as_deref()
        .filter(|code| !proposal || !code.trim().is_empty())
    {
        super::log_write_refusal_parts(
            "prefrontal",
            op.name(),
            code,
            reply.error.as_deref().unwrap_or_default(),
            reply.detail.as_ref(),
        );
        // Prefrontal long sent `conflict` both for an ask already answered and
        // for an answer naming an older revision of one still open; the ask it
        // carries back tells them apart, since only an answered one has an
        // `answeredAt` (an open one leaves it out). Newer Prefrontals send
        // `ask_revised` for the second.
        let unanswered = reply
            .request
            .as_ref()
            .is_some_and(|request| request.get("answeredAt").is_none_or(Value::is_null));
        let mut refused = if !proposal && code == "conflict" && unanswered {
            Refused::revised()
        } else {
            answer_refusal(
                code,
                reply.error.as_deref(),
                reply.detail.as_ref(),
                proposal,
            )
        };
        if refused.move_refusal.is_none() {
            refused.wait = unsent::refused_for_now(
                &refused.reason,
                super::asked_to_wait_in(reply.detail.as_ref()),
            );
        }
        refused.questions = reply
            .errors
            .into_iter()
            .filter_map(|error| Some((error.question_id?, question_reason(&error.reason))))
            .collect();
        return Err(refused);
    }
    // A question about an ask answers with its thread and no `ok`.
    match (reply.ok, reply.thread) {
        (None, Some(thread)) => Ok(Some(thread)),
        _ => Err(unreadable(concat!(
            crate::module_name!(PREFRONTAL),
            " did not take it."
        ))),
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The params answering ask `id` with `answer`, an option's label or the
/// person's own words, at `at`.
pub fn answer_params(id: &str, answer: &str, at: i64) -> Value {
    serde_json::json!({ "answer": answer, "answeredAt": at, "requestID": id })
}

/// A choice or a written answer to the question the person reviewed.
/// The Fonso may revise the question while the answer's photos upload.
pub fn checked_answer_params(id: &str, answer: &str, revision: u64, at: i64) -> Value {
    let mut params = answer_params(id, answer, at);
    params["expectedRevision"] = revision.into();
    params
}

/// The params answering form `id` at `revision` with `answers`, a value per
/// question id. A question left out takes its recommendation.
pub fn form_params(
    id: &str,
    answers: &serde_json::Map<String, Value>,
    revision: u64,
    at: i64,
) -> Value {
    serde_json::json!({ "answers": answers, "answeredAt": at, "expectedRevision": revision, "requestID": id })
}

pub fn clarify_params(id: &str, text: &str, at: i64) -> Value {
    serde_json::json!({ "atMs": at, "requestID": id, "requestText": text })
}

/// One committed upload in an answer or question, in the person's order.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PhotoUpload {
    pub attachment_id: String,
    pub filename: String,
}

/// Adds committed photos to any answer shape, including a form.
pub fn with_photos(mut params: Value, photos: &[PhotoUpload]) -> Value {
    if !photos.is_empty() {
        params["attachments"] = serde_json::to_value(photos).expect("photo references serialize");
    }
    params.sort_all_objects();
    params
}

/// A send's snapshot, kept for an explicit retry only when no answer came
/// back. Upload progress can outlive a definite refusal without freezing it.
#[derive(Clone, Debug, PartialEq)]
pub struct PhotoSend {
    pub op: Op,
    pub params: Value,
    pub files: Vec<crate::attachments::Staged>,
    pub uploads: Vec<super::outbox::Upload>,
    /// Upload ids and an unanswered request belong to the same computer.
    pub computer: Option<String>,
    /// Set after uploads finish, immediately before the ask call, so a
    /// stopped task cannot mistake an upload failure for an uncertain ask.
    pub call_started: bool,
}

impl PhotoSend {
    pub fn new(op: Op, params: Value, files: Vec<crate::attachments::Staged>) -> Self {
        Self {
            op,
            params,
            uploads: vec![super::outbox::Upload::NotDone; files.len()],
            files,
            computer: None,
            call_started: false,
        }
    }

    /// Uploads first with the chat uploader. Nothing retries here: even an
    /// uncertain reply returns to the person before another send can happen.
    pub async fn deliver(
        &mut self,
        write: super::conn::Write,
    ) -> Result<Option<Vec<ThreadEntry>>, Refused> {
        self.deliver_with_options(write, call_options()).await
    }

    pub async fn deliver_with_options(
        &mut self,
        write: super::conn::Write,
        options: subc_client_rs::CallOptions,
    ) -> Result<Option<Vec<ThreadEntry>>, Refused> {
        self.deliver_with(
            |file, earlier| {
                super::upload::upload(write.clone(), file.name, file.mime, file.bytes, earlier)
            },
            |op, params| {
                let write = write.clone();
                async move { send_outcome(op, write.call(op, &params, options).await) }
            },
        )
        .await
    }

    /// Runs the same delivery with supplied calls, so tests can observe the
    /// order, committed references and exact retried request without a daemon.
    pub async fn deliver_with<U, S>(
        &mut self,
        mut upload: impl FnMut(crate::attachments::Staged, Option<super::upload::Started>) -> U,
        send: impl FnOnce(Op, Value) -> S,
    ) -> Result<Option<Vec<ThreadEntry>>, Refused>
    where
        U: Future<Output = Result<String, (super::upload::Failed, Option<super::upload::Started>)>>,
        S: Future<Output = Result<Option<Vec<ThreadEntry>>, Refused>>,
    {
        use super::outbox::Upload;
        for (file, progress) in self.files.iter().zip(&mut self.uploads) {
            let earlier = match progress {
                Upload::Done(_) => continue,
                Upload::Begun(started) => Some(started.clone()),
                _ => None,
            };
            match upload(file.clone(), earlier).await {
                Ok(id) => *progress = Upload::Done(id),
                Err((failed, started)) => {
                    *progress = started.map_or(Upload::NotDone, Upload::Begun);
                    return Err(not_uploaded(failed));
                }
            }
        }
        let photos = self
            .files
            .iter()
            .zip(&self.uploads)
            .map(|(file, progress)| {
                let Upload::Done(id) = progress else {
                    unreachable!("all uploads committed")
                };
                PhotoUpload {
                    attachment_id: id.clone(),
                    filename: file.name.clone(),
                }
            })
            .collect::<Vec<_>>();
        self.params = with_photos(self.params.clone(), &photos);
        self.call_started = true;
        send(self.op, self.params.clone()).await
    }
}

/// Why a send whose photo couldn't be uploaded didn't go. The question or
/// answer itself hadn't left, so whatever became of the upload, nothing of
/// it was taken.
fn not_uploaded(failed: super::upload::Failed) -> Refused {
    let wait = failed.waits.map(|unreachable| Wait {
        // A step the module itself refused for now names the file; what it
        // means is that the module was busy.
        reason: match &failed.for_now {
            Some(_) => super::BUSY_WRITE.into(),
            None => failed.reason.clone(),
        },
        unreachable,
        retry_after: failed.for_now.as_ref().and_then(|for_now| for_now.named),
    });
    Refused {
        wait,
        ..Refused::new(failed.reason)
    }
}

pub fn dismiss_params(id: &str, at: i64) -> Value {
    serde_json::json!({ "at": at, "requestID": id })
}

/// The params of `ask.resolve_user_ask_checked`, dismissing ask `id` only
/// while it is still at `revision`, the one the person saw when they pressed.
pub fn checked_dismiss_params(id: &str, revision: u64, at: i64) -> Value {
    let mut params = dismiss_params(id, at);
    params["expectedRevision"] = revision.into();
    params
}

/// Why a Dismiss wasn't sent on: `computer`, by its shown name or this
/// computer when none, predates the checked dismissal.
pub fn dismiss_needs_update(computer: Option<&str>) -> String {
    format!(
        "{} needs an update before it can dismiss this question safely. The question stays \
         open.",
        computer.unwrap_or("This computer")
    )
}

/// Sends `params` as `op` and reads the reply: the ask's thread when Prefrontal
/// took it and its reply carries one, or why Prefrontal did not take it. A
/// refusal is logged.
pub async fn send(
    consumer: &SubcConsumer,
    op: Op,
    params: Value,
) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    let (target, identity, body) = request(op, &params);
    let result = send_outcome(
        op,
        super::call(consumer, target, identity, body, call_options()).await,
    );
    if let Err(refused) = &result {
        let ask = params["requestID"].as_str().unwrap_or("an ask");
        log_line!("asks: {ask}: {}", refused.reason);
    }
    result
}

/// Distinguishes a Prefrontal refusal from an ask that may already have
/// arrived. ERROR frames are not success bodies and never pass
/// through `decode`.
pub fn send_outcome(
    op: Op,
    result: Result<Vec<u8>, subc_client_rs::CallError>,
) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    send_outcome_for(op, result, false)
}

/// Why an answer to, or a Dismiss of, a question the agent has updated since
/// was refused. The phone apps say the same. It doesn't ask for the answer
/// again: that may still fit, for example when only an attached file is new.
pub const REVISED: &str = "This question was updated. Please look at it again.";

pub(super) fn proposal_answer_outcome(
    result: Result<Vec<u8>, subc_client_rs::CallError>,
) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    send_outcome_for(Op::CoreAskAnswer, result, true)
}

fn send_outcome_for(
    op: Op,
    result: Result<Vec<u8>, subc_client_rs::CallError>,
    proposal: bool,
) -> Result<Option<Vec<ThreadEntry>>, Refused> {
    use subc_client_rs::CallError;
    match result {
        Ok(bytes) => {
            let reply = if proposal {
                taken_for(op, &bytes, true)
            } else {
                taken(op, &bytes)
            };
            reply.map_err(|mut refused| {
                refused.answered = !refused.maybe_sent;
                refused
            })
        }
        Err(error) if op == Op::CoreAskClarify && super::copy_refused::carrier_wait(&error) => {
            let reason = super::out_of_reach("prefrontal", &error);
            Err(Refused {
                wait: Some(unsent::Wait {
                    reason: reason.clone(),
                    unreachable: true,
                    retry_after: None,
                }),
                ..Refused::new(reason)
            })
        }
        Err(CallError::Module(error)) => {
            super::log_write_refusal("prefrontal", op.name(), &error);
            let mut refused = answer_refusal(
                &error.code,
                Some(&error.message),
                error.detail.as_ref(),
                proposal,
            );
            refused.maybe_sent = proposal && error.code.trim().is_empty();
            refused.answered = !refused.maybe_sent;
            // The transport already waited through the freeze. A later
            // press must use the destination shown when it is made.
            if refused.move_refusal.is_none() {
                refused.wait = unsent::refused_for_now(
                    &refused.reason,
                    super::asked_to_wait_in(error.detail.as_ref()),
                );
            }
            // An older computer refuses the checked Dismiss as unknown. It
            // wrote nothing; the question stays open until it is updated.
            if op == Op::CoreAskDismissChecked && super::not_offered(&error.code) {
                refused.reason = dismiss_needs_update(None);
                refused.needs_update = true;
            }
            Err(refused)
        }
        Err(error) if super::maybe_sent(&error) => {
            let mut refused = Refused::new(super::out_of_reach("prefrontal", &error));
            refused.maybe_sent = true;
            Err(refused)
        }
        Err(error) => {
            let reason = super::out_of_reach("prefrontal", &error);
            Err(Refused {
                wait: unsent::wait_for(&error, &reason),
                ..Refused::new(reason)
            })
        }
    }
}

fn answer_refusal(
    code: &str,
    error: Option<&str>,
    detail: Option<&Value>,
    proposal: bool,
) -> Refused {
    let code = if proposal && code == "proposal_not_open" {
        "ask_not_open"
    } else {
        code
    };
    refusal(code, error, detail)
}

#[cfg(test)]
mod dismiss_checked_tests;

#[cfg(test)]
mod recipient_tests;
#[cfg(test)]
mod review_news_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::snapshot::{Notice, notice};

    #[test]
    fn asks_attachment_revisions_decode_tagged_watch_list_and_get_shapes() {
        for (file, counts) in [
            (
                fixture!(
                    "phone-watch-vectors-v1/ask.watch_pending_for_user/attachment-revised-twice.json"
                ),
                vec![2],
            ),
            (
                fixture!(
                    "phone-watch-vectors-v1/ask.watch_pending_for_user/attachment-partially-revised.json"
                ),
                vec![1, 0],
            ),
            // The file's bytes changed once and then only its title did:
            // Prefrontal keeps one earlier version, not a copy of the
            // same bytes.
            (
                fixture!(
                    "phone-watch-vectors-v1/ask.watch_pending_for_user/attachment-byte-change-then-retitle.json"
                ),
                vec![1],
            ),
        ] {
            let vector: Value = serde_json::from_str(file).unwrap();
            let Notice::Changes(Update::Changes { changed, .. }) =
                notice(file.as_bytes(), "requestID", row).unwrap().0
            else {
                panic!("a changes notice")
            };
            let ask = &changed[0].0.ask;
            assert_eq!(ask.attachments.len(), counts.len());
            for (attachment, count) in ask.attachments.iter().zip(counts) {
                let Attached::File {
                    earlier,
                    attached_at_ms,
                    ..
                } = &attachment.what
                else {
                    panic!("file")
                };
                assert_eq!(earlier.len(), count);
                // The current file is dated too, so the reader can date it.
                assert_eq!(*attached_at_ms, Some(1700000000000));
                for (index, version) in earlier.iter().enumerate() {
                    assert_eq!(version.artifact, format!("art_{:016}", index + 1));
                    assert_eq!(version.byte_count, 10);
                    assert_eq!(version.attached_at_ms, Some(1700000000000));
                    assert_eq!(
                        version.sha256,
                        Some(if index == 0 { "a" } else { "b" }.repeat(64))
                    );
                }
            }
            let raw = vector["changed"][0]["row"].clone();
            // The watch is bare; list and get replies use the result envelope.
            let (listed, unreadable) =
                pending(&body(&serde_json::json!({"result": [raw.clone()]}))).unwrap();
            assert!(unreadable.is_empty());
            assert_eq!(listed[0].ask.attachments, ask.attachments);
            let got: Value =
                super::super::decode(&body(&serde_json::json!({"result": raw}))).unwrap();
            assert_eq!(row(got).unwrap().ask.attachments, ask.attachments);
        }
    }

    #[test]
    fn asks_unreadable_earlier_files_are_skipped_without_hiding_the_attachment() {
        let file = serde_json::json!({"kind": "file", "artifactId": "current", "earlier": [
            {"artifactId": "before", "byteCount": 4},
            {"artifactId": "bad"},
            {"artifactId": "also-bad", "byteCount": 3, "attachedAtMs": "yesterday"},
            {"artifactId": "after", "byteCount": 6}
        ]});
        let kept = attachment(0, &file).unwrap();
        let Attached::File {
            artifact, earlier, ..
        } = kept.what
        else {
            panic!("file")
        };
        assert_eq!(artifact, "current");
        assert_eq!(
            earlier
                .iter()
                .map(|v| v.artifact.as_str())
                .collect::<Vec<_>>(),
            ["before", "after"]
        );
        assert!(
            earlier
                .iter()
                .all(|v| v.sha256.is_none() && v.attached_at_ms.is_none())
        );
    }

    #[test]
    fn ask_photos_take_the_recorded_sizes_and_leave_out_impossible_ones() {
        let vector = exchange(fixture!(
            "ask-attachments-v1-picture-size/ask-read-both.json"
        ));
        let raw: Value = super::super::decode(&body(&vector["reply"])).unwrap();
        let ask = row(raw.clone()).unwrap().ask;
        let sizes = |photos: &[crate::model::Photo]| {
            let sizes = photos.iter().map(crate::model::Photo::pixels);
            sizes.collect::<Vec<_>>()
        };
        assert_eq!(
            sizes(&ask.answer_attachments),
            [Some((8, 5)), Some((7, 12))],
            "the photo is measured as it is shown, turned"
        );
        assert_eq!(sizes(&ask.thread[0].attachments), [Some((9, 4))]);

        for (width, height) in [
            (serde_json::json!(9), Value::Null),
            (0.into(), 4.into()),
            (9.into(), 0.into()),
            (65_537.into(), 4.into()),
            (40_000.into(), 40_000.into()),
            (5_000_000_000_u64.into(), 4.into()),
            ((-9).into(), 4.into()),
            ("9".into(), 4.into()),
        ] {
            let mut odd = raw.clone();
            let photo = &mut odd["thread"][0]["attachments"][0];
            (photo["width"], photo["height"]) = (width.clone(), height.clone());
            let ask = row(odd).unwrap().ask;
            let size = ask.thread[0].attachments[0].pixels();
            assert_eq!(size, None, "{width} by {height}");
        }

        // The attachments of the question are the same pointers: a picture
        // with a broken header, or one too large, comes without a size.
        let vector = exchange(fixture!(
            "ask-attachments-v1-picture-size/ask-read-pictures.json"
        ));
        let raw: Value = super::super::decode(&body(&vector["reply"])).unwrap();
        let photos: Vec<crate::model::Photo> =
            serde_json::from_value(raw["attachments"].clone()).unwrap();
        assert_eq!(sizes(&photos), [Some((11, 6)), None, None]);
        assert_eq!(row(raw).unwrap().ask.attachments.len(), 3);
    }

    #[test]
    fn ask_photos_decode_the_recorded_answer_and_thread_read() {
        let vector = exchange(fixture!("ask-attachments-v1/ask-read-both.json"));
        let raw: Value = super::super::decode(&body(&vector["reply"])).unwrap();
        let ask = row(raw.clone()).unwrap().ask;
        assert!(ask.answer_photos);
        assert_eq!(ask.answer.as_deref(), Some("Here are the photos."));
        assert_eq!(ask.answer_artifact_ids, ["<artifact-2>", "<artifact-3>"]);
        assert_eq!(ask.answer_attachments.len(), 2);
        assert_eq!(
            ask.answer_attachments[0],
            crate::model::Photo {
                artifact_id: "<artifact-2>".into(),
                title: "first.png".into(),
                mime: Some("image/png".into()),
                byte_count: Some(16),
                width: None,
                height: None,
            }
        );
        assert_eq!(ask.answer_attachments[1].artifact_id, "<artifact-3>");
        assert_eq!(
            ask.thread[0].attachments,
            [crate::model::Photo {
                artifact_id: "<artifact-1>".into(),
                title: "detail.webp".into(),
                mime: Some("image/webp".into()),
                byte_count: Some(24),
                width: None,
                height: None,
            }]
        );
        assert_eq!(ask.thread[0].attachments[0].pixels(), None);
        let mut older = raw.clone();
        older.as_object_mut().unwrap().remove("answerPhotos");
        assert!(
            !row(older).unwrap().ask.answer_photos,
            "older Prefrontals must not offer photo controls"
        );
        assert!(
            pending(&body(&serde_json::json!([raw.clone()]))).is_err(),
            "bare success lists must not be admitted"
        );
        assert!(
            taken(Op::CoreAskAnswer, &body(&serde_json::json!({"ok": true}))).is_err(),
            "bare success replies must not be admitted"
        );
        assert!(pending(&body(&serde_json::json!({"result": [raw]}))).is_ok());
    }

    // A review ask takes photos in its answer, and a verdict that carries one
    // is answered as any verdict.
    #[test]
    fn a_review_ask_takes_photos_and_its_verdict_with_one_is_taken() {
        let vector = exchange(fixture!("ask-attachments-v1/read-review-ask.json"));
        let raw: Value = super::super::decode(&body(&vector["reply"])).unwrap();
        assert!(row(raw).unwrap().ask.answer_photos);
        let vector = exchange(fixture!("ask-attachments-v1/review-verdict-photo.json"));
        assert!(taken(Op::CoreAskAnswer, &body(&vector["reply"])).is_ok());
    }

    // An ask of several files can have a review that names none of them.
    #[test]
    fn a_review_that_names_no_file_is_kept_with_its_answers() {
        let read = reviews(&serde_json::json!([
            {"id": "rv_1", "agentReplies": 4, "lastAgentReplyAtMs": 50, "openNotes": 0},
            {"artifact": "art_1", "agentReplies": 1},
        ]));
        let expected = crate::model::AskReview {
            id: "rv_1".into(),
            artifact: None,
            answered_at: Some(50),
        };
        assert_eq!(read, [expected]);
    }

    #[test]
    fn ask_photos_requests_match_the_recorded_bytes_from_typed_inputs() {
        let photos = [
            PhotoUpload {
                attachment_id: "<photo-1>".into(),
                filename: "first.png".into(),
            },
            PhotoUpload {
                attachment_id: "<photo-2>".into(),
                filename: "second.jpg".into(),
            },
        ];
        let answer = with_photos(
            answer_params("<ask>", "Here are the photos.", 2000),
            &photos,
        );
        let question = with_photos(
            clarify_params("<ask>", "Which part of this photo?", 1500),
            &[PhotoUpload {
                attachment_id: "<clarification-photo>".into(),
                filename: "detail.webp".into(),
            }],
        );
        for (params, file) in [
            (
                answer,
                fixture!("ask-attachments-v1/answer-two-photos.json"),
            ),
            (
                question,
                fixture!("ask-attachments-v1/clarification-one-photo.json"),
            ),
        ] {
            let recorded = exchange(file);
            assert_eq!(
                serde_json::to_vec(&params).unwrap(),
                serde_json::to_vec(&recorded["request"]["params"]).unwrap()
            );
        }
        let answers = serde_json::Map::from_iter([("route".into(), serde_json::json!("project"))]);
        let form = with_photos(form_params("form", &answers, 3, 2000), &photos);
        assert_eq!(form["expectedRevision"], 3);
        assert_eq!(form["attachments"][1]["attachment_id"], "<photo-2>");
        assert!(
            with_photos(answer_params("ask", "Yes", 1), &[])
                .get("attachments")
                .is_none()
        );
    }

    #[test]
    fn ask_photos_refusals_are_plain_words() {
        for (file, words) in [
            (
                fixture!("ask-attachments-v1/refused-unknown.json"),
                "A photo upload is no longer available. Attach it again.",
            ),
            (
                fixture!("ask-attachments-v1/refused-incomplete.json"),
                "A photo has not finished uploading. Try sending again.",
            ),
            (
                fixture!("ask-attachments-v1/refused-expired.json"),
                "A photo upload has expired. Attach it again.",
            ),
            (
                fixture!("ask-attachments-v1/refused-too-many.json"),
                "An answer or question carries up to four photos.",
            ),
            (
                fixture!("ask-attachments-v1/refused-pdf.json"),
                "Only photos can be attached here.",
            ),
            (
                fixture!("ask-attachments-v1/refused-other-mime.json"),
                "Only photos can be attached here.",
            ),
            (
                fixture!("ask-attachments-v1/refused-policy.json"),
                "This ask does not take photos.",
            ),
        ] {
            let vector = exchange(file);
            let refused = send_outcome(
                Op::CoreAskAnswer,
                Err(subc_client_rs::CallError::Module(
                    serde_json::from_value(vector["reply"].clone()).unwrap(),
                )),
            )
            .unwrap_err();
            assert_eq!(refused.reason, words);
            assert!(!refused.closed);
            assert!(!refused.maybe_sent);
            assert!(refused.answered);
        }
        assert_eq!(
            refusal("ask_answer_authority_required", None, None).reason,
            "Photos can only be attached from your own signed-in device."
        );
    }

    #[test]
    fn ask_photos_only_no_answer_failures_are_maybe_sent() {
        use subc_client_rs::CallError;
        for error in [
            CallError::OutcomeUnknown("lost reply".into()),
            CallError::SubscriptionBackpressure("full reply queue".into()),
            super::super::route_dead_for_test(),
        ] {
            let refused = send_outcome(Op::CoreAskAnswer, Err(error)).unwrap_err();
            assert!(refused.maybe_sent);
            assert!(!refused.answered);
        }
        let never = send_outcome(
            Op::CoreAskAnswer,
            Err(subc_protocol::FrameBuildError::BodyExceedsMax {
                body_len: 2,
                max: 1,
            }
            .into()),
        )
        .unwrap_err();
        assert!(!never.maybe_sent && !never.answered);
        let refusal = send_outcome(
            Op::CoreAskAnswer,
            Ok(body(
                &serde_json::json!({"result": {"ok": false, "code": "invalid_answers"}}),
            )),
        )
        .unwrap_err();
        assert!(!refusal.maybe_sent && refusal.answered);
    }

    /// A question waits by the rule a room's post waits by. A photo's upload
    /// that failed for now is no different: the question itself hadn't left.
    #[test]
    fn what_a_question_waits_for_is_what_a_room_post_waits_for() {
        use super::super::rooms::{EventFailure, post_outcome};
        use super::super::upload::described;
        use subc_client_rs::CallError;
        let refusal = |class: &str| -> CallError {
            CallError::Module(
                serde_json::from_value(serde_json::json!({
                    "code": "store_busy",
                    "message": "busy",
                    "detail": { "class": class, "retryAfterMs": 40_000 },
                }))
                .unwrap(),
            )
        };
        // Each error twice, once for the question and once for the post.
        let errors = || {
            [
                super::super::no_link(),
                super::super::withheld("a test"),
                CallError::OutcomeUnknown("lost reply".into()),
                refusal("transient"),
                refusal("permanent"),
            ]
        };
        let mut waits = Vec::new();
        for (asked, posted) in errors().into_iter().zip(errors()) {
            let question = send_outcome(Op::CoreAskClarify, Err(asked)).unwrap_err();
            let post = match post_outcome(Op::CoreRoomPost, Err(posted)) {
                Err(EventFailure::TryLater(wait)) => Some(wait),
                _ => None,
            };
            assert_eq!(question.wait, post);
            waits.push(post.map(|wait| (wait.unreachable, wait.retry_after)));
        }
        let asked = std::time::Duration::from_secs(40);
        assert_eq!(
            waits,
            [
                Some((true, None)),
                None,
                None,
                Some((false, Some(asked))),
                None
            ]
        );

        let upload = |error| not_uploaded(described(Op::CoreAttachmentBegin, "map.png", &error));
        let unreachable = upload(super::super::no_link());
        assert!(!unreachable.maybe_sent && unreachable.wait.unwrap().unreachable);
        let busy = upload(refusal("transient")).wait.unwrap();
        assert!(super::super::busy_write(&busy.reason));
        assert_eq!(busy.retry_after, Some(asked));
        assert_eq!(upload(refusal("permanent")).wait, None);
    }

    #[test]
    fn an_ask_not_sent_without_delivery_evidence_keeps_the_request_for_explicit_retry() {
        let error = subc_client_rs::CallError::NotSent("reply channel closed".into());
        assert_eq!(error.never_forwarded(), None);
        let refused = send_outcome(Op::CoreAskAnswer, Err(error)).unwrap_err();
        assert!(refused.maybe_sent);
        assert!(!refused.answered);
        assert!(!refused.closed);
    }

    /// One member of a vector file as the success body the daemon delivers.
    fn served(file: &str, member: &str) -> Vec<u8> {
        let value: Value = serde_json::from_str(file).unwrap();
        serde_json::to_vec(&serde_json::json!({ "result": value[member] })).unwrap()
    }

    fn exchange(file: &str) -> Value {
        serde_json::from_str(file).unwrap()
    }

    /// Each way prefrontal's `ask.get` records an ask closing reads as that
    /// closing: an answer with whether the agent has it, a dismissal with
    /// its note (never as an answer), a withdrawal with or without its
    /// cause, and going ahead on silence with the default it took.
    #[test]
    fn a_closed_asks_read_says_how_it_ended() {
        let read = |file: &str| {
            let vector = exchange(file);
            assert_eq!(vector["request"]["method"], "ask.get");
            closed(&body(&vector["reply"])).unwrap().expect("an ask")
        };
        let (ask, closing) = read(fixture!("ask-closed-v1/answered-option.json"));
        assert_eq!(
            closing,
            Closing::Answered {
                at: 2000,
                delivered: true
            }
        );
        assert_eq!(ask.answer.as_deref(), Some("Staging"));
        let (ask, closing) = read(fixture!("ask-closed-v1/answered-free-text.json"));
        assert_eq!(
            closing,
            Closing::Answered {
                at: 2000,
                delivered: true
            }
        );
        assert_eq!(
            ask.answer.as_deref(),
            Some("Include the staging results and any failures.")
        );
        let (_, closing) = read(fixture!("ask-closed-v1/answered-undelivered.json"));
        assert_eq!(
            closing,
            Closing::Answered {
                at: 2000,
                delivered: false
            }
        );
        // A form's answers stay with their questions, every round answered.
        let (ask, closing) = read(fixture!("ask-closed-v1/answered-form.json"));
        assert!(matches!(
            closing,
            Closing::Answered {
                delivered: true,
                ..
            }
        ));
        let form = ask.form.expect("a form");
        assert!(form.questions.is_empty(), "no round is still open");
        let answered: Vec<(&str, &Value)> = form
            .earlier
            .iter()
            .map(|(q, a)| (q.id.as_str(), &a.value))
            .collect();
        assert_eq!(
            answered,
            [
                ("target", &serde_json::json!("staging")),
                ("note", &serde_json::json!("Preview only."))
            ]
        );
        let (ask, closing) = read(fixture!("ask-closed-v1/dismissed-with-note.json"));
        assert_eq!(
            closing,
            Closing::Dismissed {
                at: 2000,
                note: Some("We settled it in chat.".into())
            }
        );
        assert_eq!(ask.answer, None, "a dismissal's note read as an answer");
        let (_, closing) = read(fixture!("ask-closed-v1/cancelled-task-ended.json"));
        assert_eq!(
            closing,
            Closing::Cancelled {
                at: 2000,
                cause: Some("execution_completed".into())
            }
        );
        let (_, closing) = read(fixture!("ask-closed-v1/cancelled-withdrawn.json"));
        assert_eq!(
            closing,
            Closing::Cancelled {
                at: 2000,
                cause: None
            }
        );
        let (ask, closing) = read(fixture!("ask-closed-v1/auto-proceeded.json"));
        assert_eq!(
            closing,
            Closing::Proceeded {
                at: 2000,
                with: Some("Publish the preview".into())
            }
        );
        assert_eq!(ask.answer, None);
        // A pruned ask reads as a null result, not a refusal.
        assert_eq!(closed(br#"{"result":null}"#), Ok(None));
    }

    fn body(value: &Value) -> Vec<u8> {
        serde_json::to_vec(value).unwrap()
    }

    #[test]
    fn a_free_text_ask_names_its_session_and_a_workers_ask_its_alfonso() {
        let (asks, unreadable) = pending(&served(
            fixture!("ask-head-agent-v1/records.json"),
            "list_pending_for_user",
        ))
        .unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let worker = &asks[0];
        assert_eq!(worker.ask.q, "Which route should the worker take?");
        assert_eq!(worker.head_agent.as_deref(), Some("agent_head_vector"));
        assert!(worker.ask.options.is_empty());
        let head = &asks[1];
        assert_eq!(
            (head.head_agent.as_deref(), head.asker_session.as_deref()),
            (None, Some("ses_parent"))
        );
        assert_eq!(head.asker_agent.as_deref(), Some("agent_head_vector"));
    }

    #[test]
    fn a_supervisors_ask_is_absent_from_the_persons_list_and_can_be_escalated() {
        let file = fixture!("ask-head-agent-v1/supervisor.json");
        let (asks, unreadable) = pending(&served(file, "list_pending_for_user")).unwrap();
        assert!(asks.is_empty());
        assert!(unreadable.is_empty(), "{unreadable:?}");

        let sample = exchange(file);
        let escalated = row(sample["escalate"]["request"].clone()).unwrap();
        assert_eq!(escalated.ask.id, "ask_escalated");
        assert_eq!(escalated.head_agent, None);
    }

    #[test]
    fn an_asks_files_and_links_are_kept_and_other_attachments_left_out() {
        // The shapes Prefrontal serves live, as read from a running Prefrontal.
        let attachments = [
            serde_json::json!({ "kind": "video", "title": "Not known here" }),
            serde_json::json!({ "artifactId": "art_1", "byteCount": 61136, "kind": "file", "mime": "text/markdown", "sealed": true, "title": "Design study" }),
            serde_json::json!({ "artifactId": "art_2", "kind": "link", "mime": "text/uri-list", "sealed": true, "title": "Issue 890", "url": "https://github.com/cortexkit/aft/issues/890" }),
        ];
        let kept = super::attachments(&attachments);
        // Each keeps its place in Prefrontal's list, which reads its bytes,
        // even after an attachment before it was left out.
        assert_eq!(
            kept,
            [
                Attachment {
                    index: 1,
                    title: "Design study".into(),
                    what: Attached::File {
                        artifact: "art_1".into(),
                        mime: Some("text/markdown".into()),
                        bytes: Some(61136),
                        source_path: None,
                        attached_at_ms: None,
                        earlier: Vec::new(),
                    },
                },
                Attachment {
                    index: 2,
                    title: "Issue 890".into(),
                    what: Attached::Link {
                        url: "https://github.com/cortexkit/aft/issues/890".into(),
                        attached_at_ms: None,
                    },
                },
            ]
        );
    }

    #[test]
    fn attachment_source_path_decodes_disk_and_bytes_only_samples() {
        for (sample, expected, count) in [
            (
                fixture!("ask-attachments-v1/ask-read-source-file.json"),
                Some("/fixture/attached/source.txt"),
                1,
            ),
            (
                fixture!("ask-attachments-v1/ask-read-bytes-and-link.json"),
                None,
                2,
            ),
        ] {
            let vector = exchange(sample);
            let raw: Value = super::super::decode(&body(&vector["reply"])).unwrap();
            let ask = row(raw).unwrap().ask;
            assert_eq!(ask.attachments.len(), count);
            let Attached::File { source_path, .. } = &ask.attachments[0].what else {
                panic!("the first attachment must remain a file");
            };
            assert_eq!(source_path.as_deref(), expected);
        }
    }

    #[test]
    fn a_choice_keeps_its_recommendation_and_default() {
        let (asks, _) = pending(&served(
            fixture!("ask-form-v1.1/legacy-records.json"),
            "list_pending_for_user",
        ))
        .unwrap();
        let ask = &asks[0].ask;
        let options: Vec<_> = ask
            .options
            .iter()
            .map(|o| (o.label.as_str(), o.rec))
            .collect();
        assert_eq!(
            options,
            [
                ("Use the admin route", false),
                ("Use the project route", true)
            ]
        );
        assert_eq!(ask.default.as_deref(), Some("Use the project route"));
        // Why it matters stays apart from any context, so neither hides the
        // other.
        assert_eq!(
            ask.why.as_deref(),
            Some("The route decides who owns the endpoint.")
        );
        assert_eq!(ask.context, None);
        assert!(
            ask.form.is_none() && ask.expires.is_none(),
            "a single question that waits for the person"
        );
    }

    #[test]
    fn only_an_omitted_revision_denotes_the_original_question() {
        let list = exchange(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ));
        let mut question = list["reply"]["result"][0].clone();
        assert!(question.get("revision").is_none());
        let original = row(question.clone()).unwrap();
        assert_eq!(original.revision, 1);
        let params = checked_answer_params(&original.ask.id, "Hold", original.revision, 2000);
        assert_eq!(params["expectedRevision"], 1);
        for invalid in [Value::Null, 0.into(), (-1).into(), "1".into()] {
            question["revision"] = invalid;
            assert!(row(question.clone()).is_err());
        }
        question["revision"] = 19.into();
        assert_eq!(row(question).unwrap().revision, 19);
    }

    #[test]
    fn the_desktop_list_reads_every_pending_ask() {
        let exchange = exchange(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ));
        let (asks, unreadable) = pending(&body(&exchange["reply"])).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(asks.len(), 4);
        let options: Vec<_> = asks[0]
            .ask
            .options
            .iter()
            .map(|o| o.label.as_str())
            .collect();
        assert_eq!(options, ["Deploy", "Hold"]);
        // A full read stands at the point its records carry.
        let Update::All { at, .. } = full(&body(&exchange["reply"])).unwrap() else {
            panic!("a full read")
        };
        assert_eq!(at.map(|at| at.seq), Some(7));
    }

    /// A paired computer's asks are listed with this computer's, an id two
    /// computers list once, from the first list. Each says which computer
    /// listed it; one that left a computer's list is over once that list is
    /// read; and a computer no longer paired takes its asks with it, while
    /// one whose read failed keeps them.
    #[test]
    fn the_asks_of_paired_computers_join_this_computers_and_keep_their_computer() {
        let exchange = exchange(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ));
        let (rows, _) = pending(&body(&exchange["reply"])).unwrap();
        let renamed = |prefix: &str, rows: &[Pending]| -> Vec<Pending> {
            rows.iter()
                .map(|row| {
                    let mut row = row.clone();
                    row.ask.id = format!("{prefix}{}", row.ask.id);
                    row
                })
                .collect()
        };
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: renamed("here-", &rows),
            at: None,
        });
        let mut there = renamed("there-", &rows);
        // This computer's first ask is listed there too.
        there.push(renamed("here-", &rows)[0].clone());
        asks.apply_there("paired", Update::Failed("not yet".into()));
        assert!(!asks.read_on(Some("paired")));
        asks.apply_there(
            "paired",
            Update::All {
                rows: there,
                at: None,
            },
        );
        let waiting: Vec<&str> = asks.waiting().iter().map(|p| p.ask.id.as_str()).collect();
        assert_eq!(waiting.len(), 2 * rows.len());
        let shared = format!("here-{}", rows[0].ask.id);
        assert_eq!(waiting.iter().filter(|id| **id == shared).count(), 1);
        assert_eq!(asks.computer_of(&shared), Some(None));
        let theirs = format!("there-{}", rows[0].ask.id);
        assert_eq!(asks.computer_of(&theirs), Some(Some("paired")));
        assert!(!asks.over(&theirs));
        // A failed read keeps what the computer listed.
        asks.apply_there("paired", Update::Failed("cannot be reached".into()));
        assert_eq!(asks.computer_of(&theirs), Some(Some("paired")));
        // An ask gone from its computer's read list is over.
        asks.apply_there(
            "paired",
            Update::All {
                rows: renamed("there-", &rows)[1..].to_vec(),
                at: None,
            },
        );
        assert!(asks.over(&theirs));
        assert!(!asks.keep_computers(|computer| computer == "paired"));
        assert!(asks.keep_computers(|_| false));
        assert_eq!(asks.waiting().len(), rows.len());
        assert!(asks.computers().next().is_none());
    }

    /// An ask that moved with its Fonso is listed twice for a while. The
    /// newest copy is shown and gets the answer, and of equal ones that of
    /// the computer that still answers.
    #[test]
    fn of_two_copies_of_an_ask_the_newest_counts() {
        let response = exchange(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ));
        let (rows, _) = pending(&body(&response["reply"])).unwrap();
        let here = rows[0].clone();
        let id = here.ask.id.clone();
        let mut there = here.clone();
        there.revision += 1;
        there.ask.q = "Asked anew".into();
        let list = |row: &Pending| Update::All {
            rows: vec![row.clone()],
            at: None,
        };
        let mut asks = Asks::default();
        asks.apply(list(&here));
        asks.apply_there("b", list(&here));
        assert_eq!(asks.computer_of(&id), Some(None), "equal: the first list");
        asks.apply_there("b", list(&there));
        assert_eq!(asks.computer_of(&id), Some(Some("b")));
        assert_eq!(asks.edition_of(&id), asks.edition_on(Some("b"), &id));
        let shown: Vec<&str> = asks.waiting().iter().map(|p| p.ask.q.as_str()).collect();
        assert_eq!(shown, ["Asked anew"]);
        asks.gone(id.clone());
        assert!(
            asks.waiting().is_empty(),
            "the older copy doesn't come back"
        );

        // Two paired computers with the same copy: the one that answers.
        let mut asks = Asks::default();
        asks.apply_there("a", list(&there));
        asks.apply_there("b", list(&there));
        assert_eq!(asks.computer_of(&id), Some(Some("a")));
        asks.apply_there("a", Update::Failed("offline".into()));
        assert_eq!(asks.computer_of(&id), Some(Some("b")));
    }

    #[test]
    fn pending_proposals_use_the_issuing_list_not_the_first_matching_id() {
        let response = exchange(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ));
        let (rows, _) = pending(&body(&response["reply"])).unwrap();
        let here = rows[0].clone();
        let id = &here.ask.id;
        let mut there = here.clone();
        there.revision += 1;
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: vec![here.clone()],
            at: None,
        });
        assert_eq!(asks.listed_on(Some("paired"), id), None);
        asks.apply_there(
            "paired",
            Update::All {
                rows: vec![there.clone()],
                at: None,
            },
        );
        assert_eq!(asks.listed_on(None, id), Some(&here));
        assert_eq!(asks.listed_on(Some("paired"), id), Some(&there));
        assert!(asks.known_on(Some("paired")));
        asks.apply_there("paired", Update::Failed("offline".into()));
        assert!(!asks.known_on(Some("paired")));
        assert_eq!(asks.listed_on(Some("paired"), id), Some(&there));
        there.settled = true;
        asks.apply_there(
            "paired",
            Update::All {
                rows: vec![there],
                at: None,
            },
        );
        assert_eq!(asks.listed_on(Some("paired"), id), None);
        assert_eq!(asks.listed_on(None, id), Some(&here));
    }

    #[test]
    fn a_confirmation_counts_only_the_holders_asks_and_requires_a_current_list() {
        let exchange = exchange(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ));
        let (rows, _) = pending(&body(&exchange["reply"])).unwrap();
        let shared = rows[0].clone();
        let id = &shared.ask.id;
        let mut local = shared.clone();
        local.ask.id = "local-only".into();
        let mut ended = shared.clone();
        ended.ask.id = "ended".into();
        ended.settled = true;
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: vec![shared.clone(), local],
            at: None,
        });
        assert!(asks.known_on(None));
        assert!(!asks.known_on(Some("holder")));
        asks.apply_there(
            "holder",
            Update::All {
                rows: vec![shared.clone(), ended],
                at: None,
            },
        );
        assert!(asks.known_on(Some("holder")));
        assert_eq!(asks.computer_of(id), Some(None));
        assert!(asks.waiting_there("holder", id));
        assert!(!asks.waiting_there("holder", "local-only"));
        assert!(!asks.waiting_there("holder", "ended"));
        assert!(!asks.waiting_there("other", id));
        asks.apply_there("holder", Update::Failed("watch ended".into()));
        assert!(asks.read_on(Some("holder")));
        assert!(!asks.known_on(Some("holder")));
        assert!(asks.known_on(None));
        asks.apply_there(
            "holder",
            Update::All {
                rows: vec![],
                at: None,
            },
        );
        assert!(asks.known_on(Some("holder")));
        assert!(!asks.waiting_there("holder", id));
    }

    #[test]
    fn a_form_reads_every_kind_of_question_and_its_silence_deadline() {
        let (asks, _) = pending(&served(
            fixture!("ask-form-v1.1/records.json"),
            "list_pending_for_user",
        ))
        .unwrap();
        let ask = &asks[0].ask;
        assert_eq!(ask.q, "Plan the release");
        assert_eq!(
            ask.expires,
            Some(601000),
            "a veto window's end is when the default applies"
        );
        let form = ask.form.as_ref().expect("a form");
        assert_eq!(form.revision, 1, "an ask as created is revision 1");
        let kinds: Vec<_> = form
            .questions
            .iter()
            .map(|q| (q.id.as_str(), &q.kind))
            .collect();
        assert!(
            matches!(kinds[0], ("route", QuestionKind::Single(options)) if options[1].detail.is_some())
        );
        assert!(
            matches!(kinds[1], ("platforms", QuestionKind::Multi(options)) if options.len() == 3)
        );
        assert!(matches!(kinds[2], ("codename", QuestionKind::Text)));
        assert!(matches!(kinds[3], ("notes", QuestionKind::LongText)));
        assert_eq!(
            kinds[4].1,
            &QuestionKind::Number {
                min: 5.,
                max: 60.,
                integer: true,
                step: Some(5.),
                unit: Some("minutes".into())
            }
        );
        assert_eq!(
            form.questions[1].recommended,
            Some(serde_json::json!(["ios", "mac"]))
        );
    }

    #[test]
    fn a_second_round_opens_with_the_first_rounds_answers() {
        let file: Value = serde_json::from_str(fixture!("ask-form-v1.1/records.json")).unwrap();
        let ask = row(file["two_round_open_get"].clone()).unwrap().ask;
        let form = ask.form.unwrap();
        assert_eq!(form.revision, 2);
        let open: Vec<_> = form.questions.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(open, ["launch_day", "beta_seats"]);
        let earlier: Vec<_> = form
            .earlier
            .iter()
            .map(|(q, a)| (q.id.as_str(), a.value.clone(), a.recommended))
            .collect();
        assert_eq!(
            earlier,
            [
                ("codename", serde_json::json!("Lighthouse"), false),
                ("route", serde_json::json!("project"), true)
            ]
        );
    }

    #[test]
    fn an_answer_is_sent_and_taken_as_core_records_it() {
        for file in [
            fixture!("desktop-operator-v1/ask-persist-answer-single-choice.json"),
            fixture!("desktop-operator-v1/ask-persist-answer-typed.json"),
        ] {
            let exchange = exchange(file);
            let sent = &exchange["request"]["params"];
            let params = answer_params(
                sent["requestID"].as_str().unwrap(),
                sent["answer"].as_str().unwrap(),
                sent["answeredAt"].as_i64().unwrap(),
            );
            assert_eq!(&params, sent, "the app sends what Prefrontal recorded");
            assert_eq!(
                taken(Op::CoreAskAnswer, &body(&exchange["reply"])),
                Ok(None)
            );
        }
    }

    #[test]
    fn a_form_answer_names_its_revision_and_a_refusal_marks_its_questions() {
        let mut answers = serde_json::Map::new();
        answers.insert("route".into(), serde_json::json!("project"));
        let params = form_params("ask_form_v1_kinds", &answers, 1, 3000);
        assert_eq!(params["expectedRevision"], 1);
        assert_eq!(params["answers"]["route"], "project");
        assert!(
            params.get("answer").is_none(),
            "a form never sends one answer"
        );
        let replies = fixture!("ask-form-v1.1/replies.json");
        assert_eq!(
            taken(
                Op::CoreAskAnswer,
                &served(replies, "persist_answer_success")
            ),
            Ok(None)
        );
        let refused = taken(
            Op::CoreAskAnswer,
            &served(replies, "persist_answer_invalid_answers"),
        )
        .unwrap_err();
        let marked: Vec<_> = refused
            .questions
            .iter()
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(marked, ["route", "retry_window", "ghost"]);
        assert!(!refused.closed);
        // Someone answered first: the ask is over.
        let answered = taken(
            Op::CoreAskAnswer,
            &served(replies, "persist_answer_conflict"),
        )
        .unwrap_err();
        assert!(answered.closed && !answered.revised);
    }

    /// An answer naming an older revision of an ask still open is turned
    /// away with the ask kept open, whether Prefrontal says `ask_revised` or,
    /// as it did before that code, `conflict` with an ask that has no answer.
    #[test]
    fn an_answer_to_an_older_revision_keeps_the_ask_open() {
        let replies = fixture!("ask-form-v1.1/replies.json");
        let legacy: Value = serde_json::from_str(fixture!(
            "ask-form-v1.1/persist-answer-revised-legacy-conflict.json"
        ))
        .unwrap();
        let legacy = serde_json::to_vec(&serde_json::json!({ "result": legacy })).unwrap();
        for (what, reply) in [
            ("ask_revised", served(replies, "persist_answer_revised")),
            ("the earlier conflict", legacy),
        ] {
            let refused = taken(Op::CoreAskAnswer, &reply).unwrap_err();
            assert!(refused.revised, "{what} wasn't read as a revised ask");
            assert!(!refused.closed, "{what} closed an ask still open");
        }
    }

    #[test]
    fn a_form_title_change_ends_the_original_edition_even_if_the_title_returns() {
        let (mut rows, _) = pending(&served(
            fixture!("ask-form-v1.1/records.json"),
            "list_pending_for_user",
        ))
        .unwrap();
        let original = rows.remove(0);
        let id = &original.ask.id;
        let point = |seq| Point {
            incarnation: "here".into(),
            seq,
        };
        let full = |rows, seq| Update::All {
            rows,
            at: Some(point(seq)),
        };
        let patch = |row, seq| Update::Changes {
            at: point(seq),
            changed: vec![(row, seq)],
            removed: vec![],
            ids: None,
        };
        let mut asks = Asks::default();
        asks.apply(full(vec![original.clone()], 3));
        asks.apply_there("there", full(vec![original.clone()], 3));
        let local = |asks: &Asks| asks.edition_on(None, id).unwrap();
        let peer = |asks: &Asks| asks.edition_on(Some("there"), id).unwrap();
        let (first, other) = (local(&asks), peer(&asks));
        assert_ne!(first, other);
        let mut changed = original.clone();
        changed.ask.form.as_mut().unwrap().questions[0]
            .title
            .push('?');
        assert!(
            !asks.apply(patch(changed.clone(), 2)),
            "older notice ignored"
        );
        let mut message = original.clone();
        message.ask.thread.push(ThreadEntry {
            who: "agent".into(),
            text: "Another message".into(),
            at_ms: 123,
            delivered_ms: None,
            attachments: vec![],
        });
        assert!(asks.apply(patch(message.clone(), 4)));
        assert!(!asks.apply(full(vec![message], 5)));
        assert_eq!(local(&asks), first);
        assert!(asks.apply(patch(changed, 6)));
        let next = local(&asks);
        assert_ne!(next, first);
        assert!(asks.apply(full(vec![original.clone()], 7)));
        assert_ne!(local(&asks), next);
        assert_ne!(local(&asks), first);
        assert_eq!(peer(&asks), other);
        let restored = local(&asks);
        asks.apply(full(vec![], 8));
        assert_eq!(asks.edition_on(None, id), None);
        assert!(asks.editions.is_empty());
        asks.apply(full(vec![original.clone()], 9));
        assert_ne!(restored, local(&asks));
        assert!(asks.keep_computers(|_| false));
        assert!(asks.paired_editions.is_empty());
        asks.apply_there("there", full(vec![original.clone()], 10));
        assert_ne!(peer(&asks), other);
    }

    #[test]
    fn applying_pending_asks_compares_rows_and_status_but_advances_the_watch() {
        let records: Value =
            serde_json::from_str(fixture!("ask-head-agent-v1/records.json")).unwrap();
        let (mut rows, _) = pending(
            serde_json::json!({"result": records["list_pending_for_user"]})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        let row = rows.pop().unwrap();
        let point = |seq| Point {
            incarnation: "current".into(),
            seq,
        };
        let listed = |rows, seq| Update::All {
            rows,
            at: Some(point(seq)),
        };
        let failed = || Update::Failed("The ask read timed out.".into());
        let mut asks = Asks::default();
        assert!(asks.apply(listed(vec![row.clone()], 1)), "first list");
        assert!(
            !asks.apply(listed(vec![row.clone()], 3)),
            "same list at a newer point"
        );
        let mut renamed = row.clone();
        renamed.ask.q = "A changed question".into();
        let patch = |seq| Update::Changes {
            at: point(seq),
            changed: vec![(renamed.clone(), seq)],
            removed: vec![],
            ids: None,
        };
        assert!(
            !asks.apply(patch(2)),
            "older patch must not overwrite the equal read"
        );
        assert!(asks.apply(patch(4)), "newer patch changes its row");
        assert!(
            !asks.apply(patch(5)),
            "equal patch changes only the version"
        );
        assert!(
            asks.apply(failed()),
            "failure is shown while the rows are held"
        );
        assert_eq!(asks.waiting()[0].ask.q, renamed.ask.q);
        assert!(
            asks.apply(failed()),
            "one failure is waited out, a second one in a row shows its reason"
        );
        assert!(!asks.apply(failed()), "it shows already");
        assert!(
            asks.apply(listed(vec![renamed.clone()], 6)),
            "success clears failure"
        );
        assert!(asks.apply(listed(vec![], 7)), "emptied list");
        assert!(!asks.apply(listed(vec![], 8)), "equal empty list");
        assert!(Asks::default().apply(listed(vec![], 1)), "first empty list");
    }

    #[test]
    fn an_ask_is_over_once_a_full_read_no_longer_lists_it_or_the_app_answered_it() {
        let mut asks = Asks::default();
        // Before the first full read nothing is known to be over.
        assert!(!asks.over("ask_absent"));
        let exchange = exchange(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ));
        asks.apply(full(&body(&exchange["reply"])).unwrap());
        let listed = asks.waiting()[0].ask.id.clone();
        assert!(!asks.over(&listed), "a listed ask was taken as over");
        assert!(
            asks.over("ask_absent"),
            "an ask Prefrontal no longer lists still waits"
        );
        asks.gone(listed.clone());
        assert!(asks.over(&listed), "an ask this app answered still waits");
    }

    #[test]
    fn a_choice_answered_in_own_words_is_sent_as_core_records_it() {
        // Prefrontal stores the words trimmed and a multiple choice's ids in
        // the options' order, the words last; an earlier round reads them so.
        for (file, stored) in [
            (
                fixture!("desktop-operator-v1/ask-persist-answer-form-single-own.json"),
                serde_json::json!({"own": "Ship the web build alone this week"}),
            ),
            (
                fixture!("desktop-operator-v1/ask-persist-answer-form-multi-own.json"),
                serde_json::json!(["a", "b", {"own": "Only the internal beta group"}]),
            ),
        ] {
            let exchange = exchange(file);
            let sent = &exchange["request"]["params"];
            let params = form_params(
                sent["requestID"].as_str().unwrap(),
                sent["answers"].as_object().unwrap(),
                sent["expectedRevision"].as_u64().unwrap(),
                sent["answeredAt"].as_i64().unwrap(),
            );
            assert_eq!(&params, sent, "the app sends what Prefrontal recorded");
            assert_eq!(
                taken(Op::CoreAskAnswer, &body(&exchange["reply"])),
                Ok(None)
            );
            let rounds = &exchange["reply"]["result"]["request"]["rounds"];
            assert_eq!(rounds[0]["answers"]["pick"]["value"], stored);
        }
        // Each refusal marks the question with what to change, in words.
        for (name, words) in [
            (
                "empty",
                "Write your answer in your own words, or pick an option.",
            ),
            ("too-long", "Your own words take at most 200 characters."),
            ("repeated", "Only one answer in your own words fits here."),
            ("non-string", "This answer has the wrong form."),
            ("extra-key", "This answer has the wrong form."),
        ] {
            let file = std::fs::read_to_string(format!(
                "{}/../../fixtures/desktop-operator-v1/refused-form-own-answer-{name}.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();
            let refused = taken(Op::CoreAskAnswer, &body(&exchange(&file)["reply"])).unwrap_err();
            assert_eq!(
                refused.questions,
                [("pick".to_string(), words.to_string())],
                "{name}"
            );
            assert!(!refused.closed, "{name}");
        }
    }

    #[test]
    fn a_question_about_an_ask_joins_its_thread_and_a_dismissal_ends_it() {
        let clarify = exchange(fixture!(
            "desktop-operator-v1/ask-request-clarification.json"
        ));
        let sent = &clarify["request"]["params"];
        let params = clarify_params(
            sent["requestID"].as_str().unwrap(),
            sent["requestText"].as_str().unwrap(),
            sent["atMs"].as_i64().unwrap(),
        );
        assert_eq!(&params, sent);
        let thread = taken(Op::CoreAskAnswer, &body(&clarify["reply"]))
            .unwrap()
            .expect("the reply carries the thread");
        assert_eq!(
            (thread[0].who.as_str(), thread[0].text.as_str()),
            ("user", "Which tables does it touch?")
        );

        let dismiss = exchange(fixture!("desktop-operator-v1/ask-resolve-user-ask.json"));
        let sent = &dismiss["request"]["params"];
        let params = dismiss_params(
            sent["requestID"].as_str().unwrap(),
            sent["at"].as_i64().unwrap(),
        );
        // The vector also stores a note; the app dismisses without one.
        assert_eq!(
            (&params["requestID"], &params["at"]),
            (&sent["requestID"], &sent["at"])
        );
        assert_eq!(taken(Op::CoreAskAnswer, &body(&dismiss["reply"])), Ok(None));
    }

    #[test]
    fn a_clarification_keeps_the_file_the_agent_attached() {
        let sample = exchange(fixture!(
            "ask-attachments-v1/clarification-after-agent-file.json"
        ));
        let params = clarify_params("<ask-with-agent-file>", "Which tables does it touch?", 2000);
        assert_eq!(params, sample["request"]["params"]);
        let thread = taken(Op::CoreAskClarify, &body(&sample["reply"]))
            .unwrap()
            .expect("the reply carries the thread");
        assert_eq!(thread.len(), 2);
        assert_eq!(thread[0].attachments[0].artifact_id, "<source-artifact-0>");
        assert_eq!(thread[1].text, "Which tables does it touch?");
    }

    #[test]
    fn the_watch_brings_a_changed_ask_and_takes_away_an_answered_one() {
        let row_of = |file: &str| match notice(file.as_bytes(), "requestID", row).unwrap().0 {
            Notice::Changes(update) => update,
            other => panic!("a change notice, not {other:?}"),
        };
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: Vec::new(),
            at: None,
        });
        asks.apply(row_of(fixture!("phone-watch-v1.3/asks-changes.json")));
        assert_eq!(
            asks.waiting()
                .iter()
                .map(|p| p.ask.id.as_str())
                .collect::<Vec<_>>(),
            ["ask-one"]
        );
        asks.apply(row_of(fixture!("phone-watch-v1.3/asks-terminal.json")));
        assert!(asks.waiting().is_empty(), "the answered ask left");
        let resync = notice(
            fixture_bytes!("phone-watch-v1.3/asks-resync.json"),
            "requestID",
            row,
        );
        assert!(matches!(resync, Ok((Notice::StartOver, _))));
    }

    /// A revised ask's new file is found against the one held, and an ask
    /// that came or went is no change of files.
    #[test]
    fn a_revised_asks_files_are_found_against_the_held_ones() {
        let files = |pairs: &[(&str, &[&str])]| -> HashMap<String, Vec<String>> {
            pairs
                .iter()
                .map(|(id, files)| {
                    (
                        id.to_string(),
                        files.iter().map(|f| f.to_string()).collect(),
                    )
                })
                .collect()
        };
        let before = files(&[
            ("ask_rv", &["art_old"]),
            ("ask_same", &["art_a"]),
            ("ask_gone", &[]),
        ]);
        let after = files(&[
            ("ask_rv", &["art_new"]),
            ("ask_same", &["art_a"]),
            ("ask_new", &["art_b"]),
        ]);
        assert_eq!(
            changed_files(&before, &after),
            [(
                "ask_rv".to_string(),
                vec!["art_old".to_string()],
                vec!["art_new".to_string()]
            )]
        );
    }

    /// Each reply in a thread carries where Prefrontal pushed it, and the ask
    /// the revision Prefrontal last pushed, as prefrontal's tagged samples
    /// serve them on a read and on the watch alike. The person's entries never
    /// carry one, and an edit in place leaves the decision on the
    /// earlier revision.
    #[test]
    fn an_ask_says_where_core_pushed_each_reply_and_revision() {
        use super::super::delivery::Deliver::{Desktop, Phone};
        for (file, replies, revision, decided) in [
            (
                fixture!("ask-thread-deliver-v1/reply-undecided.json"),
                vec![None, None, None],
                1,
                None,
            ),
            (
                fixture!("ask-thread-deliver-v1/reply-desktop.json"),
                vec![None, Some(Desktop), Some(Phone)],
                1,
                None,
            ),
            (
                fixture!("ask-thread-deliver-v1/revision-desktop.json"),
                vec![],
                2,
                Some((2, Desktop)),
            ),
            (
                fixture!("ask-thread-deliver-v1/revision-undecided.json"),
                vec![],
                3,
                Some((2, Desktop)),
            ),
        ] {
            let sample: Value = serde_json::from_str(file).unwrap();
            for served in [
                sample["get"].clone(),
                sample["watch_pending_for_user"]["changed"][0]["row"].clone(),
            ] {
                let pending = row(served).unwrap();
                assert_eq!(pending.reply_deliver, replies);
                assert_eq!(pending.ask.thread.len(), replies.len());
                assert_eq!(pending.revision, revision);
                assert_eq!(pending.revision_deliver, decided);
            }
        }
    }

    /// Prefrontal's reply to a question gives the thread as it stores it,
    /// naming no entry's files, where a read of the ask and the watch give
    /// them. The thread held keeps each entry's files where the reply gives
    /// the same entry with none, and takes the files the reply does name.
    #[test]
    fn a_question_reply_keeps_each_entrys_files_the_thread_held() {
        let sample: Value =
            serde_json::from_str(fixture!("ask-thread-deliver-v1/reply-desktop.json")).unwrap();
        let mut pending = row(sample["get"].clone()).unwrap();
        let design = crate::model::Photo {
            artifact_id: "artifact-design".into(),
            title: "Pickup times design".into(),
            mime: Some("text/markdown".into()),
            byte_count: Some(2048),
            width: None,
            height: None,
        };
        pending.ask.thread[1].attachments = vec![design.clone()];
        let id = pending.ask.id.clone();
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: vec![pending.clone()],
            at: None,
        });
        let mut reply: Vec<ThreadEntry> = pending
            .ask
            .thread
            .iter()
            .cloned()
            .map(|entry| ThreadEntry {
                attachments: Vec::new(),
                ..entry
            })
            .collect();
        let photo = crate::model::Photo {
            artifact_id: "artifact-photo".into(),
            title: "detail.png".into(),
            mime: Some("image/png".into()),
            byte_count: Some(24),
            width: None,
            height: None,
        };
        reply.push(ThreadEntry {
            who: "user".into(),
            text: "Which slip shows it?".into(),
            at_ms: 1_700_000_100_000,
            attachments: vec![photo.clone()],
            delivered_ms: None,
        });
        asks.set_thread(&id, reply.clone());
        let thread = asks.waiting()[0].ask.thread.clone();
        assert_eq!(thread.len(), 4);
        assert_eq!(thread[1].attachments, [design]);
        assert!(thread[0].attachments.is_empty() && thread[2].attachments.is_empty());
        assert_eq!(thread[3].attachments, [photo]);
        // An entry the reply gives otherwise than the thread held it is
        // another entry, and takes nothing of the one held there.
        reply[1].text = "Another reply".into();
        assert!(
            with_known_files(&pending.ask.thread, reply)[1]
                .attachments
                .is_empty()
        );
    }

    /// The person's entries say when the asking Alfonso's chat had them, as
    /// prefrontal's tagged samples serve it on a read and on the watch alike.
    /// It belongs to the entry at its place in the thread: of two entries
    /// with the same words and time, only the one that landed says so, and
    /// one whose landing wasn't confirmed says nothing.
    #[test]
    fn a_persons_entry_says_when_the_alfonso_had_it_by_its_place_in_the_thread() {
        const LANDED: Option<i64> = Some(1_700_000_000_000);
        for (file, delivered) in [
            (
                fixture!("ask-thread-delivered-v1/mixed-thread-not-landed.json"),
                vec![None, None, None],
            ),
            (
                fixture!("ask-thread-delivered-v1/watch-change-landed.json"),
                vec![None, None, LANDED],
            ),
            (
                fixture!("ask-thread-delivered-v1/unconfirmed.json"),
                vec![None, None, LANDED, None],
            ),
        ] {
            let sample: Value = serde_json::from_str(file).unwrap();
            for served in [
                sample["get"].clone(),
                sample["watch_pending_for_user"]["changed"][0]["row"].clone(),
            ] {
                let thread = row(served).unwrap().ask.thread;
                assert_eq!(
                    thread
                        .iter()
                        .map(|entry| entry.delivered_ms)
                        .collect::<Vec<_>>(),
                    delivered
                );
                assert_eq!(
                    (&thread[0].text, thread[0].at_ms),
                    (&thread[2].text, thread[2].at_ms),
                    "the sample's two entries of the person's are alike"
                );
            }
        }

        // The watch's change notice lands on the ask already held: the later
        // entry gains the time and the earlier one, alike in words and time,
        // doesn't. The samples blank the watch's counters; each frame gets
        // its own, the later one higher.
        let frame = |file: &str, seq: u64| {
            let sample: Value = serde_json::from_str(file).unwrap();
            let mut frame = sample["watch_pending_for_user"].clone();
            frame["asOf"]["seq"] = seq.into();
            frame["cursor"]["seq"] = seq.into();
            for entry in frame["changed"].as_array_mut().unwrap() {
                entry["version"] = seq.into();
            }
            match notice(frame.to_string().as_bytes(), "requestID", row)
                .unwrap()
                .0
            {
                Notice::Changes(update) => update,
                other => panic!("a change notice, not {other:?}"),
            }
        };
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: Vec::new(),
            at: None,
        });
        let held = |asks: &Asks| -> Vec<Option<i64>> {
            asks.waiting()[0]
                .ask
                .thread
                .iter()
                .map(|entry| entry.delivered_ms)
                .collect()
        };
        asks.apply(frame(
            fixture!("ask-thread-delivered-v1/mixed-thread-not-landed.json"),
            1,
        ));
        assert_eq!(held(&asks), [None, None, None]);
        assert!(asks.apply(frame(
            fixture!("ask-thread-delivered-v1/watch-change-landed.json"),
            2,
        )));
        assert_eq!(held(&asks), [None, None, LANDED]);
    }

    /// A time this app can't read leaves the entry as not yet in the
    /// Alfonso's chat, and the rest of the ask still reads.
    #[test]
    fn an_unreadable_landing_time_reads_as_none_and_keeps_the_ask() {
        let sample: Value =
            serde_json::from_str(fixture!("ask-thread-delivered-v1/watch-change-landed.json"))
                .unwrap();
        for unreadable in [
            serde_json::json!("soon"),
            serde_json::json!(1.5),
            serde_json::json!(null),
            serde_json::json!({"ms": 1}),
        ] {
            let mut served = sample["get"].clone();
            served["thread"][2]["deliveredMs"] = unreadable.clone();
            let pending = row(served).unwrap_or_else(|error| panic!("{unreadable}: {error}"));
            assert_eq!(pending.ask.thread.len(), 3, "{unreadable}");
            assert_eq!(pending.ask.thread[2].delivered_ms, None, "{unreadable}");
        }
    }

    #[test]
    fn an_ask_says_where_core_sent_it() {
        let rows = match notice(
            fixture_bytes!("phone-watch-v1.3/asks-desktop-delivery.json"),
            "requestID",
            row,
        )
        .unwrap()
        .0
        {
            Notice::Changes(Update::Changes { changed, .. }) => changed,
            other => panic!("a change notice, not {other:?}"),
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].0.deliver,
            Some(super::super::delivery::Deliver::Desktop)
        );
        // The current watch records delivery. A row from an older Prefrontal
        // that recorded no decision must still say nothing, rather
        // than "phone".
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: Vec::new(),
            at: None,
        });
        asks.apply(row_of_changes(fixture!(
            "phone-watch-v1.3/asks-changes.json"
        )));
        assert_eq!(
            asks.waiting()[0].deliver,
            Some(super::super::delivery::Deliver::Phone)
        );
        let mut older = exchange(fixture!("phone-watch-v1.3/asks-changes.json"));
        older["changed"][0]["row"]
            .as_object_mut()
            .unwrap()
            .remove("deliver");
        assert_eq!(
            row(older["changed"][0]["row"].clone()).unwrap().deliver,
            None
        );
    }

    fn row_of_changes(file: &str) -> Update<Pending> {
        match notice(file.as_bytes(), "requestID", row).unwrap().0 {
            Notice::Changes(update) => update,
            other => panic!("a change notice, not {other:?}"),
        }
    }

    #[test]
    fn an_ask_answered_here_stays_out_until_the_watch_lets_it_go() {
        let (rows, _) = pending(&body(
            &exchange(fixture!(
                "desktop-operator-v1/ask-list-pending-for-user.json"
            ))["reply"],
        ))
        .unwrap();
        let first = rows[0].ask.id.clone();
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: rows.clone(),
            at: None,
        });
        asks.gone(first.clone());
        assert!(asks.waiting().iter().all(|p| p.ask.id != first));
        // A full read that still holds it does not bring it back.
        asks.apply(Update::All {
            rows: rows.clone(),
            at: None,
        });
        assert!(asks.waiting().iter().all(|p| p.ask.id != first));
        // Once the list no longer holds it, the app forgets it answered it.
        asks.apply(Update::All {
            rows: rows[1..].to_vec(),
            at: None,
        });
        assert!(!asks.gone.contains_key(&first));
    }

    /// A question the person keeps for later carries the mark in the
    /// pending list and in `ask.get`, and a question nobody kept carries
    /// none: Prefrontal leaves the member out.
    #[test]
    fn a_kept_question_reads_as_kept_and_an_unmarked_one_does_not() {
        let kept = Some(crate::model::KeptForLater {
            note: Some("Waits on the pricing decision.".into()),
            // The samples put a placeholder word where the time goes.
            at: None,
        });
        let list = exchange(fixture!("ask-keep-for-later-v1/pending-kept.json"));
        assert_eq!(list["request"]["method"], Op::CoreAsksPending.name());
        let (rows, unreadable) = pending(&body(&list["reply"])).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(rows[0].ask.kept, kept);
        let got = exchange(fixture!("ask-keep-for-later-v1/get-kept.json"));
        assert_eq!(got["request"]["method"], Op::CoreAskGet.name());
        let raw: Value = super::super::decode(&body(&got["reply"])).unwrap();
        let read = row(raw).unwrap();
        assert_eq!(read.ask.kept, kept);
        assert!(!read.settled, "a kept question is still open");

        let (rows, _) = pending(&body(
            &exchange(fixture!(
                "desktop-operator-v1/ask-list-pending-for-user.json"
            ))["reply"],
        ))
        .unwrap();
        assert!(rows.iter().all(|row| row.ask.kept.is_none()));

        // The reply to keeping it shows at once, before the watch brings it.
        let mut asks = Asks::default();
        asks.apply(Update::All {
            rows: rows.clone(),
            at: None,
        });
        let id = rows[0].ask.id.clone();
        asks.set_kept(&id, kept.clone());
        assert_eq!(asks.pending.rows[&id].ask.kept, kept);
        asks.set_kept(&id, None);
        assert_eq!(asks.pending.rows[&id].ask.kept, None);
    }
}
