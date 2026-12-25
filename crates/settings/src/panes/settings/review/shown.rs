//! Each change as the review dialog shows it. Both sides are written out
//! whole, a line for each item of a list, so a long or reordered list reads
//! complete in both columns. Each side says where its value comes from, as
//! seen from the scope being changed, so removing an override names the
//! value it would inherit and where that comes from. A credential is named
//! by its key's name in the vault, never by the reference the settings
//! store, and nothing of the plan's own encoding is shown.

use serde_json::Value;

use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, EditAction, Field, Level, PlanView, Schema};

use super::super::{NOT_SET, Page, editing, label_of, navigation, rows, setup, words};
use super::{Change, change_label, levels};

/// One side of a change: the value written out whole, and where it comes
/// from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    /// One line for each item of a list or member of an object; one line
    /// for anything else. An absent value reads "Not set", never as null,
    /// false, zero or an empty list.
    pub lines: Vec<String>,
    /// Where the value comes from, seen from the scope being changed: set
    /// there, inherited from a scope above, or the module's default. None
    /// while nothing sets it.
    pub source: Option<String>,
}

/// The name the review gives the setting at `path`: its title where the
/// schema declares one, reached through any map entry or list item on the
/// way; else the title of the setting it belongs to with the key or item
/// after it; else the path itself.
pub(super) fn label(schema: Option<&Schema>, path: &str) -> String {
    schema
        .and_then(|schema| {
            editing::known_field(schema, path)
                .filter(|field| field.title.is_some())
                .map(label_of)
                .or_else(|| change_label(schema, path))
        })
        .unwrap_or_else(|| path.to_owned())
}

/// The names over the setting at `path` of `module`, from the module down,
/// not counting the module: each setting on the way whose values have a
/// page of their own, and each map entry the path passes through, as the
/// links over the setting's own page name them.
pub(super) fn trail(schema: Option<&Schema>, module: &str, path: &str) -> Vec<String> {
    navigation::trail(schema, "", &Page::Values(module.into(), path.into()))
        .into_iter()
        .skip(1)
        .map(|crumb| crumb.title)
        .collect()
}

/// One side of a change at the setting `field`: `value` written out whole,
/// and `source` as seen from `level`, the scope being changed. A null value
/// is an absent side, as Subconscious records one, and has no source.
pub(super) fn side(
    state: &SettingsState,
    field: Option<&Field>,
    value: Option<&Value>,
    source: Option<&str>,
    level: &Level,
) -> Side {
    let value = value.filter(|value| !value.is_null());
    Side {
        lines: lines(state, field, value),
        source: value.and(source).map(|source| source_words(source, level)),
    }
}

/// `value` as lines: a list numbered item by item, an object member by
/// member, anything else as one line.
fn lines(state: &SettingsState, field: Option<&Field>, value: Option<&Value>) -> Vec<String> {
    let Some(value) = value else {
        return vec![NOT_SET.into()];
    };
    match value {
        Value::Array(items) if items.is_empty() => vec![words::EMPTY_MAP.into()],
        Value::Object(members) if members.is_empty() => vec![words::EMPTY_MAP.into()],
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(at, item)| format!("{}. {}", at + 1, written(state, None, item)))
            .collect(),
        Value::Object(members) if !vault_ref(value) => members
            .iter()
            .map(|(name, member)| format!("{name}: {}", written(state, None, member)))
            .collect(),
        _ => vec![written(state, field, value)],
    }
}

/// A value as one line for reading: a credential by its key's name in the
/// vault, a choice by its title, a switch as On or Off, a number with its
/// digits grouped, and an object or a list by its members, each separated
/// by commas.
fn written(state: &SettingsState, field: Option<&Field>, value: &Value) -> String {
    if vault_ref(value) {
        return key_name(state, value);
    }
    if let Some(field) = field.filter(|field| !field.choices.is_empty())
        && !value.is_null()
    {
        return rows::choice_label(field, value);
    }
    match value {
        Value::Null => NOT_SET.into(),
        Value::Bool(true) => words::SWITCH_ON.into(),
        Value::Bool(false) => words::SWITCH_OFF.into(),
        Value::Number(_) => rows::number_text(value),
        Value::String(text) if text.is_empty() => words::EMPTY_TEXT.into(),
        Value::String(text) => text.clone(),
        Value::Object(members) => members
            .iter()
            .map(|(name, member)| match member {
                Value::Object(_) | Value::Array(_) => {
                    format!("{name}: ({})", written(state, None, member))
                }
                _ => format!("{name}: {}", written(state, None, member)),
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Object(_) | Value::Array(_) => format!("({})", written(state, None, item)),
                _ => written(state, None, item),
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Whether `value` is a lone reference to a key in the vault.
fn vault_ref(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|members| members.len() == 1 && members.contains_key("vault_ref"))
}

/// A credential as its row names it: the key's name in the vault, or why
/// the name isn't known.
fn key_name(state: &SettingsState, value: &Value) -> String {
    match state.credential_keys.line(Some(value)) {
        setup::KeyLine::Key { text, warning, .. } => {
            text.or(warning).unwrap_or(words::NO_KEY).into()
        }
        setup::KeyLine::ReadOnly { notice, .. } => notice.into(),
    }
}

/// Where a value comes from, seen from `level`, the scope being changed:
/// set there, inherited from Everywhere or a workspace above it, set by a
/// project, or the module's default.
fn source_words(source: &str, level: &Level) -> String {
    match source {
        "default" => words::TAG_DEFAULT,
        here if here == level.layer() => words::TAG_SET_HERE,
        "user" => words::FROM_EVERYWHERE,
        "workspace" => words::FROM_UNNAMED_WORKSPACE,
        "project" => words::PROJECT_KIND,
        other => other,
    }
    .to_owned()
}

/// The projects a plan names, by id, each once in the order it names them:
/// those its rows are about, then those it says the change affects.
pub(super) fn readers(plan: &PlanView) -> Vec<String> {
    let affected = plan
        .raw
        .pointer("/plan/changeset/affected_projects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let mut readers: Vec<String> = Vec::new();
    for project in plan
        .fields
        .iter()
        .filter_map(|row| row.project_id.as_deref())
        .chain(affected)
    {
        if !readers.iter().any(|known| known == project) {
            readers.push(project.to_owned());
        }
    }
    readers
}

/// The draft of `key` beside the settings saved now, for the comparison
/// after the saved settings changed under its review: one change for each
/// held edit, its Now saved side from the level's latest complete read and
/// its Your draft side the edit itself, or for a removal the value and
/// source the scope would inherit from that same read. Nothing while the
/// read, the draft or the module's schema is missing.
pub fn compared(state: &SettingsState, reads: &levels::Reads, key: &DraftKey) -> Vec<Change> {
    let schema = state
        .schemas
        .get(&key.module_id)
        .and_then(|schema| schema.as_ref().ok());
    let (Some(pair), Some(draft), Some(schema)) =
        (reads.pair(state, key), state.drafts.get(key), schema)
    else {
        return Vec::new();
    };
    let level = &key.level;
    draft
        .held()
        .iter()
        .map(|edit| {
            let path = &edit.path;
            let field = editing::known_field(schema, path);
            let (value, source) = match &edit.action {
                EditAction::Set(value) => (Some(value.clone()), Some(level.layer())),
                EditAction::Remove => (
                    draft.preview(schema, pair, path),
                    pair.above.source_of(path),
                ),
            };
            Change {
                label: label(Some(schema), path),
                path: path.clone(),
                trail: trail(Some(schema), &key.module_id, path),
                saved: side(
                    state,
                    field,
                    pair.shown.value_at(path),
                    pair.shown.source_of(path),
                    level,
                ),
                draft: side(state, field, value.as_ref(), source, level),
                reader: None,
                takes_effect: None,
                reasons: Vec::new(),
                also: Vec::new(),
            }
        })
        .collect()
}
