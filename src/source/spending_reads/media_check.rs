//! Check an Alfonso's one read, `spend.limits.media_check`: which media
//! rules and limits are in force on this computer for one Alfonso and,
//! when one is picked, one project. It goes out only when a window's Check
//! an Alfonso dialog has a complete choice, or the person presses Check
//! again; nothing reads it on a timer. Each answer names the window, the
//! dialog and the request it answers, and the window's poll hands it on
//! only while that dialog still waits for exactly that request
//! (`crate::dialog::budget::check`).

use alfonso_core::wire::spend_limits::{self, CheckParams, MediaCheck, Unread};

use crate::shown::Shown;
use crate::source::Data;
use crate::state::{App, WindowId};

/// What the reads left for the poll, and the numbers that keep dialogs,
/// requests and connections apart.
#[derive(Default)]
pub(crate) struct Inbox {
    /// The last number given to a dialog or a request. Numbers only grow,
    /// so an answer to an earlier dialog or request never matches a later
    /// one.
    serial: u64,
    /// How many times the connection to the daemon has dropped or come
    /// back: a check made over another connection is no longer current.
    connection: u64,
    /// How many times Budgets' draft has been saved, by any window: the
    /// rules a check showed may have changed.
    applied: u64,
    answers: Vec<Answer>,
    /// Stands in for the Spending Tracker in a test: each request is kept
    /// here instead of sent, and the test answers it ([`answer`]).
    #[cfg(test)]
    pub(crate) calls: Option<Vec<Call>>,
}

impl Inbox {
    /// A new number for a dialog or a request.
    pub(crate) fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    pub(crate) fn connection(&self) -> u64 {
        self.connection
    }

    pub(crate) fn applied(&self) -> u64 {
        self.applied
    }

    /// The answers that came back since the last poll took them.
    pub(crate) fn take(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.answers)
    }

    pub(crate) fn has_answers(&self) -> bool {
        !self.answers.is_empty()
    }

    /// Answers another window's poll will take, kept in the order they came.
    pub(crate) fn put_back(&mut self, mut answers: Vec<Answer>) {
        answers.append(&mut self.answers);
        self.answers = answers;
    }
}

/// One read, as it is sent and as a test sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Call {
    pub(crate) window: WindowId,
    pub(crate) dialog: u64,
    pub(crate) request: u64,
    pub(crate) asked: CheckParams,
}

/// An answer, by the window, dialog and request it answers.
pub(crate) struct Answer {
    pub(crate) window: WindowId,
    pub(crate) dialog: u64,
    pub(crate) request: u64,
    pub(crate) reply: Result<MediaCheck, Unread>,
}

/// The connection to the daemon dropped or came back.
pub(crate) fn connection_changed(data: &mut Data) {
    let inbox = Shown::quiet(&mut data.media_check);
    inbox.connection = inbox.connection.wrapping_add(1);
}

/// Budgets' draft was saved.
pub(crate) fn applied(data: &mut Data) {
    let inbox = Shown::quiet(&mut data.media_check);
    inbox.applied = inbox.applied.wrapping_add(1);
}

/// Whether reads can go out at all: the app holds a connection, or a test
/// stands in for the Spending Tracker.
fn linked(s: &App) -> bool {
    #[cfg(test)]
    if s.data.media_check.calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.consumer.get().is_some())
}

/// Whether window `window` may send a check: it is one the person uses,
/// not a picture or a window a script drives, and there is a connection
/// to send it over.
pub(crate) fn can_send(s: &App, window: WindowId) -> bool {
    !s.windows.get(window).gate.looks_only() && linked(s)
}

/// Sends `call` once, or keeps it for the test that stands in for the
/// Spending Tracker.
pub(crate) fn send(s: &mut App, call: Call) {
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.media_check).calls {
        calls.push(call);
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = spend_limits::media_check(&consumer, &call.asked).await;
        out.change(move |data| take(data, &call, reply));
    });
}

fn take(data: &mut Data, call: &Call, reply: Result<MediaCheck, Unread>) {
    // Only the poll reads answers, and it writes the dialog they belong to.
    Shown::quiet(&mut data.media_check).answers.push(Answer {
        window: call.window,
        dialog: call.dialog,
        request: call.request,
        reply,
    });
}

/// Answers a request a test kept, with the bytes the Spending Tracker
/// would send, through the same decoder as a live answer.
#[cfg(test)]
pub(crate) fn answer(data: &mut Data, call: &Call, bytes: Result<&[u8], Unread>) {
    let reply = bytes.and_then(|bytes| {
        spend_limits::media_check_reply(bytes, &call.asked)
            .map(|(check, _)| check)
            .map_err(Unread::Refused)
    });
    take(data, call, reply);
}
