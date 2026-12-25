use std::{sync::Arc, time::Instant};

use sha2::{Digest as _, Sha256};

use crate::{
    gate::{Gate, Operation, Refusal},
    wire::paired_approval::presence::{presence_approve, presence_decline, presence_statement},
};

use super::{
    Availability, Entry, Phase, Plan, PresenceBinding, Receipt, Registration, Rules, ShortOpening,
    Watch,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Decline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerError {
    Gate(Refusal),
    Unavailable(Availability),
    Stale,
    Sign(SignError),
    SignatureDoesNotVerify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignError {
    Cancelled,
    Failed,
}

/// The exact statement bytes authorized by one consumed press.
///
/// Callers cannot manufacture a signing input:
/// ```compile_fail,E0423
/// use alfonso_wire::presence_approval::SigningInput;
/// let input = SigningInput("different statement".into());
/// ```
/// Nor can they clone one:
/// ```compile_fail,E0599
/// use alfonso_wire::presence_approval::SigningInput;
/// fn copy(input: SigningInput) -> SigningInput { input.clone() }
/// ```
/// The signer takes it by value, so a second call cannot use the same input:
/// ```compile_fail,E0382
/// use alfonso_wire::presence_approval::{Signer, SigningInput};
/// fn twice(signer: impl Signer, input: SigningInput) {
///     let _ = signer.sign(input);
///     let _ = signer.sign(input);
/// }
/// ```
pub struct SigningInput(Arc<str>);

impl SigningInput {
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// Run the computer's check and sign with the paired approval key.
pub trait Signer {
    fn sign(&self, input: SigningInput) -> Result<Vec<u8>, SignError>;
}

#[derive(PartialEq, Eq)]
enum Answer {
    Approve(Arc<str>),
    Decline,
}

/// Preparation is pure. It names what a press would authorize but reserves
/// nothing and cannot be changed into another decision by the caller.
#[derive(PartialEq, Eq)]
pub struct PreparedAnswer {
    watch: Watch,
    opening: ShortOpening,
    request_id: String,
    expires_at_ms: u64,
    binding: PresenceBinding,
    answer: Answer,
}

impl PreparedAnswer {
    pub fn operation(&self) -> Operation {
        let generation = self.watch.generation.to_string();
        let key = hex::encode(self.binding.approval_key.fingerprint());
        let (kind, choice) = match &self.answer {
            Answer::Approve(statement) => (
                "presence.approve",
                components([
                    &hex::encode(Sha256::digest(statement.as_bytes())),
                    &generation,
                    &key,
                ]),
            ),
            Answer::Decline => (
                "presence.decline",
                // Decline sends no statement, so the press names the expiry
                // and key explicitly as well as the pairing and live watch.
                components([
                    &self.binding.facts.pairing.pairing_id,
                    &generation,
                    &self.expires_at_ms.to_string(),
                    &key,
                ]),
            ),
        };
        Operation {
            kind,
            target: components([&self.watch.computer, &self.request_id]),
            choice,
        }
    }
}

fn components<const N: usize>(parts: [&str; N]) -> String {
    parts.map(|part| format!("{}:{part}", part.len())).concat()
}

#[cfg(test)]
#[test]
fn presence_operation_components_use_utf8_lengths_and_preserve_boundaries() {
    assert_eq!(components(["é", "a:b"]), "2:é3:a:b");
    assert_ne!(components(["alpha", "beta"]), components(["alphab", "eta"]));
    assert_ne!(components(["1:a", "b"]), components(["a", "1:b"]));
}

/// Authorized work to run away from the rules so the watch, clock and
/// registration can change while the signer waits for the person's check.
pub struct SigningJob<S> {
    signer: S,
    input: SigningInput,
    prepared: PreparedAnswer,
    receipt: Receipt,
}

impl<S: Signer> SigningJob<S> {
    pub fn run(self) -> SigningResult {
        SigningResult {
            result: self.signer.sign(self.input),
            prepared: self.prepared,
            receipt: self.receipt,
        }
    }

    /// Return a job cancelled before it ran, so the rules release its reservation.
    pub fn cancel(self) -> SigningResult {
        SigningResult {
            result: Err(SignError::Cancelled),
            prepared: self.prepared,
            receipt: self.receipt,
        }
    }
}

pub struct SigningResult {
    result: Result<Vec<u8>, SignError>,
    prepared: PreparedAnswer,
    receipt: Receipt,
}

/// The one answer plan issued for this attempt. Its receipt settles the queue
/// when the caller has the transport outcome. The caller must not resend it.
pub struct Send {
    plan: Plan,
    receipt: Receipt,
}

impl Send {
    pub fn into_parts(self) -> (Plan, Receipt) {
        (self.plan, self.receipt)
    }
}

impl Rules {
    pub fn prepare(
        &self,
        registration: &Registration,
        computer: &str,
        request_id: &str,
        decision: Decision,
        now_ms: u64,
    ) -> Result<PreparedAnswer, AnswerError> {
        let entry = self
            .queue
            .iter()
            .find(|entry| {
                entry.has_id(computer, request_id) && !matches!(entry.phase, Phase::Ended)
            })
            .ok_or(AnswerError::Stale)?;
        let availability = self.availability(entry, registration, now_ms);
        let answer = match (availability, decision) {
            (Availability::Answerable | Availability::BadStatement, Decision::Decline) => {
                Answer::Decline
            }
            (Availability::Answerable, Decision::Approve) => Answer::Approve(
                presence_statement(&entry.request)
                    .map_err(|_| AnswerError::Unavailable(Availability::BadStatement))?
                    .into(),
            ),
            _ => return Err(AnswerError::Unavailable(availability)),
        };
        Ok(PreparedAnswer {
            watch: entry.watch.clone(),
            opening: entry.opening.clone(),
            request_id: request_id.into(),
            expires_at_ms: entry.request.expires_at_ms,
            binding: entry
                .binding(registration)
                .map_err(AnswerError::Unavailable)?,
            answer,
        })
    }

    fn consume(
        &mut self,
        registration: &Registration,
        prepared: &PreparedAnswer,
        decision: Decision,
        gate: &mut Gate,
        now: Instant,
        now_ms: u64,
    ) -> Result<&mut Entry, AnswerError> {
        let current = self.prepare(
            registration,
            &prepared.watch.computer,
            &prepared.request_id,
            decision,
            now_ms,
        );
        // Even a refused attempt spends its press. If the operation changed,
        // consume compares against the newly validated operation, not the old one.
        let operation = current.as_ref().unwrap_or(prepared).operation();
        gate.consume(&operation, now).map_err(AnswerError::Gate)?;
        if current? != *prepared {
            return Err(AnswerError::Stale);
        }
        self.entry_mut(&prepared.watch.computer, &prepared.request_id)
            .ok_or(AnswerError::Stale)
    }

    pub fn start_approve<S: Signer>(
        &mut self,
        registration: &Registration,
        prepared: PreparedAnswer,
        gate: &mut Gate,
        now: Instant,
        now_ms: u64,
        signer: S,
    ) -> Result<SigningJob<S>, AnswerError> {
        let entry = self.consume(
            registration,
            &prepared,
            Decision::Approve,
            gate,
            now,
            now_ms,
        )?;
        let Answer::Approve(statement) = &prepared.answer else {
            return Err(AnswerError::Stale);
        };
        let receipt = Receipt::new(prepared.watch.clone(), prepared.request_id.clone());
        entry.phase = Phase::Signing(receipt.clone());
        Ok(SigningJob {
            signer,
            input: SigningInput(statement.clone()),
            prepared,
            receipt,
        })
    }

    pub fn finish_signing(
        &mut self,
        registration: &Registration,
        signed: SigningResult,
        now_ms: u64,
    ) -> Result<Send, AnswerError> {
        let SigningResult {
            result,
            prepared,
            receipt,
        } = signed;
        let live = self.is_live(&prepared.watch);
        let entry = self
            .entry_mut(&prepared.watch.computer, &prepared.request_id)
            .filter(|entry| matches!(&entry.phase, Phase::Signing(held) if held.matches(&receipt)))
            .ok_or(AnswerError::Stale)?;
        // Only release our own reservation, and never move the request to a
        // new watch here. Only a fresh, identical notice can do that.
        entry.phase = Phase::Open;
        if !live
            || entry.watch != prepared.watch
            || now_ms >= entry.request.expires_at_ms
            || entry.binding(registration).ok().as_ref() != Some(&prepared.binding)
        {
            return Err(AnswerError::Stale);
        }
        let signature = result.map_err(AnswerError::Sign)?;
        let Answer::Approve(statement) = prepared.answer else {
            return Err(AnswerError::Stale);
        };
        if !prepared
            .binding
            .approval_key
            .verify(statement.as_bytes(), &signature)
        {
            return Err(AnswerError::SignatureDoesNotVerify);
        }
        let plan = presence_approve(
            &prepared.watch.computer,
            &prepared.request_id,
            &statement,
            &signature,
        );
        entry.phase = Phase::Sending(receipt.clone());
        Ok(Send { plan, receipt })
    }

    pub fn decline(
        &mut self,
        registration: &Registration,
        prepared: PreparedAnswer,
        gate: &mut Gate,
        now: Instant,
        now_ms: u64,
    ) -> Result<Send, AnswerError> {
        let entry = self.consume(
            registration,
            &prepared,
            Decision::Decline,
            gate,
            now,
            now_ms,
        )?;
        let plan = presence_decline(&prepared.watch.computer, &prepared.request_id);
        let receipt = Receipt::new(prepared.watch, prepared.request_id);
        entry.phase = Phase::Sending(receipt.clone());
        Ok(Send { plan, receipt })
    }
}
