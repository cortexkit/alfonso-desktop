//! Selects a setting's form from its declared schema, not its current value.

use super::{editing::personal, words};
use crate::wire::settings::{Field, FieldKind, Models};

/// Top-level named objects may be pages; objects within a page are rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    TopLevel,
    Row,
}

/// The control for a single scalar value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Switch,
    /// One of a closed set of values. Where they are all models, the app's
    /// model picker shows them ([`super::models::kinds::Kind::Closed`]).
    Menu,
    Number,
    /// Text the person types. Where it is a model's id alone, the app's
    /// model picker offers those ([`super::models::kinds::Kind`]).
    Text,
    Union,
    /// Any model, chosen in the app's model picker.
    Model,
    Path(PathKind),
    /// Text marked as a schedule ([`super::schedule`]): a picker of Off,
    /// every day, every week and its own cron text.
    Schedule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    Folder,
    File,
}

/// The schema and key constraint shared by the entries of a map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map<'a> {
    pub value: &'a Field,
    pub key_pattern: Option<&'a str>,
    pub model_keys: bool,
    pub table: Option<&'a str>,
}

impl<'a> Map<'a> {
    /// Named objects become foldable entries; other values use their own form.
    pub fn entry(self) -> Form<'a> {
        form(self.value, Position::Row)
    }

    pub fn accepts_key(self, name: &str) -> bool {
        self.key_pattern
            .is_none_or(|pattern| super::validation::matches_pattern(pattern, name))
    }
}

/// The page or row shape selected by the first matching rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form<'a> {
    Json,
    Key,
    Group,
    Map(Map<'a>),
    Switches,
    Object,
    /// Scalar items; Subconscious's `x-ck-ordered` hint controls reorder.
    List(Scalar),
    Scalar(Scalar),
    ReadOnly(&'static str),
}

const READ_ONLY: Form<'static> = Form::ReadOnly(words::NOT_HERE_YET);

pub fn ordered(field: &Field) -> bool {
    matches!(form(field, Position::Row), Form::List(_))
        && field
            .annotations
            .get("x-ck-ordered")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
}

/// Arrow keys move an ordered item by one position, staying within the list.
pub fn reorder_target(index: usize, len: usize, by: isize) -> Option<usize> {
    let target = index.saturating_add_signed(by).min(len.checked_sub(1)?);
    (index < len && target != index).then_some(target)
}

/// Explicit JSON and key forms win even if the rest of the schema describes
/// a shape for which we could build a different form.
pub fn form(field: &Field, position: Position) -> Form<'_> {
    match field.ck_kind.as_deref() {
        Some("json") => return Form::Json,
        Some("credential_ref") => return Form::Key,
        _ => {}
    }

    if field.kind == FieldKind::Object {
        let map = match (
            field.additional_properties.as_deref(),
            field.pattern_properties.len(),
        ) {
            (None, 0) => None,
            (Some(value), 0) => Some(Map {
                value,
                key_pattern: None,
                model_keys: false,
                table: None,
            }),
            (None, 1) => field
                .pattern_properties
                .first_key_value()
                .map(|(pattern, value)| Map {
                    value,
                    key_pattern: Some(pattern),
                    model_keys: false,
                    table: None,
                }),
            // A single entry form cannot represent overlapping value schemas.
            _ => return READ_ONLY,
        };
        return match map {
            None if field.children.is_empty() => READ_ONLY,
            // A marked setting that isn't a map must not expose its raw
            // members as a section on the module page.
            None if position == Position::TopLevel && !personal::marked(field) => Form::Group,
            Some(map) if matches!(map.entry(), Form::ReadOnly(_)) => READ_ONLY,
            Some(mut map) => {
                map.model_keys = matches!(field.models(), Some(Models::Keys { .. }));
                if field.children.is_empty()
                    && map.key_pattern.is_some()
                    && matches!(map.entry(), Form::Scalar(_))
                {
                    map.table = annotation(field, "x-ck-table").filter(|id| table_id(id));
                }
                Form::Map(map)
            }
            None if field
                .children
                .iter()
                .all(|member| form(member, Position::Row) == Form::Scalar(Scalar::Switch)) =>
            {
                Form::Switches
            }
            None => Form::Object,
        };
    }

    if field.kind == FieldKind::Array {
        return match field.items.as_deref().map(|item| form(item, Position::Row)) {
            Some(Form::Scalar(item)) => Form::List(item),
            _ => READ_ONLY,
        };
    }

    if field.kind == FieldKind::String {
        if matches!(field.models(), Some(Models::Any { .. })) {
            return Form::Scalar(Scalar::Model);
        }
        match (field.ck_kind.as_deref(), annotation(field, "x-ck-path")) {
            (Some("path"), Some("folder")) => return Form::Scalar(Scalar::Path(PathKind::Folder)),
            (Some("path"), Some("file")) => return Form::Scalar(Scalar::Path(PathKind::File)),
            (Some(super::schedule::KIND), _) => return Form::Scalar(Scalar::Schedule),
            _ => {}
        }
    }

    match &field.kind {
        FieldKind::Boolean => Form::Scalar(Scalar::Switch),
        FieldKind::Integer | FieldKind::Number | FieldKind::String | FieldKind::Scalars(_)
            if !field.choices.is_empty() =>
        {
            Form::Scalar(Scalar::Menu)
        }
        FieldKind::Integer | FieldKind::Number => Form::Scalar(Scalar::Number),
        FieldKind::String => Form::Scalar(Scalar::Text),
        FieldKind::Scalars(_) => Form::Scalar(Scalar::Union),
        _ => READ_ONLY,
    }
}

fn annotation<'a>(field: &'a Field, name: &str) -> Option<&'a str> {
    field.annotations.get(name)?.as_str()
}

fn table_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    id.len() <= 40
        && bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

pub fn table_of(field: &Field) -> Option<&str> {
    if personal::marked(field) {
        return None;
    }
    match form(field, Position::Row) {
        Form::Map(map) => map.table,
        _ => None,
    }
}

/// Ordinary rows omit project-keyed personal settings. A table is one
/// keyboard stop and occupies the first of its columns' slots.
pub fn page_rows<'a>(fields: &[&'a Field]) -> Vec<&'a Field> {
    let mut seen = std::collections::BTreeSet::new();
    fields
        .iter()
        .copied()
        .filter(|field| !personal::marked(field))
        .filter(|field| table_of(field).is_none_or(|id| seen.insert(id)))
        .collect()
}

/// Keep each column's field intact, including its scope and apply rules.
pub fn table_columns<'a>(module: &'a [Field], table: &str) -> Vec<&'a Field> {
    super::form_sections(module)
        .into_iter()
        .flat_map(|section| section.fields)
        .filter(|field| table_of(field) == Some(table))
        .collect()
}

/// The table the setting at `path` draws, where it is one of the table's
/// own columns. A table joins settings the module's page lists, so a map
/// inside a map's entries that carries the same mark is never drawn as
/// that table: its address names an entry, and the table's columns would
/// show and change the top-level settings instead of its own values.
pub fn table_at<'a>(module: &'a [Field], field: &'a Field, path: &str) -> Option<&'a str> {
    table_of(field).filter(|table| {
        table_columns(module, table)
            .iter()
            .any(|column| column.pointer == path)
    })
}

#[cfg(test)]
mod census_tests;

#[cfg(test)]
mod hint_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::settings::state::SettingsState;
    use crate::panes::settings::{Page, form_navigation, form_sections, step_nav};
    use crate::wire::health::ModuleNames;
    use crate::wire::settings::{Modules, Schema, decode_modules, decode_schema};
    use serde_json::{Value, json};

    fn schema(properties: Value) -> Schema {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "demo",
                "schema_digest": "demo",
                "schema": {"type": "object", "properties": properties}
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn field(declaration: Value) -> Field {
        schema(json!({"setting": declaration})).fields.remove(0)
    }

    #[test]
    fn explicit_forms_beat_groups_maps_lists_and_scalar_controls() {
        for (annotation, expected) in [("json", Form::Json), ("credential_ref", Form::Key)] {
            let group = field(
                json!({"x-ck-kind": annotation, "type": "object", "properties": {
                    "enabled": {"type": "boolean"}
                }}),
            );
            let map = field(json!({"x-ck-kind": annotation, "type": "object",
                "additionalProperties": {"type": "number"},
                "patternProperties": {"x": {"type": "number"}}
            }));
            let list = field(
                json!({"x-ck-kind": annotation, "type": "array", "items": {"type": "string"}}),
            );
            let scalar =
                field(json!({"x-ck-kind": annotation, "type": "string", "enum": ["one", "two"]}));
            for setting in [group, map, list, scalar] {
                assert_eq!(form(&setting, Position::TopLevel), expected);
                assert_eq!(form(&setting, Position::Row), expected);
            }
        }
    }

    #[test]
    fn top_level_named_objects_are_groups_and_nested_ones_are_rows() {
        let schema = schema(json!({
            "group": {"type": "object", "title": "Checks", "additionalProperties": false,
                "properties": {
                    "checks": {"type": "object", "properties": {"a": {"type": "boolean"}, "b": {"type": "boolean"}}},
                    "mixed": {"type": "object", "properties": {"a": {"type": "boolean"}, "b": {"type": "boolean", "x-ck-kind": "json"}}}
                }
            },
            "loose": {"type": "string"},
            "not_group": {"type": "object", "x-ck-kind": "json", "properties": {"a": {"type": "boolean"}}}
        }));
        let sections = form_sections(&schema.fields);
        assert_eq!(
            sections
                .iter()
                .map(|section| (section.key.as_str(), section.title.as_str()))
                .collect::<Vec<_>>(),
            [("", "General"), ("/group", "Checks")]
        );
        assert_eq!(
            sections[0]
                .fields
                .iter()
                .map(|field| field.pointer.as_str())
                .collect::<Vec<_>>(),
            ["/loose", "/not_group"]
        );
        let group = &schema.fields[0];
        assert_eq!(form(group, Position::TopLevel), Form::Group);
        assert_eq!(form(group, Position::Row), Form::Object);
        let switches = sections[1].fields[0];
        assert_eq!(form(switches, Position::TopLevel), Form::Group);
        assert_eq!(form(switches, Position::Row), Form::Switches);
        assert_eq!(form(sections[1].fields[1], Position::Row), Form::Object);
    }

    #[test]
    fn a_map_with_named_members_is_not_a_group_or_an_object_of_switches() {
        let map = field(
            json!({"type": "object", "properties": {"enabled": {"type": "boolean"}},
                "additionalProperties": {"type": "object", "properties": {"size": {"type": "integer"}}}
            }),
        );
        for position in [Position::TopLevel, Position::Row] {
            let Form::Map(shape) = form(&map, position) else {
                panic!("expected a map")
            };
            assert_eq!(map.children[0].pointer, "/setting/enabled");
            assert_eq!(shape.key_pattern, None);
            assert_eq!(shape.entry(), Form::Object);
        }
        let pattern_map = field(
            json!({"type": "object", "properties": {"enabled": {"type": "boolean"}},
                "additionalProperties": false, "patternProperties": {"^[a-z]+$": {"type": "boolean"}}
            }),
        );
        let Form::Map(shape) = form(&pattern_map, Position::TopLevel) else {
            panic!("expected a pattern map")
        };
        assert_eq!(shape.key_pattern, Some("^[a-z]+$"));
        assert_eq!(shape.entry(), Form::Scalar(Scalar::Switch));
    }

    #[test]
    fn maps_with_ambiguous_or_unsupported_entry_schemas_are_read_only() {
        for schema in [
            json!({"type":"object", "properties":{"named":{"type":"boolean"}},
                "patternProperties":{"^a":{"type":"string"},"a$":{"type":"string"}}}),
            json!({"type":"object", "properties":{"named":{"type":"boolean"}},
                "additionalProperties":{"type":"string"},"patternProperties":{"^a":{"type":"string"}}}),
            json!({"type":"object", "properties":{"named":{"type":"boolean"}},
                "additionalProperties":{"type":"array","items":{"type":"object"}}}),
            json!({"type":"object", "patternProperties":{"^a":{"oneOf":[{"type":"object"},{"type":"object"}]}}}),
        ] {
            let setting = field(schema);
            for position in [Position::TopLevel, Position::Row] {
                assert_eq!(
                    form(&setting, position),
                    Form::ReadOnly("This setting can't be changed here yet.")
                );
            }
        }
    }

    #[test]
    fn scalar_lists_and_scalars_use_their_declared_controls() {
        for (schema, control) in [
            (json!({"type":"boolean"}), Scalar::Switch),
            (json!({"type":"integer"}), Scalar::Number),
            (json!({"type":"number"}), Scalar::Number),
            (json!({"type":"string"}), Scalar::Text),
            (json!({"type":"string","enum":["one","two"]}), Scalar::Menu),
            (json!({"type":["integer","string"]}), Scalar::Union),
            (json!({"type":"string","x-ck-kind":"path"}), Scalar::Text),
        ] {
            assert_eq!(
                form(&field(schema.clone()), Position::Row),
                Form::Scalar(control)
            );
            assert_eq!(
                form(
                    &field(json!({"type":"array","items":schema})),
                    Position::Row
                ),
                Form::List(control)
            );
        }
    }

    #[test]
    fn undeclared_shapes_and_non_scalar_lists_never_offer_a_json_editor() {
        for schema in [
            json!({"type":"array"}),
            json!({"type":"array","items":{"type":"object","properties":{"a":{"type":"boolean"}}}}),
            json!({"type":"array","items":{"type":"string","x-ck-kind":"json"}}),
            json!({"type":"object","additionalProperties":true}),
            json!({"type":["object","null"]}),
            json!({"oneOf":[{"type":"object"},{"type":"object"}]}),
        ] {
            assert_eq!(
                form(&field(schema), Position::TopLevel),
                Form::ReadOnly("This setting can't be changed here yet.")
            );
        }
    }

    #[test]
    fn aft_checker_has_a_menu_per_key_and_bash_env_has_text_per_key() {
        let schema = decode_schema(include_bytes!(
            "../../../../../fixtures/aft-config-schema/config.schema.aft.json"
        ))
        .unwrap();
        let pages = form_sections(&schema.fields);
        for (page, pointer, control) in [
            ("", "/checker", Scalar::Menu),
            ("/bash", "/bash/env", Scalar::Text),
        ] {
            let setting = pages
                .iter()
                .find(|section| section.key == page)
                .unwrap()
                .fields
                .iter()
                .find(|field| field.pointer == pointer)
                .unwrap();
            let Form::Map(map) = form(setting, Position::Row) else {
                panic!("expected a map at {pointer}")
            };
            assert_eq!(map.key_pattern, Some("^.+$"));
            assert_eq!(map.entry(), Form::Scalar(control));
        }
    }

    /// A table is drawn only at one of its own top-level columns. A map
    /// inside a map's entries that carries the same mark keeps its own
    /// values, even though its pointer, relative to the entry, reads the
    /// same as the top-level column's.
    #[test]
    fn a_table_is_drawn_only_at_one_of_its_top_level_columns() {
        let per_model = json!({"type":"object", "x-ck-table":"per_model",
            "patternProperties": {"^.+$": {"type":"integer"}}});
        let schema = schema(json!({
            "limits": per_model.clone(),
            "providers": {"type":"object", "additionalProperties": {
                "type":"object", "properties": {"limits": per_model}}}
        }));
        let module = &schema.fields;
        let top = crate::panes::settings::editing::known_field(&schema, "/limits").unwrap();
        assert_eq!(table_at(module, top, "/limits"), Some("per_model"));
        let inner = "/providers/anthropic/limits";
        let nested = crate::panes::settings::editing::known_field(&schema, inner).unwrap();
        assert_eq!(
            nested.pointer, "/limits",
            "the entry's own pointer is relative"
        );
        assert_eq!(
            table_of(nested),
            Some("per_model"),
            "the entry's map has the mark"
        );
        assert_eq!(table_at(module, nested, inner), None);
    }

    /// Each module is listed by the one title the person reads. The name
    /// a module has inside CortexKit ("AFT") is never shown or spoken
    /// with it, and no name is made from its id.
    #[test]
    fn settings_navigation_lists_each_module_by_its_title_alone() {
        let state = SettingsState {
            modules: Some(Ok(decode_modules(br#"{
                "stamped": true,
                "modules": [
                    {"module_id": "aft", "display_name": "Agent Foundational Toolkit", "status": "adopted", "gated": true},
                    {"module_id": "magic-context", "display_name": "Context and Memory Manager", "status": "adopted", "gated": true},
                    {"module_id": "plexus", "display_name": "Plexus", "status": "adopted", "gated": true}
                ]
            }"#).unwrap())),
            ..SettingsState::default()
        };
        let catalog = serde_json::from_value(json!({
            "op": "catalog.list", "generation": 1,
            "modules": [
                {"module_id": "aft", "module_name": "AFT", "roles": [], "control_ops": []},
                {"module_id": "magic-context", "roles": [], "control_ops": []},
                {"module_id": "plexus", "module_name": "Plexus", "roles": [], "control_ops": []}
            ]
        }))
        .unwrap();
        let names = ModuleNames::from_catalog(&catalog);
        let pages = form_navigation(&state, &names, true);
        // Settings' own pages, Appearance, Safety level, Spending and Setup,
        // come first, and About last.
        let labels: Vec<&str> = pages.iter().map(|page| page.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Appearance & input",
                "Safety level",
                "Spending",
                "Setup",
                "Agent Foundational Toolkit",
                "Context and Memory Manager",
                "Plexus",
                "About"
            ]
        );
        assert_eq!(
            pages[4].heading,
            Some(crate::panes::settings::MODULES_HEADING)
        );
        assert_eq!(pages[6].heading, None);
        assert_eq!(names.name("aft"), "aft");
    }

    /// The list down the left has Appearance, Safety level, Spending and Setup, then one row per module that
    /// has settings, in readable-name order: no page of all modules, no row
    /// for a module whose schema reads with no settings, and never a
    /// module's sections. Ctrl+Tab steps through those rows, a setting's
    /// own page counting as its module's.
    #[test]
    fn navigation_lists_only_modules_with_settings_and_never_their_sections() {
        let row = |id: &str, name: Option<&str>| {
            serde_json::from_value(json!({
                "module_id": id, "display_name": name, "status": "adopted", "gated": true
            }))
            .unwrap()
        };
        let mut state = SettingsState {
            modules: Some(Ok(Modules {
                stamped: true,
                modules: vec![
                    row("alpha", Some("Zed")),
                    row("broca", None),
                    row("engram", Some("Backup & Restore")),
                    row("inspect", Some("Inspect")),
                ],
                projects: Vec::new(),
            })),
            ..SettingsState::default()
        };
        let selected = Page::Module("engram".into());
        let names = ModuleNames::default();
        let listing = |state: &SettingsState| {
            form_navigation(state, &names, true)
                .into_iter()
                .map(|item| item.label)
                .collect::<Vec<_>>()
        };
        // Before their settings are read, every module is listed.
        assert_eq!(
            listing(&state),
            [
                "Appearance & input",
                "Safety level",
                "Spending",
                "Setup",
                "Backup & Restore",
                "Broca",
                "Inspect",
                "Zed",
                "About"
            ]
        );
        state
            .schemas
            .insert("alpha".into(), Err("read failed".into()));
        state
            .schemas
            .insert("inspect".into(), Ok(schema(json!({}))));
        state.schemas.insert(
            "engram".into(),
            Ok(schema(json!({
                "loose":{"type":"string"},
                "group":{"type":"object","title":"Backups","properties":{"one":{"type":"string"}}}
            }))),
        );
        assert_eq!(
            listing(&state),
            [
                "Appearance & input",
                "Safety level",
                "Spending",
                "Setup",
                "Backup & Restore",
                "Broca",
                "Zed",
                "About"
            ],
            "a module with no settings leaves the list, and sections never join it"
        );
        let pages = form_navigation(&state, &names, true);
        let broca = Page::Module("broca".into());
        assert_eq!(step_nav(&pages, &Page::Appearance, 1), Page::Safety);
        assert_eq!(step_nav(&pages, &Page::Safety, 1), Page::Spending);
        assert_eq!(step_nav(&pages, &Page::Spending, 1), Page::Setup);
        assert_eq!(step_nav(&pages, &Page::Setup, 1), selected);
        assert_eq!(step_nav(&pages, &selected, 1), broca);
        assert_eq!(step_nav(&pages, &broca, -1), selected);
        assert_eq!(
            step_nav(&pages, &Page::Values("engram".into(), "/loose".into()), 1),
            broca,
            "a setting's own page steps on from its module"
        );
        assert_eq!(
            step_nav(&pages, &Page::Module("alpha".into()), 1),
            Page::Licenses,
            "Licenses follows the modules"
        );
        assert_eq!(
            step_nav(&pages, &Page::Licenses, 1),
            Page::Appearance,
            "the last row wraps to the first"
        );
    }
}
