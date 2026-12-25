use serde_json::{Value, json};

use super::*;
use crate::panes::settings::depth::{self, Depth};
use crate::panes::settings::editing::known_field;
use crate::panes::settings::levels::{Half, Reads, test_data};
use crate::panes::settings::state::SettingsState;
use crate::panes::settings::{form_sections, rows};
use crate::wire::settings::{EditAction, decode_schema};

const MODULE: &str = "demo";
const PROJECT: &str = "pj-0123456789abcdef";
const MAP: &str = "/background/maintenance";
const ENABLED: &str = "/background/maintenance/pj-0123456789abcdef/enabled";
const BRANCHES: &str = "/background/maintenance/pj-0123456789abcdef/branches";
const ORDINARY: &str = "/background/ordinary";

fn declaration() -> Value {
    json!({
        "type":"object", "x-ck-key-kind":"project_ref", "x-ck-layers":["user"],
        "x-ck-apply":"live", "patternProperties":{PROJECT_PATTERN:{
            "type":"object", "x-ck-layers":["user"], "x-ck-apply":"live", "properties":{
                "enabled":{"type":"boolean", "x-ck-layers":["user"], "x-ck-apply":"live"},
                "branches":{"type":"array", "items":{"type":"string"},
                    "x-ck-layers":["user"], "x-ck-apply":"live"}
            }
        }}
    })
}

fn schema(properties: Value) -> Schema {
    decode_schema(
        json!({"module_id":MODULE, "schema_digest":"d",
            "schema":{"type":"object", "properties":properties}})
        .to_string()
        .as_bytes(),
    )
    .unwrap()
}

fn properties(map: Value) -> Value {
    json!({"background":{"type":"object", "properties":{
        "maintenance":map, "ordinary":{"type":"boolean"}
    }}})
}

fn state(schema: Schema, key: &DraftKey) -> SettingsState {
    let mut state = SettingsState::default();
    state.schemas.insert(MODULE.into(), Ok(schema));
    let mut reads = Reads::default();
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let saved =
        json!({"background":{"maintenance":{PROJECT:{"enabled":false,"branches":["main"]}}}});
    let mut shown = test_data::show(&read, Half::Shown, 1, saved.clone(), json!({}));
    test_data::layer(&mut shown, "user", None, None, saved);
    let above = test_data::show(&read, Half::Above, 1, json!({}), json!({}));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    state
}

fn assert_no_ordinary_rows(schema: &Schema, case: &str) {
    let sections = form_sections(&schema.fields);
    let paths: Vec<_> = sections
        .iter()
        .flat_map(|section| depth::shown_rows(section, Depth::Expert, Some(MAP)))
        .map(|field| field.pointer.as_str())
        .collect();
    assert_eq!(paths, [ORDINARY], "{case}: ordinary rows");
    let sight = rows::Sight {
        at: Depth::Expert,
        reveal: Some(MAP),
        value_of: &|_| None,
    };
    for level in [
        Level::User,
        Level::Project(PROJECT.into()),
        Level::Workspace("W".into()),
    ] {
        for path in [MAP, ENABLED, BRANCHES] {
            assert!(
                !rows::shown_now(schema, &level, None, path, &|_| false, &sight),
                "{case}: {path} in {level:?}"
            );
            assert!(
                !rows::only_everywhere(schema, &level, path),
                "{case}: {path} must not link to Everywhere"
            );
        }
        assert!(rows::shown_now(
            schema,
            &level,
            None,
            ORDINARY,
            &|_| false,
            &sight
        ));
    }
}

fn assert_map_refused(schema: Schema, case: &str) {
    assert_no_ordinary_rows(&schema, case);
    assert!(
        map(known_field(&schema, MAP).unwrap()).is_none(),
        "{case}: map qualified"
    );
    let key = DraftKey::personal_project(MODULE, PROJECT);
    for path in [ENABLED, BRANCHES] {
        assert!(
            child(&schema, PROJECT, path).is_none(),
            "{case}: {path} qualified"
        );
    }
    let mut state = state(schema, &key);
    let mut draft = state.draft_forms(&key).unwrap();
    for (path, set) in [(ENABLED, json!(true)), (BRANCHES, json!([]))] {
        for action in [EditAction::Set(set), EditAction::Remove] {
            assert!(!draft.stage(path, action), "{case}: staged {path}");
            assert!(draft.draft().is_empty(), "{case}: held {path}");
        }
    }
}

#[test]
fn eligible_map_has_a_scalar_and_a_whole_list_but_no_ordinary_rows() {
    let schema = schema(properties(declaration()));
    assert_no_ordinary_rows(&schema, "eligible map");
    assert!(matches!(
        forms::form(child(&schema, PROJECT, ENABLED).unwrap(), Position::Row),
        Form::Scalar(_)
    ));
    assert!(matches!(
        forms::form(child(&schema, PROJECT, BRANCHES).unwrap(), Position::Row),
        Form::List(_)
    ));
    let key = DraftKey::personal_project(MODULE, PROJECT);
    let mut state = state(schema, &key);
    let mut draft = state.draft_forms(&key).unwrap();
    assert!(draft.stage(ENABLED, EditAction::Set(json!(true))));
    assert!(draft.stage(BRANCHES, EditAction::Set(json!([]))));
    assert_eq!(
        draft.draft().held(),
        [
            key.edit(ENABLED.into(), EditAction::Set(json!(true))),
            key.edit(BRANCHES.into(), EditAction::Set(json!([])))
        ]
    );
}

fn live_layer_negatives() -> [(&'static str, &'static str, Option<Value>); 5] {
    [
        ("missing layers", "x-ck-layers", None),
        (
            "multiple layers",
            "x-ck-layers",
            Some(json!(["user", "workspace"])),
        ),
        ("other layer", "x-ck-layers", Some(json!(["project"]))),
        ("missing apply", "x-ck-apply", None),
        ("non-live apply", "x-ck-apply", Some(json!("restart"))),
    ]
}

fn change(field: &mut Value, annotation: &str, value: Option<Value>) {
    let field = field.as_object_mut().unwrap();
    if let Some(value) = value {
        field.insert(annotation.into(), value);
    } else {
        field.remove(annotation).unwrap();
    }
}

#[test]
fn map_needs_its_own_explicit_live_user_annotations() {
    for (case, annotation, value) in live_layer_negatives() {
        let mut map = declaration();
        change(&mut map, annotation, value);
        assert_map_refused(schema(properties(map)), case);
    }
}

#[test]
fn entry_needs_its_own_explicit_live_user_annotations() {
    for (case, annotation, value) in live_layer_negatives() {
        let mut map = declaration();
        change(
            &mut map["patternProperties"][PROJECT_PATTERN],
            annotation,
            value,
        );
        assert_map_refused(schema(properties(map)), case);
    }
}

#[test]
fn map_rejects_an_extra_pattern_even_if_it_does_not_match_the_project() {
    let mut map = declaration();
    let entry = map["patternProperties"][PROJECT_PATTERN].clone();
    map["patternProperties"]["^other$"] = entry;
    assert_map_refused(schema(properties(map)), "two patterns");
}

#[test]
fn map_rejects_a_different_pattern_even_if_it_matches_the_project() {
    let mut map = declaration();
    map["patternProperties"] =
        json!({"^pj-[a-f0-9]{16}$":map["patternProperties"][PROJECT_PATTERN]});
    assert_map_refused(schema(properties(map)), "different pattern");
}

#[test]
fn map_rejects_a_malformed_pattern() {
    let mut map = declaration();
    map["patternProperties"] = json!({"[":map["patternProperties"][PROJECT_PATTERN]});
    assert_map_refused(schema(properties(map)), "malformed pattern");
}

#[test]
fn map_rejects_an_additional_properties_schema_alongside_the_pattern() {
    let mut map = declaration();
    map["additionalProperties"] = json!({"type":"string"});
    assert_map_refused(schema(properties(map)), "additional properties schema");
}

#[test]
fn map_rejects_a_non_object_entry() {
    let mut map = declaration();
    map["patternProperties"][PROJECT_PATTERN] =
        json!({"type":"boolean", "x-ck-layers":["user"], "x-ck-apply":"live"});
    assert_map_refused(schema(properties(map)), "non-object entry");
}

#[test]
fn entry_rejects_a_json_schema_required_name_even_without_a_declared_child() {
    for name in ["enabled", "undeclared"] {
        let mut map = declaration();
        map["patternProperties"][PROJECT_PATTERN]["required"] = json!([name]);
        assert_map_refused(schema(properties(map)), name);
    }
}

#[test]
fn entry_rejects_an_explicitly_required_child_without_json_schema_required() {
    let mut map = declaration();
    map["patternProperties"][PROJECT_PATTERN]["properties"]["enabled"]["x-ck-required"] =
        json!(true);
    assert_map_refused(schema(properties(map)), "explicitly required child");
}

fn assert_child_refused(member: Value, value: Value, case: &str) {
    let mut map = declaration();
    map["patternProperties"][PROJECT_PATTERN]["properties"]["enabled"] = member;
    let schema = schema(properties(map));
    assert!(
        child(&schema, PROJECT, ENABLED).is_none(),
        "{case}: child qualified"
    );
    assert!(
        child(&schema, PROJECT, BRANCHES).is_some(),
        "{case}: lost the eligible sibling"
    );
    let key = DraftKey::personal_project(MODULE, PROJECT);
    let mut state = state(schema, &key);
    let mut draft = state.draft_forms(&key).unwrap();
    for action in [EditAction::Set(value), EditAction::Remove] {
        assert!(
            !draft.stage(ENABLED, action),
            "{case}: staged the ineligible child"
        );
        assert!(
            draft.draft().is_empty(),
            "{case}: held the ineligible child"
        );
    }
    assert!(
        draft.stage(BRANCHES, EditAction::Set(json!([]))),
        "{case}: cannot stage the eligible sibling"
    );
    assert_eq!(
        draft.draft().held(),
        [key.edit(BRANCHES.into(), EditAction::Set(json!([])))]
    );
}

#[test]
fn a_child_needs_its_own_live_user_annotations_without_losing_its_sibling() {
    for (case, annotation, value) in live_layer_negatives() {
        let mut member = json!({"type":"boolean", "x-ck-layers":["user"], "x-ck-apply":"live"});
        change(&mut member, annotation, value);
        assert_child_refused(member, json!(true), case);
    }
}

#[test]
fn a_child_with_a_composite_control_is_not_a_personal_edit_target() {
    for (kind, mut member, value) in [
        (
            "object",
            json!({"type":"object", "properties":{"leaf":{"type":"string"}}}),
            json!({"leaf":"value"}),
        ),
        (
            "switch group",
            json!({"type":"object", "properties":{"leaf":{"type":"boolean"}}}),
            json!({"leaf":true}),
        ),
        (
            "map",
            json!({"type":"object", "additionalProperties":{"type":"boolean"}}),
            json!({"leaf":true}),
        ),
        (
            "list of objects",
            json!({"type":"array", "items":{"type":"object", "properties":{"leaf":{"type":"boolean"}}}}),
            json!([{"leaf":true}]),
        ),
    ] {
        member["x-ck-layers"] = json!(["user"]);
        member["x-ck-apply"] = json!("live");
        assert_child_refused(member, value, kind);
    }
}

#[test]
fn the_group_must_admit_user_edits_too() {
    let mut properties = properties(declaration());
    properties["background"]["x-ck-layers"] = json!(["project"]);
    let schema = schema(properties);
    assert!(map(known_field(&schema, MAP).unwrap()).is_some());
    assert!(child(&schema, PROJECT, ENABLED).is_none());
    assert!(child(&schema, PROJECT, BRANCHES).is_none());
    let key = DraftKey::personal_project(MODULE, PROJECT);
    let mut state = state(schema, &key);
    let mut draft = state.draft_forms(&key).unwrap();
    assert!(!draft.stage(ENABLED, EditAction::Set(json!(true))));
    assert!(draft.draft().is_empty());
}

#[test]
fn even_the_bound_id_must_match_the_map_key_pattern() {
    let project = "pj-0123456789ABCDEF";
    let path = format!("{MAP}/{project}/enabled");
    let schema = schema(properties(declaration()));
    assert!(child(&schema, project, &path).is_none());
    let key = DraftKey::personal_project(MODULE, project);
    let mut state = state(schema, &key);
    let mut draft = state.draft_forms(&key).unwrap();
    assert!(!draft.stage(&path, EditAction::Set(json!(true))));
    assert!(draft.draft().is_empty());
}

#[test]
fn a_marked_object_without_a_pattern_cannot_expose_its_members_as_a_group() {
    let schema = schema(json!({
        "not_a_map": {"type":"object", "x-ck-key-kind":"project_ref", "properties":{
            "exposed":{"type":"boolean"}
        }},
        "ordinary": {"type":"boolean"}
    }));
    let paths: Vec<_> = form_sections(&schema.fields)
        .iter()
        .flat_map(|section| depth::shown_rows(section, Depth::Expert, None))
        .map(|field| field.pointer.as_str())
        .collect();
    assert_eq!(paths, ["/ordinary"]);
}

#[test]
fn a_nested_marked_map_is_not_drawn_inside_its_parent_row() {
    let schema = schema(json!({"group":{"type":"object", "properties":{
        "parent":{"type":"object", "properties":{
            "maintenance":declaration(),
            "ordinary":{"type":"boolean"}
        }}
    }}}));
    let path = "/group/parent";
    let parent = known_field(&schema, path).unwrap();
    let sight = rows::Sight {
        at: Depth::Expert,
        reveal: None,
        value_of: &|_| None,
    };
    let shown: Vec<_> = parent
        .children
        .iter()
        .filter(|child| rows::member_shows(&schema, path, parent, child, &sight))
        .map(|child| child.pointer.as_str())
        .collect();
    assert_eq!(shown, ["/group/parent/ordinary"]);
}
