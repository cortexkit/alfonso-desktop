//! How a module's top-level settings become the sections of its page:
//! General, the top-level groups, and the sections settings name with
//! `x-ck-section`.

use serde_json::{Value, json};

use super::{NAMED_SECTION_KEY, form_sections};
use crate::wire::settings::{Schema, decode_schema};

fn schema(properties: Value) -> Schema {
    decode_schema(
        json!({"module_id": "demo", "schema_digest": "d",
            "schema": {"type": "object", "properties": properties}})
        .to_string()
        .as_bytes(),
    )
    .unwrap()
}

/// Each section's key and title, with the pointers of its rows.
fn sections(schema: &Schema) -> Vec<(String, String, Vec<String>)> {
    form_sections(&schema.fields)
        .into_iter()
        .map(|section| {
            let rows = section
                .fields
                .iter()
                .map(|field| field.pointer.clone())
                .collect();
            (section.key, section.title, rows)
        })
        .collect()
}

fn named(title: &str) -> String {
    format!("{NAMED_SECTION_KEY}{title}")
}

fn section(key: &str, title: &str, rows: &[&str]) -> (String, String, Vec<String>) {
    (
        key.to_owned(),
        title.to_owned(),
        rows.iter().map(|row| (*row).to_owned()).collect(),
    )
}

/// Settings naming the same words share one section, titled with them, and
/// keep their own order inside it. Words that differ only in case name
/// another section.
#[test]
fn settings_naming_the_same_section_share_it_in_their_order() {
    let schema = schema(json!({
        "a": {"type": "boolean", "x-ck-section": "Network", "x-ck-order": 5},
        "loose": {"type": "string"},
        "b": {"type": "boolean", "x-ck-section": "Network", "x-ck-order": 1},
        "c": {"type": "string", "x-ck-section": "Network"},
        "d": {"type": "string", "x-ck-section": "network"}
    }));
    assert_eq!(
        sections(&schema),
        [
            section("", "General", &["/loose"]),
            section(&named("Network"), "Network", &["/b", "/a", "/c"]),
            section(&named("network"), "network", &["/d"]),
        ]
    );
}

/// General comes first. Groups and named sections then take their places
/// together by order: a named section by its lowest member, which here
/// puts Early before Late although one of its members comes after Late.
/// Those with no order follow as served, a named section at its first
/// member, and a named section sharing a group's title stays apart.
#[test]
fn named_sections_and_groups_are_placed_together_after_general() {
    let group = |title: &str, order: Option<i64>| {
        let mut group = json!({"type": "object", "title": title,
            "properties": {"x": {"type": "boolean"}}});
        if let Some(order) = order {
            group["x-ck-order"] = json!(order);
        }
        group
    };
    let schema = schema(json!({
        "loose": {"type": "string"},
        "late": group("Late", Some(9)),
        "plain": group("Plain", None),
        "unordered": {"type": "string", "x-ck-section": "Unordered"},
        "early": {"type": "boolean", "x-ck-section": "Early", "x-ck-order": 3},
        "another": group("Another", None),
        "first": group("First", Some(1)),
        "early_two": {"type": "boolean", "x-ck-section": "Early", "x-ck-order": 10},
        "same_title": {"type": "string", "x-ck-section": "Plain"},
        "unordered_two": {"type": "string", "x-ck-section": "Unordered"}
    }));
    assert_eq!(
        sections(&schema),
        [
            section("", "General", &["/loose"]),
            section("/first", "First", &["/first/x"]),
            section(&named("Early"), "Early", &["/early", "/early_two"]),
            section("/late", "Late", &["/late/x"]),
            section("/plain", "Plain", &["/plain/x"]),
            section(
                &named("Unordered"),
                "Unordered",
                &["/unordered", "/unordered_two"]
            ),
            section("/another", "Another", &["/another/x"]),
            section(&named("Plain"), "Plain", &["/same_title"]),
        ]
    );
}

/// A mark that is empty, only spaces, or not text names no section: the
/// setting stays under General, and the schema is still read.
#[test]
fn an_empty_or_non_text_section_mark_is_ignored() {
    let schema = schema(json!({
        "empty": {"type": "string", "x-ck-section": ""},
        "spaces": {"type": "string", "x-ck-section": "   "},
        "number": {"type": "string", "x-ck-section": 5},
        "object": {"type": "string", "x-ck-section": {"id": "network"}},
        "named": {"type": "string", "x-ck-section": "Network"}
    }));
    for field in &schema.fields[..4] {
        assert_eq!(field.section, None, "{}", field.pointer);
    }
    assert_eq!(
        sections(&schema),
        [
            section("", "General", &["/empty", "/spaces", "/number", "/object"]),
            section(&named("Network"), "Network", &["/named"]),
        ]
    );
}

/// A hidden setting is in no section and orders none: a section whose
/// every member is hidden isn't there, and one keeps the place of the
/// members that show.
#[test]
fn hidden_settings_neither_fill_nor_order_a_named_section() {
    let schema = schema(json!({
        "hidden_first": {"type": "string", "x-ck-section": "Network", "x-ck-order": 0,
            "x-ck-hidden": true},
        "group": {"type": "object", "title": "Group", "x-ck-order": 2,
            "properties": {"x": {"type": "boolean"}}},
        "shown": {"type": "string", "x-ck-section": "Network", "x-ck-order": 5},
        "gone": {"type": "string", "x-ck-section": "Gone", "x-ck-hidden": true}
    }));
    assert_eq!(
        sections(&schema),
        [
            section("/group", "Group", &["/group/x"]),
            section(&named("Network"), "Network", &["/shown"]),
        ]
    );
}

/// A group already is a section, so the mark on it, or on a setting inside
/// it, moves nothing; a top-level setting naming the same words still
/// makes its own section.
#[test]
fn a_section_mark_on_a_group_or_inside_one_is_ignored() {
    let schema = schema(json!({
        "group": {"type": "object", "title": "Group", "x-ck-section": "Elsewhere",
            "properties": {
                "inner": {"type": "boolean", "x-ck-section": "Elsewhere"},
                "other": {"type": "boolean"}
            }},
        "named": {"type": "string", "x-ck-section": "Elsewhere"}
    }));
    assert_eq!(
        sections(&schema),
        [
            section("/group", "Group", &["/group/inner", "/group/other"]),
            section(&named("Elsewhere"), "Elsewhere", &["/named"]),
        ]
    );
}

/// What stands in place of a section whose page shows only `row`: its name and
/// its line, or none when the section keeps its heading.
fn lone(properties: Value, row: &str) -> Option<(String, Option<String>)> {
    let schema = schema(properties);
    let sections = form_sections(&schema.fields);
    let mut all = sections.iter();
    let found = all.find_map(|section| {
        let only = section.fields.iter().find(|field| field.pointer == row)?;
        Some(section.lone_row(only))
    });
    let row = found.expect("a section holds the row")?;
    Some((super::label_of(&row), row.description))
}

#[test]
fn a_groups_own_switch_takes_the_groups_name_and_keeps_the_fuller_line() {
    let mural = json!({"mural": {"type": "object", "title": "Memory mural",
        "description": "The memory mural.", "properties": {
            "enabled": {"type": "boolean", "title": "Enable memory mural",
                "description": "Draws the memories that didn't fit."},
            "size": {"type": "integer"}}}});
    let words = Some("Draws the memories that didn't fit.".to_owned());
    assert_eq!(
        lone(mural.clone(), "/mural/enabled"),
        Some(("Memory mural".into(), words))
    );
    assert_eq!(
        lone(mural, "/mural/size"),
        None,
        "Size alone doesn't say whose it is"
    );
    let board = json!({"board": {"type": "object", "title": "Board",
        "description": "Board.", "properties": {
            "enabled": {"type": "boolean", "description": "Enabled."}}}});
    assert_eq!(
        lone(board, "/board/enabled"),
        Some(("Board".into(), None)),
        "neither line says more than the names"
    );
}

#[test]
fn a_lone_setting_that_names_its_section_needs_no_heading() {
    let voice = |title: &str| {
        json!({"model": {"type": "string", "title": title,
            "x-ck-section": "Voice messages"}})
    };
    assert_eq!(
        lone(voice("Voice message model"), "/model"),
        Some(("Voice message model".into(), None))
    );
    assert_eq!(lone(voice("Model"), "/model"), None);
}
