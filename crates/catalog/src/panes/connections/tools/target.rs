//! Which connection a selected plugin's tool list is read through.
//!
//! For a published package the Catalog must say its server lists its tools
//! (`ToolSource::FromServer`), at the very version installed here: a newer
//! public version says nothing about the installed one. Exactly one
//! installed record names the plugin, and the overview gives it exactly one
//! connection ([`ToolTargets`]). A connection's health plays no part: one
//! not checked yet is not known to work, and it is still the plugin's.

use crate::panes::connections::KeyFacts;
use crate::wire::cloud_catalog::browse::{Kind, Package, Plugin, ToolSource};
use crate::wire::connections::{Overview, ToolTargets};
use crate::wire::projects::kinds::{Installed, Local, Readiness};

/// The sign-in or key a connection uses, as the Catalog's Connection
/// section names it from the vault's row: the service's name and the
/// account signed in as. Either may be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct VaultIdentity {
    pub name: Option<String>,
    pub account: Option<String>,
}

impl VaultIdentity {
    /// The identity the section shows from `facts`.
    pub fn of(facts: KeyFacts<'_>) -> Self {
        Self {
            name: facts.name.map(str::to_owned),
            account: facts.account.map(str::to_owned),
        }
    }
}

/// A published release has a version; an added server has a saved name
/// instead. Its tools have revisions just like a published plugin's tools.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Catalog(String),
    Added(String),
}

/// Everything a tool list and a change to a tool are bound to. A change is
/// sent only while the target the person saw is still the target, so a new
/// package version, a new sign-in or account, or a vault row named
/// differently all retire every control drawn before.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    /// The plugin package, `@scope/name`.
    pub package: String,
    pub source: Source,
    pub connection_id: String,
    /// Service Connections can report a new server before the Catalog
    /// reports the upgrade. The connection id and tool revision can both
    /// stay the same, but a press on the old server no longer applies.
    pub url: Option<String>,
    /// The vault's id of the sign-in or key the connection uses, if any.
    pub credential: Option<String>,
    /// The account's label Service Connections gives, if any.
    pub account: Option<String>,
    /// What the Connection section shows of the vault's row.
    pub identity: VaultIdentity,
}

/// The target of the plugin `package` the Catalog shows, or none when its
/// tools can't be told to come from one connection's server here.
///
/// `installed` is what's recorded as installed here, `overview` and
/// `targets` one answer of the overview, and `facts` what the Connection
/// section shows for the vault row of a credential.
pub fn select<'v>(
    package: &Package,
    installed: &[Installed],
    overview: &Overview,
    targets: &ToolTargets,
    facts: impl FnOnce(Option<&str>) -> KeyFacts<'v>,
) -> Option<Target> {
    let from_server = matches!(
        package.plugin,
        Some(Plugin::Discovery {
            tools: ToolSource::FromServer
        })
    );
    if package.kind != Kind::Plugin || !from_server {
        return None;
    }
    // Two records of one package can't both be what's installed.
    let mut named = installed.iter().filter(|one| one.name == package.name);
    let (Some(record), None) = (named.next(), named.next()) else {
        return None;
    };
    // The version chosen for all computers may not be running here yet.
    // Older reports give only the version installed on this computer.
    if record.kind != "plugin"
        || record.version != package.version
        || !matches!(
            record.local,
            Local::Recorded | Local::Selected(Readiness::Active)
        )
    {
        return None;
    }
    let connection_id = targets.connection(&package.name)?;
    let connection = overview
        .connections
        .iter()
        .find(|connection| connection.connection_id == connection_id)?;
    if connection.added() {
        return None;
    }
    Some(Target {
        package: package.name.clone(),
        source: Source::Catalog(record.version.clone()),
        connection_id: connection_id.to_owned(),
        url: connection.url.clone(),
        credential: connection.credential.clone(),
        account: connection.account.clone(),
        identity: VaultIdentity::of(facts(connection.credential.as_deref())),
    })
}

#[cfg(test)]
mod tests;
