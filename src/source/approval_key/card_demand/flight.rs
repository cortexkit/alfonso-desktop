use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::consent::observation::{
    GrantListFlight, ObservedRead, ReadStart, read_grant_list,
};
use tokio::task::AbortHandle;

use super::{ApprovalKeys, Data, Lifetime, Live, LiveRoute, LiveRoutes, PairingStamp};
use super::{RouteGeneration, Shown};

/// A visit that joined a list read sees only that read's outcome, even if a
/// newer read proves the same card before this one comes back.
#[derive(Clone, Default)]
pub(in crate::source::approval_key) struct Outcome(Rc<RefCell<Option<BTreeSet<String>>>>);

impl Outcome {
    /// The read ended, whatever it showed.
    pub(in crate::source::approval_key) fn over(&self) -> bool {
        self.0.borrow().is_some()
    }

    pub(super) fn confirmed(&self, id: &str) -> Option<bool> {
        self.0.borrow().as_ref().map(|ids| ids.contains(id))
    }
}

pub(in crate::source::approval_key) struct Flight {
    stamp: GrantListFlight,
    route: LiveRoute,
    paired: Option<PairedLifetime>,
    abort: AbortHandle,
    reply: Option<(ReadStart, Option<ObservedRead>)>,
    outcome: Outcome,
}

struct PairedLifetime {
    key: Option<[u8; 32]>,
    device_visit: Option<Lifetime<()>>,
    pairing: Option<PairingStamp>,
    losses: u64,
}

impl PairedLifetime {
    fn new(keys: &ApprovalKeys, computer: &str) -> Self {
        Self {
            key: keys.current_device(),
            device_visit: keys.device_visit.as_ref().map(Rc::downgrade),
            pairing: keys
                .registration
                .pairing_identity(computer)
                .map(|pairing| pairing.stamp().clone()),
            losses: keys.computers.get(computer).map_or(0, |held| held.losses),
        }
    }

    fn matches(&self, keys: &ApprovalKeys, computer: &str) -> bool {
        self.key == keys.current_device()
            && match (&self.device_visit, &keys.device_visit) {
                (Some(held), Some(now)) => held.ptr_eq(&Rc::downgrade(now)),
                (None, None) => true,
                _ => false,
            }
            && self.pairing.as_ref()
                == keys
                    .registration
                    .pairing_identity(computer)
                    .as_ref()
                    .map(|p| p.stamp())
            && self.losses == keys.computers.get(computer).map_or(0, |held| held.losses)
    }
}

impl Flight {
    pub(super) fn send(
        live: &Live,
        keys: &ApprovalKeys,
        route: LiveRoute,
        bucket: Option<String>,
        conn: Conn,
        start: ReadStart,
        stamp: GrantListFlight,
    ) -> Self {
        let out = live.out.clone();
        let sent = stamp.clone();
        let features = keys.settings.features();
        let paired = bucket
            .as_deref()
            .map(|computer| PairedLifetime::new(keys, computer));
        let abort = live
            .runtime
            .spawn(async move {
                let reply = read_grant_list(conn, start, features).await;
                out.change(move |data| {
                    // A reply from a task cancelled at rebind must not take its successor's slot.
                    if let Some(flight) = data.approval_keys.grant_lists.get_mut(&bucket)
                        && flight.stamp == sent
                    {
                        flight.reply = Some(reply);
                    }
                });
            })
            .abort_handle();
        Self {
            stamp,
            route,
            paired,
            abort,
            reply: None,
            outcome: Outcome::default(),
        }
    }

    pub(super) fn stamp(&self) -> &GrantListFlight {
        &self.stamp
    }

    pub(super) fn outcome(&self) -> Outcome {
        self.outcome.clone()
    }

    fn route_now(&self, keys: &ApprovalKeys, routes: &dyn LiveRoutes) -> Option<LiveRoute> {
        let computer = self.route.computer();
        let current = match self.route.generation() {
            RouteGeneration::Here(_) => routes.here(),
            RouteGeneration::Paired(_) if self.paired.as_ref()?.matches(keys, computer) => {
                routes.paired(computer)
            }
            RouteGeneration::Paired(_) => None,
        }?;
        (current.computer() == computer
            && current.generation() == self.route.generation()
            && self.route.matches_conn(current.conn()?))
        .then_some(current)
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.abort.abort();
        self.outcome
            .0
            .borrow_mut()
            .get_or_insert_with(BTreeSet::new);
    }
}

impl Live {
    /// Settles every pending list whose reply arrived. Whether any reply was
    /// taken: settling marks no redraw, so the caller can't tell otherwise.
    pub(super) fn settle_grant_lists(&self, data: &mut Data, now: i64) -> bool {
        let keys = &mut data.approval_keys;
        let mut flights = std::mem::take(&mut keys.grant_lists);
        let mut settled = false;
        let device = keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        // The mailbox stages replies in order with watch and connection events.
        // Only here, after the whole drain, can a reply corroborate a card.
        flights.retain(|computer, flight| {
            let Some(route) = flight.route_now(keys, &routes) else {
                return false;
            };
            let Some((start, reply)) = flight.reply.take() else {
                return true;
            };
            if let Some(reply) = reply {
                Shown::apply(&mut data.approvals, |held| {
                    held.learn_clock(computer.as_deref(), reply.clock(), now)
                });
                let confirmed = Shown::quiet(&mut data.approvals).settle_grant_list(
                    &route,
                    start,
                    reply,
                    &routes,
                    &keys.registration,
                    now,
                );
                *flight.outcome.0.borrow_mut() = Some(confirmed);
                settled = true;
            }
            false
        });
        keys.grant_lists = flights;
        settled
    }
}
