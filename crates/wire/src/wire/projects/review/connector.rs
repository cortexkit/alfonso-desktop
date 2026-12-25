//! What Service Connections (`plexus`) says of a plugin in a review: the
//! service the plugin connects to, at its exact address, how many of its
//! tools read and how many write when the plugin lists its tools itself,
//! the services and permissions it asks for, and for an update, what changes
//! in that access. Access rows that the plugin review recordings don't show
//! are kept whole so the review rules can hold approval on them.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

use super::body::{Unrecorded, nullable};

mod access;
mod scopes;

pub use access::{
    AccessChange, AccessRow, ActionAccess, ActionChange, ActionRisk, ActionTarget,
    PreviousConnector,
};
pub use scopes::Scope;

/// One plugin's facts, at the package and version of its fact.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct ConnectorFact {
    /// Choices the plugin asks for. Empty in every recording, so their
    /// shape is unknown and they are kept whole.
    pub choices: Vec<Unrecorded>,
    /// A plugin that bundles only skills or flows explicitly reports null.
    /// A missing member is not evidence that the plugin adds no connection.
    #[serde(deserialize_with = "nullable")]
    pub connector: Option<Connector>,
    /// The services the plugin needs connected, each at its address.
    pub needs: Vec<FactNeed>,
    /// What changes from the version installed now. The member is required:
    /// null on an add, filled on an update.
    #[serde(deserialize_with = "nullable")]
    pub update: Option<ConnectorUpdate>,
    pub warnings: Vec<String>,
}

impl<'de> Deserialize<'de> for ConnectorFact {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fact = Self::deserialize(deserializer)?;
        if let Some(update) = &fact.update {
            let current_scopes = fact
                .connector
                .as_ref()
                .and_then(|server| server.scopes.as_deref());
            scopes::check_current(update, current_scopes.unwrap_or_default())
                .map_err(D::Error::custom)?;
            access::check_rows(update, fact.connector.is_some(), &fact.needs)
                .map_err(D::Error::custom)?;
        }
        Ok(fact)
    }
}

/// The service a plugin connects to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connector {
    /// The service's name, such as "Linear".
    pub name: String,
    /// The exact address the plugin connects to, as the package names it.
    pub url: String,
    pub tools: Tools,
    /// How many of its tools only read, when the package lists its tools.
    /// Left out when the server lists them only once connected: nobody
    /// knows the count yet, and a missing count is never zero.
    #[serde(default)]
    pub reads: Option<u64>,
    /// How many of its tools can change something, left out as `reads` is.
    #[serde(default)]
    pub writes: Option<u64>,
    /// Permissions the service asks for at sign-in, in the order it lists them.
    #[serde(default, deserialize_with = "scopes::current")]
    pub scopes: Option<Vec<Scope>>,
}

impl Connector {
    /// Whether it gives both counts when the package lists its tools, and
    /// neither when the server lists them once connected.
    pub fn counted(&self) -> bool {
        match &self.tools {
            Tools::Reviewed => self.reads.is_some() && self.writes.is_some(),
            Tools::FromServer => self.reads.is_none() && self.writes.is_none(),
            Tools::Unrecognized(_) => false,
        }
    }
}

/// Where a plugin's list of tools comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tools {
    /// The package lists its tools, and the service checked them.
    Reviewed,
    /// The server lists them only once it is connected.
    FromServer,
    /// A word the recordings don't show, kept for the log. A review with
    /// one can't be approved.
    Unrecognized(String),
}

impl<'de> Deserialize<'de> for Tools {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let word = String::deserialize(deserializer)?;
        Ok(match word.as_str() {
            "reviewed" => Self::Reviewed,
            "from_server" => Self::FromServer,
            _ => Self::Unrecognized(word),
        })
    }
}

/// A service a plugin needs connected, by its kind of sign-in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactNeed {
    pub provider: String,
    /// The exact address a sign-in for an MCP server belongs to. The
    /// install review recordings before this one show other kinds of
    /// sign-in with no address, so the member may be left out.
    #[serde(default)]
    pub resource: Option<String>,
}

/// What a plugin's update changes in what it can reach.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct ConnectorUpdate {
    /// The package version installed now, as the package's own row names
    /// it.
    pub from_version: String,
    /// Whether the new version keeps the access the installed one had.
    pub keeps_access: bool,
    pub rows: Vec<AccessRow>,
    /// Both lists are left out when the permissions haven't changed.
    #[serde(default, deserialize_with = "scopes::delta_list")]
    pub added_scopes: Option<Vec<Scope>>,
    #[serde(default, deserialize_with = "scopes::delta_list")]
    pub removed_scopes: Option<Vec<Scope>>,
}

impl<'de> Deserialize<'de> for ConnectorUpdate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let update = Self::deserialize(deserializer)?;
        scopes::check_delta(&update).map_err(D::Error::custom)?;
        Ok(update)
    }
}

/// A member that may be left out but cannot be null when present.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}
