//! Who can approve permission requests on this computer, and the decisions
//! the local service lets the person make for each entry.

use std::collections::{HashMap, HashSet};

use crate::clock::Zone;
use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::approvers::{ApproverList, ApproverRow, Decision, Failure};

pub const UNREAD: &str = "Couldn’t read which devices may approve.";
pub const CHANGED: &str = "The list changed. Look again before you answer.";
pub const VERIFYING: &str = "Verify it’s you to allow it";
pub const NOT_VERIFIED: &str = "Not allowed yet: you weren’t verified.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Phone,
    Computer,
    Vault,
    Other,
}

impl Kind {
    fn of(row: &ApproverRow) -> Self {
        match row.device.kind.as_deref() {
            Some("phone") => Self::Phone,
            Some("computer") => Self::Computer,
            Some("vault") => Self::Vault,
            _ => Self::Other,
        }
    }
}

fn name(row: &ApproverRow) -> &str {
    row.device
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(match Kind::of(row) {
            Kind::Phone => "A phone",
            Kind::Computer => "A computer",
            _ => "A device",
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Allow,
    DontAllow,
    Remove,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Allow => "Allow",
            Self::DontAllow => "Don’t allow",
            Self::Remove => "Remove",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::DontAllow => "deny",
            Self::Remove => "remove",
        }
    }

    fn offered(row: &ApproverRow) -> &'static [Self] {
        if Kind::of(row) == Kind::Vault {
            return &[];
        }
        if row.this_computer {
            return match row.state.as_str() {
                "waiting" | "removed" => &[Self::Allow],
                _ => &[],
            };
        }
        match row.state.as_str() {
            "waiting" => &[Self::Allow, Self::DontAllow],
            "taken" => &[Self::Remove],
            "removed" => &[Self::Allow],
            _ => &[],
        }
    }
}

/// A button as drawn, including the list revision the service is to check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    pub epoch: u64,
    pub decision: Decision,
    pub action: Action,
    this_computer: bool,
}

impl Press {
    pub fn operation(&self) -> Operation {
        Operation {
            kind: Op::ApproverDecide.name(),
            target: self.decision.id.clone(),
            choice: format!("{}:{}", self.action.key(), self.decision.revision),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub line: String,
    pub actions: Vec<Press>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    pub status: OwnStatus,
    pub allow: Option<Press>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnStatus {
    Waiting,
    Removed,
    Verifying,
    NotVerified,
}

#[derive(Debug, PartialEq, Eq)]
enum Notice {
    NotVerified(String),
    Failed(Failure),
}

#[derive(Default)]
pub struct List {
    epoch: Option<u64>,
    list: Option<ApproverList>,
    failed: bool,
    notice: Option<Notice>,
    refresh: bool,
    reading: Option<u64>,
    sequence: u64,
    after_answer: bool,
    deciding: Option<Press>,
}

impl List {
    pub fn offer(&mut self, epoch: Option<u64>) -> bool {
        if self.epoch == epoch {
            return false;
        }
        *self = Self {
            epoch,
            refresh: epoch.is_some(),
            sequence: self.sequence,
            ..Self::default()
        };
        true
    }

    pub fn unread(&self) -> bool {
        self.failed
    }

    pub fn can_check_again(&self) -> bool {
        self.failed && self.reading.is_none()
    }

    pub fn message(&self) -> Option<&'static str> {
        let Some(Notice::Failed(failure)) = self.notice else {
            return None;
        };
        match failure {
            Failure::OldRevision => Some(CHANGED),
            Failure::MissingDevice => Some("That device is no longer in the list."),
            Failure::ThisComputer => Some("You can’t remove this computer from the list."),
            Failure::VaultKey => Some("That device can’t approve: its key is held by the vault."),
            Failure::Refused => Some("This computer refused the change."),
            Failure::LostAnswer => None,
        }
    }

    pub fn name(&self, id: &str) -> Option<&str> {
        self.entry(id).map(name)
    }

    pub fn request_read(&mut self) {
        self.refresh = true;
    }

    pub fn read_due(&self, visible: bool) -> Option<u64> {
        ((self.after_answer || (visible && self.refresh))
            && self.reading.is_none()
            && self.deciding.is_none())
        .then_some(self.epoch)
        .flatten()
    }

    pub fn reading(&mut self) -> u64 {
        self.sequence = self.sequence.wrapping_add(1);
        self.reading = Some(self.sequence);
        self.refresh = false;
        self.sequence
    }

    pub fn read(&mut self, epoch: u64, serial: u64, reply: Result<ApproverList, Failure>) -> bool {
        if self.epoch != Some(epoch) || self.reading != Some(serial) {
            return false;
        }
        self.reading = None;
        let changed = self.failed || std::mem::take(&mut self.after_answer);
        match reply {
            Ok(list) => {
                self.failed = false;
                self.replace(list) || changed
            }
            Err(_) => {
                self.failed = true;
                true
            }
        }
    }

    fn replace(&mut self, list: ApproverList) -> bool {
        let changed = self
            .list
            .as_ref()
            .is_none_or(|held| held.revision != list.revision || held.keys != list.keys);
        if let Some(Notice::NotVerified(id)) = &self.notice
            && !list
                .keys
                .iter()
                .any(|row| row.id == *id && matches!(row.state.as_str(), "waiting" | "removed"))
        {
            self.notice = None;
        }
        self.list = Some(list);
        changed
    }

    pub fn permits(&self, press: &Press) -> bool {
        let Some(row) = self.entry(&press.decision.id) else {
            return false;
        };
        Action::offered(row).contains(&press.action)
            && self.press(row, press.action).as_ref() == Some(press)
    }

    /// Only the registered fingerprint identifies this copy's entry. A second
    /// copy on the same computer may have a different key in the same list.
    pub fn own(&self, fingerprint: &str) -> Option<Own> {
        if fingerprint.len() != 64
            || !fingerprint
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        let row = self.entry(fingerprint).filter(|row| row.this_computer)?;
        if !Action::offered(row).contains(&Action::Allow) {
            return None;
        }
        let status = if self.verifying(row) {
            OwnStatus::Verifying
        } else if self.not_verified(row) {
            OwnStatus::NotVerified
        } else if row.state == "waiting" {
            OwnStatus::Waiting
        } else {
            OwnStatus::Removed
        };
        Some(Own {
            status,
            allow: self.press(row, Action::Allow),
        })
    }

    pub fn deciding(&mut self, press: Press) {
        // A passive refresh leaves the current controls in place, including the
        // focus a screen reader is returning to. Its reply cannot resolve the decision.
        self.reading = None;
        self.notice = None;
        self.deciding = Some(press);
    }

    pub fn decided(&mut self, press: &Press, reply: Result<ApproverList, Failure>) -> bool {
        if self.deciding.as_ref() != Some(press) {
            return false;
        }
        self.deciding = None;
        self.after_answer = true;
        match reply {
            Ok(list) => {
                let id = &press.decision.id;
                if press.decision.allow
                    && list.keys.iter().any(|row| {
                        row.id == *id && matches!(row.state.as_str(), "waiting" | "removed")
                    })
                {
                    self.notice = Some(Notice::NotVerified(id.clone()));
                }
                self.replace(list);
            }
            Err(failure) => self.notice = Some(Notice::Failed(failure)),
        }
        true
    }

    fn entry(&self, id: &str) -> Option<&ApproverRow> {
        let mut rows = self.list.as_ref()?.keys.iter().filter(|row| row.id == id);
        let row = rows.next()?;
        rows.next().is_none().then_some(row)
    }

    fn press(&self, row: &ApproverRow, action: Action) -> Option<Press> {
        if self.failed || self.after_answer || self.deciding.is_some() {
            return None;
        }
        let revision = &self.list.as_ref()?.revision;
        if row.id.is_empty() || revision.is_empty() {
            return None;
        }
        Some(Press {
            epoch: self.epoch?,
            decision: Decision {
                id: row.id.clone(),
                allow: action == Action::Allow,
                revision: revision.clone(),
            },
            action,
            this_computer: row.this_computer,
        })
    }

    fn verifying(&self, row: &ApproverRow) -> bool {
        self.deciding
            .as_ref()
            .is_some_and(|press| press.decision.id == row.id && press.decision.allow)
    }

    fn not_verified(&self, row: &ApproverRow) -> bool {
        matches!(&self.notice, Some(Notice::NotVerified(id)) if *id == row.id)
    }

    pub fn rows(&self, zone: Zone) -> Vec<Row> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        let taken: HashSet<_> = list
            .keys
            .iter()
            .filter(|row| row.state == "taken")
            .map(|row| &row.device.id)
            .collect();
        let mut counts = HashMap::new();
        for row in &list.keys {
            *counts.entry(&row.id).or_insert(0_u32) += 1;
        }
        let mut seen = HashSet::new();
        let mut rows: Vec<_> = list
            .keys
            .iter()
            .filter(|row| !row.this_computer && seen.insert(&row.id))
            .map(|row| {
                let kind = Kind::of(row);
                let rank = if kind == Kind::Vault {
                    2
                } else {
                    u8::from(row.state != "waiting")
                };
                let line = if kind == Kind::Vault {
                    "Can’t approve: its key is held by the vault".into()
                } else if self.verifying(row) {
                    VERIFYING.into()
                } else if self.not_verified(row) {
                    NOT_VERIFIED.into()
                } else {
                    match row.state.as_str() {
                        "waiting" if taken.contains(&row.device.id) => {
                            "Wants to approve with a new key".into()
                        }
                        "waiting" => "Wants to approve on this computer".into(),
                        "taken" => since(row.since_ms, zone),
                        "removed" => "May not approve".into(),
                        _ => "Needs a newer Alfonso".into(),
                    }
                };
                let name = name(row).replace(['\r', '\n', '\t'], " ");
                let actions = if counts[&row.id] == 1 {
                    Action::offered(row)
                        .iter()
                        .filter_map(|&action| self.press(row, action))
                        .collect()
                } else {
                    Vec::new()
                };
                (
                    rank,
                    name.to_lowercase(),
                    Row {
                        id: row.id.clone(),
                        kind,
                        name,
                        line,
                        actions,
                    },
                )
            })
            .collect();
        rows.sort_by(|(a, an, ar), (b, bn, br)| (a, an, &ar.id).cmp(&(b, bn, &br.id)));
        rows.into_iter().map(|(_, _, row)| row).collect()
    }
}

fn since(ms: Option<u64>, zone: Zone) -> String {
    ms.and_then(|ms| i64::try_from(ms).ok())
        .and_then(|ms| zone.at(ms))
        .map_or_else(
            || "May approve".into(),
            |at| format!("May approve since {}", at.format("%-d %B")),
        )
}

#[cfg(test)]
mod tests;
