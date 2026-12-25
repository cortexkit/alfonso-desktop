//! Settings that depend on something else, from a module's marks in its
//! settings schema and what the daemon resolves of them:
//!
//! - `x-ck-requires` names the capabilities a group, a setting or one value
//!   of a titled choice needs. The daemon checks them against the modules
//!   installed and reports each need nothing meets, in the `dependencies`
//!   of its `config.schema` and `config.show` replies.
//! - `x-ck-platforms` names the systems a setting applies on; the daemon
//!   reports `not_on_this_system` for it on any other.
//! - `x-ck-shown-when` shows a setting only while another setting of the
//!   same module has one value. A module marks only a setting it ignores
//!   while the condition doesn't hold, so hiding it hides nothing in force.
//! - `x-ck-hidden` keeps a setting off every page and out of search.
//!
//! A setting that needs what this computer lacks is greyed and can't be
//! changed, but keeps its value, so it works once the need is met.

use std::collections::BTreeSet;

use serde_json::Value;

use super::forms::{self, Form, Position, Scalar};
use super::{editing, label_of, words};
use crate::wire::settings::{ChangedField, Dependency, Field, Provider, Schema};

/// Whether the module marks a setting never to be shown.
pub fn hidden(field: &Field) -> bool {
    field
        .annotations
        .get("x-ck-hidden")
        .and_then(Value::as_bool)
        == Some(true)
}

/// A setting's `x-ck-shown-when` mark: it shows only while the setting at
/// `setting`, a pointer in the same module, has the value `equals`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownWhen<'a> {
    pub setting: &'a str,
    pub equals: &'a Value,
}

impl ShownWhen<'_> {
    /// Whether the condition holds for the setting's value. A setting with
    /// no value holds no condition.
    pub fn holds(&self, value: Option<&Value>) -> bool {
        value.is_some_and(|value| same(value, self.equals))
    }
}

/// Two scalars are the same value; numbers are compared as numbers, so `1`
/// and `1.0` are one value as JSON Schema's `const` takes them.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

/// A setting's shown-when mark, if it has one this app can read: one
/// setting's pointer and one scalar value. A mark in another shape is left
/// unread, so the setting shows rather than hiding for a reason nobody can
/// see.
pub fn shown_when(field: &Field) -> Option<ShownWhen<'_>> {
    let mark = field.annotations.get("x-ck-shown-when")?;
    let setting = mark.get("setting")?.as_str()?;
    let equals = mark.get("equals")?;
    (setting.starts_with('/') && !equals.is_object() && !equals.is_array())
        .then_some(ShownWhen { setting, equals })
}

/// Whether a setting shows now. `value_of` gives a setting's value at the
/// level shown, with the person's unapproved changes and the module's
/// defaults in it, so a condition shows its setting as soon as the person
/// edits it to hold, before approving.
pub fn shows(field: &Field, value_of: &dyn Fn(&str) -> Option<Value>) -> bool {
    !hidden(field)
        && shown_when(field).is_none_or(|mark| mark.holds(value_of(mark.setting).as_ref()))
}

/// The pointers of a module's settings and groups that don't show now, by
/// [`shows`]. A group's members aren't listed when the group itself is.
pub fn hidden_now(schema: &Schema, value_of: &dyn Fn(&str) -> Option<Value>) -> BTreeSet<String> {
    fn walk(
        fields: &[Field],
        value_of: &dyn Fn(&str) -> Option<Value>,
        found: &mut BTreeSet<String>,
    ) {
        for field in fields {
            if shows(field, value_of) {
                walk(&field.children, value_of, found);
            } else {
                found.insert(field.pointer.clone());
            }
        }
    }
    let mut found = BTreeSet::new();
    walk(&schema.fields, value_of, &mut found);
    found
}

/// Whether `path` is `parent` or lies inside it.
fn under(parent: &str, path: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

/// What a module's settings need that this computer lacks, as the daemon
/// last said, with the words a page shows for each.
#[derive(Clone, Copy)]
pub struct Needs<'a> {
    schema: &'a Schema,
    dependencies: &'a [Dependency],
}

impl<'a> Needs<'a> {
    /// `dependencies` is what the daemon reported with the settings the
    /// page shows.
    pub fn new(schema: &'a Schema, dependencies: &'a [Dependency]) -> Self {
        Self {
            schema,
            dependencies,
        }
    }

    /// The needs of whole settings and groups that say what is missing; a
    /// row naming neither a capability nor the system says nothing.
    fn whole(&self) -> impl Iterator<Item = &'a Dependency> {
        self.dependencies
            .iter()
            .filter(|need| need.value.is_none() && says_something(need))
    }

    /// Whether the setting at `path`, or a group around it, needs what this
    /// computer lacks: its row is greyed and can't be changed.
    pub fn greyed(&self, path: &str) -> bool {
        self.whole().any(|need| under(&need.path, path))
    }

    /// The lines under the setting or group at `path` for what it needs
    /// itself; a setting inside a group that needs something says nothing
    /// of its own, as the line is under the group's heading.
    pub fn lines(&self, path: &str) -> Vec<String> {
        self.whole()
            .filter(|need| need.path == path)
            .flat_map(|need| self.words(need))
            .collect()
    }

    /// Why the setting at `path` is greyed, for a screen reader on its row:
    /// its own lines and those of the groups around it.
    pub fn reasons(&self, path: &str) -> Vec<String> {
        self.whole()
            .filter(|need| under(&need.path, path))
            .flat_map(|need| self.words(need))
            .collect()
    }

    /// The values of the choice at `path` that can't be picked, each with
    /// the line that says why.
    pub fn values(&self, path: &str) -> Vec<(&'a Value, String)> {
        self.dependencies
            .iter()
            .filter(|need| need.path == path && says_something(need))
            .filter_map(|need| Some((need.value.as_ref()?, self.words(need).join(" "))))
            .collect()
    }

    fn words(&self, need: &Dependency) -> Vec<String> {
        let mut lines = Vec::new();
        if !need.unmet_requires.is_empty() {
            lines.push(missing_module(&need.provided_by));
        }
        if need.not_on_this_system {
            lines.push(words::applies_only_on(&self.systems(need)));
        }
        lines
    }

    /// The systems the schema says a setting, or one value of it, applies
    /// on: the value's own list where its choice branch gives one, else the
    /// setting's.
    fn systems(&self, need: &Dependency) -> Vec<&'a str> {
        let own = need
            .value
            .as_ref()
            .and_then(|value| branch(&self.schema.raw, &need.path, value))
            .and_then(|branch| branch.get("x-ck-platforms"));
        let declared = own.or_else(|| {
            editing::known_field(self.schema, &need.path)?
                .annotations
                .get("x-ck-platforms")
        });
        declared
            .and_then(Value::as_array)
            .map(|systems| systems.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    }
}

fn says_something(need: &Dependency) -> bool {
    !need.unmet_requires.is_empty() || need.not_on_this_system
}

/// The line for a capability nothing installed provides: the module to
/// install when the daemon names exactly one, by its name.
fn missing_module(providers: &[Provider]) -> String {
    let modules: BTreeSet<&str> = providers
        .iter()
        .map(|provider| provider.module_id.as_str())
        .collect();
    let name = providers
        .iter()
        .find_map(|provider| provider.name.as_deref())
        .filter(|name| !name.trim().is_empty());
    match (modules.len(), name) {
        (1, Some(name)) => words::install_to_use(name),
        _ => words::NEEDS_A_MODULE.into(),
    }
}

/// The `oneOf` (or `anyOf`) branch of the choice at `path` whose constant is
/// `value`, read from the schema as the module declared it.
fn branch<'s>(raw: &'s Value, path: &str, value: &Value) -> Option<&'s Value> {
    let mut at = raw;
    for token in path.split('/').skip(1) {
        let name = token.replace("~1", "/").replace("~0", "~");
        at = at.get("properties")?.get(&name)?;
    }
    at.get("oneOf")
        .or_else(|| at.get("anyOf"))?
        .as_array()?
        .iter()
        .find(|branch| branch.get("const") == Some(value))
}

/// What one change in a plan shows or hides by the module's shown-when
/// marks, one line per setting, in the schema's order: "Turning Remote
/// builds off also hides Default runner." `change` holds the setting's
/// effective values before and after.
pub fn review_lines(schema: &Schema, change: &ChangedField) -> Vec<String> {
    let mut lines = Vec::new();
    collect_review(schema, &schema.fields, change, &mut lines);
    lines
}

fn collect_review(
    schema: &Schema,
    fields: &[Field],
    change: &ChangedField,
    lines: &mut Vec<String>,
) {
    for field in fields {
        // A setting never shown is never named.
        if hidden(field) {
            continue;
        }
        if let Some(line) = shown_when(field).and_then(|mark| flip(schema, field, mark, change)) {
            lines.push(line);
        }
        collect_review(schema, &field.children, change, lines);
    }
}

/// The line for `field`, whose mark is `mark`, when `change` turns its
/// condition: None when the change leaves the condition as it was.
fn flip(
    schema: &Schema,
    field: &Field,
    mark: ShownWhen<'_>,
    change: &ChangedField,
) -> Option<String> {
    // The change may set the condition's setting itself or a group that
    // holds it.
    if !under(&change.path, mark.setting) {
        return None;
    }
    let inner = &mark.setting[change.path.len()..];
    fn at<'v>(value: &'v Option<Value>, inner: &str) -> Option<&'v Value> {
        value.as_ref()?.pointer(inner)
    }
    let (before, after) = (
        mark.holds(at(&change.old, inner)),
        mark.holds(at(&change.new, inner)),
    );
    if before == after {
        return None;
    }
    let condition = editing::known_field(schema, mark.setting)?;
    let target = label_of(field);
    let switched = (form_of(condition) == Form::Scalar(Scalar::Switch))
        .then(|| at(&change.new, inner).and_then(Value::as_bool))
        .flatten();
    Some(words::shows_or_hides(
        &label_of(condition),
        switched,
        after,
        &target,
    ))
}

fn form_of(field: &Field) -> Form<'_> {
    forms::form(field, Position::Row)
}

#[cfg(test)]
mod tests;
