//! The installed list and the picked packages' uses share one invalidation
//! watch while Catalog is visible, a local approval is unresolved, or
//! the local service is supplying Updates.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Instant;

use alfonso_core::panes::catalog::review::{AttemptOrigin, ServiceContinuity};
use alfonso_core::panes::catalog::update::auto_updates::{Issue, NoticeSerial, RouteFacts};
use alfonso_core::panes::catalog::update_schedule::{Action, ReadDisposition, Ticket, Transport};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::automatic::Setting;
use alfonso_core::wire::projects::catalog_uses::{self as uses, UsedBy};
use alfonso_core::wire::projects::kinds::{self, Answer, Installed};
use alfonso_core::wire::projects::review::{self as review, InstalledList};
use alfonso_core::wire::projects::{Request, installed_watch, update_check as wire_check};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::oneshot;

use super::update_check::Inventory;
use super::{App, CheckState, Held, Shown};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Sight {
    #[default]
    Hidden,
    ListOnly,
    Catalog,
}

enum Link {
    Live(Weak<SubcConsumer>, u64),
    /// A picture's stand-in, which answers only the list of what's
    /// installed, from its recording.
    Scene,
    #[cfg(test)]
    Test(Option<u64>),
}

impl PartialEq for Link {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Live(a, epoch), Self::Live(b, other_epoch)) => {
                epoch == other_epoch && Weak::ptr_eq(a, b)
            }
            (Self::Scene, Self::Scene) => true,
            #[cfg(test)]
            (Self::Test(a), Self::Test(b)) => a == b,
            _ => false,
        }
    }
}

impl Link {
    fn current(s: &App) -> Option<Self> {
        let reported = s.data.sign_ins_transport_epoch;
        if reported == Some(0) {
            return None;
        }
        if Shown::peek(&s.data.cloud_catalog).local.scene.is_some() {
            return Some(Self::Scene);
        }
        #[cfg(test)]
        if Shown::peek(&s.data.cloud_catalog).calls.is_some() {
            return Some(Self::Test(reported));
        }
        let consumer = s.live.as_ref()?.consumer.get()?;
        let epoch = consumer.current_epoch();
        (reported.is_none() || reported == Some(epoch))
            .then(|| Self::Live(Arc::downgrade(consumer), epoch))
    }

    fn for_checks(&self, _held: &Held) -> bool {
        match self {
            Self::Live(..) => true,
            Self::Scene => false,
            #[cfg(test)]
            Self::Test(..) => _held.check_eligible,
        }
    }

    fn live_epoch(&self, _held: &Held) -> Option<u64> {
        match self {
            Self::Live(_, epoch) => Some(*epoch),
            #[cfg(test)]
            Self::Test(_) if _held.check_eligible => _held.local.test_live_epoch,
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    Refresh,
    Verify,
    Obsolete,
}

#[derive(Default)]
struct Watch {
    wanted: bool,
    visit: u64,
    stop: Option<oneshot::Sender<()>>,
    /// A later subscription cannot restore proof of an uninterrupted watch,
    /// even when the service advertises the same incarnation.
    continuity: u64,
    service: Option<ServiceContinuity>,
    refusal: Option<installed_watch::Refusal>,
    /// A press must not rely on a cursor if the runtime already knows of an
    /// interruption that the window has not processed yet.
    reported: Option<Arc<AtomicU64>>,
    /// Discovery also needs ordinary resyncs before it accepts inventory or
    /// sends a check. They don't interrupt the approval watch's continuity.
    discovery_reported: Option<Arc<AtomicU64>>,
    seen: u64,
}

impl Watch {
    fn sync(&mut self, wanted: bool, link_changed: bool) -> bool {
        if self.wanted == wanted && !link_changed {
            return false;
        }
        self.wanted = wanted;
        self.visit += 1;
        self.stop = None;
        self.service = None;
        self.refusal = None;
        self.reported = None;
        self.discovery_reported = None;
        self.seen = 0;
        true
    }

    fn service(&self) -> Option<ServiceContinuity> {
        if self.continuity_pending() {
            None
        } else {
            self.service.clone()
        }
    }

    fn continuity_pending(&self) -> bool {
        self.service.is_some()
            && self
                .reported
                .as_ref()
                .is_some_and(|reported| reported.load(Ordering::Acquire) > self.seen)
    }

    fn notice_pending(&self) -> bool {
        self.continuity_pending()
            || self
                .discovery_reported
                .as_ref()
                .is_some_and(|reported| reported.load(Ordering::Acquire) > self.seen)
    }

    fn resync_pending(&self) -> bool {
        // The watch callback reports continuity loss before the notice. Read
        // continuity last so an interruption or a new incarnation isn't treated
        // as a resync of the current inventory.
        self.service.is_some() && self.notice_pending() && !self.continuity_pending()
    }
}

struct DiscoveryRead {
    generation: u64,
    /// The schedule's ticket, with the read's number among the reads that
    /// can carry the automatic updates switch. None for a read the schedule
    /// did not tag, which never touches the switch.
    ticket: Option<(Ticket, Issue)>,
    after_hidden_approval: bool,
}

#[derive(Default)]
pub(super) struct Reads {
    sight: Sight,
    link: Option<Link>,
    /// What the stand-in consumer reports, independently of the app's epoch.
    #[cfg(test)]
    pub(super) test_live_epoch: Option<u64>,
    /// The connection a window test that runs no service reads the
    /// automatic updates switch over ([`super::stand_in_switch`]).
    #[cfg(test)]
    pub(super) test_route: Option<RouteFacts>,
    /// Numbered separately from visits, and never recovered from an address
    /// that might be reused for a different consumer.
    connection: u64,
    automatic: bool,
    /// An answer can arrive after hiding Catalog or replacing its connection.
    generation: u64,
    watch: Watch,
    installed_out: Option<Read>,
    // Older, visibility-bound reads still occupy the inventory transport
    // after their answers stop qualifying for the visible list.
    legacy_inventory: Vec<u64>,
    discovery_read: Option<DiscoveryRead>,
    manual: Option<Link>,
    installed_again: bool,
    /// Only a complete reply can establish that a package isn't installed.
    complete_in: Option<u64>,
    /// Moves on with every change to the list held or to whether it is
    /// current, so a press drawn before one is refused even when the list
    /// changed back before the next draw.
    pub(super) revision: u64,
    /// A picture drawn with no window and no connection: the recorded reply
    /// its list of what's installed reads, which stands in for this
    /// computer's connection. Only a scene sets it; it sends nothing.
    scene: Option<std::sync::Arc<Vec<u8>>>,
}

/// Has a picture's list of what's installed read as the recorded reply
/// `installed`, over a stand-in for this computer's connection.
pub(crate) fn scene(s: &mut App, installed: Vec<u8>) {
    Shown::quiet(&mut s.data.cloud_catalog).local.scene = Some(std::sync::Arc::new(installed));
}

pub(crate) enum Event {
    Watch(u64, u64, WatchEvent),
    /// The list, as the Catalog pages read it, and each row's readiness, as
    /// a saved choice's result reads it, from the same answer.
    Installed(
        u64,
        Answer<Vec<Installed>>,
        Option<Result<InstalledList, review::Failure>>,
    ),
    DiscoveryInstalled(Box<Inventory>),
    Check(wire_check::CheckReply),
    UsedBy(u64, String, Answer<UsedBy>),
}

pub(crate) enum WatchEvent {
    Cursor(String),
    Interrupted,
    Refused(installed_watch::Refusal),
}

impl Reads {
    #[cfg(test)]
    pub(super) fn report_notice_for_test(&mut self, serial: u64) {
        self.watch.discovery_reported = Some(Arc::new(AtomicU64::new(serial)));
    }

    #[cfg(test)]
    pub(super) fn report_continuity_loss_for_test(&mut self, serial: u64) {
        self.watch.reported = Some(Arc::new(AtomicU64::new(serial)));
        self.report_notice_for_test(serial);
    }

    pub(super) fn has_scene(&self) -> bool {
        self.scene.is_some()
    }

    pub(super) fn out(&self) -> bool {
        self.installed_out.is_some()
    }

    /// Whether a visible inventory qualifies for approval. A verification
    /// leaves that qualification alone until it learns of a change.
    pub(super) fn current(&self) -> bool {
        self.sight != Sight::Hidden
            && self.link.is_some()
            && self.complete_in == Some(self.generation)
            && !self.installed_again
            && matches!(self.installed_out, None | Some(Read::Verify))
    }

    /// The connection the reads go over, while one is up: its epoch, so a
    /// reconnect counts as a change.
    pub(super) fn epoch(&self) -> Option<u64> {
        if self.sight == Sight::Hidden {
            return None;
        }
        match self.link.as_ref()? {
            Link::Live(_, epoch) => Some(*epoch),
            Link::Scene => Some(1),
            #[cfg(test)]
            Link::Test(epoch) => Some(epoch.unwrap_or(1)),
        }
    }

    pub(super) fn approval_origin(&self) -> Option<AttemptOrigin> {
        let epoch = match self.link.as_ref()? {
            Link::Live(consumer, epoch) if consumer.upgrade()?.current_epoch() == *epoch => *epoch,
            #[cfg(test)]
            Link::Test(epoch) => tests::test_watch_epoch(*epoch),
            _ => return None,
        };
        Some(AttemptOrigin {
            connection: self.connection,
            epoch,
            service: self.watch.service(),
            computer: None,
        })
    }

    /// The facts that decide whether an automatic updates switch read over
    /// this computer's connection still stands, sampled now. None when there
    /// is no live link to tie a value to, such as the recorded replies a
    /// screenshot is drawn from; the switch is then unavailable.
    pub(super) fn route_facts(&self) -> Option<RouteFacts> {
        #[cfg(test)]
        if let Some(route) = &self.test_route {
            return Some(route.clone());
        }
        let origin = self.approval_origin()?;
        Some(RouteFacts {
            connection: origin.connection,
            epoch: origin.epoch,
            service: origin.service,
            notice_pending: self.watch.notice_pending(),
            notices: NoticeSerial {
                visit: self.watch.visit,
                seen: self.watch.seen,
            },
        })
    }

    pub(super) fn approval_watch_refusal(&self) -> Option<installed_watch::Refusal> {
        self.watch.refusal
    }

    fn reset(&mut self, sight: Sight, link: Option<Link>, keep_read: bool) -> bool {
        if self.sight == sight && self.link == link {
            return false;
        }
        if self.link != link {
            self.connection += 1;
            self.legacy_inventory.clear();
        }
        self.generation += 1;
        self.revision += 1;
        self.sight = sight;
        self.link = link;
        if !keep_read {
            self.installed_out = None;
        }
        self.complete_in = None;
        true
    }
}

pub(super) fn recheck(held: &mut Held) -> bool {
    held.discovery.invalidate_inventory();
    let local = &mut held.local;
    let was_current = local.current();
    local.complete_in = None;
    local.installed_again = local.sight != Sight::Hidden;
    if was_current {
        local.revision += 1;
    }
    let changed = if local.out() {
        local.installed_out = Some(Read::Obsolete);
        false
    } else {
        held.installed_check.set_state(CheckState::Unread)
    };
    changed || was_current
}

fn eligible_link(s: &App, link: &Link) -> Option<u64> {
    if Shown::peek(&s.data.updates).is_none() || !super::updates_allowed(s) {
        return None;
    }
    let epoch = link.live_epoch(Shown::peek(&s.data.cloud_catalog))?;
    // Browsing can read before sign-ins reports the connection. Background
    // discovery requires the app and consumer to agree on a current link.
    (epoch != 0 && s.data.sign_ins_transport_epoch == Some(epoch)).then_some(epoch)
}

pub(super) fn discovery_current(s: &App) -> bool {
    let held = Shown::peek(&s.data.cloud_catalog);
    Link::current(s).is_some_and(|link| {
        eligible_link(s, &link).is_some_and(|epoch| held.discovery.epoch == Some(epoch))
            && held.local.link.as_ref() == Some(&link)
    })
}

pub(super) fn request_discovery(s: &mut App) {
    let link = Link::current(s).filter(|link| eligible_link(s, link).is_some());
    Shown::quiet(&mut s.data.cloud_catalog).local.manual = link;
}

pub(super) fn consume_press(s: &mut App, now: Instant) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if let Some(link) = held.local.manual.take()
        && held.discovery.epoch.is_some()
        && held.local.link.as_ref() == Some(&link)
    {
        if held.local.watch.continuity_pending() {
            held.discovery.schedule.watch_interrupted();
            held.discovery.stale();
        }
        held.discovery.schedule.request(now);
    }
}

/// Once the service saves an approval or says it is no longer needed,
/// only a new read can tell us what is ready on this computer. Start it
/// even if the Catalog page has closed.
pub(super) fn recheck_after_approval(held: &mut Held) -> bool {
    let changed = recheck(held);
    held.local.installed_again = held.local.link.is_some();
    changed
}

/// Retire the old generation before applying its queued answers. Pickers and
/// configuration still get the one-shot read even on an older Entorhinal.
pub(super) fn sync(s: &mut App, wanted: super::Wanted, allowed: bool) -> (bool, bool, bool) {
    use super::super::first_reads::Place::Catalog;
    let sight = if wanted.catalog {
        Sight::Catalog
    } else if wanted.visible {
        Sight::ListOnly
    } else {
        Sight::Hidden
    };
    let pending = unresolved_approval(Shown::peek(&s.data.cloud_catalog));
    let first = s.data.first_reads.wants(Catalog);
    let link = (allowed || sight != Sight::Hidden || pending || first)
        .then(|| Link::current(s))
        .flatten();
    let held = Shown::peek(&s.data.cloud_catalog);
    let automatic = Shown::peek(&s.data.updates).is_none()
        && allowed
        && link.as_ref().is_some_and(|link| link.for_checks(held));
    let reconnect = automatic && (!held.local.automatic || held.local.link != link);
    let changed = sync_link(s, sight, link, automatic);
    if first {
        let held = Shown::quiet(&mut s.data.cloud_catalog);
        if held.installed.as_ref().and_then(Answer::read).is_none()
            && held.opening_installed_answer.is_none()
            && held.local.link.is_some()
            && !held.local.out()
        {
            held.local.installed_again = true;
        }
    }
    (automatic, reconnect, changed)
}

fn unresolved_approval(held: &Held) -> bool {
    held.reviews
        .attempts
        .unresolved_approvals()
        .next()
        .is_some()
}

#[cfg(test)]
fn sync_to(s: &mut App, sight: Sight) {
    let link = (sight != Sight::Hidden || unresolved_approval(&s.data.cloud_catalog))
        .then(|| Link::current(s))
        .flatten();
    sync_link(s, sight, link, false);
}

fn sync_link(s: &mut App, sight: Sight, link: Option<Link>, automatic: bool) -> bool {
    let epoch = link.as_ref().and_then(|link| eligible_link(s, link));
    let mut start_watch = false;
    let mut changed = false;
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        let pending = unresolved_approval(held);
        let local = &mut held.local;
        local.automatic = automatic;
        let facts = (local.epoch(), local.current());
        let link_changed = local.link != link;
        let retired_discovery = link_changed && held.discovery.set_epoch(None);
        let discovery_changed = held.discovery.set_epoch(epoch) || retired_discovery;
        if discovery_changed && let Some(read) = &local.discovery_read {
            local.installed_out = None;
            if !link_changed {
                local.installed_again |= sight != Sight::Hidden || read.after_hidden_approval;
            }
        }
        let watch_wanted =
            link.is_some() && (sight == Sight::Catalog || pending || epoch.is_some());
        let had_watch_facts = local.watch.service.is_some() || local.watch.refusal.is_some();
        start_watch = local.watch.sync(watch_wanted, link_changed);
        if discovery_changed && epoch.is_some() && !start_watch {
            if let Some(service) = local.watch.service() {
                held.discovery.resync(&service.incarnation);
            } else if local.watch.refusal.is_some() {
                held.discovery.schedule.watch_refused();
            }
        }
        changed = start_watch && had_watch_facts;
        let retired = local.out();
        let keep_read = epoch.is_some() && !discovery_changed && local.discovery_read.is_some();
        if local.reset(sight, link, keep_read) {
            local.installed_again =
                (!keep_read && sight != Sight::Hidden) || (automatic && retired);
            held.used_by.retire();
            let unread = link_changed || retired || sight != Sight::Hidden;
            changed |= (unread && held.installed_check.set_state(CheckState::Unread))
                || facts != (local.epoch(), local.current());
        }
        changed
    });
    if !start_watch {
        return changed;
    }
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if !held.local.watch.wanted {
        return changed;
    }
    let (Some(Link::Live(consumer, epoch)), Some(live)) = (&held.local.link, s.live.as_ref())
    else {
        return changed;
    };
    let Some(consumer) = consumer.upgrade() else {
        return changed;
    };
    let epoch = *epoch;
    let visit = held.local.watch.visit;
    let (stop, stopped) = oneshot::channel();
    let reported = Arc::new(AtomicU64::new(0));
    let discovery_reported = Arc::new(AtomicU64::new(0));
    held.local.watch.stop = Some(stop);
    held.local.watch.reported = Some(reported.clone());
    held.local.watch.discovery_reported = Some(discovery_reported.clone());
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let mut incarnation = None;
        let mut seen = 0;
        tokio::select! {
            biased;
            _ = stopped => {}
            () = installed_watch::follow(&consumer, epoch, |update| {
                use installed_watch::Update;
                let event = match update {
                    Update::Cursor(cursor) => WatchEvent::Cursor(cursor.to_owned()),
                    Update::Interrupted => WatchEvent::Interrupted,
                    Update::Refused(refusal) => WatchEvent::Refused(refusal),
                };
                let current = match &event {
                    WatchEvent::Cursor(cursor) => Some(cursor.as_str()),
                    _ => None,
                };
                seen += 1;
                if current != incarnation.as_deref() {
                    incarnation = current.map(str::to_owned);
                    reported.store(seen, Ordering::Release);
                }
                discovery_reported.store(seen, Ordering::Release);
                out.change(move |data| {
                    Shown::quiet(&mut data.cloud_catalog)
                        .events
                        .push(super::Event::Local(Event::Watch(visit, seen, event)));
                });
            }) => {}
        }
    });
    changed
}

pub(super) fn apply(held: &mut Held, event: Event, now: Instant) -> bool {
    let current = held.local.generation;
    match event {
        Event::Watch(visit, seen, event) => apply_watch(held, visit, seen, event),
        Event::Installed(generation, answer, readiness) => {
            held.local.legacy_inventory.retain(|one| *one != generation);
            if generation != current || held.local.discovery_read.is_some() {
                return false;
            }
            inventory_answered(held, answer, readiness, now)
        }
        Event::DiscoveryInstalled(inventory) => {
            let Some(read) = held.local.discovery_read.take() else {
                return false;
            };
            let Inventory {
                answer,
                readiness,
                snapshot,
            } = *inventory;
            // Even a retired read must drain its schedule ticket, if any.
            if read.ticket.is_some() && watch_event_pending(held) {
                held.discovery.invalidate_inventory();
            }
            let switch = snapshot.as_ref().and_then(|one| one.automatic.clone());
            let disposition = read.ticket.map(|(ticket, issue)| {
                let disposition =
                    held.discovery
                        .inventory_answered(ticket, snapshot, held.local.connection, now);
                (disposition, issue)
            });
            let retired = read.generation != held.discovery.generation();
            // A read without a ticket, or one from a retired generation, says
            // nothing about the switch.
            let setting = match disposition {
                Some((disposition, issue)) if !retired => {
                    switch_read(held, issue, disposition, switch.as_ref())
                }
                _ => false,
            };
            if retired || matches!(disposition, Some((ReadDisposition::Discarded, _))) {
                held.local.installed_out = None;
                return held.installed_check.set_state(CheckState::Unread) || setting;
            }
            inventory_answered(held, answer, readiness, now) || setting
        }
        Event::Check(reply) => {
            held.discovery.check_answered(reply, now);
            false
        }
        Event::UsedBy(generation, package, answer) if generation == current => {
            held.used_by.answered(&package, answer)
        }
        _ => false,
    }
}

/// Hands a ticketed discovery read's copy of the automatic updates switch to
/// the switch's state, with the number the read was sent under and the
/// connection facts as they stand now. True when the state changed, so the
/// change reaches readers even when the installed list and its readiness did
/// not.
fn switch_read(
    held: &mut Held,
    issue: Issue,
    disposition: ReadDisposition,
    switch: Option<&Setting>,
) -> bool {
    if disposition == ReadDisposition::Discarded {
        return false;
    }
    let before = held.auto_updates.clone();
    match (disposition, held.local.route_facts()) {
        (ReadDisposition::Accepted { .. }, Some(route)) => {
            held.auto_updates.accepted(issue, &route, switch);
        }
        // A failed read, or one with no live link to tie its value to,
        // leaves the value shown so far possibly out of date, and confirms
        // no answered change.
        _ => held.auto_updates.read_failed(issue),
    }
    held.auto_updates != before
}

fn inventory_answered(
    held: &mut Held,
    answer: Answer<Vec<Installed>>,
    readiness: Option<Result<InstalledList, review::Failure>>,
    now: Instant,
) -> bool {
    let Some(read) = held.local.installed_out.take() else {
        return false;
    };
    // Both readers see the same reply in wire order. The package-list reader
    // skips malformed rows; the readiness reader never skips one. A missing
    // row must not turn into permission to install.
    let rows = readiness.map(|rows| rows.map_err(|_| ()));
    let complete = matches!((answer.read(), &rows),
        (Some(list), Some(Ok(all))) if list.len() == all.rows.len());
    let usable = read != Read::Obsolete;
    let state = match (usable, &answer, complete) {
        (false, _, _) if held.local.installed_again => CheckState::Reading,
        (false, _, _) => CheckState::Unread,
        (true, _, true) => CheckState::Checked,
        (true, Answer::Read(_), false) => CheckState::Incomplete,
        (true, _, false) => CheckState::Failed,
    };
    let changed = held.installed_check.answered(now, state, usable);
    let same = held.installed.as_ref() == Some(&answer) && held.readiness_here == rows;
    let verified = read == Read::Verify && complete && same;
    let lost_currency = read == Read::Verify && !verified;
    if !verified {
        held.local.revision += 1;
    }
    held.local.complete_in = (usable && complete).then_some(held.local.generation);
    // Keep the last list for browsing after a failed read, not its
    // readiness claim about a newly saved choice.
    let replace = (answer != Answer::Failed || held.installed.is_none())
        && held.installed.as_ref() != Some(&answer);
    if replace {
        held.installed = Some(answer);
    }
    if held.readiness_here != rows {
        // The screen words a failed build in plain sentences; the code the
        // service gave is kept here, once per change.
        if let Some(Ok(list)) = &rows
            && let Some(error) = &list.pending_error
        {
            alfonso_core::log_line!("catalog: this computer's package build failed: {error:?}");
        }
        held.readiness_here = rows;
        return true;
    }
    replace || changed || lost_currency
}

fn apply_watch(held: &mut Held, visit: u64, seen: u64, event: WatchEvent) -> bool {
    let watch = &mut held.local.watch;
    if !watch.wanted || watch.visit != visit || watch.refusal.is_some() {
        return false;
    }
    watch.seen = seen;
    match event {
        WatchEvent::Cursor(incarnation) => {
            held.discovery.resync(&incarnation);
            let first = watch
                .service
                .as_ref()
                .is_none_or(|service| service.incarnation != incarnation);
            if first {
                watch.continuity += 1;
                watch.service = Some(ServiceContinuity {
                    incarnation,
                    watch: watch.continuity,
                });
            }
            if held.local.sight != Sight::Hidden {
                held.used_by.visit();
            }
            // Discovery tracks its own recheck. A watch event received while
            // Catalog is hidden must not cancel a read due after an approval.
            let already_due = held.local.installed_again;
            let changed = recheck(held);
            held.local.installed_again |= already_due;
            changed || first
        }
        WatchEvent::Interrupted => {
            held.discovery.schedule.watch_interrupted();
            held.discovery.stale();
            watch.service.take().is_some()
        }
        WatchEvent::Refused(refusal) => {
            held.discovery.schedule.watch_refused();
            held.discovery.stale();
            watch.service = None;
            watch.refusal = Some(refusal);
            // Reads after a refusal carry no ticket, so nothing can confirm
            // the automatic updates switch any more: stop showing it.
            held.auto_updates.failed();
            true
        }
    }
}

/// Starts at most one read for the list and one for each picked package.
/// Resyncs and write answers both leave one recheck if a read is already out.
pub(super) fn poll_at(s: &mut App, picked: &[String], now: Instant) -> bool {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if held.local.link.is_none() {
        return false;
    }
    let pending = held.installed_check.pending();
    let mut changed = false;
    let active = held.discovery.epoch.is_some();
    let watch_gap = held.discovery.schedule.generation().is_some()
        && held.local.watch.refusal.is_none()
        && (held.local.watch.service.is_none() || watch_event_pending(held));
    let inventory_busy = held.local.out()
        || held.local.discovery_read.is_some()
        || (active && !held.local.legacy_inventory.is_empty());
    // Keep a request that joins an installed read until a usable answer
    // satisfies it. A write can still make the joined reply obsolete.
    if !inventory_busy && !watch_gap && (held.local.installed_again || pending) {
        let verify = !held.local.installed_again && held.local.current();
        let ticket = held.discovery.schedule.tag_inventory_read(now);
        changed |= send_inventory(s, active, ticket, verify);
    }
    changed |= poll_discovery(s, now, watch_gap);
    if Shown::peek(&s.data.cloud_catalog).local.sight == Sight::Hidden {
        return changed;
    }
    for package in picked {
        let held = Shown::quiet(&mut s.data.cloud_catalog);
        let installed = held
            .installed
            .as_ref()
            .and_then(Answer::read)
            .is_some_and(|list| list.iter().any(|one| &one.name == package));
        if installed && held.used_by.wanted(package) {
            held.used_by.sending(package);
            let name = package.clone();
            send(s, uses::used_by(package), false, |generation, result| {
                let answer = kinds::answer(Op::CatalogUsedBy, result, uses::used_by_reply);
                Event::UsedBy(generation, name, answer)
            });
        }
    }
    changed
}

#[cfg(test)]
fn poll(s: &mut App, picked: &[String]) -> bool {
    poll_at(s, picked, Instant::now())
}

pub(super) fn watch_event_pending(held: &Held) -> bool {
    held.local.watch.notice_pending()
}

pub(super) fn observe_pending_resync(s: &mut App) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if held.local.watch.resync_pending() {
        held.discovery.invalidate_inventory();
    }
}

fn poll_discovery(s: &mut App, now: Instant, watch_gap: bool) -> bool {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if held.discovery.epoch.is_none() {
        return false;
    }
    let notice_pending = watch_event_pending(held);
    if notice_pending {
        held.discovery.invalidate_inventory();
    }
    let transport = Transport {
        inventory_busy: watch_gap
            || notice_pending
            || held.local.out()
            || held.local.discovery_read.is_some()
            || !held.local.legacy_inventory.is_empty(),
        check_busy: held.discovery.check_out.is_some(),
    };
    let action = held.discovery.schedule.poll(now, transport);
    held.discovery.after_poll();
    match action {
        Some(Action::Read(ticket)) => send_inventory(s, true, Some(ticket), false),
        Some(Action::Check(ticket)) => {
            held.discovery.check_out = Some(ticket);
            send(s, wire_check::check_updates(), true, |_, result| {
                Event::Check(wire_check::answer(result))
            });
            false
        }
        None => false,
    }
}

fn send_inventory(s: &mut App, discovery: bool, ticket: Option<Ticket>, verify: bool) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        let local = &mut held.local;
        let after_hidden_approval =
            std::mem::take(&mut local.installed_again) && local.sight == Sight::Hidden;
        held.installed_check.requested_at = None;
        local.installed_out = Some(if verify { Read::Verify } else { Read::Refresh });
        if discovery {
            // The read's place among the sent reads decides whether it can
            // confirm an answered change of the automatic updates switch.
            let ticket = ticket.map(|ticket| (ticket, held.auto_updates.issue()));
            local.discovery_read = Some(DiscoveryRead {
                generation: held.discovery.generation(),
                ticket,
                after_hidden_approval,
            });
        } else {
            local.legacy_inventory.push(local.generation);
        }
        changed = held.installed_check.set_state(CheckState::Reading);
        changed
    });
    send(
        s,
        kinds::installed(),
        discovery,
        move |generation, result| {
            let inventory = Inventory::decode(result, ticket.is_some());
            if discovery {
                Event::DiscoveryInstalled(Box::new(inventory))
            } else {
                Event::Installed(generation, inventory.answer, inventory.readiness)
            }
        },
    );
    changed
}

fn send<F>(s: &mut App, request: Request, drain: bool, answer: F)
where
    F: FnOnce(u64, Result<Vec<u8>, CallError>) -> Event + Send + 'static,
{
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    let generation = held.local.generation;
    // A picture's list answers from its recording at once; nothing else is
    // answered there, and nothing goes anywhere.
    if let (Some(Link::Scene), Some(installed)) = (&held.local.link, held.local.scene.clone()) {
        if request.op() == Op::CatalogInstalled {
            held.events.push(super::Event::Local(answer(
                generation,
                Ok(installed.as_ref().clone()),
            )));
            s.wake_for_poll();
        }
        return;
    }
    #[cfg(test)]
    if let Some(call) = held.calls.clone() {
        let op = request.op();
        super::post_test_reply(
            s,
            op,
            super::Event::Local(answer(generation, call(request))),
        );
        return;
    }
    let (Some(Link::Live(consumer, epoch)), Some(live)) = (&held.local.link, s.live.as_ref())
    else {
        return;
    };
    let Some(consumer) = consumer.upgrade() else {
        return;
    };
    let epoch = *epoch;
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = if consumer.current_epoch() == epoch {
            request.call(&consumer).await
        } else if drain {
            Err(alfonso_core::wire::withheld("local connection changed"))
        } else {
            return;
        };
        if drain || consumer.current_epoch() == epoch {
            let event = answer(generation, result);
            out.change(move |data| {
                Shown::quiet(&mut data.cloud_catalog)
                    .events
                    .push(super::Event::Local(event));
            });
        }
    });
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(in crate::source) fn test_watch(s: &mut App) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.events
        .push(super::Event::Local(tests::resync(held.local.watch.visit)));
}
#[cfg(test)]
pub(super) use tests::resync;
