//! The skills one opening can add, and the exact install result that may
//! add a Catalog skill to its draft.

use super::lists::{Kind, Lists, Served, ServedLists};
use crate::panes::catalog::review::{Attempt, AttemptState as State, Operation};
use crate::panes::catalog::{Selection, selection};
use crate::wire::cloud_catalog::browse::{Kind as PackageKind, Package};
use crate::wire::persona_authoring::{ExactVersion, PackageName};
use crate::wire::projects::kinds::{Answer, Installed, Local, Readiness};
use crate::wire::projects::review::PackageRef;

pub const ON_THIS_COMPUTER: &str = "On this computer";
pub const FROM_CATALOG: &str = "From the Catalog";
pub const LOCAL_FILE: &str = "Local file · For private personas only";
pub const ADD: &str = "Add";
pub const GET_AND_ADD: &str = "Get and add…";
pub const REVIEW_NOTE: &str = "You can review each skill before installing it.";
pub const CATALOG_UNREAD: &str = "The Catalog couldn’t be read.";

pub struct Choices<'a> {
    pub local: Vec<&'a Served>,
    pub catalog: Vec<&'a Package>,
}

pub fn choices<'a>(
    lists: &Lists,
    offered: &'a ServedLists,
    packages: &'a [Package],
    installed: Option<&Answer<Vec<Installed>>>,
    query: &str,
) -> Choices<'a> {
    let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    let matches = |title: &str, summary: &str| {
        let title = title.to_lowercase();
        let summary = summary.to_lowercase();
        words
            .iter()
            .all(|word| title.contains(word) || summary.contains(word))
    };
    let ids = lists.ids(Kind::Skills);
    let local = lists.offered(Kind::Skills, offered);
    let catalog = packages
        .iter()
        .filter(|package| {
            lists.editable()
                && package.kind == PackageKind::Skill
                && !ids.contains(&package.name)
                && !offered.skills.iter().any(|skill| skill.id == package.name)
                && matches!(selection(&package.name, installed), Selection::Absent)
                && PackageName::parse(&package.name).is_some()
                && ExactVersion::parse(&package.version).is_some()
                && matches(title(package), &package.summary)
        })
        .collect();
    let local = local
        .into_iter()
        .filter(|skill| matches(&skill.title, skill.summary.as_deref().unwrap_or_default()))
        .collect();
    Choices { local, catalog }
}

pub fn title(package: &Package) -> &str {
    package.title.as_deref().unwrap_or(&package.name)
}

/// A prepared review is not a receipt. The attempt must have confirmed the
/// exact package and version this opening offered to add.
pub fn confirmed(
    release: &PackageRef,
    attempt: Option<&Attempt>,
    installed: Option<&Answer<Vec<Installed>>>,
) -> bool {
    attempt.is_some_and(|attempt| {
        attempt.tuple.operation == Operation::Add
            && ready_after(release, &attempt.subject(), &attempt.state, installed)
    })
}

fn ready_after(
    wanted: &PackageRef,
    approved: &PackageRef,
    state: &State,
    installed: Option<&Answer<Vec<Installed>>>,
) -> bool {
    // The install receipt confirms the choice for all computers, but the
    // installed list must say the skill is ready on this computer.
    matches!(state, State::Applied { .. })
        && approved == wanted
        && selection(&wanted.package, installed)
            .selected()
            .is_some_and(|row| {
                row.kind == "skill"
                    && row.version == wanted.version
                    && row.selection.approval_here.is_none()
                    && matches!(row.local, Local::Selected(Readiness::Active))
            })
}

pub fn add_confirmed(lists: &mut Lists, skill: Served) -> bool {
    let id = skill.id.clone();
    lists.add(
        Kind::Skills,
        &[id],
        &ServedLists {
            skills: vec![skill],
            ..Default::default()
        },
    )
}

pub fn catalog_entry(package: &Package) -> Served {
    Served {
        id: package.name.clone(),
        title: title(package).into(),
        summary: Some(package.summary.clone()).filter(|summary| !summary.is_empty()),
        github: None,
        local: false,
    }
}

#[cfg(test)]
mod tests;
