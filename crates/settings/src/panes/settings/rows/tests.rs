use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::super::levels::{Half, Read, Reads, test_data};
use super::*;
use crate::wire::settings::{Schema, decode_schema, decode_show};

fn aft() -> Schema {
    let body = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/aft-config-schema/config.schema.aft.json"),
    )
    .unwrap();
    decode_schema(&body).unwrap()
}

fn schema(properties: Value) -> Schema {
    schema_for("demo", properties)
}

fn schema_for(module_id: &str, properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module_id, "schema_digest": "sha256:test",
            "schema": {"properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn find<'a>(fields: &'a [Field], pointer: &str) -> &'a Field {
    fields
        .iter()
        .find_map(|field| {
            if field.pointer == pointer {
                Some(field)
            } else if pointer.starts_with(&format!("{}/", field.pointer)) {
                Some(find(&field.children, pointer))
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("no field {pointer}"))
}

/// The first sentence shows and the rest waits under More. A full stop
/// after an abbreviation, or before a word in small letters, ends nothing.
#[test]
fn a_description_splits_after_its_first_sentence_and_keeps_every_word() {
    assert_eq!(
        first_sentence(
            "OpenCode only: auto-refresh the cached package when a newer version is published. User-scoped only."
        ),
        (
            "OpenCode only: auto-refresh the cached package when a newer version is published.",
            Some("User-scoped only.")
        )
    );
    assert_eq!(
        first_sentence(
            "Per-language type checker overrides keyed by language (e.g. 'typescript', 'python', 'rust', 'go')."
        ),
        (
            "Per-language type checker overrides keyed by language (e.g. 'typescript', 'python', 'rust', 'go').",
            None
        )
    );
    assert_eq!(
        first_sentence("Use a short name, i.e. One word. Then save it."),
        ("Use a short name, i.e. One word.", Some("Then save it."))
    );
    assert_eq!(
        first_sentence("Applies to storage.cache_dir only. Raise it for slow disks!  Really?"),
        (
            "Applies to storage.cache_dir only.",
            Some("Raise it for slow disks!  Really?")
        )
    );
    assert_eq!(
        first_sentence("Set \"auto\". 'toast' (default) uses a toast."),
        ("Set \"auto\".", Some("'toast' (default) uses a toast."))
    );
    assert_eq!(first_sentence("  One sentence.  "), ("One sentence.", None));
    assert_eq!(first_sentence("No full stop"), ("No full stop", None));
    assert_eq!(
        first_sentence("Version 1.5 is out. Next."),
        ("Version 1.5 is out.", Some("Next."))
    );

    // Every description AFT declares keeps every word between its two parts.
    fn all(fields: &[Field], out: &mut Vec<String>) {
        for field in fields {
            out.extend(field.description.clone());
            all(&field.children, out);
        }
    }
    let mut descriptions = Vec::new();
    all(&aft().fields, &mut descriptions);
    let mut split = 0;
    for text in &descriptions {
        let (first, rest) = first_sentence(text);
        let joined: String = [first, rest.unwrap_or_default()].concat();
        let squeeze = |text: &str| text.split_whitespace().collect::<String>();
        assert_eq!(squeeze(&joined), squeeze(text));
        split += usize::from(rest.is_some());
    }
    // Most of AFT's descriptions are one sentence; the few with a second one
    // open it under More.
    assert!(split > 0, "AFT's longer descriptions open under More");
}

/// A choice shows a name, not the module's id.
#[test]
fn an_option_reads_as_a_name() {
    assert_eq!(choice_name(&json!("toast")), "Toast");
    assert_eq!(
        choice_name(&json!("openai_compatible")),
        "Openai compatible"
    );
    assert_eq!(choice_name(&json!("thalamus-harness")), "Thalamus harness");
    assert_eq!(choice_name(&json!(3)), "3");
}

/// A list or a table reads as a few words, never as JSON.
#[test]
fn a_list_or_a_table_reads_in_a_few_words() {
    assert_eq!(summary(None), "Not set");
    assert_eq!(summary(Some(&json!([]))), "None");
    assert_eq!(summary(Some(&json!({}))), "None");
    assert_eq!(
        summary(Some(&json!(["aft_move", "aft_delete"]))),
        "aft_move, aft_delete"
    );
    assert_eq!(
        summary(Some(&json!(["aft_move", "aft_delete", "aft_rename"]))),
        "3 values"
    );
    assert_eq!(summary(Some(&json!([{"a": 1}]))), "1 value");
    // An object reads as its members, written out, while they are short.
    assert_eq!(
        summary(Some(&json!({"opencode": {"bash": {"env": {"A": "1"}}}}))),
        "opencode: (bash: (env: (A: 1)))"
    );
    assert_eq!(summary(Some(&json!({"a": 1, "b": 2}))), "a: 1, b: 2");
    let long: serde_json::Map<String, Value> =
        (0..20).map(|i| (format!("member_{i}"), json!(i))).collect();
    assert_eq!(summary(Some(&Value::Object(long))), "20 values");
}

/// The line under a row says only what isn't the default: a changed value
/// with the button that puts the default back, a value nothing sets, and a
/// change that applies later. A default that applies at once says nothing.
const ROW: RowRole = RowRole::Field(Position::Row);

fn level_page(properties: Value, level: Level) -> (SettingsState, Reads, Read) {
    let mut state = SettingsState::default();
    state.schemas.insert("demo".into(), Ok(schema(properties)));
    let mut reads = Reads::default();
    let read = reads
        .begin(DraftKey::new("demo", level), None, &[], 0)
        .unwrap();
    (state, reads, read)
}

fn level_line(state: &SettingsState, reads: &Reads, key: &DraftKey, path: &str) -> LevelLine {
    let field = find(&state.schemas["demo"].as_ref().unwrap().fields, path);
    LevelRows::new(state, reads, key, &[])
        .unwrap()
        .line(field, path, ROW, "Demo")
}

#[test]
fn inherited_non_default_resets_with_a_project_set_and_equal_default_still_has_remove() {
    let (mut state, mut reads, read) = level_page(
        json!({
            "limit": {"type":"integer", "default":10},
            "equal": {"type":"integer", "default":10},
            "noDefault": {"type":"integer"}
        }),
        Level::Project("P".into()),
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"limit":20, "equal":10, "noDefault":4}),
        json!({"/limit":"user", "/equal":"project", "/noDefault":"workspace"}),
    );
    test_data::layer(&mut shown, "project", None, Some("P"), json!({"equal":10}));
    test_data::layer(
        &mut shown,
        "workspace",
        Some("W"),
        None,
        json!({"noDefault":4}),
    );
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"limit":20, "equal":20, "noDefault":4}),
        json!({"/limit":"user", "/equal":"user", "/noDefault":"workspace"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));

    let inherited = level_line(&state, &reads, read.key(), "/limit");
    assert_eq!(inherited.preview, Preview::Value(Some(json!(20))));
    assert!(!inherited.dot && !inherited.remove);
    assert_eq!(inherited.source.as_deref(), Some("From Everywhere"));
    let reset = inherited.reset.unwrap();
    assert_eq!(reset.value, json!(10));
    assert_eq!(reset.action, EditAction::Set(json!(10)));
    assert!(
        state
            .draft_forms(read.key())
            .unwrap()
            .stage("/limit", reset.action)
    );
    let edit = &state.drafts[read.key()].held()[0];
    assert_eq!(edit.project_id.as_deref(), Some("P"));
    assert_eq!(edit.workspace_id, None);

    for path in ["/limit", "/equal"] {
        let line = level_line(&state, &reads, read.key(), path);
        assert_eq!(line.preview, Preview::Value(Some(json!(10))));
        assert!(line.dot && line.remove);
        assert!(line.source.is_none() && line.reset.is_none());
    }
    let no_default = level_line(&state, &reads, read.key(), "/noDefault");
    assert!(no_default.reset.is_none());
    assert_eq!(no_default.source.as_deref(), Some("From a workspace"));
    let workspaces =
        serde_json::from_value::<Vec<Workspace>>(json!([{"workspaceId":"W", "name":"Atlas"}]))
            .unwrap();
    let field = find(
        &state.schemas["demo"].as_ref().unwrap().fields,
        "/noDefault",
    );
    let row = LevelRows::new(&state, &reads, read.key(), &workspaces)
        .unwrap()
        .line(field, "/noDefault", ROW, "Demo");
    assert_eq!(row.source.as_deref(), Some("From the workspace Atlas"));
}

/// A row keeps the level its value comes from as the read serves it, so a
/// workspace named Everywhere is still the workspace: its words name the
/// workspace and its mark is the workspace's, while a value Everywhere
/// passes down keeps Everywhere's.
#[test]
fn an_inherited_tag_keeps_the_served_level_even_for_a_workspace_named_everywhere() {
    let (mut state, mut reads, read) = level_page(
        json!({
            "fromUser": {"type":"integer"},
            "fromWorkspace": {"type":"integer"}
        }),
        Level::Project("P".into()),
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"fromUser":4, "fromWorkspace":5}),
        json!({"/fromUser":"user", "/fromWorkspace":"workspace"}),
    );
    test_data::layer(
        &mut shown,
        "workspace",
        Some("W"),
        None,
        json!({"fromWorkspace":5}),
    );
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"fromUser":4, "fromWorkspace":5}),
        json!({"/fromUser":"user", "/fromWorkspace":"workspace"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    let workspaces =
        serde_json::from_value::<Vec<Workspace>>(json!([{"workspaceId":"W", "name":"Everywhere"}]))
            .unwrap();
    let fields = &state.schemas["demo"].as_ref().unwrap().fields;
    let rows = LevelRows::new(&state, &reads, read.key(), &workspaces).unwrap();
    let tag = |path: &str| {
        rows.line(find(fields, path), path, ROW, "Demo")
            .tag
            .unwrap()
    };
    let level = Level::Project("P".into());

    let workspace = tag("/fromWorkspace");
    assert_eq!(
        workspace,
        Tag::inherited(Origin::Workspace(Some("Everywhere".into())))
    );
    assert_eq!(workspace.words(), "From the workspace Everywhere");
    assert_eq!(
        workspace.quiet(&level).and_then(|quiet| quiet.mark),
        Some(source::Mark::Workspace)
    );
    let everywhere = tag("/fromUser");
    assert_eq!(everywhere, Tag::inherited(Origin::Everywhere));
    assert_eq!(everywhere.words(), "From Everywhere");
    assert_eq!(
        everywhere.quiet(&level).and_then(|quiet| quiet.mark),
        Some(source::Mark::Everywhere)
    );
}

/// A value set at the level shown has one arrow, which takes it out: the
/// row then shows the level above's value, and the arrow says whose. A
/// value the level only inherits keeps the arrow that sets the default.
#[test]
fn a_value_set_here_is_cleared_to_the_level_above() {
    let (mut state, mut reads, read) = level_page(
        json!({
            "limit": {"type":"integer", "default":10},
            "local": {"type":"integer", "default":10},
            "inherited": {"type":"integer", "default":10}
        }),
        Level::Project("P".into()),
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"limit":10, "local":5, "inherited":7}),
        json!({"/limit":"project", "/local":"project", "/inherited":"workspace"}),
    );
    test_data::layer(
        &mut shown,
        "project",
        None,
        Some("P"),
        json!({"limit":10, "local":5}),
    );
    let mut above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"limit":20, "local":7, "inherited":7}),
        json!({"/limit":"user", "/local":"workspace", "/inherited":"workspace"}),
    );
    test_data::layer(
        &mut above,
        "workspace",
        Some("W"),
        None,
        json!({"local":7, "inherited":7}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    let workspaces =
        serde_json::from_value::<Vec<Workspace>>(json!([{"workspaceId":"W", "name":"Atlas"}]))
            .unwrap();
    let fields = &state.schemas["demo"].as_ref().unwrap().fields;
    let rows = LevelRows::new(&state, &reads, read.key(), &workspaces).unwrap();
    let line = |path: &str| rows.line(find(fields, path), path, ROW, "Demo");

    // Set here to the default, so no arrow went back to it before.
    let limit = line("/limit").clear.unwrap();
    assert_eq!(limit.value, Some(json!(20)));
    assert_eq!(limit.from, Above::Everywhere);
    assert_eq!(limit.words(Some("20")), "Use Everywhere\u{2019}s value: 20");
    let local = line("/local").clear.unwrap();
    assert_eq!(local.from, Above::Workspace(Some("Atlas".into())));
    assert_eq!(local.words(Some("7")), "Use Atlas\u{2019}s value: 7");
    assert_eq!(local.words(None), "Clear it");
    let inherited = line("/inherited");
    assert!(inherited.clear.is_none());
    assert_eq!(inherited.reset.unwrap().action, EditAction::Set(json!(10)));

    let everywhere = Clear {
        value: Some(json!(10)),
        from: Above::Default,
    };
    assert_eq!(everywhere.words(Some("10")), "Use the default: 10");
}

#[test]
fn everywhere_reset_removes_and_a_remove_waits_for_a_fresh_upper_show() {
    let (mut state, mut reads, read) = level_page(
        json!({
            "limit": {"type":"integer", "x-ck-apply":"new_sessions"},
            "other": {"type":"integer", "default":10}
        }),
        Level::User,
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"limit":20, "other":21}),
        json!({"/limit":"user", "/other":"user"}),
    );
    test_data::layer(
        &mut shown,
        "user",
        None,
        None,
        json!({"limit":20, "other":21}),
    );
    test_data::layer(
        &mut shown,
        "default",
        None,
        None,
        json!({"limit":10, "other":10}),
    );
    let mut above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"limit":10, "other":10}),
        json!({"/limit":"default", "/other":"default"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown.clone()));
    reads.receive(&mut state, &read, Half::Above, Some(above.clone()));
    let applied = level_line(&state, &reads, read.key(), "/limit");
    assert!(applied.dot && applied.remove);
    assert_eq!(applied.applies.as_deref(), Some("Applies to new chats"));
    let reset = applied.reset.unwrap();
    assert_eq!(reset.action, EditAction::Remove);
    assert!(
        state
            .draft_forms(read.key())
            .unwrap()
            .stage("/limit", reset.action)
    );
    let removed = level_line(&state, &reads, read.key(), "/limit");
    assert_eq!(removed.preview, Preview::Value(Some(json!(10))));
    assert!(!removed.dot && !removed.remove && removed.source.is_none() && removed.reset.is_none());
    assert!(
        level_line(&state, &reads, read.key(), "/other")
            .reset
            .is_some()
    );

    shown.base_generation = 5;
    above.base_generation = 4;
    for upper in [Some(above), None] {
        let next = reads.begin(read.key().clone(), None, &[], 0).unwrap();
        reads.receive(&mut state, &next, Half::Shown, Some(shown.clone()));
        reads.receive(&mut state, &next, Half::Above, upper);
        let line = level_line(&state, &reads, read.key(), "/limit");
        assert_eq!(line.preview.notice(), Some("Reading the levels above…"));
        assert!(!line.dot && line.source.is_none() && line.reset.is_none());
        let other = level_line(&state, &reads, read.key(), "/other");
        assert!(other.dot && !other.remove && other.reset.is_none());
    }
}

#[test]
fn opaque_values_and_nested_lists_have_value_marks_but_containers_do_not() {
    let (mut state, mut reads, read) = level_page(
        json!({
            "key": {"type":"object", "x-ck-kind":"credential_ref", "default":{"vault_ref":"default-key"}},
            "raw": {"type":"object", "x-ck-kind":"json", "default":{"flag":true}},
            "options": {"type":"object", "additionalProperties":{"type":"object", "properties":{
                "owner":{"type":"string"}, "steps":{"type":"array", "items":{"type":"string"}, "default":["initial"]}
            }}},
            "object": {"type":"object", "properties":{"enabled":{"type":"boolean"}, "name":{"type":"string"}}}
        }),
        Level::Project("P".into()),
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({
            "key":{"vault_ref":"here"}, "raw":{"flag":false},
            "options":{"x/y":{"owner":"Atlas", "steps":["second"]}, "empty":{}, "inherited":{"owner":"Atlas"}},
            "object":{"enabled":true,"name":"Everywhere"}
        }),
        json!({"/key/vault_ref":"project", "/raw/flag":"user", "/options":"project", "/options/x~1y/owner":"workspace",
        "/options/x~1y/steps":"project", "/object/enabled":"project", "/object/name":"user"}),
    );
    test_data::layer(
        &mut shown,
        "project",
        None,
        Some("P"),
        json!({
            "key":{"vault_ref":"here"}, "options":{"x/y":{"steps":["second"]}, "empty":{}}, "object":{"enabled":true}
        }),
    );
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({
            "key":{"vault_ref":"default-key"}, "raw":{"flag":false},
            "options":{"x/y":{"owner":"Atlas", "steps":["initial"]}}, "object":{"name":"Everywhere"}
        }),
        json!({"/key":"default", "/raw/flag":"user", "/options/x~1y/owner":"workspace", "/options/x~1y/steps":"workspace"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));

    let key = level_line(&state, &reads, read.key(), "/key");
    assert!(key.dot && key.remove);
    assert_eq!(key.reset.unwrap().action, EditAction::Remove);
    let raw = level_line(&state, &reads, read.key(), "/raw");
    assert!(!raw.dot && !raw.remove);
    assert_eq!(raw.source.as_deref(), Some("From Everywhere"));
    assert_eq!(
        raw.reset.unwrap().action,
        EditAction::Set(json!({"flag":true}))
    );

    let fields = &state.schemas["demo"].as_ref().unwrap().fields;
    let options = find(fields, "/options");
    let object = find(fields, "/object");
    let rows = LevelRows::new(&state, &reads, read.key(), &[]).unwrap();
    for container in [options, object] {
        let line = rows.line(container, &container.pointer, ROW, "Demo");
        assert!(!line.dot && !line.remove && line.source.is_none() && line.reset.is_none());
    }
    assert!(
        rows.line(
            find(fields, "/object/enabled"),
            "/object/enabled",
            ROW,
            "Demo"
        )
        .dot
    );
    assert_eq!(
        rows.line(find(fields, "/object/name"), "/object/name", ROW, "Demo")
            .source
            .as_deref(),
        Some("From Everywhere")
    );
    let entry = options.additional_properties.as_deref().unwrap();
    for path in ["/options/x~1y", "/options/empty"] {
        let line = rows.line(entry, path, RowRole::Entry, "Demo");
        assert!(line.dot && line.remove && line.source.is_none() && line.reset.is_none());
    }
    let inherited = rows.line(entry, "/options/inherited", RowRole::Entry, "Demo");
    assert!(!inherited.dot && !inherited.remove);
    let steps = entry
        .children
        .iter()
        .find(|f| f.pointer.ends_with("/steps"))
        .unwrap();
    let path = "/options/x~1y/steps";
    let list = rows.line(steps, path, ROW, "Demo");
    assert!(list.dot && list.remove);
    assert_eq!(list.reset.unwrap().action, EditAction::Remove);
    assert!(
        state
            .draft_forms(read.key())
            .unwrap()
            .stage("/options/x~1y", EditAction::Remove)
    );
    let rows = LevelRows::new(&state, &reads, read.key(), &[]).unwrap();
    let entry = state.schemas["demo"]
        .as_ref()
        .unwrap()
        .fields
        .iter()
        .find(|f| f.pointer == "/options")
        .unwrap()
        .additional_properties
        .as_deref()
        .unwrap();
    let steps = entry
        .children
        .iter()
        .find(|f| f.pointer.ends_with("/steps"))
        .unwrap();
    let list = rows.line(steps, path, ROW, "Demo");
    assert_eq!(list.preview, Preview::Value(Some(json!(["initial"]))));
    assert!(!list.dot && !list.remove && list.reset.is_none());
    assert_eq!(list.source.as_deref(), Some("From a workspace"));
}

#[test]
fn allowed_layers_include_every_enclosing_field_and_each_child_written_by_an_action() {
    let (mut state, mut reads, read) = level_page(
        json!({
            "object": {"type":"object", "x-ck-layers":["user"], "properties":{
                "child":{"type":"integer", "default":1}
            }},
            "raw": {"type":"object", "x-ck-kind":"json", "default":{"wide":false,"narrow":false}, "properties":{
                "wide":{"type":"boolean"}, "narrow":{"type":"boolean", "x-ck-layers":["user"]}
            }}
        }),
        Level::Project("P".into()),
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"object":{"child":2}, "raw":{"wide":true,"narrow":true}}),
        json!({"/object/child":"user", "/raw":"project"}),
    );
    test_data::layer(
        &mut shown,
        "project",
        None,
        Some("P"),
        json!({"raw":{"wide":true,"narrow":true}}),
    );
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"object":{"child":2}, "raw":{"wide":false}}),
        json!({}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    let child = level_line(&state, &reads, read.key(), "/object/child");
    assert_eq!(
        child.change_at,
        Some("Set only for everywhere. Change it under Everywhere.")
    );
    assert!(child.reset.is_none() && !child.remove);
    let raw = level_line(&state, &reads, read.key(), "/raw");
    assert!(raw.dot && !raw.remove && raw.reset.is_none());
    assert!(
        !state
            .draft_forms(read.key())
            .unwrap()
            .stage("/raw", EditAction::Remove)
    );
}

/// "Applies to new chats" is a class this app knows; one it doesn't
/// know makes no claim on the row or on the review card.
#[test]
fn an_unknown_apply_class_makes_no_claim() {
    assert_eq!(
        apply_label("new_sessions", "AFT").as_deref(),
        Some("Applies to new chats")
    );
    assert_eq!(
        apply_label("live", "AFT").as_deref(),
        Some("Applies at once")
    );
    assert_eq!(
        apply_label("module_restart", "AFT").as_deref(),
        Some("Applies after AFT restarts")
    );
    assert_eq!(apply_label("next_full_moon", "AFT"), None);
    assert_eq!(apply_label("Next_Full_Moon", "AFT"), None);
    // Logged once for each module and class.
    assert!(first_unknown_apply("logged-once", "later"));
    assert!(!first_unknown_apply("logged-once", "later"));
    assert!(first_unknown_apply("logged-once-too", "later"));
}

/// Options side by side that are wider than the control column become a
/// menu, as AFT's four embedding providers do; a narrow pane uses a menu
/// for more than three options.
#[test]
fn a_choice_too_wide_for_the_column_becomes_a_menu() {
    // About seven points a character, as the window's small text measures.
    let measure = |text: &str| text.chars().count() as f32 * 7.;
    let schema = aft();
    let names = |pointer: &str| -> Vec<String> {
        find(&schema.fields, pointer)
            .choices
            .iter()
            .map(choice_name)
            .collect()
    };
    let providers = names("/semantic/backend");
    assert_eq!(
        providers,
        ["Fastembed", "Openai compatible", "Ollama", "Synapse"]
    );
    assert!(choice_as_menu(&providers, 260., false, measure));
    let warnings = names("/configure_warnings_delivery");
    assert!(!choice_as_menu(&warnings, 260., false, measure));
    assert!(!choice_as_menu(&warnings, 260., true, measure));
    let four: Vec<String> = ["Off", "On", "A", "B"].map(String::from).into();
    assert!(!choice_as_menu(&four, 260., false, measure));
    assert!(choice_as_menu(&four, 260., true, measure));
}

/// One key's line on a map's page: its schema is the one every key shares.
fn key_line(state: &SettingsState, reads: &Reads, key: &DraftKey, path: &str) -> LevelLine {
    let schema = state.schemas[&key.module_id].as_ref().unwrap();
    let field = super::super::editing::known_field(schema, path).unwrap();
    LevelRows::new(state, reads, key, &[])
        .unwrap()
        .line(field, path, ROW, "Demo")
}

#[test]
fn pinned_map_keys_keep_their_own_sources_on_both_maps() {
    let shown = decode_show(include_bytes!(
        "../../../../../../fixtures/config-settings-v1/show-map-keys.reply.json"
    ))
    .unwrap();
    let request: Value = serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/config-settings-v1/show-map-keys.request.json"
    ))
    .unwrap();
    let key = DraftKey::new("a", Level::Project("sample-project".into()));
    let mut reads = Reads::default();
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let target = read.target(Half::Shown);
    assert_eq!(target.through, None);
    assert_eq!(
        request,
        json!({
            "op": "config.show", "module_id": read.key().module_id, "project_id": target.project_id
        })
    );

    // The sample is only the project's reply. Supply the matching read through
    // the level above: removing an override reveals that level's value, but
    // removing a project-only key takes it off the page.
    let inherited = json!({"default": 65, "openai/gpt-5.5": 70, "shared": 1});
    let above = test_data::show(
        &read,
        Half::Above,
        2,
        json!({"execute_threshold_percentage": inherited,
            "optional": {"execute_threshold_percentage": inherited}}),
        json!({}),
    );
    let threshold = json!({"type":"object", "additionalProperties":{"type":"integer"}});
    let mut state = SettingsState::default();
    state.schemas.insert(
        "a".into(),
        Ok(schema_for("a", json!({
            "execute_threshold_percentage": threshold,
            "optional": {"type":"object", "properties":{"execute_threshold_percentage": threshold}}
        }))),
    );
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    let shown = reads.shown(&state, &key).unwrap();
    for map in [
        "/execute_threshold_percentage",
        "/optional/execute_threshold_percentage",
    ] {
        let line = |name| {
            let path = super::super::editing::join(map, name);
            key_line(&state, &reads, &key, &path)
        };
        for (name, value, source) in [
            ("default", 65, "default"),
            ("openai~1gpt-5.5", 70, "user"),
            ("anthropic~1claude-5", 60, "project"),
            ("shared", 2, "project"),
        ] {
            let path = format!("{map}/{name}");
            assert_eq!(field_source(shown, &path), Some(source), "{path}");
            assert_eq!(shown.value_at(&path), Some(&json!(value)), "{path}");
        }
        let default = line("default");
        assert_eq!(default.preview, Preview::Value(Some(json!(65))));
        assert!(default.falls_back && !default.dot && !default.remove);
        assert!(default.clear.is_none() && default.reset.is_none());

        let user = line("openai/gpt-5.5");
        assert_eq!(user.preview, Preview::Value(Some(json!(70))));
        assert_eq!(user.source.as_deref(), Some("From Everywhere"));
        assert!(!user.dot && !user.remove);

        let project = line("anthropic/claude-5");
        assert_eq!(project.preview, Preview::Value(Some(json!(60))));
        assert!(
            project.dot && project.remove && !project.falls_back,
            "the added key has a bin"
        );
        assert!(project.clear.is_none() && project.reset.is_none());

        let shared = line("shared");
        assert!(shared.dot && shared.falls_back);
        assert_eq!(
            shared.clear.unwrap().value,
            Some(json!(1)),
            "the overridden key has an arrow"
        );
    }
}

/// A map of numbers whose every key starts at 65, as Magic Context's
/// Execute threshold declares it, with the module shipping its `default`
/// key. The person's file sets `default` to 75 and adds one model.
fn threshold_page(sources: Value) -> (SettingsState, Reads, Read) {
    let (mut state, mut reads, read) = level_page(
        json!({"m": {"type":"object", "default":{"default":65},
            "patternProperties": {"^\\S+$": {"type":"number", "default":65, "minimum":20, "maximum":90}}}}),
        Level::User,
    );
    let user = json!({"m": {"default":75, "openai/gpt":70}});
    let mut shown = test_data::show(&read, Half::Shown, 3, user.clone(), sources);
    test_data::layer(&mut shown, "user", None, None, user);
    test_data::layer(
        &mut shown,
        "default",
        None,
        None,
        json!({"m": {"default":65}}),
    );
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"m": {"default":65}}),
        json!({"/m/default":"default"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    (state, reads, read)
}

/// The bin on a key the person added takes the key out, so the key leaves
/// the list: it never falls back to the 65 the map's schema gives every
/// new key, which is no value a level above holds.
#[test]
fn removing_an_added_map_key_takes_the_key_out_instead_of_showing_the_entry_default() {
    let (mut state, reads, read) = threshold_page(json!({
        "/m/default":"user", "/m/openai~1gpt":"user"
    }));
    let added = key_line(&state, &reads, read.key(), "/m/openai~1gpt");
    assert!(added.remove && !added.falls_back, "an added key has a bin");
    assert!(added.reset.is_none() && added.clear.is_none());
    assert!(
        state
            .draft_forms(read.key())
            .unwrap()
            .stage("/m/openai~1gpt", EditAction::Remove)
    );
    let removed = key_line(&state, &reads, read.key(), "/m/openai~1gpt");
    assert_eq!(removed.preview, Preview::Value(None));
    let held = state.drafts[read.key()].held();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].action, EditAction::Remove);
}

/// A map's key whose value is itself a map, as each provider of Broca's
/// charge basis is, can be removed whole where the level shown sets it,
/// though its row shows no value of its own. A key only a level above
/// sets has no Remove, and nor does the map's own row.
#[test]
fn a_map_valued_key_set_here_can_be_removed_whole() {
    let (mut state, mut reads, read) = level_page(
        json!({"basis": {"type":"object", "additionalProperties":
            {"type":"object", "additionalProperties": {"type":"string"}}}}),
        Level::Project("P".into()),
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"basis": {"here": {"api": "metered"}, "above": {"api": "metered"}}}),
        json!({"/basis/here": "project", "/basis/above": "user"}),
    );
    test_data::layer(
        &mut shown,
        "project",
        None,
        Some("P"),
        json!({"basis": {"here": {"api": "metered"}}}),
    );
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"basis": {"above": {"api": "metered"}}}),
        json!({"/basis/above": "user"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));

    let here = key_line(&state, &reads, read.key(), "/basis/here");
    assert!(here.dot && here.remove && !here.falls_back);
    assert!(here.clear.is_none() && here.reset.is_none() && here.tag.is_none());
    let inherited = key_line(&state, &reads, read.key(), "/basis/above");
    assert!(!inherited.dot && !inherited.remove);
    let map = level_line(&state, &reads, read.key(), "/basis");
    assert!(!map.dot && !map.remove);
}

/// A key the module ships returns to the module's value with its arrow,
/// and has no bin: taking the person's value out leaves the shipped one.
#[test]
fn a_shipped_map_key_goes_back_to_the_module_value_and_has_no_bin() {
    let (state, reads, read) = threshold_page(json!({
        "/m/default":"user", "/m/openai~1gpt":"user"
    }));
    let shipped = key_line(&state, &reads, read.key(), "/m/default");
    assert!(shipped.falls_back);
    let clear = shipped.clear.expect("the arrow back to the module's value");
    assert_eq!(clear.value, Some(json!(65)));
    assert_eq!(clear.words(Some("65")), "Use the default: 65");
}

/// A map's key reads its own source. When a key has none of its own, it
/// never borrows the map's: that belongs to whichever key the strongest
/// layer sets, so borrowing it made an inherited key look set here, with
/// a bin that did nothing.
#[test]
fn a_map_key_without_a_source_of_its_own_never_borrows_the_maps() {
    let (mut state, mut reads, read) = level_page(
        json!({"m": {"type":"object",
            "patternProperties": {"^\\S+$": {"type":"number"}}}}),
        Level::User,
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"m": {"default":65, "openai/gpt":70}}),
        json!({"/m":"user", "/m/openai~1gpt":"user"}),
    );
    test_data::layer(
        &mut shown,
        "user",
        None,
        None,
        json!({"m": {"openai/gpt":70}}),
    );
    test_data::layer(
        &mut shown,
        "default",
        None,
        None,
        json!({"m": {"default":65}}),
    );
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"m": {"default":65}}),
        json!({"/m/default":"default"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    let inherited = key_line(&state, &reads, read.key(), "/m/default");
    assert!(!inherited.dot, "the key isn't set here");
    assert!(!inherited.remove, "so it has no bin");
    let own = key_line(&state, &reads, read.key(), "/m/openai~1gpt");
    assert!(own.dot && own.remove);
}

/// Under Everywhere a value set equal to the module's default shows no
/// arrow: pressing it would change nothing on screen.
#[test]
fn a_value_set_equal_to_its_default_shows_no_arrow() {
    let (mut state, mut reads, read) = level_page(
        json!({"keep": {"type":"boolean", "default":false}}),
        Level::User,
    );
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        3,
        json!({"keep":false}),
        json!({"/keep":"user"}),
    );
    test_data::layer(&mut shown, "user", None, None, json!({"keep":false}));
    let above = test_data::show(
        &read,
        Half::Above,
        3,
        json!({"keep":false}),
        json!({"/keep":"default"}),
    );
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    let line = level_line(&state, &reads, read.key(), "/keep");
    assert!(line.dot);
    assert!(line.clear.is_none() && line.reset.is_none());
}

/// A setting this app can't change yet reads as what it holds: a union
/// of objects shows its members, never a count of them.
#[test]
fn a_read_only_union_reads_as_its_members() {
    assert_eq!(
        summary(Some(&json!({"kind":"tokens", "tokens":4000}))),
        "kind: tokens, tokens: 4,000"
    );
    assert_eq!(
        readable(&json!([{"id":"a", "on":true}, "b"])),
        "(id: a, on: true), b"
    );
    assert_eq!(readable(&json!("")), "empty");
}

/// The row of a setting whose values open their own page says how many,
/// in the words of what it holds.
#[test]
fn a_many_values_row_counts_what_it_holds() {
    let schema = schema(json!({
        "list": {"type":"array", "items":{"type":"string"}},
        "keys": {"type":"object", "additionalProperties":{"type":"integer"}},
        "models": {"type":"object", "x-ck-key-kind":"model_ref",
            "additionalProperties":{"type":"integer"}},
        "entries": {"type":"array", "items":{"type":"object", "properties":{"id":{"type":"string"}}}}
    }));
    let field = |pointer: &str| find(&schema.fields, pointer);
    let count = |pointer: &str, value: Value| count_summary(field(pointer), Some(&value));
    // A list no one has set is Not set, never an empty list.
    assert_eq!(count_summary(field("/list"), None), "Not set");
    assert_eq!(count("/list", json!([])), "None");
    assert_eq!(count("/list", json!(["main", "release"])), "main, release");
    assert_eq!(
        count("/list", json!(["a-very-long-branch", "another-long-one"])),
        "2 items"
    );
    assert_eq!(count("/keys", json!({})), "None");
    assert_eq!(count("/keys", json!({"a":1})), "1 key");
    assert_eq!(
        count("/keys", json!({"a":1, "b":2, "default":3})),
        "2 keys and every other"
    );
    assert_eq!(count("/keys", json!({"default":3})), "Every other key");
    assert_eq!(count("/models", json!({"a/b":1})), "1 model");
    let ten: serde_json::Map<String, Value> = (0..10)
        .map(|i| (format!("openai/m{i}"), json!(i)))
        .chain([("default".to_owned(), json!(65))])
        .collect();
    assert_eq!(
        count("/models", Value::Object(ten)),
        "10 models and every other"
    );
    assert_eq!(count("/entries", json!([{"id":"a"}])), "1 entry");
    assert_eq!(
        count("/entries", json!([{"id":"a"}, {"id":"b"}])),
        "2 entries"
    );
    assert!(opens_page(field("/list")) && opens_page(field("/entries")));
}

/// An issue shows on the page of the deepest setting along its path whose
/// values open a page: a list inside a map's entry is its own page, a
/// top-level list or map keeps its page, and a map's entry or a list's
/// item never counts, whatever its name.
#[test]
fn an_issue_shows_on_the_deepest_page_along_its_escaped_path() {
    let order = json!({"type":"array", "items":{"type":"string"}});
    let schema = schema(json!({
        "order": order.clone(),
        "group": {"type":"object", "properties": {"order": order.clone(), "on": {"type":"boolean"}}},
        "models": {"type":"object", "additionalProperties": {"type":"object", "properties": {
            "only_for": order.clone(),
            "name": {"type":"string"}
        }}},
        "limits": {"type":"object", "additionalProperties": {"type":"integer"}}
    }));
    for (issue, page) in [
        ("/order/0", Some("/order")),
        ("/order", Some("/order")),
        ("/group/on", None),
        ("/group/order/1", Some("/group/order")),
        ("/limits/a~1b", Some("/limits")),
        ("/models/a~1b~0c", Some("/models")),
        ("/models/a~1b~0c/name", Some("/models")),
        ("/models/a~1b~0c/only_for", Some("/models/a~1b~0c/only_for")),
        (
            "/models/a~1b~0c/only_for/2",
            Some("/models/a~1b~0c/only_for"),
        ),
        // An entry named like a member is still only an entry.
        (
            "/models/only_for/only_for/0",
            Some("/models/only_for/only_for"),
        ),
    ] {
        assert_eq!(owner_page(&schema, issue), page, "the page for {issue}");
    }
}

/// A page at `level` of the settings `properties` declare, read with
/// `effective` and `sources` and the default layer `defaults`.
fn read_page(
    properties: Value,
    level: Level,
    (effective, sources, defaults): (Value, Value, Value),
) -> (SettingsState, Reads, Read) {
    let (mut state, mut reads, read) = level_page(properties, level);
    let mut shown = test_data::show(&read, Half::Shown, 3, effective.clone(), sources);
    test_data::layer(&mut shown, "default", None, None, defaults);
    let above = test_data::show(&read, Half::Above, 3, effective, json!({}));
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    (state, reads, read)
}

/// A value no one set is Not set, and one the module declares a default
/// for that the reply left out is Unknown: neither is ever Off. Under
/// Everywhere a missing switch with a default is Unknown and has no
/// control; one with no default is Not set.
#[test]
fn a_missing_value_is_not_set_or_unknown_never_off() {
    let properties = json!({
        "on": {"type":"boolean", "default": true},
        "flag": {"type":"boolean"},
        "limit": {"type":"integer", "default": 10},
        "maybe": {"type":"integer"},
        "mode": {"type":"string", "enum": ["a", "b"], "default": "a"}
    });
    let (state, reads, read) = read_page(
        properties,
        Level::User,
        (
            json!({"limit": 10, "mode": "b"}),
            json!({"/limit": "default", "/mode": "user"}),
            json!({"on": true, "limit": 10, "mode": "a"}),
        ),
    );
    let tag = |path| level_line(&state, &reads, read.key(), path).tag.unwrap();
    assert_eq!(
        tag("/on"),
        Tag::Unknown,
        "a missing global switch is no Off"
    );
    assert!(!tag("/on").usable() && tag("/on").read_again());
    assert_eq!(
        tag("/on").reason("Demo").as_deref(),
        Some("Demo didn\u{2019}t report this value.")
    );
    assert_eq!(tag("/flag"), Tag::NotSet);
    assert!(tag("/flag").usable() && !tag("/flag").read_again());
    assert_eq!(tag("/maybe"), Tag::NotSet);
    assert_eq!(tag("/limit"), Tag::Default);
    assert_eq!(tag("/mode"), Tag::SetHere);
    assert_eq!(Tag::NotSet.words(), "Not set");
    let on = level_line(&state, &reads, read.key(), "/on");
    assert_eq!(on.preview, Preview::Value(None));
}

#[test]
fn optional_panel_defaults_only_apply_inside_a_configured_panel() {
    let routing: Value = serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .unwrap();
    let properties = json!({"panels": routing["properties"]["panels"]});
    let (mut state, reads, read) = read_page(
        properties.clone(),
        Level::User,
        (
            json!({"panels":{}}),
            json!({"/panels":"default"}),
            json!({"panels":{}}),
        ),
    );
    for path in ["/panels/audit/extra", "/panels/design_review/extra"] {
        let line = level_line(&state, &reads, read.key(), path);
        assert_eq!(line.tag, Some(Tag::NotSet), "{path}");
        assert_eq!(line.preview, Preview::Value(None));
        assert!(!line.dot && line.reset.is_none() && line.clear.is_none());
    }
    // Editing one field must not silently fill either required sibling.
    let key = read.key();
    let mut form = state.draft_forms(key).unwrap();
    assert!(form.type_value("/panels/audit/extra", "2"));
    assert_eq!(form.draft().held().len(), 1);
    assert!(state.draft_plan_inputs(key).is_none());
    let mut form = state.draft_forms(key).unwrap();
    assert!(form.type_value("/panels/audit/top_k", "3"));
    assert!(form.stage("/panels/audit/by", EditAction::Set(json!("iq"))));
    assert_eq!(state.draft_plan_inputs(key).unwrap().1.len(), 3);

    let (state, reads, read) = read_page(
        properties,
        Level::User,
        (
            json!({"panels":{"audit":{"by":"iq", "top_k":3, "extra":0},"design_review":{"by":"iq", "top_k":3}}}),
            json!({"/panels/audit/extra":"default"}),
            json!({"panels":{}}),
        ),
    );
    let actual = level_line(&state, &reads, read.key(), "/panels/audit/extra");
    assert_eq!(actual.preview, Preview::Value(Some(json!(0))));
    assert_eq!(actual.tag, Some(Tag::Default));
    let missing = level_line(&state, &reads, read.key(), "/panels/design_review/extra");
    assert_eq!(missing.tag, Some(Tag::Unknown));
}

#[test]
fn only_an_absent_optional_object_can_leave_its_members_default_unset() {
    let properties = json!({
        "group": {"type":"object", "required":["must"], "properties":{
            "must":{"type":"object", "properties":{"x":{"type":"integer","default":1}}},
            "given":{"type":"object","default":{},"properties":{"x":{"type":"integer","default":1}}},
            "maybe":{"type":"object","properties":{"x":{"type":"integer","default":1}}},
            "wrong":{"type":"object","properties":{"x":{"type":"integer","default":1}}}
        }},
        "a/b~c":{"type":"object","properties":{"nested":{"type":"object","default":{},"properties":{"x":{"type":"integer","default":1}}}}}
    });
    let (state, reads, read) = read_page(
        properties,
        Level::User,
        (
            json!({"group":{"wrong":null}}),
            json!({}),
            json!({"group":{"maybe":{"x":1}}}),
        ),
    );
    for path in [
        "/group/must/x",
        "/group/given/x",
        "/group/maybe/x",
        "/group/wrong/x",
    ] {
        assert_eq!(
            level_line(&state, &reads, read.key(), path).tag,
            Some(Tag::Unknown),
            "{path}"
        );
    }
    assert_eq!(
        level_line(&state, &reads, read.key(), "/a~1b~0c/nested/x").tag,
        Some(Tag::NotSet)
    );
}

/// A value of a kind the setting doesn't take is Unavailable, never shown
/// in its control: a switch holding text is not Off.
#[test]
fn a_value_the_setting_does_not_take_is_unavailable() {
    let (state, reads, read) = read_page(
        json!({
            "on": {"type":"boolean", "default": false},
            "mode": {"type":"string", "enum": ["a", "b"]},
            "list": {"type":"array", "items": {"type":"string"}}
        }),
        Level::User,
        (
            json!({"on": "yes", "mode": "c", "list": "x"}),
            json!({"/on": "user", "/mode": "user", "/list": "user"}),
            json!({"on": false}),
        ),
    );
    for path in ["/on", "/mode", "/list"] {
        let tag = level_line(&state, &reads, read.key(), path).tag.unwrap();
        assert_eq!(tag, Tag::Unreadable, "{path}");
        assert!(!tag.usable() && tag.read_again());
    }
}

/// A change the person made is Edited, one that breaks a bound is Out of
/// range, and other broken rules Need a fix: never passed off as saved.
#[test]
fn an_edited_row_says_so_and_a_broken_bound_is_out_of_range() {
    let (mut state, reads, read) = read_page(
        json!({
            "limit": {"type":"integer", "minimum": 100, "maximum": 10000, "default": 800},
            "name": {"type":"string", "pattern": "^[a-z]+$", "default": "abc"},
            "on": {"type":"boolean", "default": false}
        }),
        Level::User,
        (
            json!({"limit": 800, "name": "abc", "on": false}),
            json!({"/limit": "user", "/name": "default", "/on": "default"}),
            json!({"limit": 800, "name": "abc", "on": false}),
        ),
    );
    let mut forms = state.draft_forms(read.key()).unwrap();
    assert!(forms.stage("/on", EditAction::Set(json!(true))));
    assert!(forms.type_value("/limit", "50"));
    assert!(forms.type_value("/name", "A1"));
    let tag =
        |state: &SettingsState, path| level_line(state, &reads, read.key(), path).tag.unwrap();
    assert_eq!(tag(&state, "/on"), Tag::Edited);
    assert_eq!(tag(&state, "/limit"), Tag::Invalid { range: true });
    assert_eq!(tag(&state, "/limit").words(), "Out of range");
    assert_eq!(tag(&state, "/name"), Tag::Invalid { range: false });
    // A number that isn't one breaks no bound.
    let mut forms = state.draft_forms(read.key()).unwrap();
    assert!(forms.type_value("/limit", "lots"));
    assert_eq!(tag(&state, "/limit"), Tag::Invalid { range: false });
}

/// Values left from a read the latest one couldn't replace are Out of
/// date; a read still under way leaves the tags as they were.
#[test]
fn values_from_an_earlier_read_are_out_of_date_once_the_latest_read_fails() {
    let (mut state, mut reads, read) = read_page(
        json!({
            "limit": {"type":"integer", "default": 10},
            "on": {"type":"boolean", "default": true}
        }),
        Level::User,
        (
            json!({"limit": 20}),
            json!({"/limit": "user"}),
            json!({"limit": 10, "on": true}),
        ),
    );
    let key = read.key().clone();
    let again = reads.begin(key.clone(), None, &[], 0).unwrap();
    let tag = |state: &SettingsState, reads: &Reads| level_line(state, reads, &key, "/limit").tag;
    assert_eq!(tag(&state, &reads), Some(Tag::SetHere), "still reading");
    reads.receive(&mut state, &again, Half::Shown, None);
    assert_eq!(tag(&state, &reads), Some(Tag::Stale));
    assert_eq!(
        level_line(&state, &reads, &key, "/on").tag,
        Some(Tag::Unknown),
        "a value the reply left out still has no control"
    );
    assert_eq!(
        Tag::Stale.reason("Demo").as_deref(),
        Some("This value is from an earlier read.")
    );
    let line = level_line(&state, &reads, &key, "/limit");
    assert_eq!(
        line.preview,
        Preview::Value(Some(json!(20))),
        "the value stays"
    );
}

/// An item of a list takes the list's own source, which the daemon gives
/// the list as a whole. A member of an object or a map's entry with no
/// source of its own takes none from the object or the map around it.
#[test]
fn a_list_item_takes_its_lists_source_and_a_member_never_its_maps() {
    let (state, reads, read) = read_page(
        json!({
            "order": {"type":"array", "items": {"type":"string"}},
            "m": {"type":"object", "additionalProperties": {
                "type":"object", "properties": {"a": {"type":"integer"}}
            }}
        }),
        Level::Project("P".into()),
        (
            json!({"order": ["x"], "m": {"k": {"a": 1}}}),
            json!({"/order": "user", "/m": "user"}),
            json!({}),
        ),
    );
    let fields = &state.schemas["demo"].as_ref().unwrap().fields;
    let rows = LevelRows::new(&state, &reads, read.key(), &[]).unwrap();
    let order = find(fields, "/order");
    let item = rows.line(order.items.as_deref().unwrap(), "/order/0", ROW, "Demo");
    assert_eq!(item.tag, Some(Tag::inherited(Origin::Everywhere)));
    assert_eq!(item.tag.as_ref().map(Tag::words), Some("From Everywhere"));
    let entry = find(fields, "/m").additional_properties.as_deref().unwrap();
    let member = rows.line(&entry.children[0], "/m/k/a", ROW, "Demo");
    assert_eq!(member.tag, None, "the map's source is not the member's");
    assert_eq!(member.source, None);
}

/// A setting is drawn on the page of the deepest setting around it whose
/// values open a page, and one whose own values open a page on that page
/// too; a table's page draws every one of its columns' keys; and a
/// setting in an entry of named settings is drawn only inside that entry.
#[test]
fn a_setting_is_drawn_only_on_its_own_pages() {
    let schema = schema(json!({
        "names": {"type":"array", "items":{"type":"string"}},
        "group": {"type":"object", "properties": {"on": {"type":"boolean"}}},
        "rules": {"type":"object", "properties": {"named": {"type":"boolean"}},
            "additionalProperties": {"type":"object", "properties": {
                "on": {"type":"boolean"},
                "hosts": {"type":"array", "items":{"type":"string"}}}}},
        "limits": {"type":"object", "x-ck-table":"per_model",
            "patternProperties":{"^.+$":{"type":"integer"}}},
        "streaming": {"type":"object", "x-ck-table":"per_model",
            "patternProperties":{"^.+$":{"type":"boolean"}}}
    }));
    for (page, path, drawn) in [
        (None, "/names", true),
        (Some("/names"), "/names", true),
        (Some("/names"), "/names/0", true),
        (None, "/names/0", false),
        (None, "/group/on", true),
        (Some("/names"), "/group/on", false),
        (Some("/rules"), "/rules/a~1b/on", true),
        (None, "/rules/a~1b/on", false),
        (Some("/rules"), "/rules/a~1b/hosts", true),
        (Some("/rules/a~1b/hosts"), "/rules/a~1b/hosts/0", true),
        (Some("/rules"), "/rules/a~1b/hosts/0", false),
        (Some("/limits"), "/streaming/m", true),
        (Some("/streaming"), "/limits/m", true),
        (Some("/names"), "/limits/m", false),
    ] {
        assert_eq!(drawn_on(&schema, page, path), drawn, "{path} on {page:?}");
    }
    assert_eq!(
        entry_of(&schema, Some("/rules"), "/rules/a~1b/on"),
        Some("/rules/a~1b")
    );
    assert_eq!(
        entry_of(&schema, Some("/rules"), "/rules/a~1b"),
        Some("/rules/a~1b")
    );
    assert_eq!(entry_of(&schema, Some("/rules"), "/rules/named"), None);
    assert_eq!(entry_of(&schema, Some("/limits"), "/limits/m"), None);
    assert_eq!(entry_of(&schema, Some("/names"), "/names/0"), None);
}

/// An item the reply wrote wrong stays unavailable once the person changes
/// another item of its list: the issue the whole list's check then raises
/// on that item never turns it into a control.
#[test]
fn a_malformed_item_stays_unavailable_when_its_list_is_changed() {
    let (mut state, reads, read) = read_page(
        json!({"flags": {"type":"array", "items": {"type":"boolean"}}}),
        Level::User,
        (
            json!({"flags": [false, "x"]}),
            json!({"/flags": "user"}),
            json!({}),
        ),
    );
    let mut forms = state.draft_forms(read.key()).unwrap();
    assert!(forms.list_edit(
        "/flags",
        super::super::editing::ListEdit::Set(0, json!(true))
    ));
    assert!(
        state.drafts[read.key()]
            .issues()
            .values()
            .any(|issue| issue.path == "/flags/1")
    );
    let fields = &state.schemas["demo"].as_ref().unwrap().fields;
    let item = find(fields, "/flags").items.as_deref().unwrap();
    let rows = LevelRows::new(&state, &reads, read.key(), &[]).unwrap();
    assert_eq!(
        rows.line(item, "/flags/1", ROW, "Demo").tag,
        Some(Tag::Unreadable)
    );
    assert_eq!(
        Tag::Unreadable.reason("Demo").as_deref(),
        Some("Demo reported an invalid value for this setting.")
    );
}

/// The module page filters hidden columns before choosing the table's
/// row. Pressing the remaining column must follow the same order.
#[test]
fn a_table_takes_its_place_at_the_first_visible_column() {
    use super::super::depth::{Depth, shown_rows};
    let schema = schema(json!({
        "mode": {"type":"boolean"},
        "limits": {"type":"object", "x-ck-table":"per_model",
            "x-ck-shown-when":{"setting":"/mode", "equals":true},
            "patternProperties":{"^.+$":{"type":"integer"}}},
        "streaming": {"type":"object", "x-ck-table":"per_model",
            "patternProperties":{"^.+$":{"type":"boolean"}}}
    }));
    for (mode, first) in [(true, "/limits"), (false, "/streaming")] {
        let value = |path: &str| (path == "/mode").then(|| json!(mode));
        let sight = Sight {
            at: Depth::Expert,
            reveal: None,
            value_of: &value,
        };
        let mut section = super::super::form_sections(&schema.fields).remove(0);
        let hidden = super::super::dependencies::hidden_now(&schema, &value);
        section
            .fields
            .retain(|field| !hidden.contains(&field.pointer));
        let rows = shown_rows(&section, sight.at, None);
        let columns = rows
            .iter()
            .filter(|field| forms::table_of(field).is_some())
            .map(|field| field.pointer.as_str())
            .collect::<Vec<_>>();
        assert_eq!(columns, [first]);
        for column in ["/limits", "/streaming"] {
            assert_eq!(
                shown_now(&schema, &Level::User, None, column, &|_| false, &sight),
                column == first,
                "{column} with mode={mode}"
            );
        }
    }
}

/// A control on the module's page acts only while its row shows by the
/// rules that lay the page out: the switch's depth or a search's reveal,
/// a section folded behind its feature, a shown-when condition, a setting
/// only Everywhere changes at a project, and, inside a row, each member's
/// own depth.
#[test]
fn a_setting_is_shown_now_by_the_rules_that_lay_out_its_page() {
    use super::super::depth::Depth;
    let schema = schema(json!({
        "plain": {"type":"boolean", "x-ck-level":"simple"},
        "special": {"type":"boolean", "x-ck-level":"expert"},
        "mode": {"type":"string", "enum":["a","b"], "x-ck-level":"simple"},
        "extra": {"type":"integer", "x-ck-level":"simple",
            "x-ck-shown-when": {"setting":"/mode", "equals":"b"}},
        "mine": {"type":"boolean", "x-ck-level":"simple", "x-ck-layers":["user"]},
        "grp": {"type":"object", "properties": {"inner": {"type":"object", "properties": {
            "a": {"type":"boolean", "x-ck-level":"simple"},
            "b": {"type":"boolean", "x-ck-level":"expert"}
        }}}}
    }));
    let shown =
        |path: &str, at: Depth, reveal: Option<&str>, mode: &str, folded: bool, level: Level| {
            let value_of = |at: &str| (at == "/mode").then(|| json!(mode));
            let sight = Sight {
                at,
                reveal,
                value_of: &value_of,
            };
            shown_now(
                &schema,
                &level,
                None,
                path,
                &|section| folded && section == "/grp",
                &sight,
            )
        };
    let simple = |path| shown(path, Depth::Simple, None, "a", false, Level::User);
    assert!(simple("/plain"));
    assert!(!simple("/special"), "Simple hides an Expert setting");
    assert!(shown(
        "/special",
        Depth::Expert,
        None,
        "a",
        false,
        Level::User
    ));
    assert!(
        shown(
            "/special",
            Depth::Simple,
            Some("/special"),
            "a",
            false,
            Level::User
        ),
        "a search's reveal shows it whatever the switch shows"
    );
    assert!(!simple("/extra"), "its condition doesn't hold");
    assert!(shown(
        "/extra",
        Depth::Simple,
        None,
        "b",
        false,
        Level::User
    ));
    assert!(simple("/grp/inner/a"));
    assert!(!simple("/grp/inner/b"), "a member keeps its own depth");
    assert!(shown(
        "/grp/inner/b",
        Depth::Expert,
        None,
        "a",
        false,
        Level::User
    ));
    assert!(shown(
        "/grp/inner/b",
        Depth::Simple,
        Some("/grp/inner/b"),
        "a",
        false,
        Level::User
    ));
    assert!(
        !shown("/grp/inner/a", Depth::Simple, None, "a", true, Level::User),
        "its section is folded"
    );
    assert!(simple("/mine"));
    assert!(
        !shown(
            "/mine",
            Depth::Simple,
            None,
            "a",
            false,
            Level::Project("P".into())
        ),
        "only Everywhere changes it: a project's page links there instead"
    );
}
