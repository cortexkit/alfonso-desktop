//! Prerequisites for paired Details controls. Availability never authorizes
//! a send; a confirmed change still has to pass the input gate.

use super::elsewhere::{self, Away, Change, Control};
use crate::approval_registration::ConnectedDevices;
use crate::panes::approval_key::{Facts, KeyState};
use crate::wire::{
    Op,
    agent_details::OpenWork,
    archive::{Target, TargetProtection},
};

pub use crate::details_calls::{Action, Catalog, Check, Offer, Requirements};

mod conflicts;
mod outcome;
mod review;
pub use conflicts::{Conflict, ConflictKey, InFlight, Lock, LockResult, Pair};
pub use outcome::{Done, Outcome, Refusal, Unsent};
pub use review::{Lapse, Review};

fn fallback(action: Action) -> Option<Change> {
    match action {
        Action::OpenMove => Some(Change::Computer),
        Action::OpenArchive => Some(Change::Archive),
        Action::OpenRetire => Some(Change::Retire),
        Action::Remove => Some(Change::Folders),
        Action::ChangePurpose => Some(Change::Purpose),
        Action::ChangePersona => Some(Change::Persona),
        _ => None,
    }
}

fn reads_allow(action: Action, reads: &Reads<'_>) -> bool {
    match action {
        Action::ConfirmMove => {
            reads.target.is_some_and(|target| target.can_take) && reads.no_source_move
        }
        Action::Stop => reads.stoppable,
        Action::TryAgain => reads.abort_stuck,
        Action::ConfirmArchive | Action::ArchiveInstead => {
            reads.protection == Some(TargetProtection::AccountKeys)
                && reads
                    .work
                    .is_some_and(|work| work.total == 0 && work.open_work.is_empty())
        }
        Action::Cancel => reads.archive_cancellable,
        Action::RetireHold => reads.work.is_some(),
        Action::Remove => reads.removable_root,
        Action::AddFolder => reads.addable_folder,
        _ => true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    Ready,
    Missing,
    Unknown,
}

impl Approval {
    /// Whether this computer can answer the paired computer's confirmation
    /// requests for a change, from what Connected Devices and this
    /// computer's key store said. Ready needs the pairing set up, read over
    /// the current link, and its presence watch open on that link. Missing
    /// is said only when facts read over the current link show it isn't set
    /// up; a check under way, a setup in flight or anything not yet read is
    /// unknown.
    pub fn of(facts: &Facts<'_>, status_current: bool, watch_current: bool) -> Self {
        if facts.checking() || facts.busy.is_some() || facts.typed.is_some() {
            return Self::Unknown;
        }
        if facts.set_up() {
            return if status_current && watch_current {
                Self::Ready
            } else {
                Self::Unknown
            };
        }
        if !status_current {
            return Self::Unknown;
        }
        match (&facts.devices, facts.key) {
            (
                Some(ConnectedDevices::NotRegistered | ConnectedDevices::RegisteredElsewhere(_)),
                _,
            )
            | (Some(ConnectedDevices::Registered), KeyState::Missing) => Self::Missing,
            _ => Self::Unknown,
        }
    }
}

pub struct Link<'a> {
    pub waiting: bool,
    pub approval: Approval,
    pub offer: &'a dyn Fn(Op) -> Offer,
}

/// Only current reads for the reviewed binding count. The caller leaves
/// fields unset when a read failed, belongs to another binding, or is stale.
#[derive(Clone, Copy, Default)]
pub struct Reads<'a> {
    /// The chosen target from the successful targets read.
    pub target: Option<&'a Target>,
    pub no_source_move: bool,
    /// Existing stop/retry predicates evaluated on the matched source record.
    pub stoppable: bool,
    pub abort_stuck: bool,
    pub protection: Option<TargetProtection>,
    /// A successful open-work preview; a refusal is never an empty result.
    pub work: Option<&'a OpenWork>,
    pub archive_cancellable: bool,
    /// Positive eligibility for the exact displayed root, including a
    /// trustworthy match for the registered starting folder.
    pub removable_root: bool,
    /// Positive eligibility for adding a folder: the holder's registry, read
    /// over this link, lists the project with folders it may add to, and
    /// nothing else changes its folders now. For the picker's Add, also
    /// that the open folder, on the page still shown, isn't one of them.
    pub addable_folder: bool,
}

pub struct Inputs<'a> {
    pub holder: Link<'a>,
    pub origin: Link<'a>,
    pub reads: Reads<'a>,
    pub conflict: Conflict,
}

/// A failed or pending review disables its control without inventing a
/// reason. Only the opening rows (Purpose's and Persona's Change… among
/// them) and Remove retain the old wording when an operation is known
/// absent; confirmations and progress stay in place.
pub fn control(action: Action, away: &Away<'_>, inputs: &Inputs<'_>) -> Control {
    const DISABLED: Control = Control::Button { enabled: false };
    let Some(required) = action.requirements() else {
        return DISABLED;
    };
    let link = match required.catalog {
        Catalog::Holder => &inputs.holder,
        Catalog::Origin => &inputs.origin,
    };
    if link.waiting {
        return DISABLED;
    }
    let mut unknown = false;
    for &op in required.offers {
        match (link.offer)(op) {
            Offer::Shared => {}
            Offer::Unknown => unknown = true,
            Offer::Absent => {
                return fallback(action)
                    .map_or(DISABLED, |change| elsewhere::control(change, Some(away)));
            }
        }
    }
    Control::Button {
        enabled: !unknown
            && (!required.approval || link.approval == Approval::Ready)
            && reads_allow(action, &inputs.reads)
            && inputs.conflict.allows(action),
    }
}

#[cfg(test)]
mod tests;
