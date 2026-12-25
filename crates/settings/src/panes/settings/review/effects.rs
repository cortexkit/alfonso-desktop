//! What a draft's edits would change in the settings as they were read: the
//! rows a plan for those edits should show, and nothing else. A row is a
//! path whose effective value or source differs, at the union of both
//! sides' leaf paths: an object's members down to their leaves, with an
//! empty object, a list, an opaque JSON value and a lone vault reference
//! each one leaf at its own path.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use serde_json::{Map, Value};

use crate::panes::spending::named_maps::Category;
use crate::wire::settings::{Edit, EditAction, Field, FieldKind, Level, Schema, Show, ShowPair};

use super::super::editing::{covers, join, known_field};
use super::super::validation::{members, named};

/// What a predicted row is evidence of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// A leaf the person's edit itself changes: a value it sets, a member
    /// its value leaves out or takes back from the level above, a reset or
    /// a removal, or the same value from another source.
    Edited,
    /// A default the schema gives a member that a map entry the edit sets
    /// or creates didn't have before.
    Default,
    /// An object's own row: an object enclosing an edit, or the edited
    /// object itself, becoming or ceasing to be empty. Only its values say
    /// anything; Subconscious names such a row's sources by its own rule.
    Container,
}

/// One row a plan for the edits should show, as the read predicts it. An
/// absent side is None.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub old: Option<Value>,
    pub new: Option<Value>,
    pub old_source: Option<String>,
    pub new_source: Option<String>,
    /// Edited and default rows compare their sources too; an object's own
    /// row compares its values alone.
    pub part: Part,
}

/// Every row the edits predict in the shown read's view.
#[derive(Debug, PartialEq)]
pub(super) struct Effects {
    pub rows: BTreeMap<String, Row>,
    /// Where each edit's rows begin, in the edits' order: its path, or the
    /// highest map entry or group it creates on the way there.
    regions: Vec<String>,
}

impl Effects {
    /// Whether `path` is an object enclosing an edit, whose row only a
    /// change to its emptiness can give.
    pub(super) fn encloses_edit(&self, path: &str) -> bool {
        self.regions
            .iter()
            .any(|region| region != path && covers(path, region))
    }

    /// Whether `now` still holds every fact these rows were predicted from
    /// in `was`: the values and sources at and under each edit, the shape
    /// and source of every object enclosing it (a map entry enclosing it
    /// whole, as its defaults depend on its members), and what the level
    /// above holds at the edited path. Only those parts of the two reads
    /// are compared, and nothing is copied, so a read of the same settings
    /// again costs little.
    pub(super) fn same_facts(
        &self,
        schema: &Schema,
        edits: &[Edit],
        was: &ShowPair,
        now: &ShowPair,
    ) -> bool {
        edits.iter().zip(&self.regions).all(|(edit, region)| {
            same_under(&was.shown, &now.shown, region)
                && same_under(&was.above, &now.above, &edit.path)
                && region.match_indices('/').skip(1).all(|(cut, _)| {
                    let ancestor = &region[..cut];
                    let (old, new) = (was.shown.value_at(ancestor), now.shown.value_at(ancestor));
                    let same = if entry_template(schema, ancestor).is_some() {
                        old == new
                    } else {
                        shape(schema, ancestor, old) == shape(schema, ancestor, new)
                    };
                    same && was.shown.source_of(ancestor) == now.shown.source_of(ancestor)
                })
        })
    }
}

/// The value at `path` and every source at or under it agree.
fn same_under(was: &Show, now: &Show, path: &str) -> bool {
    was.value_at(path) == now.value_at(path)
        && sources_under(was, path).eq(sources_under(now, path))
}

fn sources_under<'a>(
    show: &'a Show,
    path: &'a str,
) -> impl Iterator<Item = (&'a String, &'a String)> + Clone {
    show.sources
        .range::<str, _>((Bound::Included(path), Bound::Unbounded))
        .take_while(move |(key, _)| key.starts_with(path))
        .filter(move |(key, _)| covers(path, key))
}

/// A checked nonempty named list has one source across all of its leaves.
pub(super) fn first_leaf_source<'a>(show: &'a Show, path: &'a str) -> Option<&'a str> {
    sources_under(show, path)
        .next()
        .map(|(_, source)| source.as_str())
}

pub(super) fn in_marked_map(schema: &Schema, path: &str) -> bool {
    Category::ALL
        .into_iter()
        .any(|category| covers(category.path(), path) && category.marked(schema))
}

/// What decides an enclosing object's row: whether it is there, how many
/// members it has, or, where it is a leaf of its own, its value.
#[derive(PartialEq)]
enum Shape<'a> {
    Absent,
    Members(usize),
    Leaf(&'a Value),
}

fn shape<'a>(schema: &Schema, path: &str, value: Option<&'a Value>) -> Shape<'a> {
    match value {
        None => Shape::Absent,
        Some(object @ Value::Object(members)) if !whole(schema, path, object) => {
            Shape::Members(members.len())
        }
        Some(value) => Shape::Leaf(value),
    }
}

/// The rows `edits` predict for the view `pair.shown` is of, the level's
/// own document being the closest one there. None when an edit's path
/// can't be placed in the read (it runs through a list).
pub(super) fn of(
    schema: &Schema,
    level: &Level,
    edits: &[Edit],
    pair: &ShowPair,
) -> Option<Effects> {
    let layer = level.layer();
    let before = &pair.shown.effective;
    let mut after = before.clone();
    // The source each edited leaf ends with. Any other leaf keeps the
    // shown read's.
    let mut given: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut replaced = BTreeSet::new();
    for edit in edits {
        let path = edit.path.as_str();
        let marked = Category::at(path).is_some_and(|category| category.marked(schema));
        if marked {
            replaced.insert(path);
        }
        given.retain(|leaf, _| !covers(path, leaf));
        let above = pair.above.value_at(path);
        match &edit.action {
            EditAction::Set(value) => {
                // A local shared-list override replaces the entire list.
                // Ordinary objects still inherit members they leave out.
                let merged = if marked {
                    value.clone()
                } else {
                    layered(schema, path, above, value)
                };
                for leaf in leaves(schema, path, &merged) {
                    let source = if value.pointer(&leaf[path.len()..]).is_some() {
                        Some(layer.to_owned())
                    } else {
                        pair.above.source_of(&leaf).map(str::to_owned)
                    };
                    given.insert(leaf, source);
                }
                put(&mut after, path, merged)?;
            }
            EditAction::Remove => match above {
                Some(value) => {
                    for leaf in leaves(schema, path, value) {
                        let source = pair.above.source_of(&leaf).map(str::to_owned);
                        given.insert(leaf, source);
                    }
                    put(&mut after, path, value.clone())?;
                }
                None => take(&mut after, path),
            },
        }
    }
    let regions: Vec<String> = edits
        .iter()
        .map(|edit| created_from(before, &after, &edit.path))
        .collect();
    // Every map entry the edits set, create or change inside takes its
    // schema's defaults for whatever members it lacks afterwards, whether
    // the entry is new or replaced whole.
    let mut entries = BTreeSet::new();
    for (edit, region) in edits.iter().zip(&regions) {
        for (cut, _) in edit.path.match_indices('/').skip(1) {
            let at = &edit.path[..cut];
            if after.pointer(at).is_some_and(Value::is_object)
                && entry_template(schema, at).is_some()
            {
                entries.insert(at.to_owned());
            }
        }
        if let Some(value) = after.pointer(region) {
            entries_under(schema, region, value, &mut entries);
        }
    }
    let mut defaults = BTreeSet::new();
    // Sorted, so an entry is filled before the entries inside it.
    for path in &entries {
        // A named list contributes exactly its staged members or the ones
        // the upper read proved on restore, never synthesized periods.
        if replaced.iter().any(|map| covers(map, path)) {
            continue;
        }
        let Some(template) = entry_template(schema, path) else {
            continue;
        };
        if let Some(entry) = after.pointer_mut(path) {
            let mut filled = Filled {
                given: &mut given,
                defaults: &mut defaults,
            };
            fill_defaults(schema, template, path, entry, &mut filled);
        }
    }
    let mut paths = BTreeSet::new();
    for region in &regions {
        for side in [before.pointer(region), after.pointer(region)]
            .into_iter()
            .flatten()
        {
            paths.extend(leaves(schema, region, side));
        }
        for (cut, _) in region.match_indices('/').skip(1) {
            let ancestor = &region[..cut];
            if leaf_at(schema, ancestor, before.pointer(ancestor))
                || leaf_at(schema, ancestor, after.pointer(ancestor))
            {
                paths.insert(ancestor.to_owned());
            }
        }
    }
    let mut rows = BTreeMap::new();
    for path in paths {
        let old = before.pointer(&path).cloned();
        let new = after.pointer(&path).cloned();
        let holds_members = |side: &Option<Value>| {
            side.as_ref().is_some_and(|value| {
                value.as_object().is_some_and(|members| !members.is_empty())
                    && !whole(schema, &path, value)
            })
        };
        let part = if !regions.iter().any(|region| covers(region, &path))
            || holds_members(&old)
            || holds_members(&new)
        {
            Part::Container
        } else if defaults.contains(&path) && old.is_none() {
            Part::Default
        } else {
            Part::Edited
        };
        let old_source = pair.shown.source_of(&path).map(str::to_owned);
        let empty_named_leaf = in_marked_map(schema, &path)
            && new
                .as_ref()
                .and_then(Value::as_object)
                .is_some_and(Map::is_empty);
        let new_source = if part == Part::Container && !empty_named_leaf {
            old_source.clone()
        } else {
            given.get(&path).cloned().flatten()
        };
        if old != new || (part != Part::Container && old_source != new_source) {
            rows.insert(
                path,
                Row {
                    old,
                    new,
                    old_source,
                    new_source,
                    part,
                },
            );
        }
    }
    Some(Effects { rows, regions })
}

/// A value a level holds over the levels above it: objects combine member
/// by member, anything else (and an opaque value or a lone vault
/// reference) replaces what is above whole.
fn layered(schema: &Schema, path: &str, above: Option<&Value>, value: &Value) -> Value {
    match (above, value) {
        (Some(below @ Value::Object(under)), Value::Object(over))
            if !whole(schema, path, below) && !whole(schema, path, value) =>
        {
            let mut merged = under.clone();
            for (name, member) in over {
                let next = layered(schema, &join(path, name), under.get(name), member);
                merged.insert(name.clone(), next);
            }
            Value::Object(merged)
        }
        _ => value.clone(),
    }
}

/// A value the settings tree takes as one leaf even when it is an object.
fn whole(schema: &Schema, path: &str, value: &Value) -> bool {
    if in_marked_map(schema, path) {
        return false;
    }
    value
        .as_object()
        .is_some_and(|object| object.len() == 1 && object.contains_key("vault_ref"))
        || known_field(schema, path).is_some_and(|field| field.kind == FieldKind::Json)
}

fn leaf_at(schema: &Schema, path: &str, value: Option<&Value>) -> bool {
    value.is_some_and(|value| match value {
        Value::Object(object) => object.is_empty() || whole(schema, path, value),
        _ => true,
    })
}

/// The leaf paths of `value` at `path`.
fn leaves(schema: &Schema, path: &str, value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_leaves(schema, path, value, &mut out);
    out
}

fn collect_leaves(schema: &Schema, path: &str, value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(object) if !object.is_empty() && !whole(schema, path, value) => {
            for (name, member) in object {
                collect_leaves(schema, &join(path, name), member, out);
            }
        }
        _ => out.push(path.to_owned()),
    }
}

fn unescape(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

/// Place `value` at `path`, making the groups on the way. A path through a
/// list has no place here: edits change a whole list, never an item.
fn put(document: &mut Value, path: &str, value: Value) -> Option<()> {
    let tokens: Vec<String> = path.split('/').skip(1).map(unescape).collect();
    let (last, parents) = tokens.split_last()?;
    let mut node = document;
    for token in parents {
        node = object_at(node)?
            .entry(token.clone())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    object_at(node)?.insert(last.clone(), value);
    Some(())
}

fn object_at(node: &mut Value) -> Option<&mut Map<String, Value>> {
    if node.is_array() {
        return None;
    }
    if !node.is_object() {
        *node = Value::Object(Map::new());
    }
    node.as_object_mut()
}

fn take(document: &mut Value, path: &str) {
    let Some(cut) = path.rfind('/') else {
        return;
    };
    if let Some(Value::Object(parent)) = document.pointer_mut(&path[..cut]) {
        parent.shift_remove(&unescape(&path[cut + 1..]));
    }
}

/// The highest point on `path` the edits create, or the path itself.
fn created_from(before: &Value, after: &Value, path: &str) -> String {
    path.match_indices('/')
        .skip(1)
        .map(|(cut, _)| &path[..cut])
        .chain([path])
        .find(|at| before.pointer(at).is_none() && after.pointer(at).is_some())
        .unwrap_or(path)
        .to_owned()
}

/// The schema every entry of the map holding `path` shares, when `path` is
/// one of that map's entries rather than a named member.
fn entry_template<'a>(schema: &'a Schema, path: &str) -> Option<&'a Field> {
    let cut = path.rfind('/').filter(|cut| *cut > 0)?;
    let map = known_field(schema, &path[..cut])?;
    let name = unescape(&path[cut + 1..]);
    if map.kind != FieldKind::Object || named(map, &name).is_some() {
        return None;
    }
    members(map, &name).next()
}

/// The paths of the map entries that are objects inside `value`, `value`
/// itself included.
fn entries_under(schema: &Schema, path: &str, value: &Value, out: &mut BTreeSet<String>) {
    let Value::Object(object) = value else {
        return;
    };
    if entry_template(schema, path).is_some() {
        out.insert(path.to_owned());
    }
    if whole(schema, path, value) {
        return;
    }
    for (name, member) in object {
        entries_under(schema, &join(path, name), member, out);
    }
}

/// Where filling a new entry's defaults records what it filled: each
/// leaf's source, and which leaves are defaults rather than the edit's own.
struct Filled<'a> {
    given: &'a mut BTreeMap<String, Option<String>>,
    defaults: &'a mut BTreeSet<String>,
}

/// Give a new map entry the defaults its schema declares for the members
/// it leaves out, with the default as their source.
fn fill_defaults(
    schema: &Schema,
    field: &Field,
    path: &str,
    value: &mut Value,
    filled: &mut Filled<'_>,
) {
    let Value::Object(object) = value else {
        return;
    };
    for child in &field.children {
        let Some(name) = child
            .pointer
            .strip_prefix(&field.pointer)
            .and_then(|token| token.strip_prefix('/'))
            .filter(|token| !token.contains('/'))
            .map(unescape)
        else {
            continue;
        };
        let at = join(path, &name);
        if let Some(member) = object.get_mut(&name) {
            fill_defaults(schema, child, &at, member, filled);
            continue;
        }
        let member = match &child.default {
            Some(default) => default.clone(),
            None if child.kind == FieldKind::Object => {
                let mut group = Value::Object(Map::new());
                fill_defaults(schema, child, &at, &mut group, filled);
                if group.as_object().is_some_and(Map::is_empty) {
                    continue;
                }
                group
            }
            None => continue,
        };
        for leaf in leaves(schema, &at, &member) {
            filled.given.insert(leaf.clone(), Some("default".into()));
            filled.defaults.insert(leaf);
        }
        object.insert(name, member);
    }
}
