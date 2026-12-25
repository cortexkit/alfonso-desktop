//! Starts a registry check on this computer and reads the offers and coverage
//! that its installed inventory reports. A check receipt is not an inventory.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::kinds::{ApprovalHere, Installed, installed_row, supplied};
use super::{Op, Request, automatic, decode};
use crate::wire::{catalog_title, log_link_detail, not_offered};

pub fn check_updates() -> Request {
    Request::new(Op::CatalogCheckUpdates, json!({}))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CheckReply {
    Started,
    Running {
        started_at_ms: u64,
    },
    Recent {
        checked_at_ms: u64,
    },
    #[serde(skip_deserializing)]
    NotOffered,
    #[serde(skip_deserializing)]
    Denied,
    #[serde(skip_deserializing)]
    Failed,
    #[serde(skip_deserializing)]
    Malformed,
}

pub fn answer(result: Result<Vec<u8>, CallError>) -> CheckReply {
    let op = Op::CatalogCheckUpdates.name();
    match result {
        Ok(bytes) => decode(&bytes).unwrap_or_else(|error| {
            log_link_detail(op, format!("unreadable reply: {error}"));
            CheckReply::Malformed
        }),
        Err(error) => {
            log_link_detail(op, error.to_string());
            let refusal = match &error {
                CallError::Module(refusal) => Some(refusal),
                _ => error.route_open_refusal(),
            };
            match refusal.map(|body| body.code.as_str()) {
                Some(code) if not_offered(code) => CheckReply::NotOffered,
                Some(code) if denied(code) => CheckReply::Denied,
                _ => CheckReply::Failed,
            }
        }
    }
}

fn denied(code: &str) -> bool {
    matches!(
        code,
        "forbidden" | "not_admitted" | "permission_denied" | "unauthorized" | "op_not_allowed"
    ) || code.ends_with("_required")
        || code.ends_with("_not_admitted")
        || code.ends_with("_forbidden")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NotReported,
    Invalid,
    Reported { checked_at_ms: u64, complete: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub automatic: Option<automatic::Setting>,
    pub status: Status,
    pub failed: Vec<Failure>,
    pub rows: Vec<RawRow>,
}

/// A report can name the registry that failed or the scope without a registry.
/// Keep readable fields even when the entry itself is incomplete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub scope: Option<String>,
    pub registry: Option<String>,
    pub reason: Option<String>,
}

/// A rejected row can still identify a conflicting package or version. Keep
/// its readable facts in order, even when the ordinary inventory omits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawRow {
    pub updated_automatically: Option<automatic::Change>,
    pub eligibility: Option<automatic::Eligibility>,
    pub name: Option<String>,
    pub kind: Option<String>,
    pub version: Option<String>,
    pub pinned: Option<bool>,
    pub selected: Option<bool>,
    pub title: Option<String>,
    pub approval_here: Option<ApprovalHere>,
    pub installed: Option<Installed>,
    pub offer: Option<Offer>,
    pub offer_invalid: bool,
}

/// The service's offer for the enclosing installed row. Its approval marker
/// concerns the offered version only, not the installed version.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Offer {
    pub version: String,
    #[serde(default, deserialize_with = "supplied")]
    pub approval_here: Option<ApprovalHere>,
}

#[derive(Deserialize)]
struct Inventory {
    packages: Vec<Value>,
    // Older services and a registry that is catching up omit the switch.
    // Decode it separately: malformed metadata must not hide installed rows.
    auto_updates: Option<Switch>,
    #[serde(default, deserialize_with = "supplied")]
    updates: Option<Value>,
}

// Let serde read the typed fields directly, so a duplicate fleet or position
// cannot become the last value silently as it would in a JSON object map.
#[derive(Deserialize)]
#[serde(untagged)]
enum Switch {
    Reported(automatic::Setting),
    Invalid(serde::de::IgnoredAny),
}

/// Decodes the same reply as `kinds::installed_reply`, retaining each raw row's
/// identity and offer alongside the normal row result. An unreadable reply
/// fails the read, whereas a bad `updates` member leaves the inventory intact.
pub fn installed_reply(bytes: &[u8]) -> serde_json::Result<Snapshot> {
    let Inventory {
        packages,
        updates,
        auto_updates,
    } = decode(bytes)?;
    let automatic = match auto_updates {
        Some(Switch::Reported(setting)) => Some(setting),
        Some(Switch::Invalid(_)) | None => None,
    };
    let rows: Vec<_> = packages.into_iter().map(raw_row).collect();
    let failed = updates
        .as_ref()
        .and_then(|updates| updates.get("failed"))
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |entries| {
            entries
                .iter()
                .map(|entry| Failure {
                    scope: text(entry, "scope").map(str::to_owned),
                    registry: text(entry, "registry").map(str::to_owned),
                    reason: text(entry, "reason").map(str::to_owned),
                })
                .collect()
        });
    let status = match updates.as_ref() {
        None => Status::NotReported,
        Some(updates) => report_status(updates, !failed.is_empty(), &rows),
    };
    Ok(Snapshot {
        automatic,
        status,
        failed,
        rows,
    })
}

fn report_status(updates: &Value, has_failures: bool, rows: &[RawRow]) -> Status {
    let Some(checked_at_ms) = updates.get("checked_at_ms").and_then(Value::as_u64) else {
        return Status::Invalid;
    };
    let Some(complete) = boolean(updates, "complete") else {
        return Status::Invalid;
    };
    if updates
        .get("failed")
        .is_some_and(|failed| !failed.is_array())
    {
        return Status::Invalid;
    }
    // No failure entry, even one whose scope or registry is ambiguous, can
    // coexist with complete coverage.
    Status::Reported {
        checked_at_ms,
        complete: complete && !has_failures && !rows.iter().any(|row| row.offer_invalid),
    }
}

fn raw_row(row: Value) -> RawRow {
    let version = text(&row, "version");
    let update = row.get("update");
    let offer = update
        .and_then(|update| Offer::deserialize(update).ok())
        .filter(|offer| {
            !offer.version.trim().is_empty() && Some(offer.version.as_str()) != version
        });
    RawRow {
        updated_automatically: version.and_then(|v| automatic::installed_change(&row, v)),
        eligibility: update
            .filter(|_| offer.is_some())
            .map(automatic::eligibility),
        name: text(&row, "name").map(str::to_owned),
        kind: text(&row, "kind").map(str::to_owned),
        version: version.map(str::to_owned),
        pinned: boolean(&row, "pinned"),
        selected: boolean(&row, "selected"),
        title: text(&row, "title")
            .filter(|title| catalog_title::valid(title))
            .map(str::to_owned),
        approval_here: row
            .get("approval_here")
            .and_then(|approval| ApprovalHere::deserialize(approval).ok()),
        offer_invalid: update.is_some() && offer.is_none(),
        offer,
        installed: installed_row(row),
    }
}

fn text<'a>(object: &'a Value, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn boolean(object: &Value, key: &str) -> Option<bool> {
    object.get(key).and_then(Value::as_bool)
}

#[cfg(test)]
mod tests;
