use std::collections::BTreeSet;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::{Connector, ConnectorUpdate, FactNeed, Tools, Unrecorded, present};

/// One change in what a plugin can reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessRow {
    Listed(AccessChange),
    /// The service an update connects a plugin to for the first time, as
    /// complete as the plugin's own connector.
    AddedConnector {
        after: Connector,
    },
    RemovedConnector {
        before: PreviousConnector,
    },
    /// A sign-in the new version needs and the installed one didn't.
    AddedSignIn {
        after: FactNeed,
    },
    /// One sign-in the new version needs in place of another, such as a
    /// service's own sign-in replaced by one bound to the server's address.
    ChangedSignIn {
        before: FactNeed,
        after: FactNeed,
    },
    RemovedSignIn {
        before: FactNeed,
    },
    /// Where the list of the plugin's tools comes from changes: the
    /// package's reviewed list, or the server's once connected.
    ChangedTools {
        before: Tools,
        after: Tools,
    },
    AddedAction {
        id: String,
        after: ActionAccess,
    },
    ChangedAction {
        id: String,
        before: ActionAccess,
        after: ActionAccess,
        also_changed: Vec<ActionChange>,
    },
    RemovedAction {
        id: String,
        before: ActionAccess,
    },
    /// A row of a shape no recording shows, kept whole. A review with one
    /// can't be approved.
    Unrecognized(Unrecorded),
}

/// A change to the plugin's address, with both addresses as the service names them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessChange {
    pub label: String,
    pub before: String,
    pub after: String,
    pub change: String,
}

/// The service removed by an update. Removed permissions, if any, are listed
/// separately by the update rather than on the previous connector.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviousConnector {
    pub name: String,
    pub url: String,
    pub tools: Tools,
    #[serde(default, deserialize_with = "present")]
    pub reads: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    pub writes: Option<u64>,
}

impl PreviousConnector {
    fn counted(&self) -> bool {
        match &self.tools {
            Tools::Reviewed => self.reads.is_some() && self.writes.is_some(),
            Tools::FromServer => self.reads.is_none() && self.writes.is_none(),
            Tools::Unrecognized(_) => false,
        }
    }
}

/// What an action can do in one version of the plugin.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionAccess {
    pub risk: ActionRisk,
    pub ask_first: bool,
    pub targets: Vec<ActionTarget>,
    #[serde(default, deserialize_with = "present")]
    pub title: Option<String>,
    // The service only sends a flag when it applies. Explicit false or null
    // is not a recorded state and must not silently erase a warning.
    #[serde(default, deserialize_with = "flag")]
    pub email_send: bool,
    #[serde(default, deserialize_with = "flag")]
    pub unavailable: bool,
    #[serde(default, deserialize_with = "flag")]
    pub returns_credentials: bool,
    #[serde(default, deserialize_with = "flag")]
    pub limited_inputs: bool,
}

fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    match bool::deserialize(deserializer)? {
        true => Ok(true),
        false => Err(serde::de::Error::custom("a listed tool flag must be true")),
    }
}

/// Changes outside the displayed tool state, in wire sort order. An unknown
/// reason is not `other`: it may need a warning this app cannot show.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ActionChange {
    Destinations,
    Inputs,
    Other,
    Preview,
    RiskSource,
    Wording,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionRisk {
    Read,
    Write,
    Destructive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ActionTarget {
    #[serde(rename = "email")]
    Email,
    #[serde(rename = "web.host")]
    WebHost,
}

#[derive(Deserialize)]
enum Removal {
    #[serde(rename = "removed")]
    Removed,
}

#[derive(Deserialize)]
enum Addition {
    #[serde(rename = "added")]
    Added,
}

#[derive(Deserialize)]
enum Changing {
    #[serde(rename = "changed")]
    Changed,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemovedRow<T> {
    #[serde(rename = "change")]
    _change: Removal,
    #[serde(rename = "label")]
    _label: String,
    before: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddedRow<T> {
    #[serde(rename = "change")]
    _change: Addition,
    #[serde(rename = "label")]
    _label: String,
    after: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangedRow<T> {
    #[serde(rename = "change")]
    _change: Changing,
    #[serde(rename = "label")]
    _label: String,
    before: T,
    after: T,
}

/// Whether every named side of `value` is an object. A derived struct also
/// reads from a JSON array, so a side given as a list must be refused
/// before it could be read as one.
fn objects(value: &Value, sides: &[&str]) -> bool {
    sides
        .iter()
        .all(|side| value.get(side).is_some_and(Value::is_object))
}

impl<'de> Deserialize<'de> for AccessRow {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(Self::recorded(&value).unwrap_or_else(|| Self::Unrecognized(Unrecorded(value))))
    }
}

impl AccessRow {
    fn recorded(value: &Value) -> Option<Self> {
        // A reserved label names a setting, never an action, even when the
        // setting's before value has the shape of an action.
        let label = value.get("label")?.as_str()?;
        let change = value.get("change")?.as_str()?;
        match (label, change) {
            ("url", "changed") => AccessChange::deserialize(value).ok().map(Self::Listed),
            ("tools", "changed") => {
                let row = ChangedRow::<Tools>::deserialize(value).ok()?;
                // Only the two sources the recordings show, and a real move
                // from one to the other.
                match (&row.before, &row.after) {
                    (Tools::Reviewed, Tools::FromServer) | (Tools::FromServer, Tools::Reviewed) => {
                        Some(Self::ChangedTools {
                            before: row.before,
                            after: row.after,
                        })
                    }
                    _ => None,
                }
            }
            ("url" | "tools" | "", _) => None,
            ("connector", "added") if objects(value, &["after"]) => {
                let row = AddedRow::<Connector>::deserialize(value).ok()?;
                row.after
                    .counted()
                    .then_some(Self::AddedConnector { after: row.after })
            }
            ("connector", "removed") if objects(value, &["before"]) => {
                let row = RemovedRow::<PreviousConnector>::deserialize(value).ok()?;
                row.before
                    .counted()
                    .then_some(Self::RemovedConnector { before: row.before })
            }
            ("sign_in", "added") if objects(value, &["after"]) => {
                let row = AddedRow::<FactNeed>::deserialize(value).ok()?;
                Some(Self::AddedSignIn { after: row.after })
            }
            ("sign_in", "changed") if objects(value, &["before", "after"]) => {
                let row = ChangedRow::<FactNeed>::deserialize(value).ok()?;
                Some(Self::ChangedSignIn {
                    before: row.before,
                    after: row.after,
                })
            }
            ("sign_in", "removed") if objects(value, &["before"]) => {
                let row = RemovedRow::<FactNeed>::deserialize(value).ok()?;
                Some(Self::RemovedSignIn { before: row.before })
            }
            ("connector" | "sign_in", _) => None,
            _ => Self::action(value, label, change),
        }
    }

    fn action(value: &Value, label: &str, change: &str) -> Option<Self> {
        // Besides label and change, require exactly the sides named by the
        // change. An unexpected side, even null, must not be hidden.
        let fields = value.as_object()?.len();
        let side = |key: &str| {
            let access = value.get(key).filter(|side| side.is_object())?;
            let side = ActionAccess::deserialize(access).ok()?;
            // Send once and email rules check the recipients. A mail action
            // cannot also declare generic targets or be unavailable.
            if side.email_send
                && (!side.ask_first
                    || side.risk == ActionRisk::Read
                    || side.unavailable
                    || !side.targets.is_empty())
            {
                return None;
            }
            Some(side)
        };
        let id = label.to_owned();
        match (change, fields) {
            ("added", 3) => Some(Self::AddedAction {
                id,
                after: side("after")?,
            }),
            ("removed", 3) => Some(Self::RemovedAction {
                id,
                before: side("before")?,
            }),
            ("changed", 4 | 5) => {
                let also_changed = match (fields, value.get("also_changed")) {
                    (4, None) => Vec::new(),
                    (5, Some(reasons)) => {
                        if !reasons.as_array()?.iter().all(Value::is_string) {
                            return None;
                        }
                        let reasons = Vec::<ActionChange>::deserialize(reasons).ok()?;
                        if reasons.is_empty() || !reasons.windows(2).all(|pair| pair[0] < pair[1]) {
                            return None;
                        }
                        reasons
                    }
                    _ => return None,
                };
                Some(Self::ChangedAction {
                    id,
                    before: side("before")?,
                    after: side("after")?,
                    also_changed,
                })
            }
            _ => None,
        }
    }
}

pub(super) fn check_rows(
    update: &ConnectorUpdate,
    has_connector: bool,
    current_needs: &[FactNeed],
) -> Result<(), &'static str> {
    let mut connector_removed = false;
    let mut connector_added = false;
    let mut tools_changed = false;
    let mut sign_ins = BTreeSet::new();
    let mut actions = BTreeSet::new();
    let key = |need: &FactNeed| (need.provider.clone(), need.resource.clone());
    for row in &update.rows {
        match row {
            // Removing an action can preserve access. Adding or changing
            // one never does, even when only the input requirements change.
            AccessRow::AddedAction { .. } | AccessRow::ChangedAction { .. }
                if update.keeps_access =>
            {
                return Err("a new or changed action cannot keep access");
            }
            AccessRow::RemovedConnector { .. } => {
                if has_connector || connector_removed {
                    return Err("a removed connector cannot still be present or be removed twice");
                }
                connector_removed = true;
            }
            AccessRow::AddedConnector { .. } => {
                if !has_connector || connector_added {
                    return Err("an added connector must be present and be added once");
                }
                connector_added = true;
            }
            AccessRow::ChangedTools { .. } => {
                if tools_changed {
                    return Err("an update cannot change where its tools come from twice");
                }
                tools_changed = true;
            }
            // Each sign-in appears in one row at most, on either side.
            AccessRow::RemovedSignIn { before } => {
                if current_needs.contains(before) || !sign_ins.insert(key(before)) {
                    return Err("a removed sign-in cannot still be present or be removed twice");
                }
            }
            AccessRow::AddedSignIn { after } => {
                if !current_needs.contains(after) || !sign_ins.insert(key(after)) {
                    return Err("an added sign-in must be needed now and be added once");
                }
            }
            AccessRow::ChangedSignIn { before, after } => {
                // Changing the sign-in method alone keeps the same provider
                // and resource. It still occupies exactly one row.
                if !current_needs.contains(after)
                    || !sign_ins.insert(key(after))
                    || (before != after
                        && (current_needs.contains(before) || !sign_ins.insert(key(before))))
                {
                    return Err("a changed sign-in must agree with the new version and occur once");
                }
            }
            AccessRow::AddedAction { id, .. }
            | AccessRow::ChangedAction { id, .. }
            | AccessRow::RemovedAction { id, .. }
                if !actions.insert(id) =>
            {
                return Err("an update cannot change the same action twice");
            }
            _ => {}
        }
    }
    Ok(())
}
