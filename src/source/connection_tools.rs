//! The tools a plugin's server lists through its Service Connections
//! connection, for the tool area on the Catalog's side, shared by every
//! window (`alfonso_core::panes::connections::tools::shared`).
//!
//! A list is read while some window's side shows the plain view of a
//! plugin with a target, once per target however many windows show it. The
//! overview's reads and its watch (`source::connections`) say how fresh a
//! list is: each overview read is stamped as it is sent, each answer comes
//! back with its stamp, and a frame naming a new digest, the watch ending
//! and the watch working again each disable the controls until a new
//! overview and then a new list answer. A frame repeating the digest reads
//! no list. An overview that gives a shown plugin's connection another
//! health, sign-in or key, or server address reads its list again at once,
//! even while the watch is down. Nothing is read for a plugin no side shows,
//! and a list that couldn't be read is read again only at Try again or
//! after such a change, never on a timer.
//!
//! A change to a tool goes out once, at the press the input gate let
//! through (`panes::catalog::tools`), and is never sent again by the app.
//! While it is out no window can send another to that tool; once its result
//! comes the connection's list is read again where a window still shows it,
//! and the tool stays locked until that list answers. One approval of many
//! tools (`dialog::approve_tools`) goes the same way, for all of them at
//! once.

use std::time::Duration;

use alfonso_core::panes::connections::tools::shared::{Shared, Stamp};
use alfonso_core::panes::connections::tools::target::Target;
use alfonso_core::panes::connections::tools::write::{Action, Batch, Write};
use alfonso_core::wire::Op;
use alfonso_core::wire::connections::Overview;
use alfonso_core::wire::connections::tools::{self as wire, List, ListError, Refusal, Refused};

use super::connections::{self, Event};
use crate::shown::Shown;
use crate::state::App;

/// The tool lists every window shows and how fresh each is.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) shared: Shared,
}

/// Makes `change`, telling the panes that draw the tool lists only when it
/// says what they show changed.
fn apply(s: &mut App, change: impl FnOnce(&mut Shared) -> bool) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.data.connection_tools, |held| {
        changed = change(&mut held.shared);
        changed
    });
    changed
}

/// Notes the target each window's side shows the tool area of now, and
/// which targets some window shows. True when what a window shows changed.
pub(super) fn show(s: &mut App) -> bool {
    let mut shown: Vec<Target> = Vec::new();
    let mut changed = false;
    for window in s.windows.ids() {
        let target = crate::panes::catalog::tools::target(s, window);
        if let Some(target) = &target
            && !shown.contains(target)
        {
            shown.push(target.clone());
        }
        changed |= crate::panes::catalog::tools::show(s, window, target);
    }
    let demanded = apply(s, |shared| shared.demand(&shown));
    // A draft whose tool changed, went out of date or is being changed
    // closes in every window, whatever the window last drew.
    // So does the dialog of tools approved together, once its list or its
    // connection is gone; until then it follows each new list.
    crate::panes::catalog::tools::keep(s)
        | crate::dialog::approve_tools::follow(s)
        | demanded
        | changed
}

/// An overview read is being sent: the stamp its answer comes back with.
pub(super) fn overview_sent(s: &mut App) -> Stamp {
    Shown::quiet(&mut s.data.connection_tools)
        .shared
        .overview_sent()
}

/// The overview read stamped `sent` answered with `answered`, or failed.
pub(super) fn overview_answered(s: &mut App, sent: Stamp, answered: Option<&Overview>) -> bool {
    apply(s, |shared| {
        if let Some(overview) = answered {
            shared.connections_answered(sent, overview);
        }
        shared.overview_answered(sent, answered.map(|overview| overview.digest.as_str()))
    })
}

/// A frame of the running watch named `digest`.
pub(super) fn frame(s: &mut App, digest: &str) -> bool {
    apply(s, |shared| shared.frame(digest))
}

/// The watch works again after it ended, and its first frame named
/// `digest`.
pub(super) fn reopened(s: &mut App, digest: &str) -> bool {
    apply(s, |shared| shared.watch_opened() | shared.frame(digest))
}

/// The watch ended or was stopped.
pub(super) fn watch_ended(s: &mut App) -> bool {
    apply(s, Shared::watch_ended)
}

/// Whether a tool area waits for an overview read that hasn't been sent.
pub(super) fn wants_overview(s: &App) -> bool {
    Shown::peek(&s.data.connection_tools)
        .shared
        .wants_overview()
}

/// Sends the tool lists wanted now.
pub(super) fn read_lists(s: &mut App) {
    let reads = Shown::quiet(&mut s.data.connection_tools).shared.reads();
    for (target, sent) in reads {
        let request = wire::list(&target.connection_id);
        let answered = target.clone();
        let went = connections::send(s, request, Duration::ZERO, move |reply| {
            Event::Tools(answered, sent, wire::list_reply(reply))
        });
        if !went {
            // No read went: the area says the list couldn't be read, and
            // Try again asks once more.
            list_answered(s, &target, sent, Err(ListError::Unread));
        }
    }
}

/// The list read of `target` stamped `sent` came to `answer`.
pub(super) fn list_answered(
    s: &mut App,
    target: &Target,
    sent: Stamp,
    answer: Result<List, ListError>,
) -> bool {
    apply(s, |shared| shared.list_answered(target, sent, answer))
}

/// Try again, under the tool list of `target` that couldn't be read: the
/// next poll reads it, once a fresh overview allows.
pub(crate) fn retry(s: &mut App, target: &Target) {
    // Only which read is wanted changes, which no pane draws.
    if Shown::quiet(&mut s.data.connection_tools)
        .shared
        .retry(target)
    {
        s.wake_for_poll();
    }
}

/// Retry, beside a program on this computer that didn't start: the next poll
/// asks for the tools of `target` once more, which has the program started
/// again.
pub(crate) fn ask_again(s: &mut App, target: &Target) {
    // Only which read is wanted changes, which no pane draws.
    if Shown::quiet(&mut s.data.connection_tools)
        .shared
        .ask_again(target)
    {
        s.wake_for_poll();
    }
}

/// Sends `write`, which a press the input gate just let through asked for,
/// once. Nothing goes while another change to the tool is out.
pub(crate) fn write(s: &mut App, write: Write) {
    let mut sent = None;
    Shown::apply(&mut s.data.connection_tools, |held| {
        sent = held.shared.send(&write);
        sent.is_some()
    });
    let Some(sent) = sent else {
        return;
    };
    let request = write.request();
    let op = if write.action == Action::Approve {
        Op::ConnectionsToolsApprove
    } else {
        Op::ConnectionsToolsSet
    };
    let options = write.deadline().options(op);
    let went = connections::send_with(s, request, Duration::ZERO, options, move |reply| {
        Event::Wrote(sent, write.reply(reply))
    });
    if !went {
        // There is no link, so the change never left: it ends here, and
        // the list is read again before anything is pressable.
        settled(s, sent, Err(Refusal::Unconfirmed));
    }
    s.wake_for_poll();
}

/// The change stamped `sent` came to `result`.
pub(super) fn settled(s: &mut App, sent: Stamp, result: Result<(), Refusal>) -> bool {
    apply(s, |shared| shared.settled(sent, result))
}

/// Notes that `batch`, which a press the input gate just let through asked
/// for, is going out, and gives the stamp its answer comes back with. None,
/// and nothing to send, while another change to one of its tools is out.
pub(crate) fn batch_going(s: &mut App, batch: &Batch) -> Option<Stamp> {
    let mut sent = None;
    apply(s, |shared| {
        sent = shared.send_batch(batch);
        sent.is_some()
    });
    sent
}

/// Sends `batch`, noted at `sent` ([`batch_going`]), once.
pub(crate) fn approve(s: &mut App, batch: Batch, sent: Stamp) {
    let request = batch.request();
    let options = batch.deadline().options(Op::ConnectionsToolsApprove);
    let went = connections::send_with(s, request, Duration::ZERO, options, move |reply| {
        Event::Approved(sent, batch.reply(reply))
    });
    if !went {
        // There is no link, so the approval never left: it ends here.
        approved(s, sent, &Err(Refusal::Unconfirmed.into()));
    }
    s.wake_for_poll();
}

/// The approval of several tools stamped `sent` came to `result`.
pub(super) fn approved(s: &mut App, sent: Stamp, result: &Result<(), Refused>) -> bool {
    apply(s, |shared| shared.batch_settled(sent, result))
        | crate::dialog::approve_tools::answered(s, sent, result)
}
