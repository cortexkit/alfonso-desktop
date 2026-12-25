//! What the foot under a module's pages says of the draft at the module and
//! scope shown, beyond its count: which of its edits pages other than the
//! one shown hold. Discard and Review… act on the whole draft wherever it
//! is pressed, so the foot names those edits before either is pressed.

use crate::wire::settings::Schema;

use super::editing::{Draft, personal};
use super::review::change_label;
use super::rows::owner_page;
use super::{Visibility, words};

/// The line naming the draft's edits, held or still to be fixed, that
/// pages other than the one shown hold. `page` is the setting whose own
/// page is shown, or None for the module's page; each edit belongs to the
/// page [`owner_page`] says shows it. None when the page shown holds every
/// edit.
pub fn other_pages(schema: &Schema, draft: &Draft, page: Option<&str>) -> Option<String> {
    other_pages_where(schema, draft, page, |_| true)
}

/// Name only visible edits. The foot's change count is still for the whole
/// draft and Discard still discards all of it.
pub fn other_pages_visible(
    schema: &Schema,
    draft: &Draft,
    page: Option<&str>,
    visibility: Visibility,
) -> Option<String> {
    let projected = visibility.schema(schema)?;
    let allows = |path: &str| visibility.edit_allowed(&schema.module_id, path);
    if projected.fields.is_empty() || page.is_some_and(|path| !allows(path)) {
        return None;
    }
    other_pages_where(&projected, draft, page, allows)
}

fn other_pages_where(
    schema: &Schema,
    draft: &Draft,
    page: Option<&str>,
    allows: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut paths: Vec<&str> = Vec::new();
    for path in draft.held().iter().map(|edit| edit.path.as_str()).chain(
        draft
            .issues()
            .iter()
            .filter_map(|(path, issue)| allows(&issue.path).then_some(path.as_str())),
    ) {
        if allows(path) && !paths.contains(&path) {
            paths.push(path);
        }
    }
    let (here, there): (Vec<&str>, Vec<&str>) = paths
        .into_iter()
        .partition(|path| owner_page(schema, path) == page);
    if there.is_empty() {
        return None;
    }
    Some(words::on_other_pages(
        &distinct(schema, &there),
        here.is_empty(),
    ))
}

/// Each path named as the review names its change, with as many of its
/// parents before it as it takes to tell apart names that would read
/// alike, such as two settings both titled "Enabled".
fn distinct(schema: &Schema, paths: &[&str]) -> Vec<String> {
    let mut parents = vec![0; paths.len()];
    loop {
        let names: Vec<String> = paths
            .iter()
            .zip(&parents)
            .map(|(path, parents)| named(schema, path, *parents))
            .collect();
        let mut grew = false;
        for (i, name) in names.iter().enumerate() {
            let repeated = names.iter().filter(|other| *other == name).count() > 1;
            if repeated && parents[i] < ancestors(schema, paths[i]).len() {
                parents[i] += 1;
                grew = true;
            }
        }
        if !grew {
            return names;
        }
    }
}

/// The settings `path` lies inside, the nearest first, but for a map keyed
/// by project ids and a project's entry in it: the person never sees the
/// map, and the entry's key is a project id.
fn ancestors<'p>(schema: &Schema, path: &'p str) -> Vec<&'p str> {
    let cuts: Vec<usize> = path.match_indices('/').skip(1).map(|(at, _)| at).collect();
    cuts.into_iter()
        .rev()
        .map(|at| &path[..at])
        .filter(|ancestor| !personal::map_or_entry(schema, ancestor))
        .collect()
}

/// The name of the setting at `path` after the names of its nearest
/// `parents` settings.
fn named(schema: &Schema, path: &str, parents: usize) -> String {
    let mut parts: Vec<String> = ancestors(schema, path)
        .into_iter()
        .take(parents)
        .map(|ancestor| label(schema, ancestor))
        .collect();
    parts.reverse();
    parts.push(label(schema, path));
    parts.join(" \u{203a} ")
}

/// A setting's name as the review names its change; a path the schema
/// doesn't know is named by its last part, written as the person wrote it.
fn label(schema: &Schema, path: &str) -> String {
    change_label(schema, path).unwrap_or_else(|| {
        path.rsplit('/')
            .next()
            .unwrap_or_default()
            .replace("~1", "/")
            .replace("~0", "~")
    })
}

#[cfg(test)]
#[path = "foot/tests.rs"]
mod tests;
