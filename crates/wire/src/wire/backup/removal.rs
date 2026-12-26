//! Finishing the removal of a computer from the account's backups: the
//! removal went through, but the backup keys haven't changed since and this
//! computer's engram can't change them by itself. `backup.computers` then
//! still has a row for the computer, with `keyChangeOwed`, and
//! `engram.revoke` for it makes the change (`engram-backup-app-v5`'s
//! `computers-key-change-needs-person`).

use serde::Deserialize;
use serde_json::json;

use super::{Op, Operation, Request};

/// Finishes removing `computer`, the id of its row. engram asks this
/// computer's check first, so the call waits as long as
/// [`super::checked_options`] says. A removal that has finished meanwhile is
/// refused, so one sent again after a lost answer changes nothing twice.
pub fn finish_removal(computer: &str) -> Request {
    (Op::BackupRevoke, json!({"devicePseudonym": computer}))
}

/// What a press on Finish removing… authorises.
pub fn finish_removal_operation(computer: &str) -> Operation {
    Operation {
        kind: Op::BackupRevoke.name(),
        target: computer.into(),
        choice: String::new(),
    }
}

/// engram's answer once the removal is recorded and the keys have changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Finished {
    pub revoked: bool,
}
