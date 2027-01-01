//! Agents and Projects checks for updates on its own schedule. Follow its
//! installed inventory, and request a check only when the person asks.
//! After the service acknowledges a manual check, read the inventory
//! again to verify that the check finished.

use std::time::Instant;

use crate::wire::cloud_catalog::browse::{check_due, next_check};
use crate::wire::projects::update_check::{CheckReply, Status};

#[derive(Debug, PartialEq, Eq)]
pub struct Generation {
    pub epoch: u64,
    pub incarnation: String,
}

/// A logical request, distinct from the driver's physical transport slot.
/// Retiring a ticket does not make that transport slot free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Read(Ticket),
    Check(Ticket),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Transport {
    pub inventory_busy: bool,
    pub check_busy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadDisposition {
    Discarded,
    Failed,
    Accepted { choices_current: bool },
}

/// The service contribution to Updates. The caller still checks whether
/// projecting the inventory's rows downgraded its coverage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Unavailable,
    Checking,
    Current {
        checked_at_ms: u64,
    },
    /// A verified, fresh check that the service itself reports could not
    /// reach every package. Offers it did verify still stand on their own;
    /// the check never proves the installation current.
    Incomplete {
        checked_at_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Watch {
    #[default]
    Waiting,
    Live,
    Refused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Verification {
    #[default]
    Never,
    Verified,
    Lost,
}

#[derive(Debug)]
struct Read {
    ticket: Ticket,
    invalidated: bool,
    baseline: bool,
}

#[derive(Debug)]
struct Walk {
    ticket: Ticket,
    baseline: Status,
    receipt: Option<Receipt>,
}

#[derive(Clone, Copy, Debug)]
enum Receipt {
    Started,
    Running(u64),
    Recent(u64),
}

impl Walk {
    fn verified_by(&self, status: Status) -> bool {
        let Status::Reported { checked_at_ms, .. } = status else {
            return false;
        };
        let newer = || timestamp(self.baseline).is_none_or(|baseline| checked_at_ms > baseline);
        match self.receipt {
            Some(Receipt::Started) => newer(),
            Some(Receipt::Running(started_at_ms)) => checked_at_ms >= started_at_ms && newer(),
            Some(Receipt::Recent(recent_at_ms)) => checked_at_ms >= recent_at_ms,
            None => false,
        }
    }
}

fn timestamp(status: Status) -> Option<u64> {
    match status {
        Status::Reported { checked_at_ms, .. } => Some(checked_at_ms),
        Status::NotReported | Status::Invalid => None,
    }
}

#[derive(Debug, Default)]
struct Discovery {
    watch: Watch,
    read: Option<Read>,
    read_pending: bool,
    // Keep the latest accepted status even when it is stale, so that the
    // next read can detect a timestamp regression across an invalidation.
    observation: Option<Status>,
    fresh: bool,
    continuity: bool,
    verification: Verification,
    walk: Option<Walk>,
    deadline: Option<Instant>,
    manual: bool,
    denied: bool,
}

impl Discovery {
    fn invalidate(&mut self) {
        self.fresh = false;
        self.read_pending = true;
        if let Some(read) = &mut self.read {
            read.invalidated = true;
        }
    }

    fn wants_check(&self) -> bool {
        self.walk.is_none() && self.manual
    }

    fn baseline(&self) -> Option<Status> {
        self.observation
            .filter(|status| self.fresh && *status != Status::Invalid)
    }

    fn lose_verification(&mut self) {
        if self.verification == Verification::Verified {
            self.verification = Verification::Lost;
        }
    }

    fn end_check(&mut self) {
        self.walk = None;
        self.manual = false;
        self.deadline = None;
    }

    fn accept(&mut self, status: Status) {
        self.continuity = match status {
            Status::Invalid => false,
            Status::NotReported => self
                .observation
                .is_none_or(|old| old == Status::NotReported),
            Status::Reported { checked_at_ms, .. } => self
                .observation
                .and_then(timestamp)
                .is_none_or(|old| checked_at_ms >= old),
        };
        self.observation = Some(status);
        self.fresh = true;
    }
}

/// The schedule lives across connection and watch changes so request
/// tickets cannot be reused when late replies drain.
#[derive(Debug, Default)]
pub struct Schedule {
    epoch: Option<u64>,
    generation: Option<Generation>,
    serial: u64,
    discovery: Discovery,
}

impl Schedule {
    /// Supply the eligible local connection on every sync, or `None` when
    /// inactive or stopping. Returns whether to retire the held projection.
    pub fn set_epoch(&mut self, epoch: Option<u64>) -> bool {
        let epoch = epoch.filter(|epoch| *epoch != 0);
        if self.epoch == epoch {
            return false;
        }
        self.epoch = epoch;
        self.generation = None;
        self.discovery = Discovery::default();
        true
    }

    pub fn generation(&self) -> Option<&Generation> {
        self.generation.as_ref()
    }

    /// Only call for effective cursors from the current connection; the
    /// watch already filters duplicates. Returns whether the cursor starts
    /// a generation, retiring the previous projection rather than staling it.
    pub fn watch_resync(&mut self, incarnation: &str) -> bool {
        let Some(epoch) = self
            .epoch
            .filter(|_| self.discovery.watch != Watch::Refused)
        else {
            return false;
        };
        let changed = self
            .generation
            .as_ref()
            .is_none_or(|id| id.incarnation != incarnation);
        if changed {
            self.generation = Some(Generation {
                epoch,
                incarnation: incarnation.into(),
            });
            self.discovery = Discovery::default();
        }
        self.discovery.watch = Watch::Live;
        self.discovery.invalidate();
        changed
    }

    pub fn watch_interrupted(&mut self) {
        if self.discovery.watch != Watch::Refused {
            self.discovery.watch = Watch::Waiting;
            self.invalidate_inventory();
        }
    }

    pub fn watch_refused(&mut self) {
        self.discovery.watch = Watch::Refused;
        self.discovery.fresh = false;
        self.discovery.read = None;
        self.discovery.read_pending = false;
        self.discovery.walk = None;
        self.discovery.manual = false;
        self.discovery.deadline = None;
    }

    /// A shared inventory retirement, including ones unrelated to Updates.
    pub fn invalidate_inventory(&mut self) {
        if self.generation.is_some() && self.discovery.watch != Watch::Refused {
            self.discovery.invalidate();
        }
    }

    /// A press joins an existing walk without moving its deadline. During
    /// a watch gap it can join a baseline read but cannot start new work.
    pub fn request(&mut self, now: Instant) {
        self.expire(now);
        let work = &mut self.discovery;
        if work.walk.is_none()
            && (work.watch == Watch::Live || work.read.as_ref().is_some_and(|read| read.baseline))
        {
            work.manual = true;
        }
    }

    /// A check the person asked for is queued or waiting for the inventory
    /// that confirms its result.
    pub fn manual_check_pending(&self) -> bool {
        self.discovery.manual || self.discovery.walk.is_some()
    }

    fn ticket(&mut self) -> Ticket {
        self.serial += 1;
        Ticket(self.serial)
    }

    fn expire(&mut self, now: Instant) {
        let work = &mut self.discovery;
        if work.deadline.is_some() && check_due(work.deadline, now) {
            work.deadline = None;
            if work.walk.take().is_some() {
                work.lose_verification();
            }
            work.invalidate();
        }
    }

    /// A shared inventory read started by the driver for another reason can
    /// cover discovery too. Call at issue, never on reply. Do not tag an
    /// `Action::Read` again; it is already tracked.
    pub fn tag_inventory_read(&mut self, now: Instant) -> Option<Ticket> {
        self.expire(now);
        if self.discovery.watch != Watch::Live || self.discovery.read.is_some() {
            return None;
        }
        let ticket = self.ticket();
        self.discovery.read_pending = false;
        self.discovery.read = Some(Read {
            ticket,
            invalidated: false,
            baseline: self.discovery.wants_check(),
        });
        Some(ticket)
    }

    /// Issues at most one logical request. The caller must actually start
    /// the returned action, and report occupancy until its transport drains.
    pub fn poll(&mut self, now: Instant, transport: Transport) -> Option<Action> {
        self.expire(now);
        let work = &self.discovery;
        if work.watch != Watch::Live || work.read.is_some() || transport.inventory_busy {
            return None;
        }
        let due = work.wants_check();
        let baseline = work.baseline();
        if work.read_pending || (due && baseline.is_none()) {
            return self.tag_inventory_read(now).map(Action::Read);
        }
        if !due || transport.check_busy {
            return None;
        }
        let baseline = baseline?;
        let ticket = self.ticket();
        self.discovery.walk = Some(Walk {
            ticket,
            baseline,
            receipt: None,
        });
        self.discovery.manual = false;
        self.discovery.deadline = Some(next_check(now));
        Some(Action::Check(ticket))
    }

    /// Applying a check receipt always invalidates earlier inventory reads,
    /// including one that already showed a timestamp newer than the baseline.
    pub fn check_answered(&mut self, ticket: Ticket, reply: CheckReply, now: Instant) -> bool {
        self.expire(now);
        let work = &mut self.discovery;
        let Some(walk) = work
            .walk
            .as_mut()
            .filter(|walk| walk.ticket == ticket && walk.receipt.is_none())
        else {
            return false;
        };
        let receipt = match reply {
            CheckReply::Started => Some(Receipt::Started),
            CheckReply::Running { started_at_ms } => Some(Receipt::Running(started_at_ms)),
            CheckReply::Recent { checked_at_ms } => Some(Receipt::Recent(checked_at_ms)),
            CheckReply::Denied
            | CheckReply::NotOffered
            | CheckReply::Failed
            | CheckReply::Malformed => None,
        };
        walk.receipt = receipt;
        work.invalidate();
        if receipt.is_some() {
            work.denied = false;
        } else {
            work.lose_verification();
            if matches!(reply, CheckReply::Denied | CheckReply::NotOffered) {
                work.walk = None;
                work.denied = true;
                work.deadline = None;
            } else {
                work.end_check();
            }
        }
        true
    }

    /// `None` means the inventory read failed, not that its report was absent.
    /// Only an accepted snapshot replaces the driver's rows and their stamp.
    pub fn inventory_answered(
        &mut self,
        ticket: Ticket,
        status: Option<Status>,
        now: Instant,
    ) -> ReadDisposition {
        self.expire(now);
        let work = &mut self.discovery;
        if work.read.as_ref().is_none_or(|read| read.ticket != ticket) {
            return ReadDisposition::Discarded;
        }
        let read = work.read.take().expect("matching read is present");
        if read.invalidated || work.watch != Watch::Live {
            return ReadDisposition::Discarded;
        }
        let Some(status) = status else {
            work.fresh = false;
            if work
                .walk
                .as_ref()
                .is_some_and(|walk| walk.receipt.is_some())
            {
                work.lose_verification();
                work.end_check();
            } else if work.wants_check() {
                work.end_check();
            }
            // Retry the local read only. A failed read is not permission to
            // start another registry check.
            if work.walk.is_none() {
                work.deadline = Some(next_check(now));
            }
            return ReadDisposition::Failed;
        };
        let previous = work.observation.and_then(timestamp);
        work.accept(status);
        if work
            .walk
            .as_ref()
            .is_some_and(|walk| walk.verified_by(status))
        {
            work.end_check();
            work.verification = Verification::Verified;
        } else if work.walk.is_none() {
            work.deadline = None;
            if status == Status::Invalid {
                work.manual = false;
                work.deadline = Some(next_check(now));
            } else if let Some(checked) = timestamp(status)
                && work.continuity
                && (work.verification == Verification::Never
                    || previous.is_none_or(|old| checked > old))
            {
                // A service report stands on its own at startup. After a
                // failed refresh, the old report cannot prove a new check.
                work.verification = Verification::Verified;
            }
        }
        ReadDisposition::Accepted {
            choices_current: self.choices_current(),
        }
    }

    /// Retained rows remain display-only until a fresh read validates them.
    pub fn choices_current(&self) -> bool {
        let work = &self.discovery;
        work.watch == Watch::Live && work.fresh && work.continuity
    }

    pub fn section(&self) -> Section {
        let work = &self.discovery;
        if work.denied {
            Section::Unavailable
        } else if work.walk.is_some() {
            Section::Checking
        } else if work.watch != Watch::Live {
            Section::Unavailable
        } else if work.read_pending || (!work.fresh && work.read.is_some()) || work.wants_check() {
            Section::Checking
        } else if work.verification == Verification::Verified && self.choices_current() {
            match work.observation {
                Some(Status::Reported {
                    checked_at_ms,
                    complete: true,
                }) => Section::Current { checked_at_ms },
                Some(Status::Reported {
                    checked_at_ms,
                    complete: false,
                }) => Section::Incomplete { checked_at_ms },
                _ => Section::Unavailable,
            }
        } else {
            Section::Unavailable
        }
    }

    /// Poll first. An elapsed deadline blocked on transport or a watch
    /// cursor needs their next event, not another immediate wake.
    pub fn wake_at(&self, now: Instant) -> Option<Instant> {
        self.discovery.deadline.filter(|deadline| *deadline > now)
    }
}

#[cfg(test)]
mod tests;
