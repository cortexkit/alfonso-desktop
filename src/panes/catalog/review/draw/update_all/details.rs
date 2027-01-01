//! A row's full notes and access changes. Nothing in the disclosure starts
//! a new review or changes what is selected.

use super::*;
use crate::ui::scale::S6;

pub(super) fn body(s: &InWindow, one: &Row, narrow: bool) -> El {
    let p = &s.palette;
    let mut details = col()
        .w_full()
        .min_w(0.)
        .pt(S8)
        .pl(crate::ui::tick::MARK + S10)
        .gap(gap(narrow))
        .key(format!("update-all-open-{}", one.package))
        .child(words(s, &one.package, TEXT, p.ink_3));
    if let Some(review) = &one.shown {
        if let Some(log) = review.notes(&one.package) {
            let notes =
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .child(words(s, "What’s new", TITLE, p.ink));
            details = details.child(super::super::update::note_entries(s, notes, log, false));
        }
        for access in present::update_all::flows(review, &one.package) {
            let changes = col()
                .w_full()
                .min_w(0.)
                .gap(S6)
                .child(words(s, &access.title, TITLE, p.ink))
                .children(super::super::access_lines(s, access));
            details = details.child(changes);
        }
        for flow in present::update_all::flow_details(review, &one.package) {
            let facts: Vec<_> = flow
                .facts
                .into_iter()
                .filter(|fact| fact.label != "Permissions")
                .collect();
            details = details
                .child(super::super::facts(s, &facts, narrow))
                .children(super::super::card_warnings(s, &flow.warnings));
        }
        for (at, shown) in present::access_changes(review, &one.package)
            .into_iter()
            .enumerate()
        {
            details = details
                .children(shown.warning.as_ref().map(|warning| {
                    callout(
                        s,
                        &format!("update-all-warning-{}-{at}", one.package),
                        &warning.label,
                        warning.body.as_deref().unwrap_or(""),
                    )
                }))
                .child(plugin::card_with(s, &shown.plugin, narrow, &[], Vec::new()));
        }
        let skills: Vec<_> = review
            .assessment
            .line(&one.package)
            .and_then(|line| line.skills())
            .into_iter()
            .collect();
        if !skills.is_empty() {
            details = details.child(super::super::facts(s, &skills, narrow));
        }
    }
    details.children(brought(s, one))
}
