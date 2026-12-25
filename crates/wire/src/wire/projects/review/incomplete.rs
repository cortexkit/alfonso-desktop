//! What kept a review from being complete, as the service names it: one
//! entry per package version and module that couldn't check it.
//!
//! The service sends the list (`incomplete`) only on a review whose
//! `complete` is false, and the same list in the detail of the
//! `review_incomplete` refusal of an apply. Approval is held by `complete`
//! alone; the list only says why, so it is read leniently: an entry that
//! can't be read is dropped and logged rather than making the whole review
//! unreadable, and a code the recordings don't show is kept, for the log
//! and for a general line in the dialog.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// One package version that couldn't be checked, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incomplete {
    pub package: String,
    pub version: String,
    /// The module that couldn't check it. Absent when no module is the
    /// cause, such as when the daemon's list of modules couldn't be read.
    pub module_id: Option<String>,
    pub code: IncompleteCode,
}

/// Why a package version couldn't be checked, in the service's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IncompleteCode {
    /// The module that would check it is too old for what it needs.
    CapabilityMissing,
    /// The module that would check it is turned off.
    ModuleOff,
    /// No module on the computer runs packages of its kind.
    NoConsumer,
    /// A package it depends on couldn't be checked.
    DependentSkipped,
    /// The module that would check it didn't answer.
    ConsumerUnavailable,
    /// No module provides what it needs.
    RoleNotProvided,
    /// A code the recordings don't show, kept as sent.
    Unrecognized(String),
}

impl IncompleteCode {
    fn of(word: &str) -> Self {
        match word {
            "capability_missing" => Self::CapabilityMissing,
            "module_off" => Self::ModuleOff,
            "no_consumer" => Self::NoConsumer,
            "dependent_skipped" => Self::DependentSkipped,
            "consumer_unavailable" => Self::ConsumerUnavailable,
            "role_not_provided" => Self::RoleNotProvided,
            other => Self::Unrecognized(other.to_owned()),
        }
    }
}

/// An entry as sent. Members besides these are ignored: the entry only
/// explains a hold that `complete` already makes, so a new member can't
/// hide a decision from the person.
#[derive(Deserialize)]
struct RawEntry {
    package: String,
    version: String,
    #[serde(default)]
    module_id: Option<String>,
    code: String,
}

/// The entries of `value`, in the order sent. Anything but a list reads as
/// no entries; an entry that isn't a readable object is dropped. Both are
/// logged, as is every code the recordings don't show.
pub(super) fn entries(value: Value) -> Vec<Incomplete> {
    let Value::Array(items) = value else {
        log_line!("catalog: review incomplete list isn't a list; read as empty");
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| match serde_json::from_value::<RawEntry>(item) {
            Ok(raw) => {
                let code = IncompleteCode::of(&raw.code);
                if let IncompleteCode::Unrecognized(word) = &code {
                    log_line!(
                        "catalog: review incomplete code not recognized: {word} for {}@{}",
                        raw.package,
                        raw.version
                    );
                }
                Some(Incomplete {
                    package: raw.package,
                    version: raw.version,
                    module_id: raw.module_id,
                    code,
                })
            }
            Err(error) => {
                log_line!("catalog: review incomplete entry dropped: {error}");
                None
            }
        })
        .collect()
}

/// The `incomplete` member of a review, read as [`entries`].
pub(super) fn member<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<Incomplete>, D::Error> {
    Value::deserialize(de).map(entries)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn unreadable_entries_are_dropped_and_unknown_codes_kept() {
        let read = entries(json!([
            {"code": "module_off", "module_id": "basal", "package": "@a/one", "version": "1.0.0"},
            {"code": "no_consumer", "package": "@a/two"},
            {"code": "module_off", "module_id": 7, "package": "@a/three", "version": "1.0.0"},
            "not an entry",
            {"code": "brand_new", "package": "@a/four", "version": "2.0.0", "extra": true},
        ]));
        assert_eq!(
            read,
            vec![
                Incomplete {
                    package: "@a/one".into(),
                    version: "1.0.0".into(),
                    module_id: Some("basal".into()),
                    code: IncompleteCode::ModuleOff,
                },
                Incomplete {
                    package: "@a/four".into(),
                    version: "2.0.0".into(),
                    module_id: None,
                    code: IncompleteCode::Unrecognized("brand_new".into()),
                },
            ]
        );
        assert_eq!(entries(json!({"package": "@a/one"})), vec![]);
        assert_eq!(entries(Value::Null), vec![]);
    }
}
