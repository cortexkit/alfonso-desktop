//! Choosing a model for a setting that names models: which models the
//! setting's own rules let it take at the level being edited, and the one
//! draft change that adds a model as a map's key together with a value for
//! each of the map's columns.
//!
//! A model is always written as the exact text Routing lists, its provider,
//! a slash, then its model unchanged (see `models::Offer::value`). A key is
//! escaped for a JSON pointer only where it is joined into a path, so `p`
//! with `m` and `p` with `p/m` stay the two different keys `p/m` and
//! `p/p/m`.
//!
//! "Already set" asks what the level being edited holds itself, with the
//! unsent draft applied. It never asks what the page shows: the page also
//! shows what a level above sets and what the module ships, and neither
//! stops this level from setting a key of its own.

use serde_json::Value;

use super::super::forms::{self, Form, Position, Scalar};
use super::super::validation::{named, own_rule};
use super::complete_add::{Opener, Refused, opener};
use super::{
    AddRefusal, CopyKind, Draft, DraftForms, EditAction, ListEdit, allowed_field, change_value,
    covers, field_allows, inside_list, join, known_field, permitted, typed_value, validate,
    writable,
};
use crate::wire::settings::{DraftKey, Field, FieldKind, Level, Schema, ShowPair};

/// The module and setting whose model entries are percentages. A map takes
/// the percent unit only where all four hold: this module, this setting,
/// keys declared as models, and one value pattern that is a number with
/// declared bounds. A map of the same shape anywhere else is a plain
/// number.
pub const PERCENT_MODULE: &str = "magic-context";
pub const PERCENT_POINTER: &str = "/execute_threshold_percentage";

/// Why a model can't be chosen for a setting. Either way the model is
/// shown but can't be picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restriction {
    /// The setting's own rules refuse it: a map key that names one of the
    /// map's declared settings, or a key or value the setting's pattern
    /// refuses.
    NotAllowed,
    /// The map already holds this exact key at the level being edited,
    /// the unsent draft included.
    AlreadySet,
    /// This computer lacks something the value needs. The schema's own list
    /// of values says which one needs what, so the page finds this, never
    /// [`DraftForms::model_restriction`].
    Unmet,
}

/// A setting that takes one model as its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueTarget<'a> {
    /// The setting at this pointer holds a single model.
    Field(&'a str),
    /// Replaces the item at this index of the list at this pointer.
    Item(&'a str, usize),
    /// Adds an item to the end of the list at this pointer.
    Append(&'a str),
}

/// Where a chosen model goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelTarget<'a> {
    /// A key of the map at this pointer, which is one of a table's columns
    /// when the map is drawn as a table.
    Keys(&'a str),
    /// A key of the map at this pointer, whose values are objects. Their
    /// fields are filled in on the sheet for a new entry, which adds the key
    /// ([`super::complete_add`]).
    Entry(&'a str),
    Value(ValueTarget<'a>),
}

/// Why adding a model to a map staged nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelAddRefusal {
    /// The setting isn't a map keyed by models whose every value this
    /// choice can edit, or none of its columns can be set at this level.
    Unavailable,
    /// The map's own rules refuse the key.
    Restricted(Restriction),
    /// No column would be written: none has a declared default and none
    /// was given a value.
    NothingToWrite,
    /// The value given for the column at this pointer breaks its rules, or
    /// the column doesn't take part at this level.
    Invalid(String),
    /// The draft couldn't take every value as one change.
    NotStaged,
}

/// One column of a map keyed by models: the map itself when it isn't drawn
/// as a table, or one of the table's maps.
#[derive(Clone, Debug)]
pub struct ModelColumn<'a> {
    /// The column map's pointer. A key's value sits at the pointer joined
    /// with the key.
    pub path: String,
    /// The column map's declaration: its title and description.
    pub map: &'a Field,
    /// The declaration every entry's value shares: its default, bounds,
    /// choices and title.
    pub value: &'a Field,
    pub control: Scalar,
    /// Whether the level being edited may set this column. One that may
    /// not takes no part in an add and is never written.
    pub available: bool,
    /// Whether the column's numbers are percentages; see [`PERCENT_MODULE`].
    pub percent: bool,
    key_pattern: Option<&'a str>,
}

impl ModelColumn<'_> {
    /// The value a new entry starts at: the value declaration's own
    /// default, where it has a valid one. Never a value the map holds,
    /// not even its saved Default entry. None leaves the column unset, and
    /// an unset column is written only once the person gives it a value.
    pub fn start(&self) -> Option<Value> {
        self.value
            .default
            .clone()
            .filter(|value| self.accepts(value))
    }

    /// Whether `value` passes every rule of the value declaration: its
    /// type, choices and bounds. A menu takes the choice's stored value,
    /// never its title.
    pub fn accepts(&self, value: &Value) -> bool {
        validate(self.value, value, &self.path).is_none()
    }

    /// Typed text read as this column's value, or None while it isn't a
    /// value the column takes. A number keeps its fraction where the
    /// declaration allows one, and may be typed with digit groups.
    pub fn read(&self, text: &str) -> Option<Value> {
        typed_value(self.value, text)
            .ok()
            .filter(|value| self.accepts(value))
    }

    fn accepts_key(&self, name: &str) -> bool {
        forms::Map {
            value: self.value,
            key_pattern: self.key_pattern,
            model_keys: true,
            table: None,
        }
        .accepts_key(name)
    }
}

/// The columns a model chosen for the map at `map` gets a value in, in the
/// order the page declares them, or None when this choice can't add to
/// the map. That is when the map isn't declared as keyed by models
/// ([`Models::Keys`](crate::wire::settings::Models)), or when a value
/// the level could set isn't a number, a menu or a switch.
pub fn model_columns<'a>(
    schema: &'a Schema,
    level: &Level,
    map: &str,
) -> Option<Vec<ModelColumn<'a>>> {
    if inside_list(schema, map) {
        return None;
    }
    let field = known_field(schema, map)?;
    let Form::Map(shape) = forms::form(field, Position::Row) else {
        return None;
    };
    if !shape.model_keys {
        return None;
    }
    let table = forms::table_at(&schema.fields, field, map);
    let fields: Vec<(String, &Field)> = match table {
        Some(table) => forms::table_columns(&schema.fields, table)
            .into_iter()
            .map(|column| (column.pointer.clone(), column))
            .collect(),
        None => vec![(map.to_owned(), field)],
    };
    let mut columns = Vec::with_capacity(fields.len());
    for (path, column) in fields {
        let Form::Map(shape) = forms::form(column, Position::Row) else {
            return None;
        };
        let Form::Scalar(control) = shape.entry() else {
            return None;
        };
        let available =
            allowed_field(schema, level, &path).is_some() && field_allows(shape.value, level);
        let editable =
            shape.model_keys && matches!(control, Scalar::Number | Scalar::Menu | Scalar::Switch);
        // A column the level can't set is shown as unavailable and never
        // written, so its kind doesn't stop the others; a single map has
        // no other column to fall back on.
        if !editable && (available || table.is_none()) {
            return None;
        }
        columns.push(ModelColumn {
            percent: percent(schema, &path, column, shape),
            path,
            map: column,
            value: shape.value,
            control,
            available,
            key_pattern: shape.key_pattern,
        });
    }
    Some(columns)
}

fn percent(schema: &Schema, path: &str, column: &Field, shape: forms::Map<'_>) -> bool {
    schema.module_id == PERCENT_MODULE
        && path == PERCENT_POINTER
        && shape.model_keys
        && shape.key_pattern.is_some()
        && column.pattern_properties.len() == 1
        && column.additional_properties.is_none()
        && shape.value.kind == FieldKind::Number
        && shape.value.minimum.is_some()
        && shape.value.maximum.is_some()
}

/// Whether the map at `map` is keyed by models and holds an object under
/// each, so a model is chosen as the key first and the fields are filled in
/// afterwards. False where no new entry can be added at the draft's level.
pub fn takes_entries(schema: &Schema, key: &DraftKey, map: &str) -> bool {
    let keyed = known_field(schema, map).is_some_and(
        |field| matches!(forms::form(field, Position::Row), Form::Map(shape) if shape.model_keys),
    );
    keyed && matches!(opener(schema, key, map), Opener::Entry(_))
}

/// What the level of `key` holds itself at `path`, with the unsent `draft`
/// applied. See [`DraftForms::level_value`].
pub(super) fn level_value(
    key: &DraftKey,
    pair: &ShowPair,
    draft: Option<&Draft>,
    path: &str,
) -> Option<Value> {
    let mut value = key
        .level
        .document(&pair.shown)
        .and_then(|document| document.pointer(path))
        .cloned();
    for change in draft.into_iter().flat_map(|draft| &draft.changes) {
        if covers(&change.path, path) {
            value = match &change.action {
                EditAction::Set(set) => set.pointer(&path[change.path.len()..]).cloned(),
                EditAction::Remove => None,
            };
        } else if covers(path, &change.path) {
            let tail = &change.path[path.len()..];
            match (&change.action, value.as_mut()) {
                (EditAction::Set(_), _) => change_value(
                    value.get_or_insert(Value::Null),
                    tail,
                    change.action.clone(),
                ),
                (EditAction::Remove, Some(held)) => {
                    change_value(held, tail, EditAction::Remove);
                }
                (EditAction::Remove, None) => {}
            }
        }
    }
    value
}

impl<'a> DraftForms<'a> {
    /// [`model_columns`] at this draft's level.
    pub fn model_columns(&self, map: &str) -> Option<Vec<ModelColumn<'a>>> {
        model_columns(self.schema, &self.key.level, map)
    }

    /// What the level being edited holds itself at `path`, with the unsent
    /// draft applied: a key added in the draft holds its value, and one the
    /// draft takes out holds none. What a level above sets or the module
    /// ships never counts.
    pub fn level_value(&self, path: &str) -> Option<Value> {
        level_value(self.key, self.pair, Some(&*self.draft), path)
    }

    /// Why the model `id` can't be chosen for `target`, or None when it
    /// can. Checked before the model is offered and again when it is
    /// chosen. A map's key is checked as adding a key is: one naming a
    /// declared setting of the map is not allowed, then one the level
    /// already holds is already set, then one the map's pattern refuses is
    /// not allowed. A value is checked against the rules of the setting,
    /// or of a list's items, never the list's own.
    pub fn model_restriction(&self, target: ModelTarget<'_>, id: &str) -> Option<Restriction> {
        match target {
            ModelTarget::Keys(map) => self.key_restriction(map, id),
            ModelTarget::Entry(map) => self.entry_restriction(map, id),
            ModelTarget::Value(target) => self.value_restriction(target, id),
        }
    }

    fn key_restriction(&self, map: &str, name: &str) -> Option<Restriction> {
        let Some(columns) = self.model_columns(map) else {
            return Some(Restriction::NotAllowed);
        };
        let mut taking = columns.iter().filter(|column| column.available).peekable();
        if name.is_empty() || taking.peek().is_none() {
            return Some(Restriction::NotAllowed);
        }
        if taking
            .clone()
            .any(|column| named(column.map, name).is_some())
        {
            return Some(Restriction::NotAllowed);
        }
        // A table's key is set when any of its columns holds it, even one
        // this level can't change.
        if columns
            .iter()
            .any(|column| self.level_value(&join(&column.path, name)).is_some())
        {
            return Some(Restriction::AlreadySet);
        }
        if taking.any(|column| !column.accepts_key(name)) {
            return Some(Restriction::NotAllowed);
        }
        None
    }

    /// The answer the sheet's Add would give for the name, so a model that
    /// can be picked never comes to a sheet that refuses it.
    fn entry_restriction(&self, map: &str, name: &str) -> Option<Restriction> {
        match self.new_name(map, name) {
            Ok(_) => None,
            Err(Refused::Name(AddRefusal::Duplicate)) => Some(Restriction::AlreadySet),
            Err(_) => Some(Restriction::NotAllowed),
        }
    }

    fn value_restriction(&self, target: ValueTarget<'_>, id: &str) -> Option<Restriction> {
        let level = &self.key.level;
        let rule = match target {
            ValueTarget::Field(path) => allowed_field(self.schema, level, path),
            ValueTarget::Item(path, _) | ValueTarget::Append(path) => {
                allowed_field(self.schema, level, path)
                    .and_then(|list| list.items.as_deref())
                    .filter(|item| field_allows(item, level))
            }
        };
        match rule {
            Some(rule) if own_rule(rule, &Value::String(id.into())).is_none() => None,
            _ => Some(Restriction::NotAllowed),
        }
    }

    /// Writes the model `id` to a setting that holds models as values,
    /// once [`Self::model_restriction`] allows it again. A list keeps its
    /// order and its repeats, as any list edit does. Ok(false) when the
    /// setting refused the edit.
    pub fn pick_value(&mut self, target: ValueTarget<'_>, id: &str) -> Result<bool, Restriction> {
        if let Some(restriction) = self.value_restriction(target, id) {
            return Err(restriction);
        }
        let value = Value::String(id.into());
        Ok(match target {
            ValueTarget::Field(path) => self.stage(path, EditAction::Set(value)),
            ValueTarget::Item(path, index) => self.list_edit(path, ListEdit::Set(index, value)),
            ValueTarget::Append(path) => self.list_edit(path, ListEdit::Append(value)),
        })
    }

    /// Every value adding the key `name` to the map at `map` would write,
    /// by exact pointer, or why the add would stage nothing. `chosen` holds
    /// the values the person gave, by column pointer. Each column this
    /// level may set is written with its chosen value, else its declared
    /// start; a column with neither is left out. Nothing is staged.
    pub fn model_add_writes(
        &self,
        map: &str,
        name: &str,
        chosen: &[(String, Value)],
    ) -> Result<Vec<(String, Value)>, ModelAddRefusal> {
        let columns = self
            .model_columns(map)
            .ok_or(ModelAddRefusal::Unavailable)?;
        if !columns.iter().any(|column| column.available) {
            return Err(ModelAddRefusal::Unavailable);
        }
        if let Some(restriction) = self.key_restriction(map, name) {
            return Err(ModelAddRefusal::Restricted(restriction));
        }
        if let Some((path, _)) = chosen.iter().enumerate().find_map(|(at, (path, value))| {
            let taking = columns
                .iter()
                .any(|column| column.available && column.path == *path);
            let repeated = chosen[..at].iter().any(|(earlier, _)| earlier == path);
            (!taking || repeated).then_some((path, value))
        }) {
            return Err(ModelAddRefusal::Invalid(path.clone()));
        }
        let level = &self.key.level;
        let mut writes = Vec::new();
        for column in columns.iter().filter(|column| column.available) {
            let given = chosen
                .iter()
                .find(|(path, _)| *path == column.path)
                .map(|(_, value)| value.clone());
            let Some(value) = given.or_else(|| column.start()) else {
                continue;
            };
            let path = join(&column.path, name);
            let invalid = || ModelAddRefusal::Invalid(column.path.clone());
            let field = allowed_field(self.schema, level, &path).ok_or_else(invalid)?;
            if validate(field, &value, &path).is_some()
                || !writable(field, level, &value)
                || !permitted(
                    self.schema,
                    self.key,
                    self.pair,
                    &path,
                    &EditAction::Set(value.clone()),
                )
            {
                return Err(invalid());
            }
            writes.push((path, value));
        }
        if writes.is_empty() {
            return Err(ModelAddRefusal::NothingToWrite);
        }
        Ok(writes)
    }

    /// Adds the key `name` to the map at `map`, with a value in every
    /// column [`Self::model_add_writes`] names, as one change to the
    /// draft: either every value lands at its exact pointer, ready for the
    /// plan, or the draft is left exactly as it was, other edits included.
    /// Nothing waits for a value later. Returns the pointers written, the
    /// first column's first.
    pub fn add_model_key(
        &mut self,
        map: &str,
        name: &str,
        chosen: &[(String, Value)],
    ) -> Result<Vec<String>, ModelAddRefusal> {
        let writes = self.model_add_writes(map, name, chosen)?;
        let before = self.draft.clone();
        let document = self.key.level.document(&self.pair.shown);
        for (path, value) in &writes {
            // A key this level saved and the draft takes out is set again
            // in place, so taking it back out later removes it again
            // instead of only dropping the new value.
            let saved_here = document.and_then(|doc| doc.pointer(path)).is_some();
            self.draft.stage(
                self.pair,
                self.key,
                path,
                EditAction::Set(value.clone()),
                (!saved_here).then_some(CopyKind::NewKey),
            );
        }
        self.check();
        let landed = writes.iter().all(|(path, value)| {
            let in_plan =
                self.draft.held.iter().any(|edit| covers(&edit.path, path))
                    || (document.and_then(|doc| doc.pointer(path)) == Some(value)
                        && !self.draft.changes.iter().any(|change| {
                            covers(&change.path, path) || covers(path, &change.path)
                        }));
            let new_issue = self.draft.issues.iter().any(|(at, issue)| {
                (covers(at, path) || covers(path, at)) && before.issues.get(at) != Some(issue)
            });
            in_plan && !new_issue && self.level_value(path).as_ref() == Some(value)
        });
        if !landed {
            *self.draft = before;
            return Err(ModelAddRefusal::NotStaged);
        }
        Ok(writes.into_iter().map(|(path, _)| path).collect())
    }
}

#[cfg(test)]
mod tests;
