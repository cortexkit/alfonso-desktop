//! What the app already holds of the call a chat's reader says runs now,
//! for the words of the open chat's moving line
//! ([`transcript::moving_words`]): the view for the pin the call names, and
//! the call's own record or start record. Nothing here reads anything: a
//! call the app holds nothing about is worded by its tool's name alone.
//!
//! Two places hold these. A call dialog open on the same chat holds what it
//! read for the calls it shows: their views, records and start records. The
//! call reader's cache ([`Cache`]) keeps each view's summary from the views
//! answers the dialogs accepted, by chat and pin, and never a start record,
//! so for a call still running it gives the view alone. Each is lent, never
//! copied, and the pane is handed only the words, so another holder of
//! these facts can take this one's place without changing it.

use alfonso_chat::list::now::Now;
use alfonso_core::panes::call_dialog::cache::Cache;
use alfonso_core::wire::tool_display::{PinView, ToolDisplay};
use alfonso_core::wire::transcript::{self, CallFacts, Key, Running};
use serde_json::Value;

use crate::shown::Shown;

/// A window's dialog cell ID, its version, and the call data it holds.
/// Two windows can have the same version but show different data.
pub(crate) type OpenDialog<'a> = (u64, u64, &'a ToolDisplay);

/// The activity line can reuse its wording while these inputs match.
/// Keep revisions rather than copying the views or records on every poll.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Inputs(Option<Stamp>);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    chat: Key,
    running: Running,
    view: Option<u64>,
    dialogs: Vec<DialogStamp>,
}

/// An open dialog's cell and version, and whether it holds the call's
/// record and its start record.
type DialogStamp = (u64, u64, bool, bool);

fn dialog_stamp(chat: &Key, call: &str, (cell, version, display): OpenDialog) -> DialogStamp {
    (
        cell,
        version,
        display
            .record(chat, call)
            .is_some_and(|record| record.record.is_some()),
        display.kept_start(chat, call).is_some(),
    )
}

/// The revision of the newest view of `running`'s pin that the cache holds
/// for `chat` or one of `displays` holds.
fn view_revision<'a>(
    chat: &Key,
    running: &Running,
    cache: &'a Cache,
    displays: impl Iterator<Item = &'a ToolDisplay>,
) -> Option<u64> {
    let pin = running.pin.as_deref()?;
    newest_view(chat, cache, pin, displays).map(|(revision, _)| revision)
}

impl Inputs {
    pub(crate) fn call_key(&self) -> Option<&str> {
        self.0.as_ref().map(|stamp| stamp.running.call_key.as_str())
    }

    /// Record the inputs used to render the activity line for this chat.
    pub(crate) fn of(
        chat: &Key,
        running: Option<&Running>,
        cache: &Cache,
        dialogs: &[OpenDialog],
    ) -> Self {
        let Some(running) = running else {
            return Self(None);
        };
        let displays = dialogs.iter().map(|(_, _, display)| *display);
        Self(Some(Stamp {
            chat: chat.clone(),
            running: running.clone(),
            view: view_revision(chat, running, cache, displays),
            dialogs: dialogs
                .iter()
                .map(|open| dialog_stamp(chat, &running.call_key, *open))
                .collect(),
        }))
    }

    /// Compare the same inputs as [`Self::of`] without allocating. Each
    /// pass over the open dialogs borrows them from the windows again.
    pub(crate) fn hold<'a, I>(
        &self,
        chat: &Key,
        running: Option<&Running>,
        cache: &'a Cache,
        dialogs: impl Fn() -> I,
    ) -> bool
    where
        I: Iterator<Item = OpenDialog<'a>>,
    {
        match (&self.0, running) {
            (None, None) => true,
            (Some(held), Some(running)) => {
                let displays = dialogs().map(|(_, _, display)| display);
                held.chat == *chat
                    && held.running == *running
                    && held.view == view_revision(chat, running, cache, displays)
                    && held
                        .dialogs
                        .iter()
                        .copied()
                        .eq(dialogs().map(|open| dialog_stamp(chat, &running.call_key, open)))
            }
            _ => false,
        }
    }
}

/// The call dialogs open on `chat` in any window.
pub(crate) fn dialogs_on<'a>(
    windows: &'a crate::state::window::Windows,
    chat: &'a Key,
) -> impl Iterator<Item = OpenDialog<'a>> {
    windows
        .iter()
        .filter_map(move |window| match Shown::peek(&window.dialog) {
            Some(crate::dialog::Dialog::Call(opened)) if opened.chat.as_ref() == Some(chat) => {
                let cell = &window.dialog;
                Some((Shown::id(cell), Shown::version(cell), &opened.reads.display))
            }
            _ => None,
        })
}

/// The moving line's words for chat `chat`, whose list says how it stands and what
/// is recorded of the call that is `running` now. `displays` are what the call
/// dialogs open on the same chat read.
pub(crate) fn words<'a>(
    chat: &Key,
    now: &Now,
    running: Option<&Running>,
    cache: &Cache,
    displays: impl Iterator<Item = &'a ToolDisplay>,
) -> String {
    #[cfg(test)]
    WORKED.with(|worked| worked.set(worked.get() + 1));
    let held = Held {
        chat,
        cache,
        pin: running.and_then(|running| running.pin.as_deref()),
        displays: displays.collect(),
    };
    transcript::moving_words(
        running,
        &now.call_facts(&held),
        sentences::Language::English,
    )
}

#[cfg(test)]
thread_local! {
    /// How many times this thread worked out a chat's line words, so a test
    /// can tell a poll that worked them out again from one that found
    /// nothing changed. Counting changes no outcome.
    pub(crate) static WORKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct Held<'a> {
    chat: &'a Key,
    cache: &'a Cache,
    pin: Option<&'a str>,
    displays: Vec<&'a ToolDisplay>,
}

impl Held<'_> {
    // Both windows can show the same call. Pick by the revision that
    // supplied the fields, not by which window happened to open first.
    fn newest(&self, field: impl Fn(&ToolDisplay) -> Option<&Value>) -> Option<&Value> {
        self.displays
            .iter()
            .filter_map(|display| {
                let value = field(display)?;
                let revision = self.pin.and_then(|pin| display.view_revision(pin));
                Some((revision, value))
            })
            .max_by_key(|(revision, _)| *revision)
            .map(|(_, value)| value)
    }
}

/// The newest revision of `pin`'s view that the cache holds for `chat` or
/// one of `displays` holds, with its summary; when the revisions match, a
/// dialog's summary.
pub(super) fn newest_view<'a>(
    chat: &Key,
    cache: &'a Cache,
    pin: &str,
    displays: impl Iterator<Item = &'a ToolDisplay>,
) -> Option<(u64, Option<&'a Value>)> {
    let shown = displays.filter_map(|display| match display.pin(pin) {
        Some(PinView::View(view)) => Some((view.template_revision, view.summary.as_deref())),
        _ => None,
    });
    cache
        .summary(chat, pin)
        .into_iter()
        .chain(shown)
        .max_by_key(|(revision, _)| *revision)
}

impl CallFacts for Held<'_> {
    fn summary(&self, pin: &str) -> Option<&Value> {
        newest_view(self.chat, self.cache, pin, self.displays.iter().copied())?.1
    }

    fn record(&self, call_key: &str) -> Option<&Value> {
        self.newest(|display| display.record(self.chat, call_key)?.record.as_ref())
    }

    fn start(&self, call_key: &str) -> Option<&Value> {
        self.newest(|display| display.kept_start(self.chat, call_key))
    }
}
