//! Changes is the short reading of a single update. The two tabs share one
//! review, including the choices, source reads and exact file comparisons.

use super::*;
use crate::ui::scale::S24;

pub(super) fn tabs(s: &InWindow, shown: &rules::Reviewed, changes: bool) -> El {
    let p = &s.palette;
    let id = shown.opening().id;
    row()
        .role("tablist")
        .label("Package update")
        .w_full()
        .min_w(0.)
        .gap(S24)
        .px(S4)
        .pt(S6)
        .children(
            [("Changes", false), ("Details", true)].map(|(label, details)| {
                let picked = changes != details;
                let review = shown.review().review_id.clone();
                col()
                    .key(format!("catalog-update-{}", label.to_lowercase()))
                    .role("tab")
                    .label(label)
                    .checked(picked)
                    .focusable(true)
                    .tab_index(TAB)
                    .press_on_return()
                    .cursor(Cursor::Pointer)
                    .gap(S6)
                    .child(
                        text(label)
                            .font(if picked { TITLE } else { BODY })
                            .color(if picked { p.ink } else { p.ink_2 })
                            .a11y_hidden(),
                    )
                    .child(
                        rune::el()
                            .w_full()
                            .h(S2)
                            .fill(if picked {
                                p.ink
                            } else {
                                rune::Color::TRANSPARENT
                            })
                            .a11y_hidden(),
                    )
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        super::super::select_tab(s, id, &review, details, tx)
                    })
            }),
        )
}

pub(super) fn notes(s: &InWindow, shown: &rules::Reviewed) -> El {
    let p = &s.palette;
    let mut list = col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .child(words(s, "What’s new", crate::ui::scale::HEADING, p.ink).px(S4));
    let mut count = 0;
    let root = &shown.opening().package;
    for package in shown
        .review()
        .packages
        .iter()
        .filter(|v| &v.name == root)
        .chain(shown.review().packages.iter().filter(|v| &v.name != root))
    {
        let (Some(log), Some(publisher)) = (&package.changelog, &package.publisher) else {
            continue;
        };
        let author = if publisher.first_party() {
            "CortexKit"
        } else {
            publisher.scope.as_str()
        };
        let by = if &package.name == root {
            format!("From {author}")
        } else {
            format!("{} · From {author}", package.name)
        };
        let mut card = col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .px(S16)
            .py(S16)
            .child(words(s, &by, TITLE, p.ink_2));
        card = note_entries(s, card, log, &package.name != root);
        list = list.child(sheet::panel(p).child(card));
        count += 1;
    }
    if count == 0 {
        list = list.child(free_line(
            s,
            "No release notes are available. See Details to compare files.",
            p.ink_2,
        ));
    }
    list
}

pub(super) fn note_entries(
    s: &App,
    mut card: El,
    log: &alfonso_core::wire::projects::review::body::Changelog,
    show_version: bool,
) -> El {
    let p = &s.palette;
    for entry in &log.entries {
        if show_version || log.entries.len() > 1 {
            card = card.child(words(s, &entry.version, TITLE, p.ink).pt(S4));
        }
        for line in &entry.changes {
            card = card.child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(words(s, "•", BODY, p.ink_3))
                    .child(
                        words(s, line, BODY, p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .wrap_anywhere(),
                    ),
            );
        }
    }
    if log.earlier_missing {
        card = card.child(words(s, "Earlier changes may be missing.", TEXT, p.ink_3));
    }
    card
}
