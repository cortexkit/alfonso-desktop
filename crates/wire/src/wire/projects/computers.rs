//! `project.computers` reports where folders are known to exist. Only the
//! computer with the folder can supply its path and approval. A computer
//! missing from this list may simply not have published its folders yet.

use std::collections::BTreeMap;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use super::decode;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Computer {
    pub machine: String,
    /// Omitted for a computer with no display name. Names need not be unique.
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectComputer {
    #[serde(flatten)]
    pub computer: Computer,
    pub root_keys: Vec<String>,
    /// At least one folder has no shared key. This can be true even when
    /// this computer also has folders with keys.
    pub unkeyed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locations {
    pub generation: u64,
    /// Only the serving computer can identify itself. In particular neither
    /// row order nor a familiar display name makes a folder local.
    pub this_computer: Option<String>,
    pub projects: BTreeMap<String, Vec<ProjectComputer>>,
    pub workspaces: BTreeMap<String, Vec<Computer>>,
    pub skipped: usize,
}

#[derive(Deserialize)]
struct Reply {
    generation: u64,
    /// Absent when the serving computer doesn't know its own id.
    #[serde(rename = "thisComputer")]
    this_computer: Option<Value>,
    projects: Vec<Value>,
    workspaces: Vec<Value>,
}

pub fn locations(bytes: &[u8]) -> serde_json::Result<Locations> {
    let reply: Reply = decode(bytes)?;
    let mut skipped = 0;
    let this_computer = reply.this_computer.and_then(|id| {
        if machine_id(&id) {
            id.as_str().map(str::to_owned)
        } else {
            skipped += 1;
            None
        }
    });
    let projects = groups(reply.projects, "projectId", &mut skipped);
    let workspaces = groups(reply.workspaces, "workspaceId", &mut skipped);
    if skipped != 0 {
        crate::log_line!("project.computers: skipped {skipped} unreadable entries");
    }
    Ok(Locations {
        generation: reply.generation,
        this_computer,
        projects,
        workspaces,
        skipped,
    })
}

fn machine_id(value: &Value) -> bool {
    value.as_str().is_some_and(is_machine_id)
}

/// Whether `id` is spelled as a daemon's machine id: 32 lowercase hex digits.
pub fn is_machine_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn groups<T: DeserializeOwned>(
    rows: Vec<Value>,
    key: &str,
    skipped: &mut usize,
) -> BTreeMap<String, Vec<T>> {
    let mut groups = BTreeMap::new();
    for mut row in rows {
        let Some(id) = row
            .get(key)
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
        else {
            *skipped += 1;
            continue;
        };
        let Value::Array(computers) = row["computers"].take() else {
            *skipped += 1;
            continue;
        };
        for computer in computers {
            let valid = computer.get("machine").is_some_and(machine_id);
            if valid && let Ok(entry) = serde_json::from_value(computer) {
                groups
                    .entry(id.clone())
                    .or_insert_with(Vec::new)
                    .push(entry);
            } else {
                *skipped += 1;
            }
        }
    }
    groups
}

/// A paired computer the place can tell apart from every other: its box id
/// is a machine id no other paired entry has, and isn't this computer's,
/// and its transport fingerprint is one no other paired entry has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate<'a> {
    pub machine: &'a str,
    /// The pairing's transport fingerprint, which finds its link and offers.
    pub fingerprint: &'a str,
}
