//! Admission for the voice dialog's one personal settings edit.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::wire::settings::{Edit, EditAction, PlanView, Schema, Show, digest};

pub const MODULE: &str = "colliculus";
pub const PATH: &str = "/local_speech_model";
const NAME: &str = "local_speech_model";

/// A choice read from this computer, not from any project or workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub generation: u64,
    pub schema_digest: String,
    pub selected: String,
    pub pending: bool,
    choices: BTreeSet<String>,
    user_document: serde_json::Map<String, Value>,
    old: Option<String>,
    source: Option<String>,
    schema: Value,
}

impl Saved {
    pub fn read(schema: &Schema, show: &Show) -> Option<Self> {
        if schema.module_id != MODULE
            || show.module_id != MODULE
            || show.project_id.is_some()
            || show.through.as_deref() != Some("user")
            || show.file_error.is_some()
            || !show.effective.is_object()
            || schema.schema_digest.is_empty()
        {
            return None;
        }
        // The unified picker owns the choice when it is present. The
        // download dialog must not also write a hidden local preference.
        if schema
            .raw
            .pointer("/properties/voice_message_model")
            .is_some()
        {
            return None;
        }
        let declaration = schema.raw.pointer("/properties/local_speech_model")?;
        let layers = declaration
            .get("x-ck-layers")
            .or(schema.raw.get("x-ck-layers"));
        let apply = declaration
            .get("x-ck-apply")
            .or(schema.raw.get("x-ck-apply"));
        if declaration["type"] != "string"
            || apply.and_then(Value::as_str) != Some("live")
            || layers.is_some_and(|layers| {
                !layers
                    .as_array()
                    .is_some_and(|layers| layers.iter().any(|layer| layer == "user"))
            })
        {
            return None;
        }
        let mut choices = BTreeSet::new();
        for branch in declaration["oneOf"].as_array()? {
            let id = branch["const"].as_str().filter(|id| !id.is_empty())?;
            if !choices.insert(id.to_owned()) {
                return None;
            }
        }
        let default = declaration["default"]
            .as_str()
            .filter(|id| choices.contains(*id))?;
        let mut personal = show.layers.iter().filter(|layer| layer.layer == "user");
        let user_document = if let Some(layer) = personal.next() {
            if personal.next().is_some()
                || layer.workspace_id.is_some()
                || layer.project_id.is_some()
            {
                return None;
            }
            layer.document.as_object()?.clone()
        } else {
            serde_json::Map::new()
        };
        let user = string(user_document.get(NAME))?;
        let old = string(show.value_at(PATH))?;
        let source = show.source_of(PATH);
        let reported_user = old.as_deref().filter(|_| source == Some("user"));
        if user.as_deref() != reported_user
            || user.as_ref().is_some_and(|id| !choices.contains(id))
            || (source == Some("default") && old.as_deref() != Some(default))
            || !matches!(source, None | Some("default" | "fleet" | "user"))
            || source.is_some() != old.is_some()
        {
            return None;
        }
        Some(Self {
            generation: show.base_generation,
            schema_digest: schema.schema_digest.clone(),
            selected: user.as_deref().unwrap_or(default).to_owned(),
            pending: show.pending_plan.is_some(),
            choices,
            user_document,
            old,
            source: source.map(str::to_owned),
            schema: schema.raw.clone(),
        })
    }

    pub fn offers(&self, id: &str) -> bool {
        self.choices.contains(id)
    }

    pub fn edit(&self, id: &str) -> Option<Edit> {
        (!self.pending && self.selected != id && self.offers(id)).then(|| Edit {
            module_id: MODULE.to_owned(),
            layer: "user".to_owned(),
            path: PATH.to_owned(),
            workspace_id: None,
            project_id: None,
            action: EditAction::Set(json!(id)),
        })
    }

    pub fn bases(&self) -> BTreeMap<String, u64> {
        BTreeMap::from([(MODULE.to_owned(), self.generation)])
    }

    /// Do not infer the user file from the field's label. The daemon says
    /// which file the plan writes, and includes its previous and new contents.
    pub fn admits(&self, id: &str, plan: &PlanView) -> bool {
        let [field] = plan.fields.as_slice() else {
            return false;
        };
        self.edit(id).is_some()
            && digest(&plan.digest).is_ok()
            && !plan.nothing_to_approve
            && plan.waiting_modules.is_empty()
            && plan.refusals.is_empty()
            && field.module_id == MODULE
            && field.path == PATH
            && field.project_id.is_none()
            && field.apply == "live"
            && field.old.as_ref().and_then(Value::as_str) == self.old.as_deref()
            && field.old_source == self.source
            && field.new.as_ref().and_then(Value::as_str) == Some(id)
            && field.new_source.as_deref() == Some("user")
            && plan.transitions.iter().all(|transition| {
                transition.module_id == MODULE
                    && transition.transition == "live"
                    && !transition.waits_for_daemon_restart
                    && !transition.waits_for_next_start
            })
            && self.writes_only_choice(id, &plan.raw)
    }

    fn writes_only_choice(&self, id: &str, raw: &Value) -> bool {
        let change = &raw["plan"]["changeset"];
        let apply = &change["apply_plan"];
        let Some([file]) = apply
            .pointer("/edit_plan/write_back")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        else {
            return false;
        };
        let Some(path) = file["path"].as_str().filter(|path| !path.is_empty()) else {
            return false;
        };
        let Some(candidate) = file["candidate_digest"].as_str() else {
            return false;
        };
        let Some(expected) = file.get("expected") else {
            return false;
        };
        let known_file_state = match expected["state"].as_str() {
            Some("absent") => true,
            Some("present") => expected["digest"]
                .as_str()
                .is_some_and(|text| digest(text).is_ok()),
            _ => false,
        };
        let Some((before, after)) = apply["previous"]
            .as_object()
            .zip(apply["snapshot"].as_object())
        else {
            return false;
        };
        let layer = json!({"Layer": {"module": MODULE, "path": path}}).to_string();
        let declaration = json!({"Declaration": MODULE}).to_string();
        let declared = apply["snapshot"][&declaration].pointer("/value/value/value");
        let Some(mut document) = before.get(&layer).and_then(document) else {
            return false;
        };
        if document != self.user_document {
            return false;
        }
        document.insert(NAME.to_owned(), json!(id));
        file["module_id"] == MODULE
            && digest(candidate).is_ok()
            && known_file_state
            && before[&layer].pointer("/value/state") == Some(expected)
            && declared.is_some_and(|declared| {
                declared["user_file"] == path && declared["schema"] == self.schema
            })
            && after.get(&layer).and_then(self::document) == Some(document)
            && before.len() == after.len()
            && before
                .iter()
                .all(|(key, value)| key == &layer || after.get(key) == Some(value))
            && empty(&change["affected_projects"])
            && empty(&change["launch_manifests"])
            && empty(&change["policy_changes"])
            && empty(&apply["project_file_approvals"])
            && apply["operation"] == "change"
            && apply["rollback_to"].is_null()
    }
}

fn string(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None => Some(None),
        Some(value) => value.as_str().map(|value| Some(value.to_owned())),
    }
}

fn document(row: &Value) -> Option<serde_json::Map<String, Value>> {
    row.pointer("/value/value/value")?.as_object().cloned()
}

fn empty(value: &Value) -> bool {
    value.is_null()
        || value.as_array().is_some_and(Vec::is_empty)
        || value.as_object().is_some_and(serde_json::Map::is_empty)
}

#[cfg(test)]
mod tests;
