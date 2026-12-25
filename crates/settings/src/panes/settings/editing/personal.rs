use crate::wire::settings::{DraftKey, DraftPart, Field, FieldKind, Level, Schema};

/// The project file and personal user settings share a page, not a document.
pub fn sibling(key: &DraftKey) -> Option<DraftKey> {
    match (&key.part, &key.level) {
        (DraftPart::Module, Level::Project(id)) => {
            Some(DraftKey::personal_project(&key.module_id, id))
        }
        (DraftPart::PersonalProject(id), Level::User) => {
            Some(DraftKey::new(&key.module_id, Level::Project(id.clone())))
        }
        _ => None,
    }
}

use super::super::forms::{self, Form, Map, Position};
use super::super::validation::members;
use super::{allowed_field, known_field, outermost_list, split};

const PROJECT_PATTERN: &str = "^pj-[0-9a-f]{16}$";

pub fn marked(field: &Field) -> bool {
    field
        .annotations
        .get("x-ck-key-kind")
        .and_then(|v| v.as_str())
        == Some("project_ref")
}

fn in_tree(field: &Field) -> bool {
    marked(field)
        || field
            .children
            .iter()
            .chain(field.items.as_deref())
            .chain(field.additional_properties.as_deref())
            .chain(field.pattern_properties.values())
            .any(in_tree)
}

/// Replacing an ancestor would replace the marked map too, even if the new
/// value left the map out. The mark reserves the path whether eligible or not.
pub fn overlaps_marked(schema: &Schema, path: &str) -> bool {
    touches_marked(schema, path, true)
}

/// A marked map and its contents have no ordinary rows. Settings alongside
/// them, including siblings in the same object, still have their own rows.
pub(in crate::panes::settings) fn under_marked(schema: &Schema, path: &str) -> bool {
    touches_marked(schema, path, false)
}

/// The pointer of the marked map that holds `path` or is `path`: the
/// shortest part of `path` the schema declares as a map keyed by project
/// ids. None when no marked map holds it.
pub(in crate::panes::settings) fn marked_at<'p>(schema: &Schema, path: &'p str) -> Option<&'p str> {
    path.match_indices('/')
        .skip(1)
        .map(|(at, _)| &path[..at])
        .chain(std::iter::once(path))
        .find(|prefix| known_field(schema, prefix).is_some_and(marked))
}

/// Whether `path` is a marked map or one project's entry in it. Neither is
/// ever named to the person: the map has no row of its own, and an entry's
/// key is a project id.
pub(in crate::panes::settings) fn map_or_entry(schema: &Schema, path: &str) -> bool {
    marked_at(schema, path).is_some_and(|map| {
        let rest = &path[map.len()..];
        rest.is_empty() || rest.strip_prefix('/').is_some_and(|key| !key.contains('/'))
    })
}

fn touches_marked(schema: &Schema, path: &str, include_ancestors: bool) -> bool {
    fn touches(field: &Field, tail: &str, include_ancestors: bool) -> bool {
        if marked(field) {
            return true;
        }
        let Some((_, name, rest)) = split(tail) else {
            return include_ancestors && in_tree(field);
        };
        if field.kind == FieldKind::Array {
            return name.parse::<usize>().is_ok()
                && field
                    .items
                    .as_deref()
                    .is_some_and(|item| touches(item, rest, include_ancestors));
        }
        members(field, &name).any(|member| touches(member, rest, include_ancestors))
    }

    let Some((token, _, tail)) = split(path) else {
        return include_ancestors && path.is_empty() && schema.fields.iter().any(in_tree);
    };
    schema
        .fields
        .iter()
        .any(|field| field.pointer == token && touches(field, tail, include_ancestors))
}

fn user_live(field: &Field) -> bool {
    field.annotations.contains_key("x-ck-layers")
        && field.layers == ["user"]
        && field.apply.as_deref() == Some("live")
}

fn map(field: &Field) -> Option<Map<'_>> {
    if !marked(field) || !user_live(field) {
        return None;
    }
    let Form::Map(map) = forms::form(field, Position::Row) else {
        return None;
    };
    (map.key_pattern == Some(PROJECT_PATTERN)
        && map.value.kind == FieldKind::Object
        && user_live(map.value)
        && map.value.required_properties.is_empty()
        && !map.value.children.iter().any(|child| child.required))
    .then_some(map)
}

/// The schema every project's entry follows in a marked map that
/// qualifies; None for any other setting.
pub fn entry(field: &Field) -> Option<&Field> {
    map(field).map(|map| map.value)
}

/// Resolve an exact child target, never a map, project entry, or list index.
pub fn child<'a>(schema: &'a Schema, project: &str, path: &str) -> Option<&'a Field> {
    let (entry_path, member) = path.rsplit_once('/')?;
    let (map_path, id) = entry_path.rsplit_once('/')?;
    if id != project || outermost_list(schema, map_path).is_some() {
        return None;
    }
    let map = map(allowed_field(schema, &Level::User, map_path)?)?;
    if !map.accepts_key(id) {
        return None;
    }
    let child = map
        .value
        .children
        .iter()
        .find(|field| field.pointer.strip_prefix('/') == Some(member))?;
    if !user_live(child)
        || !matches!(
            forms::form(child, Position::Row),
            Form::Scalar(_) | Form::List(_)
        )
    {
        return None;
    }
    let resolved = allowed_field(schema, &Level::User, path)?;
    std::ptr::eq(child, resolved).then_some(child)
}

/// A list index can read a value, but only its whole list is a write target.
pub(in crate::panes::settings) fn value_target<'a, 'p>(
    key: &DraftKey,
    schema: &'a Schema,
    path: &'p str,
) -> Option<(&'a Field, &'p str)> {
    let DraftPart::PersonalProject(project) = &key.part else {
        return None;
    };
    if key.level != Level::User {
        return None;
    }
    let owner = outermost_list(schema, path).unwrap_or(path);
    Some((child(schema, project, owner)?, owner))
}

/// Whether a draft can start editing at the path, before a control has a value.
pub(in crate::panes::settings) fn owns_path(key: &DraftKey, schema: &Schema, path: &str) -> bool {
    match &key.part {
        DraftPart::Module => !overlaps_marked(schema, path),
        DraftPart::PersonalProject(project) => {
            key.level == Level::User && child(schema, project, path).is_some()
        }
        DraftPart::SpendLimits => true,
    }
}

#[cfg(test)]
mod tests;
