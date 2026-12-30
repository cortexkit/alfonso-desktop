//! Reconcile the executable changes the service reports against the actual
//! before and after documents it plans to accept. Only a review that accounts
//! for both can authorize that plan.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Map, Value};

use super::capture::{absolute, settings_files};
use super::{ChangedFile, PlanView};

const POLICY: &str = "subc.jsonc";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Incomplete {
    Shape,
    OtherFile,
    Contradiction,
    SettingsFiles,
}

#[derive(Clone, PartialEq)]
pub struct Capture {
    pub programs: Vec<Program>,
    pub other: Vec<Difference>,
    pub settings_files: Vec<ChangedFile>,
    pub policy_changed: bool,
}

// Argument and environment values are for the review, not for diagnostics.
impl std::fmt::Debug for Capture {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Capture")
            .field("program_count", &self.programs.len())
            .field("other_count", &self.other.len())
            .field("policy_changed", &self.policy_changed)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq)]
pub struct Difference {
    /// Path components, not a dot-delimited string: a setting can contain dots.
    pub path: Vec<String>,
    pub old: Option<Value>,
    pub new: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Removed,
    Changed,
    Added,
}

#[derive(Clone, PartialEq)]
pub struct Program {
    pub name: String,
    pub kind: Kind,
    pub old: Option<Entry>,
    pub new: Option<Entry>,
    pub old_file: Option<Executable>,
    pub new_file: Option<Executable>,
    pub unchecked_file: bool,
    pub other: Vec<Difference>,
}

impl Program {
    pub fn file_only(&self) -> bool {
        self.old.is_none() && self.new.is_none()
    }
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct Entry {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "yes")]
    pub registration_channel: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Executable {
    pub path: String,
    pub length: u64,
    #[serde(default)]
    pub raw: Option<String>,
    file: FileIdentity,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(tag = "platform", rename_all = "snake_case", deny_unknown_fields)]
enum FileIdentity {
    Unix { device: String, inode: String },
}

type Object = Map<String, Value>;

pub fn applies(plan: &PlanView) -> bool {
    let changes = &plan.raw["plan"]["changeset"];
    [&changes["policy_changes"], &changes["launch_manifests"]]
        .iter()
        .any(|value| match value {
            Value::Null => false,
            Value::Array(values) => !values.is_empty(),
            Value::Object(values) => !values.is_empty(),
            _ => true,
        })
        || !changes["apply_plan"]["review"].is_null()
}

pub fn is_waiting_change(plan: &PlanView) -> bool {
    plan.raw
        .pointer("/plan/changeset/apply_plan/operation")
        .and_then(Value::as_str)
        == Some("change")
        && applies(plan)
}

/// Even when a program review is incomplete, Undo can restore only the
/// ordinary files. Require the same ordinary-file evidence as a full review.
pub fn ordinary_files(plan: &PlanView) -> Result<Vec<ChangedFile>, Incomplete> {
    let apply = &plan.raw["plan"]["changeset"]["apply_plan"];
    if apply["operation"] != "change"
        || !apply["edit_plan"].is_null()
        || !apply["replaces_invalid_layer"].is_null()
    {
        return Err(Incomplete::SettingsFiles);
    }
    let files = settings_files(plan, true).map_err(|_| Incomplete::SettingsFiles)?;
    if files
        .iter()
        .any(|file| file.path.rsplit(['/', '\\']).next() == Some(POLICY))
    {
        return Err(Incomplete::SettingsFiles);
    }
    Ok(files)
}

pub fn read(plan: &PlanView) -> Result<Capture, Incomplete> {
    if plan
        .raw
        .pointer("/plan/base_revision")
        .and_then(Value::as_u64)
        != Some(plan.base_revision)
    {
        return Err(Incomplete::Contradiction);
    }
    let changes = object(&plan.raw["plan"]["changeset"])?;
    let apply = object(changes.get("apply_plan").ok_or(Incomplete::Shape)?)?;
    if !known(
        changes,
        &[
            "affected_projects",
            "apply_plan",
            "fields",
            "launch_manifests",
            "policy_changes",
        ],
    ) || !known(
        apply,
        &[
            "module_transitions",
            "operation",
            "previous",
            "snapshot",
            "review",
            "reviewed_programs",
            "rollback_to",
            "project_file_approvals",
            "project_refusals",
            "edit_refusals",
            "edit_plan",
            "replaces_invalid_layer",
        ],
    ) || apply.get("operation").and_then(Value::as_str) != Some("change")
        || ["rollback_to", "edit_plan", "replaces_invalid_layer"]
            .iter()
            .any(|key| apply.get(*key).is_some_and(|value| !value.is_null()))
    {
        return Err(Incomplete::Shape);
    }
    let policy = changes
        .get("policy_changes")
        .and_then(Value::as_array)
        .ok_or(Incomplete::Shape)?;
    let before_after = match policy.as_slice() {
        [] => None,
        [row] => {
            let row = object(row)?;
            if row.get("path").and_then(Value::as_str) != Some(POLICY) {
                return Err(Incomplete::OtherFile);
            }
            let (before, after) = pair(row, &["path"])?;
            Some((
                object(before.ok_or(Incomplete::Shape)?)?,
                object(after.ok_or(Incomplete::Shape)?)?,
            ))
        }
        _ => return Err(Incomplete::OtherFile),
    };
    let reconciliation = apply.get("review").filter(|value| !value.is_null());
    match (before_after, reconciliation) {
        (None, None) => {}
        (Some(_), Some(review)) if review == &serde_json::json!({"supervisor_reconcile": true}) => {
        }
        _ => return Err(Incomplete::Shape),
    }
    let empty = Object::new();
    let (before, after) = before_after.unwrap_or((&empty, &empty));
    if before_after.is_some() && before == after {
        return Err(Incomplete::Contradiction);
    }
    // Live plans also retain the snapshots ordinary file review uses. An
    // older view can omit them, but when supplied they must not contain a
    // different daemon document than the one the person sees.
    let old_snapshot = daemon_document(apply.get("previous"))?;
    let new_snapshot = daemon_document(apply.get("snapshot"))?;
    if old_snapshot != new_snapshot && before_after != old_snapshot.zip(new_snapshot) {
        return Err(Incomplete::Contradiction);
    }
    if let Some((old_snapshot, new_snapshot)) = old_snapshot.zip(new_snapshot)
        && let Some((before, after)) = before_after
        && (old_snapshot != before || new_snapshot != after)
    {
        return Err(Incomplete::Contradiction);
    }
    let old_modules = before
        .get("modules")
        .map(object)
        .transpose()?
        .unwrap_or(&empty);
    let new_modules = after
        .get("modules")
        .map(object)
        .transpose()?
        .unwrap_or(&empty);
    let manifest = object(changes.get("launch_manifests").ok_or(Incomplete::Shape)?)?;
    let mut changed = keys(old_modules, new_modules)
        .filter(|&name| old_modules.get(name) != new_modules.get(name));
    if changed.any(|name| !manifest.contains_key(name)) {
        return Err(Incomplete::Contradiction);
    }
    let mut programs = manifest
        .iter()
        .map(|(name, row)| {
            program(
                name,
                row,
                old_modules.get(name),
                new_modules.get(name),
                before_after.is_some(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    programs.sort_by_key(|program| program.kind);
    let mut other = Vec::new();
    for key in keys(before, after) {
        if key == "modules" && (!old_modules.is_empty() || !new_modules.is_empty()) {
            continue;
        }
        differences(
            before.get(key),
            after.get(key),
            &mut vec![key.to_owned()],
            &mut other,
        );
    }
    if programs.is_empty() && other.is_empty() {
        return Err(Incomplete::Contradiction);
    }
    let settings_files = ordinary_files(plan)?;
    Ok(Capture {
        programs,
        other,
        settings_files,
        policy_changed: before_after.is_some(),
    })
}

fn daemon_document(snapshot: Option<&Value>) -> Result<Option<&Object>, Incomplete> {
    let Some(snapshot) = snapshot else {
        return Ok(None);
    };
    let Some(row) = object(snapshot)?.get("\"Daemon\"") else {
        return Ok(None);
    };
    let Some(document) = row.pointer("/value/value/value") else {
        return Err(Incomplete::Shape);
    };
    if row["kind"] != "value" || row["value"]["value"]["kind"] != "value" {
        return Err(Incomplete::Shape);
    }
    object(document).map(Some)
}

fn object(value: &Value) -> Result<&Object, Incomplete> {
    value.as_object().ok_or(Incomplete::Shape)
}

fn known(object: &Object, keys: &[&str]) -> bool {
    object.keys().all(|key| keys.contains(&key.as_str()))
}

fn keys<'a>(old: &'a Object, new: &'a Object) -> impl Iterator<Item = &'a str> {
    old.keys()
        .chain(new.keys())
        .map(String::as_str)
        .collect::<BTreeSet<_>>()
        .into_iter()
}

fn pair<'a>(
    row: &'a Object,
    extra: &[&str],
) -> Result<(Option<&'a Value>, Option<&'a Value>), Incomplete> {
    if row
        .keys()
        .any(|key| !matches!(key.as_str(), "old" | "new") && !extra.contains(&key.as_str()))
    {
        return Err(Incomplete::Shape);
    }
    let side = |key| match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::Object(value))
            if value.len() == 2 && value.get("kind").and_then(Value::as_str) == Some("value") =>
        {
            value.get("value").map(Some).ok_or(Incomplete::Shape)
        }
        _ => Err(Incomplete::Shape),
    };
    Ok((side("old")?, side("new")?))
}

fn differences(
    old: Option<&Value>,
    new: Option<&Value>,
    path: &mut Vec<String>,
    all: &mut Vec<Difference>,
) {
    if old == new {
        return;
    }
    if let (Some(Value::Object(old)), Some(Value::Object(new))) = (old, new) {
        for key in keys(old, new) {
            path.push(key.to_owned());
            differences(old.get(key), new.get(key), path, all);
            path.pop();
        }
    } else {
        all.push(Difference {
            path: path.clone(),
            old: old.cloned(),
            new: new.cloned(),
        });
    }
}

fn program(
    name: &str,
    value: &Value,
    before: Option<&Value>,
    after: Option<&Value>,
    has_policy: bool,
) -> Result<Program, Incomplete> {
    let manifest = object(value)?;
    if name.trim().is_empty()
        || manifest.get("origin").and_then(Value::as_str) != Some("other")
        || manifest
            .get("program_changed_since_active")
            .is_some_and(|value| !value.is_boolean())
    {
        return Err(Incomplete::Shape);
    }
    let (old, new) = match manifest.get("entry") {
        Some(entry) => {
            let (old, new) = pair(object(entry)?, &[])?;
            if !has_policy || old != before || new != after || old == new {
                return Err(Incomplete::Contradiction);
            }
            (
                old.map(entry_of).transpose()?,
                new.map(entry_of).transpose()?,
            )
        }
        None if before == after => (None, None),
        None => return Err(Incomplete::Contradiction),
    };
    let mut old_file = None;
    let mut new_file = None;
    for (key, value) in manifest {
        if matches!(
            key.as_str(),
            "origin" | "entry" | "program_changed_since_active"
        ) {
            continue;
        }
        let path = key.strip_prefix("program:").ok_or(Incomplete::Shape)?;
        let (old, new) = pair(object(value)?, &[])?;
        if old == new || !absolute(path) {
            return Err(Incomplete::Contradiction);
        }
        take_file(&mut old_file, old, path)?;
        take_file(&mut new_file, new, path)?;
    }
    let file_only = old.is_none() && new.is_none();
    if file_only {
        // With no changed entry, the only thing covered here is a replacement
        // at the same path. A path change belongs to the settings file diff.
        let Some(old) = &old_file else {
            return Err(Incomplete::Contradiction);
        };
        let Some(new) = &new_file else {
            return Err(Incomplete::Contradiction);
        };
        if manifest
            .get("program_changed_since_active")
            .and_then(Value::as_bool)
            != Some(true)
            || old.path != new.path
            || old.raw == new.raw
            || after.is_some_and(|entry| {
                entry.get("program").and_then(Value::as_str) != Some(&new.path)
            })
            || (has_policy && after.is_none())
        {
            return Err(Incomplete::Contradiction);
        }
    } else if !file_matches(&old_file, &old) || !file_matches(&new_file, &new) {
        return Err(Incomplete::Contradiction);
    } else if old_file
        .as_ref()
        .zip(new_file.as_ref())
        .is_some_and(|(old, new)| old.path == new.path && old.raw == new.raw)
    {
        // The review describes another file only when its bytes differ.
        return Err(Incomplete::Contradiction);
    }
    let kind = match (&old, &new) {
        (None, Some(_)) => Kind::Added,
        (Some(_), None) => Kind::Removed,
        _ => Kind::Changed,
    };
    let unchecked_file = unchecked(&old, &new, &new_file);
    let other = entry_differences(before, after, &old, &new);
    Ok(Program {
        name: name.into(),
        kind,
        old,
        new,
        old_file,
        new_file,
        unchecked_file,
        other,
    })
}

fn entry_of(value: &Value) -> Result<Entry, Incomplete> {
    object(value)?;
    let entry = Entry::deserialize(value).map_err(|_| Incomplete::Shape)?;
    if !absolute(&entry.program) {
        return Err(Incomplete::Shape);
    }
    Ok(entry)
}

fn take_file(
    to: &mut Option<Executable>,
    from: Option<&Value>,
    path: &str,
) -> Result<(), Incomplete> {
    if let Some(value) = from {
        let file = Executable::deserialize(value).map_err(|_| Incomplete::Shape)?;
        if file.path != path || to.is_some() {
            return Err(Incomplete::Contradiction);
        }
        *to = Some(file);
    }
    Ok(())
}

fn file_matches(file: &Option<Executable>, entry: &Option<Entry>) -> bool {
    file.as_ref().is_none_or(|file| {
        entry
            .as_ref()
            .is_some_and(|entry| file.path == entry.program)
    })
}

fn checked(file: Option<&Executable>) -> bool {
    file.and_then(|file| file.raw.as_deref())
        .and_then(|raw| raw.strip_prefix("sha256:"))
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn unchecked(old: &Option<Entry>, new: &Option<Entry>, file: &Option<Executable>) -> bool {
    match (old, new, file) {
        (Some(_), None, _) => false,
        (_, Some(new), _) if !new.enabled => false,
        // The service reports only changes. If an already-enabled entry keeps
        // its path and has no file row, the service checked it against the
        // approved file and will check it again on apply.
        (Some(old), Some(new), None) if old.enabled && old.program == new.program => false,
        _ => !checked(file.as_ref()),
    }
}

fn entry_differences(
    before: Option<&Value>,
    after: Option<&Value>,
    old: &Option<Entry>,
    new: &Option<Entry>,
) -> Vec<Difference> {
    let empty = Object::new();
    let before = before.and_then(Value::as_object).unwrap_or(&empty);
    let after = after.and_then(Value::as_object).unwrap_or(&empty);
    keys(before, after)
        .filter_map(|key| {
            let a = before.get(key);
            let b = after.get(key);
            if a == b {
                return None;
            }
            let covered = match key {
                "program" => true,
                "args" => match (old, new) {
                    (Some(a), Some(b)) => a.args != b.args,
                    (None, Some(b)) => !b.args.is_empty(),
                    _ => true,
                },
                "env" => match (old, new) {
                    (Some(a), Some(b)) => a.env != b.env,
                    (None, Some(b)) => !b.env.is_empty(),
                    _ => true,
                },
                "enabled" => old
                    .as_ref()
                    .zip(new.as_ref())
                    .is_none_or(|(a, b)| a.enabled != b.enabled),
                "registration_channel" => match (old, new) {
                    (Some(a), Some(b)) => a.registration_channel != b.registration_channel,
                    // The default is only noteworthy in a change to an existing entry.
                    _ => true,
                },
                _ => false,
            };
            (!covered).then(|| Difference {
                path: vec![key.to_owned()],
                old: a.cloned(),
                new: b.cloned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
