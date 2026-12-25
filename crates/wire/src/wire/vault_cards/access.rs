//! Decodes the exact statement the vault minted for an enrollment or grant.

use serde_json::{Value, json};

use super::{ApprovalReply, ApprovalRequest, Read, UNREADABLE, VaultCard};
use super::{hex_text, integer, keys, member, require, statement_json, text};
use crate::code_text::is_invisible;
use crate::wire::Op;

#[cfg(test)]
mod tests;

pub(crate) const FEATURE: &str = "vault-access-approval";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    pub statement_b64url: String,
    pub request_id: String,
    pub kind: AccessKind,
    pub computer: Option<String>,
    pub expires_at_ms: i64,
    pub grants: Vec<AccessGrant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessKind {
    Enroll {
        final_name: String,
        proposed_name: String,
        display_name: Option<String>,
    },
    Grant(AccessPrincipal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessPrincipal {
    Module(String),
    Plugin(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessGrant {
    pub kind: GrantKind,
    pub selector: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantKind {
    ReadExact,
    ListExact,
    ReadCategory,
    ListCategory,
}

fn name(value: &str) -> bool {
    (2..=32).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_lowercase())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn principal(value: &Value) -> Read<AccessPrincipal> {
    let value = value.as_str().ok_or(UNREADABLE)?;
    match value.split_once(':') {
        Some(("reserved", id)) if !id.is_empty() && !id.contains('|') => {
            Ok(AccessPrincipal::Module(id.into()))
        }
        Some(("enrolled", id)) if name(id) => Ok(AccessPrincipal::Plugin(id.into())),
        _ => Err(UNREADABLE.into()),
    }
}

fn valid_display_name(value: &str) -> bool {
    value.trim() == value
        && (1..=40).contains(&value.chars().count())
        && !value.chars().any(is_invisible)
}

fn grant(value: &Value, principal: &AccessPrincipal) -> Read<AccessGrant> {
    keys(value, &["operation", "selector", "selector_kind"], &[])?;
    let selector = text(&value["selector"])?;
    let kind = match (value["selector_kind"].as_str(), value["operation"].as_str()) {
        (Some("exact"), Some("read")) if exact(&selector, principal, true) => GrantKind::ReadExact,
        (Some("exact"), Some("list")) if exact(&selector, principal, false) => GrantKind::ListExact,
        (Some("category"), Some("read")) if name(&selector) => GrantKind::ReadCategory,
        (Some("category"), Some("list")) if name(&selector) => GrantKind::ListCategory,
        _ => return Err(UNREADABLE.into()),
    };
    Ok(AccessGrant { kind, selector })
}

// Some exact selectors name vault-internal credentials, not secrets the
// requester can be given. Cingulate checks the same namespaces before filing
// the approval card.
fn exact(selector: &str, principal: &AccessPrincipal, read: bool) -> bool {
    let module = match principal {
        AccessPrincipal::Module(id) => id.as_str(),
        AccessPrincipal::Plugin(_) => "",
    };
    if selector.is_empty()
        || selector.starts_with("opaque:github-app-webhook:")
        || (selector.starts_with("kem:secret-deposit:") && !selector.contains('|'))
    {
        return false;
    }
    if [
        "signing:bus-leaf:",
        "signing:bus-hub-operator:",
        "signing:bus-hub-account:",
        "signing:bus-hub-tls:",
        "signing:bus-federation-account:",
    ]
    .iter()
    .any(|prefix| selector.starts_with(prefix))
    {
        return read && module == "ckbus";
    }
    if selector.starts_with("signing:fleet-record:") {
        return read && matches!(module, "callosum" | "entorhinal");
    }
    if [
        "kem:vault-transfer:",
        "kem:fleet-epoch-wrap:",
        "kem:bus-seal:",
    ]
    .iter()
    .any(|prefix| selector.starts_with(prefix))
    {
        return read && module == "callosum";
    }
    true
}

fn statement(encoded: String) -> Read<Access> {
    let value = statement_json(&encoded)?;
    let mut required = vec![
        "v",
        "kind",
        "request_id",
        "principal",
        "issued_at_ms",
        "expires_at_ms",
        "op_sha256",
        "grants",
    ];
    let enroll = match value["kind"].as_str() {
        Some("enroll") => true,
        Some("grant") => false,
        _ => return Err(UNREADABLE.into()),
    };
    let mut optional = vec!["computer"];
    if enroll {
        required.extend(["final_name", "proposed_name"]);
        optional.push("display_name");
    }
    keys(&value, &required, &optional)?;
    require(value["v"] == "ck-vault-access-statement/v1")?;
    let issued = integer(&value["issued_at_ms"])?;
    let expires_at_ms = integer(&value["expires_at_ms"])?;
    require(issued.checked_add(3_600_000) == Some(expires_at_ms))?;
    hex_text(&value["op_sha256"], 64)?;
    let rows = value["grants"].as_array().ok_or(UNREADABLE)?;
    require(if enroll {
        rows.len() <= 4
    } else {
        rows.len() == 1
    })?;
    let principal = principal(&value["principal"])?;
    let mut grants = Vec::with_capacity(rows.len());
    for row in rows {
        let next = grant(row, &principal)?;
        require(!grants.contains(&next))?;
        grants.push(next);
    }
    let kind = if enroll {
        let final_name = text(&value["final_name"])?;
        let proposed_name = text(&value["proposed_name"])?;
        require(principal == AccessPrincipal::Plugin(final_name.clone()) && name(&proposed_name))?;
        let display_name = value.get("display_name").map(text).transpose()?;
        require(display_name.as_deref().is_none_or(valid_display_name))?;
        AccessKind::Enroll {
            final_name,
            proposed_name,
            display_name,
        }
    } else {
        AccessKind::Grant(principal)
    };
    Ok(Access {
        statement_b64url: encoded,
        request_id: hex_text(&value["request_id"], 64)?,
        kind,
        computer: value.get("computer").map(member).transpose()?,
        expires_at_ms,
        grants,
    })
}

pub(super) fn card(card: &Value) -> Read<VaultCard> {
    let payload = &card["vaultAccess"];
    keys(payload, &["statement_b64url"], &[])?;
    let access = statement(text(&payload["statement_b64url"])?)?;
    require(integer(&card["expiresAtMs"])? == access.expires_at_ms)?;
    Ok(VaultCard::Access(Box::new(access)))
}

pub(in crate::wire) fn access_approve_request(access: &Access, envelope: &str) -> ApprovalRequest {
    ApprovalRequest {
        op: Op::VaultAccessApprove,
        params: json!({"envelope_b64url": envelope}),
        ids: vec![access.request_id.clone()],
        access_kind: Some(access.kind.clone()),
    }
}

pub(super) fn approved(value: &Value, ids: &[String], kind: &AccessKind) -> Read<ApprovalReply> {
    keys(value, &["request_id", "result", "state"], &[])?;
    require(value["state"] == "approved" && ids == [text(&value["request_id"])?])?;
    let result = &value["result"];
    match kind {
        AccessKind::Enroll {
            final_name,
            display_name,
            ..
        } => {
            keys(result, &["enrollment_id", "name"], &["display_name"])?;
            hex_text(&result["enrollment_id"], 64)?;
            require(
                result["name"] == *final_name
                    && result.get("display_name").map(text).transpose()? == *display_name,
            )?;
        }
        AccessKind::Grant(_) if result["grant_created"] == true => {
            keys(result, &["grant_created"], &[])?;
        }
        AccessKind::Grant(_) => {
            keys(result, &["grant_created", "already_granted"], &[])?;
            require(result["grant_created"] == false && result["already_granted"] == true)?;
        }
    }
    Ok(ApprovalReply::Access)
}
