//! The archive and bring-back dialogs and the Fleet place's Archived group.

mod progress;
mod words;

pub use progress::*;
pub use words::*;

use std::time::Duration;

use crate::{
    model::Place,
    wire::{
        agent_details::{OpenWork, WorkKind},
        archive::{
            File, Listing, LockReason, Password, Protection, Refusal, Target, TargetReason, Targets,
        },
    },
};

/// Kept only in memory until a press takes the confirmed password.
#[derive(Debug)]
pub struct PasswordEntry {
    first: Password,
    again: Password,
}

impl PasswordEntry {
    pub fn typed(first: String, again: String) -> Self {
        Self {
            first: Password::typed(first),
            again: Password::typed(again),
        }
    }

    pub fn confirmed(&self) -> bool {
        self.first.matches(&self.again)
    }

    /// Check secure fields without making temporary copies of their text.
    pub fn fields_confirmed(first: &str, again: &str) -> bool {
        !first.is_empty() && first == again
    }

    pub fn take_confirmed(self) -> Option<Password> {
        self.confirmed().then_some(self.first)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum BeforeArchive<'a> {
    CheckingWork,
    Blocked(&'a OpenWork),
    CheckingProtection,
    PasswordNeeded,
    Ready {
        protection: Protection,
        turn_running: bool,
    },
}

pub fn before_archive<'a>(
    work: Option<&'a OpenWork>,
    protection: Option<Protection>,
    password: Option<&PasswordEntry>,
    turn_running: bool,
) -> BeforeArchive<'a> {
    before_archive_with_confirmation(
        work,
        protection,
        password.is_some_and(PasswordEntry::confirmed),
        turn_running,
    )
}

pub fn before_archive_with_confirmation(
    work: Option<&OpenWork>,
    protection: Option<Protection>,
    password_confirmed: bool,
    turn_running: bool,
) -> BeforeArchive<'_> {
    let Some(work) = work else {
        return BeforeArchive::CheckingWork;
    };
    if work.total > 0 || !work.open_work.is_empty() {
        return BeforeArchive::Blocked(work);
    }
    let Some(protection) = protection else {
        return BeforeArchive::CheckingProtection;
    };
    if protection == Protection::Password && !password_confirmed {
        return BeforeArchive::PasswordNeeded;
    }
    BeforeArchive::Ready {
        protection,
        turn_running,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum BlockedAtPress {
    ReadOpenWork,
    Show(OpenWork),
}

/// Work may have opened after the initial check. Never proceed from the old list.
pub fn blocked_at_press(refusal: &Refusal) -> Option<BlockedAtPress> {
    (refusal.code == "delegated_work_open").then(|| {
        refusal
            .open_work()
            .map_or(BlockedAtPress::ReadOpenWork, BlockedAtPress::Show)
    })
}

/// Count the reported kinds without naming the work. The server caps the
/// page; any remaining work contributes only to the overall work count.
pub fn work_groups(work: &OpenWork) -> impl Iterator<Item = (WorkKind, usize)> {
    use WorkKind::*;
    [
        Worker,
        Campaign,
        Consult,
        Sidekick,
        DeliveryReview,
        WorkerQuestion,
        ModuleWork,
    ]
    .into_iter()
    .map(|kind| {
        let count = work
            .open_work
            .iter()
            .filter(|item| item.kind == kind || (kind == Worker && item.kind == Unknown))
            .count();
        let more = if kind == Worker {
            work.total.saturating_sub(work.open_work.len())
        } else {
            0
        };
        (kind, count + more)
    })
    .filter(|&(_, count)| count != 0)
}

/// Each reachable computer's list, absent until it has answered.
pub struct ComputerFiles<'a> {
    /// Stable computer identifier, not the label shown on its card.
    pub computer: &'a str,
    pub listing: Option<&'a Listing>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct LocatedFile<'a> {
    pub computer: &'a str,
    pub file: &'a File,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ArchivedRow<'a> {
    pub archive_id: &'a str,
    /// From the location claim only. A file label is not a residence claim.
    pub location: Option<&'a Place>,
    pub files: Vec<LocatedFile<'a>>,
    pub files_answered: bool,
}

impl ArchivedRow<'_> {
    /// Only a file held here can offer Bring back, Save a copy or Delete.
    pub fn file_here(&self, this_computer: &str) -> Option<&File> {
        self.files
            .iter()
            .find(|located| located.computer == this_computer)
            .map(|located| located.file)
    }

    pub fn has_no_file(&self) -> bool {
        self.files_answered && self.files.is_empty()
    }

    pub fn needs_password_to_name(&self) -> bool {
        self.location.is_none()
            && !self.files.is_empty()
            && self.files.iter().all(|located| {
                let file = located.file;
                file.locked
                    && file.protection == Protection::Password
                    && matches!(file.reason, None | Some(LockReason::Password))
            })
    }
}

/// Join by archive id, not by a possibly out-of-date name or agent id on a
/// file. A file that has no location here remains available on its own.
pub fn archived_group<'a>(
    places: impl IntoIterator<Item = &'a Place>,
    computers: &[ComputerFiles<'a>],
    all_reachable_checked: bool,
) -> Vec<ArchivedRow<'a>> {
    // An answered local list alone does not tell us what is on another computer.
    let files_answered = all_reachable_checked
        && !computers.is_empty()
        && computers.iter().all(|computer| computer.listing.is_some());
    let mut rows = std::collections::BTreeMap::new();
    for location in places {
        if !location.is_archived() {
            continue;
        }
        if let Some(archive_id) = location.archive_id.as_deref() {
            rows.insert(
                archive_id,
                ArchivedRow {
                    archive_id,
                    location: Some(location),
                    files: Vec::new(),
                    files_answered,
                },
            );
        }
    }
    for computer in computers {
        let Some(listing) = computer.listing else {
            continue;
        };
        for file in &listing.archives {
            let archive_id = file.archive_id.as_str();
            rows.entry(archive_id)
                .or_insert_with(|| ArchivedRow {
                    archive_id,
                    location: None,
                    files: Vec::new(),
                    files_answered,
                })
                .files
                .push(LocatedFile {
                    computer: computer.computer,
                    file,
                });
        }
    }
    rows.into_values().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suitability {
    CanTake,
    DifferentRunner,
    VersionPairUntested,
    Unknown,
}

pub fn suitability(target: &Target) -> Suitability {
    if target.can_take {
        return Suitability::CanTake;
    }
    if target
        .reasons
        .iter()
        .any(|reason| matches!(reason, TargetReason::VersionPairUntested { .. }))
    {
        return Suitability::VersionPairUntested;
    }
    if target
        .reasons
        .iter()
        .any(|reason| matches!(reason, TargetReason::DifferentRunner { .. }))
    {
        return Suitability::DifferentRunner;
    }
    Suitability::Unknown
}

pub fn can_come_back_on(targets: &Targets) -> impl Iterator<Item = &Target> {
    targets.targets.iter().filter(|target| target.can_take)
}

pub fn delete_hold(file: &File) -> Option<Duration> {
    (!file.spent).then_some(crate::hold::DURATION)
}

#[cfg(test)]
mod tests;
