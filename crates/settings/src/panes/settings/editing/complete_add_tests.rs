//! The complete Add: a new list item, map entry or table row staged whole
//! in one edit, or refused with the draft left exactly as it was.

use serde_json::json;

use super::complete_add::*;
use super::*;
use crate::wire::settings::{decode_schema, decode_show, plan_request};

fn schema(module: &str, properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": "first",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn show(
    module: &str,
    here: &Value,
    effective: &Value,
    layers: bool,
) -> crate::wire::settings::Show {
    let layers = if layers {
        json!([{"layer": "user", "document": here}])
    } else {
        json!([])
    };
    decode_show(
        &serde_json::to_vec(&json!({
            "module_id": module, "base_generation": 3, "project_id": null,
            "effective": effective, "sources": {}, "layers": layers, "stamped": true
        }))
        .unwrap(),
    )
    .unwrap()
}

/// `module`'s settings at Everywhere: `here` is what the level holds and
/// `above` what reaches it from the module's defaults.
fn module_state(
    module: &str,
    properties: Value,
    here: Value,
    above: Value,
) -> (SettingsState, DraftKey) {
    let key = DraftKey::new(module, Level::User);
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(
        &mut state,
        module.into(),
        Ok(schema(module, properties)),
    );
    let mut effective = above.clone();
    if let (Some(into), Some(from)) = (effective.as_object_mut(), here.as_object()) {
        for (name, value) in from {
            into.insert(name.clone(), value.clone());
        }
    }
    let pair = ShowPair {
        shown: show(module, &here, &effective, true),
        above: show(module, &above, &above, false),
    };
    assert!(state.accept_shows(key.clone(), pair));
    (state, key)
}

fn state(properties: Value, here: Value) -> (SettingsState, DraftKey) {
    module_state("demo", properties, here, json!({}))
}

fn edits(form: &DraftForms<'_>) -> Value {
    plan_request(form.draft().held(), BTreeMap::new())["edits"].clone()
}

fn set(path: &str, value: Value) -> Value {
    json!({"layer": "user", "module_id": "demo", "path": path, "set": value})
}

/// A refused Add leaves every part of the draft as it was: its edits,
/// what was typed, its issues and what it holds for the plan.
#[track_caller]
fn refused(form: &mut DraftForms<'_>, add: Add<'_>, why: Refused) {
    let before = form.draft().clone();
    assert_eq!(form.complete_add(add), Err(why));
    assert_eq!(form.draft(), &before);
}

#[track_caller]
fn invalid_at(form: &mut DraftForms<'_>, add: Add<'_>, at: &str) {
    let before = form.draft().clone();
    match form.complete_add(add) {
        Err(Refused::Invalid(issue)) => assert_eq!(issue.path, at),
        other => panic!("expected an invalid value at {at}, got {other:?}"),
    }
    assert_eq!(form.draft(), &before);
}

fn new_key<'a>(map: &'a str, name: &'a str, value: Value) -> Add<'a> {
    Add::Key {
        map,
        name,
        value: Some(value),
    }
}

fn item(list: &str, value: Value) -> Add<'_> {
    Add::Item {
        list,
        value: Some(value),
    }
}

#[test]
fn a_free_text_list_gets_one_whole_item_and_never_a_blank_one() {
    let (mut state, key) = state(
        json!({
            "hosts": {"type": "array", "items": {"type": "string"}},
            "codes": {"type": "array", "items": {"type": "string", "pattern": "^a"}}
        }),
        json!({"hosts": ["a"]}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        opener(form.schema, &key, "/hosts"),
        Opener::List(forms::Scalar::Text)
    );
    // Untouched, or typed and deleted back to nothing: neither is an item.
    for value in [None, Some(json!(""))] {
        let add = Add::Item {
            list: "/hosts",
            value,
        };
        refused(&mut form, add, Refused::Incomplete);
    }
    invalid_at(&mut form, item("/codes", json!("b")), "/codes/0");
    assert_eq!(form.draft().change_at("/hosts"), None);
    assert!(form.draft().issues().is_empty());
    assert_eq!(
        form.complete_add(item("/hosts", json!("b"))),
        Ok("/hosts/1".into())
    );
    assert_eq!(edits(&form), json!([set("/hosts", json!(["a", "b"]))]));
    assert!(form.draft().issues().is_empty());
    assert!(!form.draft().waiting("/hosts"));
    assert_eq!(form.draft().typed_text("/hosts/1"), None);
}

#[test]
fn number_menu_switch_and_text_maps_stage_exactly_the_value_given() {
    let (mut state, key) = state(
        json!({
            "num": {"type": "object", "additionalProperties": {"type": "integer", "minimum": 0}},
            "pick": {"type": "object", "additionalProperties": {"type": "string", "enum": ["on", "off"]}},
            "flag": {"type": "object", "additionalProperties": {"type": "boolean"}},
            "text": {"type": "object", "additionalProperties": {"type": "string"}}
        }),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    for (map, control) in [
        ("/num", forms::Scalar::Number),
        ("/pick", forms::Scalar::Menu),
        ("/flag", forms::Scalar::Switch),
        ("/text", forms::Scalar::Text),
    ] {
        assert_eq!(opener(form.schema, &key, map), Opener::Keyed(control));
    }
    // A switch with no default starts unpicked, never off, and a menu
    // with no default is never chosen for the person.
    for map in ["/flag", "/pick", "/num"] {
        let add = Add::Key {
            map,
            name: "k",
            value: None,
        };
        refused(&mut form, add, Refused::Incomplete);
    }
    invalid_at(&mut form, new_key("/num", "neg", json!(-1)), "/num/neg");
    invalid_at(&mut form, new_key("/pick", "p", json!("other")), "/pick/p");
    assert_eq!(
        form.complete_add(new_key("/num", "zero", json!(0))),
        Ok("/num/zero".into())
    );
    assert_eq!(
        form.complete_add(new_key("/flag", "f", json!(false))),
        Ok("/flag/f".into())
    );
    assert_eq!(
        form.complete_add(new_key("/pick", "p", json!("on"))),
        Ok("/pick/p".into())
    );
    // Typed and deleted back to nothing: a map value that takes an empty text.
    assert_eq!(
        form.complete_add(new_key("/text", "t", json!(""))),
        Ok("/text/t".into())
    );
    assert_eq!(
        edits(&form),
        json!([
            set("/num/zero", json!(0)),
            set("/flag/f", json!(false)),
            set("/pick/p", json!("on")),
            set("/text/t", json!(""))
        ])
    );
}

#[test]
fn names_are_kept_as_typed_and_refused_with_the_existing_words() {
    let (mut state, key) = module_state(
        "demo",
        json!({
            "m": {"type": "object", "properties": {"named": {"type": "string"}},
                "patternProperties": {"^key-": {"type": "string"}}},
            "free": {"type": "object", "additionalProperties": {"type": "integer"}}
        }),
        json!({}),
        json!({"m": {"key-inherited": "v"}}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    let rule = "This setting doesn't take that name. Names look like key-inherited.";
    for (name, why, words) in [
        ("", AddRefusal::Empty, "Type a name."),
        (" \t ", AddRefusal::Empty, "Type a name."),
        (
            "named",
            AddRefusal::NamedMember,
            "named is its own setting above.",
        ),
        (
            "key-inherited",
            AddRefusal::Duplicate,
            "key-inherited is already here.",
        ),
        ("no-match", AddRefusal::Pattern(rule.into()), rule),
    ] {
        let why = Refused::Name(why);
        assert_eq!(why.reason(name).as_deref(), Some(words));
        refused(&mut form, new_key("/m", name, json!("v")), why);
    }
    assert_eq!(
        form.complete_add(new_key("/free", " spaced name ", json!(1))),
        Ok("/free/ spaced name ".into())
    );
    assert_eq!(
        form.complete_add(new_key("/free", "odd/~key", json!(2))),
        Ok("/free/odd~1~0key".into())
    );
    assert_eq!(
        edits(&form),
        json!([
            set("/free/ spaced name ", json!(1)),
            set("/free/odd~1~0key", json!(2))
        ])
    );
    assert_eq!(
        form.preview("/free"),
        Some(json!({" spaced name ": 1, "odd/~key": 2}))
    );
}

#[test]
fn a_key_inside_a_saved_entry_map_is_one_edit_at_its_own_pointer() {
    let (mut state, key) = state(
        json!({"m": {"type": "object", "additionalProperties": {"type": "object", "properties": {
            "inner": {"type": "object", "additionalProperties": {"type": "integer"}}
        }}}}),
        json!({"m": {"k": {"inner": {"a": 1}}}}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        form.complete_add(new_key("/m/k/inner", "b", json!(2))),
        Ok("/m/k/inner/b".into())
    );
    assert_eq!(edits(&form), json!([set("/m/k/inner/b", json!(2))]));
    assert_eq!(form.preview("/m/k/inner"), Some(json!({"a": 1, "b": 2})));
}

fn entries_with_a_list() -> Value {
    json!({"m": {"type": "object", "additionalProperties": {"type": "object", "properties": {
        "ladder": {"type": "array", "items": {"type": "string"}},
        "n": {"type": "integer", "minimum": 0}
    }}}})
}

#[test]
fn an_item_added_inside_an_entry_folds_into_the_entry_made_in_this_draft() {
    let (mut state, key) = state(
        entries_with_a_list(),
        json!({"m": {"k": {"ladder": ["a"]}}}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        form.complete_add(item("/m/k/ladder", json!("b"))),
        Ok("/m/k/ladder/1".into())
    );
    assert_eq!(edits(&form), json!([set("/m/k/ladder", json!(["a", "b"]))]));
    assert_eq!(
        opener(form.schema, &key, "/m"),
        Opener::Entry(EntryStart::Defaults(json!({})))
    );
    assert_eq!(
        form.complete_add(new_key("/m", "new", json!({}))),
        Ok("/m/new".into())
    );
    assert_eq!(
        form.complete_add(item("/m/new/ladder", json!("first"))),
        Ok("/m/new/ladder/0".into())
    );
    // The new entry's own Set carries the item: no second edit inside it.
    assert_eq!(
        edits(&form),
        json!([
            set("/m/k/ladder", json!(["a", "b"])),
            set("/m/new", json!({"ladder": ["first"]}))
        ])
    );
}

#[test]
fn another_invalid_field_of_the_new_entry_blocks_an_item_until_fixed() {
    let (mut state, key) = state(entries_with_a_list(), json!({}));
    let mut form = state.draft_forms(&key).unwrap();
    assert!(form.complete_add(new_key("/m", "new", json!({}))).is_ok());
    assert!(form.stage("/m/new/n", EditAction::Set(json!(-1))));
    let place = Place::List("/m/new/ladder");
    assert_eq!(form.add_blocked(place), Some(Refused::OtherEntryMember));
    assert_eq!(
        Refused::OtherEntryMember.reason("").as_deref(),
        Some("Correct the other fields in this entry first.")
    );
    refused(
        &mut form,
        item("/m/new/ladder", json!("x")),
        Refused::OtherEntryMember,
    );
    assert!(form.stage("/m/new/n", EditAction::Set(json!(1))));
    assert_eq!(form.add_blocked(place), None);
    assert!(form.complete_add(item("/m/new/ladder", json!("x"))).is_ok());
    assert_eq!(
        edits(&form),
        json!([set("/m/new", json!({"n": 1, "ladder": ["x"]}))])
    );
}

#[test]
fn another_invalid_item_blocks_the_list_but_its_own_rule_does_not() {
    let (mut state, key) = state(
        json!({
            "list": {"type": "array", "items": {"type": "integer"}},
            "need": {"type": "array", "minItems": 1, "items": {"type": "string"}}
        }),
        json!({"list": [1, 2], "need": ["x"]}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert!(form.list_edit("/list", ListEdit::Type(1, "bad")));
    assert_eq!(
        form.add_blocked(Place::List("/list")),
        Some(Refused::OtherListEntry)
    );
    assert_eq!(
        Refused::OtherListEntry.reason("").as_deref(),
        Some("Correct the other entries in this list before adding one.")
    );
    refused(&mut form, item("/list", json!(3)), Refused::OtherListEntry);
    // A list short of its fewest items is what the new item mends.
    assert!(form.list_edit("/need", ListEdit::Remove(0)));
    assert_eq!(form.draft().issues()["/need"].path, "/need");
    assert_eq!(form.add_blocked(Place::List("/need")), None);
    assert_eq!(
        form.complete_add(item("/need", json!("y"))),
        Ok("/need/0".into())
    );
    assert!(!form.draft().issues().contains_key("/need"));
    assert_eq!(edits(&form), json!([set("/need", json!(["y"]))]));
}

#[test]
fn a_new_key_that_leaves_its_object_missing_a_field_is_refused() {
    for (title, words) in [
        (
            json!({"title": "Account name"}),
            "Complete Account name before adding this item.",
        ),
        (
            json!({}),
            "Complete the required fields in this section first.",
        ),
    ] {
        let mut a = json!({"type": "string"});
        a.as_object_mut()
            .unwrap()
            .extend(title.as_object().unwrap().clone());
        let (mut state, key) = state(
            json!({"m": {"type": "object", "properties": {"a": a}, "required": ["a"],
                "additionalProperties": {"type": "integer"}}}),
            json!({}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        let title = title["title"].as_str().map(str::to_owned);
        let why = Refused::MissingInSection { title };
        assert_eq!(why.reason("b").as_deref(), Some(words));
        refused(&mut form, new_key("/m", "b", json!(1)), why);
        assert_eq!(form.draft(), &Draft::new(3));
    }
}

#[test]
fn a_new_key_that_creates_an_object_missing_a_field_is_refused() {
    let map = json!({"type": "object", "additionalProperties": {"type": "integer"}});
    let needs_a = |a: Value, (name, inside): (&str, Value)| {
        json!({"type": "object", "required": ["a"],
            "properties": {"a": a, (name): inside}})
    };
    let titled = json!({"type": ["string", "integer"], "title": "Account name"});
    let untitled = json!({"type": "string"});
    let plain =
        |(name, inside): (&str, Value)| json!({"type": "object", "properties": {(name): inside}});
    let (mut state, key) = state(
        json!({
            // An object of the page that requires a field beside its map.
            "box": needs_a(titled, ("m", map.clone())),
            // The object that requires a field is two levels above the map.
            "deep": needs_a(untitled.clone(), ("inner", plain(("m", map.clone())))),
            // The object that requires a field sits inside another object.
            "outer": plain(("box", needs_a(untitled.clone(), ("m", map.clone())))),
            // No object along the way requires anything.
            "free": plain(("inner", plain(("m", map.clone())))),
            // The object that requires a field is already saved with it.
            "kept": needs_a(untitled, ("m", map))
        }),
        json!({"kept": {"a": "x"}}),
    );
    let refusals = [
        ("/box/m", Some("Account name")),
        ("/deep/inner/m", None),
        ("/outer/box/m", None),
    ];
    // Nothing the sheet reads before Add knows of the missing field, as for
    // a map that itself requires one: the value and the name are fine.
    for map in [
        "/box/m",
        "/deep/inner/m",
        "/outer/box/m",
        "/free/inner/m",
        "/kept/m",
    ] {
        assert_eq!(state.add_blocked(&key, Place::Map(map)), None, "{map}");
        assert_eq!(
            state.name_refusal(&key, Place::Map(map), "b"),
            None,
            "{map}"
        );
    }
    let mut form = state.draft_forms(&key).unwrap();
    for (map, _) in refusals {
        assert_eq!(form.add_blocked(Place::Map(map)), None, "{map}");
        let path = format!("{map}/b");
        let value = ready(form.schema, &key.level, &path, Some(&json!(1)), Slot::Value);
        assert_eq!(value, Ok(json!(1)), "{map}");
    }
    // Every case is tried before any is compared, so a failure lists them all.
    let expected: Vec<_> = refusals
        .iter()
        .map(|(map, title)| {
            let title = title.map(str::to_owned);
            (*map, Err(Refused::MissingInSection { title }))
        })
        .collect();
    let got: Vec<_> = refusals
        .iter()
        .map(|(map, _)| (*map, form.complete_add(new_key(map, "b", json!(1)))))
        .collect();
    assert_eq!(got, expected);
    assert_eq!(form.draft(), &Draft::new(3));
    for map in ["/free/inner/m", "/kept/m"] {
        let path = format!("{map}/b");
        assert_eq!(
            form.complete_add(new_key(map, "b", json!(1))),
            Ok(path.clone())
        );
        assert!(
            form.draft()
                .held()
                .iter()
                .any(|edit| edit.path == path && edit.action == EditAction::Set(json!(1))),
            "{map}"
        );
    }
    assert!(form.draft().issues().is_empty());
}

#[test]
fn an_object_already_missing_a_field_does_not_refuse_a_new_key() {
    let (mut state, key) = state(
        json!({"m": {"type": "object", "properties": {"a": {"type": "string"}}, "required": ["a"],
            "additionalProperties": {"type": "integer"}}}),
        json!({"m": {"a": "x", "old": 1}}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert!(form.stage("/m/a", EditAction::Remove));
    let issue = form.draft().issues()["/m"].clone();
    assert_eq!(
        form.complete_add(new_key("/m", "b", json!(2))),
        Ok("/m/b".into())
    );
    assert_eq!(form.draft().issues()["/m"], issue);
    assert!(
        form.draft()
            .held()
            .iter()
            .any(|edit| edit.path == "/m/b" && edit.action == EditAction::Set(json!(2)))
    );
}

#[test]
fn an_entry_starts_at_its_defaults_without_optional_chooser_fields() {
    let (mut state, key) = state(
        json!({
            "m": {"type": "object", "additionalProperties": {"type": "object", "properties": {
                "a": {"type": "string", "default": "A"},
                "model": {"type": "string", "x-ck-kind": "model_ref", "default": "p/m"},
                "dir": {"type": "string", "x-ck-kind": "path", "x-ck-path": "folder", "default": "/tmp"},
                "nest": {"type": "object", "properties": {
                    "pick": {"type": "string", "x-ck-kind": "model_ref", "default": "q/n"},
                    "b": {"type": "integer", "default": 2}
                }}
            }}},
            "req": {"type": "object", "additionalProperties": {"type": "object", "required": ["model"],
                "properties": {
                    "model": {"type": "string", "x-ck-kind": "model_ref"},
                    "a": {"type": "string"}
                }}}
        }),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    let start = json!({"a": "A", "nest": {"b": 2}});
    assert_eq!(
        opener(form.schema, &key, "/m"),
        Opener::Entry(EntryStart::Defaults(start.clone()))
    );
    // A chooser's value is never taken from the sheet.
    refused(
        &mut form,
        new_key("/m", "other", json!({"a": "A", "model": "x/y"})),
        Refused::SeparateEditor,
    );
    assert_eq!(opener(form.schema, &key, "/req"), Opener::SeparateEditor);
    refused(
        &mut form,
        new_key("/req", "k", json!({"model": "x/y"})),
        Refused::SeparateEditor,
    );
    assert_eq!(
        form.complete_add(new_key("/m", "new", start.clone())),
        Ok("/m/new".into())
    );
    assert_eq!(edits(&form), json!([set("/m/new", start)]));
}

#[test]
fn ck_required_and_json_required_fields_both_hold_back_the_add_only() {
    let (mut state, key) = state(
        json!({
            "x": {"type": "object", "additionalProperties": {"type": "object", "properties": {
                "a": {"type": "string", "x-ck-required": true}, "b": {"type": "string"}
            }}},
            "j": {"type": "object", "additionalProperties": {"type": "object", "required": ["a"],
                "properties": {"a": {"type": "string"}, "b": {"type": "string"}}}}
        }),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    for map in ["/x", "/j"] {
        assert_eq!(
            opener(form.schema, &key, map),
            Opener::Entry(EntryStart::Members(json!({})))
        );
        refused(
            &mut form,
            new_key(map, "k", json!({"b": "v"})),
            Refused::Incomplete,
        );
        assert!(
            form.complete_add(new_key(map, "k", json!({"a": "v"})))
                .is_ok()
        );
    }
    // What the plan admits is unchanged: the validator never reads
    // `x-ck-required`, and JSON's `required` still withholds.
    assert!(form.stage("/x/raw", EditAction::Set(json!({"b": "v"}))));
    assert!(form.stage("/j/raw", EditAction::Set(json!({"b": "v"}))));
    assert!(form.draft().held().iter().any(|edit| edit.path == "/x/raw"));
    assert!(!form.draft().held().iter().any(|edit| edit.path == "/j/raw"));
    assert_eq!(form.draft().issues()["/j/raw"].reason, "a is missing.");
}

#[test]
fn zero_and_false_fields_of_an_entry_are_kept() {
    let (mut state, key) = state(
        json!({"e": {"type": "object", "additionalProperties": {"type": "object", "properties": {
            "n": {"type": "integer"}, "f": {"type": "boolean"}
        }}}}),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    let value = json!({"n": 0, "f": false});
    assert!(form.complete_add(new_key("/e", "k", value.clone())).is_ok());
    assert_eq!(edits(&form), json!([set("/e/k", value)]));
}

#[test]
fn a_table_row_is_one_edit_per_column_this_level_sets_or_none_at_all() {
    let (mut state, key) = state(
        json!({
            "a": {"type": "object", "x-ck-table": "t",
                "patternProperties": {"^.+$": {"type": "integer"}}},
            "b": {"type": "object", "x-ck-table": "t", "required": ["must"],
                "patternProperties": {"^.+$": {"type": "string", "minLength": 1}}},
            "c": {"type": "object", "x-ck-table": "t", "x-ck-layers": ["workspace"],
                "patternProperties": {"^.+$": {"type": "integer"}}}
        }),
        json!({"c": {"taken": 1}}),
    );
    let columns: Vec<String> = ["/a", "/b", "/c"].map(String::from).into();
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(opener(form.schema, &key, "/a"), Opener::Table);
    assert_eq!(
        row_columns(form.schema, &key, &columns),
        Ok(vec!["/a", "/b"])
    );
    let row = |name: &'static str, values: &[(&str, Option<Value>)]| Add::Row {
        columns: &columns,
        name,
        values: values
            .iter()
            .map(|(column, value)| ((*column).to_owned(), value.clone()))
            .collect(),
    };
    let one = Some(json!(1));
    // Not the columns the sheet would have pinned.
    refused(
        &mut form,
        row("k", &[("/a", one.clone())]),
        Refused::Unavailable,
    );
    refused(
        &mut form,
        row("taken", &[("/a", one.clone()), ("/b", Some(json!("x")))]),
        Refused::Name(AddRefusal::Duplicate),
    );
    refused(
        &mut form,
        row("k", &[("/a", one.clone()), ("/b", None)]),
        Refused::Incomplete,
    );
    invalid_at(
        &mut form,
        row("k", &[("/a", one.clone()), ("/b", Some(json!("")))]),
        "/b/k",
    );
    // Each value passes on its own, but the second column's map then
    // lacks a key it requires: found only by staging, and the first
    // column's edit goes too.
    refused(
        &mut form,
        row("k", &[("/a", one.clone()), ("/b", Some(json!("x")))]),
        Refused::MissingInSection { title: None },
    );
    assert_eq!(
        form.complete_add(row("must", &[("/a", one), ("/b", Some(json!("x")))])),
        Ok("/a/must".into())
    );
    assert_eq!(
        edits(&form),
        json!([set("/a/must", json!(1)), set("/b/must", json!("x"))])
    );
}

#[test]
fn entries_that_are_collections_or_need_a_chooser_get_no_sheet() {
    let (mut state, key) = state(
        json!({
            "lists": {"type": "object", "additionalProperties": {"type": "array", "items": {"type": "string"}}},
            "maps": {"type": "object", "additionalProperties": {"type": "object",
                "additionalProperties": {"type": "integer"}}},
            "paths": {"type": "object", "additionalProperties": {"type": "string",
                "x-ck-kind": "path", "x-ck-path": "file"}},
            "models": {"type": "object", "additionalProperties": {"type": "string", "x-ck-kind": "model_ref"}},
            "keys": {"type": "object", "additionalProperties": {"type": "string", "x-ck-kind": "credential_ref"}},
            "blobs": {"type": "object", "additionalProperties": {"type": "object", "x-ck-kind": "json"}},
            "by_model": {"type": "object", "x-ck-key-kind": "model_ref",
                "additionalProperties": {"type": "integer"}},
            "model_list": {"type": "array", "items": {"type": "string", "x-ck-kind": "model_ref"}}
        }),
        json!({"lists": {"old": ["x"]}}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    for (map, value) in [
        ("/lists", json!(["y"])),
        ("/maps", json!({"a": 1})),
        ("/paths", json!("/etc/hosts")),
        ("/models", json!("p/m")),
        ("/keys", json!("ref")),
        ("/blobs", json!({})),
    ] {
        assert_eq!(
            opener(form.schema, &key, map),
            Opener::SeparateEditor,
            "{map}"
        );
        refused(&mut form, new_key(map, "k", value), Refused::SeparateEditor);
    }
    assert_eq!(
        Refused::SeparateEditor.reason("").as_deref(),
        Some("This item needs a separate editor.")
    );
    assert_eq!(form.draft(), &Draft::new(3));
    assert_eq!(form.preview("/lists/old"), Some(json!(["x"])));
    // Models keep their own chooser, which a complete Add never replaces.
    assert_eq!(opener(form.schema, &key, "/by_model"), Opener::Specialist);
    assert_eq!(opener(form.schema, &key, "/model_list"), Opener::Specialist);
    refused(
        &mut form,
        new_key("/by_model", "p/m", json!(1)),
        Refused::Unavailable,
    );
}

#[test]
fn the_spending_trackers_limits_take_no_generic_add() {
    let (mut state, key) = module_state(
        crate::panes::spending::settings::MODULE,
        json!({"spend_limits": {"type": "object", "properties": {
            "extra": {"type": "object", "additionalProperties": {"type": "integer"}}
        }}}),
        json!({}),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    assert_eq!(
        opener(form.schema, &key, "/spend_limits/extra"),
        Opener::Unavailable
    );
    refused(
        &mut form,
        new_key("/spend_limits/extra", "k", json!(1)),
        Refused::Unavailable,
    );
}

#[test]
fn a_field_this_level_cannot_set_declines_the_add() {
    let (mut state, key) = state(
        json!({"m": {"type": "object", "additionalProperties": {"type": "object", "properties": {
            "a": {"type": "string"},
            "w": {"type": "string", "x-ck-layers": ["workspace"]}
        }}}}),
        json!({}),
    );
    let mut form = state.draft_forms(&key).unwrap();
    let why = Refused::Declined(None);
    assert_eq!(
        why.reason("").as_deref(),
        Some("This item can't be added at this level.")
    );
    refused(
        &mut form,
        new_key("/m", "k", json!({"a": "x", "w": "y"})),
        why,
    );
    assert!(
        form.complete_add(new_key("/m", "k", json!({"a": "x"})))
            .is_ok()
    );
}

#[test]
fn an_invalid_edit_elsewhere_neither_blocks_the_add_nor_enters_the_plan() {
    let (mut state, key) = state(
        json!({
            "m": {"type": "object", "additionalProperties": {"type": "integer"}},
            "other": {"type": "integer", "minimum": 5}
        }),
        json!({}),
    );
    {
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.type_value("/other", "1"));
        assert!(form.complete_add(new_key("/m", "k", json!(1))).is_ok());
        assert!(form.draft().issues().contains_key("/other"));
        assert_eq!(edits(&form), json!([set("/m/k", json!(1))]));
    }
    assert!(state.draft_plan_inputs(&key).is_none());
    assert!(state.draft_forms(&key).unwrap().type_value("/other", "6"));
    let (_, plan) = state.draft_plan_inputs(&key).unwrap();
    assert_eq!(plan.len(), 2);
}

#[test]
fn typed_input_reads_the_fields_kind_without_trimming() {
    let schema = schema(
        "demo",
        json!({"n": {"type": "integer"}, "t": {"type": "string"}}),
    );
    assert_eq!(
        typed_input(known_field(&schema, "/n").unwrap(), "1,000"),
        Ok(json!(1000))
    );
    assert!(typed_input(known_field(&schema, "/n").unwrap(), "one").is_err());
    assert_eq!(
        typed_input(known_field(&schema, "/t").unwrap(), " a "),
        Ok(json!(" a "))
    );
}
