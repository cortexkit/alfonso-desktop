//! Asking this computer's Credential Vault to give a part of CortexKit back a
//! permission that a person took away (`operator.request`).
//!
//! The vault gives nothing here. It files an approval card, which the person
//! answers as any other, and says under which id. Only the permissions in
//! [`OFFERED`] can be asked for, so nothing that a reply or a page says can
//! make the app ask for more.
//!
//! The vault files one request for one key. The key is made for a press and
//! kept ([`Keys`]) until an answer settles it, so the person's next press after
//! an answer that never came asks for the same request, never for a second one.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::vault_cards::{Access, AccessGrant, AccessKind, AccessPrincipal, GrantKind};
use super::{Op, Request, call_options, log_write_refusal, maybe_sent, out_of_reach};
use crate::gate::Operation;

#[cfg(test)]
mod tests;

/// The app's file of keys whose request may have reached the vault.
pub const FILE: &str = "vault-access-requests.json";

/// How long a request can wait for its answer in the vault. A key older than
/// that names a request that is over, which asking again would only repeat.
const LIVES_MS: i64 = 60 * 60 * 1000;

/// What a part may do with a group of keys. `read` stands beside it in the
/// vault, for the parts that use the keys themselves.
const LIST: &str = "list";

/// Which part may be offered which operation on which groups of keys. The
/// parts are the vault's ids for CortexKit's own modules.
const OFFERED: &[(&str, &str, &[&str])] = &[(
    "striatum",
    LIST,
    &["llm-provider", "llm-gateway", "media-provider"],
)];

/// One permission the app may ask the vault to give back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Permission {
    part: &'static str,
    operation: &'static str,
    group: &'static str,
}

impl Permission {
    /// The one that lets `part` see the keys of `group`, if the app may ask
    /// for it.
    pub fn offered(part: &str, group: &str) -> Option<Self> {
        every().find(|one| one.part == part && one.group == group)
    }

    /// The group of keys it is about, by the vault's name.
    pub fn group(self) -> &'static str {
        self.group
    }

    /// What one press authorises.
    pub fn request(self) -> Operation {
        Operation {
            kind: Op::VaultAccessRequest.name(),
            target: format!("reserved:{}", self.part),
            choice: format!("{} {}", self.operation, self.group),
        }
    }

    /// The change the card asks for, as the vault takes it.
    fn change(self) -> Value {
        json!({
            "op": "admin.grant_create_v2",
            "v": 2,
            "principal_kind": "reserved",
            "principal_id": self.part,
            "selector_kind": "category",
            "selector": self.group,
            "operation": self.operation,
        })
    }

    /// Whether the card with the statement `access` asks for exactly this.
    pub fn is_asked_by(self, access: &Access) -> bool {
        let kind = if self.operation == LIST {
            GrantKind::ListCategory
        } else {
            GrantKind::ReadCategory
        };
        access.kind == AccessKind::Grant(AccessPrincipal::Module(self.part.into()))
            && access.grants
                == [AccessGrant {
                    kind,
                    selector: self.group.into(),
                }]
    }

    /// The one that the card with the statement `access` asks for.
    pub fn of_card(access: &Access) -> Option<Self> {
        every().find(|one| one.is_asked_by(access))
    }
}

fn every() -> impl Iterator<Item = Permission> {
    OFFERED.iter().flat_map(|&(part, operation, groups)| {
        groups.iter().map(move |&group| Permission {
            part,
            operation,
            group,
        })
    })
}

/// The call that asks for `permission` under `key`.
fn params(permission: Permission, key: &str) -> Value {
    json!({ "request_key": key, "op": permission.change() })
}

fn request(permission: Permission, key: &str) -> Request {
    super::request(Op::VaultAccessRequest, &params(permission, key))
}

/// Asks the vault for `permission` under `key`, once.
pub async fn ask(consumer: &SubcConsumer, permission: Permission, key: &str) -> Answer {
    let (target, identity, body) = request(permission, key);
    Answer::of(super::call(consumer, target, identity, body, options()).await)
}

/// Allow time for the vault to reply after its own 20-second wait for the
/// Approvals service to accept the card.
fn options() -> CallOptions {
    CallOptions {
        timeout: std::time::Duration::from_secs(30),
        ..call_options()
    }
}

/// What the vault said to one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The vault holds the request and filed its card for the person.
    Filed,
    /// The part has the permission already.
    Given,
    /// Another request for the same permission waits for the person.
    Waits,
    /// Nothing waits for the person. `later` when the vault says that the
    /// same request can work later, and may hold it.
    Refused { code: String, later: bool },
    /// Nobody knows whether the request arrived, for this reason.
    Lost(String),
    /// It never left, for this reason.
    NotSent(String),
}

impl Answer {
    pub fn of(reply: Result<Vec<u8>, CallError>) -> Self {
        match reply {
            Ok(body) => Self::read(&body),
            Err(CallError::Module(refusal)) => {
                let op = Op::VaultAccessRequest;
                log_write_refusal(op.module(), op.name(), &refusal);
                let later = super::transient_refusal(refusal.detail.as_ref());
                Self::refused(refusal.code, later)
            }
            Err(error) => {
                let why = out_of_reach(Op::VaultAccessRequest.module(), &error);
                if maybe_sent(&error) {
                    Self::Lost(why)
                } else {
                    Self::NotSent(why)
                }
            }
        }
    }

    fn refused(code: String, later: bool) -> Self {
        if code == "access_request_pending" {
            Self::Waits
        } else {
            Self::Refused { code, later }
        }
    }

    fn read(body: &[u8]) -> Self {
        let reply = super::result_or_bare(body).unwrap_or_default();
        if let Some(error) = reply.get("error") {
            let code = error["code"].as_str().unwrap_or_default();
            crate::log_line!("{}: refused: {code}", Op::VaultAccessRequest.name());
            return Self::refused(code.into(), error["class"] == "transient");
        }
        if reply
            .pointer("/approval_required/request_id")
            .is_some_and(Value::is_string)
        {
            return Self::Filed;
        }
        if reply["already_granted"] == true {
            return Self::Given;
        }
        crate::log_line!("{}: unreadable reply", Op::VaultAccessRequest.name());
        Self::Lost(UNREADABLE.into())
    }

    /// Whether the request's key has to stay for the person's next press: the
    /// vault may hold the request under it.
    pub fn keeps_the_key(&self) -> bool {
        match self {
            Self::Lost(_) | Self::NotSent(_) => true,
            Self::Refused { later, .. } => *later,
            Self::Filed | Self::Given | Self::Waits => false,
        }
    }
}

const UNREADABLE: &str = concat!(
    "The answer of the ",
    crate::module_name!(CLAUSTRUM),
    " couldn\u{2019}t be read."
);

/// A key that was given to the vault, or may have been.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Kept {
    part: String,
    group: String,
    request_key: String,
    asked_at_ms: i64,
}

/// The keys of the requests no answer has settled.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Keys(Vec<Kept>);

impl Keys {
    /// The keys in the file `bytes`; none when it can't be read, which costs
    /// at most a second look for a request that waits already.
    pub fn read(bytes: &[u8]) -> Self {
        let mut keys: Self = serde_json::from_slice(bytes).unwrap_or_default();
        keys.0.retain(|kept| fits(&kept.request_key));
        keys
    }

    pub fn file(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// The key to ask for `permission` with: the one kept from a press whose
    /// answer never came, or else `new`, which is kept from now on.
    pub fn key_for(
        &mut self,
        permission: Permission,
        now_ms: i64,
        new: impl FnOnce() -> String,
    ) -> String {
        self.0.retain(|kept| {
            // A clock set back must not keep a key for longer than that.
            (0..LIVES_MS).contains(&now_ms.saturating_sub(kept.asked_at_ms))
        });
        if let Some(kept) = self.0.iter().find(|kept| kept.is_for(permission)) {
            return kept.request_key.clone();
        }
        let request_key = new();
        self.0.push(Kept {
            part: permission.part.into(),
            group: permission.group.into(),
            request_key: request_key.clone(),
            asked_at_ms: now_ms,
        });
        request_key
    }

    /// The request for `permission` is known to have reached its end or its
    /// card: the next press is a new request. Returns whether a key went.
    pub fn settled(&mut self, permission: Permission) -> bool {
        let before = self.0.len();
        self.0.retain(|kept| !kept.is_for(permission));
        self.0.len() != before
    }
}

impl Kept {
    fn is_for(&self, permission: Permission) -> bool {
        self.part == permission.part && self.group == permission.group
    }
}

/// Whether the vault takes `key` as a request's key.
fn fits(key: &str) -> bool {
    (16..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
