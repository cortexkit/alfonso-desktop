//! The review names the models a change is about. The schema is a small one
//! written here, with one setting for each way a module names a model. It
//! stands under AI Model Routing's id, whose list of a provider's models is
//! known by its path.

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::editing;
use crate::panes::settings::review::shown;
use crate::wire::model_names::ModelName;
use crate::wire::settings::{Level, decode_schema};

const SONNET: &str = "anthropic/claude-sonnet-5-5";

fn schema() -> Schema {
    let id = json!({"type": "string", "title": "Model"});
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "striatum", "schema_digest": "demo",
            "schema": {"type": "object", "properties": {
                "model": {"type": "string", "title": "Model", "x-ck-kind": "model_ref"},
                "order": {"type": "array", "title": "Order",
                    "items": {"type": "string", "x-ck-kind": "model_ref"}},
                "call": {"type": "string", "title": "Call model", "x-ck-kind": "model_ref",
                    "oneOf": [{"const": "openai/a", "title": "Live"},
                        {"const": "google/b", "title": "Live"}]},
                "text": {"type": "string", "title": "Text"},
                "overrides": {"type": "object", "title": "Model overrides",
                    "x-ck-key-kind": "model_ref",
                    "additionalProperties": {"type": "object", "properties": {
                        "size": {"type": "integer", "title": "Size"}}}},
                "providers": {"type": "object", "title": "Providers",
                    "additionalProperties": {"type": "object", "properties": {
                        "models": {"type": "array", "title": "Models", "items": id}}}}
            }}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn names() -> Names {
    let name = |name: &str| {
        Some(ModelName {
            name: name.into(),
            provider: None,
            variant: None,
        })
    };
    [
        (key_name_id(SONNET).unwrap(), name("Claude Sonnet 5.5")),
        (
            Kind::Of("openrouter".into())
                .name_id("org/family/model:free")
                .unwrap(),
            name("Family Free"),
        ),
        (key_name_id("openai/unnamed").unwrap(), None),
    ]
    .into_iter()
    .collect()
}

/// A change at `path` from nothing to `value`, named.
fn change(path: &str, value: &Value) -> Change {
    let schema = schema();
    let state = SettingsState::default();
    let field = known_field(&schema, path);
    let level = Level::User;
    let mut change = Change {
        label: shown::label(Some(&schema), path),
        path: path.into(),
        trail: shown::trail(Some(&schema), "striatum", path),
        saved: shown::side(&state, field, None, None, &level),
        draft: shown::side(&state, field, Some(value), None, &level),
        reader: None,
        inherited_by: Vec::new(),
        takes_effect: None,
        reasons: Vec::new(),
        also: Vec::new(),
        models: Mentions::of(Some(&schema), path),
    };
    change.name_models(&names());
    change
}

/// Each kind of setting for a model reads by the model's name with the
/// stored id after it. A model without a name, and a text that is no model,
/// read as they are stored.
#[test]
fn a_model_value_reads_by_its_name_with_its_id() {
    for (path, value, lines) in [
        (
            "/model",
            json!(SONNET),
            vec!["Claude Sonnet 5.5 (anthropic/claude-sonnet-5-5)"],
        ),
        ("/model", json!("openai/unnamed"), vec!["openai/unnamed"]),
        ("/model", json!("openai/unread"), vec!["openai/unread"]),
        ("/text", json!(SONNET), vec![SONNET]),
        // Two of the setting's own models share a title: the id tells them
        // apart, and none is taken for the other.
        ("/call", json!("google/b"), vec!["Live (google/b)"]),
        (
            "/order",
            json!(["openai/unnamed", SONNET]),
            vec![
                "1. openai/unnamed",
                "2. Claude Sonnet 5.5 (anthropic/claude-sonnet-5-5)",
            ],
        ),
        (
            "/providers/openrouter/models",
            json!(["by hand", "org/family/model:free"]),
            vec!["1. by hand", "2. Family Free (org/family/model:free)"],
        ),
    ] {
        let change = change(path, &value);
        assert_eq!(change.draft.lines, lines, "{path} {value}");
        assert_eq!(change.saved.lines, ["Not set"], "{path}");
    }
}

/// A new entry, and a field inside one, name the model whose entry it is. A
/// key with a thinking level names no model of the catalog and stays.
#[test]
fn a_models_entry_reads_by_the_models_name() {
    let named = "Claude Sonnet 5.5 (anthropic/claude-sonnet-5-5)";
    let entry = editing::join("/overrides", SONNET);
    let whole = change(&entry, &json!({"size": 3}));
    assert_eq!(whole.label, format!("Model overrides \u{b7} {named}"));
    assert_eq!(whole.path, entry, "the exact path stays");
    assert_eq!(whole.draft.lines, ["size: 3"]);
    let inside = change(&format!("{entry}/size"), &json!(4));
    assert_eq!(inside.label, "Size");
    assert_eq!(inside.trail, ["Model overrides", named]);
    let level = editing::join("/overrides", &format!("{SONNET}/high"));
    let level = change(&level, &json!({"size": 3}));
    assert_eq!(level.label, format!("Model overrides \u{b7} {SONNET}/high"));
}

/// The names asked for are those of every model the draft holds, puts in or
/// takes out, once each.
#[test]
fn the_drafts_models_are_asked_for_by_their_catalog_ids() {
    let schema = schema();
    let mention =
        |path: &str, value: Value| Mentions::of(Some(&schema), path).name_ids(Some(&value));
    assert_eq!(
        mention("/model", json!(SONNET)),
        [key_name_id(SONNET).unwrap()]
    );
    assert_eq!(
        mention("/providers/openrouter/models", json!(["org/x:free"])),
        [crate::wire::model_names::id(
            "org/x:free",
            Some("openrouter")
        )]
    );
    let entry = editing::join("/overrides", SONNET);
    assert_eq!(
        mention(&format!("{entry}/size"), json!(4)),
        [key_name_id(SONNET).unwrap()]
    );
    assert!(mention("/text", json!(SONNET)).is_empty());
}
