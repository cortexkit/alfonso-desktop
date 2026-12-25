//! Every field shape the settings census and the recorded samples declare,
//! read at a project through synthetic layers above it. Each value row's
//! tag comes from the exact source the read gives that pointer: the
//! module's default, Everywhere, the workspace, the project itself, no
//! one, or a value the reply left out. The census schemas are the modules'
//! own `config.schema` replies; the layers over them are made up here, one
//! per row in turn, so every shape meets every source.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::super::form_sections;
use super::super::levels::{Half, Reads, test_data};
use super::*;
use crate::wire::projects::Workspace;
use crate::wire::settings::{FieldKind, Schema, decode_schema};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// The census modules' schemas, the Agent Foundational Toolkit's, and the
/// recorded samples whose schemas declare a table, an ordered list, a
/// model picker, a folder list, opaque JSON and titled choices.
fn schemas() -> Vec<Schema> {
    let root = fixtures();
    let mut schemas: Vec<Schema> = fs::read_dir(root.join("settings-census"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with(".schema.json"))
        .map(|path| {
            let module = path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .trim_end_matches(".schema.json")
                .to_owned();
            // The census stores the raw schema, not the reply around it.
            let schema: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            decode_schema(
                &serde_json::to_vec(
                    &json!({"module_id": module, "schema_digest": "census", "schema": schema}),
                )
                .unwrap(),
            )
            .unwrap()
        })
        .collect();
    for reply in [
        "aft-config-schema/config.schema.aft.json",
        "config-settings-v1/schema-display-hints.reply.json",
        "config-settings-v1/schema-flexible.reply.json",
        "config-settings-v1/schema-titled-values.reply.json",
        "config-settings-v1/schema.reply.json",
    ] {
        schemas.push(decode_schema(&fs::read(root.join(reply)).unwrap()).unwrap());
    }
    schemas
}

/// A value the setting at `field` takes, for a layer to set: its default
/// where it declares one, else its first choice, else one of its kind.
fn sample(field: &Field) -> Value {
    if let Some(value) = &field.default {
        return value.clone();
    }
    if let Some(first) = field.choices.first() {
        return first.clone();
    }
    match forms::form(field, Position::Row) {
        Form::Key => return json!({"vault_ref": "sample-reference"}),
        Form::Json => return json!({"sample": true}),
        Form::List(_) => return json!([]),
        _ => {}
    }
    let kind = match &field.kind {
        FieldKind::Scalars(kinds) => kinds.first().map_or("string", String::as_str),
        FieldKind::Boolean => "boolean",
        FieldKind::Integer => "integer",
        FieldKind::Number => "number",
        _ => "string",
    };
    match kind {
        "boolean" => json!(true),
        "integer" => json!(1),
        "number" => json!(1.5),
        _ => json!("sample"),
    }
}

/// Puts `value` at `pointer` in `document`, making the objects on the way.
fn put(document: &mut Value, pointer: &str, value: Value) {
    let mut at = document;
    let tokens: Vec<String> = pointer
        .split('/')
        .skip(1)
        .map(|token| token.replace("~1", "/").replace("~0", "~"))
        .collect();
    for (i, token) in tokens.iter().enumerate() {
        if !at.is_object() {
            *at = Value::Object(Map::new());
        }
        let members = at.as_object_mut().unwrap();
        if i + 1 == tokens.len() {
            members.insert(token.clone(), value);
            return;
        }
        at = members.entry(token.clone()).or_insert(json!({}));
    }
}

/// Where a row's value comes from in the synthetic read.
#[derive(Clone, Copy, Debug)]
enum Through {
    /// Only the module's default, where it declares one.
    Default,
    Everywhere,
    Workspace,
    Project,
    /// The reply leaves the value out, default or not.
    Left,
}

const TURNS: [Through; 5] = [
    Through::Default,
    Through::Everywhere,
    Through::Workspace,
    Through::Project,
    Through::Left,
];

/// The shape a row draws, by name, so the test can say which it met.
fn shape(field: &Field) -> Option<&'static str> {
    Some(match forms::form(field, Position::Row) {
        Form::Scalar(forms::Scalar::Switch) => "switch",
        Form::Scalar(forms::Scalar::Menu) if !field.choice_titles.is_empty() => "titled choice",
        Form::Scalar(forms::Scalar::Menu) => "choice",
        Form::Scalar(forms::Scalar::Number) => "number",
        Form::Scalar(forms::Scalar::Text) => "text",
        Form::Scalar(forms::Scalar::Union) => "union",
        Form::Scalar(forms::Scalar::Model) => "model picker",
        Form::Scalar(forms::Scalar::Path(_)) => "path",
        Form::Scalar(forms::Scalar::Schedule) => "schedule",
        Form::List(forms::Scalar::Path(_)) => "path list",
        Form::List(_) if forms::ordered(field) => "ordered list",
        Form::List(_) => "list",
        Form::Json => "json",
        Form::Key => "credential",
        _ => return None,
    })
}

/// The tag a row read through `from` must carry.
fn expected(field: &Field, from: Through) -> Tag {
    match from {
        Through::Default if field.default.is_some() => Tag::Default,
        Through::Default => Tag::NotSet,
        Through::Everywhere => Tag::inherited(Origin::Everywhere),
        Through::Workspace => Tag::inherited(Origin::Workspace(Some("Studio".into()))),
        Through::Project => Tag::SetHere,
        Through::Left if field.default.is_some() => Tag::Unknown,
        Through::Left => Tag::NotSet,
    }
}

/// Every value row of every pinned schema, at project P in workspace W
/// (named Studio), shows the source the read gives its own pointer: the
/// default, Everywhere, the workspace, the project, nothing, or Unknown
/// for a declared default the reply left out. None is ever drawn as a
/// working control without a value: Unknown is not usable.
#[test]
fn every_supported_shape_tags_its_value_by_its_own_source_at_a_project() {
    let workspaces: Vec<Workspace> =
        serde_json::from_value(json!([{"workspaceId": "W", "name": "Studio"}])).unwrap();
    let mut met = std::collections::BTreeSet::new();
    let mut tables = 0;
    let mut checked = 0;
    for schema in schemas() {
        let id = schema.module_id.clone();
        let mut state = SettingsState::default();
        state.schemas.insert(id.clone(), Ok(schema.clone()));
        let mut reads = Reads::default();
        let read = reads
            .begin(DraftKey::new(&id, Level::Project("P".into())), None, &[], 0)
            .unwrap();
        let rows: Vec<&Field> = form_sections(&schema.fields)
            .into_iter()
            .flat_map(|section| section.fields)
            .collect();
        let (mut effective, mut defaults) = (json!({}), json!({}));
        let (mut user, mut workspace, mut project) = (json!({}), json!({}), json!({}));
        let mut sources = Map::new();
        let mut turns = Vec::new();
        for (i, field) in rows.iter().enumerate() {
            tables += usize::from(forms::table_of(field).is_some());
            if shape(field).is_none() {
                continue;
            }
            let from = TURNS[i % TURNS.len()];
            turns.push((*field, from));
            let pointer = field.pointer.as_str();
            if let Some(default) = &field.default {
                put(&mut defaults, pointer, default.clone());
            }
            let layer = match from {
                Through::Default if field.default.is_some() => "default",
                Through::Everywhere => "user",
                Through::Workspace => "workspace",
                Through::Project => "project",
                Through::Default | Through::Left => continue,
            };
            let value = sample(field);
            match layer {
                "user" => put(&mut user, pointer, value.clone()),
                "workspace" => put(&mut workspace, pointer, value.clone()),
                "project" => put(&mut project, pointer, value.clone()),
                _ => {}
            }
            put(&mut effective, pointer, value);
            sources.insert(pointer.to_owned(), json!(layer));
        }
        let mut shown = test_data::show(
            &read,
            Half::Shown,
            4,
            effective.clone(),
            Value::Object(sources),
        );
        test_data::layer(&mut shown, "default", None, None, defaults);
        test_data::layer(&mut shown, "user", None, None, user);
        test_data::layer(&mut shown, "workspace", Some("W"), None, workspace);
        test_data::layer(&mut shown, "project", None, Some("P"), project);
        let above = test_data::show(&read, Half::Above, 4, effective, json!({}));
        assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
        assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
        let rows = LevelRows::new(&state, &reads, read.key(), &workspaces).unwrap();
        for (field, from) in turns {
            let line = rows.line(field, &field.pointer, RowRole::Field(Position::Row), "Demo");
            let tag = line.tag.clone().expect("every value row has a tag");
            assert_eq!(
                tag,
                expected(field, from),
                "{id}{}: read through {from:?}",
                field.pointer
            );
            assert_eq!(
                tag.usable(),
                tag != Tag::Unknown,
                "{id}{}: only a value the reply left out has no control",
                field.pointer
            );
            met.insert(shape(field).unwrap());
            checked += 1;
        }
    }
    for shape in [
        "switch",
        "choice",
        "titled choice",
        "number",
        "text",
        "union",
        "model picker",
        "path list",
        "list",
        "ordered list",
        "json",
        "credential",
    ] {
        assert!(met.contains(shape), "no pinned schema exercised a {shape}");
    }
    assert!(tables > 0, "a pinned schema declares a table");
    assert!(checked > 200, "only {checked} rows were read");
}

/// A map's keys each read their own source, the table's included; one
/// with no source of its own borrows none from the map around it, and a
/// member of a map's entry takes nothing from the entry or the map.
#[test]
fn map_keys_and_entry_members_never_take_the_source_of_the_map_around_them() {
    let root = fixtures();
    let schema = decode_schema(
        &fs::read(root.join("config-settings-v1/schema-display-hints.reply.json")).unwrap(),
    )
    .unwrap();
    let table = schema
        .fields
        .iter()
        .find(|field| forms::table_of(field).is_some())
        .expect("the sample declares a table");
    let id = schema.module_id.clone();
    let mut state = SettingsState::default();
    state.schemas.insert(id.clone(), Ok(schema.clone()));
    let mut reads = Reads::default();
    let read = reads
        .begin(DraftKey::new(&id, Level::Project("P".into())), None, &[], 0)
        .unwrap();
    let map = &table.pointer;
    let own = super::super::editing::join(map, "sample/fast");
    let borrowed = super::super::editing::join(map, "sample/standard");
    let value = sample(
        table
            .additional_properties
            .as_deref()
            .or(table.pattern_properties.values().next())
            .unwrap(),
    );
    let mut effective = json!({});
    put(&mut effective, &own, value.clone());
    put(&mut effective, &borrowed, value.clone());
    let mut project = json!({});
    put(&mut project, &own, value.clone());
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        2,
        effective.clone(),
        json!({ map.as_str(): "user", own.as_str(): "project" }),
    );
    test_data::layer(&mut shown, "project", None, Some("P"), project);
    let above = test_data::show(&read, Half::Above, 2, effective, json!({}));
    reads.receive(&mut state, &read, Half::Shown, Some(shown));
    reads.receive(&mut state, &read, Half::Above, Some(above));
    let rows = LevelRows::new(&state, &reads, read.key(), &[]).unwrap();
    let entry = forms::form(table, Position::Row);
    let Form::Map(map_form) = entry else {
        panic!("a table is a map");
    };
    let line = |path: &str| rows.line(map_form.value, path, RowRole::Field(Position::Row), "Demo");
    assert_eq!(line(&own).tag, Some(Tag::SetHere));
    let borrowed = line(&borrowed);
    assert_eq!(borrowed.tag, None, "no source of its own, none borrowed");
    assert_eq!(borrowed.source, None);
}
