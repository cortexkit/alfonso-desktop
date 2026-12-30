//! What `secret.list` adds once the vault takes its permissions from fleet
//! records ("fleet mode"): the grants that serve on this computer, the
//! copies of grants that serve on the person's other computers, and whether
//! this computer has caught up with those records yet.
//!
//! A vault still in forwarded mode sends none of it, and its reply decodes
//! exactly as before. Every member here is decoded row by row: a grant or a
//! copy this app can't read is logged and left out, and never costs the
//! secrets around it.

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

use super::{Entry, Failure, Flow, There};

/// One `secret.list` reply.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Listing {
    pub secrets: Vec<Entry>,
    /// Whether the vault would take a key for a port or an IP address now.
    /// It says so only when every service and app that has to read such a
    /// rule can, and refuses the key otherwise.
    pub rule_ports: bool,
    /// The sudo passwords of the person's other computers, which this
    /// computer can only list and delete.
    pub there: Vec<There>,
    /// None in forwarded mode, which has no fleet members at all.
    pub fleet: Option<Fleet>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fleet {
    /// The vault's one catch-up flag. A reply without it is read as not
    /// caught up, so the page claims no permission it can't vouch for.
    pub caught_up: bool,
    /// Decoded so the reply reads whole; the page lists no SSH keys.
    pub ssh_keys: Option<Vec<SshKey>>,
    /// The vault leaves the member out when no other computer holds a copy.
    pub other_computers: Option<Vec<Computer>>,
    /// Applying computers' reports, not locally checked permissions. Missing
    /// evidence says nothing about whether a permission still works there.
    pub reported: Vec<super::Report>,
    /// The vault couldn't read everything it keeps about pending revocations.
    pub shown_grants_incomplete: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum GrantState {
    /// It serves (for a copy: its computer said so within five minutes).
    Live,
    /// Accepted but waiting, for example on an old incarnation.
    Held,
    /// Its removal has started and the signed revoke hasn't come back yet.
    Removed,
    /// A copy whose computer hasn't reported on it recently.
    Unconfirmed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Holder {
    Agent { agent_id: String, workers: bool },
    Flow(Flow),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct FleetGrant {
    pub grant_id: String,
    pub holder: Holder,
    pub duration: String,
    /// Only a permission that explicitly covers submitting a saved login
    /// carries this flag. Installing a newer vault does not extend an old grant.
    #[serde(default)]
    pub sign_in: bool,
    pub expires_at_ms: Option<i64>,
    /// Tells apart two signed versions of one grant id; local `once` and
    /// `session` grants have none.
    pub record_digest: Option<String>,
    /// An API key's flow grant may limit the HTTP methods; none listed
    /// means it has no such limit.
    #[serde(default)]
    pub methods: Vec<String>,
    pub last_use_ms: Option<i64>,
    pub state: GrantState,
    /// A copy on another computer whose removal has started and whose
    /// computer hasn't confirmed it yet: `state` still says what that computer
    /// reports. Set only by `decode_grants` for another computer's copies that
    /// aren't `removed`; never `true` on this computer's own grants.
    #[serde(default)]
    pub removing: bool,
    /// What a grant for a local program lets it do. The page draws none of
    /// it: the secret's own use line already says it. A shape this app
    /// can't read is logged and read as absent, never costing the grant.
    #[serde(default, deserialize_with = "local_use")]
    pub local_use: Option<LocalUse>,
    pub covers: Option<super::edit::Coverage>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct LocalUse {
    pub program: String,
    #[serde(rename = "use")]
    pub purpose: String,
    pub target: LocalTarget,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(untagged)]
pub enum LocalTarget {
    Ssh {
        user: String,
        host: String,
        port: u16,
    },
    Sudo {
        user: String,
    },
}

fn local_use<'de, D: Deserializer<'de>>(d: D) -> Result<Option<LocalUse>, D::Error> {
    Ok(Option::<Value>::deserialize(d)?.and_then(|value| {
        serde_json::from_value(value)
            .map_err(|error| crate::log_line!("secrets: a local use this app can't read: {error}"))
            .ok()
    }))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct SshKey {
    pub credential_id: String,
    #[serde(default, deserialize_with = "optional_grants")]
    pub fleet_grants: Option<Vec<FleetGrant>>,
}

/// Another computer and its copies, by the vault's member id for it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Computer {
    pub computer: String,
    #[serde(deserialize_with = "rows")]
    pub secrets: Vec<Copied>,
}

/// The grants another computer holds for one secret name.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Copied {
    pub name: String,
    /// That computer's recent report that the name is synced there.
    pub sync: Option<Value>,
    /// That computer's recent report that the name is its own, unsynced.
    pub local: Option<bool>,
    #[serde(deserialize_with = "copy_grants")]
    pub fleet_grants: Vec<FleetGrant>,
}

impl Copied {
    /// Whether the other computer said recently what its secret of this
    /// name is. Without that it may hold a different key under the name.
    pub fn reported(&self) -> bool {
        self.sync.is_some() || self.local == Some(true)
    }
}

/// The members a fleet-mode reply adds beside `secrets`, read only once
/// `mode` says the reply is in fleet mode.
#[derive(Deserialize)]
pub(super) struct Members {
    mode: Option<String>,
    catch_up: Option<Value>,
    ssh_keys: Option<Value>,
    other_computers: Option<Value>,
    shown_grants: Option<Value>,
    shown_grants_incomplete: Option<Value>,
}

impl Members {
    pub(super) fn decode(self) -> Result<Option<Fleet>, Failure> {
        match self.mode.as_deref() {
            None => return Ok(None),
            Some("fleet") => {}
            // Other modes are reserved: a reader that guessed at one could
            // show permissions that don't hold.
            Some(_) => return Err(Failure::Unreadable),
        }
        let caught_up = self
            .catch_up
            .as_ref()
            .and_then(|catch_up| catch_up.get("complete"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let list = |value: Option<Value>, what: &str| match value {
            None => Ok(None),
            Some(Value::Array(values)) => Ok(Some(values)),
            Some(_) => {
                crate::log_line!("secrets: {what} is not a list");
                Err(Failure::Unreadable)
            }
        };
        Ok(Some(Fleet {
            caught_up,
            ssh_keys: list(self.ssh_keys, "ssh_keys")?.map(|values| decode_rows(values, "ssh key")),
            other_computers: list(self.other_computers, "other_computers")?
                .map(|values| decode_rows(values, "computer")),
            reported: super::reported::decode(self.shown_grants),
            shown_grants_incomplete: self.shown_grants_incomplete == Some(Value::Bool(true)),
        }))
    }
}

/// The grants on a secret of this computer. A row in a state that only a
/// copy can be in is left out, as the vault never sends one.
pub(super) fn own_grants<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<FleetGrant>>, D::Error> {
    Ok(optional_grants(d)?.map(|grants| {
        grants
            .into_iter()
            .filter(|grant| {
                let own = grant.state != GrantState::Unconfirmed;
                if !own {
                    crate::log_line!(
                        "secrets: skipped own grant {} in a copy's state",
                        grant.grant_id
                    );
                }
                own
            })
            .collect()
    }))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum GrantPlace {
    /// A grant of this computer: on one of `secrets` or under `ssh_keys`.
    Own,
    /// A grant on a copy under `other_computers`.
    Copy,
}

fn optional_grants<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<FleetGrant>>, D::Error> {
    Ok(Option::<Vec<Value>>::deserialize(d)?
        .map(|values| decode_grants(values, "grant", GrantPlace::Own)))
}

fn copy_grants<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<FleetGrant>, D::Error> {
    Ok(decode_grants(
        Vec::<Value>::deserialize(d)?,
        "grant or copy",
        GrantPlace::Copy,
    ))
}

/// Grants of one `fleet_grants` list. The vault sends `removing` only as `true`
/// on another computer's copy that isn't `removed` yet. Any other value, a
/// grant of this computer, or a copy already `removed` logs a line and reads
/// the member as missing, never costing the grant or its neighbours.
fn decode_grants(values: Vec<Value>, what: &str, place: GrantPlace) -> Vec<FleetGrant> {
    values
        .into_iter()
        .filter_map(|mut value| {
            let removing = value
                .as_object_mut()
                .and_then(|object| object.remove("removing"));
            let id = ["grant_id", "computer", "name", "credential_id"]
                .iter()
                .find_map(|key| value.get(key).and_then(Value::as_str))
                .unwrap_or("?");
            let id = id.to_owned();
            let mut grant: FleetGrant = match serde_json::from_value(value) {
                Ok(grant) => grant,
                Err(error) => {
                    crate::log_line!("secrets: skipped {what} {id}: {error}");
                    return None;
                }
            };
            grant.removing = match removing {
                None => false,
                Some(Value::Bool(true))
                    if place == GrantPlace::Copy && grant.state != GrantState::Removed =>
                {
                    true
                }
                Some(other) => {
                    crate::log_line!(
                        "secrets: ignoring removing ({other}) on grant {id}: only true on a copy on another computer that is not removed is read"
                    );
                    false
                }
            };
            Some(grant)
        })
        .collect()
}

fn rows<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(decode_rows(Vec::<Value>::deserialize(d)?, "grant or copy"))
}

/// The rows of one list this app can read; each it can't is logged, with
/// its id where it has one, and left out.
fn decode_rows<T: DeserializeOwned>(values: Vec<Value>, what: &str) -> Vec<T> {
    values
        .into_iter()
        .filter_map(|value| match serde_json::from_value(value.clone()) {
            Ok(row) => Some(row),
            Err(error) => {
                let id = ["grant_id", "computer", "name", "credential_id"]
                    .iter()
                    .find_map(|key| value.get(key).and_then(Value::as_str))
                    .unwrap_or("?");
                crate::log_line!("secrets: skipped {what} {id}: {error}");
                None
            }
        })
        .collect()
}
