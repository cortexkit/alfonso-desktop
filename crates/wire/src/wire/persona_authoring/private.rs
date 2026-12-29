//! The writes to the person's private personas, as typed request forms:
//! a new persona made from a flat draft, an edit of one kept version, a fork
//! of an installed Catalog persona or of a kept private version, and the
//! deletion of one kept version. Each form holds only the members its
//! request sends, so no form can carry a member of another, and each is
//! built with the request key the caller supplies for that one write; this
//! module never makes a key up.
//!
//! The package versions an edit pins come from the caller's installed
//! selection and the version the edit was drafted against, by the rules in
//! [`dependencies`]. When a rule can't be met, no request is built and the
//! reason is a [`Blocked`].
//!
//! The replies (the list of kept versions, one version read for editing,
//! and a write's receipt) are read and checked in [`replies`]; who uses a
//! persona, as list rows and reads give it, in [`used_by`].

mod dependencies;
mod replies;
mod requests;
mod used_by;

#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod save_for_agent_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod used_by_tests;

pub use dependencies::*;
pub use replies::*;
pub use requests::*;
pub use used_by::{AgentUse, SlotUse, UsedBy};

use super::PackageName;

/// Why a write or a pin couldn't be built. Nothing is sent in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// A package the draft newly refers to needs the caller's installed
    /// selection, and none was given. The pins of the version being edited
    /// never stand in for it.
    NoSelection { name: PackageName },
    /// The installed selection lists no package of this name.
    NotInstalled { name: PackageName },
    /// The installed selection lists this package more than once at one
    /// version.
    Duplicate { name: PackageName },
    /// The installed selection lists this package at more than one version.
    TwoVersions { name: PackageName },
    /// The installed selection lists this package as another kind (a skill
    /// where a flow was wanted, say).
    WrongKind { name: PackageName },
    /// The installed selection gives this package a version that isn't one
    /// exact bare version, such as a range.
    NotExact { name: PackageName },
    /// The installed selection has this package at another version than the
    /// one the person chose.
    OtherVersion { name: PackageName },
    /// The version being edited builds on this Catalog persona or declares
    /// this Catalog skill without pinning its version, so the edit can't
    /// keep the pin it was saved with.
    Unpinned { name: PackageName },
    /// The draft newly refers to a package the edited version already pins
    /// at another version than the installed one.
    PinConflict { name: PackageName },
    /// The draft builds on another base than the version it edits, or
    /// gained or lost a base. An edit never moves a persona to a new base.
    BaseChanged,
}
