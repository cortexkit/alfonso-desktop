//! Servers added by address belong to this computer, not to the public
//! package list. The overview identifies them even when Catalog is offline.

use super::{
    KeyFacts, Matched, Shown,
    tools::target::{Source, Target, VaultIdentity},
};
use crate::wire::connections::{Connection, Overview, ToolTargets, add_mcp};

#[derive(Clone, Copy)]
pub struct Server<'a> {
    row: &'a Connection,
    pub name: &'a str,
    pub package: &'a str,
    pub url: &'a str,
}

impl<'a> Server<'a> {
    fn from_row(row: &'a Connection, targets: &ToolTargets) -> Option<Self> {
        if !row.added() {
            return None;
        }
        let package = row.plugin.as_deref()?;
        let name = row.name.as_deref()?;
        let url = row.url.as_deref()?;
        // The raw overview accounts for duplicate ids and malformed rows
        // that the displayed list alone would miss.
        if targets.connection(package)? != row.connection_id
            || !package
                .strip_prefix("@local/plugin-")
                .is_some_and(|s| !s.is_empty())
            || !add_mcp::name_ok(name)
            || !add_mcp::address_ok(url)
        {
            return None;
        }
        Some(Self {
            row,
            name,
            package,
            url,
        })
    }

    pub fn id(self) -> &'a str {
        &self.row.connection_id
    }

    pub fn row(self) -> &'a Connection {
        self.row
    }

    /// How many Fonsos can use it, when Service Connections says.
    pub fn enabled_for(self) -> Option<u64> {
        self.row.enabled_for
    }

    /// What its row says of tools that wait for the person
    /// ([`crate::panes::catalog::mcp::held_line`]).
    pub fn held_line(self) -> Option<String> {
        crate::panes::catalog::mcp::held_line(self.row)
    }

    /// A query can contain a key. Never put it in labels, search results
    /// or hints. The exact address still binds the sign-in and tool review.
    pub fn address(self) -> &'a str {
        self.url.split_once('?').map_or(self.url, |(base, _)| base)
    }

    pub fn connection(self) -> Option<Matched<'a>> {
        Some(Matched {
            connection: self.row,
            shown: Shown::of(self.row.state)?,
            credential: self.row.credential.as_deref(),
            url: Some(self.url),
            lacking: None,
            problem: super::problem(self.row),
        })
    }

    pub fn target<'v>(self, facts: impl FnOnce(Option<&str>) -> KeyFacts<'v>) -> Target {
        Target {
            package: self.package.into(),
            source: Source::Added(self.name.into()),
            connection_id: self.id().into(),
            url: Some(self.url.into()),
            credential: self.row.credential.clone(),
            account: self.row.account.clone(),
            identity: VaultIdentity::of(facts(self.row.credential.as_deref())),
        }
    }
}

pub fn find<'a>(overview: &'a Overview, targets: &ToolTargets, id: &str) -> Option<Server<'a>> {
    let row = overview
        .connections
        .iter()
        .find(|r| r.connection_id == id)?;
    let server = Server::from_row(row, targets)?;
    matches!(
        add_mcp::seen(overview, id, server.url),
        add_mcp::Seen::Row(_)
    )
    .then_some(server)
}

pub fn matching<'a>(overview: &'a Overview, targets: &ToolTargets, query: &str) -> Vec<Server<'a>> {
    let query = query.trim().to_lowercase();
    let mut urls = std::collections::HashMap::new();
    for row in &overview.connections {
        if row.added()
            && let Some(url) = row.url.as_deref()
        {
            *urls.entry(url).or_insert(0usize) += 1;
        }
    }
    overview
        .connections
        .iter()
        .filter_map(|row| Server::from_row(row, targets))
        .filter(|server| urls.get(server.url) == Some(&1))
        .filter(|server| {
            query.is_empty()
                || server.name.to_lowercase().contains(&query)
                || server.address().to_lowercase().contains(&query)
        })
        .collect()
}
