//! Approving a release on a paired computer, over that computer's own link.
//!
//! Approval is recorded only on the computer that needs it, so a release a
//! paired computer still has to approve is reviewed there: its review is
//! prepared, read and applied over the link the app already holds to that
//! computer ([`crate::source::computer_lists::paired_conn`]), and an
//! approval whose answer was lost has its status read there, by its key.
//! Nothing approves for another computer from here; the person confirms
//! the press on this device, through the window's input gate.
//!
//! A review of such an approval is named by a route of its own,
//! `paired:<fingerprint>`, never this computer's [`super::HERE`], so the
//! press the gate lets through names the computer it acts on. It rests on
//! the one link it was opened over: the link's binding number is the
//! review's connection, and a link that drops, comes back or is paired
//! anew has another number, which retires the review and its press
//! (core's `Opened::poll_approval_reads`). Each read and the apply go out
//! only over the binding the review was opened on; a status read goes over
//! the computer's current link, since reading a status changes nothing.
//! A reply that arrives over a replaced binding is dropped.

use alfonso_core::panes::catalog::review::{
    Asked, AttemptOrigin, Inventory, ReviewKey, Sent, ServiceContinuity,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::Computer;
use alfonso_core::wire::projects::Request;
use alfonso_core::wire::projects::kinds::{Answer, Installed, installed_reply};
use alfonso_core::wire::projects::review::{self as wire, Applied, InstalledList, Reply, Status};
use subc_client_rs::CallError;

use super::super::Event as CatalogEvent;
use super::{Arrival, Event, read};
use crate::shown::Shown;
use crate::state::App;

/// The start of the route a paired computer's approval review takes.
const PAIRED: &str = "paired:";

/// The route of an approval reviewed on the paired computer `fingerprint`,
/// whose machine id is `machine`: `paired:<fingerprint>:<machine>`. The
/// machine id is the computer's own; the fingerprint only finds its link.
/// An approval sent under this route is only ever checked on that machine.
pub(crate) fn route(fingerprint: &str, machine: &str) -> String {
    format!("{PAIRED}{fingerprint}:{machine}")
}

/// The paired computer a route names, by its link's fingerprint; none for
/// this computer's own.
pub(crate) fn fingerprint(route: &str) -> Option<&str> {
    target(route).map(|(fingerprint, _)| fingerprint)
}

/// The fingerprint and machine id a paired computer's route names. A
/// machine id is hex and has no colon, so the route splits at its last.
pub(crate) fn target(route: &str) -> Option<(&str, &str)> {
    route
        .strip_prefix(PAIRED)?
        .rsplit_once(':')
        .filter(|(fingerprint, machine)| !fingerprint.is_empty() && !machine.is_empty())
}

/// How the app tells the paired computer `fingerprint` apart now: its
/// machine id and the one label it goes by, by the rule the Projects place
/// uses (`placement::Labels`): its own name when no other computer has it,
/// trimmed and regardless of case, or else its name, or "Another
/// computer", with the shortest start of its machine id, at least 8
/// digits, that no other computer's id starts with. None while the
/// directory hasn't named this computer, or the pairing can't be told
/// apart (no machine id, or one or a link another pairing shares): then no
/// approval can be offered for it.
pub(crate) fn identity(s: &App, fingerprint: &str) -> Option<(String, String)> {
    use alfonso_core::panes::projects::placement::{Computers, Labels};
    let held = Shown::peek(&s.data.project_computers);
    let computers = Computers::new(held.this_computer(), s.data.links.paired_entries());
    let candidate = computers
        .candidates()
        .iter()
        .find(|candidate| candidate.fingerprint == fingerprint)?;
    let here = s
        .data
        .computers
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.name.as_deref());
    let labels = Labels::new(
        &computers,
        here,
        |fingerprint| s.data.paired_computer_name(fingerprint),
        held.directory(),
    );
    let label = labels.peer(candidate.machine)?.to_owned();
    Some((candidate.machine.to_owned(), label))
}

/// One paired computer's installed list as an approval reads it: every row
/// with its selection and approval marks, read over the binding numbered
/// `number`. A list some row of which couldn't be read is `Failed`: an
/// approval is offered only from a complete list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    pub(crate) number: u64,
    /// Moves on with every list taken in, from any computer.
    pub(crate) revision: u64,
    pub(crate) answer: Answer<Vec<Installed>>,
}

/// The rows of `bytes` as the approval reads them, when every row the
/// readiness reading took (`rows`) reads that way too.
pub(super) fn installed(bytes: &[u8], rows: usize) -> Answer<Vec<Installed>> {
    match installed_reply(bytes) {
        Ok(list) if list.len() == rows => Answer::Read(list),
        _ => Answer::Failed,
    }
}

/// The paired computer `fingerprint`'s current link, as an approval rests
/// on it: its binding number stands for the connection, the epoch and the
/// service alike, so any of them changing reads as a different link. None
/// while the computer isn't paired or its link isn't up.
pub(crate) fn origin(s: &App, fingerprint: &str) -> Option<AttemptOrigin> {
    if !s.data.links.paired_computers().contains(fingerprint) {
        return None;
    }
    let binding = s.data.computer_bindings.get(fingerprint)?;
    let Computer::Paired {
        fingerprint: bound, ..
    } = &binding.computer
    else {
        return None;
    };
    (bound == fingerprint).then(|| AttemptOrigin {
        connection: binding.number,
        epoch: binding.number,
        service: Some(ServiceContinuity {
            incarnation: format!("{PAIRED}{fingerprint}"),
            watch: binding.number,
        }),
        computer: Some(fingerprint.to_owned()),
    })
}

/// What the app holds of `fingerprint`'s installed list for an approval:
/// current only while it was read over the computer's link that is up now.
pub(crate) fn inventory<'a>(s: &'a App, fingerprint: &str) -> Inventory<'a> {
    let held = s.data.cloud_catalog.reviews.inventories.get(fingerprint);
    let number = origin(s, fingerprint).map(|origin| origin.connection);
    Inventory {
        answer: held.map(|listed| &listed.answer),
        current: held.is_some_and(|listed| Some(listed.number) == number),
        revision: held.map_or(0, |listed| listed.revision),
    }
}

/// Whether `fingerprint`'s list could not be read over its current link.
pub(crate) fn list_failed(s: &App, fingerprint: &str) -> bool {
    matches!(
        s.data.cloud_catalog.reviews.paired.get(fingerprint),
        Some((_, super::Listed::Failed))
    ) || matches!(
        s.data.cloud_catalog.reviews.inventories.get(fingerprint),
        Some(Listed {
            answer: Answer::Failed | Answer::NotYet,
            ..
        })
    )
}

/// The binding number the review of opening `opening` was opened on, while
/// some window's dialog holds that review.
fn opening_number(s: &App, opening: u64) -> Option<u64> {
    s.windows.ids().into_iter().find_map(|id| {
        let window = s.windows.get(id);
        window
            .dialog
            .iter()
            .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
            .find_map(|dialog| match dialog {
                crate::dialog::Dialog::CatalogReview(opened) if opened.opening_id() == opening => {
                    match opened.dialog.review_key()? {
                        ReviewKey::ApproveHere { origin, .. } => Some(origin.connection),
                        ReviewKey::Fleet { .. } => None,
                    }
                }
                _ => None,
            })
    })
}

/// Sends `asked`, a read of the approval review of opening `opening`, over
/// the paired computer's link the review was opened on. A read for a link
/// since replaced, or for a review no window holds, is never sent.
pub(crate) fn ask(s: &mut App, opening: u64, asked: Asked) {
    let Some(fingerprint) = fingerprint(&asked.route).map(str::to_owned) else {
        return;
    };
    if !matches!(
        asked.request.op(),
        Op::CatalogReviewPrepare
            | Op::CatalogReviewGet
            | Op::CatalogReviewSource
            | Op::CatalogReviewCompare
    ) {
        return;
    }
    let Some(number) = opening_number(s, opening)
        .filter(|number| origin(s, &fingerprint).map(|now| now.connection) == Some(*number))
    else {
        return;
    };
    let request = asked.request.clone();
    call(s, fingerprint.clone(), number, request, move |result| {
        Event::Remote(fingerprint, number, read(opening, asked, result))
    });
}

/// Sends the approval or the status read `sent` to the paired computer its
/// route names: the apply only over the link its press was drawn on and
/// only while it is that approval's one apply, the status read over the
/// computer's current link and only while it is that approval's status
/// read. Anything else is never sent; an apply whose link is gone is known
/// not to have left this computer.
pub(crate) fn send(s: &mut App, sent: Sent) {
    let Some(fingerprint) = fingerprint(&sent.route).map(str::to_owned) else {
        return;
    };
    let reviews = &Shown::peek(&s.data.cloud_catalog).reviews;
    let Some(attempt) = reviews.attempts.get(&sent.key) else {
        return;
    };
    let Some(pressed) = attempt
        .origin
        .as_ref()
        .filter(|origin| origin.computer.as_deref() == Some(fingerprint.as_str()))
        .map(|origin| origin.connection)
    else {
        return;
    };
    let now = origin(s, &fingerprint).map(|origin| origin.connection);
    let status = sent.request.op() == Op::CatalogReviewStatus;
    let expected = if status {
        attempt.state == alfonso_core::panes::catalog::review::AttemptState::Checking
            && sent.request == wire::status(&sent.key)
    } else {
        attempt.state == alfonso_core::panes::catalog::review::AttemptState::Sent
            && sent.request.op() == Op::CatalogReviewApply
            && sent.request == attempt.tuple.request()
    };
    if !expected {
        return;
    }
    // The machine the approval went to is the only one it is checked on:
    // the computer reached over this fingerprint must still be it.
    let machine = target(&sent.route).map(|(_, machine)| machine);
    let same_machine = identity(s, &fingerprint).map(|(now, _)| now).as_deref() == machine;
    let number = match now {
        Some(number) if same_machine && (status || number == pressed) => number,
        _ => {
            use alfonso_core::panes::catalog::review::ApprovalInterruption as Stage;
            let when = if status {
                Stage::Status
            } else {
                Stage::BeforeHandoff
            };
            Shown::apply(&mut s.data.cloud_catalog, |held| {
                held.reviews.attempts.approval_interrupted(&sent.key, when)
            });
            return;
        }
    };
    let key = sent.key;
    call(
        s,
        fingerprint.clone(),
        number,
        sent.request,
        move |result| {
            if status {
                Event::RemoteStatus(key, fingerprint, Box::new(wire::status_reply(result)))
            } else {
                Event::RemoteApplied(key, fingerprint, Box::new(wire::apply_reply(result)))
            }
        },
    );
}

/// Calls `request` over the paired computer `fingerprint`'s link numbered
/// `number`, and hands its result to the poll as `event` makes it. A test's
/// stand-in answers at once; with no stand-in and no live connection
/// nothing is sent.
fn call(
    s: &mut App,
    fingerprint: String,
    number: u64,
    request: Request,
    event: impl FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
) {
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.cloud_catalog)
        .paired_review_calls
        .clone()
    {
        let result = call(&fingerprint, &request);
        Shown::quiet(&mut s.data.cloud_catalog)
            .events
            .push(CatalogEvent::Review(event(result)));
        s.wake_for_poll();
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let cancel = std::sync::Arc::default();
    let Some(write) = live.write_to_computer(&mut s.data, &fingerprint, number, &cancel) else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let _cancel = cancel;
        let result = write
            .call(
                request.op(),
                request.params(),
                alfonso_core::wire::call_options(),
            )
            .await;
        let event = event(result);
        out.change(move |data| {
            Shown::quiet(&mut data.cloud_catalog)
                .events
                .push(CatalogEvent::Review(event));
        });
    });
}

/// Takes the read `arrival`, answered over `fingerprint`'s link numbered
/// `number`, for the poll of the window whose dialog asked for it, while
/// that link is still the one held for the computer. True when taken.
pub(crate) fn arrived(s: &mut App, fingerprint: &str, number: u64, arrival: Arrival) -> bool {
    if origin(s, fingerprint).map(|origin| origin.connection) != Some(number) {
        return false;
    }
    Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .arrived
        .push(arrival);
    true
}

/// How the approval under `key` on `fingerprint` ended, or how its status
/// read did: true when that changed how it stands. A change forgets that
/// computer's installed list alone, so it is read again while a window
/// shows it; a saved approval's receipt takes readiness only from that
/// later read.
pub(super) fn answered(
    held: &mut super::Held,
    key: &str,
    fingerprint: &str,
    reply: Result<Reply<Applied>, Reply<Status>>,
) -> bool {
    let reviews = &mut held.reviews;
    let changed = match reply {
        Ok(applied) => reviews.attempts.apply_answered(key, applied),
        Err(status) => reviews.attempts.status_answered(key, status),
    };
    if !changed {
        return false;
    }
    reviews.forget_computer(fingerprint);
    if let Some(attempt) = reviews
        .attempts
        .get(key)
        .filter(|attempt| attempt.is_saved())
        && let Some(origin) = attempt.origin.clone()
    {
        let name = attempt.computer_name.clone();
        let revision = reviews.revisions;
        reviews
            .attempts
            .confirm_receipt(key, &origin, name, revision);
    }
    true
}

/// The rows of an installed list, both ways it is read: with readiness,
/// for every computer's row of a saved result, and with selections and
/// approval marks, for an approval there.
pub(super) fn decode(
    result: Result<Vec<u8>, CallError>,
) -> (Result<InstalledList, wire::Failure>, Answer<Vec<Installed>>) {
    match result {
        Ok(bytes) => {
            let rows = wire::readiness(&bytes);
            let full = match &rows {
                Ok(list) => installed(&bytes, list.rows.len()),
                Err(_) => Answer::Failed,
            };
            (rows, full)
        }
        Err(error) => (
            Err(wire::Failure::Malformed(error.to_string())),
            Answer::Failed,
        ),
    }
}
