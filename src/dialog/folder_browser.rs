//! A paired computer's folders, looked through in a dialog: the crumbs over
//! the list of folders and the open folder's path under it (`draw.rs`), and
//! the keys and presses that move about them. Core's `details_dialog::
//! folder_browser` decides what the browser shows and reads. The dialog
//! that holds one, a [`Host`], says where it is, whether what it shows
//! still stands, and what each move does in it; its head, its foot and
//! whatever is done with the folder shown stay its own.
//!
//! A press counts only for the view it was drawn on, and moves nothing
//! once what the browser shows no longer stands. Opening, browsing and
//! moving the highlight read the computer's folders and change nothing.

use std::time::Instant;

use alfonso_core::panes::details_dialog::folder_browser::{Browser, Row};
use rune::{Key, KeyEvent, Mods, Tx};

use crate::state::{App, WindowId};

mod draw;
pub(crate) mod sheet;
pub(crate) use draw::{DETAIL_SIZE, HINTS, NAME_SIZE, Status, folder_lines, list, trail};

/// A dialog that holds a folder browser, which its drawing code, keys and
/// presses find and move.
pub(crate) trait Host: 'static {
    /// What the keys of the browser's controls start with, so each dialog
    /// keeps its own.
    const KEY: &'static str;

    /// The browser the window `which` shows, when it shows one. Rows built
    /// only while in sight ask for it each, so it reads no more than that.
    fn seen(s: &App, which: WindowId) -> Option<Seen<'_>>;

    /// Whether what the browser in the window `which` shows still stands,
    /// so it may read and open folders.
    fn current(s: &App, which: WindowId) -> bool;

    /// Takes the person's `step` in the browser the window `which` shows.
    /// Returns, for [`Move::Step`] and [`Move::Type`], whether a row is
    /// highlighted to bring into sight, and for the rest whether another
    /// folder opened.
    fn act(s: &mut App, which: WindowId, step: Move<'_>) -> bool;
}

/// A browser as its dialog shows it.
pub(crate) struct Seen<'a> {
    pub(crate) browser: &'a Browser,
    /// The row the dialog puts before the computer's places on the first
    /// page, when it has one.
    pub(crate) lead: Option<Row>,
    /// The folders a row says are added already, byte for byte.
    pub(crate) roots: &'a [String],
}

/// What the person does in a browser, by key or by pointer.
pub(crate) enum Move<'a> {
    /// ↑ or ↓: the highlight moves by this many rows.
    Step(i32),
    /// Typed letters, at the moment they came: the highlight goes to the
    /// first row whose name starts with the name being typed.
    Type(&'a str, Instant),
    /// → or Return: the highlighted row opens.
    OpenHighlighted,
    /// Return on the row at this place, which holds the keyboard: it opens.
    OpenRow(usize),
    /// A press on the row at this path: it is highlighted and opens.
    Press(&'a str),
    /// ← or the up arrow beside the crumbs: the folder above opens.
    Up,
    /// A press on a crumb: the folder it names opens; none for the
    /// computer's own crumb, its first page.
    Crumb(Option<usize>),
}

/// The key of the list's row at `index`. Rows are keyed by place, not by
/// name, so no folder's name is ever part of a key.
pub(crate) fn row_key<H: Host>(index: usize) -> String {
    format!("{}-row-{index}", H::KEY)
}

/// The row a key names, when it names one.
fn row_of_key<H: Host>(key: &str) -> Option<usize> {
    key.strip_prefix(H::KEY)?
        .strip_prefix("-row-")?
        .parse()
        .ok()
}

/// The key of the list of folders, which scrolls.
fn list_key<H: Host>() -> String {
    format!("{}-list", H::KEY)
}

/// The browser's keys, ahead of whatever holds the keyboard in its dialog:
/// ↑ and ↓ move the highlight, → and Return open it, ← goes up, and typed
/// letters jump to the first folder whose name starts with them. Return and
/// Space on one of the dialog's buttons stay that button's. Returns whether the
/// browser took the key.
pub(crate) fn key<H: Host>(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if H::seen(s, which).is_none() {
        return false;
    }
    let typing = matches!(ev.key, Key::Text(_))
        && !ev.mods.ctrl
        && !ev.mods.alt
        && !ev.mods.logo
        && !ev.mods.cmd;
    if ev.mods != Mods::default() && !typing {
        return false;
    }
    let current = H::current(s, which);
    let now = crate::gate::now(s);
    let focused_row = tx.focused().and_then(row_of_key::<H>);
    let on_list = tx
        .focused()
        .is_none_or(|key| key == crate::dialog::SURFACE || row_of_key::<H>(key).is_some());
    match &ev.key {
        Key::Up | Key::Down => {
            let by = if ev.key == Key::Up { -1 } else { 1 };
            if H::act(s, which, Move::Step(by)) {
                show_highlight::<H>(s, which, tx);
                tx.instant();
            }
            true
        }
        Key::Right => {
            if current && H::act(s, which, Move::OpenHighlighted) {
                opened_folder(tx);
            }
            true
        }
        Key::Enter if on_list => {
            // A row the keyboard reached by Tab opens itself.
            let step = match focused_row {
                Some(index) => Move::OpenRow(index),
                None => Move::OpenHighlighted,
            };
            if current && H::act(s, which, step) {
                opened_folder(tx);
            }
            true
        }
        Key::Left => {
            if current && H::act(s, which, Move::Up) {
                opened_folder(tx);
            }
            true
        }
        Key::Text(text) if typing && (on_list || text != " ") => {
            if H::act(s, which, Move::Type(text, now)) {
                show_highlight::<H>(s, which, tx);
                tx.instant();
            }
            true
        }
        _ => false,
    }
}

/// Brings the highlighted row of the browser the window `which` shows into
/// sight and gives it the keyboard.
pub(crate) fn show_highlight<H: Host>(s: &App, which: WindowId, tx: &mut Tx) {
    let Some(seen) = H::seen(s, which) else {
        return;
    };
    let Some(highlight) = seen.browser.highlight() else {
        return;
    };
    let Some(index) = seen.browser.position(seen.lead.as_ref(), highlight) else {
        return;
    };
    draw::scroll_to(tx, &list_key::<H>(), index);
    crate::ui::focus_when_shown(tx, row_key::<H>(index));
}

/// After another folder opened, the keyboard waits on the dialog until the
/// person moves to a row of the new list.
fn opened_folder(tx: &mut Tx) {
    crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
    tx.instant();
}

/// Whether a press drawn on the view numbered `visit` still counts in the
/// window `which`: that view still shows, and what it shows still stands.
fn press_counts<H: Host>(s: &App, which: WindowId, visit: u64) -> bool {
    H::seen(s, which).is_some_and(|seen| seen.browser.visit() == visit) && H::current(s, which)
}

/// A press on the row at `path`, drawn on the view numbered `visit`: it
/// highlights the row and opens it, as → does.
fn press_row<H: Host>(s: &mut App, tx: &mut Tx, path: &str, visit: u64) {
    let which = s.windows.id_of(tx.window_key());
    if press_counts::<H>(s, which, visit) && H::act(s, which, Move::Press(path)) {
        opened_folder(tx);
    }
}

/// A press on a crumb, or on ↑ beside the crumbs, which takes `step`,
/// drawn on the view numbered `visit`.
fn press_crumb<H: Host>(s: &mut App, tx: &mut Tx, step: Move<'static>, visit: u64) {
    let which = s.windows.id_of(tx.window_key());
    if press_counts::<H>(s, which, visit) && H::act(s, which, step) {
        opened_folder(tx);
    }
}
