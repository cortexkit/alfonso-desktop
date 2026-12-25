//! Prefrontal lists only jobs with a filed card. Each notice replaces the
//! entire list on one computer. Neither a running job nor a pending approval
//! alone establishes which request belongs in a particular chat.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

use super::{
    Op,
    consent::{Approvals, Card, Spending},
    transcript::Key,
};

#[derive(Deserialize)]
struct Snapshot {
    seq: u64,
    rows: Vec<Value>,
}

#[derive(Debug, Deserialize, PartialEq, Eq, Hash)]
struct Job {
    module: String,
    key: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Chat {
    harness: String,
    session: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Origin {
    kind: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Row {
    job: Job,
    agent_id: String,
    // Omitted while the owner has no current chat.
    chat: Option<Chat>,
    from: Origin,
    card_id: String,
    opened_at_ms: i64,
}

impl Row {
    /// The approval card this row waits on, from the cards the approvals
    /// lists hold. The row names its card by id, and nothing else joins the
    /// two: when no list holds that id the row has no card, never another
    /// card in its place.
    fn listed_card<'a>(&self, cards: &'a Approvals) -> Option<&'a Card> {
        cards.cards.get(&self.card_id)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Jobs(Vec<Row>);

/// A separate sequence for each opened watch, never shared with a one-off
/// read. A frame gap invalidates the opening, not just the missing row.
#[derive(Default)]
pub struct Stream {
    last: u64,
}

impl Stream {
    pub fn frame(&mut self, body: &[u8]) -> Result<(Jobs, Vec<String>), String> {
        let frame: Snapshot = serde_json::from_slice(body)
            .map_err(|error| format!("unreadable waiting job list: {error}"))?;
        if self.last.checked_add(1) != Some(frame.seq) {
            return Err("unexpected waiting job sequence".into());
        }
        self.last = frame.seq;
        let mut rows = Vec::new();
        let mut errors = Vec::new();
        for (index, value) in frame.rows.into_iter().enumerate() {
            match serde_json::from_value::<Row>(value) {
                Ok(row)
                    if !row.card_id.is_empty()
                        && !row.job.key.is_empty()
                        && !row.job.module.is_empty()
                        && !row.agent_id.is_empty() =>
                {
                    rows.push(row)
                }
                _ => errors.push(format!("unreadable waiting job at row {}", index + 1)),
            }
        }
        // A job has exactly one current card, and a card identifies exactly
        // one job. Do not select either by position when the list disagrees.
        let mut jobs = HashSet::new();
        let mut cards = HashSet::new();
        let mut ambiguous_jobs = HashSet::new();
        let mut ambiguous_cards = HashSet::new();
        for row in &rows {
            if !jobs.insert(&row.job) {
                ambiguous_jobs.insert(&row.job);
            }
            if !cards.insert(&row.card_id) {
                ambiguous_cards.insert(&row.card_id);
            }
        }
        if !ambiguous_jobs.is_empty() || !ambiguous_cards.is_empty() {
            errors.push("ambiguous waiting job or approval".into());
            let unique = rows
                .iter()
                .map(|row| {
                    !ambiguous_jobs.contains(&row.job) && !ambiguous_cards.contains(&row.card_id)
                })
                .collect::<Vec<_>>();
            let mut keep = unique.into_iter();
            rows.retain(|_| keep.next().unwrap());
        }
        Ok((Jobs(rows), errors))
    }
}

/// Everything a press on View request must still identify. The app binds
/// this to the watch opening too, so reconnecting can't revive an old press.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    pub card: String,
    pub task: String,
    pub model: String,
    pub kind: String,
    opened_at_ms: i64,
    round: u64,
    created_at: i64,
}

impl Jobs {
    /// `computer` is the fingerprint of the watch's paired computer or None
    /// for the local watch, and `now` this computer's clock. A missing chat or a worker row is not a head job.
    pub fn media(
        &self,
        computer: Option<&str>,
        agent: &str,
        chat: &Key,
        cards: &Approvals,
        now: i64,
    ) -> Vec<Request> {
        let current = match computer {
            None => cards.read && cards.failed.is_none(),
            Some(id) => cards
                .listed_on(id)
                .is_some_and(|list| list.read && list.failed.is_none()),
        };
        if !current || chat.0.is_empty() || chat.1.is_empty() {
            return Vec::new();
        }
        self.0
            .iter()
            .filter_map(|row| {
                let target = row.chat.as_ref()?;
                if row.job.module != Op::ColliculusResult.module()
                    || row.from.kind != "head"
                    || row.agent_id != agent
                    || target.harness != chat.0
                    || target.session != chat.1
                    || cards.computer_of(&row.card_id) != computer
                {
                    return None;
                }
                let card = row.listed_card(cards)?;
                let now = cards.clock_on(computer).their_time(now);
                let scope = card.spend_scope.as_ref()?;
                let Spending::Media(request) = &scope.kind else {
                    return None;
                };
                // The card's subject is its filer, Spending Tracker. The scope
                // names the Fonso that spends, and it must be this row's owner.
                if card.state != "pending"
                    || card.expires_at.is_some_and(|end| end <= now)
                    || scope.agent_id.as_deref() != Some(agent)
                {
                    return None;
                }
                Some(Request {
                    card: row.card_id.clone(),
                    task: row.job.key.clone(),
                    model: request.media.model.clone(),
                    kind: request.media.kind.clone(),
                    opened_at_ms: row.opened_at_ms,
                    round: card.round,
                    created_at: card.created_at,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod media_card_tests;
#[cfg(test)]
mod tests;
