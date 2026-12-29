use std::{collections::HashMap, sync::Arc, time::Instant};

use subc_client_rs::{AppConfirmAction, CallError};

use crate::{
    approval_registration::{ApprovalKey, PairingStamp},
    operator_review::{ReviewDeadlines, ReviewIdentity, ReviewOrigin},
    wire::{
        app_confirm,
        paired_approval::presence::{
            ReviewAnswerRefusal, ReviewAnswerReply, presence_approve, presence_decline,
            review_statement,
        },
    },
};

use super::{Availability, Plan, Registration, ReviewAuthority, ReviewRow, Rules};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewAnswerError {
    Stale,
    CheckCancelled,
    SigningFailed,
    SignatureDoesNotVerify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewAnswerStatus {
    Checking,
    Sending,
    CheckCancelled,
    SigningFailed,
    SignatureDoesNotVerify,
    NotSent,
    Acknowledged,
    Expired,
    NoLongerOpen,
    OutcomeUnknown,
    Refused(ReviewAnswerRefusal),
}

impl ReviewAnswerStatus {
    pub(super) fn blocks(self) -> Option<Availability> {
        match self {
            Self::Checking | Self::Sending | Self::Acknowledged => Some(Availability::Reserved),
            Self::OutcomeUnknown => Some(Availability::OutcomeUnknown),
            Self::Expired | Self::NoLongerOpen => Some(Availability::Expired),
            _ => None,
        }
    }
}

/// The prompt for one checked opening. It is not constructible from view text.
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewPrompt {
    identity: ReviewIdentity,
    authority: ReviewAuthority,
    computer: String,
    check_code: String,
}

/// A separate signing purpose from summary-only presence. The job supplies all
/// three of the prompt, statement and registered public key together.
pub struct ReviewSigningInput<'a> {
    prompt: &'a ReviewPrompt,
    statement: &'a str,
    key: &'a ApprovalKey,
}

impl<'a> ReviewSigningInput<'a> {
    /// Once the store has looked up the existing slot, check the exact prompt
    /// and slot before either asking the person or exposing the bytes to sign.
    pub fn authorize(
        self,
        prompt: &ReviewPrompt,
        slot_public_key: &[u8],
    ) -> Result<ReviewSigningMaterial<'a>, ReviewAnswerError> {
        if self.prompt != prompt || self.key.public() != slot_public_key {
            return Err(ReviewAnswerError::SigningFailed);
        }
        Ok(ReviewSigningMaterial(self))
    }
}

pub struct ReviewSigningMaterial<'a>(ReviewSigningInput<'a>);

impl ReviewSigningMaterial<'_> {
    pub fn as_bytes(&self) -> &[u8] {
        self.0.statement.as_bytes()
    }

    pub fn check_reason(&self) -> String {
        let prompt = self.0.prompt;
        format!(
            "Approve the review from {}. Check code {}.",
            prompt.computer, prompt.check_code
        )
    }

    /// Linux delegates the check to the marked app connection's typed SDK call.
    pub fn app_confirm_action(&self) -> AppConfirmAction {
        let prompt = self.0.prompt;
        app_confirm::approve_review(&prompt.computer, &prompt.check_code)
    }
}

/// Check and sign once with the hardware-bound registered approval key.
pub trait ReviewSigner {
    fn sign(&self, input: ReviewSigningInput<'_>) -> Result<Vec<u8>, super::SignError>;
}

pub struct ReviewSigningJob {
    prompt: ReviewPrompt,
    statement: String,
    key: ApprovalKey,
    receipt: ReviewAnswerReceipt,
}

impl ReviewSigningJob {
    pub fn prompt(&self) -> &ReviewPrompt {
        &self.prompt
    }

    pub fn run(self, signer: &impl ReviewSigner) -> ReviewSigningResult {
        let signature = signer.sign(ReviewSigningInput {
            prompt: &self.prompt,
            statement: &self.statement,
            key: &self.key,
        });
        ReviewSigningResult {
            job: self,
            signature,
        }
    }

    /// Use when the window abandons work before opening the system check.
    pub fn abandon(self, rules: &mut Rules) {
        rules.reviews.answers.release_check(&self.receipt);
    }
}

pub struct ReviewSigningResult {
    job: ReviewSigningJob,
    signature: Result<Vec<u8>, super::SignError>,
}

impl ReviewSigningResult {
    /// A cover, transfer or replacement can invalidate the window's press even
    /// when the daemon still holds the review. Do not release a send in that case.
    pub fn abandon(self, rules: &mut Rules) {
        self.job.abandon(rules);
    }
}

/// A result from transport can settle only the exact attempt that sent it.
#[derive(Clone)]
pub struct ReviewAnswerReceipt {
    identity: ReviewIdentity,
    token: Arc<()>,
}

impl ReviewAnswerReceipt {
    pub(super) fn matches(&self, other: &Self) -> bool {
        self.identity == other.identity && Arc::ptr_eq(&self.token, &other.token)
    }
}

/// Move the plan into the live route once. A missing reply does not authorize
/// building or sending it again.
pub struct ReviewSend {
    plan: Plan,
    receipt: ReviewAnswerReceipt,
}

impl ReviewSend {
    pub fn into_parts(self) -> (Plan, ReviewAnswerReceipt) {
        (self.plan, self.receipt)
    }
}

struct Attempt {
    token: Arc<()>,
    authority: ReviewAuthority,
    stamp: PairingStamp,
    reference: Option<String>,
    status: ReviewAnswerStatus,
}

impl Attempt {
    fn new(row: &ReviewRow<'_>, status: ReviewAnswerStatus) -> (ReviewAnswerReceipt, Self) {
        let token = Arc::new(());
        let receipt = ReviewAnswerReceipt {
            identity: row.facts.identity().clone(),
            token: token.clone(),
        };
        let attempt = Self {
            token,
            authority: row.opening.clone(),
            stamp: row.stamp.clone(),
            reference: row.request_ref.map(str::to_owned),
            status,
        };
        (receipt, attempt)
    }
}

/// A watch owns its notices, not the outcome of an answer handed to transport.
/// Keep the attempt across watch loss even if the review is never re-noticed.
#[derive(Default)]
pub(super) struct ReviewAttempts(HashMap<ReviewIdentity, Attempt>);

impl ReviewAttempts {
    pub(super) fn status(&self, row: &ReviewRow<'_>) -> Option<ReviewAnswerStatus> {
        let attempt = self.0.get(row.facts.identity())?;
        // A refusal that permits a new press belongs to the old opening only.
        (attempt.status.blocks().is_some() || attempt.authority == *row.opening)
            .then_some(attempt.status)
    }

    fn held(
        &mut self,
        receipt: &ReviewAnswerReceipt,
        status: ReviewAnswerStatus,
    ) -> Option<&mut Attempt> {
        self.0.get_mut(&receipt.identity).filter(|attempt| {
            attempt.status == status && Arc::ptr_eq(&attempt.token, &receipt.token)
        })
    }

    fn release_check(&mut self, receipt: &ReviewAnswerReceipt) {
        if self.held(receipt, ReviewAnswerStatus::Checking).is_some() {
            self.0.remove(&receipt.identity);
        }
    }

    pub(super) fn expire(&mut self, deadlines: &ReviewDeadlines, now: Instant) {
        self.0.retain(|identity, _| {
            deadlines
                .get(identity)
                .is_some_and(|deadline| !deadline.is_expired(now))
        });
    }

    pub(super) fn ended(&mut self, identity: &ReviewIdentity) {
        self.0.remove(identity);
    }

    /// An end can arrive first on a replacement watch. With no current slot,
    /// it must name one known review on this pairing, not merely an old id.
    pub(super) fn ended_without_open(
        &self,
        peer: &str,
        stamp: &PairingStamp,
        request_id: &str,
        reference: Option<&str>,
    ) -> Option<ReviewIdentity> {
        let mut matched = self.0.iter().filter(|(identity, attempt)| {
            matches!(identity.origin(), ReviewOrigin::Paired(origin) if origin == peer)
                && identity.request_id() == request_id
                && attempt.stamp == *stamp
                && attempt.reference.as_deref() == reference
        });
        let (identity, _) = matched.next()?;
        matched.next().is_none().then(|| identity.clone())
    }
}

impl Rules {
    #[cfg(test)]
    pub(super) fn recorded_review_dispatch(
        &mut self,
        authority: &ReviewAuthority,
        registration: &Registration,
        params: &serde_json::Value,
        now: Instant,
    ) -> ReviewAnswerReceipt {
        let job = self
            .start_review_approve(authority, registration, now)
            .unwrap();
        let receipt = job.receipt;
        self.reviews
            .answers
            .held(&receipt, ReviewAnswerStatus::Checking)
            .unwrap()
            .status = ReviewAnswerStatus::Sending;
        self.review_answer_dispatched(&receipt, params, registration, now);
        receipt
    }

    /// Remember the signed bytes only when the caller hands them to the live
    /// connection that carried the review.
    pub fn review_answer_dispatched(
        &mut self,
        receipt: &ReviewAnswerReceipt,
        params: &serde_json::Value,
        registration: &Registration,
        now: Instant,
    ) {
        let Some(attempt) = self
            .reviews
            .answers
            .held(receipt, ReviewAnswerStatus::Sending)
        else {
            return;
        };
        let authority = attempt.authority.clone();
        let Some((row, _)) = self.checked_review(&authority, registration, now) else {
            return;
        };
        if authority.watch.mode.results() {
            self.results.record_review(
                &authority.watch,
                params,
                receipt,
                row.stamp.clone(),
                row.facts.clone(),
                now,
            );
        }
    }

    /// Begin approval after the window consumes the press for this exact review.
    /// The window owns the shared verification reservation and must discard the
    /// continuation if its opening, reveal or authorization changes.
    pub fn start_review_approve(
        &mut self,
        authority: &ReviewAuthority,
        registration: &Registration,
        now: Instant,
    ) -> Result<ReviewSigningJob, ReviewAnswerError> {
        let (row, binding) = self
            .review_for_answer(authority, registration, now)
            .ok_or(ReviewAnswerError::Stale)?;
        let statement = review_statement(row.computer, row.facts, &binding.facts.pairing)
            .ok_or(ReviewAnswerError::Stale)?;
        let (receipt, attempt) = Attempt::new(&row, ReviewAnswerStatus::Checking);
        let job = ReviewSigningJob {
            prompt: ReviewPrompt {
                identity: row.facts.identity().clone(),
                authority: authority.clone(),
                computer: crate::visible_text::confirmation(row.facts.verified_computer_name())
                    .trim()
                    .to_owned(),
                check_code: row.facts.presentation().check_code().to_owned(),
            },
            statement,
            key: binding.approval_key.clone(),
            receipt,
        };
        self.reviews
            .answers
            .0
            .insert(job.receipt.identity.clone(), attempt);
        Ok(job)
    }

    /// Recheck the live review and registration after system verification. The
    /// caller also rechecks the exact window opening before releasing a send.
    pub fn finish_review_signing(
        &mut self,
        registration: &Registration,
        result: ReviewSigningResult,
        now: Instant,
    ) -> Result<ReviewSend, ReviewAnswerError> {
        let ReviewSigningResult { job, signature } = result;
        let receipt = job.receipt;
        let live_peer = self
            .checked_review(&job.prompt.authority, registration, now)
            .filter(|(row, binding)| {
                *row.facts.identity() == job.prompt.identity && binding.approval_key == job.key
            })
            .map(|(row, _)| row.computer.to_owned());
        let Some(peer) = live_peer else {
            self.reviews.answers.release_check(&receipt);
            return Err(ReviewAnswerError::Stale);
        };
        let attempt = self
            .reviews
            .answers
            .held(&receipt, ReviewAnswerStatus::Checking)
            .ok_or(ReviewAnswerError::Stale)?;
        let signature = match signature {
            Err(super::SignError::Cancelled) => {
                attempt.status = ReviewAnswerStatus::CheckCancelled;
                return Err(ReviewAnswerError::CheckCancelled);
            }
            Err(super::SignError::Failed) => {
                attempt.status = ReviewAnswerStatus::SigningFailed;
                return Err(ReviewAnswerError::SigningFailed);
            }
            Ok(signature) => signature,
        };
        if !job.key.verify(job.statement.as_bytes(), &signature) {
            attempt.status = ReviewAnswerStatus::SignatureDoesNotVerify;
            return Err(ReviewAnswerError::SignatureDoesNotVerify);
        }
        attempt.status = ReviewAnswerStatus::Sending;
        Ok(ReviewSend {
            plan: presence_approve(
                &peer,
                receipt.identity.request_id(),
                &job.statement,
                &signature,
            ),
            receipt,
        })
    }

    /// A separate Decline press issues the existing unsigned answer on the
    /// checked route. It has no signing job or system check.
    pub fn dispatch_review_decline(
        &mut self,
        authority: &ReviewAuthority,
        registration: &Registration,
        now: Instant,
    ) -> Result<ReviewSend, ReviewAnswerError> {
        let (row, _) = self
            .review_for_answer(authority, registration, now)
            .ok_or(ReviewAnswerError::Stale)?;
        let (receipt, attempt) = Attempt::new(&row, ReviewAnswerStatus::Sending);
        let plan = presence_decline(row.computer, receipt.identity.request_id());
        self.reviews
            .answers
            .0
            .insert(receipt.identity.clone(), attempt);
        Ok(ReviewSend { plan, receipt })
    }

    /// Settle the attempt, not the watch entry. Only a matching end can close
    /// an acknowledged review; missing or undecodable outcomes never retry it.
    pub fn review_answer_finished(
        &mut self,
        receipt: &ReviewAnswerReceipt,
        reply: Result<Vec<u8>, CallError>,
        now: Instant,
    ) -> Option<ReviewAnswerStatus> {
        let reply = ReviewAnswerReply::decode(reply);
        if matches!(reply, ReviewAnswerReply::NotSent) {
            self.results.review_not_sent(receipt);
        }
        if self
            .reviews
            .deadlines
            .get(&receipt.identity)?
            .is_expired(now)
        {
            return None;
        }
        let attempt = self
            .reviews
            .answers
            .held(receipt, ReviewAnswerStatus::Sending)?;
        let status = match reply {
            ReviewAnswerReply::Acknowledged => ReviewAnswerStatus::Acknowledged,
            ReviewAnswerReply::NotSent => ReviewAnswerStatus::NotSent,
            ReviewAnswerReply::NoLongerOpen => ReviewAnswerStatus::NoLongerOpen,
            ReviewAnswerReply::Expired => ReviewAnswerStatus::Expired,
            ReviewAnswerReply::OutcomeUnknown => ReviewAnswerStatus::OutcomeUnknown,
            ReviewAnswerReply::Refused(refusal) => ReviewAnswerStatus::Refused(refusal),
        };
        attempt.status = status;
        Some(status)
    }
}
