//! Settings' Computer permissions page: one card with a row for each thing a
//! Fonso can do on this Mac, which opens to the macOS permissions it needs.
//! Its rows, states and words are core's
//! (`panes::settings::computer_permissions`); its reads and presses go
//! through `source::permission_setup`.
//!
//! One row isn't about a Fonso and comes from elsewhere: that macOS refuses
//! Connected Devices the local network, which the Computers page says too
//! (`panes::computers::local_network`).

use std::collections::BTreeSet;

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::computer_permissions::{
    self as rules, Feature, Line, Row, Tone,
};
use alfonso_core::wire::permission_setup::Gone;
use rune::{Color, Cursor, El, Icon, Tx, col, el, row};

use super::toolbar::styled;
use super::{Edge, fields, frame, note, query, row_room, scroll, views, views_mut};
use crate::icons;
use crate::palette::Palette;
use crate::panes::computers::local_network;
use crate::shown::Shown;
use crate::source::permission_setup::{self as source, To};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    LABEL, S2, S4, S8, S10, S12, S16, S24, SETTINGS_ROW_MIN, SETTINGS_ROW_TITLE, TOOL_DESCRIPTION,
    TOOL_TITLE,
};

pub(crate) mod scenes;
#[cfg(all(test, tests_in = "settings"))]
mod tests;

/// The size of a row's icon and of the room its open part is set in by.
const GLYPH: f32 = 16.;
/// The size of a state's mark and of the chevron.
const MARK: f32 = 14.;

/// The rows one window shows open.
#[derive(Default, PartialEq, Eq)]
pub(crate) struct Opened {
    rows: BTreeSet<Feature>,
    /// The rows the person opened or closed on this visit, which the first
    /// states leave as they are.
    moved: BTreeSet<Feature>,
    /// Whether the first states of this visit came: the rows that needed
    /// something then were opened once, and later states open none.
    settled: bool,
    /// The row to bring into sight and give the keyboard, once it is drawn.
    to: Option<Feature>,
}

/// Whether window `window` shows Settings, on any page.
pub(crate) fn settings_in_sight(s: &App, window: WindowId) -> bool {
    super::shows_settings(s, window)
}

/// Whether window `window` shows the page, with no search over it.
pub(crate) fn in_sight(s: &App, window: WindowId) -> bool {
    views(s, window).page == Page::ComputerPermissions
        && query(s, window).is_none()
        && settings_in_sight(s, window)
}

/// The row about the local network, while macOS refuses it. It goes with the
/// link, like the page's other rows: without one nothing would take it away.
fn local_network_row(s: &App) -> Option<Row> {
    (local_network::refused(s) && !s.data.permission_setup.has_no_link())
        .then(rules::local_network::row)
}

/// Whether the page needs the watch that says what macOS lets Connected
/// Devices do, which else is open only for the Computers page.
pub(crate) fn wants_local_network(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| in_sight(s, window))
}

/// Whether Settings lists the page: while something needs a permission here,
/// and while a window still has it open, which then says why its rows went.
pub(super) fn listed(s: &App) -> bool {
    s.data.permission_setup.listed()
        || local_network_row(s).is_some()
        || s.windows
            .ids()
            .into_iter()
            .any(|window| in_sight(s, window))
}

/// Whether Settings may go to the page: it is listed, or a hint leads there
/// before its rows are read.
pub(super) fn opens(s: &App) -> bool {
    listed(s) || !s.data.permission_setup.hints.shown().is_empty()
}

pub(super) fn row_key(pane: u64, feature: Feature) -> String {
    format!("settings-permission-{pane}-{}", feature.key())
}

pub(super) fn press_key(pane: u64, feature: Feature, line: &Line, to: To) -> String {
    let to = match to {
        To::Settings => "open",
        To::Finder => "finder",
    };
    format!(
        "{}-{}-{to}",
        row_key(pane, feature),
        line.permission.as_str()
    )
}

pub(super) fn local_network_key(pane: u64) -> String {
    format!("{}-open", row_key(pane, Feature::LocalNetwork))
}

pub(super) fn check_key(pane: u64) -> String {
    format!("settings-permissions-check-{pane}")
}

/// Opens the page at `feature`, with its row open and the keyboard on it:
/// where a hint leads.
pub(crate) fn open_on(s: &mut App, feature: Feature, tx: &mut Tx) {
    super::open(s, Page::ComputerPermissions, tx);
    let window = s.windows.id_of(tx.window_key());
    if !in_sight(s, window) {
        return;
    }
    let opened = &mut views_mut(s, window).permissions;
    opened.rows.insert(feature);
    opened.moved.insert(feature);
    opened.to = Some(feature);
    s.wake_for_poll();
}

fn toggle(s: &mut App, feature: Feature, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let opened = &mut views_mut(s, window).permissions;
    if !opened.rows.remove(&feature) {
        opened.rows.insert(feature);
    }
    opened.moved.insert(feature);
}

/// Each window's poll, after the page's answers were taken: opens the rows
/// that need something once the first states of a visit are in, moves to the
/// row a hint led to, and forgets the open rows when the window leaves.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let opened = &views(s, window).permissions;
    if !in_sight(s, window) {
        if *opened == Opened::default() {
            return false;
        }
        views_mut(s, window).permissions = Opened::default();
        return true;
    }
    let opens = open_local_network(s, window);
    let opened = &views(s, window).permissions;
    let held = Shown::peek(&s.data.permission_setup);
    let settles = !opened.settled && held.was_checked();
    if !settles && opened.to.is_none() {
        return opens;
    }
    let Some(Ok(rows)) = held.rows() else {
        return opens;
    };
    let arrives = opened
        .to
        .filter(|to| rows.iter().any(|row| row.feature == *to));
    if !settles && arrives.is_none() {
        return opens;
    }
    let opened = &mut views_mut(s, window).permissions;
    if settles {
        opened.settled = true;
        let needing = rows.iter().filter(|row| row.needs).map(|row| row.feature);
        let needing: Vec<_> = needing.filter(|f| !opened.moved.contains(f)).collect();
        opened.rows.extend(needing);
        // This check answered. If it has no row for the feature the hint
        // named, there is nothing to move to, now or later.
        opened.to = None;
    }
    if let Some(feature) = arrives {
        opened.to = None;
        if let Some(pane) = super::settings_pane(s, window) {
            let key = row_key(pane, feature);
            tx.scroll_into_view_in(scroll(pane, "page"), key.clone());
            crate::ui::focus_when_shown(tx, key);
        }
    }
    true
}

/// Opens the row about the local network when it comes, unless the person has
/// opened or closed it on this visit. It comes apart from the first states of
/// the others, before or after them.
fn open_local_network(s: &mut App, window: WindowId) -> bool {
    let row = Feature::LocalNetwork;
    let opened = &views(s, window).permissions;
    if opened.rows.contains(&row) || opened.moved.contains(&row) || local_network_row(s).is_none() {
        return false;
    }
    views_mut(s, window).permissions.rows.insert(row)
}

/// Check again, at the end of the page's title. It waits while a check runs
/// and while there is no link; the page reads by itself once the link is
/// back.
pub(super) fn check_again(s: &App, pane: u64) -> El {
    let ready = s.data.permission_setup.can_check();
    let face = fields::command(
        &s.palette,
        rules::CHECK_AGAIN,
        Weight::Plain,
        Size::Compact,
        ready,
    )
    .key(check_key(pane));
    if !ready {
        return face;
    }
    crate::ui::pressable(face, source::check_again)
}

/// The page under its title.
pub(super) fn page(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let about = rules::ABOUT.map(|words| {
        styled(words, TOOL_DESCRIPTION, p.ink_3)
            .min_w(0.)
            .wrap_anywhere()
    });
    let network = local_network_row(s);
    let (why, rows) = match s.data.permission_setup.rows() {
        None => (Some(rules::State::Checking.words()), Vec::new()),
        // "Nothing here needs a permission" isn't so while this row is there.
        Some(Err(Gone::Empty)) if network.is_some() => (None, Vec::new()),
        Some(Err(why)) => (Some(rules::gone(why)), Vec::new()),
        Some(Ok(rows)) => (None, rows),
    };
    let count = rows.len() + usize::from(network.is_some());
    let opened = &views(s, s.id()).permissions.rows;
    let rows = rows
        .into_iter()
        .chain(network)
        .enumerate()
        .map(|(i, held)| {
            let open = opened.contains(&held.feature);
            frame(draw_row(s, pane, held, open), Edge::at(i, count), p)
        });
    let body = col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .children(why.map(|why| note(why, p)))
        .children((count > 0).then(|| col().w_full().min_w(0.).children(rows)));
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .children(about)
        .child(col().w_full().min_w(0.).pt(S24).child(body))
}

fn glyph(feature: Feature) -> &'static Icon {
    match feature {
        Feature::ComputerUse => &icons::MOUSE_POINTER_CLICK,
        Feature::Calendar => &icons::CALENDAR,
        Feature::Reminders => icons::module_icon(Some("list-todo")),
        Feature::Contacts => icons::module_icon(Some("contact")),
        Feature::MailAndMessages => &icons::MAIL,
        // The icon Connected Devices has among the modules.
        Feature::LocalNetwork => icons::module_icon(Some("monitor-smartphone")),
    }
}

fn ink(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Good => p.ok,
        Tone::Neutral => p.ink_3,
        Tone::Warning => p.page_warning,
        Tone::Danger => p.danger,
    }
}

/// A state's words in its colour, with a check where it is allowed.
fn state(words: &str, tone: Tone, p: &Palette) -> El {
    let ink = ink(tone, p);
    row()
        .gap(S4)
        .center_y()
        .children((tone == Tone::Good).then(|| icon(&icons::CHECK, MARK, ink).a11y_hidden()))
        .child(styled(words, LABEL, ink).nowrap())
}

/// One row: its name and state, which open and close it, and its
/// permissions while it is open.
fn draw_row(s: &InWindow, pane: u64, held: Row, open: bool) -> El {
    let p = &s.palette;
    let feature = held.feature;
    let (across, down) = row_room(pane);
    let face = row()
        .role("button")
        .label(held.spoken())
        .expanded(open)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .px(across)
        .py(down)
        .gap(S10)
        .center_y()
        .hover_fill(p.sheet_2)
        .child(icon(glyph(feature), GLYPH, p.ink_2).a11y_hidden())
        .child(
            styled(feature.name(), SETTINGS_ROW_TITLE, p.ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .wrap(),
        )
        .child(state(&held.words, held.tone, p))
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                MARK,
                p.ink_3,
            )
            .a11y_hidden(),
        );
    let head = fields::activate(face, row_key(pane, feature), move |s: &mut App, tx| {
        toggle(s, feature, tx)
    });
    let open = open.then(|| {
        col()
            .w_full()
            .min_w(0.)
            .pl(across + GLYPH + S10)
            .pr(across)
            .pb(S16)
            .gap(S12)
            .children(about(feature, pane, s))
            .children(held.lines.iter().flat_map(|held| {
                [
                    el().w_full().h(1.).fill(p.rule),
                    permission(s, pane, feature, held),
                ]
            }))
    });
    col().w_full().min_w(0.).child(head).children(open)
}

/// What an open row says first. The local network's says all there is, and has
/// its button right under it: the row is about one list, which it names.
fn about(feature: Feature, pane: u64, s: &App) -> Vec<El> {
    let p = &s.palette;
    if feature == Feature::LocalNetwork {
        let key = local_network_key(pane);
        return vec![
            local_network::sentence(s),
            row().child(local_network::button(p, key)),
        ];
    }
    vec![
        styled(feature.about(), TOOL_DESCRIPTION, p.ink_3)
            .min_w(0.)
            .wrap(),
    ]
}

/// One permission of an open row: its name in System Settings, what it is
/// for, its state, and the ways on from there.
fn permission(s: &InWindow, pane: u64, feature: Feature, held: &Line) -> El {
    let p = &s.palette;
    let words = |words: &str, ink| styled(words, TOOL_DESCRIPTION, ink).min_w(0.).wrap();
    let button = |to: To, words: &'static str| {
        let row = held.press.clone()?;
        let waits = s.data.permission_setup.press_waits();
        let face = fields::command(p, words, Weight::Plain, Size::Compact, !waits)
            .key(press_key(pane, feature, held, to))
            // Several permissions can offer the same two buttons.
            .label(format!("{words}, {}", held.name));
        Some(if waits {
            face
        } else {
            crate::ui::pressable(face, move |s: &mut App, tx: &mut Tx| {
                source::press(s, row.clone(), to, tx)
            })
        })
    };
    let finder = held
        .finder
        .as_ref()
        .and_then(|_| button(To::Finder, rules::SHOW_IN_FINDER));
    let ways = button(To::Settings, rules::OPEN_SETTINGS).map(|open| {
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .gap(S8)
            .pt(S8)
            .child(open)
            .children(finder)
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S2)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .child(
                    styled(held.name, TOOL_TITLE, p.ink)
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .wrap(),
                )
                .child(state(held.state.words(), held.state.tone(), p)),
        )
        .child(words(held.sentence, p.ink_3))
        .children(held.note.as_deref().map(|note| words(note, p.ink_2)))
        .children(ways)
        .children(
            held.finder
                .as_deref()
                .map(|finder| words(finder, p.ink_3).pt(S4)),
        )
        .children(
            held.failed
                .then(|| words(rules::PRESS_FAILED, p.danger).role("status").pt(S4)),
        )
}
