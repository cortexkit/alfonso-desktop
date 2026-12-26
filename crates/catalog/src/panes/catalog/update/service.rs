//! Projects the local inventory's update offers without comparing them with
//! public packages. An offer is not necessarily a target for review.

use std::collections::HashMap;

use super::super::{Selection, package_label, readiness};
use crate::wire::cloud_catalog::browse::Kind;
use crate::wire::projects::kinds::{ApprovalHere, Installed, Local, Origin};
use crate::wire::projects::update_check::{Failure, RawRow, Snapshot, Status};

/// Identifies one accepted inventory read, even when two reads return the
/// same rows and checked time. Catalog visibility is not part of this stamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryStamp {
    /// Assigned by the driver. A reconnect or a new inventory stream identity
    /// replaces it; reopening the same stream after an interruption does not.
    pub generation: u64,
    /// Identity of the computer that supplied the inventory, not its label.
    pub target: String,
    /// Advances for each accepted read in this generation.
    pub accepted_read: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    /// The driver has accepted the read and its check history has not regressed.
    Current,
    /// The read replaced the inventory but cannot yet establish current offers.
    Unverified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Unknown,
    Incomplete { checked_at_ms: u64 },
    Complete { checked_at_ms: u64 },
}

/// The exact offer to revalidate before opening review. The approval marker
/// belongs to the offered release, not the installed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub package: String,
    pub kind: Kind,
    pub from: String,
    pub to: String,
    pub approval_here: Option<ApprovalHere>,
    pub stamp: DiscoveryStamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Keeps the exact offer and both approval markers, including on rows
    /// that cannot be chosen. The inventory describes which kind of memory
    /// the installed version provides, not what the offered version provides.
    pub inventory: RawRow,
    choice: Option<Choice>,
}

impl Row {
    pub fn label(&self) -> Option<String> {
        Some(package_label(
            self.inventory.name.as_deref()?,
            self.inventory.title.as_deref(),
        ))
    }

    pub fn choice(&self) -> Option<&Choice> {
        self.choice.as_ref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projection {
    stamp: DiscoveryStamp,
    coverage: Coverage,
    failed: Vec<Failure>,
    rows: Vec<Row>,
}

impl Projection {
    /// Replace the previous projection on every accepted read. The driver
    /// decides continuity and discards the projection when its generation ends.
    pub fn from_read(snapshot: Snapshot, stamp: DiscoveryStamp, freshness: Freshness) -> Self {
        let Snapshot {
            // The switch is shared by every computer and judged apart from
            // offers and coverage (see `auto_updates`), so the projection
            // leaves it out.
            automatic: _,
            status,
            failed,
            rows,
        } = snapshot;
        let current = freshness == Freshness::Current && matches!(status, Status::Reported { .. });
        let current_stamp = current.then_some(&stamp);
        let mut complete = failed.is_empty();
        let choices = {
            let groups = selections(&rows);
            rows.iter()
                .map(|row| {
                    let selection = row
                        .name
                        .as_deref()
                        .and_then(|name| groups.get(name))
                        .copied();
                    let (choice, coherent) = assess(row, selection, current_stamp);
                    complete &= coherent;
                    choice
                })
                .collect::<Vec<_>>()
        };
        let coverage = match status {
            Status::Reported {
                checked_at_ms,
                complete: reported,
            } if current => {
                if reported && complete {
                    Coverage::Complete { checked_at_ms }
                } else {
                    Coverage::Incomplete { checked_at_ms }
                }
            }
            _ => Coverage::Unknown,
        };
        let rows = rows
            .into_iter()
            .zip(choices)
            .map(|(inventory, choice)| Row { inventory, choice })
            .collect();
        Self {
            stamp,
            coverage,
            failed,
            rows,
        }
    }

    pub fn stamp(&self) -> &DiscoveryStamp {
        &self.stamp
    }

    pub fn coverage(&self) -> Coverage {
        self.coverage
    }

    pub fn failures(&self) -> &[Failure] {
        &self.failed
    }

    /// In inventory order, including display-only offers and rows without offers.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// A notice or failed reread cannot restore currency to retained rows.
    pub fn invalidate(&mut self) {
        self.coverage = Coverage::Unknown;
        for row in &mut self.rows {
            row.choice = None;
        }
    }

    pub fn revalidate(&self, choice: &Choice) -> bool {
        self.stamp == choice.stamp && self.rows.iter().any(|row| row.choice() == Some(choice))
    }
}

fn assess(
    row: &RawRow,
    selection: Option<Selection<'_>>,
    stamp: Option<&DiscoveryStamp>,
) -> (Option<Choice>, bool) {
    let kind = row.kind.as_deref().map_or(Kind::Other, offer_kind);
    let coherent = matches!(
        selection,
        Some(Selection::Selected(_) | Selection::Removing(_))
    ) && row.installed.is_some()
        && kind != Kind::Other
        && !row.offer_invalid;
    let Some(offer) = row.offer.as_ref() else {
        return (None, coherent);
    };
    let coherent = coherent
        && row
            .version
            .as_ref()
            .is_none_or(|from| from != &offer.version)
        && !offer.version.trim().is_empty();
    if !coherent {
        return (None, false);
    }
    // The service checks the ranges of all dependents. `selected` says
    // whether the person picked the package directly, not whether this
    // computer can update the pinned version.
    let pin = selection.and_then(Selection::selected).filter(|selected| {
        row.installed
            .as_ref()
            .is_some_and(|installed| std::ptr::eq(*selected, installed))
            && matches!(selected.local, Local::Selected(_))
            && matches!(selected.origin, Origin::Catalog { .. })
            && selected.selection.selected != Some(false)
    });
    // Projects select a pack by name and follow its installed version.
    // Updating that version doesn't change any project's pack choice.
    // A missing or unreadable manifest still leaves the role unknown.
    if kind == Kind::MemoryProfile && !pin.is_some_and(|p| p.memory_profile.is_some()) {
        return (None, pin.is_some());
    }
    let choice = pin.zip(stamp).map(|(installed, stamp)| Choice {
        package: installed.name.clone(),
        kind,
        from: installed.version.clone(),
        to: offer.version.clone(),
        approval_here: offer.approval_here,
        stamp: stamp.clone(),
    });
    (choice, pin.is_some())
}

fn selections(rows: &[RawRow]) -> HashMap<&str, Selection<'_>> {
    let mut groups = HashMap::<_, Vec<_>>::new();
    for row in rows {
        if let Some(name) = row.name.as_deref() {
            groups.entry(name).or_default().push(row);
        }
    }
    groups
        .into_iter()
        .map(|(name, rows)| {
            // Dropping a rejected row here could turn conflicting pins into one apparent root.
            let selection = if rows.iter().any(|row| coherent_installed(row).is_none()) {
                Selection::Unclear
            } else {
                readiness::versions(rows.into_iter().filter_map(coherent_installed))
            };
            (name, selection)
        })
        .collect()
}

fn coherent_installed(row: &RawRow) -> Option<&Installed> {
    let installed = row.installed.as_ref()?;
    let pin_matches = match installed.local {
        Local::Recorded => row.pinned.is_none() && row.selected != Some(true),
        Local::Selected(_) => row.pinned == Some(true),
        Local::Previous => row.pinned == Some(false) && row.selected != Some(true),
        Local::Unclear => false,
    };
    (pin_matches
        && row.name.as_deref() == Some(installed.name.as_str())
        && !installed.name.trim().is_empty()
        && row.kind.as_deref() == Some(installed.kind.as_str())
        && row.version.as_deref() == Some(installed.version.as_str())
        && !installed.version.trim().is_empty()
        && row.selected == installed.selection.selected
        && row.approval_here == installed.selection.approval_here
        && row.title == installed.title)
        .then_some(installed)
}

fn offer_kind(kind: &str) -> Kind {
    match kind {
        "skill" => Kind::Skill,
        "flow" => Kind::Flow,
        "persona" => Kind::Persona,
        "plugin" => Kind::Plugin,
        "ability" => Kind::Ability,
        "memory-profile" => Kind::MemoryProfile,
        _ => Kind::Other,
    }
}

#[cfg(test)]
mod tests;
