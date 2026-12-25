//! Which role each kind of worker an Alfonso starts runs: the editing
//! workers (masons), the readers (sidekicks) and the models of the Athena
//! panel. Each kind is a contract a role fulfils. An Alfonso's persona can
//! pick a catalog role for a contract; otherwise the role picked for this
//! computer in the Catalog serves it; otherwise the built-in one does.
//!
//! Prefrontal answers `worker.roles`, read-only, with or without an
//! Alfonso's id; with one, the persona's own picks count too. It refuses an
//! Alfonso that doesn't live on this computer. The reply comes wrapped in
//! `{"result": …}`, as Prefrontal's other replies do, and lists the three
//! contracts in a fixed order. It is read row by row, so one contract this
//! app can't read is logged and left out while the rest show.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::agent_details::Request;
use super::{Op, decode, describe_core};

/// The contract the editing workers (masons) fulfil.
pub const MASONS: &str = "prefrontal/worker.swe@1";
/// The contract the readers (sidekicks) fulfil.
pub const SIDEKICKS: &str = "prefrontal/reader@1";
/// The contract each model of the Athena panel fulfils.
pub const PANELISTS: &str = "prefrontal/panelist@1";

/// The role that serves a contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// The one that comes with Prefrontal.
    Builtin,
    /// A role installed from the catalog, by its package and version.
    Catalog { package: String, version: String },
}

/// Where the role serving a contract was picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Builtin,
    /// Picked for this computer in the Catalog.
    Computer,
    /// Picked by the Alfonso's persona.
    Persona,
    /// A word this app doesn't know. The role it names is still right, so
    /// the row shows it, without saying where it was picked.
    #[serde(other)]
    Other,
}

/// Whether workers of a contract can start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ok,
    /// The role picked failed its check, so no worker of the contract
    /// starts: Prefrontal names that role rather than falling back to
    /// another.
    Invalid,
    /// Prefrontal hasn't read the picks yet: this computer's, or the
    /// persona's.
    Unknown,
}

/// One contract and the role that serves it. A state word this app doesn't
/// know makes the whole row unreadable: the app can't tell whether such
/// workers start.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Contract {
    pub contract: String,
    /// Null while the state is unknown. Defaults to none when left out,
    /// which reads the same as null: nothing is known of the role.
    #[serde(default, deserialize_with = "role")]
    pub role: Option<Role>,
    /// Null while the state is unknown; defaults to none when left out for
    /// the same reason as the role.
    #[serde(default)]
    pub source: Option<Source>,
    pub state: State,
    /// Why the role failed its check. Only an invalid contract has one, so
    /// the others leave it out.
    #[serde(default)]
    pub reason: Option<String>,
}

/// `"builtin"`, a catalog `{package, version}` pair, or null. Any other
/// word fails the row, as a role this app can't name.
fn role<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Role>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Word(String),
        Catalog { package: String, version: String },
    }
    Ok(match Option::<Raw>::deserialize(d)? {
        None => None,
        Some(Raw::Word(word)) if word == "builtin" => Some(Role::Builtin),
        Some(Raw::Word(word)) => {
            return Err(D::Error::custom(format!("an unknown role {word:?}")));
        }
        Some(Raw::Catalog { package, version }) => Some(Role::Catalog { package, version }),
    })
}

#[derive(Deserialize)]
struct Raw {
    contracts: Vec<Value>,
}

/// A `worker.roles` success body, wrapped in `{"result": …}` as
/// Prefrontal's route sends it: every contract this app can read, in the
/// order Prefrontal gives them.
pub fn roles(body: &[u8]) -> Result<Vec<Contract>, String> {
    let raw: Raw = decode(body).map_err(|error| {
        log_line!("worker roles: an answer this app cannot read: {error}");
        "The answer about the workers it starts couldn\u{2019}t be read.".to_owned()
    })?;
    Ok(raw
        .contracts
        .into_iter()
        .filter_map(|row| match serde_json::from_value(row.clone()) {
            Ok(decoded) => Some(decoded),
            Err(error) => {
                let id = row.get("contract").and_then(Value::as_str).unwrap_or("?");
                log_line!("worker roles: skipped contract {id}: {error}");
                None
            }
        })
        .collect())
}

/// The read of the role each kind of worker `agent` starts runs. Asking
/// changes nothing, so a window that only looks may read it too.
pub fn read(agent: &str) -> Request {
    Request::new(Op::CoreWorkerRoles, agent, json!({ "agent_id": agent }))
}

/// What a read came to, or why there is nothing to show, in words for the
/// log.
pub fn roles_reply(reply: Result<Vec<u8>, CallError>) -> Result<Vec<Contract>, String> {
    match reply {
        Ok(bytes) => roles(&bytes),
        Err(error) => Err(describe_core(&error, "the workers it starts", false)),
    }
}

#[cfg(test)]
mod tests;
