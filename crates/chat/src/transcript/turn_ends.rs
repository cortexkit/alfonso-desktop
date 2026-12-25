//! Run ends and whether a turn sent a message are facts about the held
//! history, not part of the copy the reader compares when it answers a claim.

use super::noting::look;
use super::places::Places;
use super::{Claimed, Held, Message, Outcome, ReplyMethod, Transcript, Update};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// What the reader has said about whether a stored message ended its run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurnEnd {
    Ended,
    NotEnded,
    #[default]
    Unknown,
}

/// Turn-end attribution supplied by the reader for a covered range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportedEnds(HashSet<String>);

impl ReportedEnds {
    pub(super) fn decode(value: Option<Value>) -> Option<Self> {
        // A broken list says nothing. In particular, salvaging strings from
        // it would turn an unreadable answer into positive and negative facts.
        let Value::Array(values) = value? else {
            return None;
        };
        values
            .into_iter()
            .map(|value| match value {
                Value::String(id) if !id.is_empty() => Some(id),
                _ => None,
            })
            .collect::<Option<_>>()
            .map(Self)
    }
}

/// Whether turns with no recorded reply method sent a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportedSaid(HashMap<String, bool>);

impl ReportedSaid {
    pub(super) fn decode(value: Option<Value>) -> Option<Self> {
        let Value::Object(entries) = value? else {
            return None;
        };
        entries
            .into_iter()
            .map(|(id, value)| match value {
                Value::Bool(said) if !id.is_empty() => Some((id, said)),
                _ => None,
            })
            .collect::<Option<_>>()
            .map(Self)
    }
}

fn can_learn_said(row: &Message) -> bool {
    row.reply_method == ReplyMethod::Unknown
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum KnownEnd {
    Ended,
    NotEnded,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct TurnEnds {
    version: Option<String>,
    known: HashMap<String, KnownEnd>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    said: HashMap<String, bool>,
    /// What each message touched since [`Self::take_touched`] had before.
    #[serde(skip)]
    before: HashMap<String, Report>,
    /// Messages in a row whose ends are all known, by the numbers of the
    /// first and the last ([`Places`]): a claim's answer vouches for the same
    /// messages each time, and only the new ones have an end to learn.
    #[serde(skip)]
    marked: Option<(i64, i64)>,
}

/// All that is known of one message: how it ended, and whether its turn
/// sent a message.
type Report = (Option<KnownEnd>, Option<bool>);

impl Transcript {
    /// Simulate a watch that confirms a turn after its text arrived. The
    /// claim covers the existing rows and supplies no replacement text.
    #[cfg(feature = "test-support")]
    pub fn speech_report_for_test(&self, id: &str, said: bool) -> Update {
        self.report_for_probe(id, Some(said), false)
    }

    #[cfg(feature = "test-support")]
    pub fn report_for_probe(&self, id: &str, said: Option<bool>, final_text: bool) -> Update {
        assert!(self.place(id).is_some());
        let version = self.turn_ends.version.as_deref().unwrap_or("test-history");
        let held = Held::of(&self.messages, Some(version)).unwrap();
        let mut body = serde_json::json!({"result": {
            "claim": "matched", "vouchedFromMessageId": held.floor()
        }});
        if let Some(said) = said {
            body["result"]["turnSaid"] = serde_json::json!({(id):said});
        } else {
            body["result"]["turnEnds"] = if final_text {
                serde_json::json!([id])
            } else {
                serde_json::json!([])
            };
        }
        let claim = super::claim_reply(&serde_json::to_vec(&body).unwrap()).unwrap();
        let (next, change) = held.after(&claim).unwrap();
        Update::ClaimHistory(Box::new(ClaimHistory::new(
            &claim,
            Some(&held),
            next,
            change,
        )))
    }

    /// Full-history facts only. An unheld message, or one for which the reader
    /// has not supplied attribution, has an unknown end.
    pub fn turn_end(&self, message_id: &str) -> TurnEnd {
        match self.turn_ends.known.get(message_id) {
            Some(KnownEnd::Ended) => TurnEnd::Ended,
            Some(KnownEnd::NotEnded) => TurnEnd::NotEnded,
            None => TurnEnd::Unknown,
        }
    }

    /// The newest message marked as ending a turn, by its write time. Do
    /// not scan imported history on each timer tick when no row has a mark.
    pub fn latest_turn_end_ms(&self) -> Option<i64> {
        if self.turn_ends.known.is_empty() {
            return None;
        }
        self.messages
            .iter()
            .rev()
            .find(|message| self.turn_end(&message.message_id) == TurnEnd::Ended)?
            .created_at_ms
    }

    /// Whether everything the follow received is in the transcript. Messages
    /// wait outside it, with the turn ends that came with them, until the
    /// records of what woke the agent for them are read.
    pub fn caught_up(&self) -> bool {
        self.wake_pending.is_empty()
    }

    /// What the reader reported about whether this turn sent a message.
    /// An absent answer says nothing about either delivery or the turn's end.
    pub fn turn_said(&self, message_id: &str) -> Option<bool> {
        self.turn_ends.said.get(message_id).copied()
    }
}

impl TurnEnds {
    pub(super) fn at_version(&mut self, version: Option<&str>) -> bool {
        if self.version.as_deref() == version && version.is_some() {
            return false;
        }
        let changed = !self.known.is_empty() || !self.said.is_empty();
        self.clear();
        self.version = version.map(str::to_owned);
        changed
    }

    /// Forgets every report, and the history they belong to.
    pub(super) fn clear(&mut self) {
        let ids: Vec<String> = self.ids().cloned().collect();
        for id in ids {
            self.touch(&id);
        }
        *self = Self {
            before: std::mem::take(&mut self.before),
            ..Self::default()
        };
    }

    /// The messages something is known of. One can come twice.
    pub(super) fn ids(&self) -> impl Iterator<Item = &String> {
        self.known.keys().chain(self.said.keys())
    }

    fn report(&self, id: &str) -> Report {
        (self.known.get(id).copied(), self.said.get(id).copied())
    }

    /// Keeps what is known of `id` before it is written.
    fn touch(&mut self, id: &str) {
        if !self.before.contains_key(id) {
            self.before.insert(id.to_owned(), self.report(id));
        }
    }

    /// The messages of which something else is known than at the last call.
    pub(super) fn take_touched(&mut self) -> Vec<String> {
        let mut touched = std::mem::take(&mut self.before);
        touched.retain(|id, was| *was != self.report(id));
        touched.into_keys().collect()
    }

    /// Every message has another number now.
    pub(super) fn renumbered(&mut self) {
        self.marked = None;
    }

    /// Only the numbers from `first` up to `end`, without it, are in use. One
    /// given up may go to another message, whose end isn't known.
    pub(super) fn numbered_within(&mut self, (first, end): (i64, i64)) {
        self.marked = self
            .marked
            .map(|(from, to)| (from.max(first), to.min(end - 1)))
            .filter(|(from, to)| from <= to);
    }

    /// Forgets what is known of a message no longer held.
    pub(super) fn forget(&mut self, id: &str) {
        self.touch(id);
        self.known.remove(id);
        self.said.remove(id);
    }

    pub(super) fn learn_older(
        &mut self,
        version: Option<&str>,
        ends: Option<&ReportedEnds>,
        said: Option<&ReportedSaid>,
        rows: &[Message],
    ) {
        // An older read can omit the version. If it names a different one,
        // it cannot supply facts for the history whose cursor we paged from.
        if version.is_none() || version == self.version.as_deref() {
            self.learn(ends, said, rows);
        }
    }

    pub(super) fn learn(
        &mut self,
        ends: Option<&ReportedEnds>,
        said: Option<&ReportedSaid>,
        rows: &[Message],
    ) -> bool {
        if ends.is_none() && said.is_none() {
            return false;
        }
        let mut changed = false;
        for row in rows {
            let id = &row.message_id;
            if let Some(ends) = ends {
                changed |= self.learn_end(id, ends.0.contains(id));
            }
            if let Some(&answer) = said.and_then(|said| said.0.get(id))
                && can_learn_said(row)
                && self.said.get(id) != Some(&answer)
            {
                self.touch(id);
                self.said.insert(id.clone(), answer);
                changed = true;
            }
        }
        changed
    }

    /// [`Self::learn`] of the messages of `rows` from `from` through `to`,
    /// looking only at those the answer names and those whose end isn't
    /// known yet.
    fn learn_range(
        &mut self,
        ends: Option<&ReportedEnds>,
        said: Option<&ReportedSaid>,
        rows: &[Message],
        places: &Places,
        (from, to): (usize, usize),
    ) -> bool {
        let Some(range) = rows.get(from..=to) else {
            return false;
        };
        if places.repeats() {
            look(range.len());
            return self.learn(ends, said, range);
        }
        let at = |id: &str| places.at(id).filter(|at| (from..=to).contains(at));
        let mut changed = false;
        if let Some(ends) = ends {
            for id in ends.0.iter().filter(|id| at(id).is_some()) {
                look(1);
                changed |= self.learn_end(id, true);
            }
            let (first, last) = (places.number(from), places.number(to));
            // A stretch that touches the known one adds to it; one apart
            // from it takes its place.
            let known = self
                .marked
                .filter(|(known_first, known_last)| {
                    first <= known_last + 1 && last >= known_first - 1
                })
                .unwrap_or((first, first - 1));
            for number in (first..known.0).chain(known.1 + 1..=last) {
                look(1);
                let row = &range[(number - first) as usize];
                changed |= self.learn_end(&row.message_id, false);
            }
            self.marked = Some((known.0.min(first), known.1.max(last)));
        }
        for (id, &answer) in said.into_iter().flat_map(|said| &said.0) {
            if let Some(at) = at(id)
                && can_learn_said(&rows[at])
                && self.said.get(id) != Some(&answer)
            {
                look(1);
                self.touch(id);
                self.said.insert(id.clone(), answer);
                changed = true;
            }
        }
        #[cfg(test)]
        assert!(
            !self.learn(ends, said, range),
            "going over every message finds nothing more to learn"
        );
        changed
    }

    fn learn_end(&mut self, id: &str, ended: bool) -> bool {
        let known = match self.known.get(id) {
            Some(KnownEnd::Ended) => return false,
            Some(KnownEnd::NotEnded) if !ended => return false,
            _ if ended => KnownEnd::Ended,
            _ => KnownEnd::NotEnded,
        };
        self.touch(id);
        self.known.insert(id.to_owned(), known);
        true
    }

    pub(super) fn update_row(&mut self, row: &Message) {
        if !can_learn_said(row) && self.said.contains_key(&row.message_id) {
            self.touch(&row.message_id);
            self.said.remove(&row.message_id);
        }
    }

    pub(super) fn retain(&mut self, rows: &[Message]) {
        if !self.known.is_empty() || !self.said.is_empty() {
            let held: HashMap<_, _> = rows
                .iter()
                .map(|row| (row.message_id.as_str(), row))
                .collect();
            let gone: Vec<String> = self
                .ids()
                .filter(|id| held.get(id.as_str()).is_none_or(|row| !can_learn_said(row)))
                .cloned()
                .collect();
            for id in &gone {
                self.touch(id);
            }
            self.known.retain(|id, _| held.contains_key(id.as_str()));
            self.said
                .retain(|id, _| held.get(id.as_str()).is_some_and(|row| can_learn_said(row)));
            self.known.shrink_to(rows.len());
            self.said.shrink_to(rows.len());
        }
    }

    pub(super) fn for_rows(&self, rows: &[Message]) -> Self {
        Self {
            version: self.version.clone(),
            known: rows
                .iter()
                .filter_map(|row| {
                    let id = &row.message_id;
                    Some((id.clone(), *self.known.get(id)?))
                })
                .collect(),
            said: rows
                .iter()
                .filter(|row| can_learn_said(row))
                .filter_map(|row| {
                    let id = &row.message_id;
                    Some((id.clone(), *self.said.get(id)?))
                })
                .collect(),
            ..Self::default()
        }
    }
}

/// A claim's change to the rows and facts, published together after wake
/// records are ready and only if the change passes the same cut checks.
pub struct ClaimHistory {
    pub(super) update: Update,
    next: Held,
    ends: Option<ReportedEnds>,
    said: Option<ReportedSaid>,
    coverage: Coverage,
}

enum Coverage {
    Vouched(String),
    Floor,
    Resync,
}

impl ClaimHistory {
    pub(super) fn new(
        claimed: &Claimed,
        previous: Option<&Held>,
        next: Held,
        update: Update,
    ) -> Self {
        let coverage = match (&claimed.outcome, &claimed.vouched_from_message_id) {
            (Outcome::Matched | Outcome::Diverged, Some(id)) => {
                if previous.is_some_and(|held| held.floor == *id) {
                    // A cut can raise the floor while this answer is in flight.
                    Coverage::Floor
                } else {
                    Coverage::Vouched(id.clone())
                }
            }
            (Outcome::Diverged, None) => Coverage::Floor,
            _ => Coverage::Resync,
        };
        Self {
            update,
            next,
            ends: claimed.turn_ends.clone(),
            said: claimed.turn_said.clone(),
            coverage,
        }
    }

    pub(super) fn apply(self, transcript: &mut Transcript, received: Option<i64>) {
        let Self {
            update,
            next,
            ends,
            said,
            coverage,
        } = self;
        let changed_version = transcript.turn_ends.at_version(Some(&next.version));
        // Even when a cut removed the vouch, the rows carried in the answer
        // are covered. A full resync learns all its rows after replacing them.
        let learned_rows = !matches!(coverage, Coverage::Resync)
            && transcript
                .turn_ends
                .learn(ends.as_ref(), said.as_ref(), update.rows());
        if !matches!(&update, Update::Turns(rows) if rows.is_empty()) {
            transcript.apply_admitted(update, received);
        }
        let changed_claim = transcript.held.as_ref() != Some(&next);
        let learned_range = coverage.learn(
            &mut transcript.turn_ends,
            &transcript.messages,
            &transcript.places,
            &next,
            ends.as_ref(),
            said.as_ref(),
        );
        if changed_version || learned_rows || learned_range {
            transcript.unsaved = true;
            transcript.content_changed();
        } else if changed_claim {
            transcript.unsaved = true;
            transcript.changed();
        }
        transcript.held = Some(next);
    }
}

impl Coverage {
    fn learn(
        &self,
        marks: &mut TurnEnds,
        rows: &[Message],
        places: &Places,
        next: &Held,
        ends: Option<&ReportedEnds>,
        said: Option<&ReportedSaid>,
    ) -> bool {
        let changed_version = marks.at_version(Some(&next.version));
        if ends.is_none() && said.is_none() {
            return changed_version;
        }
        let floor = next.floor();
        let position = |id: &str| places.at(id);
        let range = match self {
            Coverage::Resync => rows.len().checked_sub(1).map(|last| (0, last)),
            Coverage::Floor | Coverage::Vouched(_) => {
                let from = match self {
                    Coverage::Vouched(id) => position(id)
                        .map(|from| position(&floor).map_or(from, |floor| floor.max(from))),
                    _ => position(&floor),
                };
                from.zip(position(&next.newest))
            }
        };
        // If a bound was not held, the answer cannot establish coverage of
        // other held rows by guessing where the missing message belonged.
        let learned = range.is_some_and(|range| marks.learn_range(ends, said, rows, places, range));
        changed_version || learned
    }
}

#[cfg(test)]
mod tests;
