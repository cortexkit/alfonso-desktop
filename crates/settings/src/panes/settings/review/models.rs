//! The models a change is about, by their names. The settings store ids,
//! and the review says what the person chose: the model's name with the id
//! that is stored after it, "Claude Sonnet 5.5 (anthropic/claude-sonnet-5-5)".
//! A model the catalog doesn't name reads by its id alone. Only the review
//! in this app names them. What Subconscious or a phone is given to approve
//! keeps the stored text.

use serde_json::Value;

use super::super::editing::known_field;
use super::super::forms::{self, Form, Position};
use super::super::models::kinds::{Kind, key_name_id};
use super::{Change, Side};
use crate::panes::settings::state::SettingsState;
use crate::wire::model_names::Names;
use crate::wire::settings::{DraftKey, EditAction, Schema};

/// Which models one change names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mentions {
    /// The kind of the setting changed, where it holds a model or a list of
    /// them.
    kind: Option<Kind>,
    /// The keys on the way to it of maps keyed by models, exactly as stored.
    keys: Vec<String>,
}

impl Mentions {
    pub(super) fn of(schema: Option<&Schema>, path: &str) -> Self {
        let Some(schema) = schema else {
            return Self::default();
        };
        Self {
            kind: Kind::at(schema, path).or_else(|| Kind::of_items(schema, path)),
            keys: model_keys(schema, path),
        }
    }

    /// The catalog ids to look up the names of what `value` holds by.
    fn name_ids(&self, value: Option<&Value>) -> Vec<String> {
        let held = self.kind.iter().flat_map(|kind| {
            texts(value)
                .into_iter()
                .filter_map(|(_, id)| kind.name_id(id))
        });
        let keys = self.keys.iter().filter_map(|key| key_name_id(key));
        held.chain(keys).collect()
    }
}

/// The ids `value` holds, each with the line it stands on in the review: a
/// lone id on the first, a list's items each on their own.
fn texts(value: Option<&Value>) -> Vec<(usize, &str)> {
    match value {
        Some(Value::String(id)) if !id.is_empty() => vec![(0, id)],
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .filter_map(|(at, item)| Some((at, item.as_str().filter(|id| !id.is_empty())?)))
            .collect(),
        _ => Vec::new(),
    }
}

/// The keys along `path` that stand for models, as the person wrote them.
fn model_keys(schema: &Schema, path: &str) -> Vec<String> {
    let starts: Vec<usize> = path.match_indices('/').map(|(at, _)| at).collect();
    starts
        .iter()
        .skip(1)
        .filter(|at| {
            known_field(schema, &path[..**at]).is_some_and(|field| {
                matches!(forms::form(field, Position::Row), Form::Map(map) if map.model_keys)
            })
        })
        .map(|at| super::decoded(path[at + 1..].split('/').next().unwrap_or_default()))
        .collect()
}

/// `id` after the name the catalog gives it, or None where it gives none.
fn named(names: &Names, name_id: Option<String>, id: &str) -> Option<String> {
    let name = names.get(&name_id?)?.as_ref()?;
    Some(format!("{} ({id})", name.name))
}

impl Change {
    /// Puts the models' names into the change's words, ahead of their ids.
    pub fn name_models(&mut self, names: &Names) {
        for key in &self.models.keys {
            let Some(name) = named(names, key_name_id(key), key) else {
                continue;
            };
            for title in &mut self.trail {
                if title == key {
                    title.clone_from(&name);
                }
            }
            if let Some(owner) = self.label.strip_suffix(key.as_str()) {
                self.label = format!("{owner}{name}");
            }
        }
        let Some(kind) = &self.models.kind else {
            return;
        };
        for side in [&mut self.saved, &mut self.draft] {
            name_side(side, kind, names);
        }
    }
}

fn name_side(side: &mut Side, kind: &Kind, names: &Names) {
    for (at, id) in &side.ids {
        let Some(line) = side.lines.get_mut(*at) else {
            continue;
        };
        let titled = match kind {
            Kind::Closed(offers) => offers
                .iter()
                .find(|offer| offer.value() == *id)
                .and_then(|offer| offer.title.as_ref())
                .map(|title| format!("{title} ({id})")),
            Kind::Any | Kind::Of(_) | Kind::Id => None,
        };
        let Some(name) = titled.or_else(|| named(names, kind.name_id(id), id)) else {
            continue;
        };
        // An item of a list keeps its number in front.
        *line = if side.numbered {
            format!("{}. {name}", at + 1)
        } else {
            name
        };
    }
}

/// The ids in one side of a change, with the lines they stand on.
pub(super) fn ids(value: Option<&Value>) -> Vec<(usize, String)> {
    texts(value)
        .into_iter()
        .map(|(at, id)| (at, id.to_owned()))
        .collect()
}

/// The catalog ids of every model the draft of `key` names, before and after
/// its edits, so their names are there for its review.
pub fn draft_name_ids(state: &SettingsState, key: &DraftKey) -> Vec<String> {
    let (Some(draft), Some(Ok(schema))) =
        (state.drafts.get(key), state.schemas.get(&key.module_id))
    else {
        return Vec::new();
    };
    let shown = state.show_pairs.get(key).map(|pair| &pair.shown);
    let mut ids: Vec<String> = draft
        .held()
        .iter()
        .flat_map(|edit| {
            let mentions = Mentions::of(Some(schema), &edit.path);
            let after = match &edit.action {
                EditAction::Set(value) => Some(value),
                EditAction::Remove => None,
            };
            let before = shown.and_then(|shown| shown.value_at(&edit.path));
            let mut ids = mentions.name_ids(after);
            ids.extend(mentions.name_ids(before));
            ids
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests;
