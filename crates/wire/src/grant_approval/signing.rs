use std::{
    sync::{Arc, Mutex, Weak},
    time::Instant,
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::TimeZone;
use serde_json::{Value, json};

use super::{
    ConfirmationFacts, Current, Intent, Refusal, Rules,
    checks::{ChoiceFacts, OpenFacts},
    slots::State,
    under_way::Parts,
};
use crate::{
    gate::Gate,
    signable::{Signable, Single, Unsigned},
    wire::{Op, paired_approval::local::LocalPlan, vault_cards::secret_approve_request},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignError {
    Cancelled,
    Failed,
    /// The person couldn't be asked just now, or the key's store couldn't be
    /// used. A later press may go through.
    Unavailable,
    /// The person's account on this computer has no password to ask for.
    NoPassword,
    /// The Credential Vault has no key for this computer any more, or doesn't
    /// answer this app.
    KeyGone,
    /// The Credential Vault doesn't sign this text.
    NotSignable,
}

/// The one text that stands for a whole card and the facts of its one
/// confirmation, authorized by one consumed press.
///
/// A caller can use an input supplied by the rules once:
/// ```
/// use alfonso_wire::grant_approval::{SignError, Signer, SigningInput};
/// fn once(signer: &impl Signer, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
///     let _ = (input.text().len(), input.confirmation().title());
///     signer.sign(input)
/// }
/// ```
/// Neither a substitute input nor a copy can be made:
/// ```compile_fail,E0451
/// use alfonso_wire::grant_approval::SigningInput;
/// fn substitute(input: SigningInput<'_>) {
///     let _ = SigningInput { text: &[], ..input };
/// }
/// ```
/// ```compile_fail,E0599
/// use alfonso_wire::grant_approval::SigningInput;
/// fn copy(input: SigningInput<'_>) -> SigningInput<'_> { input.clone() }
/// ```
/// ```compile_fail,E0382
/// use alfonso_wire::grant_approval::{Signer, SigningInput};
/// fn twice(signer: &impl Signer, input: SigningInput<'_>) {
///     let _ = signer.sign(input);
///     let _ = signer.sign(input);
/// }
/// ```
pub struct SigningInput<'a> {
    text: &'a [u8],
    unsigned: &'a Unsigned,
    confirmation: &'a ConfirmationFacts,
    public: &'a [u8],
    reservation: &'a Reservation,
}

impl SigningInput<'_> {
    /// What to sign, for the whole card.
    pub fn text(&self) -> &[u8] {
        self.text
    }

    pub fn confirmation(&self) -> &ConfirmationFacts {
        self.confirmation
    }

    /// The registered public key. If the store has changed, do not even
    /// ask for confirmation with the replacement key.
    pub fn public(&self) -> &[u8] {
        self.public
    }

    /// The call that has the Credential Vault ask the person and sign the
    /// text, for a card whose registered key the vault keeps; None for a key
    /// of the system's own store. A signature it gives is used only while the
    /// press still holds its card, and is never asked for twice by itself.
    pub fn vault_call(&self) -> Option<LocalPlan> {
        let allow = self.reservation.choice.allow()?;
        allow.binding.as_ref().filter(|one| one.is_the_vaults())?;
        allow.review.vault_call(self.unsigned)
    }

    /// Whether the press still holds its card: a closed window, a changed
    /// card or key, or a passed deadline has given it back. A signer looks
    /// once more after the person confirmed, before it signs.
    pub fn is_reserved(&self) -> bool {
        self.reservation.is_reserved()
    }
}

/// Confirm the supplied facts with the person once and sign the supplied text
/// once with the approval key, only on confirmation.
pub trait Signer {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError>;
}

/// The result of spending a press. Only an Allow that signs calls a signer.
pub enum Started {
    Sign(SigningJob),
    Ready(AnswerRequest),
}

impl Started {
    pub fn is_reserved(&self) -> bool {
        match self {
            Self::Sign(job) => job.reservation.is_reserved(),
            Self::Ready(request) => request.reservation.is_reserved(),
        }
    }
}

/// The one confirmation a press asks for and the one signature it gives. Drop
/// it to abandon the press before signing, or run it apart from the rules
/// while the confirmation is pending.
pub struct SigningJob {
    reservation: Reservation,
    unsigned: Unsigned,
}

impl SigningJob {
    /// Whether the press still holds its card ([`SigningInput::is_reserved`]).
    pub fn is_reserved(&self) -> bool {
        self.reservation.is_reserved()
    }

    /// Calls `signer` once, for the whole card.
    pub fn run(self, signer: &impl Signer) -> SigningResult {
        let Self {
            reservation,
            unsigned,
        } = self;
        let allow = reservation.choice.allow().expect("only Allow signs");
        // Never hold the slot lock across confirmation: the owning window
        // must be able to retire the opening while the signer is waiting.
        let signature = if reservation.is_reserved() {
            signer.sign(SigningInput {
                text: &unsigned.text,
                unsigned: &unsigned,
                confirmation: &allow.displayed.confirmation,
                public: allow.key().public(),
                reservation: &reservation,
            })
        } else {
            Err(SignError::Cancelled)
        };
        SigningResult {
            reservation,
            unsigned,
            signature,
        }
    }
}

/// The signer's reply, not usable as a request until the rules check it.
pub struct SigningResult {
    reservation: Reservation,
    unsigned: Unsigned,
    signature: Result<Vec<u8>, SignError>,
}

/// An inert, one-shot consent answer. Dropping it releases its reservation.
pub struct AnswerRequest {
    pub(super) reservation: Reservation,
    /// What the vault is asked first, for a card with connections.
    pub(super) vault: Option<VaultParams>,
    pub(super) params: Value,
}

/// One approval of the card's requests to the vault.
pub(super) struct VaultParams {
    pub(super) op: Op,
    pub(super) params: Value,
    /// The requests it must grant, every one of them.
    pub(super) requests: Vec<String>,
}

impl AnswerRequest {
    fn declines(reservation: Reservation) -> Self {
        let params = Self::choice(&reservation.facts, "decline");
        Self {
            reservation,
            vault: None,
            params,
        }
    }

    /// The answer that allows a card with connections alone on this computer:
    /// its vault asks the person itself about the unsigned envelope.
    fn asks_vault(reservation: Reservation, issued_at_ms: i64) -> Option<Self> {
        let review = &reservation.choice.allow()?.review;
        let (vault, params) = Self::unsigned_params(&reservation.facts, review, issued_at_ms)?;
        Some(Self {
            reservation,
            vault,
            params,
        })
    }

    /// What [`Self::asks_vault`] sends for `review`.
    pub(super) fn unsigned_params(
        facts: &OpenFacts,
        review: &Signable,
        issued_at_ms: i64,
    ) -> Option<Parts> {
        let params = Self::choice(facts, review.allow_choice());
        let envelope = review.unsigned_envelope(issued_at_ms)?;
        let request = secret_approve_request(&envelope, &facts.key.id).ok()?;
        let vault = VaultParams {
            op: request.op,
            params: request.params,
            requests: review.vault_requests(),
        };
        Some((Some(vault), params))
    }

    /// The answer that allows the whole card with its one signature.
    fn allows(reservation: Reservation, unsigned: Unsigned, signature: &[u8]) -> Self {
        let review = &reservation.choice.allow().expect("only Allow signs").review;
        let (vault, params) = Self::signed_params(&reservation.facts, review, unsigned, signature);
        Self {
            reservation,
            vault,
            params,
        }
    }

    /// What [`Self::allows`] sends for `review`.
    pub(super) fn signed_params(
        facts: &OpenFacts,
        review: &Signable,
        unsigned: Unsigned,
        signature: &[u8],
    ) -> Parts {
        let mut params = Self::choice(facts, review.allow_choice());
        if let Some(hour) = &unsigned.hour {
            params["issuedAtMs"] = hour.at.into();
        }
        let Unsigned {
            fingerprint,
            digests,
            envelope,
            ..
        } = unsigned;
        let signature = URL_SAFE_NO_PAD.encode(signature);
        let vault = envelope.map(|envelope| {
            let mut params = json!({
                "envelope_b64url": envelope.base64url(),
                "signature_b64url": signature,
            });
            if let Some(digests) = &digests {
                params["digests"] = json!(digests);
            }
            VaultParams {
                op: Op::VaultSecretApproveSigned,
                params,
                requests: review.vault_requests(),
            }
        });
        let mut signed = json!({"signer": fingerprint, "signature_b64url": signature});
        match (digests, review.single()) {
            (Some(digests), _) => {
                signed["digests"] = digests.into();
                params["grantListSignature"] = signed;
            }
            (None, Single::Permission) => params["grantSignature"] = signed,
            (None, Single::Key(grant_id)) => {
                signed["grant_id"] = grant_id.into();
                params["grantSignatures"] = json!([signed]);
            }
            // The vault alone takes this signature.
            (None, Single::Vault) => {}
        }
        (vault, params)
    }

    fn choice(facts: &OpenFacts, choice: &str) -> Value {
        json!({
            "elicitationId": facts.key.id,
            "choiceId": choice,
            "clientFeatures": facts.answer_features,
        })
    }

    #[cfg(test)]
    pub(super) fn params(&self) -> &Value {
        &self.params
    }

    #[cfg(test)]
    pub(super) fn vault_params(&self) -> Option<&Value> {
        self.vault.as_ref().map(|vault| &vault.params)
    }
}

/// Abandoning an attempt before it reaches transport releases only its own slot reservation.
pub(super) struct Reservation {
    pub(super) state: Weak<Mutex<State>>,
    pub(super) facts: Arc<OpenFacts>,
    pub(super) choice: Arc<ChoiceFacts>,
    pub(super) token: u64,
}

impl Reservation {
    fn is_reserved(&self) -> bool {
        self.state.upgrade().is_some_and(|state| {
            state
                .lock()
                .unwrap()
                .is_reserved(&self.facts.key, self.token)
        })
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state
                .lock()
                .unwrap()
                .release_reserved(&self.facts.key, self.token);
        }
    }
}

impl Rules {
    /// Spend the gate once, even on a closed opening or busy slot. No I/O
    /// occurs here; the job or inert request owns the reservation.
    pub fn start(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        gate: &mut Gate,
        now: Instant,
        intent: Intent,
    ) -> Result<Started, Refusal> {
        let authorized = gate.consume_grant(&intent.operation, intent.window, now);
        self.recheck(current);
        authorized.map_err(|_| Refusal::NotAuthorized)?;
        self.begin(current, intent)
    }

    /// The part of [`Self::start`] after its press was used, by it or by a
    /// first Allow ([`Self::start_carried`]).
    pub(super) fn begin(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        intent: Intent,
    ) -> Result<Started, Refusal> {
        let valid = current
            .choice_facts(&intent.facts, intent.choice.decision())
            .as_ref()
            == Some(intent.choice.as_ref());
        let token = self.state.lock().unwrap().reserve(&intent, valid)?;
        let reservation = Reservation {
            state: Arc::downgrade(&self.state),
            facts: intent.facts,
            choice: intent.choice,
            token,
        };
        let Some(allow) = reservation.choice.allow() else {
            return Ok(Started::Ready(AnswerRequest::declines(reservation)));
        };
        let envelope_issued_at_ms = current.vault_issued_at(&reservation.facts.key.id);
        if allow.binding.is_none() {
            return AnswerRequest::asks_vault(reservation, envelope_issued_at_ms)
                .map(Started::Ready)
                .ok_or(Refusal::Unavailable);
        }
        let unsigned = if allow.review.hour_id().is_some() {
            // One timestamp for the record, the OS or vault confirmation,
            // and the answer. Never sample it again after confirmation.
            let at = current
                .hour_start(&reservation.facts)
                .ok_or(Refusal::Unavailable)?;
            allow
                .review
                .issue_hour(at, hex::encode(allow.key().fingerprint()))
        } else {
            allow.review.unsigned(allow.key(), envelope_issued_at_ms)
        }
        .ok_or(Refusal::Unavailable)?;
        Ok(Started::Sign(SigningJob {
            reservation,
            unsigned,
        }))
    }

    /// Check the live opening and Allow facts again after the person confirms,
    /// then verify the signature before giving it to the request.
    pub fn signing_finished(
        &mut self,
        current: &Current<'_, impl TimeZone>,
        signed: SigningResult,
    ) -> Result<AnswerRequest, Refusal> {
        let SigningResult {
            reservation,
            unsigned,
            signature,
        } = signed;
        self.recheck(current);
        // Rechecking releases the reservation if the dialog, observed grant,
        // registration or confirmation facts no longer match the press.
        if !reservation.state.ptr_eq(&Arc::downgrade(&self.state)) || !reservation.is_reserved() {
            return Err(Refusal::Unavailable);
        }
        let signature = signature.map_err(Refusal::Signing)?;
        let allow = reservation.choice.allow().expect("only Allow signs");
        if !allow.key().verify(&unsigned.text, &signature) {
            return Err(Refusal::UnverifiedSignature);
        }
        Ok(AnswerRequest::allows(reservation, unsigned, &signature))
    }
}
