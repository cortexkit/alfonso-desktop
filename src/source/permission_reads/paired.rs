//! A paired computer's permissions, read and revoked only over that
//! computer's own link, through the email permissions route its catalog
//! offers ([`DetailsCatalog::paired_email`]).
//!
//! Each paired computer has a schedule of its own, by machine id, beside
//! this computer's: at most one read on its way, a read it owes after a
//! revoke or a save, and the windows that want its list. It is read only
//! while it owes a read, a revoke of one of its rows is under way or waits
//! to be applied, or a window declared it wants the list
//! ([`Data::want_paired_permissions`]); never because this computer's own
//! list was read, which says nothing of another computer.
//!
//! A read belongs to the link it went out on: the pairing's fingerprint and
//! the binding number the app gave that link. A reply that comes back after
//! the pairing went or was replaced proves nothing, and counts as a failed
//! read. Rows read over an earlier link, or kept after a failed read, can be
//! looked at but not revoked, until a read over the computer's current link
//! answers. A row's revoke goes once, through the window's input gate, over
//! the offers the row was read with, and only while that row is the only
//! one of its module and id in the computer's whole list.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use alfonso_core::gate::Operation;
use alfonso_core::panes::projects::placement::{Candidate, Computers};
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::{CancelWrite, DetailsCatalog, PairedEmail};
use alfonso_core::wire::permissions::{
    self, EmailAccount, EmailRecipients, Grant, ListReply, Permissions, Revoke, ScopeKind,
};
use rune::Tx;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::pairs::{self, Debt, PermissionsAt};
use crate::shown::Shown;
use crate::source::{Data, Live};
use crate::state::{App, WindowId};

/// The control a paired row's revoke is pressed on, as the input gate
/// names it.
const REVOKE_CONTROL: &str = "paired-permission-revoke";

/// Who wants a paired computer's list read: one opening in one window, such
/// as a dialog. Each withdraws only its own, so one window letting go
/// leaves every other's standing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Interest {
    pub(crate) window: WindowId,
    pub(crate) opening: u64,
}

/// A paired computer's list as the app holds it, and whether its rows may
/// be revoked now: they were read over the computer's current link, and no
/// read has failed since.
pub(crate) struct PairedRows<'a> {
    pub(crate) held: &'a Permissions,
    pub(crate) current: bool,
}

/// Which email operations a paired computer shares now, each checked on
/// its own: saving a rule needs every one of save's, while reading and
/// revoking existing rows need only theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EmailOffers {
    pub(crate) save: bool,
    pub(crate) list: bool,
    pub(crate) revoke: bool,
}

/// Every paired computer's schedule, by machine id.
#[derive(Default)]
pub(crate) struct Schedules(BTreeMap<String, Schedule>);

/// One paired computer's list and the reads and revokes it is part of.
#[derive(Default)]
struct Schedule {
    held: Permissions,
    /// The link and offers of the last read that answered with a list,
    /// which a revoke of its rows goes over.
    read_over: Option<Route>,
    /// The link the last read began on: a read over a new link goes at
    /// once, but only the first.
    began_over: Option<(String, u64)>,
    /// The read on its way, and the link it went out on.
    out: Option<(Ticket, Route)>,
    /// A read is owed after a revoke's or a save's end.
    owed: bool,
    /// The next read goes as soon as one may, without waiting for the
    /// usual time: a reply came back after the pairing changed, or a window
    /// newly wants the list.
    soon: bool,
    debt: Option<Debt>,
    interest: HashSet<Interest>,
    sending: Vec<Sending>,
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
struct Ticket {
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

    pub(crate) fn email<'a>(&'a self, machine: &'a str) -> Result<PairedEmail<'a>, CallError> {
        self.catalog.paired_email(
            &self.binding,
            Candidate {
                machine,
                fingerprint: &self.fingerprint,
            },
        )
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
    route.email(machine).ok()?;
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
    fn current_over(&self, route: &Route) -> bool {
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
        !self.interest.is_empty() || !self.sending.is_empty() || !self.held.saved.is_empty()
    }

    /// Whether anything needs the computer's link and offers.
    fn wanted(&self) -> bool {
        self.timed() || self.owed || self.debt.is_some() || self.out.is_some()
    }

    /// Starts the read due now over `route`, if any, and returns its
    /// ticket and the version it sends. Like this computer's schedule, a
    /// read owed after a save asks for the whole list and waits after one
    /// that didn't pay. A read over a link the rows weren't read over asks
    /// for the whole list too.
    fn begin(&mut self, route: &Route, now: Instant) -> Option<(Ticket, Option<String>)> {
        if self.out.is_some() || self.debt.is_some_and(|debt| debt.held_back(now)) {
            return None;
        }
        let link = route.link();
        let fresh = self.began_over.as_ref() != Some(&link);
        let owed = self.owed || self.debt.is_some();
        if !owed && !(self.timed() && (self.soon || fresh || self.held.due())) {
            return None;
        }
        self.owed = false;
        self.soon = false;
        let elsewhere = !self
            .read_over
            .as_ref()
            .is_some_and(|over| over.link() == link);
        if self.debt.is_some() || elsewhere {
            self.held.read_whole_next();
        }
        let since = self.held.begin_read();
        let ticket = Ticket {
            sequence: self.held.read_sequence(),
            link: link.clone(),
        };
        self.began_over = Some(link);
        self.out = Some((ticket.clone(), route.clone()));
        Some((ticket, since))
    }
}

impl Schedules {
    /// Whether some window wants a paired computer's list.
    pub(super) fn interested(&self) -> bool {
        self.0
            .values()
            .any(|schedule| !schedule.interest.is_empty())
    }

    /// Whether any paired computer's list is wanted for any reason.
    pub(super) fn wanted(&self) -> bool {
        self.0.values().any(Schedule::wanted)
    }

    pub(super) fn debts(&self) -> impl Iterator<Item = &Debt> {
        self.0
            .values()
            .filter_map(|schedule| schedule.debt.as_ref())
    }

    /// `machine` owes a whole read after a save's end, over whatever link
    /// reaches it next, with no window open or none wanting its list.
    pub(super) fn owe(&mut self, machine: &str) {
        let schedule = self.0.entry(machine.to_owned()).or_default();
        schedule.held.read_whole_next();
        schedule.owed = true;
        schedule.debt = Some(Debt::from(schedule.held.read_sequence()));
    }
}

impl Data {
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
            .0
            .entry(machine.to_owned())
            .or_default();
        // A window that newly wants the list is shown what the computer
        // says now, not what an earlier read brought.
        schedule.soon |= schedule.interest.insert(interest);
        true
    }

    /// Withdraws `interest`'s want of `machine`'s list, leaving every other
    /// window's.
    pub(crate) fn withdraw_paired_permissions(&mut self, machine: &str, interest: Interest) {
        if let Some(schedule) = self.permission_reads.paired.0.get_mut(machine) {
            schedule.interest.remove(&interest);
        }
    }

    /// The window `window` is closing: every want of a paired computer's
    /// list declared in it goes with it, and no other window's.
    pub(crate) fn withdraw_paired_permissions_in(&mut self, window: WindowId) {
        for schedule in self.permission_reads.paired.0.values_mut() {
            schedule
                .interest
                .retain(|interest| interest.window != window);
        }
    }

    /// The paired computer `machine`'s list as held, if it was ever read.
    pub(crate) fn paired_permissions(&self, machine: &str) -> Option<PairedRows<'_>> {
        let schedule = self.permission_reads.paired.0.get(machine)?;
        let current = route_now(self, machine).is_some_and(|route| schedule.current_over(&route));
        Some(PairedRows {
            held: &schedule.held,
            current,
        })
    }

    /// Which email operations `machine` shares now, over its current link.
    pub(crate) fn paired_email_offers(&self, machine: &str) -> Option<EmailOffers> {
        let route = route_now(self, machine)?;
        let email = route.email(machine).ok()?;
        Some(EmailOffers {
            save: email.check_save().is_ok(),
            list: email.check_list().is_ok(),
            revoke: email.check_revoke().is_ok(),
        })
    }
}

/// The pairings whose offers the paired schedules need observed: those of
/// every paired computer whose list is wanted, and, while an email rule
/// form is open, every paired computer it could list, as its Computer menu
/// can offer only one that shares what saving takes.
pub(crate) fn offers_needed(data: &Data) -> impl Iterator<Item = String> + '_ {
    let wanted = data
        .permission_reads
        .paired
        .0
        .iter()
        .filter(|(_, schedule)| schedule.wanted())
        .filter_map(|(machine, _)| candidate(data, machine));
    wanted.chain(super::email_offer::offers_needed(data))
}

/// Stops each revoke not yet handed to its link whose row no longer stands
/// as it was pressed: the computer's link changed, a read failed, or the
/// row is gone, changed or no longer the only one with its module and id.
fn sweep(data: &mut Data) {
    let machines: Vec<String> = data
        .permission_reads
        .paired
        .0
        .iter()
        .filter(|(_, schedule)| !schedule.sending.is_empty())
        .map(|(machine, _)| machine.clone())
        .collect();
    for machine in machines {
        let link = route_now(data, &machine).map(|route| route.link());
        let Some(schedule) = data.permission_reads.paired.0.get(&machine) else {
            continue;
        };
        for sending in &schedule.sending {
            let stands = link.as_ref() == Some(&sending.link)
                && schedule.held.failed.is_none()
                && schedule.held.inventory.as_ref().is_some_and(|inventory| {
                    inventory.grants.contains(&sending.grant)
                        && inventory.has_unique_grant_id(&sending.grant.module, &sending.grant.id)
                });
            if !stands {
                sending.cancel.cancel();
            }
        }
    }
}

/// Starts each paired computer's read due now, after stopping the revokes
/// whose rows no longer stand. Says whether a read started for a computer
/// some window wants, which reads again after the usual time.
pub(super) fn poll(live: &Live, data: &mut Data, now: Instant) -> bool {
    sweep(data);
    let machines: Vec<String> = data.permission_reads.paired.0.keys().cloned().collect();
    let mut timed = false;
    for machine in machines {
        let Some(route) = route_now(data, &machine) else {
            continue;
        };
        if route
            .email(&machine)
            .and_then(|email| email.check_list())
            .is_err()
        {
            continue;
        }
        let Some(schedule) = data.permission_reads.paired.0.get_mut(&machine) else {
            continue;
        };
        let Some((ticket, since)) = schedule.begin(&route, now) else {
            continue;
        };
        timed |= schedule.timed();
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let reply = match route.email(&machine) {
                Ok(email) => email.list(since).await,
                Err(error) => Err(error),
            };
            let reply = permissions::list_outcome_with_coverage(reply);
            out.change(move |data| {
                let now = data.permission_reads.now();
                landed(data, &machine, &ticket, reply, now);
            });
        });
    }
    timed
}

/// Takes in the reply to `machine`'s read `ticket` at `now`. A reply to
/// any other read is dropped. One that came back after the computer's link
/// changed counts as a failed read: only a fresh read over the link that
/// reaches it now can show its rows again.
fn landed(
    data: &mut Data,
    machine: &str,
    ticket: &Ticket,
    reply: Result<ListReply, String>,
    now: Instant,
) {
    let link = route_now(data, machine).map(|route| route.link());
    let reads = &mut data.permission_reads;
    let Some(schedule) = reads.paired.0.get_mut(machine) else {
        return;
    };
    let Some((_, over)) = schedule.out.take_if(|(out, _)| out == ticket) else {
        alfonso_core::log_line!(
            "permissions: dropped a paired computer's reply to an earlier read"
        );
        return;
    };
    let same = link.as_ref() == Some(&ticket.link);
    let reply = if same {
        reply
    } else {
        alfonso_core::log_line!("permissions: a paired computer's list answered over a gone link");
        schedule.soon = true;
        Err("The other computer's link changed before its list answered.".into())
    };
    let covered = pairs::covers(&reply);
    schedule
        .held
        .apply_read(reply.map(|reply| (reply.read, reply.diagnostics)));
    if same && schedule.held.failed.is_none() {
        schedule.read_over = Some(over);
    }
    if let Some(debt) = &mut schedule.debt
        && debt.landed(ticket.sequence, covered, now)
    {
        schedule.debt = None;
        reads
            .pairs
            .discharge(&PermissionsAt::Paired(machine.to_owned()));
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

/// The way to revoke `grant` of `machine`'s list now, if the row may be
/// revoked: the list was read over the computer's current link with no
/// failed read since, the computer still shares the list and the revoke on
/// the offers it was read with, and the row is a revocable ordinary Plexus
/// email grant, the only row with its module and id in the whole list.
fn revocable(data: &Data, machine: &str, grant: &Grant) -> Option<Route> {
    let route = route_now(data, machine)?;
    let schedule = data.permission_reads.paired.0.get(machine)?;
    if !schedule.current_over(&route) {
        return None;
    }
    let over = schedule.read_over.as_ref()?;
    let email = over.email(machine).ok()?;
    (email.check_revoke().is_ok() && email.can_revoke_row(&schedule.held, grant))
        .then(|| over.clone())
}

/// A review belongs to the link and the opening that supplied the row.
pub(crate) fn revoke_review_link(
    data: &Data,
    machine: &str,
    grant: &Grant,
    interest: Interest,
) -> Option<(String, u64)> {
    let schedule = data.permission_reads.paired.0.get(machine)?;
    schedule.interest.contains(&interest).then_some(())?;
    Some(revocable(data, machine, grant)?.link())
}

impl App {
    /// Revokes `grant`, a row of the paired computer `machine`'s list, for
    /// the press `tx` is handling, through the window's input gate: the
    /// press must pass it for exactly this computer, module, id and row,
    /// and is used up there. Nothing goes while the row can't be revoked
    /// ([`revocable`]), and nothing goes anywhere but that computer, over
    /// the link its rows were read over. Once sent, the row says so, and
    /// one read of that computer is owed for the answer, or its loss. Says
    /// whether it was sent.
    pub(crate) fn revoke_paired_email(
        &mut self,
        machine: &str,
        grant: &Grant,
        tx: &mut Tx,
    ) -> bool {
        if tx.key_repeat() || self.live.is_none() {
            return false;
        }
        let Some(route) = revocable(&self.data, machine, grant) else {
            alfonso_core::log_line!("permissions: a paired row's revoke can't go now");
            return false;
        };
        if !self.allows(REVOKE_CONTROL, &revoke_operation(machine, grant), tx) {
            return false;
        }
        let Some(live) = self.live.as_ref() else {
            return false;
        };
        let Some(schedule) = self.data.permission_reads.paired.0.get_mut(machine) else {
            return false;
        };
        // The route checks the row again against the list as it stood at
        // the press, before it hands the revoke to the link.
        let mut pressed = Permissions::default();
        pressed.inventory = schedule.held.inventory.clone();
        let cancel = Arc::new(CancelWrite::default());
        schedule.held.revoked(grant, Revoke::Sending, None);
        schedule.sending.push(Sending {
            grant: grant.clone(),
            link: route.link(),
            cancel: cancel.clone(),
        });
        let (out, machine, grant) = (live.out.clone(), machine.to_owned(), grant.clone());
        live.runtime.spawn(async move {
            let reply = match route.email(&machine) {
                Ok(email) => email.revoke(&pressed, &grant, &cancel).await,
                Err(error) => Err(error),
            };
            let outcome = permissions::revoke_outcome(reply);
            out.change(move |data| revoked(data, &machine, &grant, outcome));
        });
        true
    }
}

/// Keeps what the revoke of `machine`'s row `grant` came to on the row
/// until a read no longer lists it, and owes that computer a read: of the
/// whole list for a revoke saved to apply later, as its final list can
/// carry the version the press saw.
fn revoked(data: &mut Data, machine: &str, grant: &Grant, outcome: Revoke) {
    let Some(schedule) = data.permission_reads.paired.0.get_mut(machine) else {
        return;
    };
    let Some(at) = schedule
        .sending
        .iter()
        .position(|sending| sending.grant == *grant)
    else {
        return;
    };
    schedule.sending.remove(at);
    if matches!(outcome, Revoke::Pending(_)) {
        schedule.held.read_whole_next();
    }
    schedule.held.revoked(grant, outcome, None);
    schedule.owed = true;
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
