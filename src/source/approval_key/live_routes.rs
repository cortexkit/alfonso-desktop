//! The connections a registration read may be bound to, as the window's
//! live connection holds them at the moment the rules ask ([`Routes`]), and
//! the status reads bound to them: this computer's own registration, and
//! the rules' own reads of a paired computer's.
//!
//! A read is bound only to this computer's connection as the owning [`Live`]
//! holds it now, and only while the connection callback has reported that
//! very connection's epoch. Before that report the existing unbound read is
//! the only one made, and nothing it answers can vouch for a registration.
//! The first agreeing report, and each change of connection after it, sets
//! aside everything the earlier connection had under way and reads once over
//! the new one. An answer is only kept by the call that brought it; the
//! window's poll settles it against the connection as it is then.
//!
//! A paired computer's read is bound to the link its binding holds now, and
//! only while this desktop's account key is known. A link lost or replaced,
//! even by another at the same binding number or by the same one after the
//! account was seen to drop it, and the account key going, each end what the
//! old link had under way, before anything is settled or read again.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use alfonso_core::approval_registration::{
    Action, Failure, LiveRoute, LiveRoutes, LocalAction, LocalState, LocalTarget, PairingStamp,
    RouteGeneration, Ticket,
};
use alfonso_core::wire::bindings::{self, ComputerBindings};
use alfonso_core::wire::call_options;
use alfonso_core::wire::computers::Computers;
use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::consent::Approvals;
use alfonso_core::wire::paired_approval::Plan;
use alfonso_core::wire::paired_approval::local::{LocalStatus, decode_local_status};
use alfonso_core::wire::paired_approval::registration::{
    ConfirmRefusal, StatusObservation, StatusRefusal, StatusReply,
};
use subc_client_rs::SubcConsumer;

use super::here::Reply;
use super::{ApprovalKeys, Data, Live, Planned};
use crate::shown::Shown;
use crate::source::connection::Slot;

/// The answer to a bound status read, decoded where the call ended. It is
/// not evidence of anything until the poll settles it.
pub(super) type Status = Result<LocalStatus, Failure<ConfirmRefusal>>;

/// The answer to a paired computer's bound status read, as the call brought
/// it back. Like [`Status`], it counts for nothing until the poll settles it.
pub(super) type PairedStatus = Result<StatusObservation, Failure<StatusRefusal>>;

/// What the window's live connection offers the registration rules right
/// now, borrowed from its owner for as long as one call to the rules lasts.
pub(super) struct Routes<'a> {
    /// The owning [`Live`]'s own connection slot; a replacement [`Live`]
    /// owns another.
    consumer: &'a Slot,
    /// The epoch the connection callback last reported, zero once it
    /// dropped, none before the first report.
    reported: &'a Option<u64>,
    /// This computer's identifier in the local inventory, and the names of
    /// the computers paired with it.
    computers: &'a Computers,
    /// The link each paired computer's lists are read through now, with its
    /// binding number.
    bindings: &'a ComputerBindings,
    /// This desktop's account key as the account gives it now; none while it
    /// gives none or one that isn't a key.
    device: Option<&'a [u8; 32]>,
}

impl LiveRoutes for Routes<'_> {
    /// This computer's connection, only while the callback's report names
    /// the epoch it is at now. A dropped connection is reported as zero, and
    /// a connection that has moved on since its last report has no route
    /// until it is reported again.
    fn here(&self) -> Option<LiveRoute> {
        let consumer = self.consumer.get()?;
        let reported = (*self.reported).filter(|epoch| *epoch != 0)?;
        let computer = self.computers.inventory.as_ref()?.fingerprint.as_deref()?;
        let route = LiveRoute::here(computer, Conn::Here(consumer.clone()))?;
        (route.generation() == RouteGeneration::Here(reported)).then_some(route)
    }

    /// The link `fingerprint`'s binding holds now, under that binding's
    /// number, only while this desktop's account key is known: the pairing
    /// the rules hold names the key it was made with, which says nothing of
    /// the key the account has now. This computer's connection never stands
    /// in for a paired one.
    fn paired(&self, fingerprint: &str) -> Option<LiveRoute> {
        self.device?;
        let binding = self.bindings.get(fingerprint)?;
        let bindings::Computer::Paired {
            fingerprint: bound,
            link,
        } = &binding.computer
        else {
            return None;
        };
        if bound != fingerprint {
            return None;
        }
        let name = self
            .computers
            .inventory
            .as_ref()
            .and_then(|inventory| {
                inventory
                    .devices
                    .iter()
                    .find(|device| device.fingerprint == fingerprint)
            })
            .and_then(|device| device.name.as_deref());
        let conn = Conn::Paired {
            fingerprint: bound.clone(),
            link: link.clone(),
            name: crate::source::reach::shown_computer_name(name, fingerprint).map(str::to_owned),
        };
        LiveRoute::paired(binding.number, conn)
    }
}

impl<'a> Routes<'a> {
    pub(super) fn for_data(
        consumer: &'a Slot,
        data: &'a Data,
        device: Option<&'a [u8; 32]>,
    ) -> Self {
        Self {
            consumer,
            reported: &data.sign_ins_transport_epoch,
            computers: Shown::peek(&data.computers),
            bindings: Shown::peek(&data.computer_bindings),
            device,
        }
    }
}

impl Live {
    /// The routes as this connection holds them, for the rules to bind to.
    pub(super) fn routes<'a>(
        &'a self,
        reported: &'a Option<u64>,
        computers: &'a Computers,
        bindings: &'a ComputerBindings,
        device: Option<&'a [u8; 32]>,
    ) -> Routes<'a> {
        Routes {
            consumer: &self.consumer,
            reported,
            computers,
            bindings,
            device,
        }
    }
}

/// The connection to this computer that the rules' local reads are bound
/// to, and the bound reads that concern the window.
#[derive(Default)]
pub(super) struct Bound {
    /// The consumer the current reads are bound to; none while reads go
    /// unbound. Held weakly, so a dropped consumer is never taken for a new
    /// one that happens to reuse its memory.
    owner: Option<Weak<SubcConsumer>>,
    /// The read that discovers what this connection has registered, while
    /// it is out.
    discovery: Option<Ticket>,
    /// The discovery was set aside by a change of key before it answered,
    /// leaving the row with no answer at all: read once more at the next
    /// poll, over the same connection.
    rediscover: bool,
    /// Answers the calls brought back, for the poll to settle.
    answers: Vec<(Ticket, Status)>,
}

impl Bound {
    fn same_owner(&self, next: Option<&Weak<SubcConsumer>>) -> bool {
        match (&self.owner, next) {
            (None, None) => true,
            (Some(held), Some(next)) => Weak::ptr_eq(held, next),
            _ => false,
        }
    }
}

fn owner_of(route: &LiveRoute) -> Option<Weak<SubcConsumer>> {
    match route.conn()? {
        Conn::Here(consumer) => Some(Arc::downgrade(consumer)),
        Conn::Paired { .. } => None,
    }
}

fn target_of(route: &LiveRoute) -> Option<LocalTarget> {
    match route.generation() {
        RouteGeneration::Here(epoch) => Some(LocalTarget {
            computer: route.computer().into(),
            epoch,
        }),
        RouteGeneration::Paired(_) => None,
    }
}

impl ApprovalKeys {
    /// A review can use a bound read that another surface already owns. The
    /// caller checks the route before joining; it needn't mark the read as
    /// a card read or change how the other surface takes its answer.
    pub(super) fn review_status_out(&self, route: &LiveRoute, routes: &dyn LiveRoutes) -> bool {
        match route.generation() {
            RouteGeneration::Here(_) => self
                .local_card_read
                .iter()
                .chain(self.bound.discovery.iter())
                .any(|ticket| self.registration.local_read_out(ticket)),
            RouteGeneration::Paired(_) => {
                self.computers.get(route.computer()).is_some_and(|held| {
                    held.rules_read
                        .as_ref()
                        .is_some_and(|ticket| self.paired_conn(ticket, routes).is_some())
                })
            }
        }
    }

    /// Tells the rules which connection to this computer's own Connected
    /// Devices is current, and whether it can check the person now.
    ///
    /// While `routes` has an agreeing route the reads are bound to its
    /// consumer: a new consumer, epoch or computer starts from no answer and
    /// gets one read, returned for the poll to send over that route. With
    /// none, `target` (the connection as the unbound path finds it) is
    /// followed as before ([`Self::observe_here`]). When a bound connection
    /// begins or ends, or its consumer is replaced (even by one at the same
    /// epoch), what the earlier one had planned or asked for is set aside
    /// before anything new is observed.
    pub(super) fn observe_routes(
        &mut self,
        target: Option<LocalTarget>,
        check: bool,
        routes: &dyn LiveRoutes,
    ) -> Option<(LiveRoute, LocalAction)> {
        let Some(route) = routes.here() else {
            if self.bound.owner.is_some() {
                // The bound reads end even where the unbound target is the
                // same computer at the same epoch.
                self.retire_bound();
                self.here_target = None;
                self.registration_changed(|rules| rules.observe_local_target(None));
                self.changed();
            }
            self.observe_here(target, check);
            return None;
        };
        let owner = owner_of(&route);
        let target = target_of(&route);
        let mut read = None;
        if self.here_target != target || !self.bound.same_owner(owner.as_ref()) {
            self.retire_bound();
            self.bound.owner = owner;
            self.here_target = target;
            self.registration_changed(|rules| rules.observe_local_consumer(routes));
            read = self.read_bound(routes);
            self.changed();
        }
        if self.registration_changed(|rules| rules.observe_local_check(check)) {
            self.changed();
        }
        read
    }

    /// Everything the earlier connection had under way here ends: the
    /// local steps still queued for it (a removal among them), the
    /// daemon's check of the person, the discovery waiting to be made
    /// again and any answer not yet settled.
    fn retire_bound(&mut self) {
        self.planned
            .retain(|work| !matches!(work, Planned::Local(_)));
        self.daemon = None;
        self.bound = Bound::default();
    }

    /// The connection to this computer changed or dropped: no read is bound
    /// to the consumer any more.
    pub(super) fn unbind(&mut self) {
        self.bound = Bound::default();
    }

    /// Asks the rules for one status read bound to the current consumer, as
    /// the discovery of what it has registered.
    fn read_bound(&mut self, routes: &dyn LiveRoutes) -> Option<(LiveRoute, LocalAction)> {
        let read = self.registration_changed(|rules| rules.read_local_status_on(routes));
        if let Some((_, LocalAction::Status(ticket, _))) = &read {
            self.bound.discovery = Some(ticket.clone());
        }
        read
    }

    /// A bound read's call ended. Only the poll decides what it means.
    pub(super) fn bound_answered(&mut self, ticket: Ticket, status: Status) {
        #[cfg(test)]
        {
            self.local_answers += 1;
        }
        self.bound.answers.push((ticket, status));
    }

    /// Settles each answer a bound call brought back, against the routes as
    /// they are now: only an answer to the read still out, over the consumer
    /// and epoch still current and reported, counts. Any other is set aside
    /// without a look at the key store.
    pub(super) fn settle_bound(&mut self, routes: &dyn LiveRoutes) {
        if self.bound.answers.is_empty() {
            return;
        }
        for (ticket, status) in std::mem::take(&mut self.bound.answers) {
            if self.bound.discovery.as_ref() == Some(&ticket) {
                self.bound.discovery = None;
            }
            if !self.registration.local_read_out(&ticket) || routes.here().is_none() {
                continue;
            }
            let look = self.wants_keys_after(&status);
            self.registration_changed(|rules| {
                rules.local_status_finished_on(routes, &ticket, status)
            });
            if look && !self.registration.local_read_out(&ticket) {
                self.need_keys();
            }
        }
        self.changed();
    }

    /// Tells the rules what the key store holds. A discovery that the change
    /// of key sets aside before it answers leaves the row with nothing read,
    /// so it is made once more at the next poll; several changes before that
    /// poll still make one read.
    pub(super) fn observe_keys(&mut self, keys: alfonso_core::approval_registration::Keys) {
        self.grant.key_half_made = matches!(
            keys.approval,
            alfonso_core::approval_registration::Slot::HalfMade(_)
        );
        let discovery = self
            .bound
            .discovery
            .take()
            .filter(|ticket| self.registration.local_read_out(ticket));
        self.registration_changed(|rules| rules.observe_keys(keys));
        let Some(ticket) = discovery else {
            return;
        };
        if self.registration.local_read_out(&ticket) {
            self.bound.discovery = Some(ticket);
        } else if self.registration.local_state() == Some(LocalState::Reading) {
            self.bound.rediscover = true;
        }
    }

    /// Makes again, once, a discovery a change of key set aside: only over
    /// the consumer it was for, only while the row still has no answer and
    /// nothing else is being read or done here.
    pub(super) fn rediscover(
        &mut self,
        routes: &dyn LiveRoutes,
    ) -> Option<(LiveRoute, LocalAction)> {
        if !std::mem::take(&mut self.bound.rediscover) {
            return None;
        }
        let route = routes.here()?;
        if !self.bound.same_owner(owner_of(&route).as_ref())
            || self.here_target != target_of(&route)
            || self.registration.local_state() != Some(LocalState::Reading)
        {
            return None;
        }
        self.read_bound(routes)
    }
}

/// One of the rules' status reads of a paired computer, bound to that
/// computer's link, from when it is issued until its answer is settled or it
/// is set aside: what the poll checks the answer against.
pub(super) struct PairedRead {
    ticket: Ticket,
    /// The link it was bound to, held weakly so it keeps nothing alive.
    link: Weak<dyn PairedLink>,
    /// That link's binding number.
    number: u64,
    /// The pairing it reads, as the rules held it when it was issued.
    pairing: PairingStamp,
    /// This desktop's account key when it was issued.
    device: [u8; 32],
    /// How often the computer's link had been lost or replaced then
    /// ([`super::Computer::losses`]).
    losses: u64,
}

/// A paired computer's link as the poll last found it: its binding number,
/// and the link itself, held weakly so that it is told apart from another at
/// the same number without being kept alive.
pub(super) type SeenLink = (u64, Weak<dyn PairedLink>);

fn seen_link(number: u64, conn: &Conn) -> Option<SeenLink> {
    match conn {
        Conn::Paired { link, .. } => Some((number, Arc::downgrade(link))),
        Conn::Here(_) => None,
    }
}

fn link_of(route: &LiveRoute) -> Option<Weak<dyn PairedLink>> {
    match route.conn()? {
        Conn::Paired { link, .. } => Some(Arc::downgrade(link)),
        Conn::Here(_) => None,
    }
}

/// Whether `route` is the link `read` was bound to: the same link under the
/// same binding number.
fn same_link(read: &PairedRead, route: &LiveRoute) -> bool {
    route.generation() == RouteGeneration::Paired(read.number)
        && link_of(route).is_some_and(|link| Weak::ptr_eq(&link, &read.link))
}

/// Whether an answer is about the pairing `identity` names. A failure names
/// none, so it never contradicts one.
fn names_pairing(
    identity: &alfonso_core::approval_registration::PairingIdentity,
    reply: &PairedStatus,
) -> bool {
    let Ok(observation) = reply else {
        return true;
    };
    let facts = match &observation.reply {
        StatusReply::Registered(facts) => &facts.pairing,
        StatusReply::None(facts) => facts,
    };
    facts.pairing_id == identity.pairing_id() && facts.computer == identity.remote_static_key()
}

impl ApprovalKeys {
    /// Reads from a paired computer and the deadlines they report belong
    /// to the device key from the last poll, not a cached key from before
    /// the account became unreadable.
    pub(in crate::source) fn current_device(&self) -> Option<[u8; 32]> {
        self.device_key.filter(|_| self.device_read)
    }

    /// Retires evidence after following links: the account and binding can
    /// both report the same loss, and a device change can replace the pairing.
    pub(super) fn retire_lost_grant_routes(
        &mut self,
        approvals: &mut Approvals,
        device_lost: bool,
    ) {
        for (computer, held) in &mut self.computers {
            let link_lost = held.losses > held.grant_losses;
            held.grant_losses = held.losses;
            let pairing = self
                .registration
                .pairing_identity(computer)
                .map(|identity| identity.stamp().clone());
            let pairing_lost = held.grant_pairing.is_some() && held.grant_pairing != pairing;
            held.grant_pairing = pairing;
            if link_lost || pairing_lost || device_lost {
                self.grant_lists.remove(&Some(computer.clone()));
                approvals.retire_grant_route(Some(computer));
            }
        }
    }

    /// Follows each paired computer's link as the poll finds it now
    /// (`ready`), before any answer is settled or any read is sent. `lost`
    /// names the computers whose link the account was seen to drop since the
    /// last poll, and `device_lost` says this desktop's account key went or
    /// changed since then.
    ///
    /// A computer whose link went, moved to another link or number, or was
    /// seen lost, and every computer when the account key went, sets aside
    /// the rules' read bound to its old link. One whose link is replaced
    /// under the same binding number, or comes back as the same link after
    /// the account was seen to drop it, or every linked computer when the
    /// account key went, is told to the rules as a link that went and then
    /// another that came, since the rules know links only by their number:
    /// what was read or planned over the old one ends, and the new one is
    /// read again. Every other computer keeps what it has.
    pub(super) fn follow_links(
        &mut self,
        ready: &[(String, u64, Conn)],
        lost: &BTreeSet<String>,
        device_lost: bool,
    ) {
        for (computer, ..) in ready {
            self.computers.entry(computer.clone()).or_default();
        }
        let mut replaced = Vec::new();
        let mut retired = Vec::new();
        for (computer, held) in &mut self.computers {
            let now = ready
                .iter()
                .find(|(listed, ..)| listed == computer)
                .and_then(|(_, number, conn)| seen_link(*number, conn));
            let went = device_lost || lost.contains(computer);
            let (moved, same_number) = match (&held.seen, &now) {
                (Some((was, old)), Some((number, new))) => {
                    (was != number || !Weak::ptr_eq(old, new), was == number)
                }
                (Some(_), None) => (true, false),
                (None, _) => (false, false),
            };
            if went || moved {
                held.losses += 1;
                retired.push(computer.clone());
                if same_number {
                    replaced.push(computer.clone());
                }
            }
            held.seen = now;
        }
        for computer in retired {
            self.presence.invalidate_review_registration(&computer);
            self.retire_presence(&computer);
        }
        let links: Vec<(String, u64)> = ready
            .iter()
            .map(|(computer, number, _)| (computer.clone(), *number))
            .collect();
        self.end_links(&replaced, &links);
    }

    /// Account events can drop and restore the same link in a single frame.
    /// Invalidate the affected computers before applying queued replies, even
    /// if the final links look unchanged. Other computers keep their status.
    pub(crate) fn links_lost(&mut self, lost: &BTreeSet<String>) {
        if !lost.is_empty() {
            self.fleet_inputs_changed();
        }
        let mut gone = Vec::new();
        for computer in lost {
            self.presence.invalidate_review_registration(computer);
            self.retire_presence(computer);
            let Some(held) = self.computers.get_mut(computer) else {
                continue;
            };
            held.losses += 1;
            if held.seen.is_some() {
                gone.push(computer.clone());
            }
        }
        // The links the rules were last told of, as the poll found them.
        let links: Vec<(String, u64)> = self
            .computers
            .iter()
            .filter_map(|(computer, held)| {
                held.seen
                    .as_ref()
                    .map(|(number, _)| (computer.clone(), *number))
            })
            .collect();
        self.end_links(&gone, &links);
        if !gone.is_empty() {
            self.registration_changed(|rules| {
                rules.observe_links(
                    links
                        .iter()
                        .map(|(computer, number)| (computer.as_str(), *number)),
                )
            });
        }
    }

    /// Sets aside every paired read bound to a link its computer has since
    /// lost, and tells the rules that the links of the computers `replaced`
    /// names went, leaving `links` otherwise as they are: what was read or
    /// planned over those links ends, and those computers are read again.
    /// The caller then tells the rules the links as they are now.
    fn end_links(&mut self, replaced: &[String], links: &[(String, u64)]) {
        let set_aside: Vec<Ticket> = self
            .computers
            .values()
            .filter_map(|held| {
                held.bound
                    .as_ref()
                    .filter(|read| read.losses != held.losses)
            })
            .map(|read| read.ticket.clone())
            .collect();
        for ticket in &set_aside {
            self.retire_paired_read(ticket);
        }
        if replaced.is_empty() {
            return;
        }
        for computer in replaced {
            self.forget_link(computer);
        }
        self.registration_changed(|rules| {
            rules.observe_links(
                links
                    .iter()
                    .filter(|(computer, _)| !replaced.contains(computer))
                    .map(|(computer, number)| (computer.as_str(), *number)),
            )
        });
        self.changed();
    }

    /// What was read or is being read over `computer`'s old link no longer
    /// says anything, its presence watch goes with that link, and the new
    /// link is read at once, as a new number's would be.
    fn forget_link(&mut self, computer: &str) {
        let Some(held) = self.computers.get_mut(computer) else {
            return;
        };
        held.reading = None;
        held.rules_read = None;
        held.replay = None;
        held.read_for = None;
        held.status_retry = None;
        self.retire_presence(computer);
    }

    /// Sets aside the paired read with `ticket`: the rules stop waiting for
    /// it if they still do, which changes nothing it would have read, and
    /// its own marker goes. A read issued after it is left alone.
    pub(super) fn retire_paired_read(&mut self, ticket: &Ticket) {
        if let Some(held) = self.computers.get_mut(ticket.computer()) {
            held.bound.take_if(|read| read.ticket == *ticket);
            if held.rules_read.as_ref() == Some(ticket) {
                held.rules_read = None;
            }
        }
        if self.registration.is_out(ticket) {
            self.registration_changed(|rules| rules.cancel(ticket));
        }
        self.changed();
    }

    /// Whether `ticket` is the rules' read bound to its computer's link.
    pub(super) fn paired_read(&self, ticket: &Ticket) -> bool {
        self.computers
            .get(ticket.computer())
            .and_then(|held| held.bound.as_ref())
            .is_some_and(|read| read.ticket == *ticket)
    }

    /// Keeps what the rules' read with `ticket` was bound to.
    pub(super) fn paired_read_issued(
        &mut self,
        route: &LiveRoute,
        ticket: &Ticket,
        device: [u8; 32],
    ) {
        let computer = ticket.computer();
        let (Some(link), RouteGeneration::Paired(number), Some(identity)) = (
            link_of(route),
            route.generation(),
            self.registration.pairing_identity(computer),
        ) else {
            self.retire_paired_read(ticket);
            return;
        };
        let held = self.computers.entry(computer.to_owned()).or_default();
        held.bound = Some(PairedRead {
            ticket: ticket.clone(),
            link,
            number,
            pairing: identity.stamp().clone(),
            device,
            losses: held.losses,
        });
    }

    /// The link the rules' read with `ticket` may still go over: the one it
    /// was bound to, while the computer kept it, the pairing is the one it
    /// was issued for and the account key is the same.
    fn paired_conn(&self, ticket: &Ticket, routes: &dyn LiveRoutes) -> Option<Conn> {
        let computer = ticket.computer();
        let held = self.computers.get(computer)?;
        let read = held.bound.as_ref().filter(|read| read.ticket == *ticket)?;
        let route = routes.paired(computer)?;
        let identity = self.registration.pairing_identity(computer)?;
        (self.registration.is_out(ticket)
            && held.losses == read.losses
            && self.current_device() == Some(read.device)
            && same_link(read, &route)
            && *identity.stamp() == read.pairing)
            .then(|| route.conn().cloned())
            .flatten()
    }

    /// A paired read's call ended. Only the poll decides what it means.
    pub(super) fn paired_answered(&mut self, ticket: Ticket, reply: PairedStatus) {
        self.paired_answers.push((ticket, reply));
    }

    /// Settles each answer a paired read brought back, against the routes as
    /// they are now. Only an answer to the read the rules still wait for, over
    /// the link it was bound to while the computer kept it, for the same
    /// pairing and account key, and about that pairing, counts: it is
    /// applied as the rules' read's answer always was. Any other answer is
    /// set aside before it changes what was read, what is retried or what is
    /// shown, and the rules stop waiting for its read.
    pub(super) fn settle_paired(&mut self, routes: &dyn LiveRoutes) {
        if self.paired_answers.is_empty() {
            return;
        }
        for (ticket, reply) in std::mem::take(&mut self.paired_answers) {
            let current = self.paired_conn(&ticket, routes).is_some()
                && self
                    .registration
                    .pairing_identity(ticket.computer())
                    .is_some_and(|identity| names_pairing(&identity, &reply));
            if !current {
                self.retire_paired_read(&ticket);
                continue;
            }
            if let Some(held) = self.computers.get_mut(ticket.computer()) {
                held.bound = None;
            }
            self.rules_read_answered(&ticket, &reply);
            let next =
                self.registration_changed(|rules| rules.status_finished_on(routes, &ticket, reply));
            self.settled(next);
        }
    }
}

impl Live {
    /// The rules' read of what `computer` holds for this desktop, bound to
    /// that computer's link as it is now; none while it has no link, this
    /// desktop's account key isn't known, or the rules have something out
    /// there.
    pub(super) fn issue_paired_read(&self, data: &mut Data, computer: &str) -> Option<Action> {
        self.issue_paired_status(data, computer, false)
    }

    /// The read-only permission check can also run before the approval key
    /// exists. It is still issued and settled by the same bound read owner.
    pub(super) fn issue_paired_status(
        &self,
        data: &mut Data,
        computer: &str,
        check_again: bool,
    ) -> Option<Action> {
        let device = data.approval_keys.current_device()?;
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            Some(&device),
        );
        let keys = &mut data.approval_keys;
        let (route, action) = keys.registration_changed(|rules| {
            if check_again {
                rules.check_again_on(computer, &routes)
            } else {
                rules.read_status_on(computer, &routes)
            }
        })?;
        keys.paired_read_issued(&route, action.ticket(), device);
        Some(action)
    }

    /// Sends the rules' bound read with `ticket` over the link it was bound
    /// to, only while that is still the computer's link; otherwise nothing
    /// is sent and the read is set aside. The call holds the link only while
    /// it lasts, and its answer is only kept for the poll to settle.
    pub(super) fn send_paired_read(&self, data: &mut Data, ticket: Ticket, plan: Plan) {
        let device = data.approval_keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let keys = &mut data.approval_keys;
        let Some((op, params, conn)) = keys
            .paired_conn(&ticket, &routes)
            .and_then(|conn| super::request(&plan, &conn).map(|(op, params)| (op, params, conn)))
        else {
            return keys.retire_paired_read(&ticket);
        };
        keys.rules_read_sent(&ticket);
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let reply = super::status_result(conn.call(op, &params, call_options()).await);
            out.change(move |data| data.approval_keys.paired_answered(ticket, reply));
        });
    }
}

/// Decodes a bound status read's answer as the call brought it.
pub(super) fn status_of(reply: Reply) -> Status {
    match reply {
        Ok(bytes) => decode_local_status(&bytes).map_err(Failure::from),
        Err(error) => Err(super::here::refused(&error).unwrap_or(Failure::Unreachable)),
    }
}

#[cfg(test)]
impl Live {
    /// The grant binding the rules give this computer's agreeing route now.
    pub(crate) fn test_local_binding(
        &self,
        data: &super::Data,
    ) -> Option<alfonso_core::approval_registration::GrantBinding> {
        let device = data.approval_keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            crate::shown::Shown::peek(&data.computers),
            crate::shown::Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let route = routes.here()?;
        data.approval_keys
            .registration
            .grant_binding(&route, &routes)
    }
}

#[cfg(test)]
impl ApprovalKeys {
    /// Looks at the key store at once and tells the rules, as the look the
    /// poll runs would.
    pub(crate) fn test_look(&mut self) {
        let (found, password_only) = super::store::look(&self.store, &self.opener);
        self.looked = true;
        self.looked_at(found, password_only);
    }

    /// How many answers to this computer's own status reads the window has
    /// taken, bound and unbound alike, whether or not they settled anything.
    pub(crate) fn test_local_answers(&self) -> usize {
        self.local_answers
    }
}

#[cfg(test)]
impl crate::state::App {
    /// Turn off on this computer's row, as its press starts it: the gate
    /// lets the drawn operation through once, then the step is queued.
    pub(crate) fn test_local_turn_off(&mut self) {
        let which = self.windows.first_id();
        let prepared = self
            .data
            .approval_keys
            .registration
            .prepare_local_turn_off()
            .expect("Turn off is offered");
        assert!(super::presence_ui::authorize(
            self,
            which,
            "row",
            &prepared.operation(),
            alfonso_core::gate::Press::Direct
        ));
        let now = crate::gate::now(self);
        let keys = &mut self.data.approval_keys;
        let gate = &mut self.windows.get_mut(which).gate;
        let action = keys
            .registration
            .start_local(prepared, gate, now)
            .expect("Turn off starts");
        keys.plan_local(Some(action));
    }

    /// Check again on this computer's row: one read is queued.
    pub(crate) fn test_local_check_again(&mut self) {
        let keys = &mut self.data.approval_keys;
        let read = keys.registration.check_local_again();
        assert!(read.is_some(), "Check again reads");
        keys.plan_local(read);
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;

#[cfg(test)]
mod grant_lifetime_tests {
    use super::*;
    use crate::source::approval_key::TEST_DEVICE_KEY;
    use crate::source::desktop_account::AccountKey;
    use crate::source::reach::fake::Recorder;
    use alfonso_core::{approval_registration::Pairing, wire::Link};

    const A: &str = "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0";
    const B: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";

    fn fleet() -> (Data, Live, Arc<dyn PairedLink>) {
        let mut data = Data::new(Link::Connecting);
        let (a, b) = (Recorder::new().link(), Recorder::new().link());
        let ready = [(A.into(), a), (B.into(), b.clone())];
        data.links.stand_in(
            &[(A, "box-a"), (B, "box-b")],
            ready
                .iter()
                .cloned()
                .map(|(computer, link)| (computer, Some(link))),
        );
        data.computer_bindings.resolve(ready);
        let live = Live::for_avatar_benchmark(Arc::new(|| {}));
        (data, live, b)
    }

    fn poll(data: &mut Data, live: &Live, key: AccountKey) {
        live.run_approval_keys(data, key, BTreeSet::new(), 0);
    }

    fn known() -> AccountKey {
        AccountKey::Known(hex::encode(TEST_DEVICE_KEY))
    }

    fn pairing() -> Pairing {
        Pairing {
            computer: A.into(),
            remote_static_key: "01".repeat(32),
            pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1".into(),
            device_key: TEST_DEVICE_KEY,
        }
    }

    #[test]
    fn paired_grant_markers_follow_account_and_binding_losses_once() {
        let (mut data, live, b) = fleet();
        let a_marker = |data: &Data| data.approvals.grant_visit_marker(Some(A), "a");
        let before = a_marker(&data);
        poll(&mut data, &live, known());
        assert!(a_marker(&data) == before, "the first link is not a loss");
        let untouched = data.approvals.grant_visit_marker(Some(B), "b");
        let version = Shown::version(&data.approvals);
        let number = data.computer_bindings.get(A).unwrap().number;

        // The account poll sees two drops but hands over one set, and the
        // binding poll sees the same link as before.
        data.links.account.lose([A.into(), A.into()]);
        let lost = data.links.account.take_lost();
        assert_eq!(lost, BTreeSet::from([A.into()]));
        data.approval_keys.links_lost(&lost);
        poll(&mut data, &live, known());
        let returned = a_marker(&data);
        assert!(returned != before, "the account saw a loss within the poll");
        assert_eq!(data.computer_bindings.get(A).unwrap().number, number);

        // On the next loss both sources notice the drop, which stays down.
        let losses = data.approval_keys.computers[A].losses;
        data.approval_keys.links_lost(&lost);
        data.computer_bindings.resolve([(B.into(), b)]);
        poll(&mut data, &live, known());
        assert_eq!(data.approval_keys.computers[A].losses, losses + 2);
        let down = a_marker(&data);
        assert!(down != returned, "a later drop must still retire the route");
        poll(&mut data, &live, known());
        assert!(
            a_marker(&data) == down,
            "a link still down doesn't retire again"
        );
        assert!(data.approvals.grant_visit_marker(Some(B), "b") == untouched);
        assert_eq!(Shown::version(&data.approvals), version);
    }

    #[test]
    fn paired_grant_markers_follow_pairing_and_device_lifetimes() {
        let (mut data, live, _) = fleet();
        let marker = |data: &Data| data.approvals.grant_visit_marker(Some(A), "waiting");
        let before = marker(&data);
        poll(&mut data, &live, known());
        let number = data.computer_bindings.get(A).unwrap().number;
        data.approval_keys.registration.pair(pairing());
        poll(&mut data, &live, known());
        assert!(
            marker(&data) == before,
            "first device and pairing aren't losses"
        );

        data.approval_keys.registration.unpair(A);
        data.approval_keys.registration.pair(pairing());
        poll(&mut data, &live, known());
        let paired_again = marker(&data);
        assert!(
            paired_again != before,
            "the pairing changed without a link change"
        );
        assert_eq!(data.computer_bindings.get(A).unwrap().number, number);

        let visit = data.approval_keys.device_visit.clone().unwrap();
        let next_key = AccountKey::Known(hex::encode([17; 32]));
        poll(&mut data, &live, next_key.clone());
        assert!(std::rc::Rc::ptr_eq(
            &visit,
            data.approval_keys.device_visit.as_ref().unwrap()
        ));
        let changed_key = marker(&data);
        assert!(
            changed_key != paired_again,
            "the key changed within the device visit"
        );

        poll(&mut data, &live, AccountKey::Unread);
        let unavailable = marker(&data);
        assert!(
            unavailable != changed_key,
            "the device visit ended without a key change"
        );
        poll(&mut data, &live, next_key);
        assert!(
            marker(&data) == unavailable,
            "learning the key again isn't a loss"
        );
    }
}
