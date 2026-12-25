//! Magic Context's declared settings with the bundled memory packs installed
//! (tag `mc-settings-tasks-v2`, pinned in `fixtures/mc-settings-tasks-v2`).
//! The Dreamer group holds one named row per installed task, in schema order;
//! its closed task group has no control or draft edit for any other kind.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::super::editing::known_field;
use super::super::forms::{self, Form, Position};
use super::super::levels::{Half, Reads, test_data};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, EditAction, Field, Level, Schema, decode_schema};

const MODULE: &str = "magic-context";
const TASKS: &str = "/dreamer/tasks";
const EXPECTED: [(&str, &str); 10] = [
    ("classify-memories", "Memory classification"),
    ("compress-cues", "Memory cue compression"),
    ("curate", "Memory curation"),
    ("curate-workspace", "Workspace memory curation"),
    ("keeper", "Memory keeper"),
    ("lift-workspace", "Workspace memory promotion"),
    ("maintain-docs", "Documentation maintenance"),
    ("reflect-events", "Recurring mistake review"),
    ("refresh-primers", "Primer refresh"),
    ("review-user-memories", "User memory review"),
];
const RETIRED: [&str; 3] = ["map-memories", "verify", "verify-broad"];

/// The pinned raw schema, before the reply envelope around it.
fn raw() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/mc-settings-tasks-v2/settings-schema.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// The pinned schema in the envelope `config.schema` answers with.
fn schema() -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "mc-settings-tasks-v2", "schema": raw()
        }))
        .unwrap(),
    )
    .unwrap_or_else(|error| panic!("the pinned schema does not decode: {error}"))
}

fn field<'a>(schema: &'a Schema, path: &str) -> &'a Field {
    known_field(schema, path).unwrap_or_else(|| panic!("no setting at {path}"))
}

/// An Everywhere draft with the pinned schema and both halves of its first
/// settings read answered, ready for the same form staging the window calls.
fn everywhere() -> (SettingsState, DraftKey) {
    let mut state = SettingsState::default();
    state.schemas.insert(MODULE.into(), Ok(schema()));
    let key = DraftKey::new(MODULE, Level::User);
    let mut reads = Reads::default();
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let shown = test_data::show(&read, Half::Shown, 7, json!({}), json!({}));
    let above = test_data::show(&read, Half::Above, 7, json!({}), json!({}));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    (state, key)
}

#[test]
fn mc_tasks_v2_schema_decodes_every_installed_task_in_schema_order() {
    let schema = schema();
    let tasks = field(&schema, TASKS);
    assert_eq!(tasks.title.as_deref(), Some("Maintenance task schedules"));
    assert_eq!(forms::form(tasks, Position::Row), Form::Object);
    assert!(tasks.pattern_properties.is_empty());
    assert!(tasks.additional_properties.is_none());
    let declaration = raw();
    let declaration = declaration
        .pointer("/properties/dreamer/properties/tasks")
        .unwrap();
    assert_eq!(declaration["unevaluatedProperties"], json!(false));
    assert!(declaration.get("patternProperties").is_none());
    assert!(declaration.get("additionalProperties").is_none());

    let actual: Vec<(&str, &str)> = tasks
        .children
        .iter()
        .map(|task| {
            (
                task.pointer.strip_prefix("/dreamer/tasks/").unwrap(),
                task.title.as_deref().unwrap(),
            )
        })
        .collect();
    assert_eq!(actual, EXPECTED);
    for (kind, title) in EXPECTED {
        let path = format!("{TASKS}/{kind}");
        let task = field(&schema, &path);
        assert_eq!(task.title.as_deref(), Some(title));
        assert_eq!(forms::form(task, Position::Row), Form::Object);
        assert_eq!(
            field(&schema, &format!("{path}/schedule")).kind,
            crate::wire::settings::FieldKind::String
        );
    }
}

#[test]
fn mc_tasks_v2_closed_group_refuses_an_unknown_task_in_a_draft() {
    let (mut state, key) = everywhere();
    let unknown = format!("{TASKS}/retired-task/schedule");
    assert!(
        known_field(state.schemas[MODULE].as_ref().unwrap(), &unknown).is_none(),
        "an unknown task has no field to edit"
    );
    let mut forms = state.draft_forms(&key).unwrap();
    assert!(!forms.stage(&unknown, EditAction::Set(json!("0 1 * * *"))));
    assert!(forms.draft().held().is_empty());
    assert!(forms.draft().issues().is_empty());

    let known = format!("{TASKS}/curate/schedule");
    assert!(forms.stage(&known, EditAction::Set(json!("15 6 * * *"))));
    assert_eq!(forms.draft().held().len(), 1);
    assert_eq!(forms.draft().held()[0].path, known);
}

#[test]
fn mc_tasks_v2_retired_tasks_have_no_fields() {
    let schema = schema();
    let tasks = field(&schema, TASKS);
    for kind in RETIRED {
        let path = format!("{TASKS}/{kind}");
        assert!(known_field(&schema, &path).is_none(), "{path} decodes");
        assert!(
            tasks.children.iter().all(|task| task.pointer != path),
            "{path} has a row"
        );
        assert!(
            known_field(&schema, &format!("{path}/schedule")).is_none(),
            "{path}/schedule decodes"
        );
    }
}
