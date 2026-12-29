//! How the dialog for several updates draws, from what core says it shows
//! (`alfonso_core::panes::catalog::review::update_all::View`): on top the
//! packages whose access changes, each with a box to tick and the changes as
//! its own review draws them, then the packages that are updated as they
//! are, then the ones left out with the reason and their own review's
//! button. The list scrolls inside the dialog; its buttons stay.
//!
//! It is made of the review dialog's own parts: its captions, panels, cards
//! and foot. A frame only reads the app; what a press does is decided again
//! when it is handled.

use alfonso_core::panes::catalog::review::present;
use alfonso_core::panes::catalog::review::update_all::{
    ASK_FOR_MORE, Asking, Drawn, LEFT_OUT, Left, Row, UNCHANGED, View,
};
use alfonso_core::panes::catalog::review::{self as rules, Operation};
use rune::{Cursor, El, Tx, col, row};

use super::super::update_all::{
    self as driver, ACT, BODY_KEY, CANCEL, Opened, UPDATE, review_key, tick_key,
};
use super::{
    BODY, S4, S8, S10, S12, S16, TAB, TEXT, callout, free_line, gap, name_and_version, part_title,
    plugin, point_line, sheet, stacked, under_heading, words,
};
use crate::dialog::{Foot, Frame, Ground, Head, Hint, Weight, foot_action};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size};
use crate::ui::scale::{PACKAGE_DIALOG, PACKAGE_NARROW};
use crate::ui::tick::{MARK, tick_box};

/// The dialog over a window `window_width` points wide.
pub(crate) fn draw(s: &InWindow, opened: &Opened, window_width: f32) -> Frame {
    let p = &s.palette;
    let narrow = window_width < PACKAGE_NARROW;
    let id = opened.dialog.id();
    let (view, drawn) = driver::shown(s, opened);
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
        .key(BODY_KEY)
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .px(S16)
        .pb(S12)
        .gap(gap(narrow));
    if let Some(notice) = view.notice.as_ref().filter(|_| setup.is_none()) {
        body = body.child(callout(s, "update-all-notice", &notice.words, ""));
    }
    if let Some(point) = &view.point {
        let press = move |s: &mut App, act, tx: &mut Tx| driver::act_pressed(s, id, act, tx);
        body = body.child(point_line(s, point, ACT, press));
    }
    if !view.asks.is_empty() {
        let mut asks = col().w_full().min_w(0.).gap(gap(narrow));
        for one in &view.asks {
            asks = asks.child(asking(s, id, one, narrow));
        }
        body = body.child(under_heading(sheet::caption(s, ASK_FOR_MORE), asks));
    }
    if !view.rows.is_empty() {
        let rows = view.rows.iter().map(|one| updated(s, one)).collect();
        let list = group(s, "update-all-rows", UNCHANGED, rows);
        body = body.child(if view.headed {
            under_heading(sheet::caption(s, UNCHANGED), list)
        } else {
            list
        });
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
    let mut foot = foot(s, id, &view, drawn);
    if let Some(line) = setup {
        foot.note = None;
        foot.over = Some(crate::ui::setup_offer::element(
            s,
            "catalog-update-all-setup-operator-prompt",
            &line,
            |note| words(s, note, BODY, p.page_warning),
        ));
    }
    let mut head = Head::new(s, view.heading.clone());
    head.close_on_return = true;
    Frame {
        width: PACKAGE_DIALOG,
        label: view.heading,
        ground: Ground::Flat(p.paper),
        focus_surface: true,
        scroll: true,
        head,
        body,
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

/// A package that asks for more: its box, its name and versions, and what
/// changes in its access as its own review draws it. A press anywhere on the
/// line ticks it.
fn asking(s: &InWindow, id: u64, one: &Asking, narrow: bool) -> El {
    let p = &s.palette;
    let package = one.row.package.clone();
    let versions = one.row.versions();
    let line = row()
        .key(tick_key(&one.row.package))
        .role("checkbox")
        .label(format!("{}, {versions}", one.row.name))
        .checked(one.ticked)
        .focusable(true)
        .tab_index(TAB)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        .px(S12)
        .py(S8)
        .hover(p.sheet_2)
        .child(tick_box(p, one.ticked, true))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .gap(S4)
                .child(named(s, &one.row.name, &versions, &one.row.package))
                .children(brought(s, &one.row)),
        );
    let line = crate::ui::pressable(line, move |s: &mut App, tx: &mut Tx| {
        driver::tick_pressed(s, id, &package, tx)
    });
    // What changes stands in from the package's own line, under its name, so
    // that two packages in this list keep their changes apart.
    let mut changes = col()
        .w_full()
        .min_w(0.)
        .pl(if narrow { S12 } else { S12 + MARK + S10 })
        .gap(gap(narrow));
    for (at, shown) in present::access_changes(&one.shown, &one.row.package)
        .iter()
        .enumerate()
    {
        changes = changes
            .children(shown.warning.as_ref().map(|warning| {
                callout(
                    s,
                    &format!("update-all-warning-{}-{at}", one.row.package),
                    &warning.label,
                    warning.body.as_deref().unwrap_or(""),
                )
            }))
            .child(plugin::card_with(s, &shown.plugin, narrow, &[], Vec::new()));
    }
    col()
        .key(format!("update-all-ask-{}", one.row.package))
        .role("group")
        .label(one.row.name.clone())
        .w_full()
        .min_w(0.)
        .gap(gap(narrow))
        .child(sheet::panel(p).child(line))
        .child(changes)
}

/// A package left out: its name, why, and the button that closes this
/// dialog and opens its own review.
fn left(s: &App, id: u64, one: &Left) -> El {
    let p = &s.palette;
    let package = one.row.package.clone();
    let (from, to) = (one.row.from.clone(), one.row.to.clone());
    let label = alfonso_core::panes::settings::updates::REVIEW_UPDATE;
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
fn foot(s: &App, id: u64, view: &View, drawn: Drawn) -> Foot {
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
                    if ready {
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
