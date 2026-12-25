//! A fleet card's one Decline, on this computer's list or a paired
//! computer's, and never behind the switch that turns Allow on.
//!
//! A Decline answers the filing Approvals holds, not the permission the
//! vault would grant, so it needs nothing an Allow needs: no machine id, no
//! vault, no approval key, no envelope and no signature. It needs the card
//! to offer exactly one usable Decline, the filing's own deadline
//! (`expiresAtMs`) to be readable and not yet reached on the actual clock,
//! and the route the card was served on. That holds even when the card's
//! statements can't be read.
//!
//! - [`review`] is what a window draws the Decline from: the filing as
//!   served, its route and the numbers that say where it was observed. A
//!   press acts only if the review it drew is still the current one.
//! - [`Review::hand_off`] builds the one answer, afresh every time: the
//!   card, `decline` and both fleet features ([`FLEET_FEATURES`]), nothing
//!   kept from an earlier answer under the same id.
//! - [`Handoff::returned`] reads what Approvals sent back, from the raw
//!   reply, and only a record of this very filing answered as sent, on this
//!   route, proves the Decline was taken ([`Declined::Taken`]).
//!
//! [`FLEET_FEATURES`]: crate::wire::consent::FLEET_FEATURES

use std::sync::Arc;

use serde_json::{Map, Value};
use subc_client_rs::CallError;

use super::{Action, Filing, MOST_SAFE, paired};
use crate::approval_registration::PairingIdentity;
use crate::wire::consent::{self, AnswerRequest, Card, UniqueJson};
use crate::wire::maybe_sent;
use crate::wire::vault_approval::Duration;

/// This desktop as the device that answers on a pairing with a paired
/// computer, as the app's registration rules know it when a review is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub(super) id: String,
    pub(super) device: String,
    pub(super) incarnation: u64,
}

impl Pairing {
    pub fn of(identity: &PairingIdentity) -> Self {
        Self {
            id: identity.pairing_id().to_owned(),
            device: identity.device_fingerprint().to_owned(),
            incarnation: identity.incarnation(),
        }
    }

    /// The pairing's id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The device fingerprint Approvals there records this desktop's
    /// answers under.
    pub fn device(&self) -> &str {
        &self.device
    }
}

/// The list a card was read from, with what says where it was observed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feed {
    /// This computer's list, over the connection to its daemon at `epoch`,
    /// zero while there is none.
    Local { epoch: u64 },
    /// Paired computer `computer`'s list, by the fingerprint that serves
    /// it, over the link bound under `binding` (none while it has none),
    /// with this desktop's pairing there when the app knows it.
    Paired {
        computer: String,
        binding: Option<u64>,
        pairing: Option<Pairing>,
    },
}

/// One card's Decline as a window draws it: the filing exactly as served,
/// the round by presence and value, the filing's own deadline, the feed it
/// came from and `list`, a number the app moves whenever anything in its
/// lists of approvals changes. Two reviews are equal only if every one of
/// these is, so a card replaced and put back is not the card drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    card: String,
    round: Option<u64>,
    filing: Arc<Filing>,
    expires_at_ms: i64,
    feed: Feed,
    list: u64,
}

/// The Decline marked `card` takes on `feed`, observed under `list`: none
/// for a card that isn't marked or pending, offers no single usable
/// Decline, or has no deadline or round that can be read.
pub fn review(card: &Card, feed: Feed, list: u64) -> Option<Review> {
    let filing = card.fleet.clone()?;
    if card.state != "pending" || !filing.declines() {
        return None;
    }
    let round = match filing.round() {
        None => None,
        Some(round) => Some(round.as_u64().filter(|round| *round <= MOST_SAFE as u64)?),
    };
    Some(Review {
        card: card.id.clone(),
        round,
        expires_at_ms: filing.deadline()?,
        filing,
        feed,
        list,
    })
}

impl Review {
    pub fn card(&self) -> &str {
        &self.card
    }

    /// The round as served, none when the card omits one.
    pub fn round(&self) -> Option<u64> {
        self.round
    }

    pub fn feed(&self) -> &Feed {
        &self.feed
    }

    /// The filing exactly as Approvals served it when the review was made.
    pub fn filing(&self) -> &Filing {
        &self.filing
    }

    /// Whether the Decline may still go at `now_ms` on the actual clock: a
    /// safe nonnegative time strictly before the filing's own deadline. The
    /// deadline's own millisecond is already too late.
    pub fn open_at(&self, now_ms: i64) -> bool {
        (0..=MOST_SAFE).contains(&now_ms) && now_ms < self.expires_at_ms
    }

    /// The app-wide key a Decline on a paired computer's list is held
    /// under: that computer, the pairing when the app knows it, the card
    /// and its round. None on this computer's list, whose filings are held
    /// under [`super::local::AttemptKey::decline`].
    pub fn paired_key(&self) -> Option<paired::AttemptKey> {
        match &self.feed {
            Feed::Local { .. } => None,
            Feed::Paired {
                computer, pairing, ..
            } => Some(paired::AttemptKey::new(
                computer,
                pairing.as_ref().map(Pairing::id),
                &self.card,
                self.round,
            )),
        }
    }

    /// The one answer this review's Decline sends: the card, `decline` and
    /// both fleet features, built now, never taken from an answer kept for
    /// an earlier card under the same id. Whatever a receipt for it must
    /// show of who answered is taken from the review at the same moment.
    pub fn hand_off(self) -> Handoff {
        let request = AnswerRequest::fleet_choice(
            &self.card,
            self.round.unwrap_or_default(),
            (&self.filing, Duration::Once),
            Action::Decline,
            false,
        );
        Handoff {
            review: self,
            request,
        }
    }
}

/// One press's Decline, handed on once: the review it acted on and the
/// answer that carries it. It can't be copied, so whatever sends it takes
/// the only one. No Debug: the answer it carries has none.
pub struct Handoff {
    review: Review,
    request: AnswerRequest,
}

/// What Approvals' reply to a fleet card's Decline proves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Declined {
    /// A record of the very filing declined, answered as sent on its route.
    Taken,
    /// The filing ended before the answer, answered otherwise, expired or
    /// withdrawn, with the words the dialog shows for it. Nothing claims
    /// this Decline was taken.
    Ended(String),
    /// Approvals refused the answer in a reply that says only that, and the
    /// card waits still; the words say why.
    Refused(String),
    /// The transport proved the answer never left.
    NotSent,
    /// Anything else: a lost or doubtful reply, a record of another card,
    /// round or filing, a bare `ok`, or a receipt that can't show this
    /// desktop answered. Nobody can be sure what became of the Decline.
    Unproven,
}

impl Handoff {
    pub fn review(&self) -> &Review {
        &self.review
    }

    /// The answer as it goes to Approvals.
    pub fn request(&self) -> &AnswerRequest {
        &self.request
    }

    /// What Approvals' raw reply to this Decline proves, read whole before
    /// anything else reads it: only the bare reply or the one `result`
    /// around it counts, holding either an answer or a refusal alone.
    pub fn returned(&self, reply: &Result<Vec<u8>, CallError>) -> Declined {
        let body = match reply {
            Err(CallError::Module(refusal)) if !refusal.detail.as_ref().is_some_and(claims) => {
                return self.refused(&refusal.code, refusal.detail.as_ref(), None);
            }
            Err(CallError::Module(_)) => return Declined::Unproven,
            // `NotSent` can speak of the client's last attempt alone.
            Err(error) if !maybe_sent(error) => return Declined::NotSent,
            Err(_) => return Declined::Unproven,
            Ok(body) => body,
        };
        let Some(reply) = reply_of(body) else {
            return Declined::Unproven;
        };
        if let Some(error) = reply.get("error") {
            let code = error
                .get("code")
                .and_then(Value::as_str)
                .filter(|code| !code.is_empty());
            return match code {
                Some(code) if reply.len() == 1 && error.is_object() && !claims(error) => {
                    self.refused(code, error.get("detail"), None)
                }
                _ => Declined::Unproven,
            };
        }
        let only = |names: &[&str]| reply.keys().all(|key| names.contains(&key.as_str()));
        match reply.get("ok") {
            Some(Value::Bool(true))
                if only(&["ok", "alreadyAnswered", "elicitation"])
                    && reply.get("alreadyAnswered").is_none_or(Value::is_boolean)
                    && reply
                        .get("elicitation")
                        .is_some_and(|record| self.confirms(record)) =>
            {
                Declined::Taken
            }
            Some(Value::Bool(false))
                if only(&["ok", "code", "message", "detail", "elicitation"])
                    && reply.get("message").is_none_or(Value::is_string)
                    && !reply.get("detail").is_some_and(claims) =>
            {
                match reply
                    .get("code")
                    .and_then(Value::as_str)
                    .filter(|code| !code.is_empty())
                {
                    Some(code) => self.refused(code, reply.get("detail"), reply.get("elicitation")),
                    None => Declined::Unproven,
                }
            }
            _ => Declined::Unproven,
        }
    }

    /// What Approvals' refusal `code` proves. Only a conflict with a record
    /// of this very filing says how it ended; any other refusal carrying a
    /// record is one nobody can read for sure.
    fn refused(&self, code: &str, detail: Option<&Value>, record: Option<&Value>) -> Declined {
        match (code, record) {
            ("conflict", Some(record)) if self.same_filing(record) => {
                match record.get("state").and_then(Value::as_str) {
                    Some("answered") => {
                        let chosen = record
                            .get("answeredChoiceId")
                            .and_then(Value::as_str)
                            .and_then(|id| self.review.filing.word_for(id));
                        Declined::Ended(consent::answered_first(chosen))
                    }
                    Some("expired") => Declined::Ended(consent::EXPIRED_FIRST.into()),
                    Some("withdrawn") => Declined::Ended(consent::WITHDRAWN_FIRST.into()),
                    _ => Declined::Unproven,
                }
            }
            ("conflict", _) | (_, Some(_)) => Declined::Unproven,
            ("elicitation_expired", None) => Declined::Ended(consent::EXPIRED_FIRST.into()),
            ("not_found", None) => {
                Declined::Ended(consent::answer_refusal_words("not_found", None))
            }
            (code, None) => Declined::Refused(consent::answer_refusal_words(code, detail)),
        }
    }

    /// Whether `record` is this very filing: the same members as served,
    /// by presence and value, its id and round among them.
    fn same_filing(&self, record: &Value) -> bool {
        Filing::read(record).as_deref() == Some(&*self.review.filing)
    }

    /// Whether `record` proves this Decline was taken: this very filing,
    /// answered, with `decline`, by whoever answers on this route.
    fn confirms(&self, record: &Value) -> bool {
        let Some(fields) = record.as_object() else {
            return false;
        };
        let text = |name: &str| fields.get(name).and_then(Value::as_str);
        if !self.same_filing(record)
            || text("state") != Some("answered")
            || text("answeredChoiceId") != Some(Action::Decline.id())
            || SIGNED.iter().any(|name| fields.contains_key(*name))
        {
            return false;
        }
        match &self.review.feed {
            // This computer's operator app answered it, and nothing of a
            // paired device's answer is on the record, not even a null.
            Feed::Local { .. } => {
                text("answeredSurface") == Some(OPERATOR_APP)
                    && !fields.contains_key("answeredDevice")
                    && !fields.contains_key("secretUseAnswer")
            }
            // This desktop answered it over the pairing the review was made
            // under, declining every item the filing holds.
            Feed::Paired {
                pairing: Some(pairing),
                ..
            } => {
                device_fingerprint(pairing.device())
                    && text("answeredDevice") == Some(pairing.device())
                    && !fields.contains_key("answeredSurface")
                    && match fields.get("secretUseAnswer") {
                        Some(answer) => declines_every_item(answer, &self.review.filing),
                        // A permission card's record says which option was
                        // taken and by whom, and nothing of a secret.
                        None => self.review.filing.offers_choice(),
                    }
            }
            // Without the pairing, no receipt can show this desktop answered.
            Feed::Paired { pairing: None, .. } => false,
        }
    }
}

/// The surface Approvals records for an answer from this computer's own
/// operator app.
const OPERATOR_APP: &str = "operator_app";

/// Members only a signed answer carries, at the top of an answered record:
/// a Decline's record has none, and a signed Allow's keeps them inside its
/// `secretUseAnswer`.
pub(super) const SIGNED: [&str; 3] = ["signature", "signature_b64url", "envelope_b64url"];

/// Whether `device` is a device fingerprint as Approvals records one on a
/// pairing: exactly 32 lower-case hex digits.
pub(super) fn device_fingerprint(device: &str) -> bool {
    device.len() == 32
        && device
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Whether `answer`, a paired receipt's `secretUseAnswer`, declines every
/// item of `filing` and says nothing else: the decision, and one row per
/// item in the filing's order, each its request id and `decline`. No
/// envelope, digest or signature.
fn declines_every_item(answer: &Value, filing: &Filing) -> bool {
    let decline = Value::from(Action::Decline.id());
    let Some(ids) = filing
        .member("secretUse")
        .and_then(|secret_use| secret_use.get("items"))
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .map(|item| item.get("request_id")?.as_str())
                .collect::<Option<Vec<_>>>()
        })
    else {
        return false;
    };
    let Some(answer) = answer.as_object() else {
        return false;
    };
    let rows = answer.get("items").and_then(Value::as_array);
    answer.len() == 2
        && answer.get("decision") == Some(&decline)
        && rows.is_some_and(|rows| {
            !ids.is_empty()
                && rows.len() == ids.len()
                && rows.iter().zip(&ids).all(|(row, id)| {
                    row.as_object().is_some_and(|row| {
                        row.len() == 2
                            && row.get("decision") == Some(&decline)
                            && row.get("request_id").and_then(Value::as_str) == Some(*id)
                    })
                })
        })
}

/// The reply a body holds, if it holds one plainly: an object, bare or
/// inside the one `result` member, without a repeated member at any depth.
pub(super) fn reply_of(body: &[u8]) -> Option<Map<String, Value>> {
    let UniqueJson(outer) = serde_json::from_slice(body).ok()?;
    let mut fields = match outer {
        Value::Object(fields) => fields,
        _ => return None,
    };
    match fields.remove("result") {
        Some(Value::Object(reply)) if fields.is_empty() => Some(reply),
        Some(_) => None,
        None => Some(fields),
    }
}

/// Whether `value`, at any depth, carries a member that claims an outcome,
/// so that a refusal carrying it can't be read as a refusal alone.
pub(super) fn claims(value: &Value) -> bool {
    super::local::replies::claims(value)
}

/// Fleet Declines whose reply proved nothing, each with the filing as it
/// was served and the route it went to. Nothing more is sent for any of
/// them; only a read of the original route's pending list that can tell
/// may yet settle one. Nothing is saved, so a restart starts with none.
#[derive(Default)]
pub struct Unresolved {
    held: Vec<Handoff>,
}

impl Unresolved {
    pub fn hold(&mut self, handoff: Handoff) {
        self.held.push(handoff);
    }

    /// Every Decline held, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Handoff> {
        self.held.iter()
    }

    /// Lets go of the Declines held for the filing `target` names, once a
    /// read of its list told what became of it. Nothing is sent again.
    pub fn told(&mut self, target: &super::readback::Target) {
        self.held.retain(|handoff| {
            handoff.review.card != target.card() || !target.is(&handoff.review.filing)
        });
    }
}
