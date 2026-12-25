//! Which models a setting may take, and adding a model as a map's key with
//! its values as one draft change.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::editing::{AddRefusal, DraftForms};
use crate::panes::settings::models::Offer;
use crate::panes::settings::state::SettingsState;
use crate::wire::head_model::Billing;
use crate::wire::settings::{DraftKey, ShowPair, decode_schema, decode_show, plan_request};

fn schema_of(module: &str, schema: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": "digest", "schema": schema
        }))
        .unwrap(),
    )
    .unwrap()
}

fn demo(properties: Value) -> Schema {
    schema_of("demo", json!({"type": "object", "properties": properties}))
}

fn user(document: Value) -> Value {
    json!({"layer": "user", "document": document})
}

fn workspace(document: Value) -> Value {
    json!({"layer": "workspace", "workspace_id": "W", "document": document})
}

fn shipped(document: Value) -> Value {
    json!({"layer": "default", "document": document})
}

/// Settings holding `schema` and one level's show, whose layers are
/// `layers` and whose combined value is `effective`.
fn settings(
    schema: Schema,
    level: Level,
    layers: Value,
    effective: Value,
) -> (SettingsState, DraftKey) {
    let key = DraftKey::new(schema.module_id.clone(), level);
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(&mut state, key.module_id.clone(), Ok(schema));
    let project_id = match &key.level {
        Level::User => None,
        Level::Workspace(_) => Some("anchor".to_owned()),
        Level::Project(id) => Some(id.clone()),
    };
    let show = |effective: &Value, layers: &Value| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": key.module_id, "base_generation": 1, "project_id": project_id,
                "effective": effective, "sources": {}, "layers": layers, "stamped": true
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let pair = ShowPair {
        shown: show(&effective, &layers),
        above: show(&effective, &json!([])),
    };
    assert!(state.accept_shows(key.clone(), pair));
    (state, key)
}

/// The edits the plan would send, each checked to be the draft's module's
/// and then written without it.
fn edits(form: &DraftForms<'_>) -> Value {
    let mut edits = plan_request(form.draft().held(), BTreeMap::new())["edits"].clone();
    for edit in edits.as_array_mut().unwrap() {
        let module = edit.as_object_mut().unwrap().remove("module_id");
        assert_eq!(module, Some(json!(form.key.module_id)));
    }
    edits
}

fn set(path: &str, value: Value) -> Value {
    json!({"layer": "user", "path": path, "set": value})
}

fn offer(provider: &str, model: &str) -> Offer {
    Offer {
        provider: provider.into(),
        model: model.into(),
        billing: Billing::Unknown,
    }
}

fn keys(map: &str) -> ModelTarget<'_> {
    ModelTarget::Keys(map)
}

fn display_hints() -> Schema {
    decode_schema(fixture_bytes!(
        "config-settings-v1/schema-display-hints.reply.json"
    ))
    .unwrap()
}

/// The magic-context schema from the census, its four model maps marked
/// as keyed by models where `annotate` says so, as the daemon serves them
/// now; the census copy predates the mark.
fn magic_context(module: &str, annotate: bool, extra: Option<(&str, Value)>) -> Schema {
    let mut raw: Value =
        serde_json::from_slice(fixture_bytes!("settings-census/magic-context.schema.json"))
            .unwrap();
    for path in [
        &["execute_threshold_percentage"][..],
        &["execute_threshold_tokens"],
        &["keep_reasoning_tokens"],
        &["prompt_surface", "models"],
    ] {
        let declaration = path
            .iter()
            .fold(&mut raw, |at, name| &mut at["properties"][name]);
        assert!(declaration.is_object(), "{path:?} is in the census schema");
        if annotate {
            declaration["x-ck-key-kind"] = json!("model_ref");
        }
        if let Some((name, value)) = &extra {
            declaration[*name] = value.clone();
        }
    }
    schema_of(module, raw)
}

/// A map keyed by models that also declares one setting of its own.
fn thresholds() -> Schema {
    demo(json!({
        "limits": {"type": "object", "x-ck-key-kind": "model_ref",
            "properties": {"sample/fixed": {"type": "number", "default": 1}},
            "patternProperties": {"^[a-z]+/[a-z0-9./-]+$":
                {"type": "number", "default": 65, "minimum": 20, "maximum": 90}}},
        "note": {"type": "string"}
    }))
}

/// A table of two model maps: an integer limit from 0 to 100 and a switch,
/// each with the default given, or none.
fn table(limit: Option<i64>, stream: Option<bool>) -> Schema {
    let mut limit_value = json!({"type": "integer", "minimum": 0, "maximum": 100});
    if let Some(default) = limit {
        limit_value["default"] = json!(default);
    }
    let mut stream_value = json!({"type": "boolean"});
    if let Some(default) = stream {
        stream_value["default"] = json!(default);
    }
    demo(json!({
        "limit": {"type": "object", "x-ck-key-kind": "model_ref", "x-ck-table": "per_model",
            "patternProperties": {"^\\S+$": limit_value}},
        "stream": {"type": "object", "x-ck-key-kind": "model_ref", "x-ck-table": "per_model",
            "patternProperties": {"^\\S+$": stream_value}},
        "note": {"type": "string"}
    }))
}

#[test]
fn a_map_key_is_checked_in_the_order_adding_a_key_checks_it() {
    let saved = json!({"limits": {"sample/fixed": 2, "openai/x": 50, "Up/x": 40}});
    let (mut state, key) = settings(
        thresholds(),
        Level::User,
        json!([user(saved.clone())]),
        saved,
    );
    let mut form = state.draft_forms(&key).unwrap();
    for (id, expected) in [
        // A declared setting of the map comes first, even when this level holds it.
        ("sample/fixed", Some(Restriction::NotAllowed)),
        ("openai/x", Some(Restriction::AlreadySet)),
        // A held key the pattern refuses is already set, as adding it says.
        ("Up/x", Some(Restriction::AlreadySet)),
        ("Other/y", Some(Restriction::NotAllowed)),
        ("openai/new", None),
    ] {
        assert_eq!(
            form.model_restriction(keys("/limits"), id),
            expected,
            "{id}"
        );
    }
    assert!(form.stage("/note", EditAction::Set(json!("kept"))));
    let before = form.draft().clone();
    for (id, refusal) in [
        ("sample/fixed", Restriction::NotAllowed),
        ("openai/x", Restriction::AlreadySet),
        ("Other/y", Restriction::NotAllowed),
    ] {
        assert_eq!(
            form.add_model_key("/limits", id, &[("/limits".into(), json!(70))]),
            Err(ModelAddRefusal::Restricted(refusal)),
            "{id}"
        );
        assert_eq!(form.draft(), &before, "{id} staged nothing");
    }
    assert_eq!(form.preview("/limits/sample~1fixed"), Some(json!(2)));
    assert_eq!(
        form.add_model_key("/limits", "openai/new", &[]),
        Ok(vec!["/limits/openai~1new".to_owned()])
    );
    assert_eq!(
        edits(&form),
        json!([
            set("/note", json!("kept")),
            set("/limits/openai~1new", json!(65))
        ])
    );
}

#[test]
fn a_model_whose_name_starts_with_its_provider_is_its_own_key() {
    let saved = json!({"m": {"p/m": 3, "anthropic/claude-x-fast": 1, "sonnet": 2}});
    let schema = demo(json!({"m": {"type": "object", "x-ck-key-kind": "model_ref",
        "patternProperties": {"^\\S+$": {"type": "integer", "default": 7}}}}));
    let (mut state, key) = settings(schema, Level::User, json!([user(saved.clone())]), saved);
    let mut form = state.draft_forms(&key).unwrap();
    let (short, long) = (offer("p", "m"), offer("p", "p/m"));
    // Both look the same model's name up, which is why names never decide.
    assert_eq!(short.name_id(), long.name_id());
    assert_eq!(long.value(), "p/p/m");
    assert_eq!(
        form.model_restriction(keys("/m"), &short.value()),
        Some(Restriction::AlreadySet)
    );
    assert_eq!(form.model_restriction(keys("/m"), &long.value()), None);
    assert_eq!(
        form.add_model_key("/m", &long.value(), &[]),
        Ok(vec!["/m/p~1p~1m".to_owned()])
    );
    assert_eq!(edits(&form), json!([set("/m/p~1p~1m", json!(7))]));
    // Every saved key keeps its own spelling and value.
    assert_eq!(
        form.preview("/m"),
        Some(json!({"p/m": 3, "anthropic/claude-x-fast": 1, "sonnet": 2, "p/p/m": 7}))
    );
    assert_eq!(
        form.model_restriction(keys("/m"), &long.value()),
        Some(Restriction::AlreadySet)
    );
}

#[test]
fn the_display_hints_table_adds_one_model_to_every_column_it_can_set() {
    let (mut state, key) = settings(
        display_hints(),
        Level::User,
        json!([user(json!({}))]),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    for map in ["/output_limits", "/streaming"] {
        let columns = form.model_columns(map).unwrap();
        let shape: Vec<_> = columns
            .iter()
            .map(|c| {
                (
                    c.path.as_str(),
                    c.control,
                    c.available,
                    c.start(),
                    c.percent,
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                (
                    "/output_limits",
                    Scalar::Number,
                    true,
                    Some(json!(4096)),
                    false
                ),
                ("/streaming", Scalar::Switch, true, Some(json!(true)), false),
            ]
        );
    }
    // The table's key pattern takes no dot.
    assert_eq!(
        form.model_restriction(keys("/output_limits"), "openai/gpt-6.1-sol"),
        Some(Restriction::NotAllowed)
    );
    assert!(form.stage("/default_model", EditAction::Set(json!("sample/other"))));
    let before = form.draft().clone();
    assert_eq!(
        form.add_model_key("/output_limits", "openai/gpt-6.1-sol", &[]),
        Err(ModelAddRefusal::Restricted(Restriction::NotAllowed))
    );
    assert_eq!(form.draft(), &before);

    // A valid first column and a refused later one stage nothing.
    for chosen in [
        vec![
            ("/output_limits".to_owned(), json!(100)),
            ("/streaming".to_owned(), json!("yes")),
        ],
        vec![("/elsewhere".to_owned(), json!(1))],
        vec![
            ("/streaming".to_owned(), json!(true)),
            ("/streaming".to_owned(), json!(false)),
        ],
    ] {
        assert!(matches!(
            form.add_model_key("/output_limits", "sample/fast", &chosen),
            Err(ModelAddRefusal::Invalid(_))
        ));
        assert_eq!(form.draft(), &before);
    }

    assert_eq!(
        form.add_model_key(
            "/streaming",
            "sample/fast",
            &[("/streaming".into(), json!(false))]
        ),
        Ok(vec![
            "/output_limits/sample~1fast".to_owned(),
            "/streaming/sample~1fast".to_owned()
        ])
    );
    assert_eq!(
        edits(&form),
        json!([
            set("/default_model", json!("sample/other")),
            set("/output_limits/sample~1fast", json!(4096)),
            set("/streaming/sample~1fast", json!(false)),
        ])
    );
    assert!(form.draft().issues().is_empty());
    assert!(!form.draft().waiting("/output_limits/sample~1fast"));
    // Added in this unsent draft, so it is already set.
    assert_eq!(
        form.model_restriction(keys("/output_limits"), "sample/fast"),
        Some(Restriction::AlreadySet)
    );
}

#[test]
fn at_workspace_a_column_only_the_user_sets_is_left_out() {
    let layers = json!([
        user(json!({"output_limits": {"sample/user": 2048}})),
        workspace(json!({}))
    ]);
    let effective = json!({"output_limits": {"sample/user": 2048}});
    let (mut state, key) = settings(
        display_hints(),
        Level::Workspace("W".into()),
        layers,
        effective,
    );
    let mut form = state.draft_forms(&key).unwrap();
    let available: Vec<_> = form
        .model_columns("/streaming")
        .unwrap()
        .iter()
        .map(|column| (column.path.clone(), column.available))
        .collect();
    assert_eq!(
        available,
        [
            ("/output_limits".to_owned(), false),
            ("/streaming".to_owned(), true)
        ]
    );
    // Set only at the user level, so this level may set it too.
    assert_eq!(
        form.model_restriction(keys("/streaming"), "sample/user"),
        None
    );
    assert_eq!(
        form.add_model_key(
            "/streaming",
            "sample/user",
            &[("/output_limits".into(), json!(100))]
        ),
        Err(ModelAddRefusal::Invalid("/output_limits".into()))
    );
    assert!(form.draft().held().is_empty());
    assert_eq!(
        form.add_model_key(
            "/streaming",
            "sample/user",
            &[("/streaming".into(), json!(false))]
        ),
        Ok(vec!["/streaming/sample~1user".to_owned()])
    );
    assert_eq!(
        edits(&form),
        json!([{"layer": "workspace", "workspace_id": "W",
            "path": "/streaming/sample~1user", "set": false}])
    );
}

#[test]
fn already_set_reads_only_this_levels_own_keys_with_the_draft_applied() {
    // Only shipped by the module: offered, though the page shows it.
    let effective = json!({"streaming": {"sample/shipped": false}});
    let layers = json!([shipped(effective.clone()), user(json!({}))]);
    let (mut state, key) = settings(display_hints(), Level::User, layers, effective);
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        form.add_key("/streaming", "sample/shipped"),
        Err(AddRefusal::Duplicate),
        "naming a key by hand checks what the page shows"
    );
    assert_eq!(
        form.model_restriction(keys("/streaming"), "sample/shipped"),
        None
    );
    assert_eq!(form.level_value("/streaming/sample~1shipped"), None);
    assert!(
        form.add_model_key("/streaming", "sample/shipped", &[])
            .is_ok()
    );

    // Held by one column only: the table's key is already set.
    let saved = json!({"streaming": {"sample/s": false}});
    let (mut state, key) = settings(
        display_hints(),
        Level::User,
        json!([user(saved.clone())]),
        saved,
    );
    let form = state.draft_forms(&key).unwrap();
    assert_eq!(
        form.model_restriction(keys("/output_limits"), "sample/s"),
        Some(Restriction::AlreadySet)
    );

    // Taken out in the unsent draft: offered again, and set in place.
    let saved = json!({"output_limits": {"sample/kept": 1000}});
    for (value, expected) in [
        (
            2000,
            json!([
                set("/output_limits/sample~1kept", json!(2000)),
                set("/streaming/sample~1kept", json!(true))
            ]),
        ),
        // The saved value again: the removal is simply dropped.
        (1000, json!([set("/streaming/sample~1kept", json!(true))])),
    ] {
        let (mut state, key) = settings(
            display_hints(),
            Level::User,
            json!([user(saved.clone())]),
            saved.clone(),
        );
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.stage("/output_limits/sample~1kept", EditAction::Remove));
        assert_eq!(
            form.model_restriction(keys("/output_limits"), "sample/kept"),
            None
        );
        assert!(
            form.add_model_key(
                "/output_limits",
                "sample/kept",
                &[("/output_limits".into(), json!(value))]
            )
            .is_ok()
        );
        assert_eq!(edits(&form), expected);
        assert_eq!(
            form.level_value("/output_limits/sample~1kept"),
            Some(json!(value))
        );
    }
}

#[test]
fn a_column_without_a_default_is_written_only_once_given_a_value() {
    // No column has a default: nothing to add until one is given.
    for (column, value) in [("/stream", json!(false)), ("/limit", json!(0))] {
        let (mut state, key) = settings(
            table(None, None),
            Level::User,
            json!([user(json!({}))]),
            json!({}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        assert_eq!(
            form.model_add_writes("/limit", "p/m", &[]),
            Err(ModelAddRefusal::NothingToWrite)
        );
        assert_eq!(
            form.add_model_key("/limit", "p/m", &[]),
            Err(ModelAddRefusal::NothingToWrite)
        );
        assert!(form.draft().is_empty());
        let path = format!("{column}/p~1m");
        assert_eq!(
            form.add_model_key("/limit", "p/m", &[(column.into(), value.clone())]),
            Ok(vec![path.clone()])
        );
        assert_eq!(edits(&form), json!([set(&path, value)]));
    }

    // The defaulted column is written; the switch only once it is toggled.
    let (mut state, key) = settings(
        table(Some(50), None),
        Level::User,
        json!([user(json!({}))]),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        form.model_columns("/stream")
            .unwrap()
            .iter()
            .map(ModelColumn::start)
            .collect::<Vec<_>>(),
        [Some(json!(50)), None]
    );
    assert_eq!(
        form.model_add_writes("/stream", "p/m", &[]),
        Ok(vec![("/limit/p~1m".to_owned(), json!(50))])
    );
    let toggled = [("/stream".to_owned(), json!(true))];
    assert_eq!(
        form.model_add_writes("/stream", "p/m", &toggled),
        Ok(vec![
            ("/limit/p~1m".to_owned(), json!(50)),
            ("/stream/p~1m".to_owned(), json!(true))
        ])
    );

    // Out of bounds in the first column, or the wrong kind in the later
    // one: the draft, its other edit included, stays as it was.
    assert!(form.stage("/note", EditAction::Set(json!("kept"))));
    let before = form.draft().clone();
    for (chosen, refused) in [
        (vec![("/limit".to_owned(), json!(101))], "/limit"),
        (
            vec![
                ("/limit".to_owned(), json!(60)),
                ("/stream".to_owned(), json!("on")),
            ],
            "/stream",
        ),
    ] {
        assert_eq!(
            form.add_model_key("/stream", "p/m", &chosen),
            Err(ModelAddRefusal::Invalid(refused.into()))
        );
        assert_eq!(form.draft(), &before);
    }
    assert!(form.add_model_key("/stream", "p/m", &toggled).is_ok());
    assert_eq!(
        edits(&form),
        json!([
            set("/note", json!("kept")),
            set("/limit/p~1m", json!(50)),
            set("/stream/p~1m", json!(true))
        ])
    );
}

fn column<'a>(form: &DraftForms<'a>, map: &str) -> ModelColumn<'a> {
    let mut columns = form.model_columns(map).unwrap();
    assert_eq!(columns.len(), 1, "{map}");
    columns.remove(0)
}

#[test]
fn each_entry_takes_its_own_declarations_default_and_bounds() {
    let saved = json!({"execute_threshold_percentage": {"default": 50}});
    let (mut state, key) = settings(
        magic_context("magic-context", true, None),
        Level::User,
        json!([user(saved.clone())]),
        saved,
    );
    let mut form = state.draft_forms(&key).unwrap();

    let threshold = column(&form, "/execute_threshold_percentage");
    assert!(threshold.percent);
    assert_eq!(threshold.control, Scalar::Number);
    // The declaration's 65, not the 50 saved for models without their own.
    assert_eq!(threshold.start(), Some(json!(65)));
    for (typed, read) in [
        ("20", Some(json!(20.0))),
        ("90", Some(json!(90.0))),
        ("65.5", Some(json!(65.5))),
        ("19.9", None),
        ("90.5", None),
    ] {
        assert_eq!(threshold.read(typed), read, "{typed}");
    }

    let tokens = column(&form, "/execute_threshold_tokens");
    assert!(!tokens.percent);
    assert_eq!(tokens.start(), Some(json!(5000)));
    for (typed, read) in [
        ("2000000", Some(json!(2_000_000))),
        ("2,000,000", Some(json!(2_000_000))),
        ("5000.5", None),
        ("4999", None),
        ("2000001", None),
    ] {
        assert_eq!(tokens.read(typed), read, "{typed}");
    }
    assert!(!tokens.accepts(&json!(5000.5)));

    let reasoning = column(&form, "/keep_reasoning_tokens");
    assert!(!reasoning.percent);
    assert_eq!(reasoning.start(), Some(json!(10000)));
    for (typed, read) in [
        ("0", Some(json!(0))),
        ("1000000", Some(json!(1_000_000))),
        ("1000001", None),
        ("-1", None),
    ] {
        assert_eq!(reasoning.read(typed), read, "{typed}");
    }

    let presets = column(&form, "/prompt_surface/models");
    assert_eq!(presets.control, Scalar::Menu);
    assert_eq!(presets.start(), Some(json!("full")));

    let id = "openai/gpt-5";
    assert_eq!(
        form.add_model_key(
            "/execute_threshold_tokens",
            id,
            &[("/execute_threshold_tokens".into(), json!(5000.5))]
        ),
        Err(ModelAddRefusal::Invalid("/execute_threshold_tokens".into()))
    );
    for (map, value) in [
        ("/execute_threshold_percentage", json!(65.5)),
        ("/execute_threshold_tokens", json!(2_000_000)),
        ("/keep_reasoning_tokens", json!(0)),
        ("/prompt_surface/models", json!("light")),
    ] {
        assert!(
            form.add_model_key(map, id, &[(map.into(), value)]).is_ok(),
            "{map}"
        );
    }
    let held = edits(&form);
    let written: Vec<_> = held
        .as_array()
        .unwrap()
        .iter()
        .map(|edit| (edit["path"].as_str().unwrap(), edit["set"].clone()))
        .collect();
    assert_eq!(
        written,
        [
            ("/execute_threshold_percentage/openai~1gpt-5", json!(65.5)),
            ("/execute_threshold_tokens/openai~1gpt-5", json!(2_000_000)),
            ("/keep_reasoning_tokens/openai~1gpt-5", json!(0)),
            ("/prompt_surface/models/openai~1gpt-5", json!("light")),
        ]
    );
    // The saved Default is left as it was.
    assert_eq!(
        form.level_value("/execute_threshold_percentage/default"),
        Some(json!(50))
    );
}

#[test]
fn percent_takes_this_module_this_setting_and_the_model_mark_together() {
    let percent_of = |schema: Schema| {
        model_columns(&schema, &Level::User, "/execute_threshold_percentage")
            .map(|columns| columns[0].percent)
    };
    assert_eq!(
        percent_of(magic_context("magic-context", true, None)),
        Some(true)
    );
    assert_eq!(
        percent_of(magic_context(
            "magic-context",
            true,
            Some(("x-ck-future", json!(true)))
        )),
        Some(true),
        "other marks don't matter"
    );
    assert_eq!(
        percent_of(magic_context("another-module", true, None)),
        Some(false),
        "the same shape elsewhere is a plain number"
    );
    // Without the mark the map is not keyed by models: this choice doesn't
    // serve it at any of the four settings.
    let raw = magic_context("magic-context", false, None);
    for map in [
        "/execute_threshold_percentage",
        "/execute_threshold_tokens",
        "/keep_reasoning_tokens",
        "/prompt_surface/models",
    ] {
        assert!(model_columns(&raw, &Level::User, map).is_none(), "{map}");
    }
    let (mut state, key) = settings(raw, Level::User, json!([user(json!({}))]), json!({}));
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        form.model_restriction(keys("/execute_threshold_percentage"), "openai/gpt-5"),
        Some(Restriction::NotAllowed)
    );
    assert_eq!(
        form.add_model_key("/execute_threshold_percentage", "openai/gpt-5", &[]),
        Err(ModelAddRefusal::Unavailable)
    );
    assert!(form.draft().is_empty());
}

#[test]
fn a_menu_stores_the_choices_value_not_its_title() {
    let schema = demo(
        json!({"presets": {"type": "object", "x-ck-key-kind": "model_ref",
        "patternProperties": {"^\\S+$": {"type": "string", "default": "full", "oneOf": [
            {"const": "full", "title": "Full"}, {"const": "light", "title": "Light"}
        ]}}}}),
    );
    let (mut state, key) = settings(schema, Level::User, json!([user(json!({}))]), json!({}));
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        form.model_columns("/presets").unwrap()[0].control,
        Scalar::Menu
    );
    assert_eq!(
        form.add_model_key("/presets", "p/m", &[("/presets".into(), json!("Light"))]),
        Err(ModelAddRefusal::Invalid("/presets".into()))
    );
    assert!(form.draft().is_empty());
    assert!(
        form.add_model_key("/presets", "p/m", &[("/presets".into(), json!("light"))])
            .is_ok()
    );
    assert_eq!(edits(&form), json!([set("/presets/p~1m", json!("light"))]));
}

#[test]
fn a_map_whose_values_this_choice_cant_edit_takes_no_model() {
    let object = json!({"type": "object", "x-ck-key-kind": "model_ref",
        "additionalProperties": {"type": "object", "properties": {
            "only_for": {"type": "array", "items": {"type": "string"}}}}});
    let text = json!({"type": "object", "x-ck-key-kind": "model_ref",
        "patternProperties": {"^\\S+$": {"type": "string"}}});
    let unmarked = json!({"type": "object",
        "patternProperties": {"^\\S+$": {"type": "number", "default": 1}}});
    let column = |kind: &str, layers: Value| {
        json!({"type": "object", "x-ck-key-kind": "model_ref", "x-ck-table": "per_model",
            "x-ck-layers": layers, "patternProperties": {"^\\S+$": {"type": kind}}})
    };
    let schema = demo(json!({
        "object": object, "text": text, "unmarked": unmarked,
        "limit": column("integer", json!(["user", "workspace"])),
        "label": column("string", json!(["user"]))
    }));
    for map in ["/object", "/text", "/unmarked", "/limit"] {
        assert!(model_columns(&schema, &Level::User, map).is_none(), "{map}");
    }
    // Where the text column can't be set, the table is left with its number.
    let at_workspace = model_columns(&schema, &Level::Workspace("W".into()), "/limit").unwrap();
    assert_eq!(
        at_workspace
            .iter()
            .map(|column| (column.path.as_str(), column.available))
            .collect::<Vec<_>>(),
        [("/limit", true), ("/label", false)]
    );

    let saved = json!({"object": {"p/m": {"only_for": ["a"]}}});
    let (mut state, key) = settings(schema, Level::User, json!([user(saved.clone())]), saved);
    let mut form = state.draft_forms(&key).unwrap();
    for map in ["/object", "/text", "/unmarked"] {
        assert_eq!(
            form.model_restriction(keys(map), "p/new"),
            Some(Restriction::NotAllowed)
        );
        assert_eq!(
            form.add_model_key(map, "p/new", &[]),
            Err(ModelAddRefusal::Unavailable)
        );
    }
    assert!(form.draft().is_empty());
    // A saved entry still edits as before.
    assert!(form.list_edit("/object/p~1m/only_for", ListEdit::Append(json!("b"))));
    assert_eq!(
        edits(&form),
        json!([set("/object/p~1m/only_for", json!(["a", "b"]))])
    );
}

#[test]
fn a_model_value_follows_its_setting_or_its_lists_item_rule() {
    // The list's own rule is a list's, which no model passes: only its
    // items' rule can decide.
    let rule = "^[a-z]+/.+$";
    let schema = demo(json!({
        "main": {"type": "string", "x-ck-kind": "model_ref", "pattern": rule},
        "ladder": {"type": "array", "pattern": "^never$",
            "items": {"type": "string", "x-ck-kind": "model_ref", "pattern": rule}}
    }));
    let saved = json!({"main": "openai/a", "ladder": ["openai/a", "openai/b"]});
    let (mut state, key) = settings(schema, Level::User, json!([user(saved.clone())]), saved);
    let mut form = state.draft_forms(&key).unwrap();
    let targets = [
        ValueTarget::Field("/main"),
        ValueTarget::Item("/ladder", 0),
        ValueTarget::Append("/ladder"),
    ];
    for target in targets {
        assert_eq!(
            form.model_restriction(ModelTarget::Value(target), "Up/x"),
            Some(Restriction::NotAllowed),
            "{target:?}"
        );
        assert_eq!(
            form.pick_value(target, "Up/x"),
            Err(Restriction::NotAllowed)
        );
        // A value is never already set: lists keep repeats.
        assert_eq!(
            form.model_restriction(ModelTarget::Value(target), "openai/a"),
            None,
            "{target:?}"
        );
    }
    assert!(form.draft().is_empty());

    assert_eq!(
        form.pick_value(ValueTarget::Append("/ladder"), "openai/a"),
        Ok(true)
    );
    assert_eq!(
        form.preview("/ladder"),
        Some(json!(["openai/a", "openai/b", "openai/a"]))
    );
    assert_eq!(
        form.pick_value(ValueTarget::Item("/ladder", 0), "openai/c"),
        Ok(true)
    );
    assert_eq!(
        form.pick_value(ValueTarget::Field("/main"), "p/p/m"),
        Ok(true)
    );
    assert_eq!(
        edits(&form),
        json!([
            set("/ladder", json!(["openai/c", "openai/b", "openai/a"])),
            set("/main", json!("p/p/m"))
        ])
    );
}
