//! Names the vault keeps in step across the person's computers ("synced"
//! names). Two computers can each save a value under one name; the vault
//! then lists the name once, with every value as a candidate, until the
//! person keeps one. A change the person makes to a synced name names the
//! exact `{item_id, version}` set it was reviewed over, and the vault
//! refuses the change, writing nothing, when that set no longer matches.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Op, Request, request, result_or_bare};

/// One stored value of a synced name: the vault's id for it and the version
/// it has reached. Editing a value in place raises its version and keeps
/// its id, so the pair, not the id alone, says which value was reviewed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Item {
    pub item_id: String,
    pub version: u64,
}

/// A value of a synced name as the vault lists it: which computer made it
/// (its fingerprint), when, and whether this vault is the one serving it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Candidate {
    pub item_id: String,
    pub version: u64,
    pub owner: String,
    pub created_at_ms: i64,
    /// Sent only on the value this vault serves.
    #[serde(default)]
    pub in_use: bool,
}

impl Candidate {
    pub fn item(&self) -> Item {
        Item {
            item_id: self.item_id.clone(),
            version: self.version,
        }
    }
}

/// A name with more than one value: the person chooses which to keep
/// before the vault takes any other change to it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Conflict {
    pub candidates: Vec<Candidate>,
}

/// The value (or values) behind a synced name that has no conflict.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Synced {
    pub items: Vec<Candidate>,
}

impl Synced {
    /// The set a change to this name carries. None when the vault listed
    /// no items, so the change goes as it did before names were synced.
    pub fn set(&self) -> Option<Vec<Item>> {
        (!self.items.is_empty()).then(|| self.items.iter().map(Candidate::item).collect())
    }
}

/// Whether two sets name the same values, whatever order each lists them in.
pub fn same_set(a: &[Item], b: &[Item]) -> bool {
    let sorted = |set: &[Item]| {
        let mut set = set.to_vec();
        set.sort();
        set
    };
    a.len() == b.len() && sorted(a) == sorted(b)
}

/// The vault's id for a sign-in or key in `sync.resolve`.
pub fn credential_id(connector_id: &str) -> String {
    format!("credential:{connector_id}")
}

/// The vault's id for a secret in `sync.resolve`.
pub fn secret_id(name: &str) -> String {
    format!("secret:{name}")
}

/// Keeps the value `keep` of the name `id` on every computer and removes
/// the others. `candidates` is every value the person chose among.
pub fn resolve_request(id: &str, keep: &str, candidates: &[Item]) -> Request {
    request(
        Op::VaultSyncResolve,
        &json!({"id": id, "keep": keep, "candidates": candidates}),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// The vault refused it with this code and wrote nothing.
    Refused(String),
    Unreadable,
}

impl ResolveError {
    /// The vault refuses a choice made over a set that has since changed
    /// (a value added or edited) as it refuses an unknown item.
    pub fn set_changed(&self) -> bool {
        matches!(self, Self::Refused(code) if code == "not_found")
    }
}

/// Only `resolved` says the vault kept the chosen value.
pub fn decode_resolve(body: &[u8]) -> Result<(), ResolveError> {
    let result = result_or_bare(body).map_err(|_| ResolveError::Unreadable)?;
    if let Some(error) = result.get("error") {
        return Err(ResolveError::Refused(
            error
                .get("code")
                .and_then(Value::as_str)
                .ok_or(ResolveError::Unreadable)?
                .to_owned(),
        ));
    }
    match result.get("status").and_then(Value::as_str) {
        Some("resolved") => Ok(()),
        _ => Err(ResolveError::Unreadable),
    }
}

#[cfg(test)]
mod tests;
