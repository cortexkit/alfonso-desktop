//! What one press of Allow signs, whichever card asks for it.
//!
//! The reader of each kind of card checks its delivery and hands over what it
//! checked: the exact signed bytes beside the facts the person sees. Nothing
//! here reads the served card again, so what is shown and what is signed come
//! from one reading of one delivery. [`crate::grant_approval`] answers every
//! such card the same way.

use std::sync::Arc;

use cortexkit_fleet_records::{
    Record, Signer, encode_container, encode_list_container, list_signing_input, signing_input,
};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::{
    approval_registration::ApprovalKey,
    grant_review::GrantReview,
    wire::{
        paired_approval::{local::LocalPlan, vault_kept},
        vault_approval::{
            Authority, Duration, Statement,
            paired::{Envelope, prepare_shared},
            use_envelope,
        },
        vault_cards::flow_review::FlowKeyReview,
    },
};

/// The member by which Approvals says, on an open card with two or more things
/// to sign, whether it, the vault and Connected Devices beside it all take one
/// signature over all of them. It is on the card itself because that crosses
/// the link to a paired computer, which the names its services provide don't.
/// It isn't signed, and it can change while the card stays the same.
pub(crate) const TAKES_LIST: &str = "signatureList";

/// Whether the served card `outer` can be answered with one signature for all
/// it asks. The only place that reads this from a card.
pub(crate) fn takes_list(outer: &Value) -> bool {
    outer[TAKES_LIST] == true
}

/// One checked permission record with the exact bytes it was served as, their
/// digest and the bytes of its permissions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SignedRecord {
    record: Record,
    digest: String,
    bytes: Vec<u8>,
    payload: Vec<u8>,
}

impl SignedRecord {
    /// The record `bytes` hold; None when the library doesn't take them as
    /// the one canonical text of a record.
    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        Some(Self {
            record: Record::decode(bytes).ok()?,
            digest: hex::encode(Sha256::digest(bytes)),
            bytes: bytes.to_vec(),
            payload: Vec::new(),
        })
    }

    /// The same record with `payload`, the bytes its permissions were checked
    /// from.
    pub(crate) fn with_payload(self, payload: &[u8]) -> Self {
        Self {
            payload: payload.to_vec(),
            ..self
        }
    }

    pub(crate) fn record(&self) -> &Record {
        &self.record
    }

    /// The SHA-256 digest of its bytes, in hex.
    pub(crate) fn digest(&self) -> &str {
        &self.digest
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// The record as it is sent on, with `signature` over `unsigned`, whose
    /// text covers it, and its payload where it has one.
    pub(crate) fn container(&self, unsigned: &Unsigned, signature: &[u8]) -> Option<Vec<u8>> {
        let signer = Signer::Device {
            fingerprint: unsigned.fingerprint.clone(),
        };
        let payload = (!self.payload.is_empty()).then_some(self.payload.as_slice());
        match &unsigned.digests {
            None => encode_container(&self.record, &signer, signature, payload),
            Some(digests) => {
                encode_list_container(&self.record, &signer, digests, signature, payload)
            }
        }
        .ok()
    }
}

/// The review whose facts the person confirms.
#[derive(PartialEq)]
pub(crate) enum Shown {
    Permission(Arc<GrantReview>),
    /// The one record picked on a permission card that offers a choice of
    /// them, reviewed by itself.
    Choice {
        review: Arc<GrantReview>,
        /// The ID of the card's option for it.
        allow: String,
        /// When present, `review` is the input for a new hour, never what
        /// the person authorized us to sign.
        hour_id: Option<String>,
    },
    Automation {
        review: Arc<FlowKeyReview>,
        /// The card's own choice that allows, as its options name it.
        allow: String,
    },
}

/// A checked card that one press signs, whole.
#[derive(PartialEq)]
pub struct Signable {
    shown: Shown,
}

impl std::fmt::Debug for Signable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signable").finish_non_exhaustive()
    }
}

/// The exact text a card's one signature covers.
pub(crate) struct Unsigned {
    /// A permission that did not exist before this press. Keep the record
    /// beside its signing text so the vault and the answer use the same one.
    pub(crate) hour: Option<Box<IssuedHour>>,
    pub(crate) text: Vec<u8>,
    /// The key that signs it, as the answer names it.
    pub(crate) fingerprint: String,
    /// The sorted digests of a card with two or more signed things; None when
    /// the text is the one thing's own.
    pub(crate) digests: Option<Vec<String>>,
    /// What the vault is asked to grant, for a card with connections.
    pub(crate) envelope: Option<Envelope>,
}

pub(crate) struct IssuedHour {
    pub(crate) at: i64,
    pub(crate) record: SignedRecord,
}

/// How the answer to Approvals carries the signature of a card with one thing
/// to sign.
pub(crate) enum Single<'a> {
    /// A permission card's one record.
    Permission,
    /// The one key of an automation, or the record picked on a card that
    /// offers a choice, by the record's ID.
    Key(&'a str),
    /// An automation with connections alone: the signature is the vault's.
    Vault,
}

impl Signable {
    pub(crate) fn permission(review: Arc<GrantReview>) -> Self {
        Self {
            shown: Shown::Permission(review),
        }
    }

    /// The one record `review` holds, on a card that offers a choice.
    pub(crate) fn choice(review: Arc<GrantReview>) -> Self {
        let allow = format!("grant:{}", review.records()[0].grant_id());
        Self {
            shown: Shown::Choice {
                review,
                allow,
                hour_id: None,
            },
        }
    }

    pub(crate) fn hour(review: Arc<GrantReview>, id: &str) -> Self {
        Self {
            shown: Shown::Choice {
                review,
                allow: format!("grant:{id}"),
                hour_id: Some(id.to_owned()),
            },
        }
    }

    pub(crate) fn hour_id(&self) -> Option<&str> {
        match &self.shown {
            Shown::Choice { hour_id, .. } => hour_id.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn issue_hour(&self, at: i64, fingerprint: String) -> Option<Unsigned> {
        let id = self.hour_id()?;
        let review = self.grant_review()?;
        if review.is_expired_at(at) {
            return None;
        }
        let [base] = review.records() else {
            return None;
        };
        let record = base.issue_hour(id, at)?;
        let mut unsigned = unsigned_over(&[&record], None, fingerprint)?;
        unsigned.hour = Some(Box::new(IssuedHour { at, record }));
        Some(unsigned)
    }

    /// The automation in the served card `outer`, checked as `review`. None
    /// for one that a signature doesn't answer, or whose choices aren't
    /// exactly one that allows and Decline.
    pub(crate) fn automation(review: &Arc<FlowKeyReview>, outer: &Value) -> Option<Self> {
        let allow = automation_choice(outer).filter(|_| review.is_signed())?;
        Some(Self {
            shown: Shown::Automation {
                review: review.clone(),
                allow,
            },
        })
    }

    pub(crate) fn shown(&self) -> &Shown {
        &self.shown
    }

    /// The permission review, for a permission card.
    pub(crate) fn grant_review(&self) -> Option<&Arc<GrantReview>> {
        match &self.shown {
            Shown::Permission(review) | Shown::Choice { review, .. } => Some(review),
            Shown::Automation { .. } => None,
        }
    }

    /// The automation's review, for an automation's card.
    pub fn automation_review(&self) -> Option<&Arc<FlowKeyReview>> {
        match &self.shown {
            Shown::Permission(_) | Shown::Choice { .. } => None,
            Shown::Automation { review, .. } => Some(review),
        }
    }

    fn records(&self) -> Vec<&SignedRecord> {
        match &self.shown {
            Shown::Permission(review) | Shown::Choice { review, .. } => {
                let records = review.records().iter();
                records.map(|record| record.signed()).collect()
            }
            Shown::Automation { review, .. } => {
                review.records().iter().map(|(_, record)| record).collect()
            }
        }
    }

    fn statements(&self) -> &[Statement] {
        match &self.shown {
            Shown::Permission(_) | Shown::Choice { .. } => &[],
            Shown::Automation { review, .. } => review.statements(),
        }
    }

    /// The vault requests the card's connections stand for, in its order.
    pub(crate) fn vault_requests(&self) -> Vec<String> {
        let statements = self.statements().iter();
        statements.map(|one| one.request_id.clone()).collect()
    }

    /// Whether the card asks for connections alone. This computer's own vault
    /// asks the person about those itself.
    pub fn is_vaults_alone(&self) -> bool {
        !self.signs_list() && matches!(self.single(), Single::Vault)
    }

    /// The unsigned envelope over the card's connections, for the vault on this
    /// computer: it names that vault's own member rather than an approval key.
    pub(crate) fn unsigned_envelope(&self, issued_at_ms: i64) -> Option<String> {
        let member = self.automation_review()?.member_fingerprint.clone()?;
        let authority = Authority::Confirm(member);
        use_envelope(
            self.statements(),
            Duration::Version,
            issued_at_ms,
            &authority,
        )
        .ok()
    }

    /// How many things the card's one signature covers: its records, and one
    /// envelope for all of its connections.
    pub fn signed_things(&self) -> usize {
        self.records().len() + usize::from(!self.statements().is_empty())
    }

    /// Whether this is an automation's card rather than a permission's.
    pub fn is_automation(&self) -> bool {
        matches!(self.shown, Shown::Automation { .. })
    }

    /// The answer's form for the one thing a card has to sign.
    pub(crate) fn single(&self) -> Single<'_> {
        match &self.shown {
            Shown::Permission(_) => Single::Permission,
            Shown::Choice {
                review, hour_id, ..
            } => Single::Key(
                hour_id
                    .as_deref()
                    .unwrap_or_else(|| review.records()[0].grant_id()),
            ),
            Shown::Automation { review, .. } => match review.records() {
                [(grant_id, _), ..] => Single::Key(grant_id),
                [] => Single::Vault,
            },
        }
    }

    /// Whether the card's one signature covers a list of them.
    pub fn signs_list(&self) -> bool {
        self.signed_things() > 1
    }

    /// Whether this app may answer for all the card asks.
    pub(crate) fn in_answer_scope(&self) -> bool {
        match &self.shown {
            Shown::Permission(review) | Shown::Choice { review, .. } => review.in_answer_scope(),
            Shown::Automation { .. } => true,
        }
    }

    /// When the last of the signed things was issued.
    pub(crate) fn issued_at_ms(&self) -> i64 {
        match &self.shown {
            Shown::Permission(review) | Shown::Choice { review, .. } => review.issued_at_ms(),
            Shown::Automation { review, .. } => review.issued_at_ms(),
        }
    }

    /// The earliest time by which one of the signed things must arrive.
    pub(crate) fn deliver_until_ms(&self) -> i64 {
        match &self.shown {
            Shown::Permission(review) | Shown::Choice { review, .. } => review.deliver_until_ms(),
            Shown::Automation { review, .. } => review.expires_at_ms,
        }
    }

    /// The earliest end of what the card allows, None while all of it lasts.
    pub(crate) fn first_end_ms(&self) -> Option<i64> {
        match &self.shown {
            Shown::Permission(review) | Shown::Choice { review, .. } => {
                review.first_permission_end_ms()
            }
            Shown::Automation { .. } => None,
        }
    }

    /// The card's choice that allows.
    pub(crate) fn allow_choice(&self) -> &str {
        match &self.shown {
            Shown::Permission(_) => "approve",
            Shown::Choice { allow, .. } | Shown::Automation { allow, .. } => allow,
        }
    }

    /// The text `key` signs for the whole card: a single thing's own text, or
    /// the list of the digests of all of them. None when the card can't be
    /// signed as a whole. The envelope uses its vault's clock, while the
    /// shared records keep the exact timestamps they were prepared with.
    pub(crate) fn unsigned(
        &self,
        key: &ApprovalKey,
        envelope_issued_at_ms: i64,
    ) -> Option<Unsigned> {
        if self.hour_id().is_some() {
            return None;
        }
        let fingerprint = hex::encode(key.fingerprint());
        let envelope = match self.statements() {
            [] => None,
            statements => {
                Some(prepare_shared(statements, &fingerprint, envelope_issued_at_ms).ok()?)
            }
        };
        unsigned_over(&self.records(), envelope, fingerprint)
    }

    /// Has the Credential Vault sign `unsigned`, the text this card gave: the
    /// call hands over everything the text covers, because the vault signs only
    /// what it can read and tell the person itself. All of it comes from the
    /// checked card, in the card's own order.
    pub(crate) fn vault_call(&self, unsigned: &Unsigned) -> Option<LocalPlan> {
        let statements: Vec<Vec<u8>> = self
            .statements()
            .iter()
            .map(|one| one.bytes().ok())
            .collect::<Option<_>>()?;
        let statements: Vec<&[u8]> = statements.iter().map(Vec::as_slice).collect();
        let records = match (self.hour_id(), &unsigned.hour) {
            (Some(_), Some(hour)) => vec![&hour.record],
            (None, None) => self.records(),
            _ => return None,
        };
        let input = unsigned.text.as_slice();
        if records.is_empty() {
            return Some(vault_kept::sign(vault_kept::Text {
                input,
                statements: &statements,
                ..Default::default()
            }));
        }
        let served: Vec<&[u8]> = records.iter().map(|one| one.bytes.as_slice()).collect();
        let payloads: Vec<&[u8]> = records.iter().map(|one| one.payload.as_slice()).collect();
        Some(vault_kept::sign(vault_kept::Text {
            input,
            statements: &served,
            payloads: &payloads,
            envelope: unsigned.envelope.as_ref().map(|one| vault_kept::Envelope {
                bytes: one.bytes(),
                statements: &statements,
            }),
            denies: &[],
            second_key: None,
        }))
    }
}

/// The one text that the key `fingerprint` signs for `records` and `envelope`:
/// a single thing's own text, or the list of the digests of all of them. None
/// when one signature can't cover them.
pub(crate) fn unsigned_over(
    records: &[&SignedRecord],
    envelope: Option<Envelope>,
    fingerprint: String,
) -> Option<Unsigned> {
    let signer = Signer::Device {
        fingerprint: fingerprint.clone(),
    };
    let alone = match (records, &envelope) {
        ([one], None) => Some(signing_input(&one.record, &signer)),
        ([], Some(envelope)) => Some(envelope.bytes().to_vec()),
        _ => None,
    };
    if let Some(text) = alone {
        return Some(Unsigned {
            hour: None,
            text,
            fingerprint,
            digests: None,
            envelope,
        });
    }
    let mut digests: Vec<_> = records.iter().map(|one| one.digest.clone()).collect();
    digests.extend(envelope.as_ref().map(|one| hex::encode(one.sha256())));
    let (digests, text) = sorted_signing_list(digests, &signer)?;
    Some(Unsigned {
        hour: None,
        text,
        fingerprint,
        digests: Some(digests),
        envelope,
    })
}

/// A fleet record list has the same signing text for permissions and settings.
/// The library also refuses duplicate digests or too many for one signature.
pub(crate) fn sorted_signing_list(
    mut digests: Vec<String>,
    signer: &Signer,
) -> Option<(Vec<String>, Vec<u8>)> {
    digests.sort_unstable();
    let text = list_signing_input(&digests, signer).ok()?;
    Some((digests, text))
}

/// The one choice that allows on the automation card `outer`, when it offers
/// exactly that and Decline, declines by itself, asks for nothing to be typed
/// or picked, and was filed by Automations.
fn automation_choice(outer: &Value) -> Option<String> {
    let options = outer["options"].as_array()?;
    let [_, _] = options.as_slice() else {
        return None;
    };
    let of = |effect: &str| {
        let option = options.iter().find(|option| option["effect"] == effect)?;
        option["id"].as_str()
    };
    let allow = of("grant").filter(|id| !id.is_empty() && *id != "decline")?;
    let plain = ["inputs", "cardPicks", "appliesTo"]
        .iter()
        .all(|member| outer.get(*member).is_none());
    (of("decline") == Some("decline")
        && plain
        && outer["default"] == "decline"
        && outer["onExpiry"] == "deny"
        && outer["requesterLabel"] == "reserved:basal")
        .then(|| allow.to_owned())
}
