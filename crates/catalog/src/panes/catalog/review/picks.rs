//! What a review asks of the person besides approving: the lists it asks
//! them to pick from, which are part of what Install approves, and the
//! sign-ins its packages need, which are not.
//!
//! Flows offer `ability` and `destination` lists. Plugins offer an `alfonso`
//! list, one for each plugin or one for several of them, whose one answer
//! then counts for each. Every package a list names must be added or updated
//! at exactly that version, and no plugin is asked about twice. Its key and
//! option IDs must be unique, the options must satisfy its limits, and its
//! label and note must be plain text. Only the
//! list of a plugin's update may start with options picked, each one of its
//! own. Any other list holds approval with the words for a choice the app
//! can't make, and nothing of the review can be picked. A sign-in is information: a package starts
//! working once its service is connected, and connecting is a separate
//! step that never holds approval.

use std::collections::HashSet;

use super::assess::{Blocker, FleetChange, Line, Part, push, visible};
use crate::panes::card_picks;
use crate::panes::card_picks::{ShownOption, ShownSection};
use crate::permission_sign::review as signed;
use crate::wire::card_picks::{Section, Selections};
use crate::wire::projects::review::{Need, PackageRef, Pick, PickOption, Review};

/// The kinds of list the recorded reviews show.
const ABILITY: &str = "ability";
const DESTINATION: &str = "destination";
const ALFONSO: &str = "alfonso";

/// The review's lists, when every one can be offered; none, with a reason
/// for each list that can't, otherwise.
pub(super) fn picks(
    review: &Review,
    lines: &[Line],
    parts: &[Part],
    blockers: &mut Vec<Blocker>,
) -> Vec<Pick> {
    let Some(picks) = &review.picks else {
        return Vec::new();
    };
    let before = blockers.len();
    if picks.sections.is_empty() {
        push(blockers, Blocker::Choice(String::new()));
    }
    let mut keys = HashSet::new();
    let mut asked = HashSet::new();
    for pick in &picks.sections {
        // Two answers for one plugin could contradict each other.
        let once = pick.kind != ALFONSO
            || pick
                .packages
                .iter()
                .all(|one| asked.insert(one.package.as_str()));
        if !keys.insert(pick.key.as_str()) || !once || !offerable(pick, lines, parts) {
            push(blockers, Blocker::Choice(pick.key.clone()));
        }
    }
    if blockers.len() == before {
        picks.sections.clone()
    } else {
        Vec::new()
    }
}

/// Whether the app can offer `pick` as the recorded reviews show lists.
fn offerable(pick: &Pick, lines: &[Line], parts: &[Part]) -> bool {
    let owners: Option<Vec<&Line>> = pick
        .packages
        .iter()
        .map(|one| {
            lines.iter().find(|line| {
                line.name == one.package
                    && line.version == one.version
                    && matches!(
                        line.change,
                        Some(FleetChange::Added | FleetChange::Updated { .. })
                    )
            })
        })
        .collect();
    let Some(owners) = owners.filter(|owners| !owners.is_empty()) else {
        return false;
    };
    let of_kind = |kind: &str| owners.iter().all(|owner| owner.kind == kind);
    let kind = match (pick.kind.as_str(), &pick.provider_module) {
        (ALFONSO, None) => of_kind("plugin") && plugin_list(pick, parts),
        (ABILITY, Some(module)) => of_kind("flow") && !module.trim().is_empty(),
        (DESTINATION, None) => of_kind("flow"),
        _ => false,
    };
    let mut ids = HashSet::new();
    let options = pick
        .options
        .iter()
        .all(|option| !option.id.is_empty() && ids.insert(option.id.as_str()));
    let count = u32::try_from(pick.options.len()).unwrap_or(u32::MAX);
    let counts = pick.max > 0 && pick.min <= pick.max && pick.min <= count;
    // A note is a line the person reads under the label: one with nothing
    // visible in it would stand there empty.
    let note = pick.note.as_deref().is_none_or(visible);
    let preselected = pick.preselected.as_ref().is_none_or(|start| {
        pick.kind == ALFONSO
            && owners
                .iter()
                .all(|owner| matches!(owner.change, Some(FleetChange::Updated { .. })))
            && !start.is_empty()
            && in_order(pick, start)
    });
    // Only a list of Fonsos gives permissions, and only ones for its options.
    let signs = pick.grant.is_none() || (pick.kind == ALFONSO && signed::readable(pick));
    kind && !pick.key.is_empty()
        && options
        && counts
        && pick.plain()
        && note
        && preselected
        && signs
}

/// Whether `ids` are options of `pick`, each once and in the list's order.
fn in_order(pick: &Pick, ids: &[String]) -> bool {
    let mut options = pick.options.iter();
    ids.iter().all(|id| options.any(|option| option.id == *id))
}

/// What is picked when a review opens: the options its lists start with. A
/// new review starts from its own lists, never from what was picked in an
/// earlier one, since it can offer others.
pub(super) fn started(picks: &[Pick]) -> Selections {
    picks
        .iter()
        .filter_map(|pick| Some((pick.key.clone(), pick.preselected.clone()?)))
        .collect()
}

/// Whether `key` is one Service Connections' lists have: `alfonsos`, and for
/// a further list of the same review `alfonsos-2`, `alfonsos-3` and so on.
fn list_key(key: &str) -> bool {
    match key.strip_prefix("alfonsos") {
        Some("") => true,
        Some(more) => more
            .strip_prefix('-')
            .filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()) && !digits.starts_with('0'))
            .and_then(|digits| digits.parse::<u32>().ok())
            .is_some_and(|at| at >= 2),
        None => false,
    }
}

/// Service Connections offers the whole list, with no access selected by
/// default. With no Fonsos it omits the list. Only a connector in that
/// service's own review can account for the choice, not a package name
/// mentioned in another module's report.
fn plugin_list(pick: &Pick, parts: &[Part]) -> bool {
    // The title is all the person sees. Namesakes need distinct labels
    // from the service even when their ids differ.
    let mut labels = HashSet::new();
    let connects = |one: &PackageRef| {
        parts.iter().any(|part| {
            matches!(part,
                Part::Plugins { module_id, plugins, .. } if module_id == "plexus"
                    && plugins.iter().any(|card| {
                        card.package == one.package
                            && card.version == one.version
                            && card.connector.is_some()
                    })
            )
        })
    };
    list_key(&pick.key)
        && pick.min == 0
        && (1..=500).contains(&pick.max)
        && pick.max as usize == pick.options.len()
        && visible(&pick.label)
        && pick.options.iter().all(|option| {
            visible(&option.label) && visible(&option.id) && labels.insert(option.label.trim())
        })
        && pick.packages.iter().all(connects)
}

/// The sign-ins the review lists, each for a package it lists at that
/// version, and each named once. One handle may stand for several of a
/// package's sign-ins, as the install review recordings before this one
/// show for two addresses on one server.
pub(super) fn connections(
    review: &Review,
    lines: &[Line],
    blockers: &mut Vec<Blocker>,
) -> Vec<Need> {
    let mut seen = HashSet::new();
    for need in &review.needs {
        let listed = lines
            .iter()
            .any(|line| line.name == need.package && line.version == need.version);
        if !listed {
            push(
                blockers,
                Blocker::Unlisted {
                    package: need.package.clone(),
                    version: need.version.clone(),
                },
            );
        }
        let once = seen.insert((
            need.package.as_str(),
            need.version.as_str(),
            need.provider.as_str(),
            need.resource.as_deref(),
        ));
        if !once {
            push(blockers, Blocker::Connections(need.package.clone()));
        }
    }
    review.needs.clone()
}

/// The lists of `picks` as the app's shared rules for picks take them.
pub fn sections(picks: &[Pick]) -> Vec<Section> {
    picks.iter().map(Pick::section).collect()
}

/// The lists for the same package versions, as the dialog shows them
/// together.
pub struct PackageLists<'a> {
    pub packages: &'a [PackageRef],
    pub sections: Vec<ShownSection<'a>>,
}

/// A list of the Fonsos who may use a plugin, or several. A flow can name a different kind of
/// section with the same key; it keeps its own choice controls.
pub fn for_fonsos(picks: &[Pick], key: &str) -> bool {
    picks
        .iter()
        .any(|pick| pick.key == key && pick.kind == ALFONSO)
}

/// Search the labels supplied by Service Connections, including the project
/// it adds for namesakes. The count always includes picks outside the search.
pub fn matching<'a>(
    section: &'a ShownSection<'_>,
    query: &str,
) -> (Vec<&'a ShownOption<'a>>, String) {
    let query = query.trim().to_lowercase();
    let selected = section.options.iter().filter(|o| o.picked).count();
    let shown = section
        .options
        .iter()
        .filter(|o| query.is_empty() || o.label.to_lowercase().contains(&query))
        .collect::<Vec<_>>();
    let count = if query.is_empty() {
        format!("{selected} of {} selected", section.options.len())
    } else if shown.len() == 1 {
        format!("1 match · {selected} selected")
    } else {
        format!("{} matches · {selected} selected", shown.len())
    };
    (shown, count)
}

/// The review's lists, `picks`, grouped by the package versions each is
/// for, in the review's order, with what `picked` holds picked. A list of
/// Fonsos shows those the review opened with ticked first
/// ([`card_picks::ticked_first`]).
pub fn shown<'a>(picks: &'a [Pick], picked: &Selections) -> Vec<PackageLists<'a>> {
    let mut packages: Vec<PackageLists<'a>> = Vec::new();
    for pick in picks {
        let section = ShownSection {
            key: &pick.key,
            label: &pick.label,
            note: pick.note.as_deref(),
            hint: card_picks::hint(&pick.section()),
            one: pick.min == 1 && pick.max == 1,
            options: in_shown_order(pick)
                .into_iter()
                .map(|option| ShownOption {
                    id: &option.id,
                    label: &option.label,
                    picked: card_picks::is_picked(picked, &pick.key, &option.id),
                })
                .collect(),
        };
        match packages
            .iter_mut()
            .find(|lists| lists.packages == pick.packages)
        {
            Some(lists) => lists.sections.push(section),
            None => packages.push(PackageLists {
                packages: &pick.packages,
                sections: vec![section],
            }),
        }
    }
    packages
}

/// The options of `pick` in the order the dialog lists them.
fn in_shown_order(pick: &Pick) -> Vec<&PickOption> {
    let started = pick
        .preselected
        .as_deref()
        .filter(|_| pick.kind == ALFONSO)
        .unwrap_or_default();
    card_picks::ticked_first(&pick.options, |option| started.contains(&option.id))
}

/// Picks or unpicks option `id` of the list `key` in `picked`, within the
/// list's counts. Says whether anything changed.
pub(super) fn toggle(picks: &[Pick], picked: &mut Selections, key: &str, id: &str) -> bool {
    let Some(section) = picks.iter().find(|pick| pick.key == key).map(Pick::section) else {
        return false;
    };
    let ids = picked.entry(key.to_owned()).or_default();
    let changed = card_picks::toggle(&section, ids, id);
    if ids.is_empty() {
        picked.remove(key);
    }
    changed
}
