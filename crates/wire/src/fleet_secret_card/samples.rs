//! Approvals' served fleet cards for tests, and controls made from them.
//!
//! The served recordings are read unchanged from
//! `fixtures/secret-use-fleet-statements-v1.9` and the tagged sets around
//! it. A synthetic control is always made here, in
//! test code, by changing a served card or its statement and encoding the
//! statement again the way the vault does; nothing is ever written back into
//! a recorded folder.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value, json};

use crate::wire::consent::{self, Card};

/// The original SSH request has a null `agent_id`.
pub const V17: &str = "secret-use-fleet-statements-v1.7";

/// The SSH request in this set names Cedar (`agent-A`).
pub const V18: &str = "secret-use-fleet-statements-v1.8";

/// A separate member fingerprint and machine id, including an unmatched issuer.
pub const V19: &str = "secret-use-fleet-statements-v1.9";

/// The Approvals 0.87.0 recordings of an hour from the yes.
pub const HOUR: &str = "secret-hour-v1-pretag";

pub const DAY: &str = "secret-card-day-v1-pretag";

/// A pending Approvals record around the vault's recorded filing. The fixture
/// records the filing, not Approvals' own wrapper or assigned card id.
pub fn day_record(case: &Value) -> Value {
    let filing = &case["filing"];
    let statement = &case["statement"];
    let mut record = with_statement(&record("v4-get.json"), statement);
    record["elicitationId"] = statement["request_id"].clone();
    record["dedupKey"] = filing["params"]["dedup_key"].clone();
    record["kind"] = filing["params"]["kind"].clone();
    record["requesterLabel"] = filing["caller"].clone();
    record["createdAtMs"] = filing["at_ms"].clone();
    record["subject"]["headAgentId"] = statement["agent_id"].clone();
    record["secretUse"]["items"] = filing["params"]["secret_use"]["items"].clone();
    assert_eq!(self::statement(&record), *statement);
    record
}

/// A recording of `set`, by its file name.
pub fn recording(set: &str, name: &str) -> Value {
    let path = format!("{}/../../fixtures/{set}/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|why| panic!("{path}: {why}"));
    serde_json::from_str(&text).unwrap()
}

/// The operator record a `consent.get` recording of `set` served, or the
/// first record of a `consent.list_pending` one.
pub fn record_of(set: &str, name: &str) -> Value {
    let frame = recording(set, name);
    let reply = frame["reply"].get("result").unwrap_or(&frame["reply"]);
    match reply.get("records") {
        Some(records) => records[0].clone(),
        None => reply.clone(),
    }
}

/// A current operator record, by its recording's file name.
pub fn record(name: &str) -> Value {
    record_of(V19, name)
}

/// Exercise an earlier statement under today's issuer metadata. Old raw
/// records lack the member and must never be accepted as current cards.
pub fn historical(mut old: Value) -> Value {
    let issuer = statement(&old)["member_id"].clone();
    let computer = &mut old["secretUse"]["computer"];
    assert!(computer.get("member_id").is_none());
    computer["member_id"] = issuer;
    old
}

/// The card a record reads as. A permission card is only ever checked from the
/// bytes it came in.
pub fn card(record: &Value) -> Card {
    let read = match record.get("grant") {
        Some(_) => consent::card_from_bytes(&serde_json::to_vec(record).unwrap()),
        None => consent::card(record),
    };
    read.unwrap_or_else(|why| panic!("{why}: {record}"))
}

/// The statement of a record's first item, decoded.
pub fn statement(record: &Value) -> Value {
    decode(
        record["secretUse"]["items"][0]["statement_b64url"]
            .as_str()
            .unwrap(),
    )
}

pub fn decode(encoded: &str) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()
}

/// `statement` encoded as the vault encodes one: its members in order at
/// every depth, no spaces, unpadded base64url.
pub fn encode(statement: &Value) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(&canonical(statement)).unwrap())
}

fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut pairs: Vec<_> = map.iter().collect();
            pairs.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
            Value::Object(
                pairs
                    .into_iter()
                    .map(|(key, value)| (key.clone(), canonical(value)))
                    .collect::<Map<_, _>>(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// `record` carrying `statement` as its one item, with the card around it
/// kept consistent the way the vault and Approvals file one: the item's
/// request id, the card's deadline, the subject's agent and the computer
/// the statement names. Members the statement lacks or can't supply leave
/// the card as it was.
pub fn with_statement(record: &Value, statement: &Value) -> Value {
    let mut record = record.clone();
    record["secretUse"]["items"] = json!([{
        "request_id": statement["request_id"],
        "statement_b64url": encode(statement),
    }]);
    if let Some(expiry) = statement.get("request_expires_at_ms") {
        record["expiresAtMs"] = expiry.clone();
    }
    match statement.get("agent_id") {
        Some(Value::String(agent)) => record["subject"]["agentId"] = json!(agent),
        Some(Value::Null) => {
            if let Some(subject) = record["subject"].as_object_mut() {
                subject.remove("agentId");
            }
        }
        _ => {}
    }
    if let Some(fingerprint) = statement["member_id"]
        .as_str()
        .and_then(|member| member.strip_prefix("fed-computer:"))
        .filter(|value| value.is_ascii() && value.len() == 32)
        && record["secretUse"].get("computer").is_some()
    {
        record["secretUse"]["computer"]["member_id"] = statement["member_id"].clone();
        record["secretUse"]["computer"]["short_id"] = json!(&fingerprint[..8]);
    }
    record
}

/// `record` with its statement changed by `change`, the card kept
/// consistent around it ([`with_statement`]).
pub fn changed(record: &Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut statement = statement(record);
    change(&mut statement);
    with_statement(record, &statement)
}
