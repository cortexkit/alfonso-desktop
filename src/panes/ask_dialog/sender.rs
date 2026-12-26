//! Finds the open ask that sent something, for what comes back about it.
//!
//! While an answer is on its way the person can open a photo or a file over
//! the question, so the ask stands in any window, in front there or under
//! another dialog. What comes back belongs to that ask all the same, and
//! changes nothing of the dialog in front.

use super::Opened;
use crate::dialog::Dialog;
use crate::state::window::Windows;
use crate::state::{App, Which, WindowId};

fn ask(dialog: &Dialog) -> Option<&Opened> {
    match dialog {
        Dialog::Ask(opened) => Some(opened),
        _ => None,
    }
}

/// The asks open in the window `which`: the one in front, then the covered
/// ones, the upper first.
fn asks_in(windows: &Windows, which: impl Which) -> impl Iterator<Item = &Opened> {
    let window = windows.get(which);
    let covered = window.covered_dialogs.iter().rev();
    window
        .dialog
        .iter()
        .chain(covered.map(|(dialog, _)| dialog))
        .filter_map(ask)
}

/// The open ask that `sent` recognises as its sender, and its window.
pub(super) fn find(s: &App, sent: impl Fn(&Opened) -> bool) -> Option<(WindowId, &Opened)> {
    s.windows.ids().into_iter().find_map(|window| {
        let opened = asks_in(&s.windows, window).find(|opened| sent(opened))?;
        Some((window, opened))
    })
}

/// The ask `id` as it is open in the window `which`.
pub(super) fn in_window<'a>(
    windows: &'a Windows,
    which: impl Which,
    id: &str,
) -> Option<&'a Opened> {
    asks_in(windows, which).find(|opened| opened.id == id)
}

/// [`in_window`], to change it.
pub(super) fn in_window_mut<'a>(
    windows: &'a mut Windows,
    which: impl Which,
    id: &str,
) -> Option<&'a mut Opened> {
    let window = windows.get_mut(which);
    let is = |dialog: &Dialog| ask(dialog).is_some_and(|opened| opened.id == id);
    // Looked at first: borrowing a dialog mutably is a write, which builds
    // every pane that reads it again.
    let dialog = if window.dialog.as_ref().is_some_and(is) {
        window.dialog.as_mut()?
    } else {
        let at = window
            .covered_dialogs
            .iter()
            .rposition(|(dialog, _)| is(dialog))?;
        &mut window.covered_dialogs.get_mut(at)?.0
    };
    match dialog {
        Dialog::Ask(opened) => Some(opened),
        _ => None,
    }
}

/// Closes the ask `id` in the window `which`. A photo or a file open over
/// it stays open.
pub(super) fn close(s: &mut App, which: impl Which, id: &str) {
    s.close_dialog_that(which, |dialog| {
        ask(dialog).is_some_and(|opened| opened.id == id)
    });
}
