use super::super::locate::{Entry, Press, Review};
use super::*;
use crate::ui::scale::{BODY, CODE, LABEL, TITLE};
use alfonso_core::{
    panes::projects::locate::{HINT, Next, Step},
    visible_text::folder,
};

fn path(s: &App, value: &str) -> El {
    let shown = folder(value);
    let label = alfonso_core::visible_text::spoken(&shown);
    text(shown)
        .label(label)
        .font(CODE)
        .color(s.palette.ink)
        .min_w(0.)
        .wrap_anywhere()
}

// Unlike the ordinary list heading, these are the two names the person
// must be able to distinguish before they grant access.
fn title(s: &App, project: &str, computer: &str) -> El {
    col()
        .key("projects-head")
        .w_full()
        .min_w(0.)
        .child(
            text(project.to_owned())
                .font(PROJECT_TITLE)
                .color(s.palette.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            text(computer.to_owned())
                .font(PROJECT_SUBTITLE)
                .color(s.palette.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        )
}

pub(in crate::panes::projects) fn missing(
    s: &InWindow,
    pane: u64,
    entry: Entry,
    computer: &str,
) -> El {
    let p = &s.palette;
    let [check, choose] = entry.actions();
    let available = !s.panes.projects.prompted_write_pending();
    col()
        .key(format!("{}-row", choose.id()))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            row()
                .gap(S8)
                .items_start()
                .child(icon(&icons::CIRCLE_ALERT, 16., p.page_warning).a11y_hidden())
                .child(
                    col()
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .gap(S4)
                        .child(super::super::computers::computer_line(s, computer))
                        .child(path(s, &entry.source.from))
                        .child(
                            text(rules::FOLDER_MISSING)
                                .font(TITLE)
                                .color(p.page_warning)
                                .wrap(),
                        )
                        .child(text(HINT).font(TEXT).color(p.ink_2).min_w(0.).wrap()),
                ),
        )
        .child(
            row()
                .pl(S24)
                .gap(S8)
                .flex_wrap()
                .child(button(s, pane, "Check again", check, Tone::Plain, true))
                .child(
                    button(s, pane, "Locate folder…", choose, Tone::Strong, available).label(
                        format!("Locate {} on {}", folder(&entry.source.from), computer),
                    ),
                ),
        )
}

fn location(s: &InWindow, pane: u64, label: &str, value: &str, pick: Option<u64>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(
            row()
                .w_full()
                .gap(S8)
                .center_y()
                .flex_wrap()
                .child(icon(&icons::FOLDER, 16., p.ink_2).a11y_hidden())
                .child(text(label.to_owned()).font(LABEL).color(p.ink_2).grow(1.))
                .children(pick.map(|n| {
                    button(
                        s,
                        pane,
                        "Choose another…",
                        Action::Locate(Press::Pick(n)),
                        Tone::Plain,
                        true,
                    )
                })),
        )
        .child(path(s, value))
}

pub(super) fn review(s: &InWindow, pane: u64, review: &Review) -> El {
    let p = &s.palette;
    let name = folder(&review.entry().source.name);
    let computer = folder(&review.entry().computer);
    let step = &review.step;
    let has_update = review.has_update(s);
    let number = review.number;
    let done = *step == Step::Updated;
    let close = button(
        s,
        pane,
        step.close(),
        Action::Locate(Press::Back(number)),
        if done { Tone::Strong } else { Tone::Plain },
        true,
    );
    let mut page = col()
        .key(format!("locate-review-{number}"))
        .w_full()
        .min_w(0.)
        .gap(S16);
    if done {
        return page
            .child(title(s, "Folder updated", &format!("{name} · {computer}")))
            .child(
                row()
                    .gap(S8)
                    .center_y()
                    .child(icon(&icons::CIRCLE_CHECK, 16., p.ok))
                    .child(path(s, review.to()).shrink()),
            )
            .child(
                text(format!("{name} now uses this folder. No files were moved."))
                    .font(BODY)
                    .color(p.ink_2)
                    .wrap_anywhere(),
            )
            .child(row().justify_end().child(close));
    }
    page = page
        .child(title(
            s,
            &format!("Update the folder for {name}"),
            &computer,
        ))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .px(S16)
                .py(S12)
                .radius(RADIUS_CARD)
                .border(1., p.rule)
                .border_layout()
                .child(location(
                    s,
                    pane,
                    "Previous location",
                    &review.entry().source.from,
                    None,
                ))
                .child(row().w_full().h(1.).fill(p.rule))
                .child(location(
                    s,
                    pane,
                    "New location",
                    review.to(),
                    step.choose().then_some(number),
                )),
        );
    if let Some((title, words)) = step.explanation(&name, &review.entry().source.from, has_update) {
        page = page.child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .px(S12)
                .py(S10)
                .radius(RADIUS_CARD)
                .fill(p.ask_wash)
                .child(text(title).font(TITLE).color(p.ink).wrap_anywhere())
                .child(text(words).font(BODY).color(p.ink_2).wrap_anywhere()),
        );
    }
    let mut actions = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S8)
        .center_y()
        .justify_end();
    let next = step.next(has_update);
    if matches!(next, Some(Next::Approve | Next::Confirm)) {
        page = page.child(text(format!("{name} keeps its Fonsos and memories. Its Fonsos can read and change files in the new folder. Alfonso won’t move any files.")).font(BODY).color(p.ink).wrap_anywhere());
    }
    actions = actions.child(close);
    if let Some(next) = next {
        let action = button(
            s,
            pane,
            next.label(),
            Action::Locate(Press::Next(number, next)),
            Tone::Strong,
            true,
        );
        actions = actions.child(if review.checking {
            crate::ui::action::dim_waiting(action)
        } else {
            action
        });
    }
    page.child(actions)
}
