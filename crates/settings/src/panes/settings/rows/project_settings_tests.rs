//! Magic Context's settings schema with per-project maintenance (the tag
//! `mc-settings-project-v1`, pinned in
//! `fixtures/settings-census/magic-context-project-v1`), read the way the
//! settings pages read it: the stack-wide choice of which projects get
//! nightly maintenance, the map of each project's own maintenance settings
//! keyed by project id, and a saved file that still holds the two settings
//! the schema dropped (`/dreamer/projects` and `/dreamer/branches`).
//!
//! The words each check meets are printed as well as asserted, so a run
//! with `--nocapture` records exactly what the page says.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::super::depth::{self, Depth};
use super::super::editing::{AddRefusal, ListEdit, known_field};
use super::super::forms::{self, Form, Position, Scalar};
use super::super::levels::{Half, Reads, test_data};
use super::super::{form_sections, words};
use super::*;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{
    DraftKey, EditAction, Field, Level, Schema, decode_schema, plan_request,
};

const MODULE: &str = "magic-context";
const DEFAULT_CHOICE: &str = "/dreamer/maintenance_default";
const PROJECTS: &str = "/dreamer/project_settings";
const PROJECT: &str = "pj-0123456789abcdef";
const ENTRY: &str = "/dreamer/project_settings/pj-0123456789abcdef";
const MAINTENANCE: &str = "/dreamer/project_settings/pj-0123456789abcdef/maintenance";
const BRANCHES: &str = "/dreamer/project_settings/pj-0123456789abcdef/branches";

/// The pinned schema as `config.schema` answers it: the raw schema in the
/// reply's envelope.
fn schema() -> Schema {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/settings-census/magic-context-project-v1/settings-schema.json");
    let raw: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "mc-settings-project-v1", "schema": raw
        }))
        .unwrap(),
    )
    .unwrap_or_else(|error| panic!("the pinned schema does not decode: {error}"))
}

fn field<'a>(schema: &'a Schema, path: &str) -> &'a Field {
    known_field(schema, path).unwrap_or_else(|| panic!("no setting at {path}"))
}

/// The user file as saved before Magic Context's startup converter runs:
/// one project's maintenance on with its `main` branch, and, unless
/// `converted`, the two settings the schema no longer declares.
fn user_document(converted: bool) -> Value {
    let mut dreamer = json!({
        "project_settings": {PROJECT: {"maintenance": "on", "branches": ["main"]}}
    });
    if !converted {
        dreamer["projects"] = json!({"kind": "listed", "projects": [PROJECT]});
        dreamer["branches"] = json!({PROJECT: ["main"]});
    }
    json!({ "dreamer": dreamer })
}

/// The module's defaults for the two settings, as its default layer holds
/// them.
fn defaults() -> Value {
    json!({"dreamer": {"maintenance_default": "all", "project_settings": {}}})
}

/// Everywhere's page of the module read through `user`, with a source for
/// each key of the map and none for the map itself, as the daemon answers.
fn everywhere(user: Value) -> (SettingsState, Reads, DraftKey) {
    let schema = schema();
    let mut state = SettingsState::default();
    state.schemas.insert(MODULE.into(), Ok(schema));
    let mut reads = Reads::default();
    let key = DraftKey::new(MODULE, Level::User);
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let mut effective = defaults();
    if let Some(entries) = user.pointer(PROJECTS) {
        effective["dreamer"]["project_settings"] = entries.clone();
    }
    for old in ["projects", "branches"] {
        if let Some(value) = user["dreamer"].get(old) {
            effective["dreamer"][old] = value.clone();
        }
    }
    let mut sources = json!({ DEFAULT_CHOICE: "default" });
    for name in user
        .pointer(PROJECTS)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|map| map.keys())
    {
        sources[format!("{PROJECTS}/{name}")] = json!("user");
    }
    let mut shown = test_data::show(&read, Half::Shown, 7, effective.clone(), sources);
    test_data::layer(&mut shown, "default", None, None, defaults());
    test_data::layer(&mut shown, "user", None, None, user);
    let above = test_data::show(&read, Half::Above, 7, defaults(), json!({}));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    (state, reads, key)
}

fn edits(state: &SettingsState, key: &DraftKey) -> Value {
    plan_request(state.drafts[key].held(), std::collections::BTreeMap::new())["edits"].clone()
}

#[test]
fn mc_project_settings_schema_decodes_without_the_dropped_settings() {
    let schema = schema();
    for path in [DEFAULT_CHOICE, PROJECTS] {
        field(&schema, path);
    }
    for gone in ["/dreamer/projects", "/dreamer/branches"] {
        assert!(
            known_field(&schema, gone).is_none(),
            "{gone} is still declared"
        );
    }
    let projects = field(&schema, PROJECTS);
    assert!(
        !projects.annotations.contains_key("x-ck-key-kind"),
        "no key kind is declared for project ids yet"
    );
    eprintln!("decoded: {} top-level settings", schema.fields.len());
}

/// The stack page (Everywhere) shows which projects get maintenance as a
/// choice between two titled values, under Advanced.
#[test]
fn mc_project_settings_stack_choice_is_two_titled_values() {
    let schema = schema();
    let sections = form_sections(&schema.fields);
    let section = sections
        .iter()
        .find(|section| section.fields.iter().any(|f| f.pointer == DEFAULT_CHOICE))
        .expect("a page shows the stack-wide choice");
    let choice = field(&schema, DEFAULT_CHOICE);
    assert_eq!(
        forms::form(choice, Position::Row),
        Form::Scalar(Scalar::Menu)
    );
    assert_eq!(choice.choices, [json!("all"), json!("listed")]);
    let labels: Vec<String> = choice
        .choices
        .iter()
        .map(|value| choice_label(choice, value))
        .collect();
    assert_eq!(
        labels,
        ["Every project with chats", "Only projects switched on"]
    );
    assert_eq!(
        choice.title.as_deref(),
        Some("Nightly maintenance for projects")
    );
    assert_eq!(choice.default, Some(json!("all")));
    assert_eq!(choice.layers, ["user"]);
    let level = depth::first_shown(choice, depth::section_level(section));
    assert_eq!(level, Depth::Advanced);
    assert!(only_everywhere(
        &schema,
        &Level::Project("P".into()),
        DEFAULT_CHOICE
    ));
    eprintln!(
        "stack choice: page {:?}, title {:?}, labels {labels:?}, descriptions {:?}, \
         description {:?}, shows from {:?}",
        section.key,
        choice.title,
        choice.choice_descriptions,
        description(choice),
        level.name()
    );
}

/// The per-project settings are a map keyed by project id: each entry
/// folds open to a three-way maintenance choice and a list of branches.
#[test]
fn mc_project_settings_map_is_keyed_by_project_id() {
    let schema = schema();
    let projects = field(&schema, PROJECTS);
    let Form::Map(map) = forms::form(projects, Position::Row) else {
        panic!("{PROJECTS} is not a map");
    };
    assert_eq!(map.key_pattern, Some("^pj-[0-9a-f]{16}$"));
    assert!(
        !map.model_keys,
        "Add offers a name box, not the model sheet"
    );
    assert_eq!(map.table, None);
    assert_eq!(map.entry(), Form::Object);
    assert!(opens_page(projects));
    assert!(map.accepts_key(PROJECT));
    assert!(!map.accepts_key("pj-0123456789ABCDEF"));
    assert!(!map.accepts_key("my-project"));
    let members: Vec<(&str, Form<'_>)> = map
        .value
        .children
        .iter()
        .map(|member| (member.pointer.as_str(), forms::form(member, Position::Row)))
        .collect();
    assert_eq!(
        members,
        [
            ("/maintenance", Form::Scalar(Scalar::Menu)),
            ("/branches", Form::List(Scalar::Text))
        ]
    );
    let maintenance = &map.value.children[0];
    let labels: Vec<String> = maintenance
        .choices
        .iter()
        .map(|value| choice_label(maintenance, value))
        .collect();
    assert_eq!(labels, ["Follow the stack setting", "On", "Off"]);
    let projects_level = depth::level_at(&schema, PROJECTS);
    assert_eq!(projects_level, Some(Depth::Advanced));
    assert_eq!(owner_page(&schema, MAINTENANCE), Some(PROJECTS));
    assert_eq!(owner_page(&schema, BRANCHES), Some(BRANCHES));
    assert!(only_everywhere(
        &schema,
        &Level::Project("P".into()),
        PROJECTS
    ));
    eprintln!(
        "map: title {:?}, description {:?}, entry title {:?}, members {:?}, \
         maintenance labels {labels:?}, branches title {:?}",
        projects.title,
        description(projects),
        map.value.title,
        members,
        map.value.children[1].title
    );
}

/// The saved entry shows its maintenance choice and its branches, and can
/// be changed and taken out; each change is one edit of the user file.
#[test]
fn mc_project_settings_existing_entry_reads_changes_and_removes() {
    let (mut state, reads, key) = everywhere(user_document(true));
    let schema = schema();
    let template = match forms::form(field(&schema, PROJECTS), Position::Row) {
        Form::Map(map) => map.value.clone(),
        _ => unreachable!(),
    };
    {
        let rows = LevelRows::new(&state, &reads, &key, &[]).unwrap();
        let map_value = rows.value(PROJECTS);
        let summary = count_summary(field(&schema, PROJECTS), map_value.as_ref());
        assert_eq!(summary, "1 key");
        let entry = rows.line(&template, ENTRY, RowRole::Entry, "Magic Context");
        assert!(entry.remove, "the entry set here can be taken out");
        let maintenance = rows.line(
            &template.children[0],
            MAINTENANCE,
            RowRole::Field(Position::Row),
            "Magic Context",
        );
        assert_eq!(maintenance.preview, Preview::Value(Some(json!("on"))));
        let shown = choice_label(&template.children[0], &json!("on"));
        assert_eq!(shown, "On");
        let branches = rows.value(BRANCHES);
        assert_eq!(branches, Some(json!(["main"])));
        let branch_words = count_summary(&template.children[1], branches.as_ref());
        assert_eq!(branch_words, "main");
        let default_choice = rows.line(
            field(&schema, DEFAULT_CHOICE),
            DEFAULT_CHOICE,
            RowRole::Field(Position::Row),
            "Magic Context",
        );
        eprintln!(
            "entry: map row {summary:?}; maintenance {shown:?} tagged {:?}; branches \
             {branch_words:?}; stack choice tagged {:?}",
            maintenance.tag.as_ref().map(Tag::words),
            default_choice.tag.as_ref().map(Tag::words)
        );
    }

    let mut forms = state.draft_forms(&key).unwrap();
    assert!(forms.stage(MAINTENANCE, EditAction::Set(json!("off"))));
    assert!(forms.list_edit(BRANCHES, ListEdit::Append(json!("release"))));
    assert!(
        forms.draft().issues().is_empty(),
        "{:?}",
        forms.draft().issues()
    );
    assert_eq!(
        edits(&state, &key),
        json!([
            {"layer":"user", "module_id":MODULE, "path":MAINTENANCE, "set":"off"},
            {"layer":"user", "module_id":MODULE, "path":BRANCHES, "set":["main","release"]}
        ])
    );

    let mut forms = state.draft_forms(&key).unwrap();
    assert!(forms.stage(ENTRY, EditAction::Remove));
    assert!(forms.draft().issues().is_empty());
    assert_eq!(forms.preview(ENTRY), None);
    assert_eq!(
        edits(&state, &key),
        json!([{"layer":"user", "module_id":MODULE, "path":ENTRY, "remove":true}])
    );
}

/// Add offers a name box. A name that breaks the project id pattern is
/// refused before anything reaches the plan, in words that show a held
/// key; one that fits adds an entry at the module's defaults.
#[test]
fn mc_project_settings_add_checks_the_project_id_before_the_plan() {
    let (mut state, _reads, key) = everywhere(user_document(true));
    let mut forms = state.draft_forms(&key).unwrap();
    let mut refusals = Vec::new();
    for name in ["my-project", "pj-0123456789ABCDEF", "pj-123", "", PROJECT] {
        let refusal = forms.add_key(PROJECTS, name).unwrap_err();
        refusals.push((name, refusal.reason(name)));
    }
    assert!(
        forms.draft().held().is_empty(),
        "a refused name reaches no plan"
    );
    let pattern = "This setting doesn't take that name. Names look like pj-0123456789abcdef.";
    assert_eq!(
        refusals,
        [
            ("my-project", Some(pattern.to_owned())),
            ("pj-0123456789ABCDEF", Some(pattern.to_owned())),
            ("pj-123", Some(pattern.to_owned())),
            ("", Some(words::EMPTY_NAME.to_owned())),
            (PROJECT, Some(words::duplicate_name(PROJECT))),
        ]
    );
    assert_eq!(
        forms.add_key(PROJECTS, "my-project"),
        Err(AddRefusal::Pattern(pattern.into()))
    );
    let added = forms.add_key(PROJECTS, "pj-fedcba9876543210").unwrap();
    assert_eq!(added, "/dreamer/project_settings/pj-fedcba9876543210");
    assert!(forms.draft().issues().is_empty());
    let held = edits(&state, &key);
    eprintln!("add: refusals {refusals:?}; added {held}");
    assert_eq!(held[0]["path"], json!(added));
    assert!(held[0].get("set").is_some_and(Value::is_object));

    // With no key held, a refused name has no example to show.
    let (mut state, _reads, key) = everywhere(json!({}));
    let mut forms = state.draft_forms(&key).unwrap();
    let refusal = forms.add_key(PROJECTS, "my-project").unwrap_err();
    assert_eq!(
        refusal.reason("my-project").as_deref(),
        Some(words::NAME_PATTERN)
    );
}

/// A saved user file that still holds `/dreamer/projects` and
/// `/dreamer/branches` reads: no row shows them, the declared rows read as
/// they would without them, and a change elsewhere sends only itself.
#[test]
fn mc_project_settings_old_keys_in_the_saved_file_read_cleanly() {
    let (mut state, reads, key) = everywhere(user_document(false));
    let schema = schema();
    let rows_shown: Vec<&str> = form_sections(&schema.fields)
        .iter()
        .flat_map(|section| section.fields.iter().map(|f| f.pointer.as_str()))
        .collect();
    for gone in ["/dreamer/projects", "/dreamer/branches"] {
        assert!(!rows_shown.contains(&gone), "{gone} has a row");
    }
    let template = match forms::form(field(&schema, PROJECTS), Position::Row) {
        Form::Map(map) => map.value.clone(),
        _ => unreachable!(),
    };
    {
        let rows = LevelRows::new(&state, &reads, &key, &[]).unwrap();
        let maintenance = rows.line(
            &template.children[0],
            MAINTENANCE,
            RowRole::Field(Position::Row),
            "Magic Context",
        );
        assert_eq!(maintenance.preview, Preview::Value(Some(json!("on"))));
        assert!(maintenance.tag.as_ref().is_some_and(Tag::usable));
        let choice = rows.line(
            field(&schema, DEFAULT_CHOICE),
            DEFAULT_CHOICE,
            RowRole::Field(Position::Row),
            "Magic Context",
        );
        assert!(choice.tag.as_ref().is_some_and(Tag::usable));
        eprintln!(
            "old keys: maintenance tagged {:?}, stack choice tagged {:?}, hidden {:?}",
            maintenance.tag.as_ref().map(Tag::words),
            choice.tag.as_ref().map(Tag::words),
            rows.hidden()
        );
    }
    let mut forms = state.draft_forms(&key).unwrap();
    assert!(forms.stage(DEFAULT_CHOICE, EditAction::Set(json!("listed"))));
    assert!(forms.stage(MAINTENANCE, EditAction::Set(json!("follow"))));
    assert!(
        forms.draft().issues().is_empty(),
        "{:?}",
        forms.draft().issues()
    );
    assert_eq!(
        edits(&state, &key),
        json!([
            {"layer":"user", "module_id":MODULE, "path":DEFAULT_CHOICE, "set":"listed"},
            {"layer":"user", "module_id":MODULE, "path":MAINTENANCE, "set":"follow"}
        ])
    );
}
