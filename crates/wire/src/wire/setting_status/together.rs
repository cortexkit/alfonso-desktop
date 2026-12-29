//! Signatures over the shared settings that one press confirms.
//!
//! Each setting can have a signature of its own. Where every computer reads a
//! signed list, one signature covers them all, so that a system which asks the
//! person at each signature asks only once.

use cortexkit_fleet_records::Signer as RecordSigner;

use super::{Signer, SigningInput, ValidatedPlan};
use crate::signable::sorted_signing_list;
use crate::vault_card_approval::SignError;
use crate::wire::Request;

/// What gets signed for the settings of one press, in their order. It holds
/// no record and no request, so whoever signs can't send anything.
pub struct SettingTexts {
    fingerprint: String,
    /// Each setting's own text, and its record's digest for a list.
    texts: Vec<(Vec<u8>, String)>,
}

impl SettingTexts {
    /// The texts of `plans` for the key `fingerprint`.
    pub fn new<'a>(
        plans: impl IntoIterator<Item = &'a ValidatedPlan>,
        fingerprint: impl Into<String>,
    ) -> Self {
        let text = |plan: &ValidatedPlan| {
            let digest = plan.record_key().digest().to_owned();
            (plan.signing_message().to_vec(), digest)
        };
        Self {
            fingerprint: fingerprint.into(),
            texts: plans.into_iter().map(text).collect(),
        }
    }

    pub fn count(&self) -> usize {
        self.texts.len()
    }

    /// Has `signer` sign them all, or none. `all_read_lists` is the answer to
    /// a read made for this press; a single setting always keeps its own form.
    pub fn sign(
        &self,
        signer: &impl Signer,
        all_read_lists: bool,
        wanted: &dyn Fn() -> bool,
    ) -> Result<Signatures, SignError> {
        if all_read_lists && self.count() > 1 {
            return self.sign_list(signer, wanted);
        }
        let inputs = self
            .texts
            .iter()
            .map(|(text, _)| SigningInput::new(text))
            .collect();
        signer
            .sign_each(inputs, wanted)
            .map(|signatures| Signatures(Form::Separate(signatures)))
    }

    fn sign_list(
        &self,
        signer: &impl Signer,
        wanted: &dyn Fn() -> bool,
    ) -> Result<Signatures, SignError> {
        let digests = self.texts.iter().map(|(_, digest)| digest.clone());
        let device = RecordSigner::Device {
            fingerprint: self.fingerprint.clone(),
        };
        let (digests, text) =
            sorted_signing_list(digests.collect(), &device).ok_or(SignError::Failed)?;
        let signed = signer.sign_each(vec![SigningInput::new(&text)], wanted)?;
        let [signature] = signed.try_into().map_err(|_| SignError::Failed)?;
        Ok(Signatures(Form::List {
            digests,
            text,
            signature,
        }))
    }
}

/// What a signer gave back, not yet checked against the key.
#[must_use]
pub struct Signatures(Form);

enum Form {
    Separate(Vec<Vec<u8>>),
    List {
        digests: Vec<String>,
        text: Vec<u8>,
        signature: Vec<u8>,
    },
}

impl Signatures {
    /// The call that publishes each of `plans`, in their order, once `verify`
    /// takes every signature for its text. None when one is missing or wrong:
    /// then nothing of this press goes out.
    pub fn publications(
        &self,
        plans: &[&ValidatedPlan],
        fingerprint: &str,
        verify: impl Fn(&[u8], &[u8]) -> bool,
    ) -> Option<Vec<Request>> {
        match &self.0 {
            Form::Separate(signatures) => {
                let whole = signatures.len() == plans.len();
                let calls = plans.iter().zip(signatures).map(|(plan, signature)| {
                    verify(plan.signing_message(), signature)
                        .then(|| plan.publication(fingerprint, signature))
                });
                calls.collect::<Option<_>>().filter(|_| whole)
            }
            Form::List {
                digests,
                text,
                signature,
            } => {
                let listed = |plan: &&ValidatedPlan| {
                    digests
                        .iter()
                        .any(|digest| digest == plan.record_key().digest())
                };
                if !verify(text, signature) || !plans.iter().all(listed) {
                    return None;
                }
                let calls = plans.iter().map(|plan| {
                    plan.publication_with_digests(fingerprint, signature, Some(digests))
                });
                Some(calls.collect())
            }
        }
    }
}
