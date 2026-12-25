//! An update of an installed package, as the Catalog side offers it: the
//! release this computer's Fonsos and Projects offers (`service`), which can
//! be older than the public list's latest when another package's range holds
//! it back. "Review update…" opens the review of that exact release
//! (`review`), the same review an install has, and nothing else.

use std::collections::HashMap;

use super::{Selection, package_label, readiness, review::Noun};
use crate::panes::settings::updates::{PackageUpdate, Section};
use crate::wire::cloud_catalog::browse::{Kind, Package};
use crate::wire::projects::kinds::{Installed, Local};

pub mod auto_updates;
pub mod automatic;
pub mod service;

/// The button that opens the review of the update.
pub const REVIEW: &str = "Review update\u{2026}";

/// Compare two complete lists locally, in public Catalog order. A package
/// installed only as a dependency is updated through its parent. A separate
/// selection counts even if other packages also depend on it. Run this on
/// a new answer, not on each draw.
pub fn selected_updates(
    packages: &[Package],
    installed: &[Installed],
) -> Section<Vec<PackageUpdate>> {
    let mut versions = HashMap::<_, Vec<_>>::new();
    for row in installed {
        versions.entry(row.name.as_str()).or_default().push(row);
    }
    let mut roots = HashMap::new();
    let mut pinned = false;
    for (name, rows) in versions {
        match readiness::versions(rows.into_iter()) {
            Selection::Removing(_) => continue,
            Selection::Selected(row) if matches!(row.local, Local::Selected(_)) => {
                pinned = true;
                if row.selection.selected == Some(true) {
                    roots.insert(name, row);
                }
            }
            _ => return Section::Unavailable,
        }
    }
    // At least one explicitly chosen package must account for the installed
    // set. Older replies list the versions but omit all selection markers.
    if pinned && roots.is_empty() {
        return Section::Unavailable;
    }
    let mut updates = Vec::new();
    for package in packages {
        let Some(row) = roots.remove(package.name.as_str()) else {
            continue;
        };
        if !can_review(package) {
            continue;
        }
        if Noun::of_catalog(package.kind) != Noun::of_review(&row.kind) {
            return Section::Unavailable;
        }
        if newer(&row.version, &package.version) {
            updates.push(PackageUpdate {
                name: package_label(&package.name, package.title.as_deref()),
                package: package.name.clone(),
                from: row.version.clone(),
                to: package.version.clone(),
            });
        }
    }
    Section::Known(updates)
}

/// Whether an installed package of this kind can be updated from the app:
/// every kind the catalog lists, except a memory pack that isn't for
/// projects, which isn't picked per project, and a kind the app doesn't
/// know.
pub fn can_review(package: &Package) -> bool {
    match package.kind {
        Kind::Skill | Kind::Flow | Kind::Persona | Kind::Plugin | Kind::Ability => true,
        Kind::MemoryProfile => package
            .memory
            .as_ref()
            .is_some_and(|memory| memory.role == "project"),
        Kind::Other => false,
    }
}

/// The parts of a dotted version, when each is a number.
fn parts(version: &str) -> Option<Vec<u64>> {
    let core = version.split(['-', '+']).next()?;
    core.split('.').map(|part| part.parse().ok()).collect()
}

/// Whether `latest` is newer than `installed`. Versions that aren't dotted
/// numbers are newer when they differ.
pub fn newer(installed: &str, latest: &str) -> bool {
    match (parts(installed), parts(latest)) {
        (Some(installed), Some(latest)) => latest > installed,
        _ => installed != latest,
    }
}

/// The side's update line for `choice`, the service's offer to update
/// `package`: "1.1.0 is out, published 6 Dec." The version is always the
/// offered one. The day comes from the public list, so it is said only when
/// the list's row is that same release; for an older release the service
/// chose, the line says the version alone.
pub fn offer(package: &Package, choice: &service::Choice, this_year: i32) -> String {
    if package.name != choice.package || package.version != choice.to {
        return format!("{} is out.", choice.to);
    }
    // `version` says "1.1.0, published 6 Dec", or the version alone when
    // the catalog gave no day.
    let version = super::version(package, this_year);
    match version.split_once(", published ") {
        Some((version, day)) => format!("{version} is out, published {day}."),
        None => format!("{version} is out."),
    }
}

#[cfg(test)]
mod tests;
