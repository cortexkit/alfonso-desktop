//! What a press or a keystroke on a Settings row puts in the draft: the
//! value it stages, what it holds back, and the words it shows.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::editing::{Draft, DraftForms, ListEdit};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{
    DraftKey, EditAction, Level, Schema, ShowPair, decode_schema, decode_show, plan_request,
};

fn schema(properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "demo", "schema_digest": "test",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// A module at Everywhere whose person's file holds `user` over the
/// module's `defaults`.
fn everywhere(properties: Value, user: Value, defaults: Value) -> (SettingsState, DraftKey) {
    let key = DraftKey::new("demo", Level::User);
    let mut effective = defaults.clone();
    if let (Some(base), Some(over)) = (effective.as_object_mut(), user.as_object()) {
        for (name, value) in over {
            base.insert(name.clone(), value.clone());
        }
    }
    let show = |effective: &Value, layers: Value| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "base_generation": 3, "effective": effective,
                "sources": {}, "layers": layers, "stamped": true
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let pair = ShowPair {
        shown: show(
            &effective,
            json!([{"layer":"user", "document": user}, {"layer":"default", "document": defaults}]),
        ),
        above: show(
            &defaults,
            json!([{"layer":"default", "document": defaults}]),
        ),
    };
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(&mut state, "demo".into(), Ok(schema(properties)));
    assert!(state.accept_shows(key.clone(), pair));
    (state, key)
}

fn edits(draft: &Draft) -> Value {
    plan_request(draft.held(), BTreeMap::new())["edits"].clone()
}

fn issues(draft: &Draft) -> Vec<String> {
    draft
        .issues()
        .values()
        .map(|issue| issue.reason.clone())
        .collect()
}

/// Typing a number key by key keeps a decimal point the person just typed:
/// "1." reads as 1, but the box keeps "1." so the next keys make 1.25, not
/// 125. A whole number still regroups as it is typed.
#[test]
fn typing_a_decimal_number_key_by_key_keeps_the_point() {
    let (mut state, key) = everywhere(
        json!({"fit": {"type":"number", "default":0.6}, "count": {"type":"integer"}}),
        json!({}),
        json!({"fit":0.6}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    // Select all, then type one key at a time. After each key the box
    // shows what the draft keeps typed, else the value written out, and
    // the next key goes after that.
    let mut buffer = String::new();
    for c in "1.25".chars() {
        buffer.push(c);
        assert!(form.type_value("/fit", &buffer));
        buffer = form
            .draft()
            .typed_text("/fit")
            .map(str::to_owned)
            .or_else(|| form.preview("/fit").map(|v| super::rows::number_text(&v)))
            .unwrap_or_default();
    }
    assert_eq!(buffer, "1.25");
    assert_eq!(
        edits(form.draft()),
        json!([{"layer":"user", "module_id":"demo", "path":"/fit", "set":1.25}])
    );
    assert!(form.type_value("/count", "5000"));
    assert_eq!(form.draft().typed_text("/count"), None, "digits regroup");
}

/// A whole number of any length can be typed key by key, and shortened from
/// its end: the commas that the box writes between the digits are its own. One
/// that the person types still isn't dropped.
#[test]
fn typing_a_long_whole_number_key_by_key_goes_past_the_boxs_own_commas() {
    let (mut state, key) = everywhere(
        json!({"count": {"type":"integer"}, "counts": {"type":"array", "items":{"type":"integer"}}}),
        json!({"count":3, "counts":[3]}),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    for (path, list) in [("/count", None), ("/counts/0", Some("/counts"))] {
        let shown = |form: &DraftForms| {
            form.draft()
                .typed_text(path)
                .map(str::to_owned)
                .or_else(|| form.preview(path).map(|v| super::rows::number_text(&v)))
                .unwrap_or_default()
        };
        let types = |form: &mut DraftForms, text: &str| match list {
            Some(list) => form.list_edit(list, ListEdit::Type(0, text)),
            None => form.type_value(path, text),
        };
        assert!(types(&mut form, "2"));
        for wanted in ["20", "200", "2,000", "20,000", "200,000", "2,000,000"] {
            let next = shown(&form) + "0";
            assert!(types(&mut form, &next));
            assert_eq!(shown(&form), wanted, "{path}");
            assert_eq!(
                form.preview(path),
                super::editing::read_json(&wanted.replace(',', "")).ok()
            );
        }
        for wanted in ["200,000", "20,000", "2,000", "200"] {
            let mut next = shown(&form);
            next.pop();
            assert!(types(&mut form, &next));
            assert_eq!(shown(&form), wanted, "{path}");
        }
        assert!(types(&mut form, "15000"));
        assert!(types(&mut form, "0,35"));
        assert_eq!(form.draft().typed_text(path), Some("0,35"), "{path}");
    }
}

/// Emptying an optional text with no default takes its value out, as its
/// reset arrow does: it never saves an empty text.
#[test]
fn emptying_an_optional_text_takes_its_value_out() {
    let (mut state, key) = everywhere(
        json!({"note": {"type":"string"}, "named": {"type":"string", "default":"x"}}),
        json!({"note":"hello", "named":"y"}),
        json!({"named":"x"}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert!(form.type_value("/note", ""));
    assert!(form.type_value("/named", ""));
    assert_eq!(
        edits(form.draft()),
        json!([
            {"layer":"user", "module_id":"demo", "path":"/note", "remove":true},
            {"layer":"user", "module_id":"demo", "path":"/named", "set":""}
        ])
    );
    assert_eq!(form.draft().typed_text("/note"), Some(""));
}

/// A new item of a list of text, a new key of a map of text, or a new
/// choice waits, out of the plan and with no error, until the person gives
/// it a value. A new switch starts off, a value it can take.
#[test]
fn a_new_item_or_key_waits_for_its_first_value_and_a_new_switch_starts_off() {
    let (mut state, key) = everywhere(
        json!({
            "folders": {"type":"array", "minItems":1, "items":{"type":"string", "pattern":"^/"}},
            "env": {"type":"object", "additionalProperties":{"type":"string"}},
            "checker": {"type":"object", "additionalProperties":{"type":"string", "enum":["tsc","pyright"]}},
            "tools": {"type":"object", "additionalProperties":{"type":"boolean"}}
        }),
        json!({}),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert!(form.list_edit("/folders", super::editing::ListEdit::Add));
    assert!(form.list_edit("/folders", super::editing::ListEdit::Add));
    form.add_key("/env", "FOO").unwrap();
    form.add_key("/checker", "python").unwrap();
    form.add_key("/tools", "shell").unwrap();
    assert_eq!(
        edits(form.draft()),
        json!([{"layer":"user", "module_id":"demo", "path":"/tools/shell", "set":false}])
    );
    assert!(
        issues(form.draft()).is_empty(),
        "nothing typed yet, no error"
    );
    for path in ["/folders/0", "/folders/1", "/env/FOO", "/checker/python"] {
        assert!(form.draft().waiting(path), "{path} waits");
    }
    // Removing the first blank item keeps the second waiting.
    assert!(form.list_edit("/folders", super::editing::ListEdit::Remove(0)));
    assert!(form.draft().waiting("/folders/0"));
    assert!(!form.draft().waiting("/folders/1"));
    assert!(form.list_edit("/folders", super::editing::ListEdit::Type(0, "/srv")));
    assert!(form.stage("/checker/python", EditAction::Set(json!("pyright"))));
    assert_eq!(
        edits(form.draft()),
        json!([
            {"layer":"user", "module_id":"demo", "path":"/tools/shell", "set":false},
            {"layer":"user", "module_id":"demo", "path":"/folders", "set":["/srv"]},
            {"layer":"user", "module_id":"demo", "path":"/checker/python", "set":"pyright"}
        ])
    );
    assert!(form.draft().waiting("/env/FOO"));
}

/// The words for a value that breaks a rule say what the setting takes: an
/// example of its form, the names its map holds, digit-grouped bounds.
#[test]
fn rule_words_show_the_form_the_names_and_grouped_bounds() {
    let (mut state, key) = everywhere(
        json!({
            "clock": {"type":"string", "pattern":"^(off|[1-9][0-9]*[mh])$", "default":"30m"},
            "bare": {"type":"string", "pattern":"^x+$"},
            "tokens": {"type":"integer", "minimum":5000, "maximum":2000000},
            "per": {"type":"object", "default":{"default":1},
                "patternProperties":{"^[a-z]+$":{"type":"integer"}}},
            "models": {"type":"object", "x-ck-key-kind":"model_ref",
                "patternProperties":{"^[^\\s/]+/\\S+$":{"type":"integer"}}}
        }),
        json!({"per": {"default":1, "other":2}, "models": {"openai/gpt-5.5": 1}}),
        json!({"per": {"default":1}}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    form.type_value("/clock", "1h30m");
    form.type_value("/bare", "y");
    form.type_value("/tokens", "2000001");
    let mut found = issues(form.draft());
    found.sort();
    assert_eq!(
        found,
        [
            "Must be at most 2,000,000.",
            "Not in the form this setting takes, such as 30m.",
            "Not in the form this setting takes.",
        ]
    );
    let refused = |form: &mut super::editing::DraftForms<'_>, map: &str, name: &str| {
        form.add_key(map, name).unwrap_err().reason(name).unwrap()
    };
    assert_eq!(
        refused(&mut form, "/per", "has space"),
        "This setting doesn't take that name. Names look like default or other."
    );
    assert_eq!(
        refused(&mut form, "/models", "/leading"),
        "This setting doesn't take that name. Use a model id such as openai/gpt-5.5."
    );
}

/// A change to a map's key or a list's item is named by the setting it
/// belongs to and the key, never by its escaped path.
#[test]
fn a_changed_key_is_named_by_its_setting_and_key() {
    let schema = schema(json!({
        "execute_threshold_percentage": {"type":"object", "title":"Execute threshold",
            "additionalProperties":{"type":"number"}},
        "folders": {"type":"array", "title":"Import folders", "items":{"type":"string"}},
        "limit": {"type":"integer", "title":"Limit"}
    }));
    let label = |path: &str| super::review::change_label(&schema, path);
    assert_eq!(
        label("/execute_threshold_percentage/openai~1gpt-5.5").as_deref(),
        Some("Execute threshold · openai/gpt-5.5")
    );
    assert_eq!(
        label("/folders/1").as_deref(),
        Some("Import folders · item 2")
    );
    assert_eq!(label("/limit").as_deref(), Some("Limit"));
}

/// Taking a key out of a map leaves the keys after it where they were, so
/// a setting's own page lists them in the same order as before.
#[test]
fn removing_a_key_keeps_the_order_of_the_others() {
    let (mut state, key) = everywhere(
        json!({"m": {"type":"object", "additionalProperties":{"type":"number"}}}),
        json!({"m": {"default":75, "a":1, "b":2, "c":3}}),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert!(form.stage("/m/a", EditAction::Remove));
    let names: Vec<String> = form
        .preview("/m")
        .and_then(|value| value.as_object().map(|keys| keys.keys().cloned().collect()))
        .unwrap_or_default();
    assert_eq!(names, ["default", "b", "c"]);
}

/// A Settings page's count is every change held in its module's drafts, at
/// every level, on the module's page and its settings' own pages; another
/// module's page and Spending count none of them.
#[test]
fn a_page_counts_the_changes_held_in_its_modules_drafts() {
    use super::{Page, draft_count};
    let (mut state, key) = everywhere(
        json!({"a": {"type":"integer"}, "b": {"type":"integer"}}),
        json!({}),
        json!({}),
    );
    let page = Page::Module("demo".into());
    assert_eq!(draft_count(&state, &page), 0);
    {
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.stage("/a", EditAction::Set(json!(1))));
        assert!(form.stage("/b", EditAction::Set(json!(2))));
    }
    assert_eq!(draft_count(&state, &page), 2);
    assert_eq!(
        draft_count(&state, &Page::Values("demo".into(), "/a".into())),
        2
    );
    assert_eq!(draft_count(&state, &Page::Module("other".into())), 0);
    assert_eq!(draft_count(&state, &Page::Spending), 0);
    assert_eq!(draft_count(&state, &Page::Appearance), 0);
}

/// A setting only Everywhere can change is one a workspace's or a
/// project's page leaves out; one a narrower level can also change, or
/// one with no layers declared, is not.
#[test]
fn only_settings_limited_to_everywhere_leave_a_narrower_page() {
    use super::rows::only_everywhere;
    let schema = schema(json!({
        "global": {"type":"integer", "x-ck-layers":["user"]},
        "shared": {"type":"integer", "x-ck-layers":["user", "project"]},
        "free": {"type":"integer"},
        "group": {"type":"object", "x-ck-layers":["user"], "properties": {"inner": {"type":"integer"}}}
    }));
    let project = Level::Project("p".into());
    let workspace = Level::Workspace("w".into());
    assert!(only_everywhere(&schema, &project, "/global"));
    assert!(only_everywhere(&schema, &workspace, "/global"));
    assert!(only_everywhere(&schema, &project, "/group/inner"));
    assert!(!only_everywhere(&schema, &Level::User, "/global"));
    assert!(!only_everywhere(&schema, &workspace, "/shared"));
    assert!(!only_everywhere(&schema, &project, "/shared"));
    assert!(!only_everywhere(&schema, &project, "/free"));
}
