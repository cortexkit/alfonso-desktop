//! The search fields of the Sign-ins & keys place. Both of its tabs, the
//! sign-ins and keys and the agent secrets, match what is typed the same
//! way: with the spaces around it trimmed, ignoring case, anywhere inside
//! the words a row shows.

use super::names::{self, Names};
use super::{Group, gateway, plans, rows};
use crate::panes::connection_rules::WITHOUT_SIGN_IN;
use crate::panes::connections::{BOTS, BotFace};
use crate::wire::connectors::Connector;

/// The sign-ins and keys tab's search field: its spoken label, and the words
/// it shows while empty.
pub const SEARCH: &str = "Search sign-ins and keys";

/// What the person typed into a search field, ready to match.
pub struct Query(String);

impl Query {
    pub fn new(typed: &str) -> Self {
        Self(typed.trim().to_lowercase())
    }

    /// Whether `text` holds the query anywhere, ignoring case. Every text
    /// holds an empty query.
    pub fn finds(&self, text: &str) -> bool {
        text.to_lowercase().contains(&self.0)
    }
}

/// The sign-ins and keys tab's groups, keeping only the rows `typed` finds,
/// each group in the order of the names its rows show (`names`). A row is
/// found by its name, the vault's own name for it, its server's host,
/// provider, account, label, plan name, the words saying what kind of row it
/// is or how it stands, or its group's heading.
/// A group left with no rows is dropped. `catalog_name` gives Model Catalog's
/// name for a provider, which the row shows as its provider's name.
pub fn groups<'a>(
    rows: &'a [Connector],
    typed: &str,
    names: &Names,
    catalog_name: impl Fn(&str) -> Option<&'a str>,
) -> Vec<Group<'a>> {
    let query = Query::new(typed);
    let mut groups = super::groups(rows);
    for group in &mut groups {
        group.rows.sort_by_key(|row| names.place(row));
    }
    if query.0.is_empty() {
        return groups;
    }
    for group in &mut groups {
        if !query.finds(group.heading) {
            group.rows.retain(|row| {
                let name = row.fusiform_provider_id.as_deref().and_then(&catalog_name);
                finds_row(&query, row, names, name)
            });
        }
    }
    groups.retain(|group| !group.rows.is_empty());
    groups
}

fn finds_row(query: &Query, row: &Connector, names: &Names, catalog_name: Option<&str>) -> bool {
    let status = rows::row_status(row, catalog_name).line;
    [
        Some(names.name(row)),
        Some(row.name.as_str()),
        names::host(row),
        Some(names.provider(row, catalog_name)),
        row.fusiform_provider_id.as_deref(),
        row.provider.as_deref(),
        rows::identity(row),
        names.who(row),
        rows::label(row),
        plans::plan_label(row),
        row.gateway.as_ref().map(|_| gateway::ROW_CHIP),
        status.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|text| query.finds(text))
}

/// Whether a GitHub bot's row stays in sight while `typed` is searched for:
/// the bots' group heading, or the words on the bot's row, hold it.
pub fn finds_bot(typed: &str, face: &BotFace) -> bool {
    let query = Query::new(typed);
    [BOTS, face.title.as_str(), face.sub.as_str()]
        .into_iter()
        .any(|text| query.finds(text))
}

/// Whether the line of a service that needs no sign-in stays in sight while
/// `typed` is searched for: its group's heading, or the name or account on
/// its line, hold it.
pub fn finds_service(typed: &str, name: &str, account: Option<&str>) -> bool {
    let query = Query::new(typed);
    [Some(WITHOUT_SIGN_IN), Some(name), account]
        .into_iter()
        .flatten()
        .any(|text| query.finds(text))
}

pub fn finds_lost_login(
    typed: &str,
    name: &str,
    computer: Option<&str>,
    resource: Option<&str>,
) -> bool {
    let query = Query::new(typed);
    [
        Some(super::other_computers::LOST),
        Some(name),
        computer,
        resource,
    ]
    .into_iter()
    .flatten()
    .any(|text| query.finds(text))
}

/// The line shown in place of the groups when the search finds no row.
pub fn nothing_matches(typed: &str) -> String {
    format!("Nothing matches “{}”.", typed.trim())
}

#[cfg(test)]
mod tests;
