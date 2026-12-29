//! Callosum's presence requests ask a device to prove the person is there.
//! They are separate from Cingulate's presence report.

use std::fmt;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use subc_client_rs::CallError;

use crate::{
    operator_review::{PairedReview, ReviewFacts, ReviewOrigin, ReviewScope},
    wire::maybe_sent,
};

use super::{Op, PairingFacts, Plan, ReplyError, canonical, reply};

const REVIEW_RECEIVE_BUDGET: usize = 131_072;

/// The parameters actually used to open a watch. Neither `Targeted` nor
/// `Shared` admits full reviews, even after fallback from `Reviews`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceWatchMode {
    Targeted,
    Shared,
    Reviews,
    TargetedResults,
    SharedResults,
    ReviewResults,
}

impl PresenceWatchMode {
    pub fn reviews(self) -> bool {
        matches!(self, Self::Reviews | Self::ReviewResults)
    }

    pub fn results(self) -> bool {
        matches!(
            self,
            Self::TargetedResults | Self::SharedResults | Self::ReviewResults
        )
    }

    /// Decide at open on the authenticated session. Pass `None` when the peer's
    /// own hello is not readable; a local catalog or negotiated intersection
    /// cannot stand in for that one-sided announcement.
    pub fn requested(
        ready: bool,
        peer_hello_features: Option<&[&str]>,
        receive_budget: usize,
    ) -> Self {
        let features = peer_hello_features.unwrap_or_default();
        let reviews = ready
            && receive_budget >= REVIEW_RECEIVE_BUDGET
            && features.contains(&"presence-review-v1");
        match (reviews, features.contains(&"presence-result-v1")) {
            (true, true) => Self::ReviewResults,
            (true, false) => Self::Reviews,
            (false, true) => Self::SharedResults,
            (false, false) => Self::Shared,
        }
    }

    pub fn plan(self, fingerprint: &str) -> Plan {
        let params = match self {
            Self::Targeted => json!({}),
            Self::Shared => json!({"any_device": true}),
            Self::Reviews => json!({"any_device": true, "reviews": true}),
            Self::TargetedResults => json!({"marks": true, "results": true}),
            Self::SharedResults => json!({"any_device": true, "marks": true, "results": true}),
            Self::ReviewResults => {
                json!({"any_device": true, "marks": true, "results": true, "reviews": true})
            }
        };
        Plan::new(fingerprint, Op::CallosumPresenceWatch, params)
    }
}

/// A single watch carries requests addressed to this device and requests
/// any paired device may answer. If an older computer refuses this
/// subscription, the paired link asks once for targeted requests alone.
pub fn presence_watch(fingerprint: &str) -> Plan {
    PresenceWatchMode::Shared.plan(fingerprint)
}

/// Carry the already signed statement text exactly as it was signed.
pub fn presence_approve(
    fingerprint: &str,
    request_id: &str,
    statement: &str,
    signature: &[u8],
) -> Plan {
    Plan::new(
        fingerprint,
        Op::CallosumPresenceAnswer,
        json!({"request_id": request_id, "statement": statement, "signature": STANDARD.encode(signature)}),
    )
}

/// A decline does not take a statement or signature.
pub fn presence_decline(fingerprint: &str, request_id: &str) -> Plan {
    Plan::new(
        fingerprint,
        Op::CallosumPresenceAnswer,
        json!({"request_id": request_id, "answer": "decline"}),
    )
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PresenceRequest {
    pub request_id: String,
    pub asked_by: String,
    pub summary: String,
    pub summary_sha256: String,
    #[serde(deserialize_with = "decode_expiry")]
    pub expires_at_ms: u64,
    #[serde(flatten)]
    pub pairing: PairingFacts,
    #[serde(flatten)]
    pub audience: Audience,
}

/// Only a targeted request may belong to a prior press on this device.
/// The computer name is for display, never for pairing or signing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    Targeted,
    AnyDevice { computer_name: String },
}

impl<'de> Deserialize<'de> for Audience {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = Value::deserialize(deserializer)?;
        match (fields.get("any_device"), fields.get("computer_name")) {
            (None, None) => Ok(Self::Targeted),
            (Some(Value::Bool(true)), Some(Value::String(name))) if !name.trim().is_empty() => {
                Ok(Self::AnyDevice {
                    computer_name: name.clone(),
                })
            }
            _ => Err(D::Error::custom("unrecognized confirmation audience")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementError {
    SummaryHashMismatch,
    InvalidExpiry,
}

impl PresenceRequest {
    pub fn broadcast_name(&self) -> Option<&str> {
        match &self.audience {
            Audience::Targeted => None,
            Audience::AnyDevice { computer_name } => Some(computer_name),
        }
    }

    pub(crate) fn summary_matches(&self) -> bool {
        let hash = hex::encode(Sha256::digest(self.summary.as_bytes()));
        self.summary_sha256.strip_prefix("sha256:") == Some(hash.as_str())
    }
}

/// Prepare the bytes Callosum verifies. The rules must separately check that
/// the notice still belongs to the registered pairing and the open watch.
pub fn presence_statement(request: &PresenceRequest) -> Result<String, StatementError> {
    if !request.summary_matches() {
        return Err(StatementError::SummaryHashMismatch);
    }
    if request.expires_at_ms > canonical::MAX_SAFE_INTEGER as u64 {
        return Err(StatementError::InvalidExpiry);
    }
    let purpose = match request.audience {
        Audience::Targeted => "cortexkit-operator-presence-v1",
        Audience::AnyDevice { .. } => "cortexkit-operator-presence-any-v1",
    };
    Ok(canonical::encode(&json!({
        "answer": "approve",
        "computer": request.pairing.computer,
        "device_fingerprint": request.pairing.device_fingerprint,
        "expires_at_ms": request.expires_at_ms.to_string(),
        "pairing_id": request.pairing.pairing_id,
        "request_id": request.request_id,
        "summary_sha256": request.summary_sha256,
        "v": purpose,
    }))
    .expect("a presence statement has only string values"))
}

/// A full approval binds the verified canonical review, not its short summary.
pub(crate) fn review_statement(
    computer: &str,
    facts: &ReviewFacts,
    pairing: &PairingFacts,
) -> Option<String> {
    let identity = facts.identity();
    let presentation = facts.presentation();
    if !matches!(identity.origin(), ReviewOrigin::Paired(peer) if peer == computer)
        || presentation.expires_at_ms() > canonical::MAX_SAFE_INTEGER as u64
    {
        return None;
    }
    let scope = match presentation.scope() {
        ReviewScope::Shared => "any",
        ReviewScope::DeviceOnly => "device",
    };
    Some(
        canonical::encode(&json!({
            "answer": "approve",
            "computer": pairing.computer,
            "device_fingerprint": pairing.device_fingerprint,
            "expires_at_ms": presentation.expires_at_ms().to_string(),
            "pairing_id": pairing.pairing_id,
            "request_id": identity.request_id(),
            "review_digest": identity.digest(),
            "scope": scope,
            "v": "cortexkit-operator-presence-review-v1",
        }))
        .expect("a review statement has only string values"),
    )
}

fn decode_expiry<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let millis = match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text)
            if (text == "0" || !text.starts_with('0'))
                && text.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            text.parse().ok()
        }
        _ => None,
    };
    // Both encodings must round-trip to the same decimal digits in the signed
    // statement, and every allowed value is exactly representable in JSON peers.
    millis
        .filter(|&time| time <= canonical::MAX_SAFE_INTEGER as u64)
        .ok_or_else(|| D::Error::custom("invalid epoch milliseconds"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndReason {
    Answered,
    Expired,
    Withdrawn,
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Request(PresenceRequest),
    Ended {
        request_id: String,
        reason: EndReason,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MalformedNotice;

pub fn decode_notice(bytes: &[u8]) -> Result<Notice, MalformedNotice> {
    match decode_watch_notice(bytes, None, false)? {
        WatchNotice::Short(request, _) => Ok(Notice::Request(request)),
        WatchNotice::End {
            request_id, reason, ..
        } => Ok(Notice::Ended { request_id, reason }),
        WatchNotice::Full(_) | WatchNotice::Result(_) | WatchNotice::Replayed => {
            Err(MalformedNotice)
        }
    }
}

pub(crate) enum WatchNotice {
    Short(PresenceRequest, Option<String>),
    Full(FullNotice),
    Result(AnswerResult),
    Replayed,
    End {
        request_id: String,
        request_ref: Option<String>,
        reason: EndReason,
        full_end_shape: bool,
    },
}

pub(crate) struct AnswerResult {
    pub request_id: String,
    pub digest: [u8; 32],
    pub counted: bool,
    pub causes: Vec<String>,
}

// Only verified facts leave the decoder; neither the encoded body nor an SDK
// error carrying untrusted input is retained.
pub(crate) struct FullNotice {
    pub facts: ReviewFacts,
    pub pairing: PairingFacts,
    pub request_ref: Option<String>,
}

fn text<'a>(fields: &'a Map<String, Value>, key: &str) -> Result<&'a str, MalformedNotice> {
    fields
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or(MalformedNotice)
}

pub(crate) fn decode_watch_notice(
    bytes: &[u8],
    review_peer: Option<&str>,
    results: bool,
) -> Result<WatchNotice, MalformedNotice> {
    let UniqueJson(mut value) = serde_json::from_slice(bytes).map_err(|_| MalformedNotice)?;
    let outer = value.as_object_mut().ok_or(MalformedNotice)?;
    // A reply envelope has no siblings. In an end notice, `result` is
    // instead part of the body and must never be treated as an ordinary end.
    if outer.len() == 1
        && let Some(result) = outer.remove("result")
    {
        value = result;
    }
    let fields = value.as_object().ok_or(MalformedNotice)?;
    if let Some(replayed) = fields.get("replayed") {
        return if fields.len() == 1 && replayed.as_bool() == Some(true) {
            Ok(WatchNotice::Replayed)
        } else {
            Err(MalformedNotice)
        };
    }
    if let Some(result) = fields.get("result") {
        if text(fields, "ended")? != "answered"
            || !fields.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "ended" | "request_id" | "request_ref" | "result"
                )
            })
        {
            return Err(MalformedNotice);
        }
        let result = result.as_object().ok_or(MalformedNotice)?;
        let mut digest = [0; 32];
        hex::decode_to_slice(text(result, "answer_sha256")?, &mut digest)
            .map_err(|_| MalformedNotice)?;
        let causes = result.get("causes").map_or_else(
            || Ok(Vec::new()),
            |causes| {
                causes
                    .as_array()
                    .ok_or(MalformedNotice)?
                    .iter()
                    .map(|cause| {
                        text(cause.as_object().ok_or(MalformedNotice)?, "code").map(str::to_owned)
                    })
                    .collect()
            },
        )?;
        return Ok(WatchNotice::Result(AnswerResult {
            request_id: text(fields, "request_id")?.into(),
            digest,
            counted: result
                .get("counted")
                .and_then(Value::as_bool)
                .ok_or(MalformedNotice)?,
            causes,
        }));
    }
    let request_ref = fields
        .contains_key("request_ref")
        .then(|| text(fields, "request_ref").map(str::to_owned))
        .transpose()?;
    let remaining = fields.get("remaining_ms");
    // A results watch includes a remaining time on short requests as well as
    // reviews. A review's own fields still require the full review decoder.
    let full = ["review", "review_digest", "scope", "opened_by"]
        .iter()
        .any(|key| fields.contains_key(*key))
        || (!results && remaining.is_some());
    if fields.contains_key("ended") {
        if full
            || remaining.is_some()
            || fields.contains_key("summary")
            || fields.contains_key("summary_sha256")
        {
            return Err(MalformedNotice);
        }
        let reason = match text(fields, "ended")? {
            "answered" => EndReason::Answered,
            "expired" => EndReason::Expired,
            "withdrawn" => EndReason::Withdrawn,
            other => EndReason::Unknown(other.into()),
        };
        return Ok(WatchNotice::End {
            request_id: text(fields, "request_id")?.into(),
            request_ref,
            reason,
            full_end_shape: fields
                .keys()
                .all(|field| matches!(field.as_str(), "ended" | "request_id" | "request_ref")),
        });
    }
    if !full {
        if remaining.is_some_and(|remaining| remaining.as_u64().is_none()) {
            return Err(MalformedNotice);
        }
        return serde_json::from_value(value)
            .map(|request| WatchNotice::Short(request, request_ref))
            .map_err(|_| MalformedNotice);
    }
    decode_full_notice(fields, request_ref, review_peer.ok_or(MalformedNotice)?)
}

fn unique_result_or_bare(bytes: &[u8]) -> Option<Value> {
    let UniqueJson(mut value) = serde_json::from_slice(bytes).ok()?;
    let outer = value.as_object_mut()?;
    if let Some(result) = outer.remove("result") {
        if !outer.is_empty() {
            return None;
        }
        value = result;
    }
    (!value.as_object()?.contains_key("result")).then_some(value)
}

fn decode_full_notice(
    fields: &Map<String, Value>,
    request_ref: Option<String>,
    peer: &str,
) -> Result<WatchNotice, MalformedNotice> {
    let scope = match (
        text(fields, "scope")?,
        fields.get("any_device"),
        &request_ref,
    ) {
        ("any", Some(Value::Bool(true)), Some(_)) => ReviewScope::Shared,
        ("device", None, None) => ReviewScope::DeviceOnly,
        _ => return Err(MalformedNotice),
    };
    if fields.keys().any(|field| {
        !matches!(
            field.as_str(),
            "scope"
                | "any_device"
                | "request_ref"
                | "review"
                | "review_digest"
                | "request_id"
                | "expires_at_ms"
                | "summary"
                | "asked_by"
                | "opened_by"
                | "computer_name"
                | "remaining_ms"
                | "computer"
                | "device_fingerprint"
                | "pairing_id"
        )
    }) {
        return Err(MalformedNotice);
    }
    let facts = ReviewFacts::verify_paired(
        peer,
        PairedReview {
            encoded: text(fields, "review")?,
            review_digest: text(fields, "review_digest")?,
            request_id: text(fields, "request_id")?,
            expires_at_ms: fields
                .get("expires_at_ms")
                .and_then(Value::as_u64)
                .ok_or(MalformedNotice)?,
            summary: text(fields, "summary")?,
            asked_by: text(fields, "asked_by")?,
            opened_by: text(fields, "opened_by")?,
            computer_name: text(fields, "computer_name")?,
            scope,
            remaining_ms: fields
                .get("remaining_ms")
                .and_then(Value::as_u64)
                .ok_or(MalformedNotice)?,
        },
    )
    .map_err(|_| MalformedNotice)?;
    Ok(WatchNotice::Full(FullNotice {
        facts,
        pairing: PairingFacts {
            computer: text(fields, "computer")?.into(),
            device_fingerprint: text(fields, "device_fingerprint")?.into(),
            pairing_id: text(fields, "pairing_id")?.into(),
        },
        request_ref,
    }))
}

/// Reject duplicates before turning a notice into a map, including inside the
/// result wrapper and under any unrecognized member.
struct UniqueJson(Value);

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(JsonVisitor).map(Self)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON without duplicate keys")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut source: M) -> Result<Value, M::Error> {
        let mut fields = Map::new();
        while let Some((key, UniqueJson(value))) = source.next_entry::<String, UniqueJson>()? {
            if fields.insert(key, value).is_some() {
                return Err(M::Error::custom("duplicate presence field"));
            }
        }
        Ok(Value::Object(fields))
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut source: S) -> Result<Value, S::Error> {
        let mut items = Vec::new();
        while let Some(UniqueJson(value)) = source.next_element()? {
            items.push(value);
        }
        Ok(Value::Array(items))
    }

    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }
    fn visit_i64<E: Error>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }
    fn visit_u64<E: Error>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }
    fn visit_f64<E: Error>(self, value: f64) -> Result<Value, E> {
        Ok(value.into())
    }
    fn visit_str<E: Error>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }
    fn visit_string<E: Error>(self, value: String) -> Result<Value, E> {
        Ok(value.into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadStatement {
    Canonical,
    Members,
    Signature,
    Value,
    Unknown(String),
    Unspecified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerRefusal {
    UnknownRequest,
    Expired,
    BadStatement(BadStatement),
    Unknown(String),
}

impl AnswerRefusal {
    pub fn from_code(code: &str, detail: Option<&Value>) -> Self {
        match code {
            "fed_presence_unknown" | "fed_presence_already_answered" => Self::UnknownRequest,
            "fed_presence_expired" => Self::Expired,
            "fed_presence_bad_statement" => {
                Self::BadStatement(match detail.and_then(|detail| detail["reason"].as_str()) {
                    Some("canonical") => BadStatement::Canonical,
                    Some("members") => BadStatement::Members,
                    Some("signature") => BadStatement::Signature,
                    Some("value") => BadStatement::Value,
                    Some(other) => BadStatement::Unknown(other.into()),
                    None => BadStatement::Unspecified,
                })
            }
            other => Self::Unknown(other.into()),
        }
    }
}

/// Only an empty object acknowledges a successful answer, as recorded for the
/// signed approvals and unsigned decline in `desktop-approver-v2.6`.
pub fn decode_answer(bytes: &[u8]) -> Result<(), ReplyError<AnswerRefusal>> {
    let value = reply(bytes, |code, detail| {
        Ok(AnswerRefusal::from_code(code, detail))
    })?;
    match value {
        Value::Object(fields) if fields.is_empty() => Ok(()),
        _ => Err(ReplyError::Malformed),
    }
}

/// No unrecognized code, message or detail leaves the full-review decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewAnswerRefusal {
    BadCanonicalStatement,
    BadStatementMembers,
    BadSignature,
    BadStatementValue,
    Unrecognized,
}

pub(crate) enum ReviewAnswerReply {
    Acknowledged,
    NotSent,
    NoLongerOpen,
    Expired,
    OutcomeUnknown,
    Refused(ReviewAnswerRefusal),
}

impl ReviewAnswerReply {
    pub(crate) fn decode(reply: Result<Vec<u8>, CallError>) -> Self {
        match reply {
            Ok(bytes) => {
                let Some(Value::Object(fields)) = unique_result_or_bare(&bytes) else {
                    return Self::OutcomeUnknown;
                };
                if fields.is_empty() {
                    return Self::Acknowledged;
                }
                let refusal = if let Some(error) = fields.get("error") {
                    if fields.len() != 1 {
                        return Self::OutcomeUnknown;
                    }
                    error.as_object()
                } else {
                    Some(&fields)
                };
                let Some((code, detail)) = refusal.and_then(|refusal| {
                    if refusal
                        .keys()
                        .any(|key| !matches!(key.as_str(), "code" | "message" | "detail"))
                        || refusal
                            .get("message")
                            .is_some_and(|message| !message.is_string())
                    {
                        return None;
                    }
                    Some((text(refusal, "code").ok()?, refusal.get("detail")))
                }) else {
                    return Self::OutcomeUnknown;
                };
                Self::refusal(code, detail)
            }
            Err(CallError::Module(body)) => Self::refusal(&body.code, body.detail.as_ref()),
            Err(error @ CallError::NotSent(_)) if !maybe_sent(&error) => Self::NotSent,
            Err(_) => Self::OutcomeUnknown,
        }
    }

    fn refusal(code: &str, detail: Option<&Value>) -> Self {
        match code {
            "fed_presence_unknown" | "fed_presence_already_answered" => Self::NoLongerOpen,
            "fed_presence_expired" => Self::Expired,
            "fed_outcome_unknown" => Self::OutcomeUnknown,
            "fed_presence_bad_statement" => {
                Self::Refused(match detail.and_then(|detail| detail["reason"].as_str()) {
                    Some("canonical") => ReviewAnswerRefusal::BadCanonicalStatement,
                    Some("members") => ReviewAnswerRefusal::BadStatementMembers,
                    Some("signature") => ReviewAnswerRefusal::BadSignature,
                    Some("value") => ReviewAnswerRefusal::BadStatementValue,
                    _ => ReviewAnswerRefusal::Unrecognized,
                })
            }
            code if code.trim().is_empty() => Self::OutcomeUnknown,
            _ => Self::Refused(ReviewAnswerRefusal::Unrecognized),
        }
    }
}
