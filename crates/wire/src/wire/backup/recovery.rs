//! What seals the account's recovery copy, moving it to the vault's recovery
//! key (`engram.recovery_move`), and the account's credit, as
//! `backup.overview` and its watch carry them since engram's
//! `engram-backup-app-v5` samples.
//!
//! The recovery copy is the copy of the backup keys that a new computer
//! opens to recover the backups. engram once sealed it with a Backup and
//! Restore code of its own; it now seals it with the vault's recovery key,
//! so the key's 24 words recover everything. An account made before that
//! keeps the old seal until the person moves it, once, with this computer's
//! check.

use serde::Deserialize;
use serde_json::json;

use super::Request;
use crate::{gate::Operation, wire::Op};

/// `recoveryKey`: whether the vault's recovery key seals the recovery copy.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RecoveryKey {
    /// False while the old Backup and Restore code still seals the copy, and
    /// on a computer that backs up only to itself.
    pub set: bool,
    /// The recovery key's id, which engram sends as `null` while `set` is
    /// false; a reply that leaves it out reads the same.
    #[serde(default)]
    pub id: Option<String>,
}

/// `recoveryMove`: whether an account still sealed with the old code can be
/// moved to the vault's recovery key.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryMove {
    pub state: MoveState,
    /// The computers the move waits for, by name, while `state` is
    /// `waiting`; `None` for one whose name engram can't read. engram sends
    /// an empty list in the other states, and a reply that leaves the
    /// member out is read as naming nobody.
    #[serde(default)]
    pub waiting_for: Vec<Option<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveState {
    /// Every computer can read the moved copy: the move can be made.
    Ready,
    /// Another computer must update first.
    Waiting,
    /// The person cancelled this computer's check for the move. It can be
    /// made again.
    Declined,
    /// A state this app doesn't know.
    #[serde(other)]
    Unknown,
}

/// `credit`: how the account pays for cloud backup.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    pub mode: CreditMode,
    pub state: CreditState,
    /// When the account ran out of credit; `null` while it has credit.
    #[serde(default)]
    pub since_ms: Option<i64>,
    /// When the cloud deletes the backups unless credit is added; `null`
    /// while the account has credit.
    #[serde(default)]
    pub delete_after_ms: Option<i64>,
    /// When the cloud deleted them; engram sends this only once it has.
    #[serde(default)]
    pub deleted_for_credit_at_ms: Option<i64>,
    /// engram sends `neverFunded: true` only for an account out of credit
    /// that never had any, and leaves it out otherwise.
    #[serde(default)]
    pub never_funded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditMode {
    NotBilled,
    Prepaid,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditState {
    Ok,
    OutOfCredit,
    #[serde(other)]
    Unknown,
}

/// Moves the recovery copy to the vault's recovery key. engram asks this
/// computer's check first, so the call waits as long as
/// [`super::checked_options`] says. It takes no request key: an account
/// already moved, by this computer or another, answers `moved: true`
/// without asking again, so a move sent again after a lost answer moves
/// nothing twice.
pub fn recovery_move() -> Request {
    (Op::BackupRecoveryMove, json!({}))
}

/// What a press on Move to my recovery key… authorises.
pub fn recovery_move_operation() -> Operation {
    Operation {
        kind: Op::BackupRecoveryMove.name(),
        target: "recovery key".into(),
        choice: String::new(),
    }
}

/// `engram.recovery_move` answers `{moved: true}` once the copy is sealed
/// with the vault's recovery key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Moved {
    pub moved: bool,
}
