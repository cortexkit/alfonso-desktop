use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use super::{ChangedFile, PlanView, changed_files};
use crate::wire::settings::{invalid, optional};

#[derive(Deserialize)]
struct Approval {
    target: Target,
}

#[derive(Deserialize)]
struct Target {
    module: String,
    layer: String,
    root: String,
    relative_path: String,
    project_id: Option<String>,
    workspace_id: Option<String>,
}

impl Target {
    fn file(self) -> Option<ChangedFile> {
        match self.layer.as_str() {
            "project" if self.project_id.as_ref().is_some_and(|id| !id.is_empty()) => {}
            "workspace" if self.workspace_id.as_ref().is_some_and(|id| !id.is_empty()) => {}
            _ => return None,
        }
        let sep = if !self.root.starts_with('/') && self.root.contains('\\') {
            '\\'
        } else {
            '/'
        };
        let relative = &self.relative_path;
        if !absolute(&self.root)
            || relative.trim().is_empty()
            || relative.starts_with(['/', '\\'])
            || relative
                .split(['/', '\\'])
                .any(|part| matches!(part, "." | ".."))
        {
            return None;
        }
        Some(ChangedFile {
            path: format!("{}{sep}{relative}", self.root.trim_end_matches(['/', '\\'])),
            module_id: self.module,
            layer: self.layer,
            workspace_id: self.workspace_id,
            project_id: self.project_id,
            affected_projects: Vec::new(),
        })
    }
}

pub(super) fn absolute(path: &str) -> bool {
    path.starts_with('/')
        || path.starts_with("\\\\")
        || matches!(path.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
}

#[derive(Deserialize)]
struct Layer {
    module: String,
    path: String,
}

fn user_files(apply: &Value) -> Option<Vec<ChangedFile>> {
    let previous = apply.get("previous")?.as_object()?;
    let snapshot = apply.get("snapshot")?.as_object()?;
    let keys: BTreeSet<_> = previous.keys().chain(snapshot.keys()).collect();
    let mut files = Vec::new();
    for key in keys {
        let kind: Value = serde_json::from_str(key).ok()?;
        let Some(layer) = kind.get("Layer") else {
            continue;
        };
        // A missing entry isn't evidence of a removal: the capture records
        // the state of a missing file explicitly.
        if previous.get(key)? == snapshot.get(key)? {
            continue;
        }
        let Layer { module, path } = Layer::deserialize(layer).ok()?;
        files.push(ChangedFile {
            module_id: module,
            layer: "user".into(),
            path,
            workspace_id: None,
            project_id: None,
            affected_projects: Vec::new(),
        });
    }
    Some(files)
}

/// A capture can be approved only if its changed fields and file targets can
/// all be shown. Its own file list, when sent, takes precedence over snapshots.
pub fn capture_files(plan: &PlanView) -> Result<Vec<ChangedFile>, serde_json::Error> {
    let incomplete = || invalid("the settings capture does not name every changed file");
    let changes = &plan.raw["plan"]["changeset"];
    let apply = &changes["apply_plan"];
    if apply["operation"] != "change"
        || ["edit_plan", "review", "replaces_invalid_layer"]
            .iter()
            .any(|key| !apply[*key].is_null())
        || !changes["policy_changes"]
            .as_array()
            .is_some_and(Vec::is_empty)
        || !changes["launch_manifests"]
            .as_object()
            .is_some_and(serde_json::Map::is_empty)
    {
        return Err(incomplete());
    }
    settings_files(plan, false)
}

/// Once the daemon settings file has its own complete review, the same
/// ordinary-file checks still apply to every other setting in the plan.
pub(super) fn settings_files(
    plan: &PlanView,
    allow_no_settings: bool,
) -> Result<Vec<ChangedFile>, serde_json::Error> {
    let incomplete = || invalid("the settings capture does not name every changed file");
    let apply = &plan.raw["plan"]["changeset"]["apply_plan"];
    let approvals: Vec<Approval> = optional(apply, "project_file_approvals")?.unwrap_or_default();
    let targets = approvals
        .into_iter()
        .map(|approval| approval.target.file().ok_or_else(incomplete))
        .collect::<Result<Vec<_>, _>>()?;
    let mut files = if let Some(mut files) = changed_files(plan)? {
        let mut matched = BTreeSet::new();
        for target in &targets {
            let (at, file) = files
                .iter_mut()
                .enumerate()
                .find(|(at, file)| {
                    !matched.contains(at)
                        && file.module_id == target.module_id
                        && file.layer == target.layer
                        && file.path == target.path
                        && file.workspace_id == target.workspace_id
                        && (file.project_id.is_none() || file.project_id == target.project_id)
                })
                .ok_or_else(incomplete)?;
            matched.insert(at);
            if file.project_id.is_none() {
                file.project_id.clone_from(&target.project_id);
            }
        }
        files
    } else if allow_no_settings
        && plan.fields.is_empty()
        && targets.is_empty()
        && apply.get("previous").is_none()
        && apply.get("snapshot").is_none()
    {
        Vec::new()
    } else {
        let mut files = user_files(apply).ok_or_else(incomplete)?;
        files.extend(targets);
        files
    };
    for file in &mut files {
        if file.layer == "project" && file.project_id.is_none() {
            let [project] = file.affected_projects.as_slice() else {
                return Err(incomplete());
            };
            file.project_id = Some(project.clone());
        }
        if !absolute(&file.path)
            || file.module_id.trim().is_empty()
            || !matches!(file.layer.as_str(), "user" | "workspace" | "project")
        {
            return Err(incomplete());
        }
    }
    for field in &plan.fields {
        if field.path.is_empty()
            || !files.iter().any(|file| {
                file.module_id == field.module_id
                    && match field.project_id.as_deref() {
                        None => file.layer == "user",
                        Some(project) => {
                            file.project_id.as_deref() == Some(project)
                                || file.affected_projects.iter().any(|id| id == project)
                                || (file.layer == "workspace" && file.affected_projects.is_empty())
                                || (file.layer == "user"
                                    && field.new_source.as_deref() == Some("user"))
                        }
                    }
            })
        {
            return Err(incomplete());
        }
    }
    Ok(files)
}

#[derive(Deserialize)]
pub struct SkippedFile {
    pub module_id: String,
    pub project_id: Option<String>,
    pub path: String,
    pub code: String,
}

pub fn skipped_files(plan: &PlanView) -> Vec<SkippedFile> {
    plan.raw["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| SkippedFile::deserialize(row).ok())
        .collect()
}
