//! The API keys no spending limit counts: `spend.limits.status` lists in
//! `unknown_payer` each key that was used this month while nobody has said
//! who pays for it, with its calls, most calls first. The Spending Tracker
//! leaves the member out when there is no such key, and an older one never
//! sends it, so nothing tells the two apart.
//!
//! Each row is read on its own. One this app can't read, or that names a key
//! another row names too, is left out. Lines for the log name members and row
//! positions, never a key's id.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{Listed, Sent};

/// The kind an API key's id starts with.
const KIND: &str = "apikey:";

/// One API key whose calls count toward no limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownPayer {
    /// The vault's id for the key, as sent.
    pub credential_id: String,
    pub calls_this_month: u64,
}

impl UnknownPayer {
    /// The key's id in words, for a key the vault doesn't list:
    /// `apikey:my-provider:work` is "my-provider work".
    pub fn id_words(&self) -> String {
        self.credential_id
            .strip_prefix(KIND)
            .unwrap_or(&self.credential_id)
            .replace(':', " ")
    }
}

fn row(value: &Value) -> Result<UnknownPayer, &'static str> {
    let members = value.as_object().ok_or("not an object")?;
    let credential_id = members
        .get("credential_id")
        .and_then(Value::as_str)
        .ok_or("no credential_id")?;
    let calls_this_month = members
        .get("calls_this_month")
        .and_then(Value::as_u64)
        .filter(|&calls| calls > 0)
        .ok_or("calls_this_month is not a number of calls")?;
    let key = UnknownPayer {
        credential_id: credential_id.to_owned(),
        calls_this_month,
    };
    if key.id_words().trim().is_empty() {
        return Err("credential_id is blank");
    }
    Ok(key)
}

/// Reads the status's `unknown_payer` member.
pub(super) fn read(
    value: Option<&Value>,
    unreadable: &mut Vec<String>,
) -> Sent<Listed<UnknownPayer>> {
    let entries = match value {
        None => return Sent::Absent,
        Some(Value::Array(entries)) => entries,
        Some(_) => {
            unreadable.push("cannot read unknown_payer: not a list".into());
            return Sent::Unreadable;
        }
    };
    let mut named: BTreeMap<&str, usize> = BTreeMap::new();
    for id in entries
        .iter()
        .filter_map(|entry| entry.get("credential_id")?.as_str())
    {
        *named.entry(id).or_default() += 1;
    }
    let mut items = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let read = row(entry).and_then(|key| match named.get(key.credential_id.as_str()) {
            Some(1) => Ok(key),
            _ => Err("it names the key of another row"),
        });
        match read {
            Ok(key) => items.push(key),
            Err(why) => unreadable.push(format!("cannot read unknown_payer row {at}: {why}")),
        }
    }
    let dropped = entries.len() - items.len();
    Sent::Read(Listed { items, dropped })
}

#[cfg(test)]
mod tests;
