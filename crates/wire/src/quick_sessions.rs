//! Offline state and demand for quick sessions and each computer's persona
//! choices. The caller owns links and delivers their results;
//! inspecting demand never starts work.
//!
//! Use one [`Sessions`] for the rail, persona reads and first-message editors
//! sharing those links. Report each connection and loss there, and keep each
//! returned ticket with its call. A Check again uses the same watch and page
//! interface as the rail, with a distinct [`ListPurpose`]. Observe draft text
//! and attempt state on `Sessions`; drain the same `Retired` events for watch,
//! absence and delete receipts.

mod first_message;
mod list;
mod personas;

pub use first_message::{
    CheckBlock, DeleteBlock, DeleteOutcome, DeletePress, DeleteState, DeleteTicket, FolderSnapshot,
    ModelBlock, ModelRead, ModelSnapshot, ModelState, ModelTicket, OpenBlock, OpenDraft,
    OpenDraftId, OpenPicks, OpenPlace, OpenPress, OpenSnapshots, OpenState, OpenTicket, Rename,
    RenameFailure, RenameState, RenameTicket, VersionNotice,
};
pub use list::{
    ConsumerId, ListDemand, ListFault, ListPurpose, PageReport, PageTicket, RailLabel, RailRow,
    RejectedRow, RowRejection, ScopeStatus, Sessions, SubscribeDemand, WatchId, activity_order_key,
    held_order,
};
pub use personas::{
    AppliedChoices, ChangeToken, ChoiceCandidate, ChoiceSlot, DraftChoice, DraftId, ItemProblem,
    PersonaPick, Personas, PickBlock, ReadOutcome, ReadTicket, RefusalTarget, Revision, STARTERS,
    SaveBlock, SaveDraft, SaveOutcome, SavePress, SaveTicket,
};

/// A service computer ID, not a display name or pairing fingerprint.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OwnerKey(String);

impl OwnerKey {
    /// Keep the service's key exactly as supplied.
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    /// The exact key to use for attribution and routing.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A caller-supplied link identity. Never reuse one for a different link to
/// the same owner. Replacing a watch on the same link does not change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generation(u64);

impl Generation {
    /// Wrap the caller's non-reusable link identity.
    pub fn new(identity: u64) -> Self {
        Self(identity)
    }
}

/// The navigation and deletion address of one row.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RowKey {
    /// The computer that owns the row.
    pub owner: OwnerKey,
    /// The service row ID, unique only within that owner.
    pub id: String,
}

/// The address of a chat, independent of the row's title and navigation ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChatScope<'a> {
    /// The computer running the chat.
    pub owner: &'a OwnerKey,
    /// The exact runner name.
    pub runner: &'a str,
    /// The exact harness name.
    pub harness: &'a str,
    /// The exact chat ID on that runner and harness.
    pub session: &'a str,
}

/// Why an owner and row ID can no longer be inserted or navigated to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetirementCause {
    /// The current watch named the ID in `deleted`.
    WatchDeletion,
    /// The service returned a positive receipt for the delete attempt.
    DeleteReceipt,
    /// A complete, clean rail enumeration confirmed absence.
    ConfirmedAbsence,
}

/// Emitted once for an owner and row ID, even if the row was never seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retired {
    /// The navigation address to remove.
    pub key: RowKey,
    /// The observation that retired the ID first.
    pub cause: RetirementCause,
}
