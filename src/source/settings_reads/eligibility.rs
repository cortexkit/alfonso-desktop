//! One local Remote Builds status read shared by the windows showing Settings.

use std::time::{Duration, Instant};

use alfonso_core::panes::settings::{Visibility, review::Owner};
use alfonso_core::wire::remote_builds_eligibility::{self, Check, Failure, Reply, Status};
use tokio::task::AbortHandle;

use super::{Data, Demand, Live, Shown};
use crate::source::module_catalog::Report;

type Answer = Result<Reply, Failure>;

// Motor's check can be refreshed without first letting the current one lapse.
const RENEW_BEFORE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
struct Clock {
    wall_ms: i64,
    mono: Instant,
}

struct Observation {
    epoch: u64,
    report: Report,
}

struct Flight {
    number: u64,
    task: Option<AbortHandle>,
    answer: Option<Answer>,
}

impl Drop for Flight {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

struct Wake(Instant, AbortHandle);

impl Drop for Wake {
    fn drop(&mut self) {
        self.1.abort();
    }
}

struct Bound {
    check: Check,
    until: Instant,
}

impl Bound {
    fn expired_at(&self, now: Clock) -> bool {
        self.until <= now.mono || self.check.valid_until_ms() <= now.wall_ms
    }

    fn deadline(&self, now: Clock) -> Instant {
        let wall = Duration::from_millis(
            self.check
                .valid_until_ms()
                .saturating_sub(now.wall_ms)
                .max(0) as u64,
        );
        now.mono + wall.min(self.until.saturating_duration_since(now.mono))
    }
}

#[derive(Default)]
struct LocalAccount {
    joined: Option<bool>,
    computer: Option<String>,
}

impl LocalAccount {
    fn observe(&mut self, joined: Option<bool>, computer: Option<&str>) -> bool {
        let mut changed = false;
        if let Some(joined) = joined {
            changed = self.joined.replace(joined).is_some_and(|old| old != joined);
            if !joined {
                self.computer = None;
            }
        }
        if let Some(computer) = computer.filter(|id| !id.is_empty())
            && self.computer.as_deref() != Some(computer)
        {
            changed |= self.computer.replace(computer.to_owned()).is_some();
        }
        changed
    }
}

#[derive(Default)]
pub(crate) struct Read {
    owners: Vec<Owner>,
    catalog: Option<Observation>,
    local_account: LocalAccount,
    due: bool,
    serial: u64,
    flight: Option<Flight>,
    wake: Option<Wake>,
    // One high-water mark per account seen in this process. An older check of
    // that account cannot take over after a newer one, even across a relist.
    bounds: Vec<Bound>,
    // A wall clock that went back cannot revive a reply that was already
    // expired, even one that was never usable enough to supply a check.
    greatest_wall_ms: i64,
    // Keep what Settings can show separate from a check that permits a write.
    account: Option<usize>,
    account_revision: u64,
    shown: bool,
    display_mark: Option<String>,
    held: Option<usize>,
    revision: u64,
    renewed: bool,
    /// The epoch a native window test observed its simulated catalog at.
    /// Only a poll with no connection uses it ([`offline`]).
    #[cfg(test)]
    offline_epoch: Option<u64>,
}

impl Read {
    /// A check for writes on the currently observed listing. A renewal before
    /// the check lapses doesn't change the proof that a control was drawn with.
    pub(crate) fn proof_revision(&self) -> Option<u64> {
        self.held_revision().filter(|_| {
            self.catalog
                .as_ref()
                .is_some_and(|catalog| catalog.report.current())
        })
    }

    /// Which account the visible rows belong to, even while its check is read
    /// again. A draft can use this to stay with its account; a write cannot.
    pub(crate) fn account_revision(&self) -> Option<u64> {
        self.shown.then_some(self.account_revision)
    }

    pub(crate) fn shows(&self) -> bool {
        self.display_mark.is_some()
    }

    pub(super) fn restore_display(&mut self, mark: Option<String>) {
        self.display_mark = mark;
    }

    pub(crate) fn display_mark(&self) -> Option<&str> {
        self.display_mark.as_deref()
    }

    fn held_revision(&self) -> Option<u64> {
        self.held.map(|_| self.revision)
    }

    fn clear_proof(&mut self) {
        self.held = None;
        self.wake = None;
        self.renewed = false;
    }

    fn invalidate(&mut self) {
        self.clear_proof();
        self.flight = None;
        self.due = true;
    }

    fn account_changed(&mut self) {
        self.account = None;
        self.shown = false;
        self.display_mark = None;
        self.invalidate();
    }

    fn suspend(&mut self) {
        self.invalidate();
        self.catalog = None;
    }

    fn restore(&mut self, epoch: u64, report: Report) {
        if !report.current() {
            return;
        }
        if self
            .catalog
            .as_ref()
            .is_some_and(|held| held.report.current())
        {
            return;
        }
        self.invalidate();
        self.catalog = Some(Observation { epoch, report });
    }

    /// Stops the read and the expiry wake once no window shows Settings. A
    /// read whose reply has already arrived is kept for the next poll to
    /// take: a denial in it must still retire the proof it answers.
    fn cancel_if_unshown(&mut self) {
        if self.owners.is_empty() {
            if self
                .flight
                .as_ref()
                .is_some_and(|flight| flight.answer.is_none())
            {
                self.flight = None;
            }
            self.wake = None;
        }
    }

    fn expire(&mut self, now: Clock) {
        let Some(bound) = self.held.map(|index| &self.bounds[index]) else {
            return;
        };
        if bound.expired_at(now) {
            self.clear_proof();
            self.due = true;
        }
    }

    fn accept(&mut self, answer: Answer, now: Clock) {
        let check = match answer.map(|reply| reply.at(now.wall_ms)) {
            Err(Failure::Timeout) => return,
            Ok(Status::Negative) => {
                self.shown = false;
                self.display_mark = None;
                self.clear_proof();
                return;
            }
            Ok(Status::Positive(check))
                if self.local_account.joined != Some(false)
                    && check.valid_until_ms() > self.greatest_wall_ms =>
            {
                check
            }
            _ => {
                self.clear_proof();
                return;
            }
        };
        let fresh = || Bound {
            check,
            // The wire decoder guarantees the remaining interval is positive
            // and at most eleven minutes.
            until: now.mono + Duration::from_millis((check.valid_until_ms() - now.wall_ms) as u64),
        };
        let index = if let Some(index) = self
            .bounds
            .iter()
            .position(|b| b.check.same_account(&check))
        {
            let bound = &mut self.bounds[index];
            use std::cmp::Ordering::*;
            match check.checked_at_ms().cmp(&bound.check.checked_at_ms()) {
                Less => {
                    self.clear_proof();
                    return;
                }
                Equal if bound.expired_at(now) => {
                    self.clear_proof();
                    return;
                }
                Equal => {}
                Greater => {
                    *bound = fresh();
                    self.wake = None;
                    self.renewed = false;
                }
            }
            index
        } else {
            self.bounds.push(fresh());
            self.bounds.len() - 1
        };
        let changed_account = self.account != Some(index);
        if changed_account {
            self.account_revision = self.account_revision.wrapping_add(1);
            self.account = Some(index);
            self.renewed = false;
        }
        self.shown = true;
        if self.display_mark.is_none() || changed_account {
            self.display_mark = Some(check.display_mark());
        }
        if self.held != Some(index) {
            self.revision = self.revision.wrapping_add(1);
            self.wake = None;
        }
        self.held = Some(index);
    }

    fn receive(&mut self, number: u64, answer: Answer) {
        if let Some(flight) = self
            .flight
            .as_mut()
            .filter(|flight| flight.number == number)
        {
            flight.answer = Some(answer);
        }
    }

    fn poll(&mut self, now: Clock, owners: Vec<Owner>, epoch: Option<u64>) -> Option<u64> {
        self.greatest_wall_ms = self.greatest_wall_ms.max(now.wall_ms);
        let entered = owners.iter().any(|owner| !self.owners.contains(owner));
        self.owners = owners;
        self.expire(now);
        let observed = self
            .catalog
            .as_ref()
            .is_some_and(|catalog| epoch == Some(catalog.epoch) && catalog.report.current());
        if !observed {
            // A reply to a listing that is no longer observed is never
            // taken, whether or not it has arrived.
            if self.catalog.is_some() {
                self.suspend();
            }
            self.cancel_if_unshown();
            return None;
        }
        // An entry joins a read already in flight, even when its answer is
        // waiting in this poll's batch.
        let joined = self.flight.is_some();
        // A reply that arrived for the listing still observed is taken
        // before the read is retired, even when the last window has just
        // left Settings: a denial in it must not leave the old proof held.
        if let Some(answer) = self.flight.as_mut().and_then(|flight| flight.answer.take()) {
            self.flight = None;
            self.accept(answer, now);
        }
        // A read still unanswered when the last window left is retired,
        // and a reply that comes for it later is not taken.
        self.cancel_if_unshown();
        if self.owners.is_empty() {
            return None;
        }
        let due = std::mem::take(&mut self.due);
        let renew = !self.renewed
            && self.held.is_some_and(|index| {
                self.bounds[index]
                    .deadline(now)
                    .saturating_duration_since(now.mono)
                    <= RENEW_BEFORE
            });
        if renew && (!joined || self.flight.is_some()) {
            // An equal check or a timeout leaves the old deadline in place.
            // Ask ahead of it only once for that check, not on every poll.
            self.renewed = true;
        }
        let start = (entered || due || renew) && !joined;
        if !start {
            return None;
        }
        self.serial = self.serial.wrapping_add(1);
        self.flight = Some(Flight {
            number: self.serial,
            task: None,
            answer: None,
        });
        Some(self.serial)
    }

    fn deadline(&self, now: Clock) -> Option<Instant> {
        if self.owners.is_empty() || self.proof_revision().is_none() {
            return None;
        }
        let bound = &self.bounds[self.held?];
        let end = bound.deadline(now);
        Some(if self.renewed {
            end
        } else {
            end - RENEW_BEFORE.min(end.saturating_duration_since(now.mono))
        })
    }

    fn schedule_wake(&mut self, now: Clock, arm: impl FnOnce(Instant) -> AbortHandle) {
        let Some(at) = self.deadline(now) else {
            self.wake = None;
            return;
        };
        // A millisecond wall clock can round the same deadline in either
        // direction. Keep an existing wake if it is close or earlier, unless
        // it has already fired.
        if self.wake.as_ref().is_none_or(|wake| {
            wake.0 <= now.mono || wake.0.saturating_duration_since(at) > Duration::from_millis(1)
        }) {
            self.wake = None;
            self.wake = Some(Wake(at, arm(at)));
        }
    }
}

fn update(data: &mut Data, change: impl FnOnce(&mut Read)) {
    Shown::apply(&mut data.remote_builds, |read| {
        // The watch can invalidate its report on another thread. Still write
        // the tracked cell when the window takes the suspension notice.
        let before = read.held_revision();
        let shown = read.account_revision();
        let visible = read.shows();
        change(read);
        let changed = before != read.held_revision();
        if before.is_some() && changed {
            // A replacement may already have supplied a usable reply. Close
            // reviews of the old account before publishing the new proof.
            let state = Shown::peek(&data.settings);
            Shown::apply(&mut data.settings_reads, |inbox| {
                inbox
                    .levels
                    .review
                    .retire_hidden(state, Visibility::default())
            });
        }
        changed || shown != read.account_revision() || visible != read.shows()
    });
}

pub(super) fn strict_visibility(data: &Data) -> Visibility {
    Visibility::new(Shown::peek(&data.remote_builds).proof_revision().is_some())
}

pub(super) fn expire_for_press(data: &mut Data, wall_ms: i64, mono: Instant) -> bool {
    let before = Shown::version(&data.remote_builds);
    update(data, |read| {
        read.greatest_wall_ms = read.greatest_wall_ms.max(wall_ms);
        read.expire(Clock { wall_ms, mono });
    });
    Shown::version(&data.remote_builds) != before
}

pub(in crate::source) fn catalog_suspended(data: &mut Data) {
    update(data, Read::suspend);
}

pub(in crate::source) fn catalog_observed(data: &mut Data, epoch: u64, report: Report) {
    if data.sign_ins_transport_epoch == Some(epoch) && epoch != 0 {
        update(data, |read| read.restore(epoch, report));
    }
}

pub(in crate::source) fn account_observed(
    data: &mut Data,
    joined: Option<bool>,
    computer: Option<&str>,
) {
    update(data, |read| {
        let first_leave = joined == Some(false) && read.local_account.joined.is_none();
        if read.local_account.observe(joined, computer) || first_leave {
            read.account_changed();
        }
    });
}

pub(super) fn window_closed(data: &mut Data, owner: Owner) {
    let read = Shown::quiet(&mut data.remote_builds);
    read.owners.retain(|shown| *shown != owner);
    read.cancel_if_unshown();
}

pub(super) fn poll(
    live: Option<&Live>,
    data: &mut Data,
    demand: &Demand,
    wall_ms: i64,
    mono: Instant,
) {
    let owners = owners_in_settings(demand);
    let route = live.and_then(|live| Some((live, live.consumer.get()?)));
    let now = Clock { wall_ms, mono };
    update(data, |read| {
        let epoch = route.map(|(_, consumer)| consumer.current_epoch());
        // A native window test with no connection observes a simulated
        // catalog instead; one that never set it up still suspends.
        #[cfg(test)]
        let epoch = match live {
            None => epoch.or(read.offline_epoch),
            Some(_) => epoch,
        };
        let request = read.poll(now, owners, epoch);
        let Some((live, consumer)) = route else {
            return;
        };
        if let Some(number) = request {
            let consumer = consumer.clone();
            let out = live.out.clone();
            let observation = read.catalog.as_ref().expect("observed read");
            let (epoch, report) = (observation.epoch, observation.report.clone());
            let task = live.runtime.spawn(async move {
                if consumer.current_epoch() != epoch || !report.current() {
                    return;
                }
                let answer = remote_builds_eligibility::read(&consumer).await;
                out.change(move |data| {
                    Shown::quiet(&mut data.remote_builds).receive(number, answer);
                });
            });
            if let Some(flight) = &mut read.flight {
                flight.task = Some(task.abort_handle());
            }
        }
        read.schedule_wake(now, |at| live.wake_at(at));
    });
}

fn owners_in_settings(demand: &Demand) -> Vec<Owner> {
    demand
        .windows
        .iter()
        .filter(|window| window.shown && !window.looks_only)
        .map(|window| window.window)
        .collect()
}

/// Native window tests have no daemon or catalog watch. These stand in for
/// both through the read's own lifecycle: a listing observed at an epoch
/// that only polls with no connection use, the end of the watch through
/// the catalog's own suspension, and the daemon's answer to the read a
/// poll started. Freshness, deadlines and expiry are the read's own.
#[cfg(test)]
pub(crate) mod offline {
    use std::sync::{Arc, atomic::AtomicU64};

    use super::*;

    const EPOCH: u64 = 1;

    /// One window test's simulated catalog watch.
    pub(crate) struct Watch(Arc<AtomicU64>);

    impl Watch {
        /// Opens the watch and observes its listing, as the opening notice
        /// that covers a published list does.
        pub(crate) fn observe(data: &mut Data) -> Self {
            let watch = Self(Arc::default());
            watch.relist(data);
            watch
        }

        /// Observes a new listing, as a reopened watch does.
        pub(crate) fn relist(&self, data: &mut Data) {
            let report = Report::advance(&self.0);
            update(data, |read| {
                read.offline_epoch = Some(EPOCH);
                read.restore(EPOCH, report);
            });
        }

        /// Ends the watch: its report goes stale on the watch's side
        /// first, then the window takes the catalog's suspension.
        pub(crate) fn end(&self, data: &mut Data) {
            crate::source::module_catalog::tests::end_watch(&self.0)(data);
        }
    }

    /// Answers the read in flight with `reply`'s bytes, as the daemon
    /// would; the next poll takes the answer. False with no read in flight.
    pub(crate) fn answer(data: &mut Data, reply: &[u8]) -> bool {
        let read = Shown::quiet(&mut data.remote_builds);
        let Some(number) = read.flight.as_ref().map(|flight| flight.number) else {
            return false;
        };
        read.receive(number, remote_builds_eligibility::decode_reply(reply));
        true
    }
}

#[cfg(test)]
tests_in! { source: mod tests; }
