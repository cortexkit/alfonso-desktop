//! Check a task's two reads from the routing provider: its list of tasks
//! (`role.describe`, of which only each task's id and title are kept) and the
//! preview of one typical task under the saved rules (`route.what_if`).
//! Neither runs a model, chooses a sign-in or changes a setting.
//!
//! A read goes out only when a window opens Check a task or comes back to
//! it, or the person presses Check again or Try again
//! ([`crate::panes::settings`]'s check page decides which). Each answer
//! names the window, the visit and the request it answers; the window's
//! poll hands it on only while that window still waits for exactly that
//! request over the same catalog and connection.

use alfonso_core::wire::route_preview::{self, Decision, Query, Task};

use super::Data;
use crate::shown::Shown;
use crate::state::{App, WindowId};

/// What the reads left for the poll, and the numbers that keep visits and
/// requests apart.
#[derive(Default)]
pub(crate) struct Inbox {
    /// The last number given to a visit or a request. Numbers only grow, so
    /// an answer kept from an earlier visit or request never matches a later
    /// one.
    serial: u64,
    /// How many catalog lists have been published since the app started. A
    /// refresh first forgets the provider, then publishes the list it read:
    /// a provider missing after a newer list is gone, while one missing
    /// before it is only being looked up again.
    catalogs: u64,
    answers: Vec<Answer>,
    /// Stands in for the routing provider in a test: each request is kept
    /// here instead of sent, and the test answers it ([`answer`]).
    #[cfg(test)]
    pub(crate) calls: Option<Vec<Call>>,
}

impl Inbox {
    /// A new number for a visit or a request.
    pub(crate) fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Counts a catalog list published to the window.
    pub(crate) fn catalog_published(&mut self) {
        self.catalogs = self.catalogs.wrapping_add(1);
    }

    /// How many catalog lists have been published.
    pub(crate) fn catalogs(&self) -> u64 {
        self.catalogs
    }

    /// The answers that came back since the last poll took them.
    pub(crate) fn take(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.answers)
    }
}

/// One read, as it is sent and as a test sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Call {
    /// Routing's list of tasks.
    Tasks {
        window: WindowId,
        visit: u64,
        request: u64,
    },
    /// The preview of one task at one reasoning and judgment level.
    Check {
        window: WindowId,
        visit: u64,
        request: u64,
        query: Query,
    },
}

impl Call {
    fn of(&self) -> (WindowId, u64, u64) {
        match self {
            Self::Tasks {
                window,
                visit,
                request,
            }
            | Self::Check {
                window,
                visit,
                request,
                ..
            } => (*window, *visit, *request),
        }
    }
}

/// An answer, by the window, visit and request it answers.
pub(crate) struct Answer {
    pub(crate) window: WindowId,
    pub(crate) visit: u64,
    pub(crate) request: u64,
    pub(crate) reply: Reply,
}

pub(crate) enum Reply {
    Tasks(Result<Vec<Task>, String>),
    Check(Result<Decision, String>),
}

/// Whether window reads can go out at all: the app holds a connection, or
/// a test stands in for the provider. A window that only looks never sends
/// one; its page asks [`can_send`].
fn linked(s: &App) -> bool {
    #[cfg(test)]
    if s.data.settings_check.calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.consumer.get().is_some())
}

/// Whether a press or a visit in window `window` may send a read: the
/// window is one the person uses, not a picture or a window a script
/// drives, and there is a connection to send it over.
pub(crate) fn can_send(s: &App, window: WindowId) -> bool {
    !s.windows.get(window).gate.looks_only() && linked(s)
}

/// Sends `call`, or keeps it for the test that stands in for the provider.
pub(crate) fn send(s: &mut App, call: Call) {
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.settings_check).calls {
        calls.push(call);
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let out = live.out.clone();
    let (window, visit, request) = call.of();
    live.runtime.spawn(async move {
        let reply = match call {
            Call::Tasks { .. } => Reply::Tasks(route_preview::tasks(&consumer).await),
            Call::Check { query, .. } => Reply::Check(query.read(&consumer).await),
        };
        out.change(move |data| take(data, window, visit, request, reply));
    });
}

fn take(data: &mut Data, window: WindowId, visit: u64, request: u64, reply: Reply) {
    match &reply {
        Reply::Tasks(Err(error)) => {
            alfonso_core::log_line!("settings: reading Routing's tasks: {error}");
        }
        Reply::Check(Err(error)) => alfonso_core::log_line!("settings: checking a task: {error}"),
        _ => {}
    }
    // Only the poll reads answers, and it writes the window they belong to.
    Shown::quiet(&mut data.settings_check).answers.push(Answer {
        window,
        visit,
        request,
        reply,
    });
}

/// Answers a request a test kept, with the bytes the provider would send,
/// through the same decoders and checks as a live answer.
#[cfg(test)]
pub(crate) fn answer(data: &mut Data, call: &Call, bytes: Result<&[u8], &str>) {
    let (window, visit, request) = call.of();
    let reply = match call {
        Call::Tasks { .. } => Reply::Tasks(
            bytes
                .map_err(str::to_owned)
                .and_then(route_preview::decode_tasks),
        ),
        Call::Check { query, .. } => {
            Reply::Check(bytes.map_err(str::to_owned).and_then(|b| query.reply(b)))
        }
    };
    take(data, window, visit, request, reply);
}
