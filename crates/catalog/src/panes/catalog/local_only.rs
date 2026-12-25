//! The releases this computer has selected and must still approve here, as
//! the Catalog offers them: on the side of the selected package, and, for a
//! marked release the public list doesn't show, as a row of its own.
//!
//! The public list is not the list of what's installed. A release chosen on
//! another computer can come from another registry, or its listing can be
//! gone; this computer still needs to approve it. Only a complete, current
//! read of this computer's installed list establishes an offer
//! ([`Inventory::affected_approval`]), on the exact version selected there,
//! never on the version the public list names. A row of its own shows only
//! what the installed list gives: the exact name, version and kind. Nothing
//! of a public package (summary, publisher, icon or certification) is made
//! up for it.
//!
//! While the installed list is read again over the same connection, with
//! the same service (or the first one the watch proves after the read), the
//! offers stay but can't be acted on. A lost or replaced connection or
//! service, a read that failed, or a read that no longer marks the release
//! retires them.

use std::sync::Arc;

use crate::wire::cloud_catalog::browse::{Kind, Package};
use crate::wire::projects::review::PackageRef;

use super::review::computers::{NEEDS_APPROVAL, needs_approval};
use super::review::{AttemptOrigin, Inventory};
use super::{Chip, kind_word};

/// The button that opens the review of approving a release here.
pub const REVIEW_AND_APPROVE: &str = "Review and approve here";

/// The warning line over that button: "Approval needed on Studio".
pub fn approval_needed(computer: &str) -> String {
    format!("Approval needed on {computer}")
}

/// One release a review can approve on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The selected release the review opens on, at its exact version.
    pub subject: PackageRef,
    pub kind: Kind,
    /// The subject itself needs approval, not only a release it requires.
    pub marked: bool,
    /// The marked releases the review must at least cover, by name: the
    /// subject when it is marked, and each marked release it requires.
    pub affected: Vec<PackageRef>,
}

impl Offer {
    /// The line under a row of its own: "Flow · 1.0.0 · Needs approval".
    pub fn row_line(&self) -> String {
        format!(
            "{} \u{00b7} {} \u{00b7} {NEEDS_APPROVAL}",
            kind_word(self.kind),
            self.subject.version
        )
    }

    /// One line for each marked release the review must cover, by name:
    /// "@example/flow-board-tidy 1.0.0 needs approval."
    pub fn lines(&self) -> Vec<String> {
        self.affected.iter().map(needs_approval).collect()
    }

    /// Whether the words typed find it: its full name or its version.
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.subject.package.to_lowercase().contains(query)
            || self.subject.version.to_lowercase().contains(query)
    }
}

/// The offers the Catalog shows, as the last complete read established them.
/// Cloning one shares its rows: every window holds the same snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// By the subject's full name, read once per revision of the list.
    offers: Arc<[Offer]>,
    /// The connection and service of the read that established them; none
    /// when no local connection was proven. A service none had proven yet
    /// is learned from the watch's first cursor.
    link: Option<AttemptOrigin>,
    /// The installed list's revision they were read from.
    revision: u64,
    /// The read that established them is still current. False while the
    /// list is read again: the offers stay but can't be acted on.
    current: bool,
    /// Moves on with every change, so the newest of several holders is
    /// known without comparing their rows.
    serial: u64,
}

/// What the offers follow.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    pub inventory: Inventory<'a>,
    /// The local connection and service now, as the installed watch
    /// proves them.
    pub origin: Option<&'a AttemptOrigin>,
    /// A read of the installed list is out, or due at once.
    pub rereading: bool,
}

impl Offers {
    /// The offers `facts` leave, or none while they leave these as they
    /// are: read again from a complete, current list; kept, but not
    /// current, while the same connection reads the list again and its
    /// service is the one they were read over, or the first the watch has
    /// proven since; otherwise none at all.
    pub fn follow(&self, facts: &Facts<'_>) -> Option<Self> {
        let inventory = &facts.inventory;
        if inventory.current {
            if self.current && self.revision == inventory.revision && self.read_over(facts.origin) {
                return None;
            }
            return Some(Self {
                offers: read(inventory).into(),
                link: facts.origin.map(|origin| AttemptOrigin {
                    computer: None,
                    ..origin.clone()
                }),
                revision: inventory.revision,
                current: true,
                serial: self.serial + 1,
            });
        }
        if facts.rereading && self.continues_on(facts.origin) {
            return self.current.then(|| Self {
                current: false,
                serial: self.serial + 1,
                ..self.clone()
            });
        }
        (self.link.is_some() || self.current || !self.offers.is_empty()).then(|| Self {
            serial: self.serial + 1,
            ..Self::default()
        })
    }

    /// Whether `origin` is the link these were read over, its computer
    /// aside: the same connection, epoch and service.
    fn read_over(&self, origin: Option<&AttemptOrigin>) -> bool {
        match (&self.link, origin) {
            (None, None) => true,
            (Some(held), Some(now)) => {
                held.connection == now.connection
                    && held.epoch == now.epoch
                    && held.service == now.service
            }
            _ => false,
        }
    }

    /// Whether a reread over `origin` continues the link these were read
    /// over. The watch's first cursor proves the service the list was read
    /// over; only a different one, or a break, replaces it.
    fn continues_on(&self, origin: Option<&AttemptOrigin>) -> bool {
        matches!((&self.link, origin), (Some(held), Some(now))
            if held.connection == now.connection
                && held.epoch == now.epoch
                && held
                    .service
                    .as_ref()
                    .is_none_or(|service| now.service.as_ref() == Some(service)))
    }

    /// Whether the read that established the offers is still current, so
    /// one can be acted on.
    pub fn current(&self) -> bool {
        self.current
    }

    /// Whether there is nothing to offer.
    pub fn is_empty(&self) -> bool {
        self.offers.is_empty()
    }

    /// Whether `other` is this very snapshot, rows and all, without
    /// comparing a row.
    pub fn same(&self, other: &Self) -> bool {
        self.serial == other.serial && Arc::ptr_eq(&self.offers, &other.offers)
    }

    /// Whether this snapshot is newer than `other`.
    pub fn newer_than(&self, other: &Self) -> bool {
        self.serial > other.serial
    }

    /// The offer that opens on the selected release of the package `name`.
    pub fn of(&self, name: &str) -> Option<&Offer> {
        self.offers
            .binary_search_by(|offer| offer.subject.package.as_str().cmp(name))
            .ok()
            .map(|at| &self.offers[at])
    }

    /// The marked releases the public list `packages` doesn't show, by full
    /// name: the rows the list adds. A public package of a kind newer than
    /// this app isn't shown, so it hides no row; with no public list yet,
    /// or none at all, every marked release has a row.
    pub fn unlisted<'a>(&'a self, packages: Option<&[Package]>) -> Vec<&'a Offer> {
        self.offers
            .iter()
            .filter(|offer| offer.marked && !listed(packages, &offer.subject.package))
            .collect()
    }

    /// The row of its own for `name` at `version`, while it stands: marked
    /// at exactly that version, with no public package of that name shown.
    pub fn unlisted_row<'a>(
        &'a self,
        packages: Option<&[Package]>,
        name: &str,
        version: &str,
    ) -> Option<&'a Offer> {
        self.of(name).filter(|offer| {
            offer.marked && offer.subject.version == version && !listed(packages, name)
        })
    }
}

/// The rows of their own the list shows for `chip` and the words typed,
/// from the rows `unlisted` gives once the public list has hidden its own:
/// the chip by kind, the words by full name or version.
pub fn shown<'a>(unlisted: Vec<&'a Offer>, chip: Chip, query: &str) -> Vec<&'a Offer> {
    let query = query.trim().to_lowercase();
    unlisted
        .into_iter()
        .filter(|offer| chip.holds(offer.kind) && offer.matches(&query))
        .collect()
}

/// The kind of package the installed list names (`skill`,
/// `memory-profile`), as the catalog names kinds.
pub fn kind_of(kind: &str) -> Kind {
    match kind {
        "plugin" => Kind::Plugin,
        "skill" => Kind::Skill,
        "flow" => Kind::Flow,
        "persona" => Kind::Persona,
        "memory-profile" => Kind::MemoryProfile,
        "ability" => Kind::Ability,
        _ => Kind::Other,
    }
}

/// Whether the public list shows a package named `name`.
fn listed(packages: Option<&[Package]>, name: &str) -> bool {
    packages
        .into_iter()
        .flatten()
        .any(|package| package.kind != Kind::Other && package.name == name)
}

/// Every offer a complete, current list establishes, by full name: each
/// uniquely selected release of a kind the app shows whose review would
/// cover at least one marked release.
fn read(inventory: &Inventory<'_>) -> Vec<Offer> {
    let mut offers: Vec<Offer> = inventory
        .affected_approvals()
        .into_iter()
        .filter_map(|(row, affected)| {
            let kind = kind_of(&row.kind);
            (kind != Kind::Other).then(|| Offer {
                subject: PackageRef {
                    package: row.name.clone(),
                    version: row.version.clone(),
                },
                kind,
                marked: row.selection.approval_here.is_some(),
                affected: affected.marked().to_vec(),
            })
        })
        .collect();
    offers.sort_by(|a, b| a.subject.package.cmp(&b.subject.package));
    offers
}

#[cfg(test)]
mod tests;
