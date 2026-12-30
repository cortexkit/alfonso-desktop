//! Names of keys and passwords that might need changing after a removal.
//! The replies contain inventory metadata, never the keys or passwords.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CatalogList, SubcConsumer};

use crate::wire::{Op, Request, provider_of, request, result_or_bare, served::serves};

use super::{omitted, send_once};

pub const CAPABILITY: &str = "secret-copies/v1";

pub fn offered(catalog: &CatalogList) -> bool {
    let ops = [Op::VaultSecretCopiesCheck, Op::VaultSecretCopies];
    provider_of(catalog, CAPABILITY).is_ok_and(|id| id == ops[0].module())
        && ops.into_iter().all(|op| serves(catalog, op))
}

pub fn check_request(fingerprint: &str) -> Request {
    request(
        Op::VaultSecretCopiesCheck,
        &json!({"fingerprint": fingerprint}),
    )
}

pub fn list_request(check_id: &str) -> Request {
    request(Op::VaultSecretCopies, &json!({"check_id": check_id}))
}

pub async fn check(
    consumer: &SubcConsumer,
    epoch: u64,
    fingerprint: &str,
) -> Result<Check, Failure> {
    let bytes = send_once(consumer, epoch, check_request(fingerprint))
        .await
        .map_err(failure)?;
    decode_check(&bytes)
}

pub async fn list(consumer: &SubcConsumer, epoch: u64, check_id: &str) -> Result<List, Failure> {
    let bytes = send_once(consumer, epoch, list_request(check_id))
        .await
        .map_err(failure)?;
    decode_list(&bytes)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Check {
    Taken {
        check_id: String,
        expires_at_ms: i64,
    },
    Unavailable(CheckReason),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CheckReason {
    NotPaired,
    NoList,
    Unknown,
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Credential,
    Secret,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Item {
    pub domain: Domain,
    pub name: String,
    pub kind: String,
    // The credentials inventory names entries by id, the secrets inventory by name.
    #[serde(default, deserialize_with = "omitted")]
    pub id: Option<String>,
    // Some secrets, such as a program's password, have no provider.
    #[serde(default, deserialize_with = "omitted")]
    pub provider: Option<String>,
    // A program password can name the computer where it was used.
    #[serde(default, deserialize_with = "omitted")]
    pub computer: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct List {
    pub items: Vec<Item>,
    pub more: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Unanswered,
    Unreadable,
    CheckUnknown,
}

fn failure(error: CallError) -> Failure {
    match error {
        CallError::Module(error) if error.code == "check_unknown" => Failure::CheckUnknown,
        _ => Failure::Unanswered,
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CheckId {
    Id(String),
    Null(()),
}

#[derive(Deserialize)]
struct Report {
    check_id: CheckId,
    // Only a successful check names when the inventory expires.
    #[serde(default, deserialize_with = "omitted")]
    expires_at_ms: Option<i64>,
    // Only an unavailable check has a reason.
    #[serde(default, deserialize_with = "omitted")]
    reason: Option<CheckReason>,
}

fn body(bytes: &[u8]) -> Result<Value, Failure> {
    let body = result_or_bare(bytes).map_err(|_| Failure::Unreadable)?;
    match body.get("error") {
        Some(error) if error.get("code").and_then(Value::as_str) == Some("check_unknown") => {
            Err(Failure::CheckUnknown)
        }
        Some(_) => Err(Failure::Unreadable),
        None => Ok(body),
    }
}

pub fn decode_check(bytes: &[u8]) -> Result<Check, Failure> {
    let report: Report = serde_json::from_value(body(bytes)?).map_err(|_| Failure::Unreadable)?;
    match (report.check_id, report.expires_at_ms, report.reason) {
        (CheckId::Id(check_id), Some(expires_at_ms), None) => Ok(Check::Taken {
            check_id,
            expires_at_ms,
        }),
        (CheckId::Null(()), None, Some(reason)) => Ok(Check::Unavailable(reason)),
        _ => Err(Failure::Unreadable),
    }
}

pub fn decode_list(bytes: &[u8]) -> Result<List, Failure> {
    serde_json::from_value(body(bytes)?).map_err(|_| Failure::Unreadable)
}
