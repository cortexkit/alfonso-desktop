//! The read under Browser and Computer Use's Fonso browser setting:
//! `browser.detect`, whether the module finds Google Chrome on this
//! computer. It changes nothing and never starts Chrome.
//!
//! A read goes out only when a window comes to the module's Settings page,
//! or the person presses Check again there
//! ([`crate::panes::settings`]'s browser line decides which). Each answer
//! names the window, the visit and the request it answers; the window's
//! poll hands it on only while that window still waits for exactly that
//! request.

use alfonso_core::wire::browser_detect::{self, Detection};

use super::Data;
use crate::shown::Shown;
use crate::state::{App, WindowId};

/// What the reads left for the poll, and the numbers that keep visits and
/// requests apart.
#[derive(Default)]
pub(crate) struct Inbox {
    /// The last number given to a visit or a request. Numbers only grow, so
    /// an answer to an earlier visit or request never matches a later one.
    serial: u64,
    answers: Vec<Answer>,
    /// Stands in for the module in a test: each request is kept here
    /// instead of sent, and the test answers it ([`answer`]).
    #[cfg(test)]
    pub(crate) calls: Option<Vec<Call>>,
}

impl Inbox {
    /// A new number for a visit or a request.
    pub(crate) fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// The answers that came back since the last poll took them.
    pub(crate) fn take(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.answers)
    }
}

/// One read, as it is sent and as a test sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Call {
    pub(crate) window: WindowId,
    pub(crate) visit: u64,
    pub(crate) request: u64,
}

/// An answer, by the window, visit and request it answers.
pub(crate) struct Answer {
    pub(crate) call: Call,
    pub(crate) reply: Result<Detection, String>,
}

/// Whether reads can go out at all: the app holds a connection, or a test
/// stands in for the module.
fn linked(s: &App) -> bool {
    #[cfg(test)]
    if s.data.settings_browser.calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.consumer.get().is_some())
}

/// Whether window `window` may send a read: it is one the person uses, not
/// a picture or a window a script drives, and there is a connection.
pub(crate) fn can_send(s: &App, window: WindowId) -> bool {
    !s.windows.get(window).gate.looks_only() && linked(s)
}

/// Sends `call`, or keeps it for the test that stands in for the module.
pub(crate) fn send(s: &mut App, call: Call) {
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.settings_browser).calls {
        calls.push(call);
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = browser_detect::read(&consumer).await;
        out.change(move |data| take(data, Answer { call, reply }));
    });
}

fn take(data: &mut Data, answer: Answer) {
    if let Err(error) = &answer.reply {
        alfonso_core::log_line!("settings: checking for Google Chrome: {error}");
    }
    // Only the poll reads answers, and it writes the window they belong to.
    Shown::quiet(&mut data.settings_browser)
        .answers
        .push(answer);
}

/// Answers a request a test kept, with the bytes the module would send,
/// through the same decoder as a live answer; an error stands for a read
/// that got no answer.
#[cfg(test)]
pub(crate) fn answer(data: &mut Data, call: Call, bytes: Result<&[u8], &str>) {
    let reply = bytes
        .map_err(str::to_owned)
        .and_then(browser_detect::decode_detection);
    take(data, Answer { call, reply });
}
