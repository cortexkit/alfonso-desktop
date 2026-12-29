use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::{
    approval_registration::PairingStamp, operator_review::ReviewFacts,
    wire::paired_approval::presence::AnswerResult,
};

use super::{
    Phase, PresenceRequest, Receipt, Registration, ReviewAnswerReceipt, Rules, ShortOpening, Watch,
};

const KEEP_FOR: Duration = Duration::from_secs(120);

pub enum AnswerFor {
    Short(Box<PresenceRequest>),
    Review(Box<ReviewFacts>),
}

pub struct AnswerOutcome {
    pub computer: String,
    pub answer_for: AnswerFor,
    pub counted: bool,
    pub causes: Vec<String>,
}

enum Answered {
    Short(Receipt, ShortOpening, Box<PresenceRequest>),
    Review(ReviewAnswerReceipt, PairingStamp, Box<ReviewFacts>),
}

struct Sent {
    watch: Watch,
    digest: [u8; 32],
    until: Instant,
    answered: Answered,
}

impl Sent {
    fn id(&self) -> &str {
        match &self.answered {
            Answered::Short(receipt, ..) => &receipt.request_id,
            Answered::Review(_, _, facts) => facts.identity().request_id(),
        }
    }

    fn pairing_matches(&self, registration: &Registration) -> bool {
        let computer = &self.watch.computer;
        match &self.answered {
            Answered::Short(_, _, request) => registration
                .last_known_facts(computer)
                .is_some_and(|facts| facts.pairing == request.pairing),
            Answered::Review(_, stamp, _) => registration
                .pairing_identity(computer)
                .is_some_and(|pairing| pairing.stamp() == stamp),
        }
    }
}

#[derive(Default)]
pub(super) struct Results(Vec<Sent>);

pub(super) fn answer_digest(params: &Value) -> Option<[u8; 32]> {
    let statement = params.get("statement")?.as_str()?;
    let signature = STANDARD.decode(params.get("signature")?.as_str()?).ok()?;
    let mut sha = Sha256::new();
    sha.update(statement.as_bytes());
    sha.update([0]);
    sha.update(signature);
    Some(sha.finalize().into())
}

impl Results {
    fn record(&mut self, watch: &Watch, params: &Value, answered: Answered, now: Instant) {
        self.expire(now);
        if watch.mode.results()
            && let Some(digest) = answer_digest(params)
        {
            let sent = Sent {
                watch: watch.clone(),
                digest,
                until: now + KEEP_FOR,
                answered,
            };
            if params.get("request_id").and_then(Value::as_str) == Some(sent.id()) {
                self.0.push(sent);
            }
        }
    }

    pub(super) fn record_review(
        &mut self,
        watch: &Watch,
        params: &Value,
        receipt: &ReviewAnswerReceipt,
        stamp: PairingStamp,
        facts: ReviewFacts,
        now: Instant,
    ) {
        self.record(
            watch,
            params,
            Answered::Review(receipt.clone(), stamp, Box::new(facts)),
            now,
        );
    }

    pub(super) fn short_not_sent(&mut self, receipt: &Receipt) {
        self.0.retain(
            |sent| !matches!(&sent.answered, Answered::Short(held, ..) if held.matches(receipt)),
        );
    }

    pub(super) fn review_not_sent(&mut self, receipt: &ReviewAnswerReceipt) {
        self.0.retain(
            |sent| !matches!(&sent.answered, Answered::Review(held, ..) if held.matches(receipt)),
        );
    }

    fn expire(&mut self, now: Instant) -> Option<Instant> {
        self.0.retain(|sent| now < sent.until);
        self.0.iter().map(|sent| sent.until).min()
    }
}

impl Rules {
    /// Remember the exact signed answer handed to transport, independently of
    /// the request's lifetime and of when (or whether) the call replies.
    pub fn short_answer_dispatched(&mut self, receipt: &Receipt, params: &Value, now: Instant) {
        if !receipt.watch.mode.results() {
            return;
        }
        let Some(entry) = self.queue.iter().find(|entry| {
            entry.has_id(&receipt.watch.computer, &receipt.request_id)
                && matches!(&entry.phase, Phase::Sending(held) if held.matches(receipt))
        }) else {
            return;
        };
        self.results.record(
            &receipt.watch,
            params,
            Answered::Short(
                receipt.clone(),
                entry.opening.clone(),
                Box::new(entry.request.clone()),
            ),
            now,
        );
    }

    /// Forget expired fingerprints even when there are no open requests, and
    /// give the caller the next time it needs to do so.
    pub fn expire_answer_results(&mut self, now: Instant) -> Option<Instant> {
        self.results.expire(now)
    }

    pub(super) fn apply_answer_result(
        &mut self,
        watch: &Watch,
        registration: &Registration,
        result: AnswerResult,
        now: Instant,
    ) -> Option<AnswerOutcome> {
        self.results.expire(now);
        let replaying = self.live.get(&watch.computer)?.replaying;
        let matches = |sent: &Sent| {
            // A replacement watch may speak for an earlier watch on the same
            // pairing, but only in the opening replay, not in its live notices.
            sent.watch.computer == watch.computer
                && (sent.watch == *watch || (replaying && sent.watch.generation < watch.generation))
                && sent.id() == result.request_id
                && sent.digest == result.digest
                && sent.pairing_matches(registration)
        };
        let index = self.results.0.iter().rposition(matches)?;
        let sent = self.results.0.remove(index);
        self.results.0.retain(|sent| !matches(sent));
        let answer_for = match sent.answered {
            Answered::Short(_, opening, request) => {
                if let Some(entry) = self.entry_mut(&watch.computer, &result.request_id)
                    && entry.opening == opening
                {
                    entry.phase = Phase::Ended;
                }
                AnswerFor::Short(request)
            }
            Answered::Review(_, _, facts) => {
                self.reviews.answer_result(watch, facts.identity());
                AnswerFor::Review(facts)
            }
        };
        Some(AnswerOutcome {
            computer: watch.computer.clone(),
            answer_for,
            counted: result.counted,
            causes: result.causes,
        })
    }
}
