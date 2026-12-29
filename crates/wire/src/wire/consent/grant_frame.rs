use std::{borrow::Cow, fmt, sync::Arc};

use serde_json::{Value, value::RawValue};
use sha2::{Digest as _, Sha256};

use crate::{
    grant_review::{
        ALTERNATIVES, CarrierEvidence, Choices, GrantReview, RECORDS, from_answerable_service,
        has_decline, has_exact_carrier,
    },
    signable::Signable,
    wire::vault_cards::shared_automation,
};

use super::{
    Card, GRANT_FEATURES, GrantIdentity, RawFields, flow_install_features, grant_answer_features,
    served_time,
};
use crate::signable;

#[derive(PartialEq)]
pub struct GrantFrame {
    // Display drops outer fields that still distinguish one filing from another.
    // Keep the original fingerprint rather than hashing the displayed card.
    fingerprint: Option<[u8; 32]>,
    wire: Option<WireGrantIdentity>,
    carrier: Arc<CarrierEvidence>,
    /// The checked card, when this app could read all of it.
    signable: Option<Arc<Signable>>,
    /// The same for a card that offers a choice of records. An answer signs
    /// the one the person picks, so no part of the card stands for all of it.
    choices: Option<Arc<GrantReview>>,
    decline_only: bool,
    /// What an answer to this card declares it can read.
    answer_features: &'static [&'static str],
    takes_list: TakesList,
}

/// What this delivery said of a list of signatures ([`signable::takes_list`]).
/// It says nothing about the card itself, so two deliveries that differ only
/// in it hold the same card. The latest word is kept beside the cards
/// ([`super::Approvals::takes_list`]).
#[derive(Clone, Copy, Default)]
struct TakesList(bool);

impl PartialEq for TakesList {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl fmt::Debug for GrantFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrantFrame").finish_non_exhaustive()
    }
}

/// Only created for an unambiguous grant record from raw JSON in its first
/// filing round (zero, which the producer may omit).
/// It need not be pending or renderable to identify an answer or status reply.
#[derive(PartialEq, Eq)]
struct WireGrantIdentity {
    kind: &'static str,
    identity: GrantIdentity,
    deadline_ms: Option<i64>,
}

impl WireGrantIdentity {
    fn matches_public(&self, card: &Card) -> bool {
        card.kind == self.kind
            && card.id == self.identity.id
            && card.state == self.identity.state
            && card.round == self.identity.round
    }
}

impl GrantFrame {
    pub(super) fn unverified(fingerprint: Option<[u8; 32]>, carrier: CarrierEvidence) -> Self {
        Self {
            fingerprint,
            wire: None,
            carrier: Arc::new(carrier),
            signable: None,
            choices: None,
            decline_only: false,
            answer_features: &GRANT_FEATURES,
            takes_list: TakesList::default(),
        }
    }

    pub(super) fn from_wire(
        raw: &RawValue,
        fields: &RawFields<'_>,
        identity: &GrantIdentity,
        unique: Option<&Value>,
    ) -> Self {
        let Some(outer) = unique else {
            return Self::unverified(Some(fingerprint(raw, fields)), unambiguous_carrier(fields));
        };

        let mut wire =
            (outer["kind"] == "grant" && outer.get("result").is_none() && identity.round == 0)
                .then(|| WireGrantIdentity {
                    kind: "grant",
                    identity: identity.clone(),
                    deadline_ms: outer["expiresAtMs"].as_i64().filter(|&ms| ms >= 0),
                });
        let (carrier, checked) = GrantReview::inspect(outer);
        let (signable, choices, decline_only) = match checked {
            // Being able to check the record offline isn't enough. Until
            // this client announces the new choice, even its sibling options
            // on the card can only be declined.
            Ok(review)
                if review.choices().is_some()
                    && outer["grant"].get("hour").is_some()
                    && !super::list_features().contains(&super::GRANT_HOUR_FEATURE) =>
            {
                (
                    None,
                    None,
                    wire.as_ref()
                        .is_some_and(|wire| wire.identity.state == "pending")
                        && from_answerable_service(outer)
                        && has_exact_carrier(outer)
                        && has_decline(outer),
                )
            }
            Ok(review) if review.choices().is_some() => {
                // Such a card reads as the request for a secret it stands
                // for ([`super::choice_card`]). One this app can't identify
                // reads as a permission it can't check.
                if let Some(wire) = &mut wire {
                    wire.kind = CHOICE_KIND;
                }
                (None, wire.is_some().then_some(review), false)
            }
            Ok(review) => (Some(Arc::new(Signable::permission(review))), None, false),
            Err(failure) => {
                let decline_only = wire.as_ref().is_some_and(|wire| {
                    wire.identity.state == "pending"
                        && from_answerable_service(outer)
                        && has_exact_carrier(outer)
                        && has_decline(outer)
                        && wire
                            .deadline_ms
                            .is_some_and(|ms| failure.permits_decline(ms as u64))
                });
                (None, None, decline_only)
            }
        };
        Self {
            fingerprint: Some(fingerprint(raw, fields)),
            wire,
            carrier: Arc::new(carrier),
            signable,
            choices,
            decline_only,
            answer_features: grant_answer_features(outer),
            takes_list: TakesList(signable::takes_list(outer)),
        }
    }

    /// The frame of an automation's card that asks for permissions which hold
    /// on all computers: `card` is what was read of `outer`, whose text is
    /// `raw`. None for any other card, which takes no signature. Unlike a
    /// permission, an automation can be filed again in a later round.
    pub(super) fn automation(
        raw: &RawValue,
        fields: &RawFields<'_>,
        outer: &Value,
        card: &Card,
    ) -> Option<Self> {
        if card.kind != "flow_install" || !shared_automation(outer) {
            return None;
        }
        let wire = WireGrantIdentity {
            kind: "flow_install",
            identity: GrantIdentity::read(fields).ok()?,
            deadline_ms: outer["expiresAtMs"].as_i64().filter(|&ms| ms >= 0),
        };
        let signable = card
            .flow_key_review_shared()
            .and_then(|review| Signable::automation(review, outer));
        Some(Self {
            fingerprint: Some(fingerprint(raw, fields)),
            wire: Some(wire),
            carrier: Arc::new(CarrierEvidence::automation(outer)),
            signable: signable.map(Arc::new),
            choices: None,
            decline_only: false,
            answer_features: flow_install_features(outer)?,
            takes_list: TakesList(signable::takes_list(outer)),
        })
    }

    pub(super) fn review(&self) -> Option<&Arc<GrantReview>> {
        self.signable.as_ref()?.grant_review()
    }

    pub(super) fn choices(&self) -> Option<&Choices> {
        self.choices.as_ref()?.choices()
    }
}

/// The kind under which a permission card that offers a choice of records is
/// shown: a Fonso asks to use a saved secret, whichever way the vault asks.
pub(super) const CHOICE_KIND: &str = "secret_use";

/// The members of a record that say how things stood when it was read and
/// nothing of the card: the computer's time, and whether its services take a
/// list of signatures.
const OF_THE_MOMENT: [&str; 2] = [served_time::MEMBER, signable::TAKES_LIST];

/// The digest of a record's original bytes, but for the members in
/// [`OF_THE_MOMENT`]: two reads of one filing can differ in those. `fields`
/// are the members of `raw`, borrowed from its text.
pub(super) fn fingerprint(raw: &RawValue, fields: &RawFields<'_>) -> [u8; 32] {
    let mut text = Cow::Borrowed(raw.get());
    for member in OF_THE_MOMENT {
        if matches!(fields.get(member), Ok(Some(_)))
            && let Some(rest) = without(&text, member)
        {
            text = Cow::Owned(rest);
        }
    }
    Sha256::digest(text.as_bytes()).into()
}

/// The record `text` without its one member `name`, whose comma goes with it.
fn without(text: &str, name: &str) -> Option<String> {
    let fields: RawFields<'_> = serde_json::from_str(text).ok()?;
    let value = fields.get(name).ok()??.get();
    // The value is a slice of `text`, so its address says where it stands.
    let at = (value.as_ptr() as usize).checked_sub(text.as_ptr() as usize)?;
    let (before, rest) = text.split_at_checked(at)?;
    let after = rest.strip_prefix(value)?;
    let key_end = before.rfind('"')?;
    let before = before[..key_end].rfind('"').map(|start| &before[..start])?;
    Some(match after.trim_start().strip_prefix(',') {
        Some(after) => [before, after].concat(),
        None => [before.trim_end().strip_suffix(',').unwrap_or(before), after].concat(),
    })
}

fn unambiguous_carrier(fields: &RawFields<'_>) -> CarrierEvidence {
    // An unrelated duplicate can spoil the review without obscuring either
    // carrier string. If a carrier member itself repeats, keep no value for it.
    let Some(carrier) = fields.read::<RawFields<'_>>("grant").ok().flatten() else {
        return CarrierEvidence::default();
    };
    let strings = |entry: &RawFields<'_>| {
        ["record_b64url", "payload_b64url"].map(|key| entry.read::<String>(key).ok().flatten())
    };
    let has = |member: &str| carrier.0.iter().any(|(key, _)| key == member);
    let listed = |member: &str| -> Vec<(Option<String>, Option<String>)> {
        let listed = carrier.read::<Vec<RawFields<'_>>>(member).ok().flatten();
        let entries = listed.unwrap_or_default();
        entries.iter().map(|entry| strings(entry).into()).collect()
    };
    if has(ALTERNATIVES) {
        let names = carrier.0.iter().map(|(key, _)| key);
        let beside = names
            .filter(|key| *key != ALTERNATIVES)
            .filter_map(|key| Some((key.clone(), carrier.read::<Value>(key).ok()??)))
            .collect();
        return CarrierEvidence::read_alternatives(&listed(ALTERNATIVES), beside);
    }
    if has(RECORDS) {
        return CarrierEvidence::read_listed(&listed(RECORDS));
    }
    let [record, payload] = strings(&carrier);
    CarrierEvidence::read(record.as_deref(), payload.as_deref())
}

/// The immutable card facts for one still-pending card that a signature allows. Route freshness and
/// registration are separate checks; these facts alone authorize no answer.
#[allow(dead_code)] // Used by the grant answer rules.
pub(crate) enum PendingGrant<'a> {
    Reviewed(&'a Arc<Signable>),
    /// A card that offers a choice of records, of which an answer picks one.
    Offered(&'a Choices),
    DeclineOnly {
        deadline_ms: i64,
    },
}

#[allow(dead_code)] // Used by typed consent observations and grant answer rules.
impl Card {
    /// What was kept of the delivery of a card that a signature answers: a
    /// permission, or an automation whose keys and connections hold on all
    /// computers.
    fn frame(&self) -> Option<&Arc<GrantFrame>> {
        let ordinary = self.automation.as_ref().or(self.choices.as_ref());
        self.grant.as_ref().or(ordinary)
    }

    /// Whether this is a card that a signature answers, readable or not.
    pub(crate) fn is_framed(&self) -> bool {
        self.is_grant() || self.automation.is_some() || self.choices.is_some()
    }

    /// Whether this is a permission card that offers a choice of records and
    /// could be read in full. It is shown as the request for a secret it
    /// stands for, and only the longer durations sign one of its records.
    pub fn offers_records(&self) -> bool {
        self.choices.is_some()
    }

    /// What signing the record `pick` of a card that offers a choice covers,
    /// or without one, all that any other card asks ([`Self::signable`]).
    pub fn signable_for(&self, pick: Option<&str>) -> Option<&Arc<Signable>> {
        match pick {
            None => self.signable(),
            Some(id) => Some(self.choices.as_ref()?.choices()?.record(id)?.signable()),
        }
    }

    /// Whether the card is answered by its own checked review alone, never as
    /// an ordinary approval: every permission, and an automation this app
    /// could read in full whose Allow it signs.
    pub fn answers_by_review(&self) -> bool {
        self.is_grant() || self.signable().is_some()
    }

    pub(crate) fn grant_frame_fingerprint(&self) -> Option<[u8; 32]> {
        self.frame()?.fingerprint
    }

    /// Whether a pending permission can be read in full but only the person's
    /// phone may answer it, because it is of a kind this app doesn't answer.
    pub fn grant_on_phone_only(&self) -> bool {
        self.state == "pending"
            && self
                .grant_review()
                .is_some_and(|review| !review.in_answer_scope())
    }

    /// The checked card that one press of Allow signs whole; None when this
    /// app couldn't read all of it, or the card takes no signature.
    pub fn signable(&self) -> Option<&Arc<Signable>> {
        self.frame()?.signable.as_ref()
    }

    /// Everything on the card that a press of its Allow can sign, each alone:
    /// the card as a whole, or each record it offers.
    pub(crate) fn signables(&self) -> impl Iterator<Item = &Arc<Signable>> {
        let choices = self.choices.as_ref().and_then(|frame| frame.choices());
        let offered = choices.into_iter().flat_map(Choices::records);
        let offered = offered.map(crate::grant_review::RecordChoice::signable);
        self.signable().into_iter().chain(offered)
    }

    /// What this delivery of the card said of a list of signatures.
    pub(super) fn served_takes_list(&self) -> bool {
        self.frame().is_some_and(|frame| frame.takes_list.0)
    }

    pub(crate) fn has_positive_grant_identity(&self) -> bool {
        self.frame()
            .and_then(|frame| frame.wire.as_ref())
            .is_some_and(|wire| wire.matches_public(self))
    }

    /// The features an answer to this permission card declares.
    pub(crate) fn grant_answer_features(&self) -> Option<&'static [&'static str]> {
        Some(self.frame()?.answer_features)
    }

    pub(crate) fn grant_carrier(&self) -> Option<&Arc<CarrierEvidence>> {
        Some(&self.frame()?.carrier)
    }

    /// The answer deadline the grant's original envelope carries, checked:
    /// Some only while that envelope still matches the displayed card (same
    /// kind, id, state and round) and the card either has a checked review
    /// or can only be declined, and only when the envelope gave a deadline
    /// that isn't negative. A decline-only card has no public expiry
    /// (`expires_at` is None), so this is the one place its deadline is
    /// read back. It says nothing of whether the card may still be answered.
    pub fn grant_deadline_ms(&self) -> Option<i64> {
        let frame = self.frame()?;
        let wire = frame.wire.as_ref()?;
        let readable = frame.signable.is_some() || frame.choices.is_some();
        if !wire.matches_public(self) || (!readable && !frame.decline_only) {
            return None;
        }
        wire.deadline_ms
    }

    pub(crate) fn pending_grant(&self, map_id: &str, now_ms: i64) -> Option<PendingGrant<'_>> {
        let frame = self.frame()?;
        let wire = frame.wire.as_ref()?;
        let deadline_ms = wire.deadline_ms?;
        if wire.identity.state != "pending"
            || map_id != wire.identity.id
            || !wire.matches_public(self)
            || now_ms >= deadline_ms
        {
            return None;
        }
        if let Some(choices) = frame.choices() {
            (self.expires_at == Some(deadline_ms)).then_some(PendingGrant::Offered(choices))
        } else if let Some(signable) = &frame.signable {
            (self.expires_at == Some(deadline_ms)
                && now_ms < signable.deliver_until_ms()
                && signable.in_answer_scope())
            .then_some(PendingGrant::Reviewed(signable))
        } else {
            // A single record's delivery deadline is no earlier than the
            // checked envelope's, so this also blocks at that boundary. A card
            // with several records may be declined past one's delivery.
            (self.expires_at.is_none() && frame.decline_only)
                .then_some(PendingGrant::DeclineOnly { deadline_ms })
        }
    }
}

#[cfg(test)]
mod tests;
