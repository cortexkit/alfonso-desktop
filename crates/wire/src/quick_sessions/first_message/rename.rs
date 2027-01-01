use std::collections::BTreeMap;

use super::super::{Generation, OwnerKey, RowKey, Sessions};
use super::DeleteState;
use crate::wire::quick_chat::QuickChatKey;
use crate::wire::quick_sessions::{self as wire, Failure, RefusalCode, Request, Row};
use subc_client_rs::CallError;

#[derive(Debug)]
pub struct RenameTicket {
    row: RowKey,
    generation: Generation,
    number: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameFailure {
    BeingDeleted,
    InvalidTitle,
    NoSession,
    Refused,
    NotSaved,
    NotChecked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameState {
    Sending,
    Reading,
    Failed(RenameFailure),
}

impl RenameState {
    pub fn pending(self) -> bool {
        matches!(self, Self::Sending | Self::Reading)
    }
}

#[derive(Debug)]
pub struct Rename {
    /// What was sent, including `None` for restoring the automatic title.
    pub title: Option<String>,
    pub state: RenameState,
    key: String,
    number: u64,
    /// A page must have been requested after the answer was lost, not just
    /// arrived after it. Another write's receipt is not a read of the row.
    after: u64,
    retry: bool,
}

impl Rename {
    pub fn number(&self) -> u64 {
        self.number
    }
}

#[derive(Debug, Default)]
pub(super) struct Renames(BTreeMap<RowKey, Rename>);

impl Renames {
    pub(super) fn retire(&mut self, row: &RowKey) {
        self.0.remove(row);
    }

    /// Reconcile an unanswered request by reading on the replacement link.
    pub(super) fn withdraw(&mut self, owner: &OwnerKey, after: u64) {
        for (row, rename) in &mut self.0 {
            if &row.owner == owner && rename.state.pending() {
                rename.after = after;
                rename.retry = true;
                rename.state = RenameState::Failed(RenameFailure::NotChecked);
            }
        }
    }
}

impl Sessions {
    pub fn rename_changes(&self) -> impl Iterator<Item = (&RowKey, &Rename)> {
        self.writes.renames.0.iter()
    }

    pub fn rename_change(&self, row: &RowKey) -> Option<&Rename> {
        self.writes.renames.0.get(row)
    }

    pub fn can_rename(&self, row: &RowKey, chat: &QuickChatKey) -> bool {
        self.proves(row, chat)
            && !matches!(
                self.delete_state(row),
                Some(DeleteState::Sending | DeleteState::Continues)
            )
            && self
                .rename_change(row)
                .is_none_or(|rename| !rename.state.pending())
    }

    /// Only a new save can send. An unanswered save keeps its key if the
    /// next save asks for exactly the same title on the same row.
    pub fn press_rename(
        &mut self,
        row: &RowKey,
        chat: &QuickChatKey,
        title: Option<String>,
        new_key: String,
    ) -> Option<(RenameTicket, Request)> {
        let generation = self.usable_generation(&row.owner)?;
        if !self.can_rename(row, chat) {
            return None;
        }
        let key = self
            .rename_change(row)
            .filter(|was| was.retry && was.title == title)
            .map_or(new_key, |was| was.key.clone());
        let number = self.issue();
        let ticket = RenameTicket {
            row: row.clone(),
            generation,
            number,
        };
        let request = wire::rename(&row.id, title.as_deref(), &key);
        self.writes.renames.0.insert(
            row.clone(),
            Rename {
                title,
                state: RenameState::Sending,
                key,
                number,
                after: number,
                retry: false,
            },
        );
        Some((ticket, request))
    }

    /// A receipt for this row can update only the title. If the result is
    /// uncertain, read the row again without sending the request a second time.
    pub fn rename_reply(&mut self, ticket: &RenameTicket, call: Result<&[u8], &CallError>) -> bool {
        let row = &ticket.row;
        if self.usable_generation(&row.owner) != Some(ticket.generation)
            || self.rename_change(row).is_none_or(|rename| {
                rename.number != ticket.number || rename.state != RenameState::Sending
            })
        {
            return false;
        }
        let reply = wire::rename_outcome(call);
        match reply {
            Ok(receipt) if receipt.id == row.id && receipt.computer.id == row.owner.as_str() => {
                let saved = self
                    .rename_change(row)
                    .is_some_and(|rename| matches_title(&receipt, rename.title.as_deref()));
                if self.observe_rename(&row.owner, receipt) {
                    if saved {
                        self.writes.renames.retire(row);
                    } else if let Some(rename) = self.writes.renames.0.get_mut(row) {
                        // A replay reports the current title, not a copy of
                        // its first receipt. A new attempt needs a new key.
                        rename.state = RenameState::Failed(RenameFailure::NotSaved);
                    }
                    return true;
                }
            }
            Err(Failure::Refused(refusal)) => {
                let failure = match refusal.code {
                    RefusalCode::SessionDeleteWaiting => RenameFailure::BeingDeleted,
                    RefusalCode::InvalidParams => RenameFailure::InvalidTitle,
                    RefusalCode::SessionUnknown => {
                        self.refresh_rows(&row.owner);
                        RenameFailure::NoSession
                    }
                    _ => RenameFailure::Refused,
                };
                if let Some(rename) = self.writes.renames.0.get_mut(row) {
                    rename.state = RenameState::Failed(failure);
                }
                return true;
            }
            _ => {}
        }
        let after = self.issue();
        let reading = self.refresh_rows(&row.owner);
        if let Some(rename) = self.writes.renames.0.get_mut(row) {
            rename.after = after;
            rename.retry = true;
            rename.state = if reading {
                RenameState::Reading
            } else {
                RenameState::Failed(RenameFailure::NotChecked)
            };
        }
        true
    }

    pub(in super::super) fn settle_renames(&mut self, owner: &OwnerKey) {
        let reading: Vec<RowKey> = self
            .writes
            .renames
            .0
            .iter()
            .filter(|(row, change)| &row.owner == owner && change.retry)
            .map(|(row, _)| row.clone())
            .collect();
        for row in reading {
            let change = &self.writes.renames.0[&row];
            let failure = if self.row_listed_since(&row, change.after) {
                if self
                    .row(&row)
                    .is_some_and(|known| matches_title(known, change.title.as_deref()))
                {
                    self.writes.renames.retire(&row);
                    continue;
                }
                RenameFailure::NotSaved
            } else if change.state != RenameState::Reading || self.reads_rows(owner) {
                continue;
            } else {
                RenameFailure::NotChecked
            };
            if let Some(rename) = self.writes.renames.0.get_mut(&row) {
                rename.state = RenameState::Failed(failure);
            }
        }
    }
}

fn matches_title(row: &Row, title: Option<&str>) -> bool {
    match title {
        Some(title) => {
            row.title_by.as_deref() == Some("person") && row.title.as_deref() == Some(title)
        }
        None => row.title_by.as_deref() != Some("person"),
    }
}
