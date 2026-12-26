//! What a fleet Allow's vault commit and its one choice came back with,
//! read from the raw reply first.
//!
//! The ordinary readers keep what they can use and pass over the rest: an
//! error beside a result, a second result, a member they don't know. For a
//! fleet Allow the rest matters, so each reply is read whole here before
//! them. Only the recorded shapes prove anything: the bare reply or the
//! one `result` around it, holding either the result or an error alone,
//! or a typed refusal from the module. Anything else is a reply nobody can
//! be sure of, and nothing more is sent after one.

use serde_json::Value;
use subc_client_rs::CallError;

use crate::wire::consent::UniqueJson;
use crate::wire::maybe_sent;
use crate::wire::vault_answer;
use crate::wire::vault_cards::{
    ApprovalError, ApprovalOutcome, ApprovalReply, ApprovalRequest, ConfirmationRefusal,
};

/// What the vault's reply to a fleet Allow's commit proves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Committed {
    /// The vault granted the one request the envelope names, and said
    /// nothing else: the grant is final.
    Granted,
    /// The vault refused that one request, in a well-formed row: nothing
    /// was granted, and this Allow ends.
    Refused,
    /// The person's check turned the commit down before the vault wrote
    /// anything, in a reply that says only that: a new press may try again,
    /// once `retry_at_ms` has come when the check asked for a wait.
    Cancelled {
        refusal: ConfirmationRefusal,
        retry_at_ms: Option<i64>,
    },
    /// The transport proved the commit never left.
    NotSent,
    /// The vault refused a commit sent again because it takes one for two
    /// minutes only. It looks for its earlier reply first, so this proves
    /// that nothing was granted the first time: a new press may try again.
    TooLate,
    /// Anything else, recognized or not: the vault may hold the grant.
    Uncertain,
}

/// What the vault's reply to `request`, the commit of the one statement
/// `request_id`, proves. `received_at_ms` is the app's clock when it came
/// back, which a wait the person's check asks for starts from.
pub fn committed(
    request: &ApprovalRequest,
    request_id: &str,
    reply: &Result<Vec<u8>, CallError>,
    received_at_ms: i64,
) -> Committed {
    let body = match reply {
        Ok(body) => body,
        Err(error @ CallError::Module(refusal))
            if refusal.code == "approval_declined"
                && !refusal.detail.as_ref().is_some_and(claims) =>
        {
            return cancelled(ApprovalError::from_call(error), received_at_ms);
        }
        Err(CallError::Module(_)) => return Committed::Uncertain,
        // `NotSent` can speak of the client's last attempt alone.
        Err(error) if !maybe_sent(error) => return Committed::NotSent,
        Err(_) => return Committed::Uncertain,
    };
    let Some(reply_value) = one_reply(body) else {
        return Committed::Uncertain;
    };
    match (reply_value.get("results"), reply_value.get("error")) {
        (Some(_), None) => match request.reply(body) {
            Ok(ApprovalReply::Secrets(rows)) => match rows.as_slice() {
                [row] if row.request_id == request_id => match row.outcome {
                    ApprovalOutcome::Granted => Committed::Granted,
                    ApprovalOutcome::Refused { .. } => Committed::Refused,
                },
                _ => Committed::Uncertain,
            },
            _ => Committed::Uncertain,
        },
        (None, Some(error)) if !claims_inside(error) => match request.reply(body) {
            Err(error) => cancelled(error, received_at_ms),
            Ok(_) => Committed::Uncertain,
        },
        _ => Committed::Uncertain,
    }
}

/// Whether the vault refused `request`, sent once more, only because it
/// comes too late for a first time ([`Committed::TooLate`]).
pub(super) fn too_late(request: &ApprovalRequest, reply: &Result<Vec<u8>, CallError>) -> bool {
    let rows = reply
        .as_ref()
        .ok()
        .and_then(|body| request.reply(body).ok());
    matches!(rows, Some(ApprovalReply::Secrets(rows)) if vault_answer::too_late(&rows))
}

/// A refusal is a cancellation only when it is the person's check turning
/// the commit down, read in full: any other code, or a delay that can't
/// be read, proves nothing about what the vault wrote.
fn cancelled(error: ApprovalError, received_at_ms: i64) -> Committed {
    match error.confirmation {
        Some(refusal @ ConfirmationRefusal::Declined { .. }) => Committed::Cancelled {
            retry_at_ms: refusal.retry_at_ms(received_at_ms),
            refusal,
        },
        _ => Committed::Uncertain,
    }
}

/// What came of a fleet card's one choice, by the transport's own result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// The transport proved the choice never left: no choice was handed
    /// off.
    NotSent,
    /// Approvals took the choice. The vault has granted the filing before
    /// any choice goes, so nothing else has to be proven.
    Taken,
    /// Approvals refused the choice, in a reply that says only that, with
    /// the words the dialog shows for it.
    Refused(String),
    /// Anything else, such as a lost reply or one that says two things.
    Unproven,
}

/// What Approvals' reply to a fleet card's one choice proves.
pub fn chosen(reply: &Result<Vec<u8>, CallError>) -> Chosen {
    let body = match reply {
        Err(CallError::Module(refusal)) if !refusal.detail.as_ref().is_some_and(claims) => {
            return Chosen::Refused(crate::wire::consent::answer_refusal_words(
                &refusal.code,
                refusal.detail.as_ref(),
            ));
        }
        Err(CallError::Module(_)) => return Chosen::Unproven,
        Err(error) if !maybe_sent(error) => return Chosen::NotSent,
        Err(_) => return Chosen::Unproven,
        Ok(body) if taken(body) => return Chosen::Taken,
        Ok(body) => body,
    };
    let refusal = one_reply(body).and_then(|reply| {
        let error = reply.get("error").filter(|error| !claims_inside(error))?;
        let code = error
            .get("code")?
            .as_str()
            .filter(|code| !code.is_empty())?;
        Some(crate::wire::consent::answer_refusal_words(
            code,
            error.get("detail"),
        ))
    });
    refusal.map_or(Chosen::Unproven, Chosen::Refused)
}

/// Whether a body says that the card is answered with this choice, now or
/// before, and nothing that speaks against it.
fn taken(body: &[u8]) -> bool {
    let Ok(UniqueJson(outer)) = serde_json::from_slice(body) else {
        return false;
    };
    let reply = match outer.get("result") {
        Some(reply) if outer.as_object().is_some_and(|fields| fields.len() == 1) => reply,
        Some(_) => return false,
        None => &outer,
    };
    let says = |member: &str| reply.get(member) == Some(&Value::Bool(true));
    (says("ok") || says("alreadyAnswered"))
        && reply.get("error").is_none()
        && reply.get("code").is_none()
}

/// The one reply a body holds, if it holds exactly that: an object with
/// one member, bare or inside the one `result` member, without a repeated
/// member at any depth.
fn one_reply(body: &[u8]) -> Option<Value> {
    let UniqueJson(outer) = serde_json::from_slice(body).ok()?;
    let fields = outer.as_object()?;
    let reply = match fields.get("result") {
        Some(reply) if fields.len() == 1 => reply,
        Some(_) => return None,
        None => &outer,
    };
    (reply.as_object()?.len() == 1).then(|| reply.clone())
}

/// Whether an error is anything but an object whose members claim no more
/// than a refusal: no result, row, answer or other error inside it.
fn claims_inside(error: &Value) -> bool {
    !error.is_object() || claims(error)
}

/// Whether `value`, at any depth, carries a member that claims an outcome.
pub(in crate::fleet_secret_card) fn claims(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| claimed(key) || claims(value)),
        Value::Array(values) => values.iter().any(claims),
        _ => false,
    }
}

fn claimed(key: &str) -> bool {
    matches!(
        key,
        "result"
            | "results"
            | "error"
            | "outcome"
            | "request_id"
            | "ok"
            | "alreadyAnswered"
            | "elicitation"
            | "elicitationId"
            | "answeredChoiceId"
            | "answeredSurface"
            | "answeredDevice"
            | "secretUseAnswer"
    )
}
