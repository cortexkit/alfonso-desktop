//! The Catalog's MCP servers: every MCP server on this computer, in the
//! MCP servers tab and in All. Each is either installed, which means
//! CortexKit has it on this computer (a server installed by its address,
//! or a local program taken in as `@local/plugin-<slug>`), or not
//! installed, which means it was found in this computer's MCP server
//! settings and not taken in. An installed server, and an installed plugin,
//! also says how many Fonsos can use it when Service Connections says so.
//!
//! Each word has one meaning: "Installed", "Not installed" and "Enabled
//! for N Fonsos" (`enabled_for` on the overview's row). A count Service
//! Connections doesn't give shows nothing, never zero.

use super::Chip;
use super::add_server::local;
use crate::panes::connections::tools::approve_all;
use crate::panes::connections::tools::target::{Source, Target, VaultIdentity};
use crate::panes::connections::{KeyFacts, Shown};
use crate::wire::connections::{Connection, Overview, ToolTargets, add_mcp};

/// CortexKit has it on this computer.
pub const INSTALLED: &str = "Installed";
/// Found in this computer's MCP server settings, not taken in.
pub const NOT_INSTALLED: &str = "Not installed";
/// The side's heading while it shows an MCP server rather than a package.
pub const SIDE_TITLE: &str = "MCP server";
/// What the side says a server installed by its address is.
pub const AT_ADDRESS: &str = "MCP server at an address";

/// How many Fonsos can use a server or a plugin: "No Fonso enabled",
/// "Enabled for 1 Fonso", "Enabled for 3 Fonsos".
pub fn enabled(count: u64) -> String {
    match count {
        0 => "No Fonso enabled".into(),
        1 => "Enabled for 1 Fonso".into(),
        many => format!("Enabled for {many} Fonsos"),
    }
}

/// An installed server's or plugin's line: "Installed", and how many
/// Fonsos can use it when that is known.
pub fn installed_line(enabled_for: Option<u64>) -> String {
    match enabled_for {
        Some(count) => format!("{INSTALLED} \u{b7} {}", enabled(count)),
        None => INSTALLED.into(),
    }
}

/// Whether the chip `chip` lists MCP servers: All and MCP servers do;
/// Plugins keeps only packaged plugins.
pub fn shows_servers(chip: Chip) -> bool {
    matches!(chip, Chip::All | Chip::McpServers)
}

/// A local program CortexKit installed on this computer: an added row of
/// kind local, as `@local/plugin-<slug>`, naming its slug, its name and
/// its program.
#[derive(Clone, Copy, Debug)]
pub struct LocalServer<'a> {
    row: &'a Connection,
    /// The server's slug in the adapter's settings.
    pub server: &'a str,
    /// The name it was installed under.
    pub name: &'a str,
}

impl<'a> LocalServer<'a> {
    /// `row` as an installed local program, when it is the plugin's one
    /// connection and its slug and name are ones an install could give.
    fn from_row(row: &'a Connection, targets: &ToolTargets) -> Option<Self> {
        if !row.added() || !row.local() {
            return None;
        }
        let server = row.server.as_deref()?;
        let name = row.name.as_deref()?;
        let package = row.plugin.as_deref()?;
        (package == local::plugin(server)
            && targets.connection(package) == Some(row.connection_id.as_str())
            && add_mcp::slug_ok(server)
            && add_mcp::name_ok(name))
        .then_some(Self { row, server, name })
    }

    /// Its connection's id, which picks its row.
    pub fn id(self) -> &'a str {
        &self.row.connection_id
    }

    /// The program as one line, `command args`, or none when the row
    /// doesn't name one.
    pub fn program(self) -> Option<String> {
        let command = self.row.command.as_deref()?;
        Some(
            std::iter::once(command)
                .chain(self.row.args.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    /// How many Fonsos can use it, when Service Connections says.
    pub fn enabled_for(self) -> Option<u64> {
        self.row.enabled_for
    }

    /// What its row says of tools that wait for the person ([`held_line`]).
    pub fn held_line(self) -> Option<String> {
        held_line(self.row)
    }

    /// Its row in the overview, which says why its last start failed.
    pub fn row(self) -> &'a Connection {
        self.row
    }

    /// What its tool list and a change to one of its tools are bound to.
    /// `facts` is what the vault says of a credential; a program's own keys
    /// aren't named here.
    pub fn target<'v>(self, facts: impl FnOnce(Option<&str>) -> KeyFacts<'v>) -> Target {
        let credential = self.row.credential.as_deref();
        Target {
            package: local::plugin(self.server),
            source: Source::Added(self.name.into()),
            connection_id: self.id().into(),
            url: None,
            credential: credential.map(str::to_owned),
            account: self.row.account.clone(),
            identity: VaultIdentity::of(facts(credential)),
        }
    }
}

/// The installed local programs a search for `query` shows: all for no
/// words, otherwise those whose name, slug or program holds the words,
/// letter case aside.
pub fn local_servers<'a>(
    overview: &'a Overview,
    targets: &ToolTargets,
    query: &str,
) -> Vec<LocalServer<'a>> {
    let query = query.trim().to_lowercase();
    overview
        .connections
        .iter()
        .filter_map(|row| LocalServer::from_row(row, targets))
        .filter(|server| {
            query.is_empty()
                || server.name.to_lowercase().contains(&query)
                || server.server.to_lowercase().contains(&query)
                || server
                    .program()
                    .is_some_and(|program| program.to_lowercase().contains(&query))
        })
        .collect()
}

/// The installed local program whose connection is `id`.
pub fn find_local<'a>(
    overview: &'a Overview,
    targets: &ToolTargets,
    id: &str,
) -> Option<LocalServer<'a>> {
    overview
        .connections
        .iter()
        .filter(|row| row.connection_id == id)
        .find_map(|row| LocalServer::from_row(row, targets))
}

/// How many Fonsos can use the plugin `package`, as its one connection's
/// row says; none when it has no such connection or the row doesn't say.
pub fn plugin_enabled_for(
    overview: &Overview,
    targets: &ToolTargets,
    package: &str,
) -> Option<u64> {
    plugin_row(overview, targets, package)?.enabled_for
}

/// The row of the plugin `package`'s one connection.
fn plugin_row<'a>(
    overview: &'a Overview,
    targets: &ToolTargets,
    package: &str,
) -> Option<&'a Connection> {
    let id = targets.connection(package)?;
    overview
        .connections
        .iter()
        .find(|row| row.connection_id == id)
}

/// The words on a row whose server has tools waiting for the person: "135
/// tools need your approval". None when no tool waits or the row doesn't
/// say, and none while the connection itself doesn't work, whose own words
/// come first: approving tools wouldn't make it work.
pub fn held_line(row: &Connection) -> Option<String> {
    let held = row.tools?.held;
    let works = row.start_error.is_none() && Shown::of(row.state) == Some(Shown::Working);
    (held > 0 && works).then(|| approve_all::need_approval(held))
}

/// [`held_line`] for the plugin `package`'s one connection.
pub fn plugin_held_line(
    overview: &Overview,
    targets: &ToolTargets,
    package: &str,
) -> Option<String> {
    held_line(plugin_row(overview, targets, package)?)
}

/// A packaged plugin's row line: whether it is installed here, and for one
/// installed how many Fonsos can use it, before what it can do (`line`).
/// Nothing is said of installing while this computer's list doesn't tell.
pub fn plugin_line(here: super::Here<'_>, enabled_for: Option<u64>, line: &str) -> String {
    let state = match here {
        super::Here::Installed(_) => Some(installed_line(enabled_for)),
        super::Here::NotInstalled => Some(NOT_INSTALLED.into()),
        _ => None,
    };
    match state {
        Some(state) if line.is_empty() => state,
        Some(state) => format!("{state} \u{b7} {line}"),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests;
