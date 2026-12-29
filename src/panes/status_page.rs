//! CortexKit on this computer: the modules that need attention in a strip
//! across the top (`strip`), the see-through brain they make up, and beside
//! it the list of every module (`list`), which is also the page's way by
//! keyboard and by screen reader.
//!
//! The brain is drawn by the window's compositor ([`crate::brain`]) into the
//! slot this page leaves for it; the page draws the words over it: the pill
//! of each module needing attention, the labels at the nerves' ends, and
//! the hover card. Pointing at a module, in the list or on the brain, or
//! reaching it with the keyboard, lights its part; from the list the brain
//! also turns to show it. Each window keeps its own brain and picks
//! ([`Views`]). Opening a module shows its details (`details`) beside the
//! brain, or over the list and brain in a narrow window, with its
//! processes (`processes`) and its live log (`log`).

mod details;
mod list;
mod log;
mod processes;
pub(crate) mod scenes;
mod strip;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::time::Duration;

use alfonso_core::status_page::brain_motion::{Arrow, BrainMotion, PartStyle};
use alfonso_core::status_page::card::{self, Card};
use alfonso_core::status_page::details::{Levels, text_filter};
use alfonso_core::status_page::figures::Figure;
use alfonso_core::status_page::fixes;
use alfonso_core::status_page::header;
use alfonso_core::status_page::log_buffer::LogRequest;
use alfonso_core::status_page::logins;
use alfonso_core::status_page::{AttentionLine, Group, HealthWord, Row, StatusPage};
use rune::{
    Color, Cursor, Drag, El, Key, KeyEvent, Mods, Phase, Span, TextEdit, TextStyle, Tx, col, el,
    rich, row, text,
};

use super::stops::Stop;
use super::{Drawn, holds_keyboard, notice, ringed, room, selected};
use crate::brain::{self, BrainDevice, BrainView};
use crate::holder::pane_key;
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::status_page::{DetailsSight, LogScroll, Sight};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{CONTROL_CHIP, S2, S4, S6, S8, S12, S16};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, floating, icon};
use crate::views::Component;

/// What the page says before the modules' health has been read.
const READING: &str = "Reading\u{2026}";

/// A pane narrower than this uses the narrow list layout: the width the page
/// has in a window 1,100 points wide.
const NARROW_BELOW: f32 = 1_030.;

/// The hover card's width over the brain.
const CARD_WIDTH: f32 = 276.;

/// Where the pointer rests on a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Over {
    /// Its row in the list.
    List,
    /// Its label or pill over the brain, which turns the brain as the list
    /// does.
    Label,
    /// Its part of the brain, which is in sight already, so the brain holds
    /// still.
    Brain,
}

/// What one window shows of the page. Each window turns its own brain and
/// keeps its own picks, kept in its `PaneViews`.
#[derive(Default)]
pub struct Views {
    /// The module the arrow keys or a press last reached in the list.
    reached: Option<String>,
    /// The module the pointer rests on, and where.
    pointed: Option<(Over, String)>,
    /// The module whose details the window opened.
    details: Option<String>,
    /// How many times the window opened details, so opening the same module
    /// again starts its reads over.
    openings: u64,
    motion: BrainMotion,
    /// The module the brain was last told the list's keyboard is on.
    told_focus: Option<String>,
    /// The module the brain was last told has its details open.
    told_open: Option<String>,
    /// Each part's health and colour the brain was last given, by module.
    parts: Vec<(String, PartStyle)>,
    /// Whether the brain was last told to turn at once.
    told_reduced: bool,
    /// Whether the system asks for less motion, as the window's last draw
    /// found it ([`saw_drawing`]).
    reduced_motion: Cell<bool>,
    /// Whether the processor drew the window's last frame, for want of a
    /// graphics card ([`saw_drawing`]).
    by_processor: Cell<bool>,
    /// Whether the press on the brain under way has turned it, so letting
    /// go opens nothing.
    dragged: bool,
    /// Whether no graphics device could draw the brain when the window last
    /// polled. The compositor marks the device outside any handler, so the
    /// poll copies it here, where the page's draw can depend on it.
    no_device: bool,
    /// Which levels of the open details' log the daemon is asked for.
    log_levels: Levels,
    /// The open details' log filter, as typed; the daemon does the
    /// filtering.
    log_filter: TextEdit,
    /// The log was scrolled to an end since the last poll: to its top,
    /// which asks for older lines, or back to its bottom while newer lines
    /// are hidden, which starts it over from the newest. The poll passes it
    /// on to the reads once.
    log_scroll: Option<LogScroll>,
    /// Whether the last draw had no room for a module's details beside the
    /// list, so that they cover it and the strip while they are open. Tab,
    /// which stops only at what is drawn, reads it.
    narrow: Cell<bool>,
}

/// The window's logical clock, which the brain's turns and fades are timed
/// on, as Rune's compositor samples them.
pub(super) fn now(tx: &Tx) -> Duration {
    Duration::from_secs_f64(tx.clock().max(0.))
}

fn views(s: &App, window: WindowId) -> Option<&Views> {
    s.windows
        .find(window)
        .map(|state| Shown::peek(&state.panes.status_page))
}

/// The pane showing the page in `window`, while the page is in sight there
/// and not behind a page or a notice that stands in its place.
fn shown_pane(s: &App, window: WindowId) -> Option<u64> {
    if crate::module_health::hides_panes(s, window) {
        return None;
    }
    s.view_of(window)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::StatusPage)
        .map(|(pane, _)| pane)
}

/// The keys of a hint's Set up… and x, for tests of where they lead.
#[cfg(test)]
pub(crate) fn hint_keys(
    feature: alfonso_core::panes::settings::computer_permissions::Feature,
) -> [String; 2] {
    [strip::set_up_key(feature), strip::close_key(feature)]
}

/// Whether a window has the page in sight while a module needs attention
/// whose fix in the app depends on the vault's list of logins
/// ([`fixes::reads_vault`]). The vault's connection then stays open, as
/// Sign-ins & keys keeps it, so the strip's choice comes from a fresh read
/// of the list, never one kept from an earlier visit.
pub(crate) fn wants_vault(s: &App) -> bool {
    let page = StatusPage::new(
        Shown::peek(&s.data.health),
        Shown::peek(&s.data.module_names),
    );
    page.attention()
        .iter()
        .any(|line| fixes::reads_vault(line.module_id))
        && s.windows
            .ids()
            .into_iter()
            .any(|window| shown_pane(s, window).is_some())
}

/// The module the keyboard is on in the list: the one it reached while that
/// row is still listed, or else the one Tab lands on, the first module
/// needing attention or the first row.
fn current<'a>(page: &StatusPage<'a>, reached: Option<&str>) -> Option<&'a str> {
    reached
        .and_then(|id| page.details_target(id))
        .or_else(|| page.tab_target())
}

/// What the strip says of each module that needs attention, and nothing before
/// the first read has listed the modules. What the app holds about the vault
/// is read only for a module whose fix depends on it, so the page isn't drawn
/// again on every change to Sign-ins & keys.
fn strip_lines(s: &App, page: &StatusPage<'_>) -> Vec<strip::Line> {
    if page.rows().is_none() {
        return Vec::new();
    }
    let attention = page.attention();
    let held = if attention
        .iter()
        .any(|line| fixes::reads_vault(line.module_id))
    {
        fixes::Held::new(&s.panes.sign_ins.vault)
    } else {
        fixes::Held::default()
    };
    attention
        .iter()
        .map(|line| strip::Line {
            id: line.module_id.to_owned(),
            name: line.name.to_owned(),
            words: line.words().to_owned(),
            command: line.command().map(str::to_owned),
            fix: fixes::fix(line.module_id, &held),
        })
        .collect()
}

/// The strip's buttons, in the order drawn.
fn strip_stops(s: &App, page: &StatusPage<'_>) -> Vec<String> {
    strip::stops(
        &strip_lines(s, page),
        &s.data.permission_setup.hints.shown(),
        strip::paid_choice(s).as_ref(),
    )
}

/// The controls Tab stops at, in the order drawn: the strip's buttons, then
/// those of the details that are open. The list of modules is the arrows'.
pub(super) fn stops(s: &InWindow, pane: u64) -> Vec<Stop> {
    let page = StatusPage::new(&s.data.health, &s.data.module_names);
    let own = &s.window().panes.status_page;
    let opened = own
        .details
        .as_deref()
        .filter(|id| page.details_target(id).is_some());
    let covered = opened.is_some() && own.narrow.get();
    let mut keys = if covered {
        Vec::new()
    } else {
        strip_stops(s, &page)
    };
    if let Some(id) = opened {
        let line = page.attention().iter().find(|line| line.module_id == id);
        let command = line.is_some_and(|line| line.command().is_some());
        keys.extend(details::stops(s, pane, id, command, covered));
    }
    keys.into_iter().map(Stop::new).collect()
}

/// The brain's lights: each listed module the brain has a part for, in its
/// health's colour.
fn parts(page: &StatusPage<'_>, p: &Palette) -> Vec<(String, PartStyle)> {
    page.rows()
        .into_iter()
        .flatten()
        .filter(|row| row.anatomy.is_some())
        .map(|row| (row.module_id.to_owned(), brain::part_style(p, row.word)))
        .collect()
}

/// Records, from a window's draw, whether the processor draws it and whether
/// the system asks for less motion, which only a draw can ask Rune. The
/// window's next poll tells the brain and the page's reads.
pub(crate) fn saw_drawing(s: &InWindow, by_processor: bool, reduced: bool) {
    let held = Shown::peek(&s.window().panes.status_page);
    held.by_processor.set(by_processor);
    held.reduced_motion.set(by_processor || reduced);
}

/// Whether the processor drew `window`'s last frame.
pub(crate) fn drawn_by_processor(s: &App, window: WindowId) -> bool {
    views(s, window).is_some_and(|held| held.by_processor.get())
}

/// Each frame of a window, after the app's poll: tells the window's brain
/// the modules' health, where the keyboard is and how much motion the
/// system allows, records what the window shows of the page for the page's
/// reads, and runs those reads.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let pane = shown_pane(s, window);
    let changed = pane.is_some_and(|pane| sync(s, window, pane, now(tx)));
    let scroll = pane
        .and_then(|_| views(s, window))
        .and_then(|own| own.log_scroll);
    if scroll.is_some() {
        // The draw doesn't show the gesture, so taking it rebuilds nothing.
        Shown::quiet(&mut s.windows.get_mut(window).panes.status_page).log_scroll = None;
    }
    let sight = pane.and_then(|_| views(s, window)).map(|own| Sight {
        // The probe follows the module the keyboard is on, or else the one
        // whose details are open.
        focus: own.told_focus.clone().or_else(|| own.details.clone()),
        details: own.details.clone().map(|module_id| DetailsSight {
            log: LogRequest {
                module_id,
                levels: own.log_levels.sent(),
                text: text_filter(&own.log_filter.text),
            },
            opening: own.openings,
            scroll,
        }),
    });
    let held = &mut s.windows.get_mut(window).status_page_sight;
    if !same_sight(held.as_ref(), sight.as_ref()) {
        *held = sight;
    } else if let Some(details) = held.as_mut().and_then(|held| held.details.as_mut()) {
        details.scroll = scroll;
    }
    s.poll_status_page() || changed
}

fn same_sight(held: Option<&Sight>, next: Option<&Sight>) -> bool {
    let key = |sight: &Sight| {
        (
            sight.focus.clone(),
            sight
                .details
                .as_ref()
                .map(|details| (details.log.clone(), details.opening)),
        )
    };
    held.map(key) == next.map(key)
}

/// Brings the window's brain in step with the page, writing only what
/// changed. Returns whether anything did.
fn sync(s: &mut App, window: WindowId, pane: u64, now: Duration) -> bool {
    let palette = *Shown::peek(&s.palette);
    let page = StatusPage::new(&s.data.health, &s.data.module_names);
    let parts = parts(&page, &palette);
    let Some(held) = views(s, window) else {
        return false;
    };
    let keyboard = *s.windows.get(window).focused_pane == Some(pane);
    let focus = keyboard
        .then(|| current(&page, held.reached.as_deref()))
        .flatten()
        .map(str::to_owned);
    // Details close once neither read lists their module.
    let gone = held
        .details
        .as_deref()
        .is_some_and(|id| page.details_target(id).is_none());
    let opened = held.details.clone().filter(|_| !gone);
    let reduced = held.reduced_motion.get();
    let no_device = !s.brain_device.drawable();
    let (new_parts, new_focus, new_reduced) = (
        held.parts != parts,
        held.told_focus != focus,
        held.told_reduced != reduced,
    );
    let new_open = held.told_open != opened;
    let new_device = held.no_device != no_device;
    if !(new_parts || new_focus || new_reduced || new_device || new_open || gone) {
        return false;
    }
    let own = &mut *s.windows.get_mut(window).panes.status_page;
    own.no_device = no_device;
    if new_reduced {
        own.motion.set_reduced_motion(reduced);
        own.told_reduced = reduced;
    }
    if new_parts {
        own.motion
            .set_parts(parts.iter().map(|(id, style)| (id.as_str(), *style)), now);
        own.parts = parts;
    }
    if new_focus {
        own.motion.focus_list(focus.as_deref(), now);
        own.told_focus = focus;
    }
    if new_open {
        own.motion.open(opened.as_deref(), now);
        own.told_open = opened;
    }
    if gone {
        own.details = None;
    }
    true
}

/// The compositor's question each frame: the brain to draw in the slot
/// whose `data` names its window, at Rune's frame clock `now`.
pub(crate) fn brain_view(s: &App, data: [f32; 4], now: Duration) -> Option<BrainView> {
    let window = s.windows.numbered_id(data[0] as u64)?;
    let own = views(s, window)?;
    Some(BrainView::new(
        &own.motion.sample(now),
        Shown::peek(&s.palette),
    ))
}

/// Where the compositor finds whether a graphics device can draw the brain.
pub(crate) fn brain_device(s: &App) -> &BrainDevice {
    &s.brain_device
}

/// The compositor that paints the brain into a window's status page. Rune
/// hands a window's frames only to the compositor that window was built
/// with, so the main window and every window opened beside it each take
/// one; a window without one shows the brain's room empty.
pub(crate) fn compositor() -> brain::BrainCompositor<App> {
    brain::BrainCompositor::new(brain_view, brain_device)
}

/// After each frame a real window drew: when it drew the status page's
/// brain slot but no compositor reached that slot, the brain is missing
/// from the page, and nothing else would say so. Logged once a window.
pub(crate) fn frame_drawn(rt: &rune::Runtime<App>) {
    let s = &rt.state;
    let Some(window) = s.windows.id(rt.window_key()) else {
        return;
    };
    if shown_pane(s, window).is_none() {
        return;
    }
    let Some(slot) = rt.effect_slot(brain::MARK) else {
        return;
    };
    let number = slot.data[0] as u64;
    if s.brain_device.missed(number, rt.clock) {
        alfonso_core::log_line!(
            "status page: window {number} drew the page but no compositor painted its brain, so the brain is missing there"
        );
    }
}

/// The pointer came to rest on `module` in one place (`inside`), or left
/// it. Leaving clears only what that same module in that place set, as the
/// next row's arrival may come before the last one's leaving. Returns
/// whether anything changed.
pub(super) fn point(
    s: &mut App,
    window: WindowId,
    over: Over,
    module: &str,
    inside: bool,
    now: Duration,
) -> bool {
    let Some(held) = views(s, window) else {
        return false;
    };
    let here = held
        .pointed
        .as_ref()
        .is_some_and(|(at, id)| *at == over && id == module);
    match (inside, here) {
        (true, false) => set_pointed(s, window, Some((over, module.to_owned())), now),
        (false, true) => set_pointed(s, window, None, now),
        _ => false,
    }
}

/// The pointer moved over the brain, onto the part of `picked` or onto no
/// part.
fn point_brain(s: &mut App, window: WindowId, picked: Option<&str>, now: Duration) -> bool {
    let Some(held) = views(s, window) else {
        return false;
    };
    let next = match picked {
        Some(id) => Some((Over::Brain, id.to_owned())),
        None if matches!(held.pointed, Some((Over::Brain, _))) => None,
        None => return false,
    };
    held.pointed != next && set_pointed(s, window, next, now)
}

fn set_pointed(s: &mut App, window: WindowId, next: Option<(Over, String)>, now: Duration) -> bool {
    let Some(held) = views(s, window) else {
        return false;
    };
    if held.pointed == next {
        return false;
    }
    let own = &mut *s.windows.get_mut(window).panes.status_page;
    // The brain hears where the pointer left as well as where it came.
    let (over, module) = match (&next, &own.pointed) {
        (Some((over, id)), _) => (*over, Some(id.as_str())),
        (None, Some((over, _))) => (*over, None),
        (None, None) => return false,
    };
    match over {
        Over::Brain => own.motion.point_at_brain(module, now),
        Over::List | Over::Label => own.motion.point_at_list(module, now),
    }
    own.pointed = next;
    true
}

/// The keyboard reached `module` in the list: its row shows the ring, the
/// brain lights its part and turns to show it, and the list scrolls to it.
pub(super) fn reach(
    s: &mut App,
    window: WindowId,
    pane: u64,
    module: &str,
    now: Duration,
    tx: &mut Tx,
) {
    let Some(held) = views(s, window) else {
        return;
    };
    let keyboard = *s.windows.get(window).focused_pane == Some(pane);
    let focus = keyboard.then(|| module.to_owned());
    if held.reached.as_deref() != Some(module) || held.told_focus != focus {
        let own = &mut *s.windows.get_mut(window).panes.status_page;
        own.reached = Some(module.to_owned());
        if own.told_focus != focus {
            own.motion.focus_list(focus.as_deref(), now);
            own.told_focus = focus;
        }
    }
    // The ring moves at once, as every list's does.
    tx.instant();
    tx.scroll_into_view_in(list::viewport(pane), list::row_key(pane, module));
}

/// Opens `module`'s details in the window, with its log unfiltered; the
/// poll starts the reads the details show.
pub(super) fn open_details(s: &mut App, window: WindowId, module: &str) {
    if s.windows.find(window).is_none() {
        return;
    }
    let own = &mut *s.windows.get_mut(window).panes.status_page;
    own.details = Some(module.to_owned());
    own.reached = Some(module.to_owned());
    own.openings += 1;
    own.log_levels = Levels::All;
    own.log_filter = TextEdit::new("");
    own.log_scroll = None;
}

/// Closes the window's details and gives the keyboard back to the list, on
/// their module's row, or on the first row if that module has gone.
pub(super) fn close_details(s: &mut App, window: WindowId, pane: u64, tx: &mut Tx) {
    let Some(open) = views(s, window).and_then(|own| own.details.clone()) else {
        return;
    };
    let back = {
        let page = StatusPage::new(&s.data.health, &s.data.module_names);
        page.escape_target(&open).map(str::to_owned)
    };
    tx.instant();
    let own = &mut *s.windows.get_mut(window).panes.status_page;
    own.details = None;
    if let Some(back) = back {
        own.reached = Some(back.clone());
        tx.scroll_into_view_in(list::viewport(pane), list::row_key(pane, &back));
    }
    // From a control in the details, the keyboard goes back to the list.
    let list = pane_key(pane);
    if tx.focused() != Some(list.as_str()) {
        crate::ui::focus(tx, list);
    }
}

/// Tells the brain that the list holds the keyboard, on `current`, before a
/// key that turns the brain from the list.
fn hold_focus(s: &mut App, window: WindowId, current: Option<&str>, now: Duration) {
    let Some(held) = views(s, window) else {
        return;
    };
    if held.told_focus.as_deref() != current {
        let own = &mut *s.windows.get_mut(window).panes.status_page;
        own.motion.focus_list(current, now);
        own.told_focus = current.map(str::to_owned);
    }
}

/// Keys while the page's pane holds the keyboard: the arrows, Home and End
/// move through the modules, Return or Space opens one's details and Esc
/// closes them; Shift with an arrow turns the brain and `r` turns it back.
/// While the keyboard is on a control in the details, only Esc is the
/// page's: the other keys are the control's own. Decide… in the strip above
/// the list, while it is there, is one more stop of the up and down arrows,
/// before the first module and after the last. From the strip's other buttons,
/// which Tab reaches, the arrows go back to the list the same way.
pub(crate) fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    // Closing the details leaves the keyboard on their module's row, or on
    // the first row if that module has gone.
    if ev.key == Key::Escape
        && ev.mods == Mods::default()
        && views(s, window).is_some_and(|own| own.details.is_some())
    {
        close_details(s, window, pane, tx);
        return true;
    }
    if tx.focus_within(&details::panel_key(pane)) {
        return false;
    }
    let now = now(tx);
    let (ids, at) = {
        let page = StatusPage::new(&s.data.health, &s.data.module_names);
        let reached = views(s, window).and_then(|own| own.reached.clone());
        let current = current(&page, reached.as_deref());
        let ids: Vec<String> = page
            .rows()
            .into_iter()
            .flatten()
            .map(|row| row.module_id.to_owned())
            .collect();
        let at = current.and_then(|id| ids.iter().position(|held| held == id));
        (ids, at)
    };
    let current = at.map(|at| ids[at].clone());
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    if ev.mods == shift {
        let arrow = match ev.key {
            Key::Left => Arrow::Left,
            Key::Right => Arrow::Right,
            Key::Up => Arrow::Up,
            Key::Down => Arrow::Down,
            _ => return false,
        };
        hold_focus(s, window, current.as_deref(), now);
        let own = &mut *s.windows.get_mut(window).panes.status_page;
        own.motion.shift_arrow(arrow);
        return true;
    }
    if ev.mods != Mods::default() || ids.is_empty() {
        return false;
    }
    let last = ids.len() - 1;
    let decides = strip::paid_choice(s).is_some_and(|entry| entry.can_decide());
    let on_strip = tx.focused().is_some_and(|focused| {
        let page = StatusPage::new(&s.data.health, &s.data.module_names);
        strip_stops(s, &page).iter().any(|key| key == focused)
    });
    let to_decide =
        (ev.key == Key::Up && at == Some(0)) || (ev.key == Key::Down && at == Some(last));
    if decides && !on_strip && to_decide {
        crate::ui::focus(tx, strip::DECIDE);
        return true;
    }
    if on_strip {
        let next = match &ev.key {
            Key::Up | Key::End => last,
            Key::Down | Key::Home => 0,
            // The button's own.
            _ => return false,
        };
        crate::ui::focus(tx, pane_key(pane));
        reach(s, window, pane, &ids[next], now, tx);
        return true;
    }
    let next = match &ev.key {
        // The arrows go round from one end of the list to the other.
        Key::Up => Some(at.map_or(last, |at| at.checked_sub(1).unwrap_or(last))),
        Key::Down => Some(at.map_or(0, |at| if at == last { 0 } else { at + 1 })),
        Key::Home => Some(0),
        Key::End => Some(last),
        _ => None,
    };
    if let Some(next) = next {
        reach(s, window, pane, &ids[next], now, tx);
        return true;
    }
    match &ev.key {
        Key::Enter => {
            if !tx.key_repeat()
                && let Some(module) = &current
            {
                tx.instant();
                open_details(s, window, module);
            }
            true
        }
        Key::Text(space) if space == " " => {
            if !tx.key_repeat()
                && let Some(module) = &current
            {
                tx.instant();
                open_details(s, window, module);
            }
            true
        }
        Key::Text(letter) if letter == "r" => {
            hold_focus(s, window, current.as_deref(), now);
            let own = &mut *s.windows.get_mut(window).panes.status_page;
            own.motion.reset_from_list(now);
            true
        }
        _ => false,
    }
}

/// A module's health colour: its dot, its part of the brain and the lines
/// that join its pill or card to that part.
pub(super) fn health_colour(word: HealthWord, p: &Palette) -> Color {
    match word {
        HealthWord::Healthy => p.ok,
        HealthWord::Degraded => p.warn,
        HealthWord::Failing => p.danger,
        HealthWord::LastSeenRunning
        | HealthWord::Checking
        | HealthWord::NotBackYet
        | HealthWord::NotReported => p.ink_3,
        HealthWord::TurnedOff => p.ink_4,
    }
}

/// The colour a health word is written in: quiet where nothing is wrong
/// or nothing is known.
pub(super) fn word_ink(word: HealthWord, p: &Palette) -> Color {
    match word {
        HealthWord::Healthy => p.ok,
        HealthWord::Degraded => p.page_warning,
        HealthWord::Failing => p.danger,
        HealthWord::LastSeenRunning
        | HealthWord::Checking
        | HealthWord::NotBackYet
        | HealthWord::NotReported
        | HealthWord::TurnedOff => p.ink_3,
    }
}

/// A module's health as a dot: hollow for one turned off.
pub(super) fn dot(word: HealthWord, p: &Palette) -> El {
    let colour = health_colour(word, p);
    let dot = el().size(8., 8.).radius(4.);
    if word == HealthWord::TurnedOff {
        dot.border(1.5, colour).border_layout()
    } else {
        dot.fill(colour)
    }
}

fn words(words: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight))
        .color(ink)
        .nowrap()
}

/// One module as the page draws it, with its figures.
struct Facts<'a> {
    row: &'a Row<'a>,
    attention: Option<&'a AttentionLine<'a>>,
    cpu: Figure,
    memory: Figure,
}

/// The page as it is drawn, with the logins a report means by their names. The
/// vault is looked at only for a module whose trouble is with its logins, so
/// a change in Sign-ins & keys doesn't draw every other page again.
fn named(s: &App) -> StatusPage<'_> {
    let page = StatusPage::new(&s.data.health, &s.data.module_names);
    let of_vault = |line: &AttentionLine<'_>| fixes::reads_vault(line.module_id);
    if !page.attention().iter().any(of_vault) {
        return page;
    }
    let vault = &s.panes.sign_ins.vault;
    page.worded(|reason| logins::named(reason, vault))
}

pub(crate) fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [w, h] = room(pane)?;
    let page = named(s);
    let Some(rows) = page.rows() else {
        let words = s.data.health.failed.as_deref().unwrap_or(READING);
        let hints = s.data.permission_setup.hints.shown();
        let mut loading = notice(s, pane, Component::StatusPage, words);
        if let Some(strip) = strip::draw(
            Vec::new(),
            s.data.disk_reading(),
            hints,
            strip::paid_choice(s),
            s.id(),
            pane,
            &s.palette,
        ) {
            loading.body = col()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .child(strip)
                .child(loading.body);
        }
        return Some(loading);
    };
    let p = &s.palette;
    let own = &s.window().panes.status_page;
    let driver = &s.data.status_page;
    let fields = driver.list.fields.as_ref();
    let shown: Vec<Facts<'_>> = rows
        .iter()
        .map(|row| Facts {
            row,
            attention: page
                .attention()
                .iter()
                .find(|line| line.module_id == row.module_id),
            cpu: driver
                .module_cpu
                .figure(row.module_id)
                .filter(|_| row.may_run())
                .cloned()
                .unwrap_or_default(),
            memory: card::memory(fields.filter(|_| row.may_run()).and_then(|fields| {
                fields
                    .modules
                    .iter()
                    .find(|module| module.module_id == row.module_id)
            })),
        })
        .collect();

    // A draw only reads: where the brain is behind the page, it asks the
    // poll to bring it in step.
    let current = current(&page, own.reached.as_deref());
    let keyboard = holds_keyboard(s, pane);
    if own.told_focus.as_deref() != current.filter(|_| keyboard)
        || own.told_open != own.details
        || own.parts != parts(&page, p)
    {
        s.wake_for_poll();
    }

    let mut list = list::List::new(
        shown
            .iter()
            .map(|module| list::Module {
                id: module.row.module_id.to_owned(),
                name: module.row.name.to_owned(),
                word: module.row.word,
                group: module.row.group(),
                glance: card::glance(module.row.word, module.memory.clone()),
                tint: card::tint(module.row.word),
                spoken: card::spoken(module.row, module.attention, &module.cpu, &module.memory),
            })
            .collect(),
    );
    list.ringed = ringed(s, pane, current).map(str::to_owned);
    list.selected = selected(s, pane, current).map(str::to_owned);
    list.opened = own.details.clone();
    list.lit = own.pointed.as_ref().map(|(_, id)| id.clone());
    list.narrow = w < NARROW_BELOW;

    let window = s.id();
    let strip = strip::draw(
        strip_lines(s, &page),
        s.data.disk_reading(),
        s.data.permission_setup.hints.shown(),
        strip::paid_choice(s),
        window,
        pane,
        p,
    );
    // The card follows the pointer, or the keyboard where the pointer rests
    // on no module, as hovering and focus do the same.
    let lit = own
        .pointed
        .as_ref()
        .map(|(_, id)| id.as_str())
        .or(current.filter(|_| keyboard));
    let area = brain_area(s, pane, &shown, lit);
    let tints = p.brain();
    let narrow = w < NARROW_BELOW;
    own.narrow.set(narrow);
    let opened = own
        .details
        .as_deref()
        .and_then(|id| shown.iter().find(|module| module.row.module_id == id));
    let main = match opened {
        // A narrow page's details cover the list and the brain.
        Some(module) if narrow => row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .child(details::draw(s, pane, module, true)),
        _ => row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .child(list::draw(s, pane, list, h))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .h_full()
                    .children(strip.map(|strip| el().pl(S6).pr(S16).child(strip)))
                    .child(
                        col()
                            .grow(1.)
                            .min_h(0.)
                            .linear_gradient(
                                std::f32::consts::PI,
                                [(0., p.sheet), (0.4, tints.glass), (1., p.sheet)],
                            )
                            .pl(S6)
                            .pr(S16)
                            .pb(14.)
                            .child(area),
                    ),
            )
            .children(opened.map(|module| {
                row()
                    .h_full()
                    .min_h(0.)
                    .child(el().w(1.).h_full().fill(p.rule))
                    .child(details::draw(s, pane, module, false))
            })),
    };
    // The page carries its own heading in place of the pane's.
    Some(Drawn {
        body: col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .child(head(s, pane, narrow))
            .child(main),
        count: None,
        bare: true,
        trailing: None,
        recessed: false,
        column: None,
    })
}

/// The page's heading: its title, then how the modules are, Subconscious's
/// version and running time, and the totals of every module and
/// Subconscious. A narrow page lets the totals wrap under the rest with no
/// rule before them.
fn head(s: &InWindow, pane: u64, narrow: bool) -> El {
    let p = &s.palette;
    let fields = s.data.status_page.list.fields.as_ref();
    let rule = || el().w(1.).h(12.).fill(p.rule_2);
    let mut line = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gaps(6., 14.);
    if let Some(lead) = header::lead_now(
        &s.data.health,
        s.data.disk_reading(),
        s.data.permission_setup.hints.shown().len()
            + crate::source::routing_page::paid::needs_attention(s),
    ) {
        line = match lead {
            header::Lead::NoLink(said) => line.child(head_pill(said.into(), p.danger, false, p)),
            header::Lead::Attention { pill, healthy } => line
                .child(head_pill(pill, p.warn, true, p))
                .child(words(healthy, 13., REGULAR, p.ink_2)),
            header::Lead::AllHealthy(all) => line.child(head_pill(all, p.ok, false, p)),
            header::Lead::Healthy(healthy) => line.child(words(healthy, 13., REGULAR, p.ink_2)),
        }
        .child(rule());
    }
    let daemon = format!(
        "CortexKit {} \u{b7} {}",
        header::version(fields),
        header::runs_for(&s.data.health, s.fleet_model().now, fields),
    );
    let (memory, last_hour) = fields.map_or_else(
        || ("\u{2014}".to_owned(), "\u{2014}".to_owned()),
        |fields| {
            (
                header::memory(&s.data.health, fields),
                header::last_hour(&s.data.health, fields),
            )
        },
    );
    let cpu = s.data.status_page.total_cpu.shown().text().to_owned();
    line = line
        .child(words(daemon, 13., REGULAR, p.ink_2))
        .children((!narrow).then(rule))
        .child(totals(
            &[
                ("Memory", memory),
                ("CPU now", cpu),
                ("last hour", last_hour),
            ],
            p,
        ));
    col()
        .key(format!("status-head-{pane}"))
        .w_full()
        .min_w(0.)
        .pt(14.)
        .px(20.)
        .pb(S12)
        .gap(S6)
        .child(words(
            alfonso_core::views::STATUS_PAGE_PLACE,
            15.,
            SEMIBOLD,
            p.ink,
        ))
        .child(line)
}

/// The heading's pill: the modules needing attention on an amber wash with
/// its sign, or all of them healthy on a green one with a dot. Without a link
/// it says so on a red one.
fn head_pill(said: String, ink: Color, attention: bool, p: &Palette) -> El {
    let pill = row()
        .h(CONTROL_CHIP)
        .px(7.)
        .gap(5.)
        .center_y()
        .radius(6.)
        .fill(ink.alpha(0.1));
    let pill = if attention {
        pill.border(1., ink.alpha(0.45))
            .border_layout()
            .child(icon(&icons::TRIANGLE_ALERT, 12., ink).a11y_hidden())
    } else {
        pill.child(el().size(7., 7.).radius(3.5).fill(ink))
    };
    pill.child(words(said, 12., SEMIBOLD, p.in_words(ink)))
}

/// The totals, each figure set a little stronger than its name.
fn totals(figures: &[(&str, String)], p: &Palette) -> El {
    let mut said = String::new();
    let mut spans = Vec::new();
    for (at, (name, figure)) in figures.iter().enumerate() {
        if at > 0 {
            said.push_str(" \u{b7} ");
        }
        said.push_str(name);
        said.push(' ');
        let start = said.len();
        said.push_str(figure);
        spans.push(Span::new(start, said.len()).weight(MEDIUM).color(p.ink_2));
    }
    rich(said, spans)
        .font(TextStyle::new(13., REGULAR))
        .color(p.ink_3)
        .nowrap()
}

fn area_key(pane: u64) -> String {
    format!("status-brain-{pane}")
}

/// The brain's rectangle with the words over it. Screen readers pass it by:
/// the list says everything it shows. With no graphics device to draw the
/// brain, the rectangle stays empty and the list beside it is unchanged.
fn brain_area(s: &InWindow, pane: u64, shown: &[Facts<'_>], lit: Option<&str>) -> El {
    let key = area_key(pane);
    let area = el()
        .key(key.clone())
        .a11y_hidden()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .radius(S16)
        .clip_rounded(S16);
    let own = &s.window().panes.status_page;
    if own.no_device {
        return area;
    }
    let window = s.id();
    let mut area = area
        .cursor(match &own.pointed {
            Some((Over::Brain, _)) => Cursor::Pointer,
            _ => Cursor::Default,
        })
        .on_pointer_move_local(move |s: &mut App, at, tx| {
            let now = now(tx);
            let picked = picked(s, window, [at.w, at.h], [at.x, at.y], now);
            if !point_brain(s, window, picked, now) {
                tx.live_only();
            }
        })
        .on_hover_change(move |s: &mut App, inside, tx| {
            if inside || !point_brain(s, window, None, now(tx)) {
                tx.live_only();
            }
        })
        .on_drag(move |s: &mut App, event, tx| drag(s, window, event, tx))
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, window, pane, tx))
        .on_double_press(move |s: &mut App, tx: &mut Tx| {
            let now = now(tx);
            if let Some(state) = s.windows.live_mut(window) {
                // A double-click puts the brain back where it started.
                let own = &mut *state.panes.status_page;
                own.motion.pointer_down([0., 0.], now);
                own.motion.pointer_up([0., 0.], None, true, now);
            }
        })
        .child(
            brain::slot([s.windows.number(window) as f32, pane as f32, 0., 0.])
                .absolute(0., 0.)
                .w_full()
                .h_full(),
        );
    if let Some([w, h]) = rune::memo::layout_size(&key) {
        area = area.children(over_brain(s, window, shown, lit, [w, h]));
    }
    area
}

/// The module under the pointer at `at` in the brain's rectangle `size`.
fn picked(
    s: &App,
    window: WindowId,
    size: [f32; 2],
    at: [f32; 2],
    now: Duration,
) -> Option<&'static str> {
    let own = views(s, window)?;
    let view = BrainView::new(&own.motion.sample(now), Shown::peek(&s.palette));
    brain::part_at(&view, [0., 0., size[0], size[1]], at)
}

/// A drag on the brain turns it and keeps it at the angle it is let go at.
fn drag(s: &mut App, window: WindowId, event: &Drag, tx: &mut Tx) {
    let now = now(tx);
    let at = [event.x, event.y];
    let Some(state) = s.windows.live_mut(window) else {
        return;
    };
    let cell = &mut state.panes.status_page;
    match event.phase {
        Phase::Down => {
            let own = Shown::quiet(cell);
            own.motion.pointer_down(at, now);
            own.dragged = false;
        }
        Phase::Move | Phase::Up => Shown::apply(cell, |own| {
            let before = own.motion.rest_angle();
            if matches!(event.phase, Phase::Move) {
                own.motion.pointer_move(at);
            } else if event.cancelled() {
                own.motion.pointer_cancel();
            } else {
                // A press that didn't move opens its part from `press`.
                own.motion.pointer_up(at, None, false, now);
            }
            let turned = own.motion.rest_angle() != before;
            own.dragged |= turned;
            turned
        }),
    }
}

/// A press on the brain that didn't turn it opens the details of the part
/// under it.
fn press(s: &mut App, window: WindowId, pane: u64, tx: &mut Tx) {
    let Some(at) = tx.press_point() else {
        return;
    };
    let Some(own) = views(s, window) else {
        return;
    };
    if own.dragged {
        Shown::quiet(&mut s.windows.get_mut(window).panes.status_page).dragged = false;
        return;
    }
    let Some([w, h]) = rune::memo::layout_size(&area_key(pane)) else {
        return;
    };
    if let Some(module) = picked(s, window, [w, h], [at.x, at.y], now(tx)) {
        open_details(s, window, module);
    }
}

/// The words over the brain, in the brain's rectangle `size`: each nerve's
/// and cord segment's name at its end, and either the card of the module
/// lit or the pill of each module needing attention, each joined by a line
/// to its part.
fn over_brain(
    s: &InWindow,
    window: WindowId,
    shown: &[Facts<'_>],
    lit: Option<&str>,
    [w, h]: [f32; 2],
) -> Vec<El> {
    let p = &s.palette;
    let own = &s.window().panes.status_page;
    // Where the brain is turning to, or rests: a turn under way ends there,
    // and the words over it would not follow it frame by frame.
    let angle = own.motion.sample(Duration::MAX).angle;
    let area = [0., 0., w, h];
    let anchors = brain::anchors(angle, area);
    let anchor = |id: &str| {
        anchors
            .iter()
            .find(|(part, _)| *part == id)
            .map(|(_, at)| *at)
    };
    let (centre, reach) = brain::outline(angle, area);
    let mut over = Vec::new();

    // Each nerve's name stands beside its end; the cord's segments go unlabelled. A
    // name stands out while its module is lit: by the pointer, the keyboard or its
    // open details.
    let named = lit.or(own.details.as_deref());
    for module in shown {
        if module.row.group() != Group::Nerves {
            continue;
        }
        if let Some(at) = module.row.anatomy.and(anchor(module.row.module_id)) {
            over.push(tag(module.row, at, centre, w, named, window, p));
        }
    }

    let lit = lit.and_then(|id| shown.iter().find(|module| module.row.module_id == id));
    if let Some(module) = lit {
        let figures = [
            module.cpu.clone(),
            module.memory.clone(),
            card::running_for(
                s.fleet_model().now,
                s.data.status_page.spawns.value.as_ref(),
                module.row.module_id,
            ),
        ];
        let shown = card::card(module.row, module.attention, figures);
        let at = anchor(module.row.module_id);
        // The card stands in the top corner away from the lit part.
        let away = at.is_some_and(|[x, _]| x > centre[0]);
        let width = CARD_WIDTH.min(w - 28.).max(0.);
        let left = if away { 14. } else { w - width - 14. };
        let top = 14.;
        if let Some(at) = at {
            let colour = health_colour(shown.word, p).alpha(0.7);
            let end = [if away { left + width } else { left }, top + 22.];
            over.extend(joint(at, end, colour, 3.5));
        }
        over.push(card_panel(&shown, width, p).absolute(left, top));
    } else {
        // While a card is up it says it all; otherwise each module needing
        // attention has a pill, above the brain and to its side, stacked.
        let mut slot = 0.;
        for module in shown.iter().filter(|module| module.attention.is_some()) {
            if matches!(module.row.group(), Group::Nerves | Group::SpinalCord) {
                continue;
            }
            let Some(at) = module.row.anatomy.and(anchor(module.row.module_id)) else {
                continue;
            };
            let words = module.row.word.label();
            // The pill is laid out only after this draw, so its width here is an estimate
            // of its text.
            let width =
                18. + 8. + 6. + (module.row.name.chars().count() + words.len() + 1) as f32 * 6.6;
            let left = (centre[0] + reach * 0.55).min(w - width - 12.).max(8.);
            let middle = (centre[1] - reach * 0.78 - 34. * slot).max(22.);
            let colour = health_colour(module.row.word, p).alpha(0.8);
            over.extend(joint(at, [left, middle], colour, 3.));
            over.push(pill(module.row, window, p).absolute(left, middle - 12.));
            slot += 1.;
        }
    }

    if w >= 720. {
        over.push(
            words(
                "Drag to turn \u{b7} double-click to set it back",
                11.,
                REGULAR,
                p.ink_3,
            )
            .absolute(14., h - 10. - 15.),
        );
    }
    over
}

/// A line from a part's point `from` up or down to the height of `to`, then
/// across to it, with a dot on the part: how a line joins a pill or the card to
/// its part.
fn joint(from: [f32; 2], to: [f32; 2], colour: Color, radius: f32) -> [El; 3] {
    const WIDTH: f32 = 1.2;
    let top = from[1].min(to[1]);
    let left = from[0].min(to[0]);
    [
        el().absolute(from[0] - WIDTH / 2., top)
            .size(WIDTH, (from[1] - to[1]).abs())
            .fill(colour),
        el().absolute(left, to[1] - WIDTH / 2.)
            .size((to[0] - from[0]).abs(), WIDTH)
            .fill(colour),
        el().absolute(from[0] - radius, from[1] - radius)
            .size(2. * radius, 2. * radius)
            .radius(radius)
            .fill(colour),
    ]
}

/// The pointer resting on a module's words over the brain lights it and
/// turns the brain as the list does; a press opens its details.
fn over_module(control: El, window: WindowId, module: &str) -> El {
    let (rested, pressed) = (module.to_owned(), module.to_owned());
    control
        .cursor(Cursor::Pointer)
        .on_hover_change(move |s: &mut App, inside, tx| {
            if !point(s, window, Over::Label, &rested, inside, now(tx)) {
                tx.live_only();
            }
        })
        .on_press(move |s: &mut App, _: &mut Tx| open_details(s, window, &pressed))
}

/// A nerve's name beside its end, on the side away from the brain's
/// middle. A name that would run past the rectangle's edge is kept inside,
/// and then stands above the end rather than on it.
fn tag(
    module: &Row<'_>,
    [x, y]: [f32; 2],
    centre: [f32; 2],
    w: f32,
    lit: Option<&str>,
    window: WindowId,
    p: &Palette,
) -> El {
    const INSET: f32 = 5.;
    const NAME_SIZE: f32 = 11.5;
    let on = lit == Some(module.module_id);
    let mut name = row()
        .key(format!("status-tag-{}", module.module_id))
        .px(INSET)
        .py(1.)
        .radius(5.)
        .child(words(
            module.name,
            NAME_SIZE,
            REGULAR,
            if on { p.ink } else { p.ink_2 },
        ));
    if on {
        name = floating(name, p, 5.);
    }
    // Both sides leave the same gap from the dot to the label, regardless
    // of how wide the letters in the name are.
    let width = rune::text::measure(module.name, &[], TextStyle::new(NAME_SIZE, REGULAR), None)
        .0
        .ceil()
        + 2. * INSET;
    let want = if x < centre[0] {
        x - S12 - width
    } else {
        x + S12
    };
    let left = want.min(w - width - 6.).max(6.);
    let middle = if (left - want).abs() > 4. { y - 15. } else { y };
    over_module(name, window, module.module_id).absolute(left, middle - 9.)
}

/// The pill beside the brain for a module needing attention: its name and
/// health word.
fn pill(module: &Row<'_>, window: WindowId, p: &Palette) -> El {
    over_module(
        floating(
            row()
                .key(format!("status-pill-{}", module.module_id))
                .h(24.)
                .px(9.)
                .gap(S6)
                .center_y()
                .child(dot(module.word, p))
                .child(words(module.name, 12., MEDIUM, p.ink))
                .child(words(
                    module.word.label(),
                    12.,
                    SEMIBOLD,
                    word_ink(module.word, p),
                )),
            p,
            12.,
        ),
        window,
        module.module_id,
    )
}

/// The hover card: the module's short form, which its details show whole.
fn card_panel(card: &Card<'_>, width: f32, p: &Palette) -> El {
    let small = |words: &str, ink| {
        text(words.to_owned())
            .font(TextStyle::new(11., REGULAR).lh(15.))
            .color(ink)
            .w_full()
            .min_w(0.)
            .wrap()
    };
    let mut panel = col()
        .key(format!("status-card-{}", card.module_id))
        .w(width)
        .px(14.)
        .py(S12)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .child(
                    words(card.name, 13., SEMIBOLD, p.ink)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    text(card.module_id.to_owned())
                        .font(TextStyle::new(11., REGULAR).mono())
                        .color(p.ink_3)
                        .nowrap(),
                ),
        )
        .child(
            row()
                .gap(S6)
                .center_y()
                .child(dot(card.word, p))
                .child(words(
                    card.word.label(),
                    13.,
                    SEMIBOLD,
                    word_ink(card.word, p),
                ))
                .children(
                    card.aside
                        .map(|aside| words(format!("\u{b7} {aside}"), 13., REGULAR, p.ink_3)),
                ),
        );
    if let Some(reason) = card.reason {
        panel = panel.child(
            text(reason.to_owned())
                .font(TextStyle::new(12., REGULAR).lh(17.))
                .color(p.ink_2)
                .w_full()
                .min_w(0.)
                .pt(S2)
                .wrap()
                .wrap_anywhere(),
        );
    }
    panel = panel
        .child(el().w_full().h(1.).mt(4.).fill(p.rule_2))
        .child(
            row()
                .gap(14.)
                .pt(S4)
                .children(card.figures.iter().map(|(label, figure)| {
                    col()
                        .child(words(*label, 11., REGULAR, p.ink_3))
                        .child(words(figure.text(), 13., MEDIUM, p.ink))
                })),
        );
    if let Some(place) = card.in_the_brain {
        panel = panel.child(small(place, p.ink_3).pt(S4));
    }
    floating(panel.child(small(card.hint, p.ink_3).pt(S2)), p, 12.)
}
