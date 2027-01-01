//! Read the standing permissions while their pane is in sight, and once
//! after each revoke, one read at a time for the whole app.
//!
//! Every window shares one schedule, so at most one `permissions.list_all`
//! is on its way. A read owed after a revoke's reply, or after a revoke lost
//! with its connection, runs whether or not a pane shows the list, but only
//! once the read on its way has come back: it waits behind that read and is
//! never folded into it, as a read begun before the reply can't show what
//! the reply did. Each read carries a ticket with its number and the
//! connection it went out on; a reply to any other read, or one that comes
//! back over a connection lost since, is dropped.
//!
//! Every read asks for the email scope of each grant and for the last rows
//! of a module that can't be reached, and whether a module left out any it
//! couldn't read (`clientFeatures` in
//! `alfonso_core::wire::permissions::list_params_to_sign`), from the
//! first: a version is only ever sent back to the reader that gave it, so no
//! read mixes in a version taken without them.
//!
//! The record of removals of permissions shared across computers is kept
//! here too, beside the list, for every window: closing a window drops none
//! of it.
//!
//! A paired computer's permissions have a schedule of their own, read over
//! that computer's link ([`paired`]), and what the page draws of it is kept
//! apart ([`elsewhere`]).

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use alfonso_core::panes::permissions::{Machines, Removals, SharedRow, shared_row};
use alfonso_core::wire::permissions::{
    self, Grant, Identity, InventoryRead, Permissions, REREAD, RemovalScope, Revoke, Scoped,
};
use alfonso_core::wire::{Op, call, call_options, request};
use serde_json::Value;
use subc_client_rs::{CallError, CallOptions, ConnectionState, SubcConsumer};

use super::{Data, Live};
use crate::shown::Shown;
use crate::state::{App, Which};
use crate::views::Component;

pub(crate) mod elsewhere;
#[cfg(test)]
tests_in! { source: mod email_tests; }
pub(crate) mod paired;

#[derive(Default)]
pub(super) struct Driver {
    shown: AtomicBool,
    /// One wake for the next visible local or paired permissions read.
    wake: Mutex<Option<(Instant, tokio::task::AbortHandle)>>,
}

use super::first_reads::Place as First;

/// The active live view, not another tab or the disconnected design sample,
/// has a pane that can show the inventory at any size.
pub(crate) fn visible(s: &App, which: impl Which) -> bool {
    let window = s.windows.id_of(which);
    !s.sample()
        && (crate::dialog::details::permissions_in_sight(s, window).is_some_and(|agent| {
            matches!(
                s.data.shown_source(agent),
                alfonso_core::panes::details_dialog::shown_source::ShownSource::Local
            )
        }) || s
            .panes_in_sight(window)
            .iter()
            .any(|(_, kind)| *kind == Component::Permissions))
}

/// Whether any open window can show the inventory ([`visible`]).
pub(crate) fn in_sight(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| visible(s, window))
}

/// A mail rule names a machine id, not a pairing fingerprint. Projects
/// supplies this machine's id and the devices watch supplies the names.
/// A paired computer's list is read only once the directory has named this
/// computer, which is how the app tells a paired computer from this one.
pub(crate) fn wants_computer_names(s: &App) -> bool {
    (Shown::peek(&s.data.permissions).needs_computer_names() && in_sight(s))
        || s.data.permission_reads.paired.wanted()
}

/// Which list read a reply answers: the read's number, as
/// [`Permissions::read_sequence`] gave it when the read began, and the
/// connection it went out on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ticket {
    sequence: u64,
    link: u64,
}

/// One list read as it goes out: the inventory version it asks about, or
/// none for the whole inventory, and the call's options. Tests record it
/// exactly as a live read sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListCall {
    pub(crate) since: Option<String>,
    pub(crate) options: CallOptions,
}

impl ListCall {
    /// The parameters the read sends. Every read declares the same features,
    /// so a version it is given back came from a read that asked the same.
    pub(crate) fn params(&self) -> Value {
        permissions::list_params_to_sign(self.since.clone())
    }

    async fn send(self, consumer: &SubcConsumer) -> Result<(InventoryRead, Vec<String>), String> {
        let (target, identity, body) = request(Op::PermissionsList, &self.params());
        permissions::list_outcome(call(consumer, target, identity, body, self.options).await)
    }
}

/// The app's one schedule of list reads and outstanding removals.
#[derive(Default)]
pub(crate) struct Reads {
    /// The read on its way, and whether it was the read owed after a
    /// revoke.
    out: Option<(Ticket, bool)>,
    /// A read is owed after a revoke's reply or its loss. It starts once no
    /// read is on its way, whether or not a pane shows the list.
    owed: bool,
    /// Counts the connections: each drop or return starts another, so a
    /// reply can be told to come from a connection that is gone.
    link: u64,
    /// The connection dropped and hasn't come back: nothing starts.
    down: bool,
    /// A read went down with its connection: while a pane shows the list,
    /// it goes again as soon as a connection works, without waiting for
    /// [`REREAD`].
    lost: bool,
    /// The single-target revokes sent and not yet answered, each with the
    /// connection it went out on.
    sending: Vec<(Grant, u64)>,
    dismissing: Option<permissions::Restored>,
    // A cached notice can remain visible during reconnect, but a press
    // must wait for this connection to confirm it still stands.
    notice_current: bool,
    /// Only sends on the current connection. A disconnect ends every one
    /// as unknown before a new connection can submit a fresh review.
    shared: BTreeSet<Identity>,
    /// Each paired computer's own schedule, by machine id.
    paired: paired::Schedules,
    retry: RetryPresentation,
}

/// A pressed retry can be queued behind a read that was already on its way.
/// Only the read started for the queued retry dims the list.
#[derive(Default)]
struct RetryPresentation {
    queued: bool,
    active: Shown<bool>,
}

impl RetryPresentation {
    fn begin(&mut self) {
        if std::mem::take(&mut self.queued) {
            *self.active = true;
        }
    }

    fn finish(&mut self) {
        if *Shown::peek(&self.active) {
            *self.active = false;
        }
    }
}

impl Reads {
    /// Two frames can both see an open link with a reconnect between them.
    /// A review belongs only to the connection on which it opened.
    pub(crate) fn link(&self) -> u64 {
        self.link
    }

    /// Whether the connection is down: a revoke pressed now isn't sent.
    pub(crate) fn down(&self) -> bool {
        self.down
    }
}

/// What the pane draws from the record of removals over the list `held`:
/// each shared row's card and the notices for removals whose rows left the
/// list. A read that changes none of it builds no pane again.
fn drawn(
    held: &Permissions,
    removals: &Removals,
    revoke_all: bool,
) -> (Vec<Option<SharedRow>>, Vec<(Identity, Grant)>) {
    let Some(inventory) = &held.inventory else {
        return Default::default();
    };
    // The pane draws the names itself, so what they are changes nothing here.
    let machines = Machines::of(inventory, &Default::default());
    let cards = inventory
        .shown()
        .map(|grant| shared_row(held, removals, &machines, grant, revoke_all))
        .collect();
    let notices = removals
        .notices(inventory)
        .into_iter()
        .map(|(identity, row)| (identity.clone(), row.clone()))
        .collect();
    (cards, notices)
}

impl Data {
    /// Starts the list read due now, if any: the one owed after a revoke
    /// or, while a pane shows the list (`shown`), the one core says is due.
    /// None while a read is on its way or the connection is down. Returns
    /// the read's ticket, which its reply comes back with, and what it
    /// sends.
    pub(crate) fn begin_permission_read(&mut self, shown: bool) -> Option<(Ticket, ListCall)> {
        self.begin_permission_read_at(shown, Instant::now())
    }

    pub(crate) fn begin_permission_read_at(
        &mut self,
        shown: bool,
        now: Instant,
    ) -> Option<(Ticket, ListCall)> {
        let reads = &mut self.permission_reads;
        if reads.out.is_some() || reads.down {
            return None;
        }
        let owed = reads.owed;
        let first = self.first_reads.needs_call(First::Permissions);
        if !(owed
            || first
            || shown
                && (reads.lost
                    || self
                        .permissions
                        .next_read(now, REREAD)
                        .is_some_and(|at| at <= now)))
        {
            return None;
        }
        reads.owed = false;
        reads.lost = false;
        // Starting a read changes only its number, its time and the version
        // it sends: nothing a pane draws.
        let held = Shown::quiet(&mut self.permissions);
        let since = held.begin_read_at(now);
        let ticket = Ticket {
            sequence: held.read_sequence(),
            link: reads.link,
        };
        reads.out = Some((ticket, owed));
        reads.retry.begin();
        self.first_reads.asked(First::Permissions);
        Some((
            ticket,
            ListCall {
                since,
                options: call_options(),
            },
        ))
    }

    /// Takes in the reply to the read `ticket` names. A reply to any other
    /// read is dropped: one begun earlier, or one sent over a connection
    /// that dropped since, whose read already counted as failed then.
    pub(crate) fn permission_read_landed(
        &mut self,
        ticket: Ticket,
        read: Result<(InventoryRead, Vec<String>), String>,
    ) {
        self.permission_read_landed_at(ticket, read, Instant::now());
    }

    pub(crate) fn permission_read_landed_at(
        &mut self,
        ticket: Ticket,
        read: Result<(InventoryRead, Vec<String>), String>,
        now: Instant,
    ) {
        if self.permission_reads.out.map(|(out, _)| out) != Some(ticket) {
            alfonso_core::log_line!("permissions: dropped the reply to an earlier list read");
            return;
        }
        self.permission_reads.out = None;
        self.permission_reads.retry.finish();
        self.first_reads.answered(First::Permissions, read.is_ok());
        self.apply_permission_read(ticket.sequence, read, now);
    }

    /// Applies the reply to the read numbered `sequence`. Only a whole list
    /// reaches the record of removals: a failed read, or one that said
    /// nothing changed, says nothing of them.
    fn apply_permission_read(
        &mut self,
        sequence: u64,
        read: Result<(InventoryRead, Vec<String>), String>,
        now: Instant,
    ) {
        let whole = matches!(read, Ok((InventoryRead::Full(_), _)));
        let incomplete = Shown::peek(&self.permissions).catalog_since().is_some();
        let fresh = read.is_ok() && !self.permission_reads.owed;
        let changed = self.permission_reads.notice_current != fresh;
        self.permission_reads.notice_current = fresh;
        Shown::apply(&mut self.permissions, |held| {
            held.apply_read_on(read, now)
                || (changed
                    && held
                        .inventory
                        .as_ref()
                        .is_some_and(|list| list.restored.is_some()))
        });
        let held: &Permissions = &self.permissions;
        let Some(inventory) = held
            .inventory
            .as_ref()
            .filter(|inventory| whole || (incomplete && !inventory.catalog_incomplete))
        else {
            return;
        };
        let revoke_all = self.module_names.permissions_revoke_all();
        Shown::apply(&mut self.permission_removals, |removals| {
            let before = drawn(held, removals, revoke_all);
            removals.read(inventory, sequence);
            drawn(held, removals, revoke_all) != before
        });
    }

    /// Applies a reply no scheduled read asked for, as a test hands one in.
    #[cfg(test)]
    pub(crate) fn apply_permission_inventory(
        &mut self,
        read: Result<(InventoryRead, Vec<String>), String>,
    ) {
        let sequence = self.permissions.read_sequence();
        self.apply_permission_read(sequence, read, Instant::now());
    }

    /// Owes one read after a revoke's reply or its loss, which starts once
    /// no read is on its way, even with no pane in sight. With `whole` it,
    /// and each read after it, asks for the whole inventory until a whole
    /// one lands from a read begun after now.
    pub(crate) fn force_permission_read(&mut self, whole: bool) {
        if whole {
            // Changes only what the next read sends.
            Shown::quiet(&mut self.permissions).read_whole_next();
        }
        self.permission_reads.owed = true;
    }

    pub(crate) fn retry_permissions_here(&mut self) {
        self.force_permission_read(false);
        self.permission_reads.retry.queued = true;
    }

    pub(crate) fn permissions_retry_waiting(&self, machine: Option<&str>) -> bool {
        match machine {
            Some(machine) => self.permission_reads.paired.retry_waiting(machine),
            None => *self.permission_reads.retry.active,
        }
    }

    /// Records the single-target revoke of `grant` as sent over the current
    /// connection, and returns that connection, which its reply must come
    /// back over to count.
    pub(crate) fn sending_permission_revoke(&mut self, grant: &Grant) -> u64 {
        self.permissions.revoked(grant, Revoke::Sending, None);
        let link = self.permission_reads.link;
        self.permission_reads.sending.push((grant.clone(), link));
        link
    }

    /// Keeps the revoke's outcome on the row until a fresh inventory lands,
    /// and a revoke saved to apply later for the page's notice, then owes a
    /// read. The notice names this computer only while another computer is
    /// paired with it: with one computer there is no other to tell it from.
    /// An answer over the connection `link` after that connection dropped
    /// is dropped: the revoke already ended as unknown then.
    pub(crate) fn permission_revoked(&mut self, link: u64, grant: &Grant, outcome: Revoke) {
        let sending = &mut self.permission_reads.sending;
        let Some(at) = sending
            .iter()
            .position(|(sent, on)| sent == grant && *on == link)
        else {
            alfonso_core::log_line!("permissions: dropped a revoke reply from a lost connection");
            return;
        };
        sending.remove(at);
        let computer = if self.links.paired_computers().is_empty() {
            None
        } else {
            (*self.this_computer).clone()
        };
        // A saved removal can finish without ever appearing on a row. Its
        // final list can have the same version as the one before the press.
        let whole = matches!(outcome, Revoke::Pending(_));
        self.permissions.revoked(grant, outcome, computer);
        self.force_permission_read(whole);
    }

    /// The caller has already reserved the reviewed computers in `Removals`.
    pub(crate) fn sending_shared_revoke(&mut self, identity: &Identity) -> u64 {
        self.permission_reads.shared.insert(identity.clone());
        self.permission_reads.link
    }

    /// Takes in what the removal of the shared row `identity` came to. What
    /// the service said it waits for goes to the page's notice, as for a
    /// single-target revoke.
    pub(crate) fn shared_revoked(&mut self, link: u64, identity: &Identity, outcome: Scoped) {
        let reads = &mut self.permission_reads;
        if reads.link != link || !reads.shared.remove(identity) {
            return;
        }
        if let Scoped::Accepted(Some(message)) = &outcome
            && let Some(row) = Shown::peek(&self.permission_removals).sent(identity)
        {
            self.permissions.shared_removal_said(row, message.clone());
        }
        self.permission_removals
            .answer(identity, outcome, self.permissions.read_sequence());
        // A receipt describes the request, not the result on each computer.
        self.force_permission_read(true);
    }
}

/// The connection dropped or came back: every call still on its way went
/// out on one that is gone. A read on its way failed with it. A revoke on
/// its way may or may not have been sent, so it ends unknown, and one read
/// of the whole list is owed for it, which starts on the first connection
/// that works. A reply that still comes back over the old connection is
/// dropped.
pub(super) fn connection_changed(data: &mut Data, state: &ConnectionState) {
    let reads = &mut data.permission_reads;
    reads.link += 1;
    reads.down = matches!(state, ConnectionState::Dropped);
    reads.notice_current = false;
    reads.lost |= data
        .permissions
        .inventory
        .as_ref()
        .is_some_and(|list| list.restored.is_some());
    if reads.dismissing.take().is_some() {
        reads.owed = true;
    }
    if let Some((_, owed)) = reads.out.take() {
        reads.retry.finish();
        // A read owed after a revoke is still owed.
        reads.owed |= owed;
        reads.lost = true;
        let lost = permissions::list_outcome(Err(CallError::OutcomeUnknown(
            "the connection dropped".into(),
        )));
        Shown::apply(&mut data.permissions, |held| held.apply_read(lost));
    }
    let lost = std::mem::take(&mut reads.sending);
    let shared = std::mem::take(&mut reads.shared);
    if lost.is_empty() && shared.is_empty() {
        return;
    }
    for identity in shared {
        data.permission_removals.answer(
            &identity,
            Scoped::Unknown,
            data.permissions.read_sequence(),
        );
    }
    for (grant, _) in &lost {
        data.permissions.revoked(grant, Revoke::Unknown, None);
    }
    data.force_permission_read(true);
}

impl Live {
    /// Send only the reviewed removal. An interrupted call leaves the
    /// result unknown and triggers a list read, never another removal.
    pub(crate) fn revoke_shared_permission(
        &self,
        data: &mut Data,
        identity: &Identity,
        scope: RemovalScope,
    ) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        if data.permission_reads.down() || data.permission_reads.shared.contains(identity) {
            return false;
        }
        let link = data.sending_shared_revoke(identity);
        let identity = identity.clone();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let sent = identity.clone();
            let call = tokio::spawn(async move {
                permissions::send_scoped_revoke(&consumer, &sent, scope).await
            });
            let outcome = call.await.unwrap_or(Scoped::Unknown);
            out.change(move |data| data.shared_revoked(link, &identity, outcome));
        });
        true
    }

    /// Starts the list read due, if any ([`Data::begin_permission_read`]),
    /// and each paired computer's ([`paired::poll`]). The timed wakes are
    /// for another read, not an animation or clock tick.
    pub(crate) fn read_permissions(&self, data: &mut Data, shown: bool) {
        let driver = &self.permission_reads;
        if driver.shown.swap(shown, Ordering::Relaxed) && !shown {
            Shown::apply(&mut data.permissions, Permissions::left);
        }
        let now = Instant::now();
        let paired = paired::poll(self, data, now);
        let mut local = None;
        if let Some(consumer) = self.consumer.get() {
            if let Some((ticket, read)) = data.begin_permission_read_at(shown, now) {
                let out = self.out.clone();
                let consumer = consumer.clone();
                self.runtime.spawn(async move {
                    let read = read.send(&consumer).await;
                    out.change(move |data| data.permission_read_landed(ticket, read));
                });
            } else if shown && !data.permission_reads.down {
                local = Shown::peek(&data.permissions).next_read(now, REREAD);
            }
        }
        let next = local.into_iter().chain(paired).min();
        let mut wake = driver.wake.lock().unwrap();
        if wake.as_ref().map(|(at, _)| *at) != next {
            if let Some((_, old)) = wake.take() {
                old.abort();
            }
            *wake = next.map(|at| (at, self.wake_at(at)));
        }
    }

    /// Sends one single-target revoke on the connection and records it
    /// until a read no longer lists the permission. False means there is no
    /// connection to send it on.
    pub(crate) fn revoke_permission(&self, data: &mut Data, grant: &Grant) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let link = data.sending_permission_revoke(grant);
        let grant = grant.clone();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let revoked = grant.clone();
            let call =
                tokio::spawn(async move { permissions::send_revoke(&consumer, &grant).await });
            let outcome = call.await.unwrap_or(Revoke::Unknown);
            out.change(move |data| data.permission_revoked(link, &revoked, outcome));
        });
        true
    }
}

/// A test's stand-in for the connection's list reads: every read the
/// schedule starts, as it would go out, and the ones not yet answered.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct ListCalls {
    /// Every read started, in order, with what it sent.
    pub(crate) sent: Vec<ListCall>,
    /// The tickets of the reads not yet answered, oldest first.
    pending: Vec<Ticket>,
}

#[cfg(test)]
impl ListCalls {
    pub(crate) fn started(&mut self, ticket: Ticket, call: ListCall) {
        self.sent.push(call);
        self.pending.push(ticket);
    }

    /// Takes the ticket of the read started `at` places after the oldest
    /// one not yet answered.
    pub(crate) fn take(&mut self, at: usize) -> Ticket {
        self.pending.remove(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_tests::{settle, window_of};
    use alfonso_core::panes::permissions::{NOT_CONFIRMED, scopes};
    use alfonso_core::wire::Link;
    use alfonso_core::wire::permissions::ScopedRefusal;
    use serde_json::Value;

    type Read = Result<(InventoryRead, Vec<String>), String>;

    /// A pinned list reply: an ordinary one, or one sharing its permission
    /// across computers.
    fn served(shared: bool) -> Value {
        let recorded: Value = serde_json::from_str(if shared {
            include_str!("../../fixtures/permissions-fleet-v1.7/served-list-applied.json")
        } else {
            include_str!("../../fixtures/permissions-v1/list-all-unreachable.json")
        })
        .unwrap();
        recorded["reply"].clone()
    }

    fn whole(reply: &Value) -> Read {
        permissions::inventory(reply)
    }

    fn unchanged(version: &str) -> Read {
        Ok((
            InventoryRead::Unchanged {
                version: version.into(),
                catalog_incomplete: false,
            },
            Vec::new(),
        ))
    }

    fn holding(reply: &Value) -> Data {
        let mut data = Data::new(Link::Connecting);
        data.apply_permission_inventory(whole(reply));
        data
    }

    fn first_grant(data: &Data) -> Grant {
        data.permissions.inventory.as_ref().unwrap().grants[0].clone()
    }

    #[test]
    fn reads_permissions_only_in_sight_and_once_until_due() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| crate::pane_alone(s, Component::Permissions));
        settle(&mut rt, 3);
        let begin = |s: &mut App| {
            let shown = visible(s, crate::state::FIRST);
            s.data.begin_permission_read(shown)
        };
        assert!(
            begin(&mut rt.state).is_none(),
            "the design sample never reads"
        );
        rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            crate::pane_alone(s, Component::DeviceApprovals);
        });
        settle(&mut rt, 3);
        assert!(
            begin(&mut rt.state).is_none(),
            "an off-screen pane never reads"
        );
        rt.update(|s, _| crate::pane_alone(s, Component::Permissions));
        settle(&mut rt, 3);
        let (ticket, call) = begin(&mut rt.state).expect("a pane in sight reads");
        assert_eq!(call.since, None, "ask once with no known version");
        assert!(
            begin(&mut rt.state).is_none(),
            "a read is already in flight"
        );
        rt.state
            .data
            .permission_read_landed(ticket, Err("Read refused.".into()));
        assert!(
            begin(&mut rt.state).is_none(),
            "wait until core says the read is due again"
        );
    }

    /// The read after a revoke's reply never goes out beside the read on
    /// its way, and never stands in for it: it starts once that one has
    /// answered, with no pane in sight, and only once.
    #[test]
    fn a_read_owed_after_a_revoke_waits_for_the_read_on_its_way_and_runs_unseen() {
        let reply = served(false);
        let version = reply["version"].as_str().unwrap().to_owned();
        let mut data = Data::new(Link::Connecting);
        let (first, call) = data
            .begin_permission_read(true)
            .expect("a pane in sight reads");
        assert_eq!(
            call,
            ListCall {
                since: None,
                options: call_options(),
            }
        );
        data.force_permission_read(false);
        assert!(
            data.begin_permission_read(false).is_none(),
            "one read at a time, even one owed"
        );
        assert!(data.begin_permission_read(true).is_none());
        data.permission_read_landed(first, whole(&reply));
        let (owed, call) = data
            .begin_permission_read(false)
            .expect("the owed read starts though no pane shows the list");
        assert_eq!(
            call,
            ListCall {
                since: Some(version.clone()),
                options: call_options(),
            },
            "a single-target revoke's read asks what changed, as it always has"
        );
        assert!(data.begin_permission_read(false).is_none(), "owed once");
        data.permission_read_landed(owed, unchanged(&version));
        assert!(data.permissions.failed.is_none());
        assert!(
            data.begin_permission_read(false).is_none(),
            "no read while nothing shows the list"
        );
    }

    #[test]
    fn a_saved_revoke_needs_a_fresh_list_even_when_the_version_will_be_identical() {
        let reply = served(false);
        let mut data = holding(&reply);
        let grant = first_grant(&data);
        let (early, _) = data.begin_permission_read(true).unwrap();
        let link = data.sending_permission_revoke(&grant);
        data.permission_revoked(link, &grant, Revoke::Pending(None));
        data.permission_read_landed(early, whole(&reply));
        assert_eq!(
            data.permissions.saved.len(),
            1,
            "the early read predates the answer"
        );
        assert_eq!(
            data.permissions.revoke_of(&grant),
            Some(&Revoke::Pending(None))
        );
        let (fresh, call) = data.begin_permission_read(false).unwrap();
        assert_eq!(call.since, None);
        data.permission_read_landed(fresh, whole(&reply));
        assert_eq!(data.permissions.revoke_of(&grant), None);
        assert!(data.permissions.saved.is_empty());
        assert!(alfonso_core::panes::permissions::revocable(
            &data.permissions,
            &grant
        ));
        assert!(data.begin_permission_read(false).is_none());
    }

    /// A read lost with its connection counts as failed and goes again on
    /// the next connection while the list is in sight. Its late reply, or a
    /// second reply to the read that took its place, changes nothing.
    #[test]
    fn a_reply_over_a_lost_connection_or_to_an_answered_read_is_dropped() {
        let reply = served(false);
        let mut data = Data::new(Link::Connecting);
        let (lost, _) = data.begin_permission_read(true).unwrap();
        connection_changed(&mut data, &ConnectionState::Dropped);
        assert!(
            data.permissions.failed.is_some(),
            "the read failed with its link"
        );
        assert!(
            data.begin_permission_read(true).is_none(),
            "nothing starts while the link is down"
        );
        connection_changed(&mut data, &ConnectionState::Restored { epoch: 2 });
        let (again, call) = data
            .begin_permission_read(true)
            .expect("the lost read goes again on the new connection");
        assert_eq!(call.since, None);
        data.permission_read_landed(lost, whole(&reply));
        assert!(
            data.permissions.inventory.is_none(),
            "the old connection's reply is dropped"
        );
        data.permission_read_landed(again, whole(&reply));
        assert!(data.permissions.inventory.is_some());
        assert!(data.permissions.failed.is_none());
        let mut later = reply.clone();
        later["version"] = "a reply read twice".into();
        later["modules"] = Value::Array(Vec::new());
        data.permission_read_landed(again, whole(&later));
        assert_eq!(
            data.permissions.inventory.as_ref().unwrap().version,
            reply["version"].as_str().unwrap(),
            "a read is answered once"
        );
    }

    /// A single-target revoke on its way when the connection drops ends as
    /// unknown at once, its late reply is dropped, and the one read owed for
    /// it asks for the whole list on the first connection that works.
    #[test]
    fn a_revoke_lost_with_its_connection_ends_unknown_and_owes_one_whole_read() {
        let mut data = holding(&served(false));
        let grant = first_grant(&data);
        let link = data.sending_permission_revoke(&grant);
        assert_eq!(data.permissions.revoke_of(&grant), Some(&Revoke::Sending));
        connection_changed(&mut data, &ConnectionState::Dropped);
        assert_eq!(data.permissions.revoke_of(&grant), Some(&Revoke::Unknown));
        assert!(data.permission_reads.down());
        assert!(
            data.begin_permission_read(false).is_none(),
            "the owed read waits for a connection"
        );
        data.permission_revoked(link, &grant, Revoke::Revoked);
        assert_eq!(
            data.permissions.revoke_of(&grant),
            Some(&Revoke::Unknown),
            "the reply over the lost connection is dropped"
        );
        connection_changed(&mut data, &ConnectionState::Restored { epoch: 2 });
        let (_, call) = data
            .begin_permission_read(false)
            .expect("the owed read runs on the new connection, with nothing in sight");
        assert_eq!(call.since, None, "it reads the whole list");
        assert!(data.begin_permission_read(false).is_none(), "once");
    }

    /// A reply that nothing changed, to a read that sent no version, is a
    /// failure: the whole read made to recover from it waits for a pane in
    /// sight, and a service that keeps answering so starts no loop.
    #[test]
    fn a_mismatched_unchanged_waits_for_a_pane_and_starts_no_loop() {
        let reply = served(false);
        let version = reply["version"].as_str().unwrap();
        let mut data = holding(&reply);
        data.force_permission_read(true);
        let (owed, call) = data.begin_permission_read(false).unwrap();
        assert_eq!(call.since, None);
        data.permission_read_landed(owed, unchanged(version));
        assert!(data.permissions.failed.is_some(), "it stands for nothing");
        assert!(
            data.begin_permission_read(false).is_none(),
            "the recovery read waits for a pane in sight"
        );
        let (recovery, call) = data
            .begin_permission_read(true)
            .expect("a pane in sight reads again at once");
        assert_eq!(call.since, None, "for the whole list");
        data.permission_read_landed(recovery, unchanged(version));
        assert!(
            data.begin_permission_read(true).is_none(),
            "a second such reply waits for the usual time"
        );
    }

    /// A send for a shared permission whose reply was lost blocks its review
    /// until a read begun after the loss: the read on its way when the loss
    /// was taken in lifts nothing, exactly one more read follows, for the
    /// whole list, and only its reply lifts the block. The outcome stays
    /// unconfirmed.
    #[test]
    fn a_lost_removal_is_lifted_only_by_the_read_owed_after_it() {
        let reply = served(true);
        let mut data = holding(&reply);
        let grant = first_grant(&data);
        let identity = grant.identity().unwrap();
        let offered = |data: &Data| {
            scopes(&data.permissions, &data.permission_removals, &grant, true).is_some()
        };
        assert!(offered(&data));
        let (held, _) = data.begin_permission_read(true).unwrap();
        // The review's press and its lost reply, as a send records them.
        let frozen = grant.shared.as_ref().unwrap().computers.iter();
        let frozen = frozen.map(|computer| computer.machine_id.clone()).collect();
        data.permission_removals
            .press(&grant, RemovalScope::AllComputers, frozen);
        let sequence = data.permissions.read_sequence();
        data.permission_removals
            .answer(&identity, Scoped::Unknown, sequence);
        data.force_permission_read(true);
        assert!(!offered(&data));
        assert!(data.begin_permission_read(false).is_none(), "it waits");
        data.permission_read_landed(held, whole(&reply));
        assert!(
            !offered(&data),
            "a read begun before the loss lifts nothing"
        );
        let (owed, call) = data
            .begin_permission_read(false)
            .expect("exactly one more read starts");
        assert_eq!(call.since, None);
        assert!(data.begin_permission_read(true).is_none());
        let before = Shown::version(&data.permission_removals);
        data.permission_read_landed(owed, whole(&reply));
        assert!(offered(&data), "the read begun after the loss lifts it");
        assert_eq!(
            data.permission_removals.message(&identity),
            Some(NOT_CONFIRMED)
        );
        let lifted = Shown::version(&data.permission_removals);
        assert_ne!(lifted, before, "what the card draws changed");
        data.force_permission_read(false);
        let (again, _) = data.begin_permission_read(false).unwrap();
        data.permission_read_landed(again, whole(&reply));
        assert_eq!(
            Shown::version(&data.permission_removals),
            lifted,
            "a read that changes nothing drawn writes nothing"
        );
    }

    /// After `row_changed` the read owed asks for the whole list, so a
    /// service that answers "unchanged" to any version it is sent still
    /// lifts the block. When that read fails, the next read asks for the
    /// whole list too, and lifts it.
    #[test]
    fn a_changed_row_is_lifted_by_a_whole_read_after_it_even_after_one_fails() {
        let reply = served(true);
        let mut data = holding(&reply);
        let grant = first_grant(&data);
        let identity = grant.identity().unwrap();
        let offered = |data: &Data| {
            scopes(&data.permissions, &data.permission_removals, &grant, true).is_some()
        };
        let changed = |data: &mut Data| {
            let sequence = data.permissions.read_sequence();
            data.permission_removals.answer(
                &identity,
                Scoped::Refused(ScopedRefusal::RowChanged),
                sequence,
            );
            data.force_permission_read(true);
        };
        changed(&mut data);
        assert!(!offered(&data));
        let (owed, call) = data.begin_permission_read(false).unwrap();
        assert_eq!(call.since, None, "the service can't answer unchanged");
        data.permission_read_landed(owed, whole(&reply));
        assert!(offered(&data));

        changed(&mut data);
        let (failed, _) = data.begin_permission_read(false).unwrap();
        data.permission_read_landed(failed, Err("Approvals didn\u{2019}t answer.".into()));
        assert!(!offered(&data), "a failed read lifts nothing");
        data.force_permission_read(false);
        let (next, call) = data.begin_permission_read(false).unwrap();
        assert_eq!(
            call.since, None,
            "the next read asks for the whole list too"
        );
        data.permission_read_landed(next, whole(&reply));
        assert!(offered(&data));
    }

    #[test]
    fn a_lost_shared_removal_cannot_answer_a_later_press_on_the_same_permission() {
        let reply = served(true);
        let mut data = holding(&reply);
        let grant = first_grant(&data);
        let identity = grant.identity().unwrap();
        let press = |data: &mut Data| {
            let members = grant
                .shared
                .as_ref()
                .unwrap()
                .computers
                .iter()
                .map(|c| c.machine_id.clone())
                .collect();
            data.permission_removals
                .press(&grant, RemovalScope::AllComputers, members);
            data.sending_shared_revoke(&identity)
        };
        let old = press(&mut data);
        connection_changed(&mut data, &ConnectionState::Dropped);
        assert_eq!(
            data.permission_removals.message(&identity),
            Some(NOT_CONFIRMED)
        );
        assert!(data.begin_permission_read(false).is_none());
        connection_changed(&mut data, &ConnectionState::Restored { epoch: 2 });
        let (ticket, call) = data.begin_permission_read(false).unwrap();
        assert_eq!(call.since, None);
        data.permission_read_landed(ticket, whole(&reply));
        assert!(scopes(&data.permissions, &data.permission_removals, &grant, true).is_some());
        let current = press(&mut data);
        assert_ne!(old, current);
        data.shared_revoked(
            old,
            &identity,
            Scoped::Refused(ScopedRefusal::CheckNotCompleted),
        );
        assert!(data.permission_reads.shared.contains(&identity));
        assert!(data.permission_removals.blocks(&identity));
        assert!(data.begin_permission_read(false).is_none());
        data.shared_revoked(current, &identity, Scoped::Accepted(None));
        assert!(!data.permission_reads.shared.contains(&identity));
        let (ticket, call) = data.begin_permission_read(false).unwrap();
        assert_eq!(call.since, None);
        data.permission_read_landed(ticket, whole(&reply));
        assert!(data.begin_permission_read(false).is_none());
    }

    /// A read that differs only in its version writes nothing, so no pane
    /// is built again; one that changes what a computer's line or the card
    /// shows writes the list.
    #[test]
    fn only_a_drawn_change_in_a_read_writes_the_list() {
        let reply = served(true);
        let mut data = holding(&reply);
        let land = |data: &mut Data, read: &Value| {
            data.force_permission_read(false);
            let (ticket, _) = data.begin_permission_read(false).unwrap();
            data.permission_read_landed(ticket, whole(read));
            (
                Shown::version(&data.permissions),
                Shown::version(&data.permission_removals),
            )
        };
        let at_rest = land(&mut data, &reply);
        let mut later = reply.clone();
        later["version"] = "a later version".into();
        assert_eq!(land(&mut data, &later), at_rest, "only the version moved");
        let mut written = at_rest.0;
        let computer = "/modules/0/grants/0/fleet/computers/1";
        let changes = [
            ("status", "/state", Value::from("refused")),
            ("revision", "/revision", Value::from(8)),
            ("name", "/name", Value::from("Juniper Two")),
            (
                "confirmation time",
                "/result_at_ms",
                Value::from(1_700_000_000_099_i64),
            ),
        ]
        .into_iter()
        .map(|(what, field, value)| (what, format!("{computer}{field}"), value))
        .chain([(
            "scope",
            "/modules/0/grants/0/scope_label".to_owned(),
            Value::from("hire any helper"),
        )]);
        for (what, path, value) in changes {
            let mut changed = reply.clone();
            *changed.pointer_mut(&path).unwrap() = value;
            let (list, _) = land(&mut data, &changed);
            assert_ne!(list, written, "a {what} change draws again");
            written = list;
        }
    }
}
