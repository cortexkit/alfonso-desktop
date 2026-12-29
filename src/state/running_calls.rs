//! The times that count by the second: of the calls that run, of a chat's turn
//! beside "Working", and of a worker beside its transcript.
//!
//! Each is a text of its own that Rune paints by itself ([`LiveText`]), so a
//! second that passes builds no row and no dialog again. Everything that shows
//! a call that began at one moment shows the same text: a chat's row, the
//! call's page and a step's card never say two times at once. None of them hangs
//! on what comes in: a model can be silent and a command can run for minutes, and
//! a time that stands still then looks like an app that hangs.
//!
//! The poll writes the words ([`App::count_running_calls`]) and wakes the window
//! again when they change next. It asks for that only while such a time is in
//! sight in a window that is on the screen.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use alfonso_chat::rows::running::{changes_in, so_far};
use alfonso_core::panes::work_side::Length;
use rune::{LiveText, Tx, WakeKey};

use super::*;

/// The wake for the next change of a time in sight. One for each window, and a
/// later one takes its place, so frames drawn for other reasons add none.
const NEXT: WakeKey = WakeKey::new(0x72_756e_6e69_6e67);

/// One text: the moment it counts from, and how it words the time since then.
type Counts = (i64, Says);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Says {
    /// As a call and a turn do, with this in the first seconds, when a number
    /// would only flash.
    After(&'static str),
    /// As the figures beside a transcript do.
    Figure(Length),
}

#[derive(Default)]
pub(crate) struct RunningCalls {
    texts: RefCell<HashMap<Counts, LiveText>>,
    /// Since when the times count that the dialog on top of a window shows, as it
    /// was last drawn.
    dialogs: RefCell<HashMap<WindowId, Vec<i64>>>,
}

fn words((began, says): Counts, now: i64) -> String {
    match says {
        Says::After(before) => {
            so_far(began, now, sentences::Language::English).unwrap_or_else(|| before.to_owned())
        }
        Says::Figure(length) => length.words(now.saturating_sub(began)),
    }
}

impl RunningCalls {
    /// The dialog on top of `window` is drawn anew, and says again what it shows.
    pub(crate) fn dialog_begins(&self, window: WindowId) {
        self.dialogs.borrow_mut().remove(&window);
    }

    /// Writes every text as it reads at `now`, and lets go of those that nothing
    /// holds any more.
    fn write(&mut self, now: i64) {
        self.texts.get_mut().retain(|counts, text| {
            // An element that shows the text has a handle of its own to it, also
            // while Rune only keeps it for coming back.
            let is_held = Arc::strong_count(&text.source) > 1;
            if is_held {
                text.set_instant(words(*counts, now));
            }
            is_held
        });
    }
}

impl App {
    /// How long a call or a turn that began at `began` has run, for a row or a
    /// dialog to draw; `before` stands there until that is worth a number. None
    /// when nobody knows when it began.
    pub(crate) fn running_time(&self, began: i64, before: &'static str) -> Option<LiveText> {
        self.counting((began, Says::After(before)))
    }

    fn counting(&self, counts: Counts) -> Option<LiveText> {
        if counts.0 <= 0 {
            return None;
        }
        let mut texts = self.running_calls.texts.borrow_mut();
        let text = texts.entry(counts).or_insert_with(|| {
            // The poll before this frame didn't know that there is one to count.
            self.wake_for_poll();
            LiveText::new(words(counts, self.app_clock_ms()))
        });
        Some(text.clone())
    }

    /// Writes the times that count, and has this window polled again when one in
    /// sight says something else. Once in every poll.
    pub(super) fn count_running_calls(&mut self, tx: &mut Tx) {
        if self.running_calls.texts.get_mut().is_empty() {
            tx.cancel_wake(NEXT);
            return;
        }
        let now = self.app_clock_ms();
        self.running_calls.write(now);
        let windows = &self.windows;
        let dialogs = self.running_calls.dialogs.get_mut();
        dialogs.retain(|window, _| windows.has(*window));
        // The clock of the design's samples stands still, and so do their times.
        let next = (tx.window_visible() && self.clock_goes_on())
            .then(|| self.running_change(now))
            .flatten();
        match next {
            // The window's clock and the one the words go by can differ by a moment.
            // A little late is one look, and too early would be another.
            Some(next) => tx.wake_at_key(NEXT, tx.clock() + next.as_secs_f64() + 0.005),
            None => tx.cancel_wake(NEXT),
        }
    }

    pub(super) fn clock_goes_on(&self) -> bool {
        #[cfg(test)]
        if self.test_clock.is_some() {
            return true;
        }
        !self.clock.is_pinned()
    }

    /// How long until a time in sight says something else.
    fn running_change(&self, now: i64) -> Option<Duration> {
        let shown = self.windows.ids().into_iter();
        let shown = shown.filter(|window| self.windows.get(*window).on_screen);
        shown
            .flat_map(|window| self.running_in_sight(window))
            .filter_map(|began| changes_in(began, now))
            .min()
    }

    /// Since when the times count that window `which` shows in sight.
    fn running_in_sight(&self, which: WindowId) -> Vec<i64> {
        let window = self.windows.get(which);
        let own = self.chat_panes_in_sight(which);
        let transcript = self.shown_transcript(which);
        let quick = self.shown_quick_chats(which);
        // A window keeps the readers of panes it doesn't draw at the moment.
        let in_sight = |(page, pane, of): &chat_readers::ReaderKey| {
            let draws = |subject: &Subject| subject.key() == of;
            let is_shown = own.iter().any(|(at, agent, _)| (at, *agent) == (pane, of))
                || transcript
                    .iter()
                    .any(|(at, subject)| at == pane && draws(subject))
                || quick.iter().any(|(subject, _)| draws(subject));
            is_shown && self.pane_chat_key(which, *pane).0 == *page
        };
        let mut began: Vec<i64> = ShownBy::peek(&window.pane_chats)
            .iter()
            .filter(|(key, _)| in_sight(key))
            .flat_map(|(_, reader)| reader.running_in_sight())
            .collect();
        let dialog = Shown::peek(&window.dialog).as_ref();
        if dialog.is_some_and(crate::dialog::Dialog::shows_times) {
            let drawn = self.running_calls.dialogs.borrow();
            began.extend(drawn.get(&which).into_iter().flatten());
        }
        began
    }
}

impl InWindow<'_> {
    /// [`App::running_time`] for the dialog on top of this window, which is in
    /// sight as long as it is open.
    pub(crate) fn dialogs_running_time(
        &self,
        began: i64,
        before: &'static str,
    ) -> Option<LiveText> {
        self.dialogs((began, Says::After(before)))
    }

    /// The time of a figure in the dialog on top of this window, which counts from
    /// `since`.
    pub(crate) fn dialogs_figure(&self, since: i64, length: Length) -> Option<LiveText> {
        self.dialogs((since, Says::Figure(length)))
    }

    fn dialogs(&self, counts: Counts) -> Option<LiveText> {
        let time = self.counting(counts)?;
        let mut dialogs = self.running_calls.dialogs.borrow_mut();
        dialogs.entry(self.id()).or_default().push(counts.0);
        drop(dialogs);
        // The poll before this frame didn't know that the dialog shows it.
        self.wake_for_poll();
        Some(time)
    }
}

#[cfg(test)]
tests_in! { screens_chat: mod tests; }
