//! A project's personal rows on its page: where they go among a section's
//! own rows, the line over them, the levels they show at, their order, and
//! the value each shows from the person's own settings file.

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::levels::{Half, Reads, test_data};
use crate::panes::settings::review::{LevelReview, Owner};
use crate::panes::settings::rows::{LevelRows, RowRole, drawn_on, only_everywhere, owner_page};
use crate::panes::settings::state::SettingsState;
use crate::panes::settings::{form_sections, words};
use crate::wire::settings::{DraftKey, EditAction, decode_schema};

mod copy;
mod pages;
mod semantics;

const MODULE: &str = "demo";
const PROJECT: &str = "pj-0123456789abcdef";
const OTHER_PROJECT: &str = "pj-fedcba9876543210";
const NAME: &str = "Atlas Web";
const NOTE: &str = "note: Saved in your personal settings for Atlas Web.";
const PATTERN: &str = "^pj-[0-9a-f]{16}$";
const MAINTENANCE: &str = "/dreamer/project_settings/pj-0123456789abcdef/maintenance";
const BRANCHES: &str = "/dreamer/project_settings/pj-0123456789abcdef/branches";

fn schema(properties: Value) -> Schema {
    decode_schema(
        json!({"module_id":MODULE, "schema_digest":"d",
            "schema":{"type":"object", "properties":properties}})
        .to_string()
        .as_bytes(),
    )
    .unwrap()
}

/// A setting saved only in the person's own file, changed live.
fn user_only(mut declaration: Value) -> Value {
    declaration["x-ck-layers"] = json!(["user"]);
    declaration["x-ck-apply"] = json!("live");
    declaration
}

/// A setting every scope can change.
fn shared(mut declaration: Value) -> Value {
    declaration["x-ck-layers"] = json!(["user", "workspace", "project"]);
    declaration["x-ck-apply"] = json!("live");
    declaration
}

/// `declaration` with the technical level `level`.
fn leveled(mut declaration: Value, level: &str) -> Value {
    declaration["x-ck-level"] = json!(level);
    declaration
}

/// A map keyed by project id whose entries hold `members`, marked and
/// annotated so that it qualifies.
fn per_project(members: Value) -> Value {
    user_only(json!({
        "type":"object", "x-ck-key-kind":"project_ref", "additionalProperties":false,
        "default":{}, "title":"Project settings",
        "patternProperties":{PATTERN: user_only(json!({
            "type":"object", "additionalProperties":false, "title":"Project settings",
            "properties":members
        }))}
    }))
}

/// A one-value choice that follows a setting for every project unless set.
fn mode() -> Value {
    user_only(json!({"type":"string", "default":"follow", "title":"Mode",
        "enum":["follow", "on", "off"]}))
}

/// A list of names.
fn names() -> Value {
    user_only(json!({"type":"array", "default":[], "title":"Names",
        "items":user_only(json!({"type":"string", "default":""}))}))
}

/// Background maintenance as Magic Context serves it, in its served
/// order, with two of its scheduled tasks: the stack-wide choice, then the
/// map of each project's own settings, whose entry declares the list of
/// branches before the one-value choice.
fn dreamer() -> Value {
    let schedule = |title: &str, at: &str| {
        user_only(
            json!({"type":"object", "title":title, "x-ck-level":"advanced",
            "properties":{"schedule":user_only(json!({
                "type":"string", "default":at, "title":format!("{title} schedule"),
                "x-ck-kind":"schedule", "x-ck-level":"advanced"
            }))}}),
        )
    };
    user_only(json!({
        "type":"object", "title":"Background maintenance",
        "description":"The dreamer's scheduled background tasks.", "x-ck-level":"simple",
        "properties":{
            "enabled":user_only(json!({"type":"boolean", "default":true,
                "title":"Enable background maintenance", "x-ck-level":"simple"})),
            "maintenance_default":user_only(json!({"type":"string", "default":"all",
                "title":"Nightly maintenance for projects", "x-ck-level":"advanced",
                "oneOf":[
                    {"const":"all", "title":"Every project with chats"},
                    {"const":"listed", "title":"Only projects switched on"}
                ]})),
            "max_tokens":user_only(json!({"type":"integer", "default":20_000_000,
                "minimum":1, "title":"Maintenance token budget", "x-ck-level":"advanced"})),
            "project_settings":leveled(per_project(json!({
                "branches":user_only(json!({"type":"array", "default":[],
                    "title":"Other live branches",
                    "items":user_only(json!({"type":"string", "default":"",
                        "title":"Branch name"}))})),
                "maintenance":user_only(json!({"type":"string", "default":"follow",
                    "title":"Nightly maintenance",
                    "oneOf":[
                        {"const":"follow", "title":"Follow the stack setting"},
                        {"const":"on", "title":"On"},
                        {"const":"off", "title":"Off"}
                    ]}))
            })), "advanced"),
            "tasks":user_only(json!({"type":"object", "title":"Tasks", "x-ck-level":"advanced",
                "properties":{
                    "classify-memories":schedule("Memory classification", "0 6 * * *"),
                    "compress-cues":schedule("Memory cue compression", "0 4 * * *")
                }}))
        }
    }))
}

/// A module whose project page mixes its own settings with personal rows:
/// a loose setting every scope changes, a loose one only Everywhere
/// changes, and Background maintenance.
fn mixed() -> Schema {
    schema(json!({
        "language":shared(json!({"type":"string", "default":"en", "title":"Language"})),
        "stack_only":user_only(json!({"type":"boolean", "default":false, "title":"Stack only"})),
        "dreamer":dreamer()
    }))
}

/// A page's sections at `level` and `at`, each by its key with its lines,
/// laid out as a module's page lays them out: a section's settings only
/// Everywhere can change are taken out first, and a section with no line
/// is left out.
fn page(schema: &Schema, level: &Level, name: &str, at: Depth) -> Vec<(String, Vec<String>)> {
    let mut sections = form_sections(&schema.fields);
    for section in &mut sections {
        section
            .fields
            .retain(|field| !only_everywhere(schema, level, &field.pointer));
    }
    let project = Project::at(level, name);
    sections
        .iter()
        .map(|shown| {
            let items = section(schema, shown, project, at, None);
            (shown.key.clone(), described(&items))
        })
        .filter(|(_, items)| !items.is_empty())
        .collect()
}

/// Each line by what it shows: a setting's pointer, the note's words, or a
/// personal row's path after `personal:`.
fn described(items: &[Item<'_>]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            Item::Setting(field) => field.pointer.clone(),
            Item::Note(words) => format!("note: {words}"),
            Item::Personal(row) => format!("personal: {}", row.path),
        })
        .collect()
}

fn project() -> Level {
    Level::Project(PROJECT.into())
}

fn own_row(path: &str) -> String {
    format!("personal: {path}")
}

fn section_of(page: &[(String, Vec<String>)], key: &str) -> Vec<String> {
    page.iter()
        .find(|(shown, _)| shown == key)
        .map(|(_, items)| items.clone())
        .unwrap_or_default()
}

#[test]
fn the_project_s_rows_take_the_map_s_place_with_one_note_before_them() {
    let schema = mixed();
    let level = project();
    let page = page(&schema, &level, NAME, Depth::Advanced);
    assert_eq!(
        page,
        [
            ("".to_owned(), vec!["/language".to_owned()]),
            (
                "/dreamer".to_owned(),
                vec![NOTE.into(), own_row(MAINTENANCE), own_row(BRANCHES)]
            ),
        ]
    );
    // The section keeps the module's own description over the note.
    let sections = form_sections(&schema.fields);
    let dreamer = sections.iter().find(|s| s.key == "/dreamer").unwrap();
    assert_eq!(
        dreamer.help,
        Some("The dreamer's scheduled background tasks.")
    );
    assert_eq!(dreamer.title, "Background maintenance");
}

#[test]
fn the_note_names_the_project_by_its_own_name() {
    assert_eq!(
        words::saved_for_project(NAME),
        "Saved in your personal settings for Atlas Web."
    );
}

#[test]
fn rows_hold_the_schema_s_members_at_the_project_s_own_entry() {
    let schema = mixed();
    let map = editing::known_field(&schema, "/dreamer/project_settings").unwrap();
    let rows = rows(&schema, map, PROJECT);
    let shown: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.path.as_str(),
                row.field.title.as_deref(),
                row.field.default.clone(),
                row.level,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                MAINTENANCE,
                Some("Nightly maintenance"),
                Some(json!("follow")),
                Depth::Advanced
            ),
            (
                BRANCHES,
                Some("Other live branches"),
                Some(json!([])),
                Depth::Advanced
            ),
        ]
    );
    for row in &rows {
        assert_eq!(
            personal::child(&schema, PROJECT, &row.path),
            Some(row.field),
            "{}",
            row.path
        );
    }
}

#[test]
fn everywhere_keeps_the_stack_choice_and_shows_no_project_rows_or_map() {
    let schema = mixed();
    let level = Level::User;
    assert_eq!(Project::at(&level, NAME), None);
    let page = page(&schema, &level, NAME, Depth::Advanced);
    assert_eq!(
        page,
        [
            (
                "".to_owned(),
                vec!["/language".to_owned(), "/stack_only".to_owned()]
            ),
            (
                "/dreamer".to_owned(),
                vec![
                    "/dreamer/enabled".to_owned(),
                    "/dreamer/maintenance_default".to_owned(),
                    "/dreamer/max_tokens".to_owned(),
                    "/dreamer/tasks".to_owned(),
                ]
            ),
        ]
    );
}

#[test]
fn a_workspace_page_shows_no_project_rows_and_no_map() {
    let schema = mixed();
    let level = Level::Workspace("w-studio".into());
    assert_eq!(Project::at(&level, NAME), None);
    let page = page(&schema, &level, NAME, Depth::Expert);
    assert_eq!(page, [("".to_owned(), vec!["/language".to_owned()])]);
}

#[test]
fn a_project_with_no_name_to_say_or_an_id_the_map_refuses_shows_no_rows() {
    let schema = mixed();
    for name in ["", "   "] {
        assert_eq!(Project::at(&project(), name), None, "{name:?}");
        let level = project();
        assert!(section_of(&page(&schema, &level, name, Depth::Expert), "/dreamer").is_empty());
    }
    // An id in another form than the map's keys take names no entry.
    let level = Level::Project("pj-0123456789ABCDEF".into());
    assert!(section_of(&page(&schema, &level, NAME, Depth::Expert), "/dreamer").is_empty());
    let level = project();
    assert_eq!(
        Project::at(&level, NAME),
        Some(Project {
            id: PROJECT,
            name: NAME
        })
    );
}

/// The pinned top-level example: a map of each project's maintenance
/// switch, with no group around it, sits among General's settings.
#[test]
fn a_top_level_map_s_rows_show_in_general_at_its_place() {
    let schema = decode_schema(include_bytes!(
        "../../../../../../fixtures/config-settings-v1/schema-display-hints.reply.json"
    ))
    .unwrap();
    let level = project();
    let enabled = "/maintenance/pj-0123456789abcdef/enabled";
    let general = section_of(&page(&schema, &level, NAME, Depth::Advanced), "");
    let at = general.iter().position(|line| line == NOTE).unwrap();
    assert_eq!(
        general[at - 1..at + 3],
        [
            "/idle_timeout".to_owned(),
            NOTE.to_owned(),
            own_row(enabled),
            "/model_ladder".to_owned()
        ]
    );
    assert_eq!(general.iter().filter(|line| *line == NOTE).count(), 1);
    // Nothing declares a level: the row waits for Advanced all the same.
    let simple = section_of(&page(&schema, &level, NAME, Depth::Simple), "");
    assert!(!simple.contains(&NOTE.to_owned()), "{simple:?}");
    assert!(!simple.contains(&own_row(enabled)), "{simple:?}");
    let expert = section_of(&page(&schema, &level, NAME, Depth::Expert), "");
    assert!(expert.contains(&own_row(enabled)), "{expert:?}");
    // Everywhere has the map's place but nothing in it.
    let everywhere = section_of(&page(&schema, &Level::User, NAME, Depth::Expert), "");
    assert!(!everywhere.iter().any(|line| line.contains("maintenance")));
}

/// A group with its own rows on both sides of the map.
fn background(map: Value) -> Schema {
    schema(json!({"background":shared(json!({
        "type":"object", "title":"Background", "description":"Work done while you are away.",
        "properties":{
            "before":shared(json!({"type":"boolean", "default":false, "title":"Before"})),
            "per_project":map,
            "after":shared(json!({"type":"integer", "default":1, "title":"After"}))
        }
    }))}))
}

fn members() -> Value {
    json!({"mode":mode(), "names":names()})
}

const MODE: &str = "/background/per_project/pj-0123456789abcdef/mode";
const NAMES: &str = "/background/per_project/pj-0123456789abcdef/names";

#[test]
fn the_note_follows_rows_before_the_map_and_is_not_repeated_after_it() {
    let schema = background(per_project(members()));
    let level = project();
    let lines = section_of(&page(&schema, &level, NAME, Depth::Advanced), "/background");
    assert_eq!(
        lines,
        [
            "/background/before".to_owned(),
            NOTE.to_owned(),
            own_row(MODE),
            own_row(NAMES),
            "/background/after".to_owned(),
        ]
    );
    let sections = form_sections(&schema.fields);
    assert_eq!(sections[0].help, Some("Work done while you are away."));
}

#[test]
fn each_map_s_run_has_its_own_note() {
    let schema = schema(json!({"background":shared(json!({
        "type":"object", "title":"Background", "properties":{
            "first":per_project(json!({"mode":mode()})),
            "between":shared(json!({"type":"boolean", "title":"Between"})),
            "second":per_project(json!({"names":names()}))
        }
    }))}));
    let level = project();
    assert_eq!(
        section_of(&page(&schema, &level, NAME, Depth::Advanced), "/background"),
        [
            NOTE.to_owned(),
            own_row("/background/first/pj-0123456789abcdef/mode"),
            "/background/between".to_owned(),
            NOTE.to_owned(),
            own_row("/background/second/pj-0123456789abcdef/names"),
        ]
    );
}

fn background_lines(schema: &Schema, at: Depth) -> Vec<String> {
    let level = project();
    section_of(&page(schema, &level, NAME, at), "/background")
}

/// `map` with `level` declared on the setting `at` names: the group, the
/// map, its entry, or one member.
fn with_level(at: &str, level: &str) -> Schema {
    let mut map = per_project(members());
    match at {
        "group" => {}
        "map" => map["x-ck-level"] = json!(level),
        "entry" => map["patternProperties"][PATTERN]["x-ck-level"] = json!(level),
        member => {
            map["patternProperties"][PATTERN]["properties"][member]["x-ck-level"] = json!(level)
        }
    }
    let mut schema = background(map);
    if at == "group" {
        let mut raw = schema.raw.clone();
        raw["properties"]["background"]["x-ck-level"] = json!(level);
        schema = decode_schema(
            json!({"module_id":MODULE, "schema_digest":"d", "schema":raw})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    }
    schema
}

#[test]
fn the_rows_wait_for_advanced_even_when_nothing_declares_a_level() {
    let schema = background(per_project(members()));
    assert_eq!(
        background_lines(&schema, Depth::Simple),
        Vec::<String>::new(),
        "no row and no note at Simple"
    );
    for at in [Depth::Advanced, Depth::Expert] {
        assert_eq!(
            background_lines(&schema, at),
            [
                "/background/before".to_owned(),
                NOTE.to_owned(),
                own_row(MODE),
                own_row(NAMES),
                "/background/after".to_owned(),
            ],
            "{at:?}"
        );
    }
}

#[test]
fn a_plainer_level_around_the_rows_does_not_show_them_before_advanced() {
    for at in ["group", "map", "entry", "mode"] {
        let schema = with_level(at, "simple");
        let simple = background_lines(&schema, Depth::Simple);
        assert!(
            !simple
                .iter()
                .any(|line| line.starts_with("personal:") || line == NOTE),
            "{at}: {simple:?}"
        );
        let advanced = background_lines(&schema, Depth::Advanced);
        assert!(advanced.contains(&own_row(MODE)), "{at}: {advanced:?}");
    }
}

#[test]
fn a_stricter_level_on_the_group_map_or_entry_holds_every_row_and_the_note_back() {
    for at in ["group", "map", "entry"] {
        let schema = with_level(at, "expert");
        let advanced = background_lines(&schema, Depth::Advanced);
        assert!(
            !advanced
                .iter()
                .any(|line| line.starts_with("personal:") || line == NOTE),
            "{at}: {advanced:?}"
        );
        let expert = background_lines(&schema, Depth::Expert);
        assert!(
            expert.contains(&NOTE.to_owned())
                && expert.contains(&own_row(MODE))
                && expert.contains(&own_row(NAMES)),
            "{at}: {expert:?}"
        );
    }
    // An unknown word reads as Expert, as it does for any setting.
    let schema = with_level("map", "wizard");
    assert!(!background_lines(&schema, Depth::Advanced).contains(&own_row(MODE)));
    assert!(background_lines(&schema, Depth::Expert).contains(&own_row(MODE)));
}

#[test]
fn a_stricter_member_waits_alone_and_its_siblings_keep_the_note() {
    let schema = with_level("mode", "expert");
    assert_eq!(
        background_lines(&schema, Depth::Advanced),
        [
            "/background/before".to_owned(),
            NOTE.to_owned(),
            own_row(NAMES),
            "/background/after".to_owned(),
        ]
    );
    assert_eq!(
        background_lines(&schema, Depth::Expert),
        [
            "/background/before".to_owned(),
            NOTE.to_owned(),
            own_row(MODE),
            own_row(NAMES),
            "/background/after".to_owned(),
        ]
    );
    // With every member held back, the run has no note either.
    let mut map = per_project(members());
    for member in ["mode", "names"] {
        map["patternProperties"][PATTERN]["properties"][member]["x-ck-level"] = json!("expert");
    }
    let schema = background(map);
    assert_eq!(
        background_lines(&schema, Depth::Advanced),
        [
            "/background/before".to_owned(),
            "/background/after".to_owned()
        ]
    );
}

#[test]
fn the_line_at_the_page_end_counts_the_rows_a_level_holds_back() {
    let schema = background(per_project(members()));
    let sections = form_sections(&schema.fields);
    let level = project();
    let project = Project::at(&level, NAME);
    let more = |at| depth::more_line(&left_out(&schema, &sections, project, at, None));
    // Before, After and the two personal rows all wait for Advanced.
    assert_eq!(
        more(Depth::Simple).as_deref(),
        Some("4 more settings show under Advanced.")
    );
    assert_eq!(more(Depth::Advanced), None);
    // Everywhere counts its own settings alone.
    assert_eq!(
        depth::more_line(&left_out(&schema, &sections, None, Depth::Simple, None)).as_deref(),
        Some("2 more settings show under Advanced.")
    );
    let schema = with_level("mode", "expert");
    let sections = form_sections(&schema.fields);
    assert_eq!(
        depth::more_line(&left_out(
            &schema,
            &sections,
            project,
            Depth::Advanced,
            None
        ))
        .as_deref(),
        Some("1 more setting shows under Expert.")
    );
}

#[test]
fn one_value_members_come_before_lists_each_in_the_module_s_order() {
    // Served as two lists between two choices.
    let schema = background(per_project(json!({
        "first_list":names(), "first_choice":mode(),
        "second_list":names(), "second_choice":mode()
    })));
    let entry = "/background/per_project/pj-0123456789abcdef";
    assert_eq!(
        background_lines(&schema, Depth::Advanced)[1..6],
        [
            NOTE.to_owned(),
            own_row(&format!("{entry}/first_choice")),
            own_row(&format!("{entry}/second_choice")),
            own_row(&format!("{entry}/first_list")),
            own_row(&format!("{entry}/second_list")),
        ]
    );
    // An order the module gives is the order each kind keeps.
    let mut later = mode();
    later["x-ck-order"] = json!(2);
    let mut sooner = mode();
    sooner["x-ck-order"] = json!(1);
    let schema = background(per_project(json!({
        "later":later, "list":names(), "sooner":sooner
    })));
    assert_eq!(
        background_lines(&schema, Depth::Advanced)[1..5],
        [
            NOTE.to_owned(),
            own_row(&format!("{entry}/sooner")),
            own_row(&format!("{entry}/later")),
            own_row(&format!("{entry}/list")),
        ]
    );
    // Served one-value first, the order stays as served.
    let schema = background(per_project(members()));
    assert_eq!(
        background_lines(&schema, Depth::Advanced)[2..4],
        [own_row(MODE), own_row(NAMES)]
    );
}

#[test]
fn a_map_or_entry_that_does_not_qualify_leaves_nothing_at_its_place() {
    let mut not_live = per_project(members());
    not_live["x-ck-apply"] = json!("restart");
    let mut entry_shared = per_project(members());
    entry_shared["patternProperties"][PATTERN]["x-ck-layers"] = json!(["user", "project"]);
    let mut required = per_project(members());
    required["patternProperties"][PATTERN]["required"] = json!(["mode"]);
    let mut hidden_entry = per_project(members());
    hidden_entry["patternProperties"][PATTERN]["x-ck-hidden"] = json!(true);
    for (case, map) in [
        ("map not live", not_live),
        ("entry not user-only", entry_shared),
        ("entry requires a member", required),
        ("entry hidden", hidden_entry),
    ] {
        let schema = background(map);
        for at in [Depth::Advanced, Depth::Expert] {
            assert_eq!(
                background_lines(&schema, at),
                [
                    "/background/before".to_owned(),
                    "/background/after".to_owned()
                ],
                "{case} at {at:?}"
            );
        }
    }
}

#[test]
fn a_member_that_does_not_qualify_is_left_out_and_its_sibling_stays() {
    let mut not_user_only = members();
    not_user_only["mode"]["x-ck-layers"] = json!(["user", "project"]);
    let mut composite = members();
    composite["mode"] = user_only(json!({"type":"object", "properties":{
        "leaf":user_only(json!({"type":"string"}))
    }}));
    let mut hidden = members();
    hidden["mode"]["x-ck-hidden"] = json!(true);
    for (case, members) in [
        ("not user-only", not_user_only),
        ("composite", composite),
        ("hidden", hidden),
    ] {
        let schema = background(per_project(members));
        assert_eq!(
            background_lines(&schema, Depth::Expert),
            [
                "/background/before".to_owned(),
                NOTE.to_owned(),
                own_row(NAMES),
                "/background/after".to_owned(),
            ],
            "{case}"
        );
    }
}

#[test]
fn a_section_without_a_marked_map_lays_out_as_its_rows_do() {
    // Two columns of one table share its one row.
    let column = json!({"type":"object", "x-ck-table":"per_model",
        "patternProperties": {"^.+$": {"type":"integer"}}});
    let schema = schema(json!({
        "loose":{"type":"integer", "x-ck-level":"simple"},
        "deep":{"type":"integer", "x-ck-level":"expert"},
        "group":{"type":"object", "properties":{
            "plain":{"type":"integer"},
            "limits":column.clone(),
            "row":{"type":"object", "properties":{"x":{"type":"boolean", "x-ck-level":"expert"}}},
            "caps":column
        }}
    }));
    let level = project();
    let project = Project::at(&level, NAME);
    for at in [Depth::Simple, Depth::Advanced, Depth::Expert] {
        for shown in form_sections(&schema.fields) {
            let expected: Vec<_> = depth::shown_rows(&shown, at, Some("/deep"))
                .into_iter()
                .map(Item::Setting)
                .collect();
            assert_eq!(
                section(&schema, &shown, project, at, Some("/deep")),
                expected
            );
        }
    }
}

/// A read whose person's own file holds `saved`, with the module's
/// combined values `effective` and the sources `sources` it names, and
/// any other layers in `others`, each as `(layer, project, document)`.
fn read(saved: Value, effective: Value, sources: Value, others: &[(&str, Value)]) -> Show {
    let mut layers = vec![json!({"layer":"user", "document":saved})];
    for (layer, document) in others {
        layers.push(json!({"layer":layer, "project_id":PROJECT, "document":document}));
    }
    serde_json::from_value(json!({
        "module_id":MODULE, "project_id":PROJECT, "base_generation":1,
        "effective":effective, "sources":sources, "layers":layers, "stamped":true
    }))
    .unwrap()
}

fn entry(value: Value) -> Value {
    json!({"dreamer":{"project_settings":{PROJECT:value}}})
}

/// Each of the project's rows with the value it shows and what the
/// person's own file saves at its exact place.
fn shown(show: &Show) -> Vec<(String, Option<Value>, Option<Value>)> {
    let schema = mixed();
    let map = editing::known_field(&schema, "/dreamer/project_settings").unwrap();
    rows(&schema, map, PROJECT)
        .iter()
        .map(|row| {
            (
                row.path.clone(),
                value(show, row).cloned(),
                saved(show, &row.path).cloned(),
            )
        })
        .collect()
}

fn line(path: &str, value: Value, saved: Option<Value>) -> (String, Option<Value>, Option<Value>) {
    (path.to_owned(), Some(value), saved)
}

#[test]
fn a_missing_entry_or_an_empty_one_shows_the_declared_defaults_and_saves_nothing() {
    let defaults = [
        line(MAINTENANCE, json!("follow"), None),
        line(BRANCHES, json!([]), None),
    ];
    // Another project's entry is that project's alone.
    let other = json!({"dreamer":{"project_settings":{OTHER_PROJECT:{"maintenance":"on"}}}});
    assert_eq!(shown(&read(other.clone(), other, json!({}), &[])), defaults);
    let empty = entry(json!({}));
    assert_eq!(shown(&read(empty.clone(), empty, json!({}), &[])), defaults);
    assert_eq!(shown(&read(json!({}), json!({}), json!({}), &[])), defaults);
}

#[test]
fn a_missing_member_shows_its_default_beside_a_saved_sibling() {
    let saved = entry(json!({"branches":["stable"]}));
    let show = read(saved.clone(), saved, json!({(BRANCHES):"user"}), &[]);
    assert_eq!(
        shown(&show),
        [
            line(MAINTENANCE, json!("follow"), None),
            line(BRANCHES, json!(["stable"]), Some(json!(["stable"]))),
        ]
    );
}

#[test]
fn a_saved_default_is_saved_and_shows_as_itself() {
    let saved = entry(json!({"maintenance":"follow", "branches":[]}));
    let show = read(saved.clone(), saved, json!({}), &[]);
    assert_eq!(
        shown(&show),
        [
            line(MAINTENANCE, json!("follow"), Some(json!("follow"))),
            line(BRANCHES, json!([]), Some(json!([]))),
        ]
    );
}

/// The daemon can name a source for the entry and the map, and fill a
/// member in the combined values, with nothing saved at the member.
#[test]
fn a_source_or_value_around_a_member_is_not_the_member_s_own() {
    let show = read(
        entry(json!({})),
        entry(json!({"maintenance":"on"})),
        json!({
            "/dreamer/project_settings":"user",
            "/dreamer/project_settings/pj-0123456789abcdef":"user"
        }),
        &[],
    );
    assert_eq!(
        shown(&show),
        [
            line(MAINTENANCE, json!("follow"), None),
            line(BRANCHES, json!([]), None),
        ]
    );
}

/// A value the project's own file holds at the same place is the project
/// file's, never the person's.
#[test]
fn a_project_file_value_at_the_same_place_is_never_read() {
    let project_file = entry(json!({"maintenance":"on", "branches":["release"]}));
    let show = read(
        json!({}),
        project_file.clone(),
        json!({(MAINTENANCE):"project", (BRANCHES):"project"}),
        &[("project", project_file.clone())],
    );
    assert_eq!(
        shown(&show),
        [
            line(MAINTENANCE, json!("follow"), None),
            line(BRANCHES, json!([]), None),
        ]
    );
    let own = entry(json!({"maintenance":"off"}));
    let show = read(
        own,
        project_file.clone(),
        json!({(MAINTENANCE):"project"}),
        &[("project", project_file)],
    );
    assert_eq!(
        shown(&show)[0],
        line(MAINTENANCE, json!("off"), Some(json!("off")))
    );
}

/// The page of `MODULE` at the project and the person's own settings for
/// it, both read.
fn read_both(schema: Schema) -> (SettingsState, Reads, DraftKey, DraftKey) {
    let mut state = SettingsState::default();
    state.schemas.insert(MODULE.into(), Ok(schema));
    let mut reads = Reads::default();
    let page = DraftKey::new(MODULE, project());
    let read = reads.begin(page.clone(), None, &[], 0).unwrap();
    let project_file = json!({"language":"fr"});
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        1,
        json!({"language":"fr", "stack_only":false, "dreamer":{"enabled":true}}),
        json!({"/language":"project", "/stack_only":"default"}),
    );
    test_data::layer(&mut shown, "project", None, Some(PROJECT), project_file);
    let above = test_data::show(&read, Half::Above, 1, json!({"language":"en"}), json!({}));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    let own = DraftKey::personal_project(MODULE, PROJECT);
    let read = reads.begin(own.clone(), None, &[], 0).unwrap();
    let saved = entry(json!({"branches":["stable"]}));
    let mut shown = test_data::show(&read, Half::Shown, 1, saved.clone(), json!({}));
    test_data::layer(&mut shown, "user", None, None, saved);
    let above = test_data::show(&read, Half::Above, 1, json!({}), json!({}));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    (state, reads, page, own)
}

/// What the project's page shows at `at`: its lines, each ordinary row's
/// value and line as the page reads them, and each personal row's value
/// from the person's own read.
fn page_shows(
    state: &SettingsState,
    reads: &Reads,
    key: &DraftKey,
    own: &DraftKey,
    at: Depth,
) -> Vec<String> {
    let Ok(schema) = &state.schemas[MODULE] else {
        panic!("the schema");
    };
    let level_rows = LevelRows::new(state, reads, key, &[]).unwrap();
    let user = reads.shown(state, own).unwrap();
    let mut sections = form_sections(&schema.fields);
    for section in &mut sections {
        section
            .fields
            .retain(|field| !only_everywhere(schema, &key.level, &field.pointer));
    }
    let project = Project::at(&key.level, NAME);
    let mut lines = Vec::new();
    for shown in &sections {
        for item in section(schema, shown, project, at, None) {
            lines.push(match item {
                Item::Setting(field) => {
                    let line = level_rows.line(
                        field,
                        &field.pointer,
                        RowRole::Field(Position::Row),
                        MODULE,
                    );
                    format!(
                        "{} = {:?} {line:?}",
                        field.pointer,
                        level_rows.value(&field.pointer)
                    )
                }
                Item::Note(words) => words,
                Item::Personal(row) => format!("{} = {:?}", row.path, value(user, &row)),
            });
        }
    }
    lines
}

/// A personal edit, on the module's page or on the branches' own page,
/// changes nothing the project's page shows of its own settings, adds no
/// setting only Everywhere changes, and leaves the project file's draft
/// untouched; discarding it changes nothing either.
#[test]
fn a_personal_edit_and_its_discard_leave_the_project_page_as_it_was() {
    let (mut state, reads, key, own) = read_both(mixed());
    let before = page_shows(&state, &reads, &key, &own, Depth::Advanced);
    assert!(
        !before.iter().any(|line| line.starts_with("/stack_only")),
        "{before:#?}"
    );
    assert!(
        before[0].starts_with("/language = Some(String(\"fr\"))"),
        "{before:#?}"
    );
    assert_eq!(before[1], words::saved_for_project(NAME));
    assert_eq!(
        before[2..],
        [
            format!("{MAINTENANCE} = Some(String(\"follow\"))"),
            format!("{BRANCHES} = Some(Array [String(\"stable\")])"),
        ]
    );
    let check = |state: &SettingsState, when: &str| {
        assert_eq!(
            page_shows(state, &reads, &key, &own, Depth::Advanced),
            before,
            "{when}"
        );
        assert!(
            state.drafts.get(&key).is_none_or(|draft| draft.is_empty()),
            "{when}"
        );
    };
    {
        let mut forms = state.draft_forms(&own).unwrap();
        assert!(forms.stage(MAINTENANCE, EditAction::Set(json!("on"))));
    }
    check(&state, "after the first personal edit");
    // The branches' own page changes the list as a whole.
    {
        let mut forms = state.draft_forms(&own).unwrap();
        assert!(forms.stage(BRANCHES, EditAction::Set(json!(["stable", "release"]))));
    }
    check(&state, "after an edit on the branches' page");
    assert_eq!(
        state.drafts[&own].held(),
        [
            own.edit(MAINTENANCE.into(), EditAction::Set(json!("on"))),
            own.edit(
                BRANCHES.into(),
                EditAction::Set(json!(["stable", "release"]))
            ),
        ]
    );
    assert!(LevelReview::default().discard_draft(&mut state, &own, Owner(1)));
    check(&state, "after discard");
    assert!(!state.drafts.contains_key(&own));
}

/// Laying a page out or reading its rows' values drafts nothing.
#[test]
fn laying_out_and_reading_the_rows_drafts_nothing() {
    let (state, reads, key, own) = read_both(mixed());
    for at in [Depth::Simple, Depth::Advanced, Depth::Expert] {
        page_shows(&state, &reads, &key, &own, at);
    }
    assert!(state.drafts.is_empty());
}

/// A one-value member is drawn on its module's page, and a list there and
/// on its own page, which also draws its items: never on a page of the map
/// of every project.
#[test]
fn the_rows_are_drawn_on_the_module_s_page_and_a_list_s_items_on_its_own() {
    let schema = mixed();
    let item = format!("{BRANCHES}/0");
    assert_eq!(owner_page(&schema, MAINTENANCE), None);
    assert_eq!(owner_page(&schema, BRANCHES), Some(BRANCHES));
    assert_eq!(owner_page(&schema, &item), Some(BRANCHES));
    assert!(drawn_on(&schema, None, MAINTENANCE));
    assert!(drawn_on(&schema, None, BRANCHES));
    assert!(drawn_on(&schema, Some(BRANCHES), BRANCHES));
    assert!(drawn_on(&schema, Some(BRANCHES), &item));
    assert!(!drawn_on(&schema, None, &item));
    assert!(!drawn_on(&schema, Some(BRANCHES), MAINTENANCE));
    let map = "/dreamer/project_settings";
    assert!(!drawn_on(&schema, Some(map), MAINTENANCE));
}
