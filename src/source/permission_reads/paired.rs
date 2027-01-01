//! A paired computer's permissions, read and revoked only over that
//! computer's own link, through the permissions route its catalog offers
//! ([`DetailsCatalog::paired_permissions`]).
//!
//! Each paired computer has a schedule of its own, by machine id, beside
//! this computer's: at most one read on its way, a read it owes after a
//! revoke, and the windows that want its list. It is read only
//! while it owes a read, a revoke of one of its rows is under way or waits
//! to be applied, or a window declared it wants the list
//! ([`Data::want_paired_permissions`]); never because this computer's own
//! list was read, which says nothing of another computer. No computer waits
//! for another's answer.
//!
//! A read belongs to the link it went out on: the pairing's fingerprint and
//! the binding number the app gave that link. A reply that comes back after
//! the pairing went or was replaced proves nothing, and counts as a failed
//! read. Rows read over an earlier link, or kept after a failed read, can be
//! looked at but not revoked, until a read over the computer's current link
//! answers. A computer paired anew is another computer: nothing held of the
//! earlier pairing stays, and no answer to it counts.
//!
//! A row's revoke goes once, after its press passed the window's input gate,
//! over the offers the row was read with. Its end, or the loss of its answer,
//! owes that computer one read of its whole list, which settles what became
//! of the row. Nothing is ever sent a second time.
//!
//! [`elsewhere`](super::elsewhere) says what the Permissions page draws of
//! these.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Instant;

use alfonso_core::gate::Operation;
use alfonso_core::panes::permissions::Removals;
use alfonso_core::panes::projects::placement::{Candidate, Computers};
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::{CancelWrite, DetailsCatalog, PairedPermissions};
use alfonso_core::wire::permissions::{
    self, EmailAccount, EmailRecipients, Grant, Identity, InventoryRead, ListSource, Permissions,
    REREAD_THERE, RemovalScope, Revoke, ScopeKind, Scoped,
};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::shown::Shown;
use crate::source::{Data, Live};
use crate::state::{App, WindowId};

pub(crate) mod dismissal;

/// Who wants a paired computer's list read: one opening in one window, such
/// as a pane of the Permissions page, by its number. Each withdraws only its
/// own, so one window letting go leaves every other's standing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Interest {
    pub(crate) window: WindowId,
    pub(crate) opening: u64,
}

/// A paired computer's list as the app holds it, and whether its rows may
/// be revoked now: they were read over the computer's current link, and no
/// read has failed since.
#[cfg(test)]
pub(crate) struct PairedRows<'a> {
    pub(crate) held: &'a Permissions,
    pub(crate) current: bool,
}

/// What a paired computer shares now, each checked on its own.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Offers {
    pub(crate) list: bool,
    pub(crate) revoke: bool,
}

/// Every paired computer's schedule, by machine id.
#[derive(Default)]
pub(crate) struct Schedules {
    pub(super) machines: BTreeMap<String, Schedule>,
    /// The panes of the Permissions page that want every paired computer's
    /// list.
    pages: HashSet<Interest>,
}

/// One paired computer's list and the reads and revokes it is part of.
#[derive(Default)]
pub(super) struct Schedule {
    pub(super) held: Permissions,
    /// The removals of its permissions that count on several computers.
    pub(super) removals: Removals,
    /// The pairing everything here was read over.
    pairing: Option<String>,
    /// The computer was unpaired since. Pairing it again starts it over.
    unpaired: bool,
    /// When its list last answered, by the app's clock; none before it did.
    pub(super) read_at: Option<i64>,
    /// It answered since the app last noted the time.
    pub(super) answered: bool,
    /// Something the page draws of it changed since the page's state was
    /// last brought up to date.
    pub(super) changed: bool,
    /// The number of the last read begun when a revoke's answer was lost: the
    /// first whole list read after it says whether the row was revoked.
    lost: Option<u64>,
    /// The link and offers of the last read that answered with a list,
    /// which a revoke of its rows goes over.
    read_over: Option<Route>,
    /// The link the last read began on: a read over a new link goes at
    /// once, but only the first.
    began_over: Option<(String, u64)>,
    /// The read on its way, and the link it went out on.
    pub(super) out: Option<(Ticket, Route)>,
    /// A read is owed after a revoke's end.
    owed: bool,
    /// The next read goes as soon as one may, without waiting for the
    /// usual time: a reply came back after the pairing changed, or a window
    /// newly wants the list.
    soon: bool,
    retry: super::RetryPresentation,
    interest: HashSet<Interest>,
    details: HashSet<WindowId>,
    sending: Vec<Sending>,
    /// The removals under way of permissions that count on several computers.
    shared: Vec<SharedSending>,
    dismissing: Option<dismissal::Sending>,
}

/// One removal under way of a permission that counts on several computers, as
/// [`Sending`].
struct SharedSending {
    identity: Identity,
    link: (String, u64),
    cancel: Arc<CancelWrite>,
}

/// One revoke under way, on the link of the rows it was pressed on. Until
/// it is handed to the link, `cancel` stops it ([`sweep`]).
struct Sending {
    grant: Grant,
    link: (String, u64),
    cancel: Arc<CancelWrite>,
}

/// Which read a reply answers, on which link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ticket {
    sequence: u64,
    link: (String, u64),
}

/// The verified way to a paired computer now: its pairing's fingerprint,
/// the binding of its link, and the catalog that link last gave.
#[derive(Clone)]
pub(crate) struct Route {
    fingerprint: String,
    binding: Binding,
    catalog: DetailsCatalog,
}

impl Route {
    pub(super) fn link(&self) -> (String, u64) {
        (self.fingerprint.clone(), self.binding.number)
    }

    fn permissions<'a>(&'a self, machine: &'a str) -> Result<PairedPermissions<'a>, CallError> {
        self.catalog.paired_permissions(
            &self.binding,
            Candidate {
                machine,
                fingerprint: &self.fingerprint,
            },
        )
    }

    pub(super) fn lists(&self, machine: &str) -> Option<bool> {
        self.permissions(machine).ok()?.lists()
    }

    /// Whether `machine` shares its list and the revoke, as
    /// [`PairedPermissions::shared`] says.
    pub(super) fn shared(&self, machine: &str) -> Option<bool> {
        self.permissions(machine).ok()?.shared()
    }
}

/// The paired computer `machine`, when the app can tell it apart from
/// every other (`placement::Computers`), its link is up and that link gave
/// its catalog: none otherwise. A name never finds a computer.
pub(super) fn route_now(data: &Data, machine: &str) -> Option<Route> {
    let fingerprint = candidate(data, machine)?;
    let binding = Shown::peek(&data.computer_bindings)
        .get(&fingerprint)?
        .clone();
    let catalog = Shown::peek(&data.details_actions)
        .offers
        .catalog(&fingerprint, &binding)?
        .clone();
    let route = Route {
        fingerprint,
        binding,
        catalog,
    };
    route.permissions(machine).ok()?;
    Some(route)
}

/// Whether `value` is a machine id: 32 lowercase hex digits, as the
/// directory and the pairings spell it. A name or a fingerprint never is.
pub(super) fn machine_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The fingerprint of the pairing of `machine`, while the app can tell
/// that computer apart from every other.
fn candidate(data: &Data, machine: &str) -> Option<String> {
    let held = Shown::peek(&data.project_computers);
    let computers = Computers::new(held.this_computer(), data.links.paired_entries());
    computers
        .candidate(machine)
        .map(|candidate| candidate.fingerprint.to_owned())
}

impl Schedule {
    /// Whether the rows came from a read over `route`'s link with no
    /// failed read since.
    pub(super) fn current_over(&self, route: &Route) -> bool {
        self.held.failed.is_none()
            && self.held.inventory.is_some()
            && self
                .read_over
                .as_ref()
                .is_some_and(|over| over.link() == route.link())
    }

    /// Whether the computer is read on the usual timer: a window wants its
    /// list, or one of its revokes is under way or waits to be applied.
    fn timed(&self) -> bool {
        self.visible()
            || !self.sending.is_empty()
            || !self.shared.is_empty()
            || self.held.saved.iter().any(|saved| !saved.over)
    }

    fn visible(&self) -> bool {
        !self.interest.is_empty() || !self.details.is_empty()
    }

    /// Whether the last read, begun over `route`'s link, failed.
    pub(super) fn failed_over(&self, route: &Route) -> bool {
        self.out.is_none()
            && self.held.failed.is_some()
            && self.began_over.as_ref() == Some(&route.link())
    }

    /// Forgets everything of an earlier pairing. A revoke not yet handed to
    /// its link is stopped, and the answer to one that was counts for nothing.
    fn start_over(&mut self) {
        if let Some(sent) = self.dismissing.take() {
            sent.cancel.cancel();
        }
        for cancel in self
            .sending
            .iter()
            .map(|sending| &sending.cancel)
            .chain(self.shared.iter().map(|sending| &sending.cancel))
        {
            cancel.cancel();
        }
        *self = Self {
            interest: std::mem::take(&mut self.interest),
            details: std::mem::take(&mut self.details),
            soon: true,
            changed: true,
            ..Self::default()
        };
    }

    /// Owes a read of the whole list, for the end or the loss of a revoke.
    fn owe(&mut self, lost: bool) {
        if lost {
            self.lost = Some(self.held.read_sequence());
        }
        self.held.read_whole_next();
        self.owed = true;
    }

    /// Whether anything needs the computer's link and offers.
    fn wanted(&self) -> bool {
        self.timed() || self.owed || self.out.is_some()
    }

    /// Starts the read due now over `route`, if any, and returns its
    /// ticket and the version it sends. A read over a link the rows weren't
    /// read over asks for the whole list.
    fn begin(&mut self, route: &Route, now: Instant) -> Option<(Ticket, Option<String>)> {
        if self.out.is_some() {
            return None;
        }
        let link = route.link();
        let fresh = self.began_over.as_ref() != Some(&link);
        let timed = if self.visible() {
            self.held
                .next_read(now, REREAD_THERE)
                .is_some_and(|at| at <= now)
        } else {
            self.timed() && self.held.due_after(REREAD_THERE)
        };
        if !(self.owed || timed || self.timed() && (self.soon || fresh)) {
            return None;
        }
        self.owed = false;
        self.soon = false;
        let elsewhere = !self
            .read_over
            .as_ref()
            .is_some_and(|over| over.link() == link);
        if elsewhere {
            self.held.read_whole_next();
        }
        let since = self.held.begin_read_at(now);
        let ticket = Ticket {
            sequence: self.held.read_sequence(),
            link: link.clone(),
        };
        self.began_over = Some(link);
        self.out = Some((ticket.clone(), route.clone()));
        self.retry.begin();
        Some((ticket, since))
    }
}

impl Schedules {
    pub(super) fn retry_waiting(&self, machine: &str) -> bool {
        self.machines
            .get(machine)
            .is_some_and(|schedule| *schedule.retry.active)
    }

    #[cfg(test)]
    fn interested(&self) -> bool {
        self.machines.values().any(Schedule::visible)
    }

    /// Whether any paired computer's list is wanted for any reason.
    pub(super) fn wanted(&self) -> bool {
        self.machines.values().any(Schedule::wanted)
    }
}

impl Data {
    /// Details joins the existing schedule for just the Fonso's computer. A
    /// visit doesn't make a current list due again.
    pub(super) fn details_want(&mut self, shown: Vec<(WindowId, String)>) {
        for schedule in self.permission_reads.paired.machines.values_mut() {
            schedule.details.clear();
        }
        for (window, machine) in shown {
            if machine_id(&machine) {
                self.permission_reads
                    .paired
                    .machines
                    .entry(machine)
                    .or_default()
                    .details
                    .insert(window);
            }
        }
    }

    pub(crate) fn retry_paired_permissions(&mut self, machine: &str) {
        if let Some(schedule) = self.permission_reads.paired.machines.get_mut(machine) {
            schedule.soon = true;
            schedule.retry.queued = true;
        }
    }

    /// Declares that `interest` wants the paired computer `machine`'s list
    /// read. Nothing is read until the app can tell that computer apart
    /// from every other, over its own link (`placement::Computers`): until
    /// then the interest only has the directory read that names this
    /// computer. False, and nothing is kept, for a value that is no machine
    /// id at all.
    pub(crate) fn want_paired_permissions(&mut self, machine: &str, interest: Interest) -> bool {
        if !machine_id(machine) {
            return false;
        }
        let schedule = self
            .permission_reads
            .paired
            .machines
            .entry(machine.to_owned())
            .or_default();
        // A window that newly wants the list is shown what the computer
        // says now, not what an earlier read brought.
        schedule.soon |= schedule.interest.insert(interest);
        true
    }

    /// The panes of the Permissions page now in sight want every paired
    /// computer's list, and no pane that left does.
    pub(super) fn page_wants(&mut self, pages: HashSet<Interest>) {
        let before = std::mem::replace(&mut self.permission_reads.paired.pages, pages.clone());
        for gone in before.difference(&pages) {
            for schedule in self.permission_reads.paired.machines.values_mut() {
                schedule.interest.remove(gone);
            }
        }
        if pages.is_empty() {
            if !before.is_empty() {
                for schedule in self.permission_reads.paired.machines.values_mut() {
                    schedule.changed |= schedule.held.left();
                }
            }
            return;
        }
        let machines: BTreeSet<String> = self
            .links
            .paired_entries()
            .iter()
            .filter_map(|entry| entry.box_id)
            .map(str::to_owned)
            .collect();
        for machine in machines {
            for page in &pages {
                self.want_paired_permissions(&machine, *page);
            }
        }
    }

    /// Withdraws `interest`'s want of `machine`'s list, leaving every other
    /// window's.
    #[cfg(test)]
    pub(crate) fn withdraw_paired_permissions(&mut self, machine: &str, interest: Interest) {
        if let Some(schedule) = self.permission_reads.paired.machines.get_mut(machine) {
            schedule.interest.remove(&interest);
        }
    }

    /// The window `window` is closing: every want of a paired computer's
    /// list declared in it goes with it, and no other window's.
    pub(crate) fn withdraw_paired_permissions_in(&mut self, window: WindowId) {
        for schedule in self.permission_reads.paired.machines.values_mut() {
            schedule.details.remove(&window);
            schedule
                .interest
                .retain(|interest| interest.window != window);
        }
    }

    /// The paired computer `machine`'s list as held, if it was ever read.
    #[cfg(test)]
    pub(crate) fn paired_permissions(&self, machine: &str) -> Option<PairedRows<'_>> {
        let schedule = self.permission_reads.paired.machines.get(machine)?;
        let current = route_now(self, machine).is_some_and(|route| schedule.current_over(&route));
        Some(PairedRows {
            held: &schedule.held,
            current,
        })
    }

    /// Whether `machine` shares its list, and the revoke, over its current
    /// link.
    #[cfg(test)]
    pub(crate) fn paired_permission_offers(&self, machine: &str) -> Option<Offers> {
        let route = route_now(self, machine)?;
        let there = route.permissions(machine).ok()?;
        Some(Offers {
            list: there.check_list().is_ok(),
            revoke: there.check_revoke().is_ok(),
        })
    }
}

/// The pairings whose offers the paired schedules need observed: those of
/// every paired computer whose list is wanted.
pub(crate) fn offers_needed(data: &Data) -> impl Iterator<Item = String> + '_ {
    data.permission_reads
        .paired
        .machines
        .iter()
        .filter(|(_, schedule)| schedule.wanted())
        .filter_map(|(machine, _)| candidate(data, machine))
}

/// Starts over each computer that was paired anew: under another key, or
/// again after it had been unpaired. While the account doesn't say which
/// computers are paired, nothing is known to have changed.
fn follow_pairings(data: &mut Data) {
    if !data.links.pairings_known() {
        return;
    }
    let entries = data.links.paired_entries();
    for (machine, schedule) in &mut data.permission_reads.paired.machines {
        let pairing = entries
            .iter()
            .find(|entry| entry.box_id == Some(machine))
            .map(|entry| entry.fingerprint);
        let Some(pairing) = pairing else {
            schedule.unpaired |= schedule.pairing.is_some();
            continue;
        };
        if schedule.unpaired
            || schedule
                .pairing
                .as_deref()
                .is_some_and(|held| held != pairing)
        {
            schedule.start_over();
        }
        if schedule.pairing.is_none() {
            schedule.pairing = Some(pairing.to_owned());
        }
    }
}

/// Stops each revoke not yet handed to its link whose row no longer stands
/// as it was pressed: the computer's link changed, a read failed, or the
/// row is gone, changed or no longer the only one with its module and id.
fn sweep(data: &mut Data) {
    let machines: Vec<String> = data
        .permission_reads
        .paired
        .machines
        .iter()
        .filter(|(_, schedule)| {
            !schedule.sending.is_empty()
                || !schedule.shared.is_empty()
                || schedule.dismissing.is_some()
        })
        .map(|(machine, _)| machine.clone())
        .collect();
    for machine in machines {
        let link = route_now(data, &machine).map(|route| route.link());
        let Some(schedule) = data.permission_reads.paired.machines.get(&machine) else {
            continue;
        };
        if let Some(sent) = &schedule.dismissing {
            sent.check(data, &machine);
        }
        for sending in &schedule.sending {
            let stands = link.as_ref() == Some(&sending.link)
                && schedule.held.failed.is_none()
                && schedule.held.inventory.as_ref().is_some_and(|inventory| {
                    let grant = &sending.grant;
                    let mut same = inventory
                        .shown()
                        .filter(|row| row.module == grant.module && row.id == grant.id);
                    same.next() == Some(grant) && same.next().is_none()
                });
            if !stands {
                sending.cancel.cancel();
            }
        }
        for sending in &schedule.shared {
            let stands = link.as_ref() == Some(&sending.link)
                && schedule.held.failed.is_none()
                && schedule.held.inventory.as_ref().is_some_and(|inventory| {
                    inventory
                        .shown()
                        .any(|row| row.identity().as_ref() == Some(&sending.identity))
                });
            if !stands {
                sending.cancel.cancel();
            }
        }
    }
}

/// Starts each paired computer's read due now, after stopping the revokes
/// whose rows no longer stand. Returns the next deadline for a visible list.
pub(super) fn poll(live: &Live, data: &mut Data, now: Instant) -> Option<Instant> {
    follow_pairings(data);
    sweep(data);
    let machines: Vec<String> = data
        .permission_reads
        .paired
        .machines
        .keys()
        .cloned()
        .collect();
    let mut next = None;
    for machine in machines {
        let Some(route) = route_now(data, &machine) else {
            continue;
        };
        if !super::elsewhere::connected(data, &route.fingerprint) {
            continue;
        }
        if route
            .permissions(&machine)
            .and_then(|there| there.check_list())
            .is_err()
        {
            continue;
        }
        let Some(schedule) = data.permission_reads.paired.machines.get_mut(&machine) else {
            continue;
        };
        let Some((ticket, since)) = schedule.begin(&route, now) else {
            if schedule.visible() {
                next = next
                    .into_iter()
                    .chain(schedule.held.next_read(now, REREAD_THERE))
                    .min();
            }
            continue;
        };
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let reply = match route.permissions(&machine) {
                Ok(there) => there.list(since).await,
                Err(error) => Err(error),
            };
            let reply = permissions::list_outcome(reply);
            out.change(move |data| {
                landed(data, &machine, &ticket, reply);
            });
        });
    }
    next
}

/// Takes in the reply to `machine`'s read `ticket`. A reply to
/// any other read is dropped. One that came back after the computer's link
/// changed counts as a failed read: only a fresh read over the link that
/// reaches it now can show its rows again.
fn landed(
    data: &mut Data,
    machine: &str,
    ticket: &Ticket,
    reply: Result<(InventoryRead, Vec<String>), String>,
) {
    let link = route_now(data, machine).map(|route| route.link());
    let reads = &mut data.permission_reads;
    let Some(schedule) = reads.paired.machines.get_mut(machine) else {
        return;
    };
    let Some((_, over)) = schedule.out.take_if(|(out, _)| out == ticket) else {
        alfonso_core::log_line!(
            "permissions: dropped a paired computer's reply to an earlier read"
        );
        return;
    };
    schedule.retry.finish();
    let same = link.as_ref() == Some(&ticket.link);
    let reply = if same {
        reply
    } else {
        alfonso_core::log_line!("permissions: a paired computer's list answered over a gone link");
        schedule.soon = true;
        Err("The other computer’s link changed before its list answered.".into())
    };
    let sequence = ticket.sequence;
    let whole = matches!(reply, Ok((InventoryRead::Full(_), _)));
    let incomplete = schedule.held.catalog_since().is_some();
    let answered = reply.is_ok();
    let mut changed = schedule.held.apply_read(reply);
    let complete = schedule
        .held
        .inventory
        .as_ref()
        .is_some_and(|inventory| !inventory.catalog_incomplete);
    if whole || (incomplete && complete) {
        if let Some(inventory) = &schedule.held.inventory {
            let (held, removals) = (&schedule.held, &mut schedule.removals);
            let before = super::drawn(held, removals, true);
            removals.read(inventory, sequence);
            changed |= super::drawn(held, removals, true) != before;
        }
        if schedule.lost.is_some_and(|lost| sequence > lost) {
            if complete {
                schedule.lost = None;
            }
            changed |= schedule.held.settle_lost();
        }
    }
    schedule.changed |= changed;
    if answered && schedule.held.failed.is_none() {
        schedule.answered = true;
        schedule.read_over = Some(over);
    }
}

/// What a press on a paired row's revoke authorizes: the removal of the
/// row `grant` of `machine`'s list, by its module and id, on that computer
/// alone. The target names the computer, the module and the id as a JSON
/// array, so no id can be read as another's; the choice is a digest of the
/// whole row, so a row replaced under the same id is another operation.
pub(crate) fn revoke_operation(machine: &str, grant: &Grant) -> Operation {
    Operation {
        kind: Op::PermissionsRevoke.name(),
        target: json!(["paired", machine, grant.module, grant.id]).to_string(),
        choice: row_digest(grant),
    }
}

/// A SHA-256 digest of every part of `grant`. The derived debug output
/// leaves an email rule's account, addresses and recipients out, so those
/// are added on their own.
fn row_digest(grant: &Grant) -> String {
    let email = match &grant.scope_kind {
        Some(ScopeKind::Email(Some(scope))) => {
            let account = match &scope.account {
                EmailAccount::Gmail {
                    connection_id,
                    address,
                    credential_id,
                    account_id,
                } => json!(["gmail", connection_id, address, credential_id, account_id]),
                EmailAccount::AppleMail {
                    address,
                    mail_account_id,
                } => json!(["apple_mail", address, mail_account_id]),
            };
            let recipients = match &scope.recipients {
                EmailRecipients::Anyone => json!(["anyone"]),
                EmailRecipients::Replies => json!(["replies"]),
                EmailRecipients::Domain(domain) => json!(["domain", domain]),
                EmailRecipients::Exact(address) => json!(["exact", address]),
            };
            json!([scope.computer, account, scope.from, recipients])
        }
        _ => Value::Null,
    };
    let row = json!([format!("{grant:?}"), email]).to_string();
    alfonso_core::wire::upload::sha256(row.as_bytes())
}

/// The way to revoke something of `machine`'s list now: the list was read
/// over the computer's current link with no failed read since, and the
/// computer still shares the list and the revoke on the offers it was read
/// with.
fn way_now(data: &Data, machine: &str) -> Option<Route> {
    let route = route_now(data, machine)?;
    let schedule = data.permission_reads.paired.machines.get(machine)?;
    if schedule.unpaired
        || schedule.pairing.as_ref() != Some(&route.fingerprint)
        || !schedule.current_over(&route)
    {
        return None;
    }
    let over = schedule.read_over.as_ref()?;
    over.permissions(machine).ok()?.check_revoke().ok()?;
    Some(over.clone())
}

/// The way to revoke `grant` of `machine`'s list now, if the row may be
/// revoked: [`way_now`], and the row is a revocable ordinary permission, the
/// only one with its module and id in the whole list.
fn revocable(data: &Data, machine: &str, grant: &Grant) -> Option<Route> {
    let way = way_now(data, machine)?;
    let held = &data.permission_reads.paired.machines.get(machine)?.held;
    way.permissions(machine)
        .ok()?
        .can_revoke(held, grant)
        .then_some(way)
}

/// The link the question about `grant` belongs to, while the row may be
/// revoked over it. A question opened on another one is out of date.
pub(crate) fn revoke_link(data: &Data, machine: &str, grant: &Grant) -> Option<(String, u64)> {
    Some(revocable(data, machine, grant)?.link())
}

/// The link the review of a permission of `machine` that counts on several
/// computers belongs to, while a removal can go over it.
pub(crate) fn removal_link(data: &Data, machine: &str) -> Option<(String, u64)> {
    Some(way_now(data, machine)?.link())
}

/// Whether `machine`'s list still has the permission `identity`, which counts
/// on several computers.
pub(crate) fn still_listed(data: &Data, machine: &str, identity: &Identity) -> bool {
    let schedule = data.permission_reads.paired.machines.get(machine);
    schedule
        .and_then(|schedule| schedule.held.inventory.as_ref())
        .is_some_and(|inventory| {
            inventory
                .shown()
                .any(|row| row.identity().as_ref() == Some(identity))
        })
}

impl App {
    /// Revokes `grant`, a row of the paired computer `machine`'s list, once
    /// its press passed the window's input gate for exactly this computer,
    /// module, id and row ([`revoke_operation`]). Nothing goes while the row
    /// can't be revoked ([`revocable`]), and nothing goes anywhere but that
    /// computer, over the link its rows were read over. Once sent, the row
    /// says so, and one read of that computer is owed for the answer, or its
    /// loss. Says whether it was sent.
    pub(crate) fn revoke_paired_permission(&mut self, machine: &str, grant: &Grant) -> bool {
        let Some(route) = revocable(&self.data, machine, grant) else {
            alfonso_core::log_line!("permissions: a paired row's revoke can't go now");
            return false;
        };
        let Some(live) = self.live.as_ref() else {
            return false;
        };
        let Some(schedule) = self.data.permission_reads.paired.machines.get_mut(machine) else {
            return false;
        };
        // The route checks the row again against the list as it stood at
        // the press, before it hands the revoke to the link.
        let mut pressed = Permissions::default();
        pressed.inventory = schedule.held.inventory.clone();
        let cancel = Arc::new(CancelWrite::default());
        let link = route.link();
        schedule.held.revoked(grant, Revoke::Sending, None);
        schedule.changed = true;
        schedule.sending.push(Sending {
            grant: grant.clone(),
            link: link.clone(),
            cancel: cancel.clone(),
        });
        let (out, machine, grant) = (live.out.clone(), machine.to_owned(), grant.clone());
        live.runtime.spawn(async move {
            let reply = match route.permissions(&machine) {
                Ok(there) => there.revoke(&pressed, &grant, &cancel).await,
                Err(error) => Err(error),
            };
            let outcome = permissions::revoke_outcome(reply);
            out.change(move |data| revoked(data, &machine, &link, &grant, outcome));
        });
        true
    }

    /// Removes `grant`, a permission of `machine`'s list that counts on
    /// several computers, for `scope` from the computers `frozen`, once the
    /// review's press passed the window's input gate. Says whether it was
    /// sent.
    pub(crate) fn revoke_paired_shared(
        &mut self,
        machine: &str,
        grant: &Grant,
        scope: RemovalScope,
        frozen: BTreeSet<String>,
    ) -> bool {
        let (Some(route), Some(identity)) = (way_now(&self.data, machine), grant.identity()) else {
            return false;
        };
        let Some(live) = self.live.as_ref() else {
            return false;
        };
        let Some(schedule) = self.data.permission_reads.paired.machines.get_mut(machine) else {
            return false;
        };
        if schedule.shared.iter().any(|sent| sent.identity == identity) {
            return false;
        }
        let cancel = Arc::new(CancelWrite::default());
        let link = route.link();
        schedule.removals.press(grant, scope, frozen);
        schedule.changed = true;
        schedule.shared.push(SharedSending {
            identity: identity.clone(),
            link: link.clone(),
            cancel: cancel.clone(),
        });
        let (out, machine) = (live.out.clone(), machine.to_owned());
        live.runtime.spawn(async move {
            let params = permissions::scoped_revoke_params(&identity, scope);
            let reply = match route.permissions(&machine) {
                Ok(there) => there.revoke_shared(&identity, scope, &cancel).await,
                Err(error) => Err(error),
            };
            let outcome = permissions::scoped_revoke_outcome(reply, &params);
            out.change(move |data| shared_revoked(data, &machine, &link, &identity, outcome));
        });
        true
    }

    /// The review of `identity` on `machine` opens: the sentence its row
    /// shows about the last send ends.
    pub(crate) fn reviewing_paired(&mut self, machine: &str, identity: &Identity) {
        if let Some(schedule) = self.data.permission_reads.paired.machines.get_mut(machine) {
            schedule.changed |= schedule.removals.message(identity).is_some();
            schedule.removals.reviewing(identity);
        }
    }
}

/// Keeps what the revoke of `machine`'s row `grant`, sent over `link`, came
/// to on the row until a read no longer lists it, and owes that computer a
/// read of its whole list. An answer over the link of an earlier pairing
/// finds no such revoke.
fn revoked(data: &mut Data, machine: &str, link: &(String, u64), grant: &Grant, outcome: Revoke) {
    let Some(schedule) = data.permission_reads.paired.machines.get_mut(machine) else {
        return;
    };
    let Some(at) = schedule
        .sending
        .iter()
        .position(|sending| sending.grant == *grant && sending.link == *link)
    else {
        alfonso_core::log_line!("permissions: dropped a revoke's answer from an earlier pairing");
        return;
    };
    schedule.sending.remove(at);
    let name = match &schedule.held.source {
        ListSource::Paired(name) => Some(name.clone()),
        ListSource::ThisComputer => None,
    };
    schedule.owe(outcome == Revoke::Unknown);
    schedule.held.revoked(grant, outcome, name);
    schedule.changed = true;
}

/// Takes in what the removal of `identity`, sent to `machine` over `link`,
/// came to, as [`revoked`] does.
fn shared_revoked(
    data: &mut Data,
    machine: &str,
    link: &(String, u64),
    identity: &Identity,
    outcome: Scoped,
) {
    let Some(schedule) = data.permission_reads.paired.machines.get_mut(machine) else {
        return;
    };
    let Some(at) = schedule
        .shared
        .iter()
        .position(|sending| sending.identity == *identity && sending.link == *link)
    else {
        alfonso_core::log_line!("permissions: dropped a removal's answer from an earlier pairing");
        return;
    };
    schedule.shared.remove(at);
    if let Scoped::Accepted(Some(message)) = &outcome
        && let Some(row) = schedule.removals.sent(identity).cloned()
    {
        schedule.held.shared_removal_said(&row, message.clone());
    }
    let sequence = schedule.held.read_sequence();
    schedule.removals.answer(identity, outcome, sequence);
    schedule.owe(false);
    schedule.changed = true;
}

#[cfg(test)]
tests_in! { source: mod tests; }
