//! The foot's line naming a draft's edits on pages other than the one
//! shown.

use serde_json::{Value, json};

use super::other_pages;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, EditAction, Level, ShowPair, decode_schema, decode_show};

/// A module with a setting on its own page, two lists with pages of their
/// own that share a title, and a third list, read at Everywhere with
/// nothing set.
fn module() -> (SettingsState, DraftKey) {
    let properties = json!({
        "limit": {"type":"integer", "title":"Limit", "default":1},
        "alpha": {"type":"object", "title":"Alpha", "properties": {
            "order": {"type":"array", "title":"Order", "items": {"type":"string"}}
        }},
        "beta": {"type":"object", "title":"Beta", "properties": {
            "order": {"type":"array", "title":"Order", "items": {"type":"string"}}
        }},
        "models": {"type":"array", "title":"Models", "items": {"type":"string"}},
        "tools": {"type":"array", "title":"Tools", "items": {"type":"string"}}
    });
    let schema = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "demo", "schema_digest": "test",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap();
    let show = |layers: Value| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "base_generation": 3, "effective": {"limit": 1},
                "sources": {"/limit": "default"}, "layers": layers, "stamped": true
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let key = DraftKey::new("demo", Level::User);
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(&mut state, "demo".into(), Ok(schema));
    let defaults = json!([{"layer":"default", "document": {"limit": 1}}]);
    assert!(state.accept_shows(
        key.clone(),
        ShowPair {
            shown: show(json!([{"layer":"user", "document": {}}, defaults[0]])),
            above: show(defaults),
        }
    ));
    (state, key)
}

fn set(state: &mut SettingsState, key: &DraftKey, path: &str, value: Value) {
    assert!(
        state
            .draft_forms(key)
            .unwrap()
            .stage(path, EditAction::Set(value))
    );
}

fn line(state: &SettingsState, key: &DraftKey, page: Option<&str>) -> Option<String> {
    let schema = state.schemas[&key.module_id].as_ref().unwrap();
    other_pages(schema, &state.drafts[key], page)
}

#[test]
fn edits_on_other_pages_are_named_from_each_page_and_none_from_the_one_holding_all() {
    let (mut state, key) = module();
    set(&mut state, &key, "/alpha/order", json!(["b", "a"]));
    assert_eq!(
        line(&state, &key, None).as_deref(),
        Some("On other pages: Order.")
    );
    assert_eq!(line(&state, &key, Some("/alpha/order")), None);
    set(&mut state, &key, "/limit", json!(4));
    assert_eq!(
        line(&state, &key, None).as_deref(),
        Some("Also on other pages: Order.")
    );
    assert_eq!(
        line(&state, &key, Some("/alpha/order")).as_deref(),
        Some("Also on other pages: Limit.")
    );
    // Another list's page holds neither edit.
    assert_eq!(
        line(&state, &key, Some("/models")).as_deref(),
        Some("On other pages: Order and Limit.")
    );
}

/// Two settings titled alike are told apart by the settings they belong
/// to; the rest past the first two are counted.
#[test]
fn names_that_read_alike_take_their_parents_and_the_rest_are_counted() {
    let (mut state, key) = module();
    set(&mut state, &key, "/alpha/order", json!(["a"]));
    set(&mut state, &key, "/beta/order", json!(["b"]));
    assert_eq!(
        line(&state, &key, None).as_deref(),
        Some("On other pages: Alpha \u{203a} Order and Beta \u{203a} Order.")
    );
    set(&mut state, &key, "/models", json!(["m"]));
    set(&mut state, &key, "/tools", json!(["t"]));
    assert_eq!(
        line(&state, &key, Some("/models")).as_deref(),
        Some("Also on other pages: Alpha \u{203a} Order, Beta \u{203a} Order and 1 more.")
    );
}

/// A value typed that the setting can't take stays out of the plan but is
/// still the draft's: Discard drops it and Review waits for it, so the
/// foot names it on the other pages too.
#[test]
fn an_edit_still_to_be_fixed_on_another_page_is_named() {
    let (mut state, key) = module();
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .type_value("/limit", "not a number")
    );
    assert!(state.drafts[&key].held().is_empty());
    assert_eq!(state.drafts[&key].issues().len(), 1);
    assert_eq!(
        line(&state, &key, Some("/models")).as_deref(),
        Some("On other pages: Limit.")
    );
    assert_eq!(line(&state, &key, None), None);
}
