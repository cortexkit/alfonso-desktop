//! A remote vault reports applying a permission whose signer is unknown
//! here. Its name must never be used to find a key or a grant in this vault.

use serde::Deserialize;
use serde_json::Value;

use super::{Failure, FleetGrant, GrantState, Op, Request, check_refusal, request, there};
use crate::wire::setting_status::lower_hex;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Report {
    pub computer: String,
    pub name: String,
    pub grant: FleetGrant,
    pub can_revoke: bool,
    /// The vault's time of acceptance, when it kept one with the report.
    #[serde(skip)]
    pub removing_since_ms: Option<i64>,
}

impl Report {
    /// There is deliberately no grant-ID-only form for a report. A key
    /// with the same name here can have an unrelated permission.
    pub fn reference(&self) -> String {
        format!(
            "{}:{}:{}",
            self.computer,
            self.grant.grant_id,
            self.grant.record_digest.as_deref().unwrap_or_default()
        )
    }

    pub fn revoke_request(&self) -> Option<Request> {
        if !self.valid() || !self.can_revoke {
            return None;
        }
        Some(request(
            Op::VaultOperator,
            &serde_json::json!({
                "op":"admin.secret_revoke_grant",
                "shown": {
                    "computer": self.computer,
                    "grant_id": self.grant.grant_id,
                    "record_digest": self.grant.record_digest.as_deref()?,
                },
                "v":2,
            }),
        ))
    }

    // The computer ID, permission ID and record digest together identify
    // the report. Different computers can use the same permission ID.
    fn valid(&self) -> bool {
        there::is_member(&self.computer)
            && !self.name.trim().is_empty()
            && self.grant.state == GrantState::Live
            && lower_hex(&self.grant.grant_id, 32)
            && self
                .grant
                .record_digest
                .as_deref()
                .is_some_and(|s| lower_hex(s, 64))
            && !(self.grant.removing && self.can_revoke)
    }
}

/// Even a successful request says nothing about delivery to an offline computer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReportRemoval {
    Started,
    NotFound,
    Unavailable,
}

/// Only the vault's check of the reported permission can establish that it
/// queued nothing. A transport error with the same code cannot. Extra evidence
/// of work starting must never be lost by reducing a refusal to its code.
pub fn decode_report_revoke(body: &[u8]) -> Result<ReportRemoval, Failure> {
    let reply: Value = serde_json::from_slice(body).map_err(|_| Failure::Unreadable)?;
    let only = |v: &Value| v.as_object().is_some_and(|fields| fields.len() == 1);
    let value = match reply.get("result") {
        Some(value) if only(&reply) => value,
        Some(_) => return Err(Failure::Unreadable),
        None => &reply,
    };
    if only(value) {
        match value["outcome"].as_str() {
            Some("revoked") => return Ok(ReportRemoval::Started),
            Some("not_found") => return Ok(ReportRemoval::NotFound),
            _ => {}
        }
        let error = &value["error"];
        if error["class"] == "transient"
            && error["code"] == "callosum_unavailable"
            && error.as_object().is_some_and(|fields| {
                fields
                    .keys()
                    .all(|key| matches!(key.as_str(), "code" | "class" | "message"))
            })
        {
            return Ok(ReportRemoval::Unavailable);
        }
    }
    check_refusal(value)?;
    Err(Failure::Unreadable)
}

pub(super) fn decode(value: Option<Value>) -> Vec<Report> {
    let rows = match value {
        None => return vec![],
        Some(Value::Array(rows)) => rows,
        Some(_) => {
            crate::log_line!("secrets: shown_grants is not a list");
            return vec![];
        }
    };
    let mut seen = std::collections::HashSet::new();
    let mut ambiguous = std::collections::HashSet::new();
    let mut reports: Vec<_> = rows
        .into_iter()
        .filter_map(|row| {
            let removing_since_ms = row["grant"]["removing_since_ms"].as_i64();
            match serde_json::from_value::<Report>(row) {
                Ok(mut report) if report.valid() => {
                    // Keep the waiting row even if its optional timestamp is unreadable.
                    report.removing_since_ms = removing_since_ms.filter(|_| report.grant.removing);
                    let id = report.reference();
                    if !seen.insert(id.clone()) {
                        ambiguous.insert(id);
                    }
                    Some(report)
                }
                _ => {
                    crate::log_line!("secrets: skipped an unreadable permission report");
                    None
                }
            }
        })
        .collect();
    if !ambiguous.is_empty() {
        crate::log_line!("secrets: skipped conflicting permission reports");
        reports.retain(|report| !ambiguous.contains(&report.reference()));
    }
    reports
}
