//! A plugin's part of the review, as core lays it out: the permissions it
//! requests or how its update changes them, the actions its update
//! adds, changes or removes, what happens to the Fonsos' permission to use it, and then its
//! card under its own caption. A plugin with none of these is its card
//! alone, under the module's caption drawn before it.
//!
//! Every permission and action stands on its own row, its words wrapping
//! anywhere, so a long scope or a list of dozens reads in full as the
//! review scrolls.

use alfonso_core::panes::catalog::review::present::{self, Group, GroupRow, PluginView, RowChange};
use alfonso_core::panes::catalog::review::{self as rules};
use rune::{El, Key, KeyEvent, Mods, TextStyle, Tx, col, row};

use super::{
    CONTENT_TEST, Opened, card_warnings, compare, fact_rows, row_pad, rows_edge, stacked,
    under_heading, value_row, words,
};
use crate::panes::ask_dialog::approval_view::{self as sheet};
use crate::state::{App, InWindow};
use crate::ui::SEMIBOLD;
use crate::ui::scale::{BODY, GROUP_BELOW, REVIEW_CARD_INSET, S12, S24, TEXT, TITLE};

/// The dialog's scrolling body, which a group's keys move.
const BODY_SCROLL: &str = "dialog-content";

/// The test id of the title a plugin's card names itself by.
pub(crate) const PLUGIN_TITLE_TEST: &str = "review-plugin-title";

/// The room above each line under a row's title.
const LINE_GAP: f32 = 1.;

/// A permission's label, an action's name and a line's lead: the body's
/// size, drawn stronger.
const STRONG: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..BODY
};

/// The plugin's groups, its line on Fonso access and its caption, then its
/// card: the service it connects to, its address (or the two addresses of
/// an update), what its tools may do, its warnings and its comparison.
/// Each group and the card stand under their captions, the group spacing
/// apart, a group's note the same spacing under it; the review's gap
/// stands between one part and the next.
pub(super) fn card(
    s: &InWindow,
    opened: &Opened,
    shown: &rules::Reviewed,
    view: &PluginView<'_>,
    narrow: bool,
    connected: &[&str],
) -> El {
    let compared = view
        .comparable
        .then(|| compare(s, opened, shown, &view.card.package));
    card_with(s, view, narrow, connected, compared.unwrap_or_default())
}

/// The same with what stands under the card's rows (`compared`) already
/// drawn, for a dialog that offers no comparison.
pub(super) fn card_with(
    s: &InWindow,
    view: &PluginView<'_>,
    narrow: bool,
    connected: &[&str],
    compared: Vec<El>,
) -> El {
    let p = &s.palette;
    let card = view.card;
    let key = format!("{}@{}", card.package, card.version);
    // The card names itself and its publisher unless the review's heading
    // already says the same.
    let head = (view.show_title || view.show_publisher).then(|| {
        row()
            .test_id(CONTENT_TEST)
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .items_start()
            .py(row_pad(narrow))
            // A long title and a long publisher each take a line of their
            // own; the publisher stands at the row's end while both fit.
            .children(view.show_title.then(|| {
                words(s, view.title, TITLE, p.ink)
                    .pr(S12)
                    .test_id(PLUGIN_TITLE_TEST)
            }))
            .child(row().grow(1.))
            .children(
                view.show_publisher
                    .then(|| words(s, &view.publisher(), BODY, p.ink_2)),
            )
    });
    let mut rows: Vec<El> = head.into_iter().collect();
    rows.extend(fact_rows(s, &view.facts, connected, narrow));
    rows.extend(
        card_warnings(s, &view.warnings)
            .map(|warnings| warnings.test_id(CONTENT_TEST).py(row_pad(narrow))),
    );
    let copy = col()
        .w_full()
        .min_w(0.)
        .px(REVIEW_CARD_INSET)
        .py(rows_edge(narrow))
        .child(stacked(s, rows));
    let panel = sheet::panel(p)
        .key(format!("catalog-review-plugin-{key}"))
        .child(copy)
        .children(compared);
    let Some(caption) = view.caption else {
        return panel;
    };
    let mut part = col()
        .key(format!("catalog-review-plugin-part-{key}"))
        .w_full()
        .min_w(0.)
        .gap(super::gap(narrow));
    for (at, one) in view.groups.iter().enumerate() {
        part = part.child(group(s, &key, at, one, narrow));
    }
    part.children(
        view.fonso_access
            .map(|access| fonso_access(s, &key, access, narrow)),
    )
    .child(under_heading(sheet::caption(s, caption), panel))
}

/// A permission or action list can be taller than the dialog. Give the group
/// one Tab stop so the keyboard can scroll past its otherwise unfocusable rows.
/// Its caption stands over it and its note under it, the group spacing
/// apart.
fn group(s: &App, key: &str, at: usize, group: &Group, narrow: bool) -> El {
    let p = &s.palette;
    let lines = group
        .rows
        .iter()
        .enumerate()
        .map(|(index, item)| {
            line(s, item, narrow).key(format!("catalog-review-access-{key}-{at}-row-{index}"))
        })
        .collect();
    let rows = sheet::panel(p)
        .key(format!("catalog-review-access-{key}-{at}"))
        .px(REVIEW_CARD_INSET)
        .py(rows_edge(narrow))
        .role("list")
        .label(group.caption.to_owned())
        .focusable(true)
        .tab_index(super::TAB)
        .on_key(scroll_body)
        .child(stacked(s, lines));
    col()
        .w_full()
        .min_w(0.)
        .gap(GROUP_BELOW)
        .child(sheet::caption(s, group.caption))
        .child(rows)
        .children(group.note.as_deref().map(|note| {
            words(s, note, BODY, p.ink_2)
                .px(super::LINE_INSET)
                .key(format!("catalog-review-access-note-{key}-{at}"))
        }))
}

/// What a group's keys do while it has the keyboard: Page Up and Page Down
/// move the dialog's body a page, Home and End to its ends, and the arrows
/// a line. Every other key, Tab and Escape among them, goes on to the
/// dialog.
fn scroll_body(_: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let body = BODY_SCROLL.to_owned();
    match ev.key {
        Key::PageUp => tx.scroll_page(body, -1),
        Key::PageDown => tx.scroll_page(body, 1),
        // More pages than any review holds: the move stops at the end.
        Key::Home => tx.scroll_page(body, -100_000),
        Key::End => tx.scroll_page(body, 100_000),
        Key::Up => tx.scroll_by(body, 0., -S24),
        Key::Down => tx.scroll_by(body, 0., S24),
        _ => return false,
    }
    true
}

/// One permission or action: what the update does to it in the review's
/// label column, then its label or title over what it could do before and
/// after, from the value column on. Its exact scope or name, where the title
/// stands in its place, is in the row's tooltip. A row the update
/// names no change for stands at the card's text edge.
fn line(s: &App, item: &GroupRow, narrow: bool) -> El {
    let p = &s.palette;
    let title = if item.strong { STRONG } else { BODY };
    let mut spoken = item.title.clone();
    for line in item.exact.iter().chain(&item.lines) {
        spoken.push_str(", ");
        spoken.push_str(line);
    }
    if let Some(change) = item.change {
        spoken = format!("{}: {spoken}", change.words());
    }
    let value = col()
        .min_w(0.)
        .shrink()
        .gap(LINE_GAP)
        .child(words(s, &item.title, title, p.ink))
        .children(item.lines.iter().map(|line| words(s, line, TEXT, p.ink_2)));
    let line = match item.change {
        Some(change) => {
            let (style, ink) = match change {
                RowChange::New | RowChange::Changed => (STRONG, p.ask_ink),
                RowChange::Removed | RowChange::Kept => (TEXT, p.ink_3),
            };
            value_row(words(s, change.words(), style, ink).nowrap(), value, narrow).items_baseline()
        }
        None => row()
            .test_id(CONTENT_TEST)
            .w_full()
            .min_w(0.)
            .items_start()
            .py(row_pad(narrow))
            .child(value.grow(1.)),
    };
    line.role("group")
        .label(spoken)
        .help(item.exact.as_deref().unwrap_or_default())
}

/// What the update does to the Fonsos' permission to use the plugin, in
/// its own card after the groups, on one row like a fact's.
fn fonso_access(s: &App, key: &str, access: &str, narrow: bool) -> El {
    let p = &s.palette;
    sheet::panel(p)
        .key(format!("catalog-review-fonso-access-{key}"))
        .px(REVIEW_CARD_INSET)
        .py(rows_edge(narrow))
        .role("group")
        .label(format!("{}: {access}", present::FONSO_ACCESS))
        .child(value_row(
            words(s, present::FONSO_ACCESS, STRONG, p.ink).nowrap(),
            words(s, access, BODY, p.ink),
            narrow,
        ))
}
