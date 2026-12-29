//! Changing a login on the computer that keeps it, from a computer that
//! only has a copy (`manage.*`). The Credential Vault there makes the change
//! once the person confirmed it on the computer that asked.
//!
//! What a change is based on is that vault's own row, never the copy. The
//! copy can be behind, and its `incarnation`, a vault's mark for the one
//! saving of a login that a row stands for, is another one.

use serde::Deserialize;
use serde_json::{Value, json};

use super::Connector;
use crate::wire::conn::PairedError;
use crate::wire::sync::Item;
use crate::wire::vault_cards::ConfirmationRefusal;
use crate::wire::{Op, Request, request, result_or_bare};

/// A change of one login on the computer that keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    SignOut,
    TurnOn,
    Remove,
    /// None lets the vault find the plan again.
    SetPlan(Option<String>),
    ClearCondition,
}

impl Change {
    pub fn op(&self) -> Op {
        match self {
            Self::SignOut => Op::VaultManageLogout,
            Self::TurnOn => Op::VaultManageReactivate,
            Self::Remove => Op::VaultManageRemove,
            Self::SetPlan(_) => Op::VaultManageSetPlan,
            Self::ClearCondition => Op::VaultManageClearCondition,
        }
    }
}

/// One change with everything its request names, taken from the row that the
/// vault keeping the login gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub change: Change,
    pub id: String,
    pub incarnation: String,
    /// The reviewed versions of a name that sync carries. Only the changes
    /// that travel with the key take them, and only for a row with `sync`.
    pub items: Option<Vec<Item>>,
}

impl Order {
    /// `change` for the login that its own vault lists under `id`, as the
    /// saving of it that `incarnation` marks. `versions` is what that row's
    /// `sync` lists, if it has one.
    pub fn new(change: Change, id: &str, incarnation: &str, versions: Option<Vec<Item>>) -> Self {
        let travels = matches!(change, Change::Remove | Change::SetPlan(_));
        Self {
            change,
            id: id.to_owned(),
            incarnation: incarnation.to_owned(),
            items: versions.filter(|_| travels),
        }
    }

    pub fn request(&self) -> Request {
        let name = match self.change {
            Change::SetPlan(_) | Change::ClearCondition => "credential_id",
            Change::SignOut | Change::TurnOn | Change::Remove => "id",
        };
        let mut params = json!({name: self.id, "incarnation": self.incarnation});
        if let Change::SetPlan(tier) = &self.change {
            // Unlike `admin.set_plan`, the vault takes a request without the
            // member for a malformed one: null drops the person's plan.
            params["plan_tier"] = json!(tier);
        }
        if let Some(items) = &self.items {
            params["items"] = json!(items);
        }
        request(self.change.op(), &params)
    }
}

/// The login as its vault lists it, read over the link to that computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeRead {
    Kept(Box<Connector>),
    /// That vault keeps no such login (any more).
    Gone,
    /// That computer doesn't take changes from this app: its services are too
    /// old, or don't share them.
    NotServed,
    /// The computer doesn't know this app as paired any more.
    NotPaired,
    Failed,
}

/// Reads the answer to `connectors.list` about the login `id`. Only a row
/// that the vault keeps itself counts, never a copy it has.
///
/// A link doesn't say what a vault declares, so the rows themselves tell
/// whether it takes changes from a desktop app: only such a vault gives a
/// desktop's route the `permission_labels` of each row.
pub fn home_read(reply: Result<&[u8], &PairedError>, id: &str) -> HomeRead {
    let op = Op::ConnectorsList.name();
    let bytes = match reply {
        Ok(bytes) => bytes,
        Err(error) if not_shared(error) => return HomeRead::NotServed,
        Err(error) => {
            crate::log_line!("vault: {op} on another computer: {error:?}");
            return HomeRead::Failed;
        }
    };
    let Ok(result) = result_or_bare(bytes) else {
        crate::log_line!("vault: {op} on another computer: unreadable");
        return HomeRead::Failed;
    };
    if let Some(error) = result.get("error") {
        let code = error["code"].as_str().unwrap_or("none");
        crate::log_line!("vault: {op} on another computer refused: {code}");
        return match code {
            "phone_not_registered" => HomeRead::NotPaired,
            _ if error["class"] == "permanent" => HomeRead::NotServed,
            _ => HomeRead::Failed,
        };
    }
    let Some(rows) = result["rows"].as_array() else {
        crate::log_line!("vault: {op} on another computer: no rows");
        return HomeRead::Failed;
    };
    let labelled = |row: &Value| row["permission_labels"].is_array();
    let own = rows
        .iter()
        .find(|row| row["id"] == id && row["home_computer"].is_null());
    match own {
        Some(row) if labelled(row) => match Connector::deserialize(row) {
            Ok(row) => HomeRead::Kept(Box::new(row)),
            Err(_) => {
                crate::log_line!("vault: {op} on another computer: unreadable row {id:?}");
                HomeRead::Failed
            }
        },
        None if rows.is_empty() || rows.iter().any(labelled) => HomeRead::Gone,
        _ => HomeRead::NotServed,
    }
}

/// What became of a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The vault made it, or the login was so already.
    Done,
    Refused(Refusal),
    /// The computer doesn't share the change with this app. Nothing was made.
    NotShared,
    /// Nothing left this computer.
    NotSent,
    /// Whether it was made is unknown: only a read says.
    Unknown,
}

/// Why the vault that keeps the login left it as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The person wasn't asked, or didn't confirm. The vault has a sentence
    /// for the two ordinary reasons that nobody could be asked.
    Check(ConfirmationRefusal, Option<String>),
    /// The login isn't as the request named it any more.
    Changed,
    /// Sync is off there, or hasn't started, and the change would travel by it.
    Sync {
        reason: Option<String>,
        message: Option<String>,
    },
    NotPaired,
    /// The login is a copy there, too: another computer keeps it.
    KeptElsewhere,
    Other,
}

fn not_shared(error: &PairedError) -> bool {
    match error {
        PairedError::OperationNotShared => true,
        PairedError::Refused { code, .. } => code == "fed_not_exposed",
        PairedError::Failed(_) | PairedError::NotSent(_) => false,
    }
}

/// Reads the answer to `change`.
pub fn answer(change: &Change, reply: Result<&[u8], &PairedError>) -> Answer {
    let op = change.op().name();
    let bytes = match reply {
        Ok(bytes) => bytes,
        Err(error) => {
            crate::log_line!("vault: {op} on another computer: {error:?}");
            return match error {
                error if not_shared(error) => Answer::NotShared,
                PairedError::NotSent(_) => Answer::NotSent,
                PairedError::Refused { .. } => Answer::Refused(Refusal::Other),
                _ => Answer::Unknown,
            };
        }
    };
    let Ok(result) = result_or_bare(bytes) else {
        crate::log_line!("vault: {op} on another computer: unreadable");
        return Answer::Unknown;
    };
    if let Some(error) = result.get("error") {
        return Answer::Refused(refusal(op, error));
    }
    let done = match change {
        Change::Remove => result["removed"] == true,
        Change::SignOut | Change::TurnOn => result["state_changed"].is_boolean(),
        Change::ClearCondition => result["cleared"].is_boolean(),
        Change::SetPlan(tier) => {
            result.is_object() && result["plan_tier"].as_str() == tier.as_deref()
        }
    };
    if done {
        Answer::Done
    } else {
        crate::log_line!("vault: {op} on another computer: unreadable");
        Answer::Unknown
    }
}

fn refusal(op: &str, error: &Value) -> Refusal {
    let code = error["code"].as_str().unwrap_or("none");
    let reason = error["reason"].as_str();
    crate::log_line!(
        "vault: {op} on another computer refused: {code} ({})",
        reason.unwrap_or("no reason")
    );
    // A reason this app doesn't know counts like none.
    let check = |reason: Option<&str>, without: ConfirmationRefusal| {
        let retry = error["retry_after_ms"].as_u64();
        reason
            .and_then(|reason| ConfirmationRefusal::computer_check(code, reason, retry))
            .unwrap_or(without)
    };
    match code {
        "approval_declined" => {
            let without = ConfirmationRefusal::Declined {
                reason: "caller_cancelled",
                retry_after_ms: None,
            };
            Refusal::Check(check(reason, without), None)
        }
        "approval_unavailable" => {
            let without = ConfirmationRefusal::Unavailable {
                reason: "provider_error",
            };
            Refusal::Check(check(reason, without), message(error))
        }
        "row_changed" | "not_found" | "statement_outdated" => Refusal::Changed,
        "sync_not_ready" => Refusal::Sync {
            reason: reason.map(str::to_owned),
            message: message(error),
        },
        "phone_not_registered" => Refusal::NotPaired,
        "manage_home_elsewhere" => Refusal::KeptElsewhere,
        _ => Refusal::Other,
    }
}

/// The longest sentence of another computer's vault that is shown.
const LONGEST_MESSAGE: usize = 300;

/// The refusal's sentence for the person: one line, or none.
fn message(error: &Value) -> Option<String> {
    let message = error["message"].as_str()?.trim();
    (!message.is_empty()
        && message.chars().count() <= LONGEST_MESSAGE
        && !message.chars().any(char::is_control))
    .then(|| message.to_owned())
}

#[cfg(test)]
mod tests;
