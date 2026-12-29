//! Presentation rules for the vault's sign-ins and keys, without a window or route.

pub mod add_permission;
pub mod at_home;
pub mod connect_github;
pub mod cost;
pub mod gateway;
pub mod key_fields;
pub mod key_import;
pub mod last_entry;
pub mod links;
pub mod moving;
pub mod names;
pub mod other_computers;
pub mod passkey_file;
pub mod plans;
pub mod purposes;
pub mod recovery;
pub mod recovery_choice;
pub mod rows;
pub mod search;
pub mod secrets;
pub mod state;
pub mod this_computer_only;
pub mod uses;
pub mod versions;
pub mod words;

/// The providers whose logo the app carries, by id, sorted. They are all the
/// providers that it knows.
pub use crate::provider_names::PROVIDERS as LOGOS;
pub use links::{PageLink, sign_in_page};

use crate::clock::Zone;
use crate::wire::connectors::Connector;
use crate::wire::login::Provider;
pub use crate::wire::login::create::GOOGLE_WORKSPACE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group<'a> {
    pub section: uses::Section,
    pub heading: &'static str,
    pub rows: Vec<&'a Connector>,
}

/// The list's sections that have rows, each row under every section its
/// uses name ([`uses::sections`]). A single pass preserves the vault's order
/// inside each section.
pub fn groups(rows: &[Connector]) -> Vec<Group<'_>> {
    let mut groups = uses::Section::ALL.map(|section| Group {
        section,
        heading: section.heading(),
        rows: Vec::new(),
    });
    for row in rows {
        for section in uses::sections(row) {
            groups[section.index()].rows.push(row);
        }
    }
    groups
        .into_iter()
        .filter(|group| !group.rows.is_empty())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Logo(&'static str),
    Initial(Option<char>),
    /// A company AI gateway's row.
    Gateway,
}

/// The tile of the row that shows `name`: a letter is that name's first.
pub fn row_tile(row: &Connector, name: &str) -> Tile {
    if row.gateway.is_some() {
        return Tile::Gateway;
    }
    provider_tile(names::service(row), name)
}

/// The vault's name for a row, for the pages that name a row by the vault
/// alone. Sign-ins & keys calls it by [`names::Names::name`]. A gateway's id
/// is made from its vendor and name (`apikey:openai-gw-acme`), so it is
/// called by the name it was given.
pub fn row_name(row: &Connector) -> &str {
    row.gateway
        .as_ref()
        .map_or(row.name.as_str(), |gateway| gateway.name.as_str())
}

pub fn add_tile(entry: &Provider) -> Tile {
    provider_tile(Some(&entry.provider), &entry.display_name)
}

/// `id` as [`LOGOS`] holds it, when the app has that provider's logo.
pub fn logo(id: &str) -> Option<&'static str> {
    LOGOS.binary_search(&id).ok().map(|at| LOGOS[at])
}

/// The tile of something named `name` that is for the service `provider_id`,
/// where it is for one: its logo wherever the app has one, else the first
/// letter of `name`.
pub fn provider_tile(provider_id: Option<&str>, name: &str) -> Tile {
    provider_id
        .and_then(|id| logo(id).or_else(|| SERVICES.into_iter().find(|service| *service == id)))
        .map_or_else(|| Tile::Initial(name.chars().next()), Tile::Logo)
}

/// The vault's id for GitHub, for a key as for a sign-in.
pub const GITHUB: &str = "github";
/// The services other than model providers whose logo the app carries. The
/// list of the providers' logos is generated, so these stand here.
pub const SERVICES: [&str; 2] = [GITHUB, GOOGLE_WORKSPACE];

/// `catalog_name` comes from the last successful lookup for this row's provider.
pub fn provider_name<'a>(row: &'a Connector, catalog_name: Option<&'a str>) -> &'a str {
    match (&row.fusiform_provider_id, catalog_name) {
        (Some(_), Some(name)) if !name.is_empty() => name,
        _ => names::vault_name(row),
    }
}

/// A date on this computer's calendar, with the year only when needed.
fn short_day(ms: i64, now_ms: i64, zone: Zone) -> Option<String> {
    use chrono::Datelike as _;
    let at = zone.at(ms)?;
    Some(match zone.at(now_ms) {
        Some(now) if now.year() == at.year() => at.format("%-d %b").to_string(),
        _ => at.format("%-d %b %Y").to_string(),
    })
}

#[cfg(test)]
mod tests;
pub use crate::wire::login::key_name;
