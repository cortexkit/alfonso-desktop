//! The key uses a pending automation install asks for, as its approval sheet
//! lists them once the window has matched the computer those uses name to
//! the live route that holds the card.
//!
//! One computer has two independent identifiers, and a card can name both.
//! A key-use statement names the computer's Connected Devices static-key
//! fingerprint; a saved-key grant names its daemon's machine ID. Each is
//! compared only with an observation of the same kind, taken by the window
//! from the route that holds the card. The two are never compared with each
//! other, and neither stands in for the other, even where they happen to be
//! the same text.
//!
//! The check only decides what the sheet shows. It never makes a card
//! answerable: the vault's own reading of the card still decides that.

use std::sync::Arc;

use crate::wire::consent::Card;
use crate::wire::vault_cards::flow_review::FlowKeyReview;

/// The caption over the uses.
pub const KEY_ACCESS: &str = "Key access for this version";
/// What approving the install means for its uses, under the question.
pub const COVERS_ALL: &str = "Approval covers all the key uses below. This version can run only after the vault allows them all.";

/// What the window observed of the live route that holds a card. Each
/// identifier comes from its own source, and only while that source is
/// current for the route; anything else is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilingRoute<'a> {
    /// The Connected Devices static-key fingerprint of the computer the
    /// route reaches.
    pub fingerprint: Option<&'a str>,
    /// The daemon machine ID of the computer the route reaches.
    pub machine_id: Option<&'a str>,
}

/// A card's key uses, checked against the route that held the card when the
/// check was made. It stays bound to that one delivery of the card.
#[derive(Clone, Debug)]
pub struct CheckedFlowKeys {
    review: Arc<FlowKeyReview>,
    version: String,
}

/// Two checks are the same only for the same delivery of a card: a later
/// delivery that reads the same is checked again.
impl PartialEq for CheckedFlowKeys {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.review, &other.review)
    }
}

impl CheckedFlowKeys {
    /// The card's checked uses, when every identifier its uses name matches
    /// the observation of the same kind on `route`. Only the kinds the uses
    /// name are needed: a card with no saved-key grant needs no machine ID.
    pub fn check(card: &Card, route: FilingRoute<'_>) -> Option<Self> {
        let review = card.flow_key_review_shared()?;
        let fingerprint = review.member_fingerprint.as_deref();
        let machine = review.machine_id.as_deref();
        if review.uses.is_empty()
            || (fingerprint.is_none() && machine.is_none())
            || !observed(fingerprint, route.fingerprint)
            || !observed(machine, route.machine_id)
        {
            return None;
        }
        Some(Self {
            review: review.clone(),
            version: format!(
                "Version {} \u{b7} {}",
                review.flow.version, review.flow.install_id
            ),
        })
    }

    /// Whether `card` is still the very delivery this check was made for.
    pub fn binds(&self, card: &Card) -> bool {
        card.flow_key_review_shared()
            .is_some_and(|review| Arc::ptr_eq(review, &self.review))
    }

    pub fn review(&self) -> &FlowKeyReview {
        &self.review
    }

    /// "Version 7 · install-A", from the checked flow identity.
    pub fn version(&self) -> &str {
        &self.version
    }
}

/// Whether the computer `named` by one kind of entry is the one `seen` on the
/// route. A kind no entry names needs nothing seen.
fn observed(named: Option<&str>, seen: Option<&str>) -> bool {
    named.is_none_or(|named| computer_id(named) && seen == Some(named))
}

/// Both identifiers are 32 lowercase hexadecimal digits.
fn computer_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
