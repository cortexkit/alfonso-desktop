//! A question that another Fonso has, open in the dialog to be read, which that
//! Fonso passes on to the person meanwhile.
//!
//! The dialog then shows the ordinary question in the same place: made as if the
//! person had just opened it, with everything that says where they were reading
//! taken along. Its controls are new under the pointer, so for as long as the input
//! gate waits after a window became active, no press on them counts.

use std::time::Instant;

use alfonso_core::gate::DWELL;
use alfonso_core::model::Closing;

use super::{Dialog, Opened, Read, waiting_dialog, waiting_key};
use crate::shown::Shown;
use crate::state::{App, Which, WindowId};

impl Opened {
    /// Whether another Fonso has the question that this shows, as last read.
    pub(super) fn is_with_fonso(&self) -> bool {
        let Some(closed) = &self.closed else {
            return false;
        };
        let read = match &closed.read {
            Read::Landed(read) => read.as_ref().as_ref().ok().and_then(Option::as_ref),
            _ => None,
        };
        match read.or(closed.last.as_deref()) {
            Some((_, closing)) => *closing == Closing::WithFonso,
            None => closed.row.outcome == alfonso_core::model::WITH_FONSO,
        }
    }

    /// Takes over from `old`, which showed the same question, how far the person has
    /// read and what they have open beside it.
    fn goes_on_from(&mut self, old: &mut Self) {
        self.stays = true;
        self.seen = old.seen;
        self.opening = old.opening.clone();
        self.place = old.place.take();
        self.thread_scroll = old.thread_scroll.clone();
        self.thread_first = old.thread_first.clone();
        self.thread_mounted = old.thread_mounted.clone();
        self.thread_end = std::mem::take(&mut old.thread_end);
        self.strip_expanded = old.strip_expanded.clone();
        self.document = old.document.take();
        self.reading_at = old.reading_at;
        self.resizing = old.resizing.take();
        self.split_hovered = old.split_hovered;
        let focused = *Shown::peek(&old.surface_focused);
        self.surface_focused = focused.into();
    }
}

/// The page at `at` among those that another dialog covers in `window`, or with none
/// the one on top.
fn page_mut(s: &mut App, window: WindowId, at: Option<usize>) -> Option<&mut Opened> {
    let state = s.windows.get_mut(window);
    let dialog = match at {
        Some(at) => &mut Shown::quiet(&mut state.covered_dialogs).get_mut(at)?.0,
        None => Shown::quiet(&mut state.dialog).as_mut()?,
    };
    match dialog {
        Dialog::Ask(opened) => Some(opened),
        _ => None,
    }
}

/// The id of the question at `at` in `window`, if the dialog has it with another
/// Fonso and it waits on the person now.
fn passed_on(s: &App, window: WindowId, at: Option<usize>) -> Option<String> {
    let state = s.windows.get(window);
    let dialog = match at {
        Some(at) => &state.covered_dialogs.get(at)?.0,
        None => state.dialog.as_ref()?,
    };
    let Dialog::Ask(opened) = dialog else {
        return None;
    };
    let listed = || s.model.asks.iter().any(|ask| ask.id == opened.id);
    (opened.is_with_fonso() && listed()).then(|| opened.id.clone())
}

/// Shows every open question that was passed on to the person as theirs. Returns
/// whether there was one.
pub(super) fn poll(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        let covered = Shown::peek(&s.windows.get(window).covered_dialogs).len();
        for at in (0..covered).map(Some).chain([None]) {
            let Some(id) = passed_on(s, window, at) else {
                continue;
            };
            let ask = s.model.asks.iter().find(|ask| ask.id == id);
            let key = ask.and_then(|ask| waiting_key(s, ask));
            let Some(Dialog::Ask(mut fresh)) = waiting_dialog(s, &id, key, false) else {
                continue;
            };
            let now = crate::gate::now(s);
            if let Some(old) = page_mut(s, window, at) {
                fresh.goes_on_from(old);
            }
            fresh.passed_on = Some(now);
            s.replace_ask(window, at, Dialog::Ask(fresh));
            changed = true;
        }
    }
    changed
}

/// Whether the question on top in `which` became the person's so recently that a
/// press can't have been meant for its controls.
pub(super) fn settling(s: &App, which: impl Which) -> bool {
    let at = match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => opened.passed_on,
        _ => None,
    };
    at.is_some_and(|at: Instant| crate::gate::now(s) < at + DWELL)
}
