//! Settings' Computer permissions page: one card with a row for each thing a
//! Fonso can do on this Mac. A row that needs one macOS permission holds all
//! of it; one that needs several opens to them.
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
use rune::{Color, Cursor, El, Icon, Tx, col, row};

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
    LABEL, S4, S8, S12, S16, SETTINGS_ROW_MIN, SETTINGS_ROW_TITLE, TOOL_DESCRIPTION, TOOL_TITLE,
};

pub(crate) mod scenes;
#[cfg(test)]
tests_in! { settings: mod tests; }

/// The size of a row's icon and of the room its open part is set in by.
const GLYPH: f32 = 16.;
/// The size of a state's mark and of the chevron.
const MARK: f32 = 14.;

/// The rows one window shows open. One about a single permission has nothing
/// to open, whatever this says.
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
/// A window only tentatively holding the page from its saved record, before
/// the permission read has said whether it is there, doesn't keep it listed.
pub(super) fn listed(s: &App) -> bool {
    s.data.permission_setup.listed()
        || local_network::refused(s)
        || s.windows
            .ids()
            .into_iter()
            .any(|window| in_sight(s, window) && !views(s, window).restoring_page)
}

/// Whether Settings may go to the page: it is listed, or a hint leads there
/// before its rows are read.
pub(super) fn opens(s: &App) -> bool {
    listed(s) || !s.data.permission_setup.hints.shown().is_empty()
}

/// Whether what decides this page's listing has been read, or never will on
/// this system (only macOS keeps these permissions).
pub(super) fn answered(s: &App) -> bool {
    source::answered(s)
}

pub(super) fn row_key(pane: u64, feature: Feature) -> String {
    format!("settings-permission-{pane}-{}", feature.key())
}

pub(super) fn press_key(pane: u64, feature: Feature, line: &Line) -> String {
    use alfonso_core::permission_card::Guide;
    format!(
        "{}-{}-open",
        row_key(pane, feature),
        match line.guide {
            Guide::MailFolders => "mail-folders",
            Guide::MessageFolders => "messages-folders",
            _ => line.permission.as_str(),
        }
    )
}

pub(super) fn finder_key(pane: u64, feature: Feature) -> String {
    format!("{}-finder", row_key(pane, feature))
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
    let held = Shown::peek(&s.data.permission_setup);
    let settles = !opened.settled && held.was_checked();
    if !settles && opened.to.is_none() {
        return false;
    }
    let Some(Ok(rows)) = held.rows() else {
        return false;
    };
    // The rows are drawn once their states are known.
    let arrives = opened
        .to
        .filter(|to| held.was_checked() && rows.iter().any(|row| row.feature == *to));
    if !settles && arrives.is_none() {
        return false;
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

/// Check again, at the end of the page's title. It waits while a check runs
/// and while there is no link; the page reads by itself once the link is
/// back.
pub(super) fn check_again(s: &App, pane: u64) -> El {
    let held = &s.data.permission_setup;
    let ready = held.can_check();
    let feedback = held.check_feedback();
    let face = if feedback.busy() {
        crate::ui::action::waiting_button(
            &s.palette,
            rules::CHECK_AGAIN,
            rules::State::Checking.words(),
            Weight::Plain,
            Size::Compact,
            feedback,
        )
        .focus_on_press()
        .min_w(0.)
        .shrink()
    } else {
        let face = fields::command(
            &s.palette,
            rules::CHECK_AGAIN,
            Weight::Plain,
            Size::Compact,
            ready || held.checking,
        );
        if held.checking {
            crate::ui::action::dim_waiting(face)
        } else {
            face
        }
    };
    let face = face.key(check_key(pane));
    if !ready {
        return face;
    }
    crate::ui::pressable(face, source::check_again)
}

/// The page under its title.
pub(super) fn page(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let held = &s.data.permission_setup;
    let doctor = held.still_empty();
    // One word until the first states are in, and then the whole list at
    // once: a row's height follows from its state, so rows without one would
    // move as soon as it comes.
    let found = held
        .rows()
        .filter(|found| found.is_err() || held.was_checked());
    let network = local_network_row(s).filter(|_| found.is_some());
    let (why, rows) = match found {
        None => (Some(rules::State::Checking.words()), Vec::new()),
        Some(Err(Gone::Empty)) if doctor => (Some(rules::STILL_EMPTY), Vec::new()),
        // The network row has its own source and remains usable on its own.
        Some(Err(Gone::Empty)) if network.is_some() => (None, Vec::new()),
        Some(Err(why)) => (Some(rules::gone(why)), Vec::new()),
        Some(Ok(rows)) => (None, rows),
    };
    let unverified = rules::unverified(&rows);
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
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .children(why.map(|why| note(why, p).key(format!("permission-status-{pane}"))))
        .children(doctor.then(|| row().child(doctor_button(p, pane))))
        .children(unverified.map(|why| {
            styled(why, TOOL_DESCRIPTION, p.ink_3)
                .min_w(0.)
                .wrap_anywhere()
        }))
        .children((count > 0).then(|| {
            col()
                .key(format!("permission-list-{pane}"))
                .w_full()
                .min_w(0.)
                .children(rows)
        }))
}

pub(super) fn doctor_key(pane: u64) -> String {
    format!("permission-doctor-{pane}")
}

fn doctor_button(p: &Palette, pane: u64) -> El {
    use alfonso_core::doctor::CALL_DOCTOR;
    use alfonso_core::panes::doctor::CalledFrom;

    let key = doctor_key(pane);
    let face = fields::command(p, CALL_DOCTOR, Weight::Plain, Size::Compact, true).key(key.clone());
    crate::ui::pressable(face, move |s: &mut App, tx: &mut Tx| {
        let back = crate::dialog::doctor::ReturnTo::PaneNotice(key.clone());
        s.press_doctor(CalledFrom::CommandList, None, Some(back), tx);
    })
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

fn draw_row(s: &InWindow, pane: u64, held: Row, open: bool) -> El {
    if held.lines.len() > 1 {
        folding(s, pane, held, open)
    } else {
        plain(s, pane, &held)
    }
}

/// A row about one permission, or about the local network. There is nothing
/// to open: the feature's name stands for the permission too.
fn plain(s: &InWindow, pane: u64, held: &Row) -> El {
    let p = &s.palette;
    let feature = held.feature;
    let (across, down) = row_room(pane);
    let line = held.lines.first();
    let network = (feature == Feature::LocalNetwork).then(|| {
        col()
            .min_w(0.)
            .gap(S8)
            .child(local_network::sentence(s))
            .child(row().child(local_network::button(p, local_network_key(pane))))
    });
    let under: Vec<El> = line
        .map(|line| explained(line, p))
        .unwrap_or_default()
        .into_iter()
        .chain(finder(s, pane, held))
        .chain(network)
        .collect();
    col()
        .key(row_key(pane, feature))
        .role("group")
        .label(held.spoken())
        // A hint leads the keyboard here. Tab stops only at the buttons.
        .focusable(true)
        .tab_index(-1)
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .px(across)
        .py(down)
        .gap(S4)
        .justify_center()
        .child(headline(
            styled(feature.name(), SETTINGS_ROW_TITLE, p.ink),
            Some(icon(glyph(feature), GLYPH, p.ink_2).a11y_hidden()),
            state(&held.words, held.tone, p),
            line.and_then(|line| way(s, pane, feature, line)),
        ))
        .children((!under.is_empty()).then(|| {
            col()
                .w_full()
                .min_w(0.)
                .pl(GLYPH + S12)
                .gap(S4)
                .children(under)
        }))
}

/// A permission's name with its state and its button, all on one line. What
/// there is to say stands below it, so neither the icon nor the state floats
/// beside a paragraph.
fn headline(name: El, glyph: Option<El>, state: El, way: Option<El>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .children(glyph)
        .child(name.min_w(0.).grow(1.).shrink().wrap())
        .child(state)
        .children(way)
}

/// A row about several permissions: its name opens and closes it. The state
/// for all of them stands there only while each one's own is out of sight.
fn folding(s: &InWindow, pane: u64, held: Row, open: bool) -> El {
    let p = &s.palette;
    let feature = held.feature;
    let (across, down) = row_room(pane);
    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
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
        .gap(S12)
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
        .children((!open).then(|| state(&held.words, held.tone, p)))
        .child(icon(chevron, MARK, p.ink_3).a11y_hidden());
    let head = fields::activate(face, row_key(pane, feature), move |s: &mut App, tx| {
        toggle(s, feature, tx)
    });
    let open = open.then(|| {
        col()
            .w_full()
            .min_w(0.)
            .pl(across + GLYPH + S12)
            .pr(across)
            .pt(S8)
            .pb(S16)
            .gap(S16)
            .children(held.lines.iter().map(|line| {
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .child(headline(
                        styled(line.name, TOOL_TITLE, p.ink),
                        None,
                        state(line.state.words(), line.state.tone(), p),
                        way(s, pane, feature, line),
                    ))
                    .children(explained(line, p))
            }))
            .children(finder(s, pane, &held))
    });
    col().w_full().min_w(0.).child(head).children(open)
}

/// What stands under a permission's name, where there is something to say.
fn explained(line: &Line, p: &Palette) -> Vec<El> {
    let words = |words: &str, ink| styled(words, TOOL_DESCRIPTION, ink).min_w(0.).wrap();
    line.sentence
        .map(|sentence| words(sentence, p.ink_3))
        .into_iter()
        .chain(line.note.as_deref().map(|note| words(note, p.ink_2)))
        .chain(
            line.failed
                .then(|| words(rules::PRESS_FAILED, p.danger).role("status")),
        )
        .collect()
}

/// The way to System Settings: a named button where the permission is off,
/// and a small one where the person may only want to look.
fn way(s: &InWindow, pane: u64, feature: Feature, line: &Line) -> Option<El> {
    let held = line.press.clone()?;
    let ready = !s.data.permission_setup.press_waits();
    let key = press_key(pane, feature, line);
    let request = line
        .asks_macos
        .then_some(s.data.permission_setup.request_epoch)
        .flatten();
    let control = key.clone();
    let press = move |s: &mut App, tx: &mut Tx| {
        if let Some(epoch) = request {
            source::press_request(s, held.clone(), epoch, &control, tx);
        } else {
            source::press(s, held.clone(), To::Settings, tx);
        }
    };
    if line.state != rules::State::Off && !line.asks_macos {
        let words = format!("{}, {}", rules::OPEN_SETTINGS, line.name);
        let button =
            crate::ui::kit::icon_button(s, words, &icons::EXTERNAL_LINK, false, ready, press);
        return Some(button.key(key).help(rules::OPEN_SETTINGS));
    }
    let words = rules::TURN_ON;
    let face = fields::command(&s.palette, words, Weight::Plain, Size::Compact, true)
        .key(key)
        // Several permissions can offer the same button.
        .label(format!("{words}, {}", line.name));
    Some(if ready {
        crate::ui::pressable(face, press)
    } else {
        crate::ui::action::dim_waiting(face)
    })
}

/// What to do when the list doesn't have the program, once for the row.
fn finder(s: &InWindow, pane: u64, held: &Row) -> Option<El> {
    let p = &s.palette;
    let finder = held.finder.as_ref()?;
    let shown = finder.press.clone();
    let ready = !s.data.permission_setup.press_waits();
    let words = rules::SHOW_IN_FINDER;
    let face = fields::command(p, words, Weight::Plain, Size::Compact, ready)
        .key(finder_key(pane, held.feature))
        .label(format!("{words}, {}", held.feature.name()));
    let face = if ready {
        crate::ui::pressable(face, move |s: &mut App, tx: &mut Tx| {
            source::press(s, shown.clone(), To::Finder, tx)
        })
    } else {
        face
    };
    Some(
        row()
            .min_w(0.)
            .flex_wrap()
            .gap(S8)
            .center_y()
            .child(
                styled(&finder.words, TOOL_DESCRIPTION, p.ink_3)
                    .min_w(0.)
                    .wrap(),
            )
            .child(face),
    )
}
