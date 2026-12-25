use std::collections::BTreeSet;

use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::Value;

use super::{ConnectorUpdate, nullable};

const MAX_SCOPES: usize = 64;

/// One sign-in permission, with the service's exact scope and optional wording.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub scope: String,
    #[serde(deserialize_with = "nullable")]
    pub label: Option<String>,
}

pub(super) fn current<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<Scope>>, D::Error> {
    let scopes = read_list(deserializer)?;
    if !(1..=MAX_SCOPES).contains(&scopes.len()) {
        return Err(D::Error::custom(
            "a connector must list 1 to 64 scopes or omit scopes",
        ));
    }
    Ok(Some(scopes))
}

pub(super) fn delta_list<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<Scope>>, D::Error> {
    read_list(deserializer).map(Some)
}

fn read_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Scope>, D::Error> {
    let mut distinct = BTreeSet::new();
    let entries = Vec::<Value>::deserialize(deserializer)?;
    let mut scopes = Vec::with_capacity(entries.len());
    for entry in entries {
        if !entry.is_object() {
            return Err(D::Error::custom(
                "a scope entry must name its scope and label",
            ));
        }
        scopes.push(Scope::deserialize(entry).map_err(D::Error::custom)?);
    }
    for entry in &scopes {
        if entry.scope.is_empty() || !distinct.insert(&entry.scope) {
            return Err(D::Error::custom("scopes must be nonempty and distinct"));
        }
    }
    Ok(scopes)
}

pub(super) fn check_delta(update: &ConnectorUpdate) -> Result<(), &'static str> {
    let (added, removed) = match (&update.added_scopes, &update.removed_scopes) {
        (None, None) => return Ok(()),
        (Some(added), Some(removed)) => (added, removed),
        _ => return Err("a scope change must list both added and removed scopes"),
    };
    if added.is_empty() && removed.is_empty() {
        return Err("a scope change must add or remove a scope");
    }
    let removed: BTreeSet<_> = removed.iter().map(|entry| entry.scope.as_str()).collect();
    if added
        .iter()
        .any(|entry| removed.contains(entry.scope.as_str()))
    {
        return Err("a scope cannot be both added and removed");
    }
    Ok(())
}

pub(super) fn check_current(
    update: &ConnectorUpdate,
    current: &[Scope],
) -> Result<(), &'static str> {
    let added = update.added_scopes.as_deref().unwrap_or_default();
    if added.iter().any(|entry| !current.contains(entry)) {
        return Err("an added scope and its label must match a current scope");
    }
    let removed = update.removed_scopes.as_deref().unwrap_or_default();
    let current: BTreeSet<_> = current.iter().map(|entry| entry.scope.as_str()).collect();
    if removed
        .iter()
        .any(|entry| current.contains(entry.scope.as_str()))
    {
        return Err("a removed scope cannot still be current");
    }
    Ok(())
}
