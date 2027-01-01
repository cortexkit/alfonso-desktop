//! The update list, with additional access under the packages that need it
//! and the full changes in each row's disclosure. The list scrolls; the
//! buttons and what their press allows stay in view.
//!
//! It is made of the review dialog's own parts: its captions, panels, cards
//! and foot. A frame only reads the app; what a press does is decided again
//! when it is handled.

use alfonso_core::panes::catalog::review::present;
use alfonso_core::panes::catalog::review::update_all::{
    CAN_DO_MORE, CHANGED, Drawn, LEFT_OUT, Left, Row, SCROLL, View,
};
use alfonso_core::panes::catalog::review::{self as rules, Operation};
use rune::{Cursor, El, ScrollSpec, Span, Tx, col, rich, row};

use super::super::update_all::{
    self as driver, ACT, BODY_KEY, CANCEL, Opened, READ_ON, UPDATE, details_key, review_key, sight,
    tick_key,
};
use super::{
    BODY, S4, S8, S10, S12, S16, TAB, TEXT, callout, free_line, gap, name_and_version, part_title,
    plugin, point_line, sheet, stacked, under_heading, words,
};
use crate::dialog::{Foot, Frame, Ground, Head, Hint, Weight, foot_action};
use crate::state::{App, InWindow};
use crate::ui::SEMIBOLD;
use crate::ui::action::{self, Size};
use crate::ui::scale::{PACKAGE_DIALOG, PACKAGE_NARROW, S2, TITLE};
use crate::ui::tick::tick_box;

mod details;

// Match the room above and below each row, whether the text wraps or not.
const ROW_PAD: f32 = 13.;
const CHEVRON: f32 = 18.;

/// The dialog over a window `window_width` points wide.
pub(crate) fn draw(s: &InWindow, opened: &Opened, window_width: f32) -> Frame {
    let p = &s.palette;
    let narrow = window_width < PACKAGE_NARROW;
    let id = opened.dialog.id();
    let held = driver::waiting(s, opened);
    let waiting = held.is_some();
    let (view, drawn) = held.unwrap_or_else(|| driver::shown(s, opened));
    let setup = view
        .notice
        .as_ref()
        .filter(|_| opened.dialog.cannot_ask())
        .and_then(|notice| {
            use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};
            let line = crate::ui::setup_offer::cannot_ask(
                s,
                presence_words(PRESENCE_UNAVAILABLE).unwrap_or(""),
                &notice.words,
            );
            line.button.then_some(line)
        });
    let mut body = col()
        // The frame scrolls the whole list, which never shrinks to fit.
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .px(S16)
        // The permission line has its own inset from the end of the list.
        .pb(if view.permission.is_some() { 0. } else { S12 })
        .gap(gap(narrow));
    if let Some(notice) = view.notice.as_ref().filter(|_| setup.is_none()) {
        body = body.child(callout(s, "update-all-notice", &notice.words, ""));
    }
    if let Some(point) = &view.point {
        let press = move |s: &mut App, act, tx: &mut Tx| driver::act_pressed(s, id, act, tx);
        body = body.child(point_line(s, point, ACT, press));
    }
    if !view.rows.is_empty() {
        let revision = drawn.revisions().0;
        let key = if view.rows[0].ticked.is_some() {
            "update-all-rows"
        } else {
            "update-all-results"
        };
        let rows = view
            .rows
            .iter()
            .map(|one| match one.ticked {
                Some(ticked) => package(s, id, revision, one, ticked, narrow, waiting),
                None => updated(s, one),
            })
            .collect();
        body = body.child(group(s, key, "Package updates", rows));
    }
    if !view.left.is_empty() {
        let rows = view.left.iter().map(|one| left(s, id, one)).collect();
        body = body.child(under_heading(
            sheet::caption(s, LEFT_OUT),
            group(s, "update-all-left", LEFT_OUT, rows),
        ));
    }
    if let Some(last) = &view.last {
        body = body.child(free_line(s, last, p.ink_3).key("update-all-last"));
    }
    let mut foot = foot(s, id, &view, drawn, waiting);
    if let Some(line) = setup {
        foot.note = None;
        let offer = crate::ui::setup_offer::element(
            s,
            "catalog-update-all-setup-operator-prompt",
            &line,
            |note| words(s, note, BODY, p.page_warning),
        );
        foot.over = Some(
            col()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .children(foot.over.take())
                .child(offer),
        );
    }
    let mut head = Head::new(s, view.heading.clone());
    head.close_on_return = true;
    Frame {
        width: PACKAGE_DIALOG,
        label: view.heading,
        ground: Ground::Flat(p.paper),
        focus_surface: true,
        scroll: false,
        head,
        body: sight::viewport(
            s,
            col()
                .key(BODY_KEY)
                .w_full()
                .min_h(0.)
                .shrink()
                .scroll(ScrollSpec::default())
                .child(body),
        ),
        foot,
    }
}

/// `rows` in one panel, a rule between each two.
fn group(s: &App, key: &'static str, label: &'static str, rows: Vec<El>) -> El {
    sheet::panel(&s.palette)
        .key(key)
        .role("list")
        .label(label)
        .px(S12)
        .child(stacked(s, rows))
}

/// "Board tidy  9.0.2 → 9.0.3": a package's name and, quieter, what follows
/// it, kept whole on a line each where both don't fit on one.
fn named(s: &App, name: &str, after: &str, exact: &str) -> El {
    // The tooltip says which package a title stands for.
    let exact = (exact != name).then_some(exact);
    name_and_version(s, name, after, exact).w_full()
}

/// The lines under a package's name: the packages it brings with it.
fn brought(s: &App, one: &Row) -> Vec<El> {
    one.brought
        .iter()
        .map(|brought| {
            let title = part_title(s, &brought.package);
            let line = words(s, &brought.line(title), TEXT, s.palette.ink_3);
            match brought.exact(title) {
                Some(exact) => line
                    .role("text")
                    .label(format!("{}, {exact}", brought.line(title)))
                    .help(exact),
                None => line,
            }
        })
        .collect()
}

/// A package that is updated without a question, with how it stands on this
/// computer once the update was saved.
fn updated(s: &App, one: &Row) -> El {
    let p = &s.palette;
    let versions = one.versions();
    let mut spoken = format!("{}, {versions}", one.name);
    if let Some(mark) = one.mark {
        spoken.push_str(", ");
        spoken.push_str(mark);
    }
    row()
        .key(format!("update-all-row-{}", one.package))
        .role("listitem")
        .label(spoken)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .py(S8)
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S4)
                .child(named(s, &one.name, &versions, &one.package))
                .children(brought(s, one)),
        )
        .children(one.mark.map(|mark| words(s, mark, TEXT, p.ink_2).nowrap()))
}

/// A tick changes only the set. The rest of the heading (including its
/// summary) is a separate control that opens the details.
fn package(
    s: &InWindow,
    id: u64,
    revision: u64,
    one: &Row,
    ticked: bool,
    narrow: bool,
    waiting: bool,
) -> El {
    let p = &s.palette;
    let versions = one.versions();
    let tick = row()
        .key(tick_key(&one.package))
        .role("checkbox")
        .label(format!("Include {}, {versions}", one.name))
        .checked(ticked)
        .focusable(true)
        .tab_index(TAB)
        .cursor(Cursor::Pointer)
        .min_h(BODY.line_px())
        .center_y()
        .child(tick_box(p, ticked, true));
    let package = one.package.clone();
    let tick = if waiting {
        action::dim_waiting(tick).focusable(false)
    } else {
        crate::ui::pressable(tick, move |s: &mut App, tx: &mut Tx| {
            driver::tick_pressed(s, id, &package, tx)
        })
    };
    let (preview, description) = preview(s, one, revision);
    let heading = row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(
            named(s, &one.name, &versions, &one.package)
                .grow(1.)
                .shrink()
                .a11y_hidden(),
        )
        .child(
            row().h(TITLE.line_px()).center_y().child(
                crate::ui::icon(
                    if one.expanded {
                        &crate::icons::CHEVRON_UP
                    } else {
                        &crate::icons::CHEVRON_DOWN
                    },
                    CHEVRON,
                    p.ink_2,
                )
                .a11y_hidden(),
            ),
        );
    let has_words = !preview.is_empty() || one.changed;
    let header = col()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S2)
        .key(details_key(&one.package))
        .role("button")
        .label(format!("Details for {}, {versions}", one.name))
        .description(description)
        .expanded(one.expanded)
        .focusable(true)
        .tab_index(TAB)
        .cursor(Cursor::Pointer)
        .child(heading)
        .children(has_words.then(|| {
            col()
                .w_full()
                .min_w(0.)
                .pr(S8 + CHEVRON)
                .gap(S2)
                .children(preview)
                .children(one.changed.then(|| words(s, CHANGED, BODY, p.ink_3)))
        }));
    let package = one.package.clone();
    let header = if waiting {
        action::dim_waiting(header).focusable(false)
    } else {
        crate::ui::pressable(header, move |s, tx| {
            driver::details_pressed(s, id, &package, tx)
        })
    };
    col()
        .key(format!("update-all-row-{}", one.package))
        .role("listitem")
        .w_full()
        .min_w(0.)
        .py(ROW_PAD)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S10)
                .child(tick)
                .child(header),
        )
        .children(one.expanded.then(|| details::body(s, one, narrow)))
}

fn preview(s: &InWindow, one: &Row, revision: u64) -> (Vec<El>, String) {
    let p = &s.palette;
    if one.more.lines.is_empty() {
        let lines = one
            .shown
            .as_ref()
            .and_then(|review| review.notes(&one.package))
            .and_then(|notes| notes.entries.first())
            .into_iter()
            .flat_map(|note| note.changes.iter().take(2));
        let text = lines.cloned().collect::<Vec<_>>().join("\n");
        let preview = (!text.is_empty()).then(|| words(s, &text, BODY, p.ink_3).a11y_hidden());
        return (preview.into_iter().collect(), text);
    }
    let line = format!("{CAN_DO_MORE}  {}", one.more.lines.join(" "));
    let summary = rich(
        line.clone(),
        vec![
            Span::new(0, CAN_DO_MORE.len())
                .weight(SEMIBOLD)
                .color(p.ask_ink),
        ],
    )
    .font(BODY)
    .color(p.ink)
    .w_full()
    .min_w(0.)
    .wrap_anywhere()
    .a11y_hidden();
    let (children, spoken) = if one.more.allow_again {
        let access = present::FONSOS_NEED_ACCESS;
        (
            vec![summary, words(s, access, BODY, p.ink_3).a11y_hidden()],
            format!("{line} {access}"),
        )
    } else {
        (vec![summary], line)
    };
    let summary = col().w_full().min_w(0.).children(children);
    let summary = if one.needs_sight {
        sight::summary(s, summary, &one.package, revision)
    } else {
        summary
    };
    (vec![summary], spoken)
}

/// A package left out: its name, why, and the button that closes this
/// dialog and opens its own review.
fn left(s: &App, id: u64, one: &Left) -> El {
    let p = &s.palette;
    let package = one.row.package.clone();
    let (from, to) = (one.row.from.clone(), one.row.to.clone());
    let label = "Review…";
    let button = action::button(p, label, action::Weight::Plain, Size::Compact, true)
        .key(review_key(&one.row.package))
        .label(format!("{label} {}", one.row.name))
        .tab_index(TAB);
    row()
        .key(format!("update-all-left-{}", one.row.package))
        .role("listitem")
        .label(format!("{}, {}", one.row.name, one.reason))
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .py(S8)
        .child(col().min_w(0.).shrink().grow(1.).child(named(
            s,
            &one.row.name,
            &one.reason,
            &one.row.package,
        )))
        .child(crate::ui::pressable(
            button,
            move |s: &mut App, tx: &mut Tx| driver::review_pressed(s, id, &package, &from, &to, tx),
        ))
}

/// The foot: Esc, Cancel (or Close, or Done), and the button that approves
/// exactly the packages over it. Return is that button's only while it has
/// the keyboard.
fn foot(s: &App, id: u64, view: &View, drawn: Drawn, waiting: bool) -> Foot {
    const RETURN: &[&str] = &["Return"];
    let confirm = view.confirm.as_ref();
    let ready = drawn.ready() && confirm.is_some_and(|confirm| confirm.enabled);
    let mut hints: Vec<Hint> = Vec::new();
    if ready {
        hints.push((RETURN, rules::words::confirm_hint(Operation::Update)));
    }
    let mut foot = Foot::new(hints);
    foot.cancel = confirm.is_some();
    foot.escape_action(view.close);
    foot.note = view
        .busy
        .clone()
        .or_else(|| confirm.and_then(|confirm| confirm.held).map(str::to_owned));
    if let Some(permission) = &view.permission {
        let line = words(s, permission, BODY, s.palette.ink_3);
        foot.over = Some(if permission == SCROLL {
            let control = line
                .key(READ_ON)
                .label(SCROLL)
                .role("button")
                .focusable(true)
                .tab_index(TAB)
                .cursor(Cursor::Pointer);
            crate::ui::pressable(control, |s, tx| driver::read_on(s, tx))
        } else {
            line
        });
    }
    foot.actions.push(
        foot_action(s, CANCEL, view.close, Weight::Plain).bind(|control| {
            crate::ui::pressable(
                control
                    .focusable(true)
                    .tab_index(TAB)
                    .cursor(Cursor::Pointer),
                crate::dialog::close_pressed,
            )
        }),
    );
    if let Some(confirm) = confirm {
        let weight = if ready {
            Weight::Primary
        } else {
            Weight::Preparing
        };
        let (revision, connection, inventory) = drawn.revisions();
        foot.actions.push(
            foot_action(s, UPDATE, &confirm.words, weight)
                .bind(move |control| {
                    let control = control.focusable(ready).disabled(!ready).tab_index(TAB);
                    if waiting {
                        action::dim_waiting(control)
                    } else if ready {
                        crate::ui::pressable(control.cursor(Cursor::Pointer), move |s, tx| {
                            driver::update_pressed(s, id, &drawn, tx)
                        })
                    } else {
                        control
                    }
                })
                .for_review(id, revision, connection, Some(inventory), ready),
        );
    }
    foot
}
