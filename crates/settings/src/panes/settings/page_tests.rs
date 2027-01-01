//! What Settings' pages say about modules, their settings and the project
//! files Subconscious refused: the titles, the list of modules, a choice's
//! names, empty lists, numbers, and the refused-file notice.

use serde_json::{Value, json};

use super::forms::{self, Form, Position, Scalar};
use super::rows::{choice_label, number_text, spoken_value};
use super::*;
use crate::wire::settings::{FieldKind, Level, WatchEvent, decode_modules, decode_schema};

fn schema(id: &str, properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": id, "schema_digest": "test",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn field(declaration: Value) -> Field {
    schema("demo", json!({"setting": declaration}))
        .fields
        .remove(0)
}

fn catalog(modules: Value) -> ModuleNames {
    ModuleNames::from_catalog(
        &serde_json::from_value(json!({"generation": 1, "modules": modules})).unwrap(),
    )
}

/// The list, heading and command use the same registered name whether the
/// settings declaration gives an older title or no title at all.
#[test]
fn a_module_is_titled_by_the_catalog_then_its_declaration_then_its_id() {
    let modules = decode_modules(
        br#"{"stamped": true, "modules": [
            {"module_id": "aft", "display_name": "AFT configuration", "status": "adopted", "gated": true},
            {"module_id": "plexus", "status": "adopted", "gated": true},
            {"module_id": "thalamus-harness", "status": "adopted", "gated": true}
        ]}"#,
    )
    .unwrap();
    let toolkit = &modules.modules[0];
    assert_eq!(
        module_title(toolkit, &ModuleNames::default()),
        "AFT configuration"
    );
    let unnamed = catalog(json!([
        {"module_id": "aft", "display_name": "  ", "roles": [], "control_ops": []}
    ]));
    assert_eq!(module_title(toolkit, &unnamed), "AFT configuration");
    let names = catalog(json!([
        {"module_id": "aft", "display_name": "Agent Foundational Toolkit", "roles": [], "control_ops": []},
        {"module_id": "plexus", "display_name": "Service Connections", "roles": [], "control_ops": []},
        {"module_id": "thalamus-harness", "roles": [], "control_ops": []}
    ]));
    assert_eq!(
        module_command(toolkit, &names),
        "Settings: Agent Foundational Toolkit"
    );
    let titles: Vec<String> = modules
        .modules
        .iter()
        .map(|row| module_title(row, &names))
        .collect();
    assert_eq!(
        titles,
        [
            "Agent Foundational Toolkit",
            "Service Connections",
            "Thalamus harness"
        ]
    );
    let state = SettingsState {
        modules: Some(Ok(modules)),
        ..SettingsState::default()
    };
    let listed: Vec<String> = form_navigation(&state, &names, false)
        .into_iter()
        .map(|page| page.label)
        .collect();
    assert_eq!(listed, titles);
    let ordered = ordered_modules(&state, &names);
    assert_eq!(
        ordered
            .iter()
            .map(|module| module.title.as_str())
            .collect::<Vec<_>>(),
        titles
    );
}

/// The modules in the list down the left: readable-name order, ungated
/// modules kept (their page says they aren't managed here yet), and a
/// module whose schema reads with no settings left out, since its page
/// would have nothing to show. A module not read yet stays listed.
#[test]
fn listed_modules_follow_their_titles_and_leave_out_modules_without_settings() {
    let modules = decode_modules(
        br#"{"stamped": true, "modules": [
            {"module_id": "alpha", "display_name": "Zed", "status": "adopted", "gated": true, "approved_generation": 0},
            {"module_id": "broca", "status": "adopted", "gated": true, "approved_generation": 3},
            {"module_id": "engram", "display_name": "Backup and Restore", "status": "pending_proposal", "gated": true},
            {"module_id": "inspect", "display_name": "Inspect", "status": "adopted", "gated": true},
            {"module_id": "callosum", "display_name": "Connected Devices", "status": "ungated", "gated": false}
        ]}"#,
    )
    .unwrap();
    let mut state = SettingsState {
        modules: Some(Ok(modules)),
        ..SettingsState::default()
    };
    state
        .schemas
        .insert("inspect".into(), Ok(schema("inspect", json!({}))));
    state.schemas.insert(
        "alpha".into(),
        Ok(schema("alpha", json!({"one": {"type": "string"}}))),
    );
    let names = ModuleNames::default();
    let ordered: Vec<String> = ordered_modules(&state, &names)
        .into_iter()
        .map(|module| module.title)
        .collect();
    assert_eq!(
        ordered,
        ["Backup and Restore", "Broca", "Connected Devices", "Zed"]
    );
    let titles: Vec<String> = form_navigation(&state, &names, false)
        .into_iter()
        .map(|page| page.label)
        .collect();
    assert_eq!(titles, ordered, "the same order as the list down the left");
}

#[test]
fn settings_restart_keeps_entries_until_the_supervisor_no_longer_lists_them() {
    let full = decode_modules(
        br#"{"stamped": true, "modules": [
        {"module_id": "third", "display_name": "Zulu", "status": "adopted", "gated": true},
        {"module_id": "second", "display_name": "Old name", "status": "adopted", "gated": true},
        {"module_id": "first", "display_name": "Alpha", "status": "adopted", "gated": true}
    ]}"#,
    )
    .unwrap();
    let mut missing = full.clone();
    missing.modules.retain(|row| row.module_id != "second");
    let known = |id: &str| ["first", "second", "third"].contains(&id);
    let mut state = SettingsState::default();
    let names = catalog(json!([
        {"module_id": "second", "display_name": "Bravo", "roles": [], "control_ops": []}
    ]));
    let no_names = ModuleNames::default();
    let titles = |state: &SettingsState, names: &ModuleNames| {
        ordered_modules(state, names)
            .into_iter()
            .map(|entry| entry.title)
            .collect::<Vec<_>>()
    };

    state::take_watch(&mut state, WatchEvent::Resync(full.clone()));
    remember_modules(&mut state, &names, known);
    assert_eq!(titles(&state, &names), ["Alpha", "Bravo", "Zulu"]);

    state::take_watch(&mut state, WatchEvent::Resync(missing));
    remember_modules(&mut state, &no_names, known);
    assert_eq!(titles(&state, &no_names), ["Alpha", "Bravo", "Zulu"]);
    assert!(module_row(&state, "second").is_none());

    remember_modules(&mut state, &no_names, |id| id != "second");
    assert_eq!(titles(&state, &no_names), ["Alpha", "Zulu"]);
    assert!(displayed_module(&state, &no_names, "second").is_none());

    state::take_watch(&mut state, WatchEvent::Resync(full));
    remember_modules(&mut state, &names, known);
    assert_eq!(titles(&state, &names), ["Alpha", "Bravo", "Zulu"]);
    assert!(module_row(&state, "second").is_some());
}

/// Subconscious's shape for titled values on a string: every branch of a `oneOf` is
/// one constant with a title. It draws a dropdown of the titles, and a
/// value outside the set is refused; an `enum` reads its values as words.
#[test]
fn a_closed_set_of_titled_constants_is_a_dropdown_of_their_titles() {
    let install = field(json!({
        "type": "string",
        "oneOf": [
            {"const": "allow", "title": "Don't ask"},
            {"const": "ask", "title": "Ask me first", "description": "Asks before each install."}
        ],
        "default": "ask"
    }));
    assert_eq!(install.kind, FieldKind::String);
    assert_eq!(install.choices, [json!("allow"), json!("ask")]);
    assert_eq!(
        forms::form(&install, Position::Row),
        Form::Scalar(Scalar::Menu)
    );
    assert_eq!(choice_label(&install, &json!("allow")), "Don't ask");
    assert_eq!(spoken_value(&install, Some(&json!("ask"))), "Ask me first");
    assert!(validation::validate(&install, &json!("never"), "/setting").is_some());
    assert!(validation::validate(&install, &json!("allow"), "/setting").is_none());

    let delivery = field(json!({"type": "string", "enum": ["toast", "log"]}));
    assert_eq!(
        forms::form(&delivery, Position::Row),
        Form::Scalar(Scalar::Menu)
    );
    assert_eq!(choice_label(&delivery, &json!("toast")), "Toast");

    // Constants with no declared type take the type they share.
    let level =
        field(json!({"oneOf": [{"const": 1, "title": "Low"}, {"const": 2, "title": "High"}]}));
    assert_eq!(level.kind, FieldKind::Integer);
    assert_eq!(spoken_value(&level, Some(&json!(2))), "High");

    // A branch that isn't one constant leaves the set open.
    let open = field(json!({"type": "string", "oneOf": [{"const": "a"}, {"pattern": "^x"}]}));
    assert!(open.choices.is_empty());
}

#[test]
fn pinned_titled_values_keep_option_descriptions_and_the_named_default() {
    let schema = decode_schema(include_bytes!(
        "../../../../../fixtures/config-settings-v1/schema-titled-values.reply.json"
    ))
    .unwrap();
    let install = &schema.fields[0].children[0];
    assert_eq!(install.pointer, "/flow_install/self");
    assert_eq!(
        forms::form(install, Position::Row),
        Form::Scalar(Scalar::Menu)
    );
    assert_eq!(install.choices, [json!("allow"), json!("ask")]);
    assert_eq!(choice_label(install, &json!("allow")), "Don't ask");
    assert_eq!(choice_label(install, &json!("ask")), "Ask me first");
    assert_eq!(
        rows::description(install).as_deref(),
        Some("When to ask before installing a flow.")
    );
    assert_eq!(
        install.choice_descriptions,
        [None, Some("Require confirmation.".to_owned())],
        "only the second option supplies a description"
    );
    assert_eq!(install.default, Some(json!("ask")));
    assert_eq!(
        spoken_value(install, install.default.as_ref()),
        "Ask me first"
    );
}

/// An empty list reads "None", wherever it shows.
#[test]
fn an_empty_list_reads_none() {
    let tools = field(json!({"type": "array", "items": {"type": "string"}}));
    assert_eq!(spoken_value(&tools, Some(&json!([]))), "None");
    assert_eq!(spoken_value(&tools, Some(&json!(["a", "b"]))), "2 values");
    assert_eq!(words::EMPTY_MAP, "None");
    assert_eq!(rows::summary(Some(&json!([]))), "None");
}

/// The words a row uses: "Add…" with one ellipsis, when a change applies
/// in the module's title, numbers with digit groups, and "Not set".
#[test]
fn row_words_name_the_module_group_digits_and_take_one_ellipsis() {
    assert_eq!(words::ADD, "Add\u{2026}");
    assert_eq!(
        apply_label("module_restart", "Service Connections").as_deref(),
        Some("Applies after Service Connections restarts")
    );
    for (value, text) in [
        (json!(500000), "500,000"),
        (json!(-1000), "-1,000"),
        (json!(999), "999"),
        (json!(1234.5), "1,234.5"),
        (json!(0.15), "0.15"),
        (json!(1e21), "1e+21"),
    ] {
        assert_eq!(number_text(&value), text);
    }
    let tokens = field(json!({"type": "integer"}));
    assert_eq!(spoken_value(&tokens, Some(&json!(500000))), "500,000");
    assert_eq!(rows::field_text(&tokens, &json!(500000)), "500,000");
    assert_eq!(spoken_value(&tokens, None), NOT_SET);
    let text = field(json!({"type": "string"}));
    assert_eq!(rows::field_text(&text, &json!("500000")), "500000");
}

/// A map whose values share one schema says that schema's description once,
/// after its own; the keys' rows say none.
#[test]
fn a_maps_shared_description_shows_once_under_its_title() {
    let threshold = field(json!({
        "type": "object",
        "description": "How full the context window gets before it shrinks.",
        "patternProperties": {"^\\S+$": {"type": "number", "description": "The threshold for the models this key names."}}
    }));
    assert_eq!(
        rows::description(&threshold).as_deref(),
        Some(
            "How full the context window gets before it shrinks. The threshold for the models this key names."
        )
    );
    let bare = field(json!({
        "type": "object",
        "patternProperties": {"^\\S+$": {"type": "number", "description": "Per model."}}
    }));
    assert_eq!(rows::description(&bare).as_deref(), Some("Per model."));
    let plain = field(json!({"type": "string", "description": "Plain."}));
    assert_eq!(rows::description(&plain).as_deref(), Some("Plain."));
}

fn refused(rows: Value) -> SettingsState {
    let mut modules = vec![
        json!({"module_id": "prefrontal", "display_name": "Agent coordination", "status": "adopted", "gated": true}),
    ];
    modules.extend(rows.as_array().unwrap().iter().cloned());
    let mut state = SettingsState {
        modules: Some(Ok(decode_modules(
            &serde_json::to_vec(&json!({"stamped": true, "modules": modules})).unwrap(),
        )
        .unwrap())),
        ..SettingsState::default()
    };
    state.schemas.insert(
        "prefrontal".into(),
        Ok(schema(
            "prefrontal",
            json!({"websearch": {"type": "string", "title": "Web search"}, "untitled": {"type": "string"}}),
        )),
    );
    state
}

fn refused_row(project: &str, code: &str, pointer: &str, path: Option<&str>, layer: &str) -> Value {
    json!({
        "module_id": "prefrontal", "project_id": project, "status": "adopted", "gated": true,
        "file_error": {"code": code, "message": "refused", "pointer": pointer, "layer": layer, "path": path}
    })
}

/// A project's settings file that waits for approval is said on the page of
/// that project and on the one that counts everywhere, and on no other.
#[test]
fn a_projects_waiting_settings_file_is_said_on_its_page_and_everywhere() {
    use crate::panes::settings::file_change::{
        OF_PROJECTS_BODY, PROJECT_BODY, PROJECT_TITLE, project_note,
    };
    let row = |module: &str, project: &str, status: &str| json!({"module_id": module, "project_id": project, "status": status, "gated": true});
    let state = refused(json!([
        row("prefrontal", "garden", "pending_proposal"),
        row("prefrontal", "shop", "adopted"),
        row("aft", "shop", "pending_proposal"),
    ]));
    let named = |project: &str| Some(format!("{project}-site"));
    let note = |level: Level| project_note(&state, &[], "prefrontal", &level, &named);
    let project = note(Level::Project("garden".into())).unwrap();
    assert_eq!(
        (project.title.as_str(), project.body, project.review),
        (PROJECT_TITLE, PROJECT_BODY, false)
    );
    assert!(note(Level::Project("shop".into())).is_none());
    assert!(note(Level::Workspace("garden".into())).is_none());
    let user = note(Level::User).unwrap();
    assert_eq!(user.title, "A change for garden-site waits for approval");
    assert_eq!((user.body, user.review), (OF_PROJECTS_BODY, false));
    let both = refused(json!([
        row("prefrontal", "garden", "pending_proposal"),
        row("prefrontal", "shop", "pending_proposal"),
    ]));
    assert_eq!(
        project_note(&both, &[], "prefrontal", &Level::User, &named)
            .unwrap()
            .title,
        "Changes for garden-site, shop-site wait for approval"
    );
}

/// The notice of a refused project file names the project by its
/// registry name ("a project" until the registry names it), never its id,
/// and the setting by its title, or by its key path when the module
/// doesn't know it. The file's path waits at the end of the page.
#[test]
fn a_refused_project_file_names_the_project_and_the_setting() {
    let path = "/home/example/trail-club/.cortexkit/prefrontal.jsonc";
    let state = refused(json!([refused_row(
        "pj-0f1e2d3c4b5a6978",
        "value_invalid",
        "/substrates",
        Some(path),
        "project"
    )]));
    let named = |project: &str| (project == "pj-0f1e2d3c4b5a6978").then(|| "trail-club".to_owned());
    let refusals = project_refusals(&state, "prefrontal", &named);
    assert_eq!(
        refusals.summary.as_deref(),
        Some(
            "The settings file for trail-club has a setting this module doesn\u{2019}t know: substrates."
        )
    );
    assert_eq!(
        refusals.details,
        [format!(
            "The settings file for trail-club has a setting this module doesn\u{2019}t know: substrates. File: {path}."
        )]
    );
    assert!(!refusals.unnamed);
    let unnamed = project_refusals(&state, "prefrontal", &|_| None);
    assert!(unnamed.unnamed);
    let summary = unnamed.summary.unwrap();
    assert!(
        summary.starts_with("The settings file for a project has"),
        "{summary}"
    );
    assert!(!summary.contains("pj-0f1e2d3c4b5a6978") && !summary.contains("Subconscious"));

    // A known setting is named by its title; other refusals keep their words.
    for (code, pointer, words) in [
        (
            "value_invalid",
            "/websearch",
            "The settings file for trail-club has a value for Web search that isn\u{2019}t valid.",
        ),
        (
            "layer_forbidden",
            "/websearch",
            "The settings file for trail-club sets Web search, which can\u{2019}t be set there.",
        ),
        (
            "bound_violated",
            "/untitled",
            "The settings file for trail-club sets untitled outside the bounds your own settings give.",
        ),
    ] {
        let state = refused(json!([refused_row(
            "pj-0f1e2d3c4b5a6978",
            code,
            pointer,
            None,
            "project"
        )]));
        let refusals = project_refusals(&state, "prefrontal", &named);
        assert_eq!(refusals.summary.as_deref(), Some(words));
        assert!(refusals.details.is_empty(), "no path, nothing more to say");
    }

    // One workspace file refused for two projects is counted at the top and
    // said once at the end, with its file.
    let shared = "/home/example/workspace/.cortexkit/prefrontal.jsonc";
    let state = refused(json!([
        refused_row(
            "A",
            "value_invalid",
            "/websearch",
            Some(shared),
            "workspace"
        ),
        refused_row(
            "B",
            "value_invalid",
            "/websearch",
            Some(shared),
            "workspace"
        ),
    ]));
    let names = |project: &str| Some(format!("project {project}"));
    let refusals = project_refusals(&state, "prefrontal", &names);
    assert_eq!(
        refusals.summary.as_deref(),
        Some(
            "This module\u{2019}s settings were refused in 2 projects. The reasons are at the end of this page."
        )
    );
    assert_eq!(
        refusals.details,
        [format!(
            "The settings file of the workspace of project A, project B has a value for Web search that isn\u{2019}t valid. File: {shared}."
        )]
    );
    assert_eq!(REFUSED_HEADING, "Refused project settings");
}
#[test]
fn setup_finishes_an_approved_computer_outside_the_installer() {
    use crate::setup::inputs::Entry;
    use crate::stack::Unfinished;

    let task = |component: &str| Unfinished {
        component: component.into(),
        name: "Unfinished step".into(),
        text: "There is a step left.".into(),
        in_setup: true,
    };
    let added = task(super::COMPUTER_ADDED);
    assert_eq!(
        super::finish_entry(std::slice::from_ref(&added), true),
        None
    );
    assert_eq!(
        super::finish_entry(&[added, task(Entry::OperatorPrompt.name())], true),
        Some(Entry::OperatorPrompt)
    );
}
