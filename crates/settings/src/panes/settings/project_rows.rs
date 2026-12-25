//! A project's personal settings as rows of that project's own page.
//!
//! A module can keep settings for each project in the person's own
//! settings file (the `user` layer): a map keyed by project id, marked
//! `x-ck-key-kind: project_ref` (see [`personal`] for when such a map
//! qualifies). The map never has a row of its own, and a project's id is
//! never shown. On the page of one project, each member of that project's
//! entry that qualifies is a row of the section that holds the map, at the
//! map's place among the section's settings, after one line that says the
//! rows are saved in the person's own settings for that project.
//! Everywhere's and a workspace's pages show none of them.
//!
//! The rows show from Advanced on, even where the module declares a
//! plainer level around them or none for a member: a setting kept per
//! project is never one of a page's plainest. A more technical level on
//! the group, the map, its entry or the member itself holds them back
//! further.
//!
//! A run of rows puts settings of one value before lists, each kind in the
//! order the module serves them, so the rows that change in place come
//! before the ones that open a page of their own.
//!
//! What a row shows comes from the person's own file alone: the value saved
//! at the member's exact place, else the default the module declares for
//! the member. A value a project's or a workspace's file holds at the same
//! place, a value saved for the entry or the map around the member, and a
//! source the read names for either are never taken for the member's own.

use std::collections::BTreeMap;

use serde_json::Value;

use super::depth::{self, Depth};
use super::editing::{self, Draft, personal};
use super::forms::{self, Form, Position};
use super::{Section, dependencies, words};
use crate::wire::settings::{EditAction, Field, Level, Schema, Show};

/// The project whose page is shown, as the registry lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Project<'a> {
    /// The project's id: the key of its entry in each marked map.
    pub id: &'a str,
    /// The project's own name, which the line over its rows says.
    pub name: &'a str,
}

impl<'a> Project<'a> {
    /// The project a page at `level` shows, by the name the registry gives
    /// it. None at Everywhere and at a workspace, which show no project's
    /// rows, and for a name with no words in it: the line over the rows
    /// could not say whose they are.
    pub fn at(level: &'a Level, name: &'a str) -> Option<Self> {
        match level {
            Level::Project(id) if !name.trim().is_empty() => Some(Self { id, name }),
            _ => None,
        }
    }
}

/// One member of a project's entry, drawn as a row.
#[derive(Clone, Debug, PartialEq)]
pub struct Row<'a> {
    /// The member's schema, as the map's entry declares it.
    pub field: &'a Field,
    /// Where the member is saved: the map's pointer, the project's id, then
    /// the member's name, escaped as a JSON pointer.
    pub path: String,
    /// The plainest level at which the row shows.
    pub level: Depth,
}

/// One line of a section on a project's page, in the order the page draws
/// them.
#[derive(Clone, Debug, PartialEq)]
pub enum Item<'a> {
    /// The row of one of the section's own settings.
    Setting(&'a Field),
    /// The line over a run of the project's rows that says where they are
    /// saved, drawn as the section's help is.
    Note(String),
    /// A member of the project's entry.
    Personal(Row<'a>),
}

/// The members of `project`'s entry in the map `map` that have rows, at
/// every level, in the order a run draws them. None when `map` isn't a
/// marked map that qualifies, or the id isn't one its keys take.
pub fn rows<'a>(schema: &'a Schema, map: &'a Field, project: &str) -> Vec<Row<'a>> {
    let Some(entry) = personal::entry(map).filter(|entry| !dependencies::hidden(entry)) else {
        return Vec::new();
    };
    let entry_path = editing::join(&map.pointer, project);
    let around = depth::level_at(schema, &map.pointer)
        .max(depth::declared(entry))
        .max(Some(Depth::Advanced));
    let mut rows: Vec<Row<'a>> = entry
        .children
        .iter()
        .filter(|member| !dependencies::hidden(member))
        .filter_map(|member| {
            // A member's pointer is its escaped name after a slash.
            let path = format!("{entry_path}{}", member.pointer);
            let field = personal::child(schema, project, &path)?;
            Some(Row {
                field,
                level: around
                    .max(depth::declared(field))
                    .unwrap_or(Depth::Advanced),
                path,
            })
        })
        .collect();
    // A stable sort: each kind keeps the module's order.
    rows.sort_by_key(|row| matches!(forms::form(row.field, Position::Row), Form::List(_)));
    rows
}

/// Whether `project`'s page has a row at `at` for the member at `path`, so
/// that the member's own page may show on it: `path` names a member of
/// `project`'s entry in a marked map that qualifies, exactly, never the
/// map, the entry or anything inside the member.
pub fn shows(schema: &Schema, project: &str, path: &str, at: Depth) -> bool {
    personal::marked_at(schema, path)
        .and_then(|map| editing::known_field(schema, map))
        .is_some_and(|map| {
            rows(schema, map, project)
                .iter()
                .any(|row| row.path == path && row.level <= at)
        })
}

/// The lines of `section` at `at`: each of its own settings' rows as
/// [`depth::shown_rows`] gives them, and, at the place of each marked map
/// that qualifies, `project`'s rows that show at `at` after the line that
/// says where they are saved. A run with no row showing has no line
/// either. A marked map that doesn't qualify, or any marked map when no
/// project is shown, leaves nothing at its place.
pub fn section<'a>(
    schema: &'a Schema,
    section: &Section<'a>,
    project: Option<Project<'_>>,
    at: Depth,
    reveal: Option<&str>,
) -> Vec<Item<'a>> {
    let parent = depth::section_level(section);
    // page_rows keeps field order and omits marked maps and later table
    // columns. Walk it once as we put the personal rows back in place.
    let mut settings = forms::page_rows(&section.fields).into_iter().peekable();
    let mut items = Vec::new();
    for &field in &section.fields {
        if personal::marked(field) {
            let Some(project) = project else {
                continue;
            };
            let shown: Vec<Row<'a>> = rows(schema, field, project.id)
                .into_iter()
                .filter(|row| row.level <= at)
                .collect();
            if !shown.is_empty() {
                items.push(Item::Note(words::saved_for_project(project.name)));
                items.extend(shown.into_iter().map(Item::Personal));
            }
        } else if settings.next_if(|row| std::ptr::eq(*row, field)).is_some()
            && depth::row_shows(field, parent, at, reveal)
        {
            items.push(Item::Setting(field));
        }
    }
    items
}

/// How many of a page's rows each level past `at` adds, as
/// [`depth::left_out`] counts them, with `project`'s rows counted too.
pub fn left_out(
    schema: &Schema,
    sections: &[Section<'_>],
    project: Option<Project<'_>>,
    at: Depth,
    reveal: Option<&str>,
) -> BTreeMap<Depth, usize> {
    let mut counts = depth::left_out(sections, at, reveal);
    let Some(project) = project else {
        return counts;
    };
    for section in sections {
        for map in section
            .fields
            .iter()
            .filter(|field| personal::marked(field))
        {
            for row in rows(schema, map, project.id) {
                if row.level > at {
                    *counts.entry(row.level).or_insert(0) += 1;
                }
            }
        }
    }
    counts
}

/// What the person's own settings file saves at `path` exactly, from a
/// read whose layers `show` gives; None when nothing is saved there.
pub fn saved<'s>(show: &'s Show, path: &str) -> Option<&'s Value> {
    Level::User.document(show)?.pointer(path)
}

/// The value `row` shows: the one the person's own file saves at its exact
/// place, else the default the module declares for the member. None when
/// neither holds one.
pub fn value<'s>(show: &'s Show, row: &Row<'s>) -> Option<&'s Value> {
    member_value(show, row.field, &row.path)
}

fn member_value<'a>(show: &'a Show, field: &'a Field, path: &str) -> Option<&'a Value> {
    saved(show, path).or(field.default.as_ref())
}

/// A pending Set (including an unfinished list) replaces the member. A
/// pending Reset shows the declared default without taking any sibling out.
pub(super) fn preview<'a>(
    show: &'a Show,
    field: &'a Field,
    path: &str,
    draft: Option<&'a Draft>,
) -> Option<&'a Value> {
    if let Some(edit) = draft.and_then(|draft| draft.held().iter().find(|edit| edit.path == path)) {
        return match &edit.action {
            EditAction::Set(value) => Some(value),
            EditAction::Remove => field.default.as_ref(),
        };
    }
    draft
        .and_then(|draft| draft.working_copy(path))
        .or_else(|| member_value(show, field, path))
}

#[cfg(test)]
mod tests;
