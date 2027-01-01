//! The words beside a package in a review of several updates, and the facts
//! that have to match before those words can stand for a replacement review.

use super::super::assess::TEMPLATE_CHANGED;
use super::{
    ACCESS_CHANGES, ACTION_CHANGES, FONSOS_NEED_ACCESS, NewAccess, RowChange, Together,
    access_changes, brought,
};

pub fn flow_details<'a>(
    review: &'a Together,
    package: &str,
) -> impl Iterator<Item = super::FlowView<'a>> {
    let brought = review
        .brought(package)
        .map(|line| &line.name)
        .collect::<Vec<_>>();
    review
        .assessment
        .cards()
        .filter(move |card| card.package == package || brought.contains(&&card.package))
        .map(|card| super::flow(card, false, false))
}

/// A flow's access changes, including those of the packages it brings with it.
pub fn flows<'a>(review: &'a Together, package: &str) -> impl Iterator<Item = &'a NewAccess> {
    let brought = review
        .brought(package)
        .map(|line| &line.name)
        .collect::<Vec<_>>();
    review
        .assessment
        .new_access
        .iter()
        .filter(move |flow| flow.package == package || brought.contains(&&flow.package))
}

/// The summary of what an update can newly do and whether any plugin in it
/// will need permission to be given again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct More {
    pub lines: Vec<String>,
    pub allow_again: bool,
}

fn sentence(text: &str) -> String {
    if text.ends_with(['.', '?', '!', '…']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

pub fn more(review: &Together, package: &str) -> More {
    let mut more = More::default();
    for flow in flows(review, package) {
        let growth = review.growth(&flow.package);
        let generic_template = !growth.is_empty()
            && growth.iter().all(|row| row.kind == "template_changed")
            && flow.lines.iter().all(|line| line.words == TEMPLATE_CHANGED);
        let lines = if generic_template {
            review
                .notes(&flow.package)
                .and_then(|notes| notes.entries.first())
                .map(|note| {
                    note.changes
                        .iter()
                        .map(|line| sentence(line))
                        .collect::<Vec<_>>()
                })
                .filter(|lines| !lines.is_empty())
        } else {
            None
        };
        let lines = lines.unwrap_or_else(|| {
            flow.lines
                .iter()
                .map(|line| sentence(&line.words))
                .collect()
        });
        if flow.package == package {
            more.lines.extend(lines);
        } else {
            more.lines
                .push(format!("{}: {}", flow.title, lines.join(" ")));
        }
    }
    for shown in access_changes(review, package) {
        let plugin = shown.plugin;
        let mut lines = plugin
            .groups
            .iter()
            .filter(|group| matches!(group.caption, ACTION_CHANGES | ACCESS_CHANGES))
            .flat_map(|group| &group.rows)
            .filter_map(|row| {
                let change = row.change?;
                matches!(change, RowChange::New | RowChange::Changed).then(|| {
                    (
                        change,
                        format!("{}: {}", change.words(), sentence(&row.title)),
                    )
                })
            })
            .collect::<Vec<_>>();
        if lines.is_empty() {
            continue;
        }
        lines.sort_by_key(|(change, _)| *change != RowChange::New);
        let lines = lines.into_iter().map(|(_, line)| line);
        more.allow_again |= plugin.fonso_access == Some(FONSOS_NEED_ACCESS);
        if plugin.card.package == package {
            more.lines.extend(lines);
        } else {
            more.lines.push(format!(
                "{}: {}",
                plugin.title,
                lines.collect::<Vec<_>>().join(" ")
            ));
        }
    }
    more
}

/// The check compares both the words and their service facts. Two operations
/// can have the same title, and template notes need not name the changed item.
pub fn same_change(a: &Together, b: &Together, package: &str) -> bool {
    let plugins = |review: &Together| {
        access_changes(review, package)
            .into_iter()
            .map(|shown| {
                let plugin = shown.plugin;
                (
                    shown.warning,
                    plugin.card.package.clone(),
                    plugin.card.version.clone(),
                    plugin.card.update.clone(),
                    plugin.card.connector.clone(),
                    plugin.facts,
                    plugin.groups,
                    plugin.fonso_access,
                )
            })
            .collect::<Vec<_>>()
    };
    let flows = |review: &Together| {
        flows(review, package)
            .map(|flow| (flow.clone(), review.growth(&flow.package).to_vec()))
            .collect::<Vec<_>>()
    };
    let archives = |review: &Together| {
        review
            .assessment
            .comparable
            .iter()
            .filter(|pair| {
                pair.package == package
                    || review
                        .brought(package)
                        .any(|line| line.name == pair.package)
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    a.moved_from(package) == b.moved_from(package)
        && brought(a, package) == brought(b, package)
        && archives(a) == archives(b)
        && flows(a) == flows(b)
        && plugins(a) == plugins(b)
        && more(a, package) == more(b, package)
}
