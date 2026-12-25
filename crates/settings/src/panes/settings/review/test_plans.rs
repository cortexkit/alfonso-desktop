//! Plans for tests, made from the pinned replies in
//! `fixtures/config-settings-v1`: each keeps a pinned reply's envelope and
//! changes only the members a test names, so the rest stays as Subconscious
//! sent it. The pinned files themselves are never changed.

use serde_json::{Value, json};

use crate::wire::settings::{DraftKey, Level, PlanView, decode_plan};

/// A pinned plan reply whose members a test replaces.
pub struct Synthetic {
    reply: Value,
}

impl Synthetic {
    fn pinned(fixture: &str) -> Self {
        let mut envelope: Value = serde_json::from_str(fixture).unwrap();
        Self {
            reply: envelope["reply"].take(),
        }
    }

    /// The pinned Everywhere edit of `demo`'s `/limit` (`plan-edit.json`):
    /// one `write_back` entry for the module's user file.
    pub fn everywhere() -> Self {
        Self::pinned(include_str!(
            "../../../../../../fixtures/config-settings-v1/plan-edit.json"
        ))
    }

    /// The pinned workspace edit of `a`'s `/limit` in workspace `W`
    /// (`project-plan-edit.json`): one `project_file_approvals` write.
    pub fn workspace() -> Self {
        Self::pinned(include_str!(
            "../../../../../../fixtures/config-settings-v1/project-plan-edit.json"
        ))
    }

    /// The pinned map-entry add that only tightens a limit
    /// (`plan-edit-tightening-map-entry.json`).
    pub(crate) fn tightening_map_entry() -> Self {
        Self::pinned(include_str!(
            "../../../../../../fixtures/config-settings-v1/plan-edit-tightening-map-entry.json"
        ))
    }

    /// The pinned capture of project and workspace files
    /// (`project-plan-capture.json`): an adoption, not an edit.
    pub fn capture() -> Self {
        Self::pinned(include_str!(
            "../../../../../../fixtures/config-settings-v1/project-plan-capture.json"
        ))
    }

    /// The pinned project edit refused before any file is planned
    /// (`project-plan-apply-kind.json`): no write lists at all.
    pub(crate) fn refused_project() -> Self {
        Self::pinned(include_str!(
            "../../../../../../fixtures/config-settings-v1/project-plan-apply-kind.json"
        ))
    }

    /// The workspace envelope with its one file write retargeted at
    /// `level`'s file of `module`. No project-layer edit plan is pinned yet,
    /// so a project write is this synthetic one.
    pub fn scoped(module: &str, level: &Level) -> Self {
        let target = match level {
            Level::Workspace(id) => {
                json!({"layer": "workspace", "module": module, "workspace_id": id})
            }
            Level::Project(id) => json!({"layer": "project", "module": module, "project_id": id}),
            Level::User => panic!("an Everywhere edit writes the user file"),
        };
        let mut plan = Self::workspace();
        let file = plan.at("/view/plan/changeset/apply_plan/project_file_approvals/0/target");
        let kept = file.as_object().unwrap().clone();
        *file = target;
        // Keep the pinned file identity beside the target's own members.
        for (name, value) in kept {
            if !["layer", "module", "workspace_id", "project_id"].contains(&name.as_str()) {
                file[name] = value;
            }
        }
        plan
    }

    /// The plan envelope for `key`'s level: the pinned Everywhere plan with
    /// its one user-file write made over to the module, or the workspace
    /// envelope with its file write retargeted at the level's file.
    pub(crate) fn for_key(key: &DraftKey) -> Self {
        match &key.level {
            Level::User => Self::everywhere().set(
                "/apply_plan/edit_plan/write_back/0/module_id",
                json!(key.module_id),
            ),
            level => Self::scoped(&key.module_id, level),
        }
    }

    /// The member at `pointer` in the reply.
    pub fn at(&mut self, pointer: &str) -> &mut Value {
        self.reply
            .pointer_mut(pointer)
            .unwrap_or_else(|| panic!("the pinned reply has {pointer}"))
    }

    /// Put `value` at `pointer` inside the plan's changeset, replacing what
    /// is there or adding the member.
    pub fn set(mut self, pointer: &str, value: Value) -> Self {
        let (parent, name) = pointer.rsplit_once('/').unwrap();
        let parent = self.at(&format!("/view/plan/changeset{parent}"));
        match parent {
            Value::Array(items) => items[name.parse::<usize>().unwrap()] = value,
            parent => parent[name] = value,
        }
        self
    }

    /// Replace the plan's rows.
    pub fn fields(self, rows: Value) -> Self {
        self.set("/fields", rows)
    }

    /// Take a member out of the plan's changeset, as a refused or another
    /// kind of plan leaves it out.
    pub fn without(mut self, pointer: &str) -> Self {
        let (parent, name) = pointer.rsplit_once('/').unwrap();
        self.at(&format!("/view/plan/changeset{parent}"))
            .as_object_mut()
            .unwrap()
            .shift_remove(name);
        self
    }

    /// The plan as the app reads it, under `digest`.
    pub fn plan(self, digest: &str) -> PlanView {
        let mut plan = decode_plan(&serde_json::to_vec(&self.reply).unwrap()).unwrap();
        plan.digest = digest.into();
        plan
    }
}

/// One `fields` row as Subconscious writes it. `None` for a value writes
/// the absent side as a null value.
pub fn row(
    module: &str,
    project: Option<&str>,
    path: &str,
    old: (Option<Value>, &str),
    new: (Option<Value>, &str),
) -> Value {
    json!({
        "module_id": module, "project_id": project, "path": path,
        "old": {"kind": "value", "value": old.0}, "old_source": old.1,
        "new": {"kind": "value", "value": new.0}, "new_source": new.1,
        "apply": "live", "reasons": []
    })
}
