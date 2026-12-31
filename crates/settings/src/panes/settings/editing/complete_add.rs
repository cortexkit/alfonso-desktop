//! Adding a whole list item, map entry or table row in one edit.
//!
//! The person fills the new value in on a sheet of its own, away from the
//! draft, and nothing reaches the draft until they press Add. Then the
//! value is staged on a copy of the draft made at that moment, and the
//! draft takes the copy only when the new value would go into the plan
//! whole: the edit that carries it is held, it stands where it was added
//! with the rest of its list or map unchanged, nothing inside it breaks a
//! rule, and no object around it gains a problem it didn't have. Otherwise
//! the draft stays exactly as it was and the refusal says why.
//!
//! The older Add, which stages a blank first and leaves the person to fill
//! it in on the page, stays only for picking a model as a map's key
//! (`DraftForms::add_key`). Where such a map holds an object under each
//! model, the model chosen comes to this Add as the new key's name.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::super::models::kinds::takes_level;
use super::model_keys::level_value;
use super::{
    AddRefusal, CopyKind, Draft, DraftForms, DraftIssue, ListEdit, allowed_field, budgets, covers,
    field_allows, forms, initial_value, inside_list, join, known_field, map_name_rule, members,
    named, named_maps, outermost_list, permitted, split, typed_value, validate, writable,
};
use crate::wire::settings::{
    DraftKey, DraftPart, EditAction, Field, FieldKind, Level, Schema, ShowPair,
};

/// Said beside an Add that is drawn but can't be used: the new entry is a
/// list or map of its own, or needs a chooser (a file or folder, a model,
/// a sign-in or JSON) that the Add sheet doesn't have.
pub const NEEDS_SEPARATE_EDITOR: &str = "This item needs a separate editor.";
/// Another item of the same list breaks a rule, so the list can't be
/// written with a new item until that one is fixed.
pub const OTHER_LIST_ENTRY: &str = "Correct the other entries in this list before adding one.";
/// Another field of the entry that would carry the new value breaks a rule.
pub const OTHER_ENTRY_MEMBER: &str = "Correct the other fields in this entry first.";
/// Adding would leave an enclosing object missing something it requires,
/// where the object's rule gives no field to name.
pub const COMPLETE_SECTION: &str = "Complete the required fields in this section first.";
/// A protection or a rule of this level declines the new value, and the
/// refusing code has no words of its own.
pub const NOT_AT_THIS_LEVEL: &str = "This item can’t be added at this level.";

/// Adding would leave an enclosing object without the required field
/// titled `title`.
pub fn complete_member(title: &str) -> String {
    format!("Complete {title} before adding this item.")
}

/// What an Add at a setting opens, judged from the schema at the draft's
/// level alone.
#[derive(Clone, Debug, PartialEq)]
pub enum Opener {
    /// A list of plain values, each new item one value of this control.
    List(forms::Scalar),
    /// A map whose new entry is a name and one plain value of this control.
    Keyed(forms::Scalar),
    /// A map whose new entry is an object of fields.
    Entry(EntryStart),
    /// A table: a new row is a name and one value for each column this
    /// level may set ([`row_columns`]).
    Table,
    /// Added through an existing chooser of its own (a model, a file or
    /// folder), never through the Add sheet.
    Specialist,
    /// Drawn, but disabled with [`NEEDS_SEPARATE_EDITOR`].
    SeparateEditor,
    /// No Add here.
    Unavailable,
}

/// Where a new object entry starts.
#[derive(Clone, Debug, PartialEq)]
pub enum EntryStart {
    /// Complete as the schema starts it: the sheet shows these values and
    /// Add confirms them.
    Defaults(Value),
    /// Still needs fields from the person; the sheet's controls start here.
    Members(Value),
}

/// Which place a value fills, for the rules about values left untouched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A new list item: an empty text never counts as one.
    Item,
    /// A map's or a table column's value: an empty text counts where the
    /// schema takes it, once the person typed and deleted back to it.
    Value,
}

/// Where an Add would go, for [`DraftForms::add_blocked`].
#[derive(Clone, Copy, Debug)]
pub enum Place<'a> {
    List(&'a str),
    Map(&'a str),
    /// Every column of a table, as drawn.
    Table(&'a [String]),
}

/// One complete Add. A value slot is None while the person hasn't given
/// it (an unpicked menu, an untouched number or text).
#[derive(Clone, Debug, PartialEq)]
pub enum Add<'a> {
    /// A new item at the end of the list at `list`.
    Item { list: &'a str, value: Option<Value> },
    /// A new key `name`, exactly as typed, in the map at `map`.
    Key {
        map: &'a str,
        name: &'a str,
        value: Option<Value>,
    },
    /// A new row `name` in a table. `columns` are all the table's columns
    /// as drawn; `values` holds a slot for each column that took part
    /// when the sheet opened ([`row_columns`]), and no other.
    Row {
        columns: &'a [String],
        name: &'a str,
        values: BTreeMap<String, Option<Value>>,
    },
}

/// Why an Add didn't happen. The draft is unchanged after every one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The name is blank, a field of its own, already there, or not one
    /// the map takes.
    Name(AddRefusal),
    /// A value the sheet still needs: an unpicked choice, an untouched
    /// number or text, or a required field left out.
    Incomplete,
    /// The value breaks a rule; the issue says which, and where.
    Invalid(DraftIssue),
    /// See [`NEEDS_SEPARATE_EDITOR`].
    SeparateEditor,
    /// See [`OTHER_LIST_ENTRY`].
    OtherListEntry,
    /// See [`OTHER_ENTRY_MEMBER`].
    OtherEntryMember,
    /// Adding would leave an enclosing object missing a required field:
    /// its title where the field has one ([`complete_member`]), else
    /// [`COMPLETE_SECTION`].
    MissingInSection { title: Option<String> },
    /// A protection or a rule of this level declines it, with the
    /// refusing code's own words where it has them, else
    /// [`NOT_AT_THIS_LEVEL`].
    Declined(Option<String>),
    /// The setting can't take an Add here now, or the table's columns are
    /// no longer the ones the sheet opened with.
    Unavailable,
}

impl Refused {
    /// What the sheet says, for a new key `name`. None where the sheet
    /// only keeps Add disabled, or where the setting changed under it.
    pub fn reason(&self, name: &str) -> Option<String> {
        Some(match self {
            Self::Name(why) => return why.reason(name),
            Self::Incomplete | Self::Unavailable => return None,
            Self::Invalid(issue) => issue.reason.clone(),
            Self::SeparateEditor => NEEDS_SEPARATE_EDITOR.into(),
            Self::OtherListEntry => OTHER_LIST_ENTRY.into(),
            Self::OtherEntryMember => OTHER_ENTRY_MEMBER.into(),
            Self::MissingInSection { title } => title
                .as_deref()
                .map_or_else(|| COMPLETE_SECTION.into(), complete_member),
            Self::Declined(why) => why.clone().unwrap_or_else(|| NOT_AT_THIS_LEVEL.into()),
        })
    }
}

/// What an Add at the list or map at `path` opens in `key`'s draft.
pub fn opener(schema: &Schema, key: &DraftKey, path: &str) -> Opener {
    if no_generic_add(schema, key, path) {
        return Opener::Unavailable;
    }
    let Some(field) = allowed_field(schema, &key.level, path) else {
        return Opener::Unavailable;
    };
    match forms::form(field, forms::Position::Row) {
        // What also takes a model's thinking level can be typed. The model
        // dialog leads to the sheet for that.
        forms::Form::List(forms::Scalar::Model)
            if field.items.as_deref().is_some_and(takes_level) =>
        {
            Opener::List(forms::Scalar::Text)
        }
        forms::Form::List(forms::Scalar::Model | forms::Scalar::Path(_)) => Opener::Specialist,
        forms::Form::List(item)
            if field
                .items
                .as_deref()
                .is_some_and(|items| field_allows(items, &key.level)) =>
        {
            Opener::List(item)
        }
        // A map inside a list's item has no address of its own to add at.
        forms::Form::Map(map) if !inside_list(schema, path) => {
            map_opener(schema, &key.level, field, map, path)
        }
        _ => Opener::Unavailable,
    }
}

/// The Spending Tracker's limits are Budgets' alone to edit, and a
/// budget's named maps are staged whole with their record, so neither
/// takes a generic Add.
fn no_generic_add(schema: &Schema, key: &DraftKey, path: &str) -> bool {
    (key.part == DraftPart::Module
        && key.module_id == budgets::MODULE
        && covers(budgets::ROOT, path))
        || (key == &budgets::key() && named_maps::overlaps(schema, path))
}

fn map_opener(
    schema: &Schema,
    level: &Level,
    field: &Field,
    map: forms::Map<'_>,
    path: &str,
) -> Opener {
    if map.model_keys && !matches!(map.entry(), forms::Form::Object | forms::Form::Switches) {
        return Opener::Specialist;
    }
    if !field_allows(map.value, level) {
        return Opener::Unavailable;
    }
    if forms::table_at(&schema.fields, field, path).is_some() {
        return if specialist(map.value) {
            Opener::SeparateEditor
        } else {
            Opener::Table
        };
    }
    match map.entry() {
        forms::Form::Scalar(forms::Scalar::Model | forms::Scalar::Path(_)) => {
            Opener::SeparateEditor
        }
        forms::Form::Scalar(control) => Opener::Keyed(control),
        forms::Form::Object | forms::Form::Switches => {
            entry_start(map.value, level).map_or(Opener::SeparateEditor, Opener::Entry)
        }
        // A new entry that is a list or map of its own would start empty.
        forms::Form::Json | forms::Form::Key | forms::Form::Map(_) | forms::Form::List(_) => {
            Opener::SeparateEditor
        }
        forms::Form::Group | forms::Form::ReadOnly(_) => Opener::Unavailable,
    }
}

/// The columns of a table that a new row fills: each one this level may
/// set. The sheet pins these when it opens, and an Add whose columns no
/// longer match is refused.
pub fn row_columns<'c>(
    schema: &Schema,
    key: &DraftKey,
    columns: &'c [String],
) -> Result<Vec<&'c str>, Refused> {
    let mut taking = Vec::new();
    for column in columns {
        match opener(schema, key, column) {
            Opener::Table => taking.push(column.as_str()),
            Opener::SeparateEditor => return Err(Refused::SeparateEditor),
            // A table keyed by model picks its rows through the model chooser.
            Opener::Specialist => return Err(Refused::Unavailable),
            // A column this level can't set takes no part and gets no edit.
            _ => {}
        }
    }
    if taking.is_empty() {
        return Err(Refused::Unavailable);
    }
    Ok(taking)
}

/// Whether a setting is edited only through a chooser of its own: JSON, a
/// sign-in, a model, a file or folder, or a list of models or paths. A model
/// that can have a thinking level is typed as well.
fn specialist(field: &Field) -> bool {
    !takes_level(field)
        && matches!(
            forms::form(field, forms::Position::Row),
            forms::Form::Json
                | forms::Form::Key
                | forms::Form::Scalar(forms::Scalar::Model | forms::Scalar::Path(_))
                | forms::Form::List(forms::Scalar::Model | forms::Scalar::Path(_))
        )
}

/// Where a new object entry starts: the defaults this level may set, with
/// every optional field that needs a chooser left out (it is edited on the
/// entry once added). None when the entry can't be completed on the sheet.
fn entry_start(value: &Field, level: &Level) -> Option<EntryStart> {
    if needs_separate_editor(value, level) {
        return None;
    }
    let (mut start, _) = initial_value(value, level);
    drop_specialists(value, &mut start);
    let complete = !missing_required(value, &start)
        && validate(value, &start, "").is_none()
        && writable(value, level, &start);
    Some(if complete {
        EntryStart::Defaults(start)
    } else {
        EntryStart::Members(start)
    })
}

/// The name a declared field has inside its object.
fn member_name(object: &Field, child: &Field) -> Option<String> {
    let (_, name, _) = split(child.pointer.strip_prefix(&object.pointer)?)?;
    Some(name)
}

fn required_in(object: &Field, child: &Field, name: &str) -> bool {
    child.required || object.required_properties.iter().any(|n| n == name)
}

/// Whether an object entry has a required field the sheet can't fill: one
/// this level can't set, one that needs a chooser, a list or map with no
/// default to start from, or a required name the schema doesn't describe.
fn needs_separate_editor(object: &Field, level: &Level) -> bool {
    let undeclared = object
        .required_properties
        .iter()
        .any(|name| named(object, name).is_none());
    undeclared
        || object.children.iter().any(|child| {
            let Some(name) = member_name(object, child) else {
                return false;
            };
            if !required_in(object, child, &name) {
                return false;
            }
            if !field_allows(child, level) || specialist(child) {
                return true;
            }
            match forms::form(child, forms::Position::Row) {
                forms::Form::Map(_) | forms::Form::List(_) => child.default.is_none(),
                forms::Form::Object | forms::Form::Switches => needs_separate_editor(child, level),
                forms::Form::ReadOnly(_) => true,
                _ => false,
            }
        })
}

/// Leaves out every optional field that needs a chooser, at any depth.
fn drop_specialists(object: &Field, value: &mut Value) {
    let Some(entries) = value.as_object_mut() else {
        return;
    };
    entries.retain(|name, member| {
        let Some(child) = members(object, name).next() else {
            return true;
        };
        if specialist(child) {
            return required_in(object, child, name);
        }
        drop_specialists(child, member);
        true
    });
}

/// Whether a field marked required, by the schema's `required` or by
/// `x-ck-required`, is absent at any depth.
fn missing_required(object: &Field, value: &Value) -> bool {
    let Some(entries) = value.as_object() else {
        return false;
    };
    object
        .required_properties
        .iter()
        .any(|name| !entries.contains_key(name))
        || object.children.iter().any(|child| {
            child.required
                && member_name(object, child).is_some_and(|name| !entries.contains_key(&name))
        })
        || entries.iter().any(|(name, member)| {
            members(object, name)
                .next()
                .is_some_and(|child| missing_required(child, member))
        })
}

/// Whether a value holds a field that only a chooser may set.
fn holds_specialist(object: &Field, value: &Value) -> bool {
    value.as_object().is_some_and(|entries| {
        entries.iter().any(|(name, member)| {
            members(object, name)
                .next()
                .is_some_and(|child| specialist(child) || holds_specialist(child, member))
        })
    })
}

/// Whether `value` is a complete, valid new value for the item or map
/// value at `path`, judged on its own, before any draft is touched. The
/// sheet keeps Add disabled while this refuses.
pub fn ready(
    schema: &Schema,
    level: &Level,
    path: &str,
    value: Option<&Value>,
    slot: Slot,
) -> Result<Value, Refused> {
    let field = allowed_field(schema, level, path).ok_or(Refused::Unavailable)?;
    let value = value.ok_or(Refused::Incomplete)?;
    if slot == Slot::Item && value.as_str() == Some("") {
        return Err(Refused::Incomplete);
    }
    if specialist(field) || holds_specialist(field, value) {
        return Err(Refused::SeparateEditor);
    }
    if missing_required(field, value) {
        return Err(Refused::Incomplete);
    }
    if let Some(issue) = validate(field, value, path) {
        return Err(Refused::Invalid(issue));
    }
    if !writable(field, level, value) {
        return Err(Refused::Declined(None));
    }
    Ok(value.clone())
}

/// What the person typed into a sheet field, read as the field's kind.
/// A number may carry digit groups or a decimal comma, as in the page's
/// number boxes. Text fields keep their input verbatim.
pub fn typed_input(field: &Field, text: &str) -> Result<Value, String> {
    typed_value(field, text)
}

/// One key's draft as the checks that only read it see it: the reads it
/// rests on, and the draft itself where there is one. With no draft the
/// settings read as saved. The Add sheet asks these while it draws, and
/// the Add asks the same ones, so both give the same answer.
pub(super) struct Reading<'a> {
    pub(super) key: &'a DraftKey,
    pub(super) pair: &'a ShowPair,
    pub(super) schema: &'a Schema,
    pub(super) draft: Option<&'a Draft>,
}

impl Reading<'_> {
    /// Why an Add at `place` can't go ahead now, from the issues the draft
    /// already holds at the edit that would carry it: another invalid
    /// item of the same list, or another invalid field of the entry.
    pub(super) fn add_blocked(&self, place: Place<'_>) -> Option<Refused> {
        match place {
            Place::List(list) => self.blocked_at(list, true),
            Place::Map(map) => self.blocked_at(map, false),
            Place::Table(columns) => columns
                .iter()
                .find_map(|column| self.blocked_at(column, false)),
        }
    }

    fn preview(&self, path: &str) -> Option<Value> {
        match self.draft {
            Some(draft) => draft.preview(self.schema, self.pair, path),
            None => super::preview(self.schema, self.pair, path, std::iter::empty()),
        }
    }

    /// The edit that would carry a change inside `container`: a change the
    /// draft already holds around it, which staging folds into, else the
    /// outermost list for a list inside another list's item, else the
    /// container itself (a new key is its own edit, inside it).
    fn write_unit<'p>(&'p self, container: &'p str, list: bool) -> &'p str {
        self.draft
            .and_then(|draft| {
                draft
                    .changes
                    .iter()
                    .find(|change| covers(&change.path, container))
            })
            .map(|change| change.path.as_str())
            .or_else(|| {
                list.then(|| outermost_list(self.schema, container))
                    .flatten()
            })
            .unwrap_or(container)
    }

    fn blocked_at(&self, container: &str, list: bool) -> Option<Refused> {
        let owner = self.write_unit(container, list);
        let issue = self.draft?.issues.get(owner)?;
        // A rule of the container itself, or of an object around it, may
        // be what the new value fixes: only the trial at Add can tell.
        if covers(&issue.path, container) {
            return None;
        }
        Some(self.other_invalid(owner, container, &issue.path))
    }

    /// Which refusal another invalid value at `at`, under the same edit
    /// `owner`, gives.
    fn other_invalid(&self, owner: &str, container: &str, at: &str) -> Refused {
        let is_list = |path: &str| {
            known_field(self.schema, path).is_some_and(|field| field.kind == FieldKind::Array)
        };
        if is_list(owner) || (covers(container, at) && is_list(container)) {
            Refused::OtherListEntry
        } else {
            Refused::OtherEntryMember
        }
    }

    /// The new key's pointer, once its name is one the map takes. A name
    /// is kept exactly as typed; one made only of spaces counts as blank.
    pub(super) fn new_name(&self, map: &str, name: &str) -> Result<String, Refused> {
        let field = allowed_field(self.schema, &self.key.level, map).ok_or(Refused::Unavailable)?;
        let forms::Form::Map(form) = forms::form(field, forms::Position::Row) else {
            return Err(Refused::Unavailable);
        };
        if name.trim().is_empty() {
            return Err(Refused::Name(AddRefusal::Empty));
        }
        if named(field, name).is_some() {
            return Err(Refused::Name(AddRefusal::NamedMember));
        }
        let path = join(map, name);
        // A model a level above already has settings for can be given its own
        // here, as in every map keyed by models.
        let held = if form.model_keys {
            level_value(self.key, self.pair, self.draft, &path).is_some()
        } else {
            self.preview(&path).is_some()
        };
        if held {
            return Err(Refused::Name(AddRefusal::Duplicate));
        }
        if !form.accepts_key(name) {
            return Err(Refused::Name(AddRefusal::Pattern(map_name_rule(
                self.preview(map).as_ref(),
                self.pair,
                map,
                form,
            ))));
        }
        Ok(path)
    }

    /// Whether a new row may be called `name` in a table drawn with
    /// `columns`, before each column the row fills checks the name as its
    /// own key ([`Self::new_name`]): not blank, and no column has a key of
    /// that name already.
    pub(super) fn row_name(&self, columns: &[String], name: &str) -> Result<(), Refused> {
        if name.trim().is_empty() {
            return Err(Refused::Name(AddRefusal::Empty));
        }
        if columns
            .iter()
            .any(|column| self.preview(&join(column, name)).is_some())
        {
            return Err(Refused::Name(AddRefusal::Duplicate));
        }
        Ok(())
    }
}

impl DraftForms<'_> {
    /// The draft as the checks that only read it see it.
    fn reading(&self) -> Reading<'_> {
        Reading {
            key: self.key,
            pair: self.pair,
            schema: self.schema,
            draft: Some(&*self.draft),
        }
    }

    /// Why an Add at `place` can't go ahead now ([`Reading::add_blocked`]).
    /// Only reads the draft; a window drawing the sheet asks the same
    /// through `SettingsState::add_blocked`, which needs no draft.
    pub fn add_blocked(&self, place: Place<'_>) -> Option<Refused> {
        self.reading().add_blocked(place)
    }

    /// Stage `add` whole, or refuse it and leave the draft exactly as it
    /// was. Returns the new item's, key's or row's pointer, to reveal.
    pub fn complete_add(&mut self, add: Add<'_>) -> Result<String, Refused> {
        match add {
            Add::Item { list, value } => self.add_item(list, value),
            Add::Key { map, name, value } => self.add_entry(map, name, value),
            Add::Row {
                columns,
                name,
                values,
            } => self.add_row(columns, name, &values),
        }
    }

    fn add_item(&mut self, list: &str, value: Option<Value>) -> Result<String, Refused> {
        match opener(self.schema, self.key, list) {
            Opener::List(_) => {}
            Opener::SeparateEditor => return Err(Refused::SeparateEditor),
            _ => return Err(Refused::Unavailable),
        }
        if let Some(why) = self.add_blocked(Place::List(list)) {
            return Err(why);
        }
        let mut items = match self.preview(list) {
            Some(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        let path = join(list, &items.len().to_string());
        let value = ready(
            self.schema,
            &self.key.level,
            &path,
            value.as_ref(),
            Slot::Item,
        )?;
        if let Some(why) = self.list_refusal(list) {
            return Err(Refused::Declined(Some(why)));
        }
        items.push(value.clone());
        let after = [(list.to_owned(), Value::Array(items))];
        self.trial(std::slice::from_ref(&path), &after, |forms| {
            if forms.list_edit(list, ListEdit::Append(value)) {
                Ok(())
            } else {
                Err(Refused::Declined(None))
            }
        })?;
        Ok(path)
    }

    fn add_entry(
        &mut self,
        map: &str,
        name: &str,
        value: Option<Value>,
    ) -> Result<String, Refused> {
        match opener(self.schema, self.key, map) {
            Opener::Keyed(_) | Opener::Entry(_) => {}
            Opener::SeparateEditor => return Err(Refused::SeparateEditor),
            _ => return Err(Refused::Unavailable),
        }
        if let Some(why) = self.add_blocked(Place::Map(map)) {
            return Err(why);
        }
        let path = self.new_name(map, name)?;
        let value = ready(
            self.schema,
            &self.key.level,
            &path,
            value.as_ref(),
            Slot::Value,
        )?;
        let after = [(map.to_owned(), self.with_key(map, name, value.clone()))];
        self.trial(std::slice::from_ref(&path), &after, |forms| {
            forms.stage_new_key(&path, value)
        })?;
        Ok(path)
    }

    fn add_row(
        &mut self,
        columns: &[String],
        name: &str,
        values: &BTreeMap<String, Option<Value>>,
    ) -> Result<String, Refused> {
        let taking = row_columns(self.schema, self.key, columns)?;
        if taking.len() != values.len() || taking.iter().any(|column| !values.contains_key(*column))
        {
            return Err(Refused::Unavailable);
        }
        if let Some(why) = self.add_blocked(Place::Table(columns)) {
            return Err(why);
        }
        self.reading().row_name(columns, name)?;
        let mut staged = Vec::new();
        let mut paths = Vec::new();
        let mut after = Vec::new();
        for column in taking {
            let path = self.new_name(column, name)?;
            let value = ready(
                self.schema,
                &self.key.level,
                &path,
                values[column].as_ref(),
                Slot::Value,
            )?;
            after.push((
                column.to_owned(),
                self.with_key(column, name, value.clone()),
            ));
            staged.push((path.clone(), value));
            paths.push(path);
        }
        self.trial(&paths, &after, |forms| {
            staged
                .into_iter()
                .try_for_each(|(path, value)| forms.stage_new_key(&path, value))
        })?;
        Ok(paths.swap_remove(0))
    }

    /// The new key's pointer ([`Reading::new_name`]).
    pub(super) fn new_name(&self, map: &str, name: &str) -> Result<String, Refused> {
        self.reading().new_name(map, name)
    }

    /// The map at `map` as it would read with the new key added.
    fn with_key(&self, map: &str, name: &str, value: Value) -> Value {
        let mut entries = match self.preview(map) {
            Some(Value::Object(entries)) => entries,
            _ => Map::new(),
        };
        entries.insert(name.to_owned(), value);
        Value::Object(entries)
    }

    fn stage_new_key(&mut self, path: &str, value: Value) -> Result<(), Refused> {
        let action = EditAction::Set(value);
        if !permitted(self.schema, self.key, self.pair, path, &action) {
            return Err(Refused::Declined(None));
        }
        self.draft
            .stage(self.pair, self.key, path, action, Some(CopyKind::NewKey));
        Ok(())
    }

    /// Stage on a copy of the draft, made once here, and keep the copy
    /// only when every new value at `paths` passes [`judge`], its
    /// container reading as `after` says.
    fn trial(
        &mut self,
        paths: &[String],
        after: &[(String, Value)],
        stage: impl FnOnce(&mut DraftForms<'_>) -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        let mut copy = self.draft.clone();
        let mut trial = DraftForms {
            key: self.key,
            pair: self.pair,
            schema: self.schema,
            draft: &mut copy,
        };
        stage(&mut trial)?;
        trial.check();
        for (path, (container, expected)) in paths.iter().zip(after) {
            judge(self, &trial, path, container, expected)?;
        }
        *self.draft = copy;
        Ok(())
    }
}

/// Whether the new value at `path` went in whole on the trial `after` of
/// the draft `before`: the edit carrying it is held, its container reads
/// exactly as `expected` (the value in place, everything else as it was),
/// no issue lies at or inside it, and no object around it gained one. A
/// staging call's success, or any change at the pointer, is no proof.
fn judge(
    before: &DraftForms<'_>,
    after: &DraftForms<'_>,
    path: &str,
    container: &str,
    expected: &Value,
) -> Result<(), Refused> {
    let draft = &*after.draft;
    let owner = draft
        .changes
        .iter()
        .find(|change| covers(&change.path, path))
        .ok_or(Refused::Declined(None))?;
    let owner = owner.path.as_str();
    if !draft.held.iter().any(|edit| edit.path == owner) {
        return Err(match draft.issues.get(owner) {
            Some(issue) if covers(path, &issue.path) => Refused::Invalid(issue.clone()),
            Some(issue) if covers(&issue.path, container) => {
                if before.draft.issues.get(owner) == Some(issue) {
                    before
                        .reading()
                        .other_invalid(owner, container, &issue.path)
                } else if known_field(after.schema, &issue.path)
                    .is_some_and(|field| field.kind == FieldKind::Object)
                {
                    Refused::MissingInSection {
                        title: missing_title(after, &issue.path, &issue.reason),
                    }
                } else {
                    Refused::Invalid(issue.clone())
                }
            }
            Some(issue) => after.reading().other_invalid(owner, container, &issue.path),
            None => match draft.pending.iter().find(|at| covers(owner, at)) {
                Some(at) => after.reading().other_invalid(owner, container, at),
                None => Refused::Declined(None),
            },
        });
    }
    if after.preview(container).as_ref() != Some(expected) {
        return Err(Refused::Declined(None));
    }
    if let Some(issue) = draft
        .issues
        .iter()
        .find(|(at, issue)| covers(path, at) || covers(path, &issue.path))
        .map(|(_, issue)| issue)
    {
        return Err(Refused::Invalid(issue.clone()));
    }
    for (at, issue) in &draft.issues {
        if covers(at, path) && !before.draft.issues.contains_key(at) {
            return Err(Refused::MissingInSection {
                title: missing_title(after, at, &issue.reason),
            });
        }
    }
    Ok(())
}

/// The title of the required field whose absence `reason` reports for
/// the object at `at`, where the reason is that and the field has one.
fn missing_title(forms: &DraftForms<'_>, at: &str, reason: &str) -> Option<String> {
    let field = allowed_field(forms.schema, &forms.key.level, at)?;
    // Read the object from the edit that carries it, held or not.
    let value = forms
        .draft
        .changes
        .iter()
        .find(|change| covers(&change.path, at))
        .and_then(|change| match &change.action {
            EditAction::Set(value) => value.pointer(&at[change.path.len()..]).cloned(),
            EditAction::Remove => None,
        })
        .or_else(|| forms.preview(at))?;
    let (message, title) = super::super::validation::missing_member(field, &value)?;
    title.filter(|_| message == reason).map(str::to_owned)
}
