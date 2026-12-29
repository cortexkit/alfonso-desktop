use std::collections::BTreeMap;

use serde_json::{Value, value::RawValue};
use subc_client_rs::CallError;

use super::{AnswerOutcome, Decision, checks::OpenFacts};
use crate::{
    approval_registration::{PairingIdentity, RouteGeneration},
    grant_review::CarrierEvidence,
    wire::{
        consent::{UniqueJson, read_record},
        maybe_sent,
    },
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fold {
    NotSent,
    Refused,
    Unknown,
    /// The timestamp was refused and the request is still open. Read its
    /// clock again, but don't keep the refused signature for another press.
    RecheckTime,
    Settled(AnswerOutcome),
    /// The vault refused, for the reason in these words, so nothing went to
    /// Approvals.
    VaultRefused(&'static str),
    /// The vault's computer holds the vault back from this app.
    VaultHeld,
    /// The vault may have granted, or has, and the answer didn't go.
    Unfinished,
}

impl Fold {
    pub(super) fn outcome(&self) -> AnswerOutcome {
        match self {
            Self::NotSent => AnswerOutcome::NotSent,
            Self::Refused => AnswerOutcome::Refused,
            Self::Unknown | Self::RecheckTime => AnswerOutcome::Unknown,
            Self::Settled(outcome) => *outcome,
            Self::VaultRefused(why) => AnswerOutcome::VaultRefused(why),
            Self::VaultHeld => AnswerOutcome::VaultHeld,
            Self::Unfinished => AnswerOutcome::Unknown,
        }
    }
}

pub(super) struct ReplyEvidence {
    pub(super) fold: Fold,
    pub(super) deadline_ms: Option<i64>,
}

impl From<Fold> for ReplyEvidence {
    fn from(fold: Fold) -> Self {
        Self {
            fold,
            deadline_ms: None,
        }
    }
}

#[derive(Clone, Copy)]
enum Attribution<'a> {
    Here,
    Paired(Option<&'a str>),
}

pub(super) fn fold_reply(
    reply: Result<Vec<u8>, CallError>,
    press: &OpenFacts,
    choice: Decision,
) -> ReplyEvidence {
    let attribution = match press.route.generation() {
        RouteGeneration::Here(_) => Attribution::Here,
        RouteGeneration::Paired(_) => Attribution::Paired(
            press
                .pairing
                .as_ref()
                .map(PairingIdentity::device_fingerprint),
        ),
    };
    fold(
        reply,
        &press.key.id,
        &press.carrier,
        (choice, &press.allow_choice),
        attribution,
    )
}

/// The decision that was sent, with the choice that allows on this card.
type Chosen<'a> = (Decision, &'a str);

fn fold(
    reply: Result<Vec<u8>, CallError>,
    id: &str,
    carrier: &CarrierEvidence,
    choice: Chosen<'_>,
    attribution: Attribution<'_>,
) -> ReplyEvidence {
    // The client can send an answer again after an attempt that may have
    // arrived, and `NotSent` then speaks of the last attempt alone.
    if let Err(error) = &reply
        && !matches!(error, CallError::Module(_))
        && !maybe_sent(error)
    {
        return Fold::NotSent.into();
    }
    if matches!(attribution, Attribution::Paired(None)) {
        return Fold::Unknown.into();
    }
    match reply {
        Ok(body) => {
            decode(&body, id, carrier, choice, attribution).unwrap_or_else(|| Fold::Unknown.into())
        }
        // The transport supplies a typed refusal here, not a raw envelope.
        Err(CallError::Module(error)) if clean_refusal(&error.code, error.detail.as_ref()) => {
            Fold::Refused.into()
        }
        _ => Fold::Unknown.into(),
    }
}

fn clean_refusal(code: &str, detail: Option<&Value>) -> bool {
    matches!(
        code,
        "elicitation_invalid_answer"
            | "elicitation_grant_card_required"
            | "elicitation_flow_install_grants_required"
            | "elicitation_flow_install_entry_statements_required"
            | "elicitation_flow_install_fleet_statements_required"
    ) && !detail.is_some_and(claims_answer)
}

fn claims_answer(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            matches!(
                key.as_str(),
                "result"
                    | "error"
                    | "ok"
                    | "code"
                    | "elicitation"
                    | "elicitationId"
                    | "alreadyAnswered"
                    | "grant"
                    | "answeredChoiceId"
                    | "answeredAtMs"
                    | "answeredDevice"
                    | "answeredSurface"
            ) || claims_answer(value)
        }),
        Value::Array(values) => values.iter().any(claims_answer),
        _ => false,
    }
}

fn contains_member(object: &Value, names: &[&str]) -> bool {
    names.iter().any(|name| object.get(name).is_some())
}

fn decode(
    body: &[u8],
    id: &str,
    carrier: &CarrierEvidence,
    choice: Chosen<'_>,
    attribution: Attribution<'_>,
) -> Option<ReplyEvidence> {
    let UniqueJson(outer) = serde_json::from_slice(body).ok()?;
    if outer.as_object()?.len() != 1 {
        return None;
    }
    match (outer.get("result"), outer.get("error")) {
        (None, Some(error)) => {
            let code = error.get("code")?.as_str()?;
            error.get("message")?.as_str()?;
            let standalone = error
                .as_object()?
                .keys()
                .all(|key| matches!(key.as_str(), "code" | "message" | "detail"));
            (standalone && clean_refusal(code, error.get("detail"))).then_some(Fold::Refused.into())
        }
        (Some(result), None) => decode_result(body, result, id, carrier, choice, attribution),
        _ => None,
    }
}

fn decode_result(
    body: &[u8],
    result: &Value,
    id: &str,
    carrier: &CarrierEvidence,
    choice: Chosen<'_>,
    attribution: Attribution<'_>,
) -> Option<ReplyEvidence> {
    if !result.as_object()?.keys().all(|key| {
        matches!(
            key.as_str(),
            "ok" | "alreadyAnswered" | "code" | "elicitation"
        )
    }) {
        return None;
    }
    let elicitation = result.get("elicitation")?;
    if contains_member(
        elicitation,
        &[
            "error",
            "ok",
            "code",
            "alreadyAnswered",
            "elicitation",
            "detail",
        ],
    ) {
        return None;
    }

    // The consent reader checks the actual wire record, not a reconstructed card.
    let raw: BTreeMap<String, &RawValue> = serde_json::from_slice(body).ok()?;
    let result_raw: BTreeMap<String, &RawValue> =
        serde_json::from_str(raw.get("result")?.get()).ok()?;
    let card = read_record(result_raw.get("elicitation")?).ok()?;
    if card.id != id || !card.has_positive_grant_identity() {
        return None;
    }
    if !carrier.proves_equal(card.grant_carrier()?) {
        return None;
    }

    if card.state == "pending"
        && choice.0 == Decision::Allow
        && carrier.issues_hour(choice.1)
        && result.get("ok") == Some(&Value::Bool(false))
        && matches!(
            result.get("code")?.as_str()?,
            "hour_over" | "signed_before_card" | "signed_ahead"
        )
        && result.get("alreadyAnswered").is_none()
        && !contains_member(
            elicitation,
            &[
                "answeredChoiceId",
                "answeredAtMs",
                "answeredDevice",
                "answeredSurface",
            ],
        )
    {
        return Some(Fold::RecheckTime.into());
    }
    if card.state != "answered" {
        return None;
    }

    let answered = elicitation.get("answeredChoiceId")?.as_str()?;
    let (ours, other) = match choice {
        (Decision::Allow, allow) => (allow, "decline"),
        (Decision::Decline, allow) => ("decline", allow),
    };
    // A card that offers a choice can have been answered with any other one.
    let offered = card.offers_records();
    let settled_otherwise = answered == other || (offered && answered != ours);
    let already = result.get("alreadyAnswered");
    let device = elicitation.get("answeredDevice");
    let surface = elicitation.get("answeredSurface");
    if (device.is_some() && surface.is_some())
        || device.is_some_and(|value| !value.is_string())
        || surface.is_some_and(|value| !value.is_string())
    {
        return None;
    }
    let fold = match (result.get("ok")?.as_bool()?, result.get("code")) {
        (false, Some(code))
            if code == "conflict" && settled_otherwise && already.is_none_or(Value::is_boolean) =>
        {
            Fold::Settled(AnswerOutcome::Refused)
        }
        (true, None) if answered == ours => {
            let already = already?.as_bool()?;
            let attributed = match attribution {
                Attribution::Here => {
                    device.is_none() && surface.and_then(Value::as_str) == Some("operator_app")
                }
                Attribution::Paired(Some(expected)) => {
                    surface.is_none() && device.and_then(Value::as_str) == Some(expected)
                }
                Attribution::Paired(None) => false,
            };
            if !attributed && (device.is_some() || surface.is_some()) {
                return None;
            }
            if already || !attributed {
                Fold::Unknown
            } else {
                Fold::Settled(AnswerOutcome::Accepted)
            }
        }
        _ => return None,
    };
    Some(ReplyEvidence {
        fold,
        deadline_ms: card.grant_deadline_ms(),
    })
}

#[cfg(test)]
mod tests;
