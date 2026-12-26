//! One check of the person and one signature for one press.

use std::sync::{Arc, Weak};

use super::{Refusal, Review};
use crate::grant_approval::ConfirmationFacts;
use crate::second_key::{Offer, Statement};
use crate::signable::{Unsigned, unsigned_over};
use crate::wire::paired_approval::local::LocalPlan;
use crate::wire::paired_approval::{tap_key, vault_kept};

pub use crate::grant_approval::SignError;

/// The one text a press authorised, the question this computer asks before
/// it is signed, and the key it must be signed by.
///
/// A signer can't be given anything else to sign, nor sign twice from one:
/// ```compile_fail,E0451
/// use alfonso_wire::permission_sign::SigningInput;
/// fn substitute(input: SigningInput<'_>) {
///     let _ = SigningInput { text: &[], ..input };
/// }
/// ```
/// ```compile_fail,E0382
/// use alfonso_wire::permission_sign::{Signer, SigningInput};
/// fn twice(signer: &impl Signer, input: SigningInput<'_>) {
///     let _ = signer.sign(input);
///     let _ = signer.sign(input);
/// }
/// ```
pub struct SigningInput<'a> {
    text: &'a [u8],
    facts: &'a ConfirmationFacts,
    review: &'a Review,
    opening: &'a Weak<()>,
    offer: Option<&'a Offer>,
}

impl SigningInput<'_> {
    pub fn text(&self) -> &[u8] {
        self.text
    }

    pub fn confirmation(&self) -> &ConfirmationFacts {
        self.facts
    }

    /// The registered public key. A key store that holds another one must
    /// not even ask the person.
    pub fn public(&self) -> &[u8] {
        self.review.key.approval_key().public()
    }

    /// Whether the dialog of the press is still open and waits for this
    /// signature. A signer looks once more after the person confirmed.
    pub fn is_wanted(&self) -> bool {
        self.opening.strong_count() > 0
    }

    /// That this check also covers the second key, when what was pressed said
    /// so.
    pub fn second_key(&self) -> Option<&Offer> {
        self.offer
    }

    /// The call that has the Credential Vault sign, `second` too where that
    /// is given; none where the system's own store keeps the key. The vault
    /// asks the person first, but for a signature of the second key, which it
    /// gives for one everyday permission alone.
    pub fn vault_call(&self, second: Option<&Statement>) -> Option<LocalPlan> {
        if !self.review.key.is_the_vaults() {
            return None;
        }
        let records = &self.review.prepared.records;
        if self.review.by_press() {
            let [one] = records.as_slice() else {
                return None;
            };
            let signed = &one.signed;
            let call = tap_key::sign(self.text, signed.bytes(), signed.payload());
            return Some(call);
        }
        let served: Vec<&[u8]> = records.iter().map(|one| one.signed.bytes()).collect();
        // A lift has no payload of its own.
        let payloads = records.iter().map(|one| one.signed.payload());
        let payloads: Vec<&[u8]> = payloads.filter(|one| !one.is_empty()).collect();
        let denies = records.iter().filter_map(|one| one.denied.as_ref());
        let denies: Vec<_> = denies
            .map(|no| vault_kept::Denied {
                record: &no.record,
                payload: &no.payload,
            })
            .collect();
        Some(vault_kept::sign(vault_kept::Text {
            input: self.text,
            statements: &served,
            payloads: &payloads,
            envelope: None,
            denies: &denies,
            second_key: second.map(Statement::text),
        }))
    }
}

/// Asks the person through this computer's own check, then signs.
pub trait Signer {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError>;

    /// The same for an input with a [`SigningInput::second_key`]. Whatever
    /// becomes of that key, the permission is signed as without it.
    fn sign_with_second(
        &self,
        input: SigningInput<'_>,
    ) -> Result<(Vec<u8>, Option<Second>), SignError> {
        self.sign(input).map(|signature| (signature, None))
    }
}

/// What became of the statement about the second key at a press that offered
/// to set it up.
pub enum Second {
    /// The same check of the person signed it, too.
    Signed(Statement, Vec<u8>),
    /// The system asks at every signature, so the person is asked about it
    /// once the permission was sent.
    Ask(Statement),
}

/// Work one press authorised, run apart from the app so that the dialog, the
/// list and the key can change while the person is asked.
pub struct SigningJob {
    review: Review,
    unsigned: Unsigned,
    facts: ConfirmationFacts,
    opening: Weak<()>,
    offer: Option<Offer>,
}

impl SigningJob {
    pub(super) fn new(review: Review, opening: &Arc<()>) -> Result<Self, Refusal> {
        if review.by_press() && !review.prepared.press_is_enough() {
            return Err(Refusal::Unaskable);
        }
        let records: Vec<_> = review
            .prepared
            .records
            .iter()
            .map(|one| &one.signed)
            .collect();
        let fingerprint = hex::encode(review.key.approval_key().fingerprint());
        let unsigned = unsigned_over(&records, None, fingerprint).ok_or(Refusal::Unaskable)?;
        let facts = review.prepared.facts().ok_or(Refusal::Unaskable)?;
        Ok(Self {
            review,
            unsigned,
            facts,
            opening: Arc::downgrade(opening),
            offer: None,
        })
    }

    /// The same check, which also covers the second key.
    pub(super) fn with_second(self, offer: Option<Offer>) -> Self {
        Self { offer, ..self }
    }

    /// Whether running it asks the person.
    pub fn asks(&self) -> bool {
        !self.review.by_press()
    }

    /// The question the check asks, for making its signer.
    pub fn confirmation(&self) -> &ConfirmationFacts {
        &self.facts
    }

    pub fn run(self, signer: &impl Signer) -> SigningResult {
        let signature = if self.opening.strong_count() > 0 {
            let input = SigningInput {
                text: &self.unsigned.text,
                facts: &self.facts,
                review: &self.review,
                opening: &self.opening,
                offer: self.offer.as_ref(),
            };
            match self.offer {
                Some(_) => signer.sign_with_second(input),
                None => signer.sign(input).map(|signature| (signature, None)),
            }
        } else {
            Err(SignError::Cancelled)
        };
        self.finish(signature)
    }

    /// Gives back a job that never ran.
    pub fn cancel(self) -> SigningResult {
        self.finish(Err(SignError::Failed))
    }

    fn finish(self, signed: Result<(Vec<u8>, Option<Second>), SignError>) -> SigningResult {
        let (signature, second) = match signed {
            Ok((signature, second)) => (Ok(signature), second),
            Err(why) => (Err(why), None),
        };
        SigningResult {
            review: self.review,
            unsigned: self.unsigned,
            opening: self.opening,
            signature,
            second: self.offer.zip(second),
        }
    }
}

/// A signer's reply. It becomes a call only through [`super::signed`].
pub struct SigningResult {
    pub(super) review: Review,
    pub(super) unsigned: Unsigned,
    pub(super) opening: Weak<()>,
    pub(super) signature: Result<Vec<u8>, SignError>,
    pub(super) second: Option<(Offer, Second)>,
}
