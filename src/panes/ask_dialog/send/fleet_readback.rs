//! Reading a fleet filing's own list again, once, after an answer whose
//! reply proved nothing: a Decline on either route that was lost or came
//! back doubtful, or, on this computer's list, an Allow's vault commit or
//! its choice whose outcome nobody can know.
//!
//! The read goes over the route the answer went over, page by page (core's
//! `fleet_secret_card::readback`), and only while that route's connection
//! or link is the one the answer went over: it is checked before each page
//! is asked for, when each one comes back and when the result is applied.
//! A change ends the read knowing nothing. It sends nothing and frees
//! nothing: no attempt is held any less, and nothing is offered again.
//!
//! - The filing still waits: nothing changes on the card.
//! - The filing is gone from a list read whole that declares
//!   `secret-use-envelope`: only that filing leaves the list. An uncertain
//!   vault commit still needs the card's status before the dialog says what
//!   became of it. A card that replaced the filing is never settled.
//! - Anything else: nothing.
//!
//! Either list is read with the features every list read declares, so a
//! read can prove a filing gone only while the app asks for fleet cards to
//! be listed (core's `fleet_secret_card::allow_enabled`).

use alfonso_core::fleet_secret_card::decline::Feed;
use alfonso_core::fleet_secret_card::readback::{Fold, Readback, Step, Target};
use alfonso_core::panes::ask_dialog::approval;
use alfonso_core::wire::consent::{Answered, Card};
use subc_client_rs::CallError;

use super::super::sender;
use crate::state::{App, WindowId};

/// The reads under way, for the whole app.
#[derive(Default)]
pub(in crate::panes::ask_dialog) struct Readbacks {
    next: u64,
    open: Vec<Read>,
    /// The features a test's read declares in place of the list's own.
    #[cfg(test)]
    pub(in crate::panes::ask_dialog) declaring: Option<Vec<&'static str>>,
}

struct Read {
    serial: u64,
    route: Route,
    fold: Fold,
    /// Whether the read is for a Decline held as unresolved.
    decline: bool,
}

/// The connection or link an answer went over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::panes::ask_dialog) enum Route {
    /// This computer's connection at `epoch`.
    Local { epoch: u64 },
    /// Paired computer `computer`'s link under binding `binding`.
    Paired { computer: String, binding: u64 },
}

impl Route {
    /// The route a Decline drawn on `feed` went over; none for a paired
    /// card whose link had no binding.
    pub(in crate::panes::ask_dialog) fn of(feed: &Feed) -> Option<Self> {
        match feed {
            Feed::Local { epoch } => Some(Self::Local { epoch: *epoch }),
            Feed::Paired {
                computer,
                binding: Some(binding),
                ..
            } => Some(Self::Paired {
                computer: computer.clone(),
                binding: *binding,
            }),
            Feed::Paired { binding: None, .. } => None,
        }
    }

    fn computer(&self) -> Option<&str> {
        match self {
            Self::Local { .. } => None,
            Self::Paired { computer, .. } => Some(computer),
        }
    }

    /// Whether the route is still the one the app holds now.
    fn current(&self, s: &App) -> bool {
        match self {
            Self::Local { epoch } => *epoch != 0 && s.data.sign_ins_transport_epoch == Some(*epoch),
            Self::Paired { computer, binding } => s
                .data
                .computer_bindings
                .get(computer)
                .is_some_and(|held| held.number == *binding),
        }
    }
}

/// Starts the one read of `target`'s list over `route`, for a Decline held
/// as unresolved (`decline`) or a local Allow. Nothing is read when the
/// route is gone already.
pub(in crate::panes::ask_dialog) fn start(
    s: &mut App,
    target: Target,
    route: Route,
    decline: bool,
) {
    if !route.current(s) {
        alfonso_core::log_line!("fleet answer not read back: its route is gone");
        return;
    }
    let now = s.app_clock_ms();
    let features = s
        .data
        .approval_keys
        .settings
        .features()
        .for_route(route.computer().is_some());
    let readbacks = &mut s.panes.ask_dialog.fleet_readbacks;
    #[cfg(test)]
    let fold = match &readbacks.declaring {
        Some(features) => Fold::declaring_for_tests(target, now, features),
        None => Fold::new(target, now, features),
    };
    #[cfg(not(test))]
    let fold = Fold::new(target, now, features);
    readbacks.next += 1;
    let serial = readbacks.next;
    let params = fold.first();
    readbacks.open.push(Read {
        serial,
        route,
        fold,
        decline,
    });
    ask(s, serial, params);
}

/// Asks for the next page of read `serial`, over its route.
fn ask(s: &mut App, serial: u64, params: serde_json::Value) {
    let Some(route) = read(s, serial).map(|read| read.route.clone()) else {
        return;
    };
    #[cfg(test)]
    if let Some(wire) = s.panes.ask_dialog.fleet_list_wire.clone() {
        let (_, _, body) =
            alfonso_core::wire::request(alfonso_core::wire::Op::ConsentList, &params);
        let reply = wire(alfonso_core::wire::Op::ConsentList, body);
        s.panes.ask_dialog.vault_calls.push(Box::pin(async move {
            let reply = reply
                .await
                .unwrap_or_else(|_| Err(CallError::OutcomeUnknown("lost reply".into())));
            crate::source::VaultReply::Fleet(crate::source::FleetReply::Page { serial, reply })
        }));
        return;
    }
    let binding = match &route {
        Route::Local { .. } => 0,
        Route::Paired { binding, .. } => *binding,
    };
    let asked = match s.live.as_ref() {
        Some(live) => live.read_fleet_page(&mut s.data, route.computer(), binding, params, serial),
        None => false,
    };
    if !asked {
        end(s, serial, "its route is gone");
    }
}

fn read(s: &App, serial: u64) -> Option<&Read> {
    s.panes
        .ask_dialog
        .fleet_readbacks
        .open
        .iter()
        .find(|read| read.serial == serial)
}

/// Ends read `serial` knowing nothing.
fn end(s: &mut App, serial: u64, why: &str) {
    s.panes
        .ask_dialog
        .fleet_readbacks
        .open
        .retain(|read| read.serial != serial);
    alfonso_core::log_line!("fleet answer read back: nothing known, {why}");
}

/// Takes the page read `serial` asked for. The route must still be the
/// one the read started on; then the page is read, and the next one asked
/// for over the same route, or the result applied.
pub(in crate::panes::ask_dialog) fn landed(
    s: &mut App,
    here: WindowId,
    serial: u64,
    reply: &Result<Vec<u8>, CallError>,
) {
    let now = s.app_clock_ms();
    let readbacks = &s.panes.ask_dialog.fleet_readbacks;
    let Some(at) = readbacks.open.iter().position(|read| read.serial == serial) else {
        return;
    };
    if !readbacks.open[at].route.current(s) {
        return end(s, serial, "its route changed");
    }
    let step = s.panes.ask_dialog.fleet_readbacks.open[at]
        .fold
        .page(reply, now);
    match step {
        Step::Page(params) => ask(s, serial, params),
        Step::Done(readback) => {
            let read = s.panes.ask_dialog.fleet_readbacks.open.remove(at);
            told(s, here, read, readback);
        }
    }
}

/// What the read told, applied while its route is still current.
fn told(s: &mut App, here: WindowId, read: Read, readback: Readback) {
    let target = read.fold.target().clone();
    if readback == Readback::Unknown {
        alfonso_core::log_line!("fleet answer read back: nothing known");
        return;
    }
    if read.decline {
        s.panes.ask_dialog.fleet_unresolved.told(&target);
    }
    let checking = !read.decline
        && s.panes
            .ask_dialog
            .fleet_attempts
            .statuses()
            .any(|status| status.target().matches_fleet(&target));
    if readback == Readback::Absent && !read.decline && !checking {
        s.panes
            .ask_dialog
            .fleet_attempts
            .no_longer_waits(target.card(), target.round());
    }
    if readback == Readback::Absent && still_the_filing(s, here, &read.route, &target) {
        if checking {
            // Absence tells us to ask for the card, not why the card went.
            return super::settle_approval(s, target.card(), target.round());
        }
        let which = super::holder_or(s, target.card(), here);
        // The vault granted before the choice went, so a card gone from its
        // list after this app's own Allow is that Allow's doing.
        let allowed = !read.decline
            && s.panes
                .ask_dialog
                .fleet_attempts
                .allowed(target.card(), target.round());
        let outcome = if allowed {
            approval::outcome(Ok(Answered::Taken))
        } else {
            super::ended_while_checking()
        };
        super::apply_approval_outcome(
            s,
            which,
            target.card(),
            target.round(),
            outcome,
            false,
            false,
        );
    }
}

/// Whether the card listed under `target`'s id is that filing on `route`,
/// or none is, and the window holding it shows that same filing or none.
pub(super) fn still_the_filing(s: &App, here: WindowId, route: &Route, target: &Target) -> bool {
    let same = |card: &Card| {
        card.fleet
            .as_deref()
            .is_some_and(|filing| target.is(filing))
    };
    let listed = match s.data.approvals.cards.get(target.card()) {
        None => true,
        Some(card) => same(card) && s.data.approvals.computer_of(&card.id) == route.computer(),
    };
    let which = super::holder_or(s, target.card(), here);
    let shown = sender::in_window(&s.windows, which, target.card())
        .is_none_or(|opened| opened.approval_card.borrow().as_ref().is_none_or(same));
    route.current(s) && listed && shown
}
