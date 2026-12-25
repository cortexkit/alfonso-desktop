//! Gated approval of a paired computer's vault access card. The vault makes
//! the grant; Cingulate records the choice only after the vault succeeds.
//! These rules produce intents, not calls, and do not select a connection.

use std::{collections::HashMap, sync::Arc, time::Instant};

use serde_json::Value;

use crate::{
    approval_registration::{Rules as Registration, VaultBinding},
    gate::{Gate, Operation, Refusal},
    vault_access_view,
    wire::{
        Op, consent, request,
        vault_approval::{Statement, paired},
        vault_cards::{Access, AccessKind, VaultCard},
    },
};

mod signing;
pub use signing::{SignError, Signer, SigningInput, SigningJob, SigningResult};

#[cfg(test)]
mod tests;

const ALLOW: &str = "allow";

/// A card from the named computer's approvals list. At each completion the
/// caller supplies the current card, or none if it was withdrawn or closed.
#[derive(Clone, Copy)]
pub struct CardOnComputer<'a> {
    pub computer: &'a str,
    pub card: &'a consent::Card,
    /// That computer's clock, on which the card and its request end. Every
    /// other time the rules take, and the one they sign, is this computer's.
    pub clock: consent::served_time::Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllowError {
    Unsupported,
    NotPending,
    NotReady,
    Envelope(paired::PrepareError),
    RoundUnavailable,
    Gate(Refusal),
    Stale,
    Sign(SignError),
    SignatureDoesNotVerify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultOutcome {
    Succeeded,
    Refused,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundState {
    Reserved,
    /// Once the request leaves the rules the round is spent, even with no
    /// vault reply or with no choice recorded at Cingulate.
    Issued(Option<VaultOutcome>),
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Round {
    computer: String,
    pairing: String,
    card: String,
    round: u64,
}

enum Phase {
    Signing(Arc<()>),
    Vault(Arc<()>),
    Settled(VaultOutcome),
}

/// An allow fixes one envelope without reserving the round or signing anything.
pub struct PreparedAllow {
    round: Round,
    access: Access,
    binding: VaultBinding,
    envelope: paired::Envelope,
}

impl PreparedAllow {
    pub fn operation(&self) -> Operation {
        Operation {
            kind: "vault_card.allow",
            target: components([&self.round.computer, &self.round.card]),
            choice: components([
                &hex::encode(self.envelope.sha256()),
                &self.round.round.to_string(),
                ALLOW,
                &self.round.pairing,
                &hex::encode(self.binding.presence.approval_key.fingerprint()),
                &hex::encode(self.binding.deposit_fingerprint),
            ]),
        }
    }

    fn check_current(
        &self,
        current: CardOnComputer<'_>,
        registration: &Registration,
        now_ms: i64,
    ) -> Result<(), AllowError> {
        if current.computer != self.round.computer
            || current.card.id != self.round.card
            || current.card.round != self.round.round
            || access_grant(current, ALLOW, now_ms)? != &self.access
            || registration.vault_binding(current.computer).as_ref() != Some(&self.binding)
        {
            return Err(AllowError::Stale);
        }
        Ok(())
    }
}

fn components<const N: usize>(parts: [&str; N]) -> String {
    parts.map(|part| format!("{}:{part}", part.len())).concat()
}

fn access_grant<'a>(
    current: CardOnComputer<'a>,
    choice: &str,
    now_ms: i64,
) -> Result<&'a Access, AllowError> {
    let CardOnComputer { card, clock, .. } = current;
    // Both the paired Cingulate answer and the signed vault request must be
    // evidenced. A paired listing alone does not establish the vault request.
    let Some(Ok(VaultCard::Access(access))) = &card.vault else {
        return Err(AllowError::Unsupported);
    };
    if card.kind != vault_access_view::KIND
        || !matches!(access.kind, AccessKind::Grant(_))
        || choice != ALLOW
        || !card
            .options
            .iter()
            .any(|option| option.id == choice && option.effect == "grant")
        || !card.inputs.is_empty()
        || card.picks.is_some()
        || card.every_computer
    {
        return Err(AllowError::Unsupported);
    }
    if card.state != "pending"
        || card.expires_at != Some(access.expires_at_ms)
        || clock.their_time(now_ms) >= access.expires_at_ms
    {
        return Err(AllowError::NotPending);
    }
    Ok(access)
}

/// Already issued by the rules. It is not a request for the local vault,
/// despite sharing that method. The paired transport must not retry it.
pub struct VaultRequest {
    body: Value,
    receipt: VaultReceipt,
}

impl VaultRequest {
    pub fn into_parts(self) -> (String, Value, VaultReceipt) {
        (
            self.receipt.prepared.round.computer.clone(),
            self.body,
            self.receipt,
        )
    }
}

pub struct VaultReceipt {
    prepared: PreparedAllow,
    attempt: Arc<()>,
}

/// The one choice intent. The round stays spent if its acknowledgement is lost.
pub struct ChoiceIntent {
    computer: String,
    round: u64,
    body: Vec<u8>,
}

impl ChoiceIntent {
    /// The destination, the checked card round, and the choice-only Cingulate request.
    pub fn into_parts(self) -> (String, u64, Vec<u8>) {
        (self.computer, self.round, self.body)
    }
}

/// In-memory reservations and spent rounds. An answered or closed card read
/// from the other computer is the only protection left after a restart.
#[derive(Default)]
pub struct Rules {
    rounds: HashMap<Round, Phase>,
}

impl Rules {
    pub fn prepare(
        &self,
        current: CardOnComputer<'_>,
        registration: &Registration,
        choice: &str,
        now_ms: i64,
    ) -> Result<PreparedAllow, AllowError> {
        let access = access_grant(current, choice, now_ms)?;
        let issued_at_ms = current.clock.issued_at(now_ms);
        if issued_at_ms >= access.expires_at_ms {
            return Err(AllowError::NotPending);
        }
        let binding = registration
            .vault_binding(current.computer)
            .ok_or(AllowError::NotReady)?;
        let round = Round {
            computer: current.computer.into(),
            pairing: binding.presence.facts.pairing.pairing_id.clone(),
            card: current.card.id.clone(),
            round: current.card.round,
        };
        if self.rounds.contains_key(&round) {
            return Err(AllowError::RoundUnavailable);
        }
        let statement = Statement {
            request_id: access.request_id.clone(),
            statement_b64url: access.statement_b64url.clone(),
        };
        let envelope = paired::prepare(
            paired::Form::Access(&statement),
            &binding.presence.facts,
            issued_at_ms,
        )
        .map_err(AllowError::Envelope)?;
        Ok(PreparedAllow {
            round,
            access: access.clone(),
            binding,
            envelope,
        })
    }

    pub fn start_allow(
        &mut self,
        current: CardOnComputer<'_>,
        registration: &Registration,
        prepared: PreparedAllow,
        gate: &mut Gate,
        monotonic: Instant,
        now_ms: i64,
    ) -> Result<SigningJob, AllowError> {
        let check = prepared.check_current(current, registration, now_ms);
        // Consume even a stale press; it must not become usable if the old
        // card or registration later reappears.
        gate.consume(&prepared.operation(), monotonic)
            .map_err(AllowError::Gate)?;
        check?;
        let std::collections::hash_map::Entry::Vacant(slot) =
            self.rounds.entry(prepared.round.clone())
        else {
            return Err(AllowError::RoundUnavailable);
        };
        let attempt = Arc::new(());
        slot.insert(Phase::Signing(attempt.clone()));
        Ok(SigningJob { prepared, attempt })
    }

    pub fn finish_signing(
        &mut self,
        signed: SigningResult,
        current: Option<CardOnComputer<'_>>,
        registration: &Registration,
        now_ms: i64,
    ) -> Result<VaultRequest, AllowError> {
        let SigningResult {
            prepared,
            attempt,
            signature,
        } = signed;
        if !matches!(self.rounds.get(&prepared.round), Some(Phase::Signing(held)) if Arc::ptr_eq(held, &attempt))
        {
            return Err(AllowError::Stale);
        }
        // No vault request exists yet. Failure or cancellation can release
        // this reservation but cannot change a different attempt.
        self.rounds.remove(&prepared.round);
        prepared.check_current(current.ok_or(AllowError::Stale)?, registration, now_ms)?;
        let signature = signature.map_err(AllowError::Sign)?;
        if !prepared
            .binding
            .presence
            .approval_key
            .verify(prepared.envelope.bytes(), &signature)
        {
            return Err(AllowError::SignatureDoesNotVerify);
        }
        let body = prepared
            .envelope
            .request(&signature)
            .ok_or(AllowError::Unsupported)?;
        self.rounds
            .insert(prepared.round.clone(), Phase::Vault(attempt.clone()));
        Ok(VaultRequest {
            body,
            receipt: VaultReceipt { prepared, attempt },
        })
    }

    pub fn finish_vault(
        &mut self,
        receipt: VaultReceipt,
        outcome: VaultOutcome,
        current: Option<CardOnComputer<'_>>,
        registration: &Registration,
        now_ms: i64,
    ) -> Option<ChoiceIntent> {
        let VaultReceipt { prepared, attempt } = receipt;
        let phase = self.rounds.get_mut(&prepared.round)?;
        if !matches!(phase, Phase::Vault(held) if Arc::ptr_eq(held, &attempt)) {
            return None;
        }
        *phase = Phase::Settled(outcome);
        if outcome != VaultOutcome::Succeeded {
            return None;
        }
        let current = current?;
        prepared.check_current(current, registration, now_ms).ok()?;
        let (_, _, body) = request(
            Op::ConsentAnswer,
            &consent::access_answer_params(current.card, ALLOW),
        );
        Some(ChoiceIntent {
            computer: prepared.round.computer,
            round: prepared.round.round,
            body,
        })
    }

    pub fn round_state(
        &self,
        computer: &str,
        pairing: &str,
        card: &str,
        round: u64,
    ) -> Option<RoundState> {
        let key = Round {
            computer: computer.into(),
            pairing: pairing.into(),
            card: card.into(),
            round,
        };
        Some(match self.rounds.get(&key)? {
            Phase::Signing(_) => RoundState::Reserved,
            Phase::Vault(_) => RoundState::Issued(None),
            Phase::Settled(outcome) => RoundState::Issued(Some(*outcome)),
        })
    }
}
