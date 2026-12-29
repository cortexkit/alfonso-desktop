use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::visible_text;
use crate::wire::consent::UniqueJson;
use crate::wire::secrets::there::{Password, is_member};
use crate::wire::secrets::{Kind, check_refusal, incarnation};
use crate::wire::vault_cards::{home::Home, statement_json};

use super::{Authority, DeleteStatement, Failure, Op, Preview, Request, Statement, request};

const MAX_ITEMS: usize = 256;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Item {
    item_id: String,
    version: u64,
}

impl Item {
    fn valid(&self) -> bool {
        incarnation(&self.item_id) && self.version > 0
    }
}

fn listed_items(computer: &str, password: &Password) -> Result<Vec<Item>, Failure> {
    if !is_member(computer)
        || password.name.trim().is_empty()
        || !password.name.chars().all(visible_text::shows)
    {
        return Err(Failure::Unreadable);
    }
    if password.update_needed {
        return Err(Failure::Refused {
            code: "sync_update_needed".into(),
            remedy_member: None,
            key_unusable: None,
        });
    }
    if !(1..=MAX_ITEMS).contains(&password.sync.items.len()) {
        return Err(Failure::Unreadable);
    }
    let items: Vec<_> = password
        .sync
        .items
        .iter()
        .map(|row| Item {
            item_id: row.item_id.clone(),
            version: row.version,
        })
        .collect();
    let mut ids = BTreeSet::new();
    if !items
        .iter()
        .all(|item| item.valid() && ids.insert(&item.item_id))
    {
        return Err(Failure::Unreadable);
    }
    Ok(items)
}

/// Prepare at the listing vault, not at `computer`, which only names whose
/// password was reviewed. The caller must check it isn't the listing computer.
pub fn elsewhere_preview(computer: &str, password: &Password) -> Result<Request, Failure> {
    let items = listed_items(computer, password)?;
    Ok(request(
        Op::VaultSecretDelete,
        &json!({"computer": computer, "name": password.name, "items": items}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    v: String,
    request_id: String,
    member_id: String,
    secret: Identity,
    request_expires_at_ms: i64,
    all_computers: bool,
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    computer: String,
    kind: String,
    name: String,
}

impl DeleteStatement {
    /// Verify the vault's returned statement against the other computer's
    /// reviewed password. `home` must be from the local vault that listed it.
    pub fn decode_elsewhere(
        body: &[u8],
        computer: &str,
        password: &Password,
        home: &Home,
    ) -> Result<Self, Failure> {
        let mut listed = listed_items(computer, password)?;
        let Authority::Confirm(fingerprint) = home.authority() else {
            return Err(Failure::Unreadable);
        };
        let UniqueJson(mut reply) =
            serde_json::from_slice(body).map_err(|_| Failure::Unreadable)?;
        let reply = reply
            .get_mut("result")
            .map(serde_json::Value::take)
            .unwrap_or(reply);
        check_refusal(&reply)?;
        let preview: Preview = serde_json::from_value(reply).map_err(|_| Failure::Unreadable)?;
        let document =
            statement_json(&preview.statement_b64url).map_err(|_| Failure::Unreadable)?;
        let doc: Document = serde_json::from_value(document).map_err(|_| Failure::Unreadable)?;
        if preview.status != "approval_required"
            || doc.v != "ck-secret-delete-statement/v3"
            || !is_member(&doc.member_id)
            || doc.member_id.strip_prefix("fed-computer:") != Some(fingerprint)
            || !home.proves(None)
            || home.member().is_some_and(|id| id != doc.member_id)
            || doc.member_id == computer
            || doc.secret.computer != computer
            || doc.secret.name != password.name
            || doc.secret.kind != Kind::LocalProgram.wire_name()
            || !doc.all_computers
            || doc.request_id != preview.request_id
            || doc.request_id.is_empty()
            || !doc
                .request_id
                .chars()
                .all(|c| !c.is_whitespace() && visible_text::shows(c))
            || doc.request_expires_at_ms != preview.expires_at_ms
            || preview.expires_at_ms <= 0
            || !(1..=MAX_ITEMS).contains(&doc.items.len())
            || !doc.items.iter().all(Item::valid)
            || !doc
                .items
                .windows(2)
                .all(|pair| pair[0].item_id < pair[1].item_id)
        {
            return Err(Failure::Unreadable);
        }

        // The vault sorts the statement by ID even if its list came in another
        // order. Approve only the exact versions the person reviewed.
        listed.sort_unstable();
        if doc.items != listed {
            return Err(Failure::SetChanged);
        }
        Ok(Self {
            deadline: preview.expires_at_ms,
            member: doc.member_id,
            all_computers: doc.all_computers,
            items: doc.items.len(),
            statement: Statement {
                request_id: preview.request_id,
                statement_b64url: preview.statement_b64url,
            },
        })
    }
}

#[cfg(test)]
mod tests;
