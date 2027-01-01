//! This computer's `admin.secret_edit` on the desktop operator route.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::{Op, result_or_bare, sync::Item};
use super::put::{Fields, encode_material, sensitive_request};
use super::{Entry, HostRule, KeyUnusable, PutRequest};

pub const FEATURE: &str = "secret-edit/v1";
pub const OP: &str = "admin.secret_edit";

/// Edit information the older vaults do not list.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
pub struct Details {
    pub revision: Option<u64>,
    pub awaits: Option<Computer>,
    #[serde(default)]
    pub behind: Vec<Computer>,
    pub edit_keeps: Option<Keeps>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Computer {
    pub computer: String,
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub struct Keeps {
    pub permissions: u64,
    pub automations: u64,
    #[serde(default)]
    pub at_least: bool,
}

/// The destinations the permission was reviewed for. Unconfirmed rules
/// cannot prove coverage, so only the confirmed lists are read here.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Coverage {
    pub rules: Option<Vec<HostRule>>,
    pub origins: Option<Vec<String>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Websites {
    Key { rules: Vec<HostRule> },
    Login { origins: Vec<String> },
}

/// Exactly the saved versions the person reviewed, with no secret material.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Target {
    pub name: String,
    pub incarnation: String,
    pub revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Item>>,
}

impl Target {
    pub fn from_entry(entry: &Entry) -> Option<Self> {
        let revision = entry.edit.revision.filter(|revision| *revision > 0)?;
        if !super::incarnation(&entry.incarnation) {
            return None;
        }
        let items = entry
            .sync
            .as_ref()
            .and_then(|sync| sync.set())
            .map(|mut items| {
                items.sort();
                items
            });
        Some(Self {
            name: entry.name.clone(),
            incarnation: entry.incarnation.clone(),
            revision,
            items,
        })
    }

    pub fn edit_websites(&self, edit_id: &str, scope: &Websites) -> PutRequest {
        self.request(edit_id, Change::Scope(scope))
    }

    pub fn replace_key(&self, edit_id: &str, value: &str) -> PutRequest {
        let material = encode_material(&Fields::key(value));
        self.request(edit_id, Change::Material(&material))
    }

    pub fn replace_password(&self, edit_id: &str, value: &str) -> PutRequest {
        // Empty login fields leave their saved values alone on an edit.
        let material = encode_material(&Fields::login("", value, ""));
        self.request(edit_id, Change::Material(&material))
    }

    fn request(&self, edit_id: &str, change: Change<'_>) -> PutRequest {
        #[derive(Serialize)]
        struct Envelope<'a> {
            method: &'static str,
            params: Params<'a>,
        }

        #[derive(Serialize)]
        struct Params<'a> {
            // The producer's field order lets a compact recording match the
            // bytes of the request, including the encoded material.
            edit_id: &'a str,
            incarnation: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            items: Option<&'a [Item]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            material_b64url: Option<&'a str>,
            name: &'a str,
            op: &'static str,
            revision: u64,
            #[serde(skip_serializing_if = "Option::is_none")]
            scope: Option<&'a Websites>,
            v: u8,
        }

        let op = Op::VaultOperator;
        let (scope, material_b64url) = match change {
            Change::Scope(scope) => (Some(scope), None),
            Change::Material(material) => (None, Some(material)),
        };
        sensitive_request(
            op,
            &Envelope {
                method: op.name(),
                params: Params {
                    edit_id,
                    incarnation: &self.incarnation,
                    items: self.items.as_deref(),
                    material_b64url,
                    name: &self.name,
                    op: OP,
                    revision: self.revision,
                    scope,
                    v: 1,
                },
            },
        )
    }
}

enum Change<'a> {
    Scope(&'a Websites),
    Material(&'a str),
}

/// 48 bits of Unix time in milliseconds and 80 random bits, in Crockford
/// base 32. The ID carries no information about the change or its value.
pub fn new_id(now_ms: i64) -> Option<String> {
    use ring::rand::{SecureRandom, SystemRandom};

    let ms = u64::try_from(now_ms).ok()?;
    let mut bytes = [0; 16];
    bytes[..6].copy_from_slice(ms.to_be_bytes().get(2..)?);
    SystemRandom::new().fill(&mut bytes[6..]).ok()?;
    let mut bits = u128::from_be_bytes(bytes);
    let mut id = [0; 26];
    for digit in id.iter_mut().rev() {
        *digit = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ"[(bits & 31) as usize];
        bits >>= 5;
    }
    String::from_utf8(id.to_vec()).ok()
}

#[derive(Debug, Eq, PartialEq)]
pub enum Reply {
    Edited,
    Changed(Option<Box<Entry>>),
    Waiting(Option<Computer>),
    Refused(Refusal),
    Unanswered,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    ApprovalDeclined,
    ApprovalUnavailable,
    ApprovalStale,
    StatementOutdated,
    Conflict,
    UpdateNeeded,
    QuestionTooLong,
    LastWebsite,
    KeyUnusable(Option<KeyUnusable>),
    Rejected,
    Unknown,
}

impl Reply {
    /// Decode both the operator's typed result and a module Error frame,
    /// without carrying error text or an unrecognised code from a value edit.
    pub fn decode(body: &[u8]) -> Self {
        let Ok(value) = result_or_bare(body) else {
            return Self::Unanswered;
        };
        if let Some(error) = value
            .get("error")
            .or_else(|| value.get("code").map(|_| &value))
        {
            return Self::refusal(error["code"].as_str().unwrap_or_default(), error);
        }
        let saved = matches!(value["status"].as_str(), Some("edited" | "already_edited"))
            && value["incarnation"]
                .as_str()
                .is_some_and(super::incarnation)
            && value["revision"]
                .as_u64()
                .is_some_and(|revision| revision > 0);
        if saved {
            Self::Edited
        } else {
            Self::Unanswered
        }
    }

    pub fn from_call(error: &subc_client_rs::CallError) -> Self {
        match error {
            subc_client_rs::CallError::Module(error) => {
                Self::refusal(&error.code, error.detail.as_ref().unwrap_or(&Value::Null))
            }
            _ => Self::Unanswered,
        }
    }

    fn refusal(code: &str, error: &Value) -> Self {
        use Refusal::*;

        let reply = match code {
            "row_changed" => Self::Changed(member(error, "row")),
            "sync_replacement_pending" => Self::Waiting(member(error, "computer")),
            "store_error" => Self::Unanswered,
            _ => Self::Refused(match code {
                "approval_declined" => ApprovalDeclined,
                "approval_unavailable" => ApprovalUnavailable,
                "approval_stale" => ApprovalStale,
                "statement_outdated" => StatementOutdated,
                "sync_conflict_unresolved" => Conflict,
                "sync_update_needed" => UpdateNeeded,
                "limit_exceeded" if error["reason"] == "question_too_long" => QuestionTooLong,
                "last_website" => LastWebsite,
                "secret_key_unusable" => KeyUnusable(super::key_unusable(code, error)),
                "deposit_conflict"
                | "invalid_params"
                | "limit_exceeded"
                | "not_found"
                | "op_version_unsupported"
                | "pairing_unavailable"
                | "phone_not_attested"
                | "phone_not_registered"
                | "secret_basic_auth_disabled"
                | "secret_home_elsewhere"
                | "secret_multi_host_disabled"
                | "secret_port_unsupported"
                | "secret_remote_setup_incomplete" => Rejected,
                _ => Unknown,
            }),
        };
        // Only protocol codes recognized above are safe to log. An arbitrary
        // string in the code field can itself contain private information.
        let label = if reply == Self::Refused(Unknown) {
            "unknown"
        } else {
            code
        };
        crate::log_line!("{OP}: {label}");
        reply
    }
}

fn member<T: serde::de::DeserializeOwned>(error: &Value, name: &str) -> Option<T> {
    serde_json::from_value(error.get(name)?.clone()).ok()
}

#[cfg(test)]
mod tests;
