//! A visible permission review can corroborate its card with a pending list,
//! then ask for one registration status read. Neither read answers the review.

use std::rc::Weak as Lifetime;
use std::sync::{Arc, Weak};

use alfonso_core::approval_registration::{
    LiveRoute, LiveRoutes, PairingStamp, RouteGeneration, Step,
};
use alfonso_core::wire::bindings;
use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::consent::observation::GrantVisitMarker;

use super::grant::StatusDemand;
use super::owner::grant_setup::Reread;
use super::{Action, ApprovalKeys, ConnectedDevices, Data, Live, LocalAction, LocalState};
use super::{Busy, KeyState, Permission, Planned, Shown, Ticket};
use crate::dialog::Dialog;
use crate::source::reach::WritePlace;
use crate::state::App;

mod demand;
pub(super) mod flight;
mod visits;

pub(crate) use visits::Visits;

/// Kept on the dialog, not on the card id: a cover keeps this visit, while
/// constructing another dialog gives it a new chance ([`Visits`] names the
/// only ways an open dialog forms another). No connection is kept alive by
/// a visit.
pub(crate) struct Visit {
    place: WritePlace,
    lifetime: RouteLife,
    marker: GrantVisitMarker,
    listed: Option<flight::Outcome>,
    opening: Option<u64>,
    done: bool,
    /// If the rules couldn't start a status read, wait for their redraw
    /// signal to change before checking the listing again. An ordinary
    /// read's answer changes that signal.
    deferred_at: Option<u64>,
}

enum RouteLife {
    Here {
        computer: String,
        lifetime: Option<Lifetime<()>>,
    },
    Paired {
        link: Weak<dyn PairedLink>,
        losses: u64,
        pairing: Option<PairingStamp>,
        device: Option<Lifetime<()>>,
    },
}

impl Visit {
    pub(crate) fn new(s: &App, id: &str, place: &WritePlace) -> Option<Self> {
        let live = s.live.as_ref()?;
        let data = &s.data;
        let keys = &data.approval_keys;
        let computer = data.approvals.computer_of(id);
        let lifetime = match (computer, place) {
            (None, WritePlace::Here) => RouteLife::Here {
                computer: local_computer(data)?.into(),
                lifetime: keys.here_visit.as_ref().map(std::rc::Rc::downgrade),
            },
            (
                Some(origin),
                WritePlace::Paired {
                    fingerprint,
                    number,
                },
            ) if origin == fingerprint => RouteLife::Paired {
                link: Arc::downgrade(bound_link(data, fingerprint, *number)?),
                losses: keys.computers.get(origin).map_or(0, |held| held.losses),
                pairing: keys
                    .registration
                    .pairing_identity(origin)
                    .map(|p| p.stamp().clone()),
                device: keys.device_visit.as_ref().map(std::rc::Rc::downgrade),
            },
            _ => return None,
        };
        let mut visit = Self {
            place: place.clone(),
            lifetime,
            marker: data.approvals.grant_visit_marker(computer, id),
            listed: None,
            opening: None,
            done: false,
            deferred_at: None,
        };
        let device = keys.current_device();
        let routes = live.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        if let Some(route) = visit.route(data, id, &routes) {
            visit.observed(data, id, &route, &routes);
        }
        Some(visit)
    }

    pub(crate) fn done(&self) -> bool {
        self.done
    }

    pub(crate) fn finish(&mut self) {
        self.done = true;
        self.listed = None;
    }

    fn current(&mut self, data: &Data, id: &str) -> bool {
        let approvals = &data.approvals;
        if self.marker != approvals.grant_visit_marker(approvals.computer_of(id), id) {
            self.finish();
        }
        !self.done
    }

    /// Whether the filing this visit was formed for still stands: no
    /// retirement of the card's evidence since. Unlike [`Self::current`],
    /// it doesn't finish the visit.
    fn filing_unchanged(&self, data: &Data, id: &str) -> bool {
        let approvals = &data.approvals;
        self.marker == approvals.grant_visit_marker(approvals.computer_of(id), id)
    }

    /// Whether this visit was formed where `owed` was owed: the same answer
    /// place, and the same paired computer's pairing and count of lost
    /// links.
    fn formed_on(&self, owed: &Reread) -> bool {
        match &self.lifetime {
            RouteLife::Paired {
                losses, pairing, ..
            } => {
                self.place == owed.place
                    && *losses == owed.losses
                    && pairing.as_ref() == Some(&owed.pairing)
            }
            RouteLife::Here { .. } => false,
        }
    }

    /// Picks a route from the current owner. A visit can wait for its first
    /// connection, but cannot move to another even if the listing is identical.
    fn route(&mut self, data: &Data, id: &str, routes: &dyn LiveRoutes) -> Option<LiveRoute> {
        let keys = &data.approval_keys;
        match (
            data.approvals.computer_of(id),
            &self.place,
            &mut self.lifetime,
        ) {
            (None, WritePlace::Here, RouteLife::Here { computer, lifetime })
                if local_computer(data) == Some(computer.as_str()) =>
            {
                if keep_lifetime(lifetime, keys.here_visit.as_ref()) {
                    routes.here()
                } else {
                    self.finish();
                    None
                }
            }
            (
                Some(origin),
                WritePlace::Paired {
                    fingerprint,
                    number,
                },
                RouteLife::Paired {
                    link,
                    losses,
                    pairing,
                    device,
                },
            ) if origin == fingerprint
                && bound_link(data, fingerprint, *number)
                    .is_some_and(|current| Weak::ptr_eq(link, &Arc::downgrade(current)))
                && keys.computers.get(origin).map_or(0, |held| held.losses) == *losses =>
            {
                if !keep_lifetime(device, keys.device_visit.as_ref()) {
                    self.finish();
                    return None;
                }
                let identity = keys.registration.pairing_identity(origin);
                if pairing
                    .as_ref()
                    .is_some_and(|held| identity.as_ref().map(|p| p.stamp()) != Some(held))
                {
                    self.finish();
                    return None;
                }
                let identity = identity?;
                pairing.get_or_insert_with(|| identity.stamp().clone());
                routes.paired(origin)
            }
            _ => {
                self.finish();
                None
            }
        }
    }

    /// Whether the route this visit was formed on still stands, as
    /// [`Self::route`] would accept it, without changing the visit: the same
    /// local computer and connection lifetime, or the same paired link,
    /// losses, pairing and account key lifetime. A lifetime the visit has
    /// not taken up yet is not checked, as `route` would take it up now.
    fn route_unchanged(&self, data: &Data, id: &str) -> bool {
        let keys = &data.approval_keys;
        let same = |held: &Option<Lifetime<()>>, now: Option<&std::rc::Rc<()>>| {
            held.as_ref().is_none_or(|held| {
                now.is_some_and(|now| Lifetime::ptr_eq(held, &std::rc::Rc::downgrade(now)))
            })
        };
        match (data.approvals.computer_of(id), &self.place, &self.lifetime) {
            (None, WritePlace::Here, RouteLife::Here { computer, lifetime }) => {
                local_computer(data) == Some(computer.as_str())
                    && same(lifetime, keys.here_visit.as_ref())
            }
            (
                Some(origin),
                WritePlace::Paired {
                    fingerprint,
                    number,
                },
                RouteLife::Paired {
                    link,
                    losses,
                    pairing,
                    device,
                },
            ) => {
                origin == fingerprint
                    && bound_link(data, fingerprint, *number)
                        .is_some_and(|current| Weak::ptr_eq(link, &Arc::downgrade(current)))
                    && keys.computers.get(origin).map_or(0, |held| held.losses) == *losses
                    && same(device, keys.device_visit.as_ref())
                    && pairing.as_ref().is_none_or(|held| {
                        keys.registration
                            .pairing_identity(origin)
                            .is_some_and(|now| now.stamp() == held)
                    })
            }
            _ => false,
        }
    }

    /// The listing's opening number changes when it invalidates a grant,
    /// even if the same bytes return. Do not share or send for the old grant.
    fn observed(
        &mut self,
        data: &Data,
        id: &str,
        route: &LiveRoute,
        routes: &dyn LiveRoutes,
    ) -> bool {
        if !self.current(data, id) {
            return false;
        }
        if let Some(result) = &self.listed {
            match result.confirmed(id) {
                None => return false,
                Some(false) => {
                    self.finish();
                    return false;
                }
                Some(true) => {}
            }
        }
        let Some((_, opening)) =
            data.approvals
                .observed_grant(route, id, routes, &data.approval_keys.registration)
        else {
            return false;
        };
        if *self.opening.get_or_insert(opening) != opening {
            self.finish();
            return false;
        }
        true
    }
}

pub(crate) fn local_computer(data: &Data) -> Option<&str> {
    Shown::peek(&data.computers)
        .inventory
        .as_ref()?
        .fingerprint
        .as_deref()
}

pub(super) fn bound_link<'a>(
    data: &'a Data,
    computer: &str,
    number: u64,
) -> Option<&'a Arc<dyn PairedLink>> {
    let binding = data.computer_bindings.get(computer)?;
    match &binding.computer {
        bindings::Computer::Paired { fingerprint, link }
            if fingerprint == computer && binding.number == number =>
        {
            Some(link)
        }
        _ => None,
    }
}

fn keep_lifetime(held: &mut Option<Lifetime<()>>, now: Option<&std::rc::Rc<()>>) -> bool {
    if let Some(held) = held {
        return now.is_some_and(|now| Lifetime::ptr_eq(held, &std::rc::Rc::downgrade(now)));
    }
    *held = now.map(std::rc::Rc::downgrade);
    true
}

/// Only top dialogs in windows that can send contribute demand. This runs
/// after ordinary work and takes no state from a previous window frame.
pub(crate) fn poll(s: &mut App, _before_drain: i64) -> bool {
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return false;
    };
    let now = s.app_clock_ms();
    let listed = live.settle_grant_lists(&mut s.data, now);
    if s.run().looks_only() || s.run().draws_pictures() || s.data.approval_keys.look_only {
        return false;
    }
    let redraw = super::grant::Driver::poll(s, listed);
    // Each paired fleet card a review shows waiting on readiness is asked
    // about once, after this frame's arrivals.
    super::fleet_ready::poll(s, now);
    super::lasting_ready::poll(s, now);
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return redraw;
    };
    #[cfg(test)]
    if s.data.approval_keys.manual_replies {
        return redraw;
    }
    // A read owed to a review is let go once that opening has closed; one
    // covered by another dialog still waits for it.
    let windows = &s.windows;
    s.data.approval_keys.keep_rereads(|owed| {
        windows.find(owed.window).is_some_and(|window| {
            let opening =
                |dialog: &Dialog| matches!(dialog, Dialog::Ask(opened) if opened.serial() == owed.serial);
            Shown::peek(&window.dialog).as_ref().is_some_and(opening)
                || Shown::peek(&window.covered_dialogs)
                    .iter()
                    .any(|(dialog, _)| opening(dialog))
        })
    });
    // Keep references to this poll's openings so consuming a read cannot
    // consume another dialog opened at the same id later.
    let visits: Vec<_> = s
        .windows
        .numbered()
        .filter_map(|(number, window)| {
            if !window.on_screen || window.gate.looks_only() || Shown::peek(&window.menu).is_some()
            {
                return None;
            }
            let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
                return None;
            };
            let status_demand = s.data.approval_keys.grant.registration_status_demand(
                number,
                opened.serial(),
                &opened.id,
            );
            Some((&opened.id, opened.permission_visit(s, now)?, status_demand))
        })
        .collect();
    let before = s.data.approval_keys.seen();
    let reading = s.data.approval_keys.grant_lists.len();
    for (id, mut visit, status_demand) in visits {
        live.read_for_visit(&mut s.data, id, &mut visit, now, status_demand);
    }
    let started = s.data.approval_keys.grant_lists.len() != reading;
    if started {
        s.data.approval_keys.grant.read_started();
    }
    if started || s.data.approval_keys.seen() != before {
        // The newly issued read owns registration now, even before its
        // reply comes back. Keep the footer in step with that transition.
        return super::grant::Driver::poll(s, false) || redraw;
    }
    redraw
}

impl Live {
    fn read_for_visit(
        &self,
        data: &mut Data,
        id: &str,
        visit: &mut Visit,
        now: i64,
        status_demand: StatusDemand,
    ) {
        if !visit.current(data, id) {
            return;
        }
        let keys = &data.approval_keys;
        let device = keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let Some(route) = visit.route(data, id, &routes) else {
            return;
        };
        let observed = visit.observed(data, id, &route, &routes);
        let computer = data.approvals.computer_of(id);
        if visit.done() || !data.approvals.can_verify_filing(computer, id, now) {
            return;
        }
        if !observed {
            self.demand_grant_list(data, route, visit, id);
            return;
        }
        // A verified filing suffices for Decline. Only a reviewable grant
        // can require a second read to check the signing key.
        if !data.approvals.grant_eligible(computer, id, now) {
            visit.finish();
            return;
        }
        match status_demand {
            StatusDemand::Done => return visit.finish(),
            StatusDemand::Wait => return,
            StatusDemand::Read => {}
        }
        if keys.review_status_out(&route, &routes) {
            visit.finish();
            return;
        }
        if !keys.visit_idle(&route) || visit.deferred_at == Some(keys.seen()) {
            return;
        }
        visit.deferred_at = Some(keys.seen());
        let check_again = keys.key == KeyState::Missing;
        let pairing = match &visit.lifetime {
            RouteLife::Here { .. } => None,
            RouteLife::Paired {
                pairing, losses, ..
            } => pairing.as_ref().map(|pairing| (pairing, *losses)),
        };
        if self.read_review_status(data, &route, pairing, check_again) {
            visit.finish();
        }
    }

    /// Ask for one route-bound status read without making another list
    /// visit. The caller must first check the review still owns the request
    /// on this route and pairing. A read already owned by a review also
    /// serves this one.
    pub(super) fn read_review_status(
        &self,
        data: &mut Data,
        route: &LiveRoute,
        pairing: Option<(&PairingStamp, u64)>,
        check_again: bool,
    ) -> bool {
        let keys = &data.approval_keys;
        let device = keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let current = match route.generation() {
            RouteGeneration::Here(_) => routes.here(),
            RouteGeneration::Paired(_) => routes.paired(route.computer()).filter(|_| {
                let losses = keys
                    .computers
                    .get(route.computer())
                    .map_or(0, |held| held.losses);
                keys.registration
                    .pairing_identity(route.computer())
                    .is_some_and(|identity| Some((identity.stamp(), losses)) == pairing)
            }),
        };
        if current.is_none_or(|current| {
            current.computer() != route.computer()
                || current.generation() != route.generation()
                || !match (current.conn(), route.conn()) {
                    (Some(Conn::Here(now)), Some(Conn::Here(held))) => Arc::ptr_eq(now, held),
                    (
                        Some(Conn::Paired { link: now, .. }),
                        Some(Conn::Paired { link: held, .. }),
                    ) => Arc::ptr_eq(now, held),
                    _ => false,
                }
        }) {
            return false;
        }
        if keys.review_status_out(route, &routes) {
            return true;
        }
        if !keys.grant_list_idle(route) {
            return false;
        }
        match route.generation() {
            RouteGeneration::Here(_) => {
                if keys.registration.local_confirmation().is_some() {
                    return false;
                }
                let keys = &mut data.approval_keys;
                if let Some((route, LocalAction::Status(ticket, plan))) =
                    keys.registration_changed(|rules| {
                        let read = rules.read_local_status_on(&routes);
                        if check_again && read.is_some() {
                            rules.check_vault_again();
                        }
                        read
                    })
                {
                    keys.local_card_read = Some(ticket.clone());
                    self.run_local_on(route, LocalAction::Status(ticket, plan));
                    keys.changed();
                    return true;
                }
            }
            RouteGeneration::Paired(_) => {
                if keys.background_read_out(route.computer())
                    || keys.rules_read_waiting(route.computer())
                {
                    return false;
                }
                if let Some(Action::ReadStatus(ticket, plan)) =
                    self.issue_paired_status(data, route.computer(), check_again)
                {
                    let computer = ticket.computer().to_owned();
                    self.send_paired_read(data, ticket.clone(), plan);
                    if let Some(held) = data.approval_keys.computers.get_mut(&computer)
                        && held.rules_read.as_ref() == Some(&ticket)
                    {
                        held.card_read = Some(ticket);
                        data.approval_keys.changed();
                        return true;
                    }
                }
            }
        }
        false
    }
}

impl ApprovalKeys {
    pub(in crate::source) fn abort_local_grant_list(&mut self) {
        self.grant_lists.remove(&None);
    }

    pub(super) fn card_read_out(&self, computer: &str) -> bool {
        self.computers
            .get(computer)
            .and_then(|held| {
                held.card_read
                    .as_ref()
                    .filter(|ticket| held.rules_read.as_ref() == Some(ticket))
            })
            .is_some_and(|ticket| self.registration.is_out(ticket))
    }

    /// Once the account no longer names a key, an outstanding card read
    /// cannot count. Leave its row request and
    /// retry alone, and never retire a successor's read.
    pub(super) fn retire_card_reads(&mut self) {
        if self
            .local_card_read
            .as_ref()
            .is_some_and(|ticket| !self.registration.local_read_out(ticket))
        {
            self.local_card_read = None;
        }
        let device_known = self.current_device().is_some();
        let stale: Vec<Ticket> = self
            .computers
            .values_mut()
            .filter_map(|held| {
                held.card_read
                    .take_if(|ticket| !device_known || !self.registration.is_out(ticket))
            })
            .collect();
        for ticket in stale {
            self.retire_paired_read(&ticket);
        }
    }

    fn visit_idle(&self, route: &LiveRoute) -> bool {
        if !self.looked || self.key == KeyState::Unknown || !self.grant_list_idle(route) {
            return false;
        }
        let rules = &self.registration;
        let local = rules.local_state();
        match route.generation() {
            RouteGeneration::Here(_) => {
                // A card must never be the first reason to look in the store.
                self.looked
                    && matches!(
                        local,
                        Some(
                            LocalState::Off
                                | LocalState::On
                                | LocalState::DifferentKey
                                | LocalState::KeyGone
                                | LocalState::CheckFailed
                                | LocalState::CheckUnavailable
                        )
                    )
            }
            RouteGeneration::Paired(_) => {
                let computer = route.computer();
                // Before a key exists, only a discovery reply explicitly
                // saying this pairing is Off calls for a bound check. A
                // registration for another key can't become a setup offer.
                if self.key == KeyState::Missing
                    && (rules.connected_devices(computer) != Some(ConnectedDevices::NotRegistered)
                        || rules.permission(computer) != Some(Permission::Off))
                {
                    return false;
                }
                !self.background_read_out(computer)
                    && !self.rules_read_waiting(computer)
                    && rules.busy(computer) != Some(Busy::Checking)
                    && rules.step(computer) != Step::ReadStatus
                    && !matches!(rules.connected_devices(computer), None | Some(ConnectedDevices::Unknown | ConnectedDevices::ConfirmOutcomeUnknown | ConnectedDevices::Confirming | ConnectedDevices::TypedConfirmationNeeded))
                    // Reading can mean no permission status has been read
                    // since the device key became known, with no read in progress.
                    && !matches!(rules.permission(computer), Some(Permission::SetupUnconfirmed | Permission::TurnOffUnconfirmed | Permission::ConfirmingAgain))
            }
        }
    }
}

#[cfg(test)]
tests_in! { source: mod integration; }
#[cfg(test)]
tests_in! { source: mod tests; }
