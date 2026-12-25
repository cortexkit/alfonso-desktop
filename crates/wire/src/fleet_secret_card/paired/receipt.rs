//! What Approvals' reply to a paired fleet card's signed Allow proves.
//!
//! The Allow goes to Approvals on the computer whose list holds the card,
//! signed here; no vault is asked anything, on either computer. So what a
//! reply can prove is that Approvals recorded the answer, never that the
//! vault granted anything: no grant is ever read into a receipt.
//!
//! Only a record of the very filing the review was made from proves this
//! Allow was taken ([`Allowed::Taken`]): its id and round as served (an
//! omitted round is not an explicit zero), answered `allow`, by this
//! desktop on the pairing it answered under, never by this computer's own
//! operator app, and carrying exactly the signed answer that went: the
//! decision, the duration, one row per item with its decision and request
//! id, the envelope, its digest and the signature. Anything less, a bare
//! `ok` included, proves nothing about this send ([`Allowed::Unproven`]).
//!
//! Approvals' refusal of the answer as invalid, in a reply that says only
//! that, leaves the filing waiting ([`Allowed::Invalid`]). Its Allow stays
//! spent; the filing's one Decline may go only once a watch delivery over
//! the same link, received after that refusal, shows the same filing again
//! ([`super::Attempts::observe`]).

use std::sync::Arc;

use serde_json::Value;
use subc_client_rs::CallError;

use super::super::Filing;
use super::super::decline::{SIGNED, claims, device_fingerprint, reply_of};
use super::{AttemptKey, Owner, Served};
use crate::approval_registration::{ConnectionIdentity, LiveRoute, RouteGeneration};
use crate::wire::consent;

/// One signed Allow as it was handed to the link: whose press it was, the
/// filing it answered, the link it went over, the device this desktop
/// answers as on that pairing, taken as it was handed on, and the answer a
/// record of it must carry. It can't be copied: what landed for it is read
/// once.
pub struct Sent {
    key: AttemptKey,
    owner: Owner,
    filing: Arc<Filing>,
    route: ConnectionIdentity,
    device: String,
    /// The `secretUseAnswer` a record of this Allow carries, exactly.
    answer: Value,
    /// The option it answered with.
    choice: &'static str,
}

/// What Approvals' reply to a paired fleet card's signed Allow proves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allowed {
    /// A record of the very filing allowed, answered with exactly the
    /// signed answer sent, by this desktop on its pairing. Approvals
    /// recorded the answer; whether the vault grants is not said.
    Taken,
    /// The filing ended before the answer, answered otherwise, expired or
    /// withdrawn, with the words the dialog shows for it. Nothing claims
    /// this Allow was taken.
    Ended(String),
    /// Approvals refused the answer as invalid in a reply that says only
    /// that, and the card waits still; the words say why. The Allow stays
    /// spent.
    Invalid(String),
    /// Approvals refused the answer for another reason, in a reply that
    /// says only that; the words say why.
    Refused(String),
    /// The transport proved the answer never left.
    NotSent,
    /// Anything else: a lost or doubtful reply, a record of another card,
    /// round, filing, answer or device, a bare `ok`, or an error mixed with
    /// a record. Nobody can be sure what became of the Allow.
    Unproven,
}

impl Sent {
    pub(super) fn new(
        key: AttemptKey,
        owner: Owner,
        served: &Served,
        device: &str,
        answer: Value,
        choice: &'static str,
    ) -> Self {
        Self {
            key,
            owner,
            filing: served.filing().clone(),
            route: served.route().clone(),
            device: device.to_owned(),
            answer,
            choice,
        }
    }

    /// The app-wide key of the filing it answered.
    pub fn key(&self) -> &AttemptKey {
        &self.key
    }

    /// Whose press it was.
    pub fn owner(&self) -> Owner {
        self.owner
    }

    /// The card's id.
    pub fn card(&self) -> &str {
        self.key.card()
    }

    /// The filing exactly as served when it was reviewed.
    pub fn filing(&self) -> &Filing {
        &self.filing
    }

    /// The paired computer whose list holds the card, by the fingerprint
    /// that serves it.
    pub fn computer(&self) -> &str {
        self.route.computer()
    }

    /// The number of the binding whose link it went over.
    pub fn binding(&self) -> Option<u64> {
        match self.route.generation() {
            RouteGeneration::Paired(number) => Some(number),
            RouteGeneration::Here(_) => None,
        }
    }

    /// Whether `live` is the very link it went over.
    pub fn over(&self, live: &LiveRoute) -> bool {
        live.identity() == self.route
    }

    /// What Approvals' raw reply to this Allow proves, read whole before
    /// anything else reads it: only the bare reply or the one `result`
    /// around it counts, holding either an answer or a refusal alone.
    pub fn returned(&self, reply: &Result<Vec<u8>, CallError>) -> Allowed {
        let body = match reply {
            Err(CallError::NotSent(_)) => return Allowed::NotSent,
            Err(CallError::Module(refusal)) if !refusal.detail.as_ref().is_some_and(claims) => {
                return self.refused(&refusal.code, refusal.detail.as_ref(), None);
            }
            Err(_) => return Allowed::Unproven,
            Ok(body) => body,
        };
        let Some(reply) = reply_of(body) else {
            return Allowed::Unproven;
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
                _ => Allowed::Unproven,
            };
        }
        let only = |names: &[&str]| reply.keys().all(|key| names.contains(&key.as_str()));
        match reply.get("ok") {
            Some(Value::Bool(true))
                if only(&["ok", "alreadyAnswered", "elicitation"])
                    && reply.get("alreadyAnswered").is_none_or(Value::is_boolean)
                    && self.fresh(reply.get("alreadyAnswered"))
                    && reply
                        .get("elicitation")
                        .is_some_and(|record| self.confirms(record)) =>
            {
                Allowed::Taken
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
                    None => Allowed::Unproven,
                }
            }
            _ => Allowed::Unproven,
        }
    }

    /// What Approvals' refusal `code` proves. Only a conflict with a record
    /// of this very filing says how it ended; any other refusal carrying a
    /// record is one nobody can read for sure.
    fn refused(&self, code: &str, detail: Option<&Value>, record: Option<&Value>) -> Allowed {
        match (code, record) {
            ("conflict", Some(record)) if self.same_filing(record) => {
                match record.get("state").and_then(Value::as_str) {
                    Some("answered") => {
                        let chosen = record
                            .get("answeredChoiceId")
                            .and_then(Value::as_str)
                            .and_then(|id| self.filing.word_for(id));
                        Allowed::Ended(consent::answered_first(chosen))
                    }
                    Some("expired") => Allowed::Ended(consent::EXPIRED_FIRST.into()),
                    Some("withdrawn") => Allowed::Ended(consent::WITHDRAWN_FIRST.into()),
                    _ => Allowed::Unproven,
                }
            }
            ("conflict", _) | (_, Some(_)) => Allowed::Unproven,
            ("elicitation_expired", None) => Allowed::Ended(consent::EXPIRED_FIRST.into()),
            ("not_found", None) => Allowed::Ended(consent::answer_refusal_words("not_found", None)),
            ("elicitation_invalid_answer", None) => {
                Allowed::Invalid(consent::answer_refusal_words(code, detail))
            }
            (code, None) => Allowed::Refused(consent::answer_refusal_words(code, detail)),
        }
    }

    /// Whether `record` is this very filing: the same members as served,
    /// by presence and value, its id and round among them.
    fn same_filing(&self, record: &Value) -> bool {
        Filing::read(record).as_deref() == Some(&*self.filing)
    }

    /// Whether `record` proves this Allow was taken: this very filing,
    /// answered `allow` by this desktop on its pairing, with exactly the
    /// signed answer sent, and nothing of another surface's answer on it.
    fn confirms(&self, record: &Value) -> bool {
        let Some(fields) = record.as_object() else {
            return false;
        };
        let text = |name: &str| fields.get(name).and_then(Value::as_str);
        self.same_filing(record)
            && text("state") == Some("answered")
            && text("answeredChoiceId") == Some(self.choice)
            && !SIGNED.iter().any(|name| fields.contains_key(*name))
            && device_fingerprint(&self.device)
            && text("answeredDevice") == Some(self.device.as_str())
            && !fields.contains_key("answeredSurface")
            && match fields.get("secretUseAnswer") {
                Some(answer) => *answer == self.answer,
                None => self.filing.offers_choice(),
            }
    }

    /// Whether a reply that says `already` can speak of this very send. The
    /// record of a permission card doesn't carry the signed answer, so one
    /// that was there before doesn't show whose bytes it holds.
    fn fresh(&self, already: Option<&Value>) -> bool {
        !self.filing.offers_choice() || already == Some(&Value::Bool(false))
    }

    /// Whether `served`, the capture of the card a watch delivery marked
    /// `mark` last covered
    /// ([`crate::wire::consent::Approvals::fleet_paired_shown`]), shows this
    /// very filing still waiting over the very link this Allow went over,
    /// received strictly after a reply marked `after`.
    pub(super) fn shown_again(&self, served: &Served, mark: u64, after: u64) -> bool {
        mark > after && served.is(&self.filing, &self.route)
    }
}

/// Names the press and the filing only: the answer it carries is the
/// person's own signed approval and stays out of logs.
impl std::fmt::Debug for Sent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sent")
            .field("key", &self.key)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}
