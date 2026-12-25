//! Outcomes for one service's part of a project removal on one computer.
//! Only Magic Context reports the propagation of shared deletion records.

use std::{collections::BTreeSet, fmt, marker::PhantomData};

use serde::{Deserialize, Deserializer, de};
use serde_json::{Value, json};

use super::super::omitted_or;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NoReceipt,
    /// An empty list is a known receipt with no recorded group outcomes.
    Known(Vec<Group>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub group: String,
    pub scope: Scope,
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Hash)]
pub enum Scope {
    Shared,
    Local,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    /// The computer that started the removal has local counts but is still
    /// sending deletion records to the other computers.
    Sending {
        deleted: u64,
        kept_changed: u64,
        tombstones_sent: u64,
        not_sent: u64,
    },
    Expired,
    NotReviewed,
    Mismatch,
    Done {
        deleted: u64,
        kept_changed: u64,
        not_sent: Option<u64>,
        tombstones_sent: Option<u64>,
    },
    /// A computer included in the review applied the shared removal it received.
    /// These counts describe that computer, not the one that started the removal.
    Received {
        deleted: u64,
        kept_changed: u64,
    },
}

pub fn params(removal_id: &str) -> Value {
    json!({"removal_id": removal_id})
}

/// Read a status only when its receipt and computer match the query exactly.
pub fn decode(body: &[u8], computer: &str, removal_id: &str) -> Result<Status, String> {
    let Object(Envelope {
        result: Object(reply),
    }) = serde_json::from_slice(body).map_err(|_| "Unreadable removal status".to_owned())?;
    if reply.computer != computer || reply.removal_id != removal_id {
        return Err("Removal status does not match the query".into());
    }
    match (reply.receipt.as_str(), reply.groups.is_empty()) {
        ("none", true) => Ok(Status::NoReceipt),
        ("known", _) => {
            let groups = reply
                .groups
                .into_iter()
                .map(|Object(group)| group.decode())
                .collect::<Result<Vec<_>, _>>()?;
            let mut seen = BTreeSet::new();
            if groups.iter().any(|g| !seen.insert((g.scope, &g.group))) {
                return Err("Duplicate group in removal status".into());
            }
            Ok(Status::Known(groups))
        }
        _ => Err("Invalid receipt in removal status".into()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    result: Object<Reply>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    computer: String,
    removal_id: String,
    receipt: String,
    groups: Vec<Object<RawGroup>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGroup {
    group: String,
    scope: String,
    status: String,
    #[serde(default, deserialize_with = "omitted_or")]
    deleted: Option<u64>,
    #[serde(default, deserialize_with = "omitted_or")]
    kept_changed: Option<u64>,
    #[serde(default, deserialize_with = "omitted_or")]
    not_sent: Option<u64>,
    #[serde(default, deserialize_with = "omitted_or")]
    tombstones_sent: Option<u64>,
}

impl RawGroup {
    fn decode(self) -> Result<Group, String> {
        let scope = match self.scope.as_str() {
            "all_computers" => Scope::Shared,
            "this_computer" => Scope::Local,
            _ => return Err("Invalid scope in removal status".into()),
        };
        if self.group.is_empty() {
            return Err("Missing group id in removal status".into());
        }
        let outcome = match (
            self.status.as_str(),
            self.deleted,
            self.kept_changed,
            self.not_sent,
            self.tombstones_sent,
        ) {
            ("pending", None, None, None, None) => Outcome::Pending,
            (
                "pending",
                Some(deleted),
                Some(kept_changed),
                Some(not_sent),
                Some(tombstones_sent),
            ) if scope == Scope::Shared => Outcome::Sending {
                deleted,
                kept_changed,
                tombstones_sent,
                not_sent,
            },
            ("review_expired", None, None, None, None) => Outcome::Expired,
            ("not_reviewed_here", None, None, None, None) => Outcome::NotReviewed,
            ("review_mismatch", None, None, None, None) => Outcome::Mismatch,
            ("done", Some(deleted), Some(kept_changed), not_sent, tombstones_sent)
                if match scope {
                    Scope::Shared => not_sent.is_some() && tombstones_sent.is_some(),
                    Scope::Local => not_sent.is_none() && tombstones_sent.is_none(),
                } =>
            {
                Outcome::Done {
                    deleted,
                    kept_changed,
                    not_sent,
                    tombstones_sent,
                }
            }
            ("received", Some(deleted), Some(kept_changed), None, None)
                if scope == Scope::Shared =>
            {
                Outcome::Received {
                    deleted,
                    kept_changed,
                }
            }
            _ => return Err("Invalid group outcome in removal status".into()),
        };
        Ok(Group {
            group: self.group,
            scope,
            outcome,
        })
    }
}

// Serde's struct decoder accepts positional arrays as well as objects. Only
// objects are valid here, and decoding their fields directly catches duplicates.
pub(super) struct Object<T>(pub(super) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}

#[cfg(test)]
mod tests;
