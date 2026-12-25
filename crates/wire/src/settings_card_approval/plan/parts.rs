//! What a settings plan asks for besides changes of single settings: a
//! settings file it replaces because nobody can read it, a safety level,
//! CortexKit's own settings file, settings files kept in a project's or a
//! workspace's folder, and the projects all of it reaches. Each part is read
//! strictly and apart from the others, so a card whose plan can't be
//! approved here still shows the parts that read.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::{Unreadable, hidden_sides, known, readable};
use crate::wire::settings::{displayed, safety::SafetyLevel};

const FILE: [&str; 6] = [
    "file",
    "folder",
    "module_id",
    "operation",
    "scope",
    "scope_id",
];
/// Approvals takes no more rows than this in one list of a plan.
const MOST_ROWS: usize = 64;
/// The most bytes of the sentence saying why a file can't be read.
const LONGEST_MESSAGE: usize = 512;

/// What Connected Devices notes beside a change of CortexKit's own settings
/// file: it takes the members that stay the same off the card, and says so.
/// The card says both in its own words, so any other note is something the
/// card leaves unsaid.
const ONLY_DIFFERENCES: &str = "Only what differs is shown. Everything else in it stays the same.";
const NO_DIFFERENCE: &str = "No value in it changes.";

/// The parts of a plan beside its changes, none of them where the plan has
/// none or has one this app can't read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub replaced: Option<Replaced>,
    pub safety_level: Option<LevelChange>,
    /// What changes in CortexKit's own settings file. An empty list means
    /// that only its comments do.
    pub own: Option<Vec<OwnChange>>,
    pub files: Vec<File>,
    /// The ids of the projects the plan reaches.
    pub affected: Vec<String>,
}

/// A module's settings file nobody can read, which the plan replaces whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub module: String,
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelChange {
    /// None when the computer didn't say which level it was at.
    pub old: Option<Level>,
    pub new: SafetyLevel,
}

/// A level a computer can be at before the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Named(SafetyLevel),
    /// The person's own mix of settings, which no level names.
    Custom,
}

/// One member that differs in CortexKit's own settings file.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnChange {
    /// The member's name after the names of the members it is in, with a dot
    /// between them.
    pub name: String,
    /// None where the file doesn't have the member. A null in the file is a
    /// value like any other.
    pub old: Option<Value>,
    pub new: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub module: String,
    pub operation: FileOperation,
    pub scope: FileScope,
    /// The id of the project or workspace.
    pub scope_id: String,
    pub folder: String,
    /// The file's path from `folder`.
    pub file: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOperation {
    /// CortexKit writes the file.
    Write,
    /// Someone changed the file, and it counts as it is from now on.
    Adopt,
    /// Someone deleted the file, and it counts as gone from now on.
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileScope {
    Project,
    Workspace,
}

impl Parts {
    /// The parts of `plan` that read, and the first reason one doesn't.
    pub(super) fn read(plan: &Map<String, Value>) -> (Self, Result<(), Unreadable>) {
        let mut told = Ok(());
        let parts = Self {
            replaced: part(plan, "replaces_unreadable_settings", replaced, &mut told),
            safety_level: part(plan, "safety_level", safety_level, &mut told),
            own: part(plan, "policy_changes", own_settings, &mut told).flatten(),
            files: part(plan, "files", files, &mut told).unwrap_or_default(),
            affected: part(plan, "affected_projects", affected, &mut told).unwrap_or_default(),
        };
        (parts, told)
    }

    /// Whether there is nothing to show beside the plan's changes.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether the plan asks for something even without a changed setting.
    /// A safety level alone doesn't: its settings are what it changes.
    pub(super) fn ask_for_something(&self) -> bool {
        self.replaced.is_some() || self.own.is_some() || !self.files.is_empty()
    }

    /// The ids in `scope` that need a name on the card.
    pub(super) fn ids(&self, scope: FileScope) -> impl Iterator<Item = &str> {
        let affected = self
            .affected
            .iter()
            .filter(move |_| scope == FileScope::Project);
        self.files
            .iter()
            .filter(move |file| file.scope == scope)
            .map(|file| &file.scope_id)
            .chain(affected)
            .map(String::as_str)
    }
}

/// `plan`'s member `name`, when it has one and it reads. A null is a member
/// that doesn't read, never a missing one.
fn part<T>(
    plan: &Map<String, Value>,
    name: &str,
    read: impl FnOnce(&Value) -> Result<T, Unreadable>,
    told: &mut Result<(), Unreadable>,
) -> Option<T> {
    match read(plan.get(name)?) {
        Ok(part) => Some(part),
        Err(why) => {
            if told.is_ok() {
                *told = Err(why);
            }
            None
        }
    }
}

/// `value` as words that show whole on one line.
fn line(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty() && text.chars().all(crate::visible_text::shows))
}

fn replaced(value: &Value) -> Result<Replaced, Unreadable> {
    let read = || {
        let value = known(value, &["message", "module_id", "path"])?;
        // The card says in its own words that the file can't be read, which
        // is all the message says too.
        if value.contains_key("message") {
            line(value.get("message")).filter(|text| text.len() <= LONGEST_MESSAGE)?;
        }
        let path = match value.get("path") {
            None => None,
            path => Some(line(path)?.to_owned()),
        };
        Some(Replaced {
            module: line(value.get("module_id"))?.to_owned(),
            path,
        })
    };
    read().ok_or(Unreadable::Replaced)
}

fn safety_level(value: &Value) -> Result<LevelChange, Unreadable> {
    let read = || {
        let value = known(value, &["new", "old"])?;
        let old = match value.get("old")? {
            Value::Null => None,
            Value::String(old) if old == "custom" => Some(Level::Custom),
            old => Some(Level::Named(SafetyLevel::of(old.as_str()?)?)),
        };
        let new = SafetyLevel::of(value.get("new")?.as_str()?)?;
        Some(LevelChange { old, new })
    };
    read().ok_or(Unreadable::SafetyLevel)
}

fn affected(value: &Value) -> Result<Vec<String>, Unreadable> {
    let read = || -> Option<Vec<String>> {
        let ids = value.as_array().filter(|ids| ids.len() <= MOST_ROWS)?;
        let mut seen = BTreeSet::new();
        ids.iter()
            .map(|id| {
                line(Some(id))
                    .filter(|id| seen.insert(*id))
                    .map(str::to_owned)
            })
            .collect()
    };
    read().ok_or(Unreadable::Project)
}

fn files(value: &Value) -> Result<Vec<File>, Unreadable> {
    let read = || {
        let rows = value
            .as_array()
            .filter(|rows| (1..=MOST_ROWS).contains(&rows.len()))?;
        let mut found: Vec<File> = Vec::new();
        for row in rows {
            let row = file(row)?;
            // Two rows for one file would say two things of it.
            if found
                .iter()
                .any(|other| (&other.folder, &other.file) == (&row.folder, &row.file))
            {
                return None;
            }
            found.push(row);
        }
        Some(found)
    };
    read().ok_or(Unreadable::File)
}

fn file(row: &Value) -> Option<File> {
    let row = known(row, &FILE)?;
    let text = |name: &str| line(row.get(name));
    Some(File {
        module: text("module_id")?.to_owned(),
        operation: match text("operation")? {
            "write" => FileOperation::Write,
            "adopt" => FileOperation::Adopt,
            "removed" => FileOperation::Removed,
            _ => return None,
        },
        scope: match text("scope")? {
            "project" => FileScope::Project,
            "workspace" => FileScope::Workspace,
            _ => return None,
        },
        scope_id: text("scope_id")?.to_owned(),
        folder: text("folder")?.to_owned(),
        file: text("file").filter(|file| inside(file))?.to_owned(),
    })
}

/// Whether `file` can only name something inside the folder it is given
/// from, on any computer.
fn inside(file: &str) -> bool {
    let drive = matches!(file.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    !drive
        && file
            .split(['/', '\\'])
            .all(|segment| !matches!(segment.trim(), "" | "." | ".."))
}

/// What changes in CortexKit's own settings file; none when the plan's list
/// of such changes is empty. The other kinds of change that list can hold
/// have no words on the card, and neither do two changes of one file.
fn own_settings(value: &Value) -> Result<Option<Vec<OwnChange>>, Unreadable> {
    let read = || match value.as_array()?.as_slice() {
        [] => Some(None),
        [row] => {
            let row = known(row, &["kind", "new", "old", "reason"])?;
            if row.get("kind")?.as_str() != Some("subc_jsonc") {
                return None;
            }
            let (old, new) = (row.get("old")?.as_object()?, row.get("new")?.as_object()?);
            // A whole side hidden, which leaves nothing to say of any member.
            if old.contains_key("redacted") || new.contains_key("redacted") {
                return None;
            }
            let changes = if old.is_empty() && new.is_empty() {
                Vec::new()
            } else {
                differences(old, new, "").filter(|changes| changes.len() <= MOST_ROWS)?
            };
            let note = if changes.is_empty() {
                NO_DIFFERENCE
            } else {
                ONLY_DIFFERENCES
            };
            let said = match row.get("reason") {
                None => true,
                Some(reason) => reason.as_str() == Some(note),
            };
            said.then_some(Some(changes))
        }
        _ => None,
    };
    read().ok_or(Unreadable::OwnSettings)
}

/// Each member that differs between `old` and `new`, by name. None when the
/// two hold something no line would say: a member that is the same on both
/// sides, or one whose name could be taken for another's.
fn differences(
    old: &Map<String, Value>,
    new: &Map<String, Value>,
    under: &str,
) -> Option<Vec<OwnChange>> {
    let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    if names.is_empty() || !names.iter().all(|name| nameable(name)) {
        return None;
    }
    let mut found = Vec::new();
    for name in names {
        let path = format!("{under}{name}");
        let sides = (old.get(name), new.get(name));
        if let (Some(old), Some(new)) = sides
            && reads_the_same(old, new)
        {
            return None;
        }
        if let (Some(Value::Object(old)), Some(Value::Object(new))) = sides
            && !old.contains_key("redacted")
            && !new.contains_key("redacted")
            && old.keys().chain(new.keys()).all(|name| nameable(name))
        {
            found.extend(differences(old, new, &format!("{path}."))?);
            continue;
        }
        let hidden = hidden_sides(sides.0, sides.1);
        if [sides.0, sides.1]
            .into_iter()
            .zip(hidden)
            .any(|(value, hidden)| hidden.is_none() && !value.is_none_or(readable))
        {
            return None;
        }
        found.push(OwnChange {
            name: path,
            old: sides.0.cloned(),
            new: sides.1.cloned(),
        });
    }
    Some(found)
}

/// Whether a member called `name` can stand in a path of names with dots
/// between them.
fn nameable(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains('.') && name.chars().all(crate::visible_text::shows)
}

/// Whether the card would say the same of both: the same value, or a number
/// written in two ways.
fn reads_the_same(old: &Value, new: &Value) -> bool {
    old == new || (!old.is_string() && !new.is_string() && displayed(old) == displayed(new))
}
