use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::json;

use super::super::sync::{Item, Synced, same_set};
use super::super::vault_approval::{Authority, Statement};
use super::super::vault_cards::{
    ApprovalOutcome, ApprovalReply, ApprovalRequest, secret_delete_request,
};
use super::{Entry, Failure, Op, Request, request, result};

mod elsewhere;
pub use elsewhere::elsewhere_preview;

pub fn delete_preview(name: &str) -> Request {
    request(Op::VaultSecretDelete, &json!({"name": name}))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteStatement {
    statement: Statement,
    deadline: i64,
    member: String,
    /// A synced secret's statement says the delete reaches every one of the
    /// person's computers; one kept on this computer alone says nothing.
    all_computers: bool,
    /// How many of the synced secret's saved values it deletes: none for a
    /// secret kept on this computer alone.
    items: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    status: String,
    request_id: String,
    expires_at_ms: i64,
    statement_b64url: String,
}

impl DeleteStatement {
    /// The vault's request ID for this exact deletion preview.
    pub fn request_id(&self) -> &str {
        &self.statement.request_id
    }

    /// Whether the delete removes the secret on all the person's computers.
    pub fn all_computers(&self) -> bool {
        self.all_computers
    }

    /// How many saved values of the secret the delete names.
    pub fn items(&self) -> usize {
        self.items
    }

    pub fn decode(
        body: &[u8],
        entry: &Entry,
        home: &super::super::vault_cards::home::Home,
    ) -> Result<Self, Failure> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document {
            v: String,
            request_id: String,
            member_id: String,
            secret: Identity,
            request_expires_at_ms: i64,
            /// Only in a v2 statement: the synced secret's values it deletes,
            /// and that it deletes them on every computer.
            items: Option<Vec<Item>>,
            all_computers: Option<bool>,
        }

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Identity {
            name: String,
            kind: String,
            incarnation: String,
        }

        let invalid = Failure::Unreadable;
        let preview: Preview =
            serde_json::from_value(result(body)?).map_err(|_| invalid.clone())?;
        let bytes = URL_SAFE_NO_PAD
            .decode(&preview.statement_b64url)
            .map_err(|_| invalid.clone())?;
        let doc: Document = serde_json::from_slice(&bytes).map_err(|_| invalid.clone())?;
        let member = doc.member_id.strip_prefix("fed-computer:");
        // A v1 statement names no values and serves a secret kept on this
        // computer alone. A v2 statement names the synced secret's values,
        // and the person approves deleting exactly the set the list showed:
        // any other set means the secret changed since it was read.
        let listed = entry.sync.as_ref().and_then(Synced::set);
        let shape = match (doc.v.as_str(), &doc.items, doc.all_computers, &listed) {
            ("ck-secret-delete-statement/v1", None, None, None) => true,
            ("ck-secret-delete-statement/v2", Some(items), Some(_), Some(listed)) => {
                if !same_set(items, listed) {
                    return Err(Failure::SetChanged);
                }
                true
            }
            ("ck-secret-delete-statement/v2", Some(_), Some(_), None) => {
                return Err(Failure::SetChanged);
            }
            _ => false,
        };
        if preview.status != "approval_required"
            || !shape
            || !member.is_some_and(super::incarnation)
            || home.member().is_some_and(|id| id != doc.member_id)
            || matches!(home.authority(), Authority::Confirm(id) if member != Some(id))
            || doc.request_id != preview.request_id
            || doc.request_expires_at_ms != preview.expires_at_ms
            || doc.secret.name != entry.name
            || doc.secret.kind != entry.kind.wire_name()
            || doc.secret.incarnation != entry.incarnation
            || !super::incarnation(&doc.secret.incarnation)
        {
            return Err(invalid);
        }
        Ok(Self {
            deadline: preview.expires_at_ms,
            member: doc.member_id,
            all_computers: doc.all_computers == Some(true),
            items: doc.items.as_ref().map_or(0, Vec::len),
            statement: Statement {
                request_id: preview.request_id,
                statement_b64url: preview.statement_b64url,
            },
        })
    }

    pub fn commit(&self, now: i64, authority: &Authority) -> Result<ApprovalRequest, Failure> {
        if now >= self.deadline {
            return Err(Failure::Refused {
                code: "approval_invalid".into(),
                remedy_member: None,
                key_unusable: None,
            });
        }
        if matches!(authority, Authority::Confirm(id) if self.member.strip_prefix("fed-computer:") != Some(id))
        {
            return Err(Failure::Unreadable);
        }
        secret_delete_request(std::slice::from_ref(&self.statement), now, authority)
            .map_err(|_| Failure::Unreadable)
    }
}

pub fn decode_delete(approval: &ApprovalRequest, body: &[u8]) -> Result<(), Failure> {
    result(body)?;
    let ApprovalReply::Secrets(items) = approval.reply(body).map_err(|_| Failure::Unreadable)?
    else {
        return Err(Failure::Unreadable);
    };
    match items.as_slice() {
        [item] => match &item.outcome {
            ApprovalOutcome::Granted => Ok(()),
            ApprovalOutcome::Refused { code } => Err(Failure::Refused {
                code: code.clone(),
                remedy_member: None,
                key_unusable: None,
            }),
        },
        _ => Err(Failure::Unreadable),
    }
}
