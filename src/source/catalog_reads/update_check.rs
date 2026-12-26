//! Drives the local service's check using the shared installed inventory.
//! The schedule owns logical tickets; retiring one does not free its call slot.

use std::time::Instant;

use alfonso_core::panes::catalog::update::service::{
    Coverage, DiscoveryStamp, Freshness, Projection,
};
use alfonso_core::panes::catalog::update_schedule::{ReadDisposition, Schedule, Section, Ticket};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::kinds::{self, Answer, Installed};
use alfonso_core::wire::projects::review::{self, InstalledList};
use alfonso_core::wire::projects::update_check::{self, CheckReply, Snapshot};
use subc_client_rs::CallError;

#[derive(Default)]
pub(super) struct Driver {
    pub(super) epoch: Option<u64>,
    pub(super) schedule: Schedule,
    pub(super) check_out: Option<Ticket>,
    generation: u64,
    accepted_read: u64,
    projection: Option<Projection>,
    projection_current: bool,
    /// The last projection whose offers were current, as it was read then.
    /// It stays drawn while the offers are read again, which happens with
    /// every check and every change to what is installed.
    drawn: Option<Projection>,
    polled_at: Option<Instant>,
    /// The offers a test or a picture shows in place of the service's, as
    /// neither runs the service's check. The live check never reads or
    /// writes it.
    stand_in: Option<Projection>,
}

impl Driver {
    pub(super) fn set_epoch(&mut self, epoch: Option<u64>) -> bool {
        self.epoch = epoch;
        if self.schedule.set_epoch(epoch) {
            self.retire();
            true
        } else {
            false
        }
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    fn retire(&mut self) {
        self.generation += 1;
        self.accepted_read = 0;
        self.projection = None;
        self.projection_current = false;
    }

    pub(super) fn resync(&mut self, incarnation: &str) {
        if self.schedule.watch_resync(incarnation) {
            self.retire();
        } else {
            self.stale();
        }
    }

    pub(super) fn stale(&mut self) {
        if std::mem::take(&mut self.projection_current)
            && let Some(projection) = &mut self.projection
        {
            projection.invalidate();
        }
    }

    pub(super) fn invalidate_inventory(&mut self) {
        self.schedule.invalidate_inventory();
        self.stale();
    }

    pub(super) fn check_answered(&mut self, reply: CheckReply, now: Instant) {
        if let Some(ticket) = self.check_out.take()
            && self.schedule.check_answered(ticket, reply, now)
        {
            self.stale();
        }
    }

    /// Settles a ticketed read and says how: the caller also hands an
    /// accepted or failed read's automatic updates switch to its own state.
    pub(super) fn inventory_answered(
        &mut self,
        ticket: Ticket,
        snapshot: Option<Snapshot>,
        connection: u64,
        now: Instant,
    ) -> ReadDisposition {
        let disposition =
            self.schedule
                .inventory_answered(ticket, snapshot.as_ref().map(|one| one.status), now);
        match disposition {
            ReadDisposition::Discarded => {}
            ReadDisposition::Failed => self.stale(),
            ReadDisposition::Accepted { choices_current } => {
                self.accepted_read += 1;
                let stamp = DiscoveryStamp {
                    generation: self.generation,
                    // This is the local connection that supplied the rows, not a
                    // computer label or an identity from the public catalog.
                    target: format!("local:{connection}"),
                    accepted_read: self.accepted_read,
                };
                let freshness = if choices_current {
                    Freshness::Current
                } else {
                    Freshness::Unverified
                };
                self.projection = snapshot.map(|one| Projection::from_read(one, stamp, freshness));
                self.projection_current = choices_current;
                self.draw_current(self.projection.clone());
            }
        }
        disposition
    }

    pub(super) fn projection(&self) -> Option<&Projection> {
        self.projection.as_ref()
    }

    /// Remembers `projection` as the one to draw, if its offers are current.
    pub(super) fn draw_current(&mut self, projection: Option<Projection>) {
        if let Some(projection) = projection
            && projection.coverage() != Coverage::Unknown
        {
            self.drawn = Some(projection);
        }
    }

    pub(super) fn drawn(&self) -> Option<&Projection> {
        self.drawn.as_ref()
    }

    pub(super) fn stand_in(&self) -> Option<&Projection> {
        self.stand_in.as_ref()
    }

    pub(super) fn stand_in_mut(&mut self) -> &mut Option<Projection> {
        &mut self.stand_in
    }

    pub(super) fn after_poll(&mut self, now: Instant) {
        self.polled_at = Some(now);
        if !self.schedule.choices_current() {
            self.stale();
        }
    }

    pub(super) fn section(&self) -> Section {
        self.polled_at
            .map_or(Section::Unavailable, |now| self.schedule.section(now))
    }
}

pub(crate) struct Inventory {
    pub(super) answer: Answer<Vec<Installed>>,
    pub(super) readiness: Option<Result<InstalledList, review::Failure>>,
    pub(super) snapshot: Option<Snapshot>,
}

impl Inventory {
    pub(super) fn decode(result: Result<Vec<u8>, CallError>, discovery: bool) -> Self {
        let readiness = result.as_ref().ok().map(|bytes| review::readiness(bytes));
        let mut snapshot = None;
        let answer = kinds::answer(Op::CatalogInstalled, result, |bytes| {
            if !discovery {
                return kinds::installed_reply(bytes);
            }
            let decoded = update_check::installed_reply(bytes)?;
            let list = decoded
                .rows
                .iter()
                .filter_map(|row| row.installed.clone())
                .collect();
            snapshot = Some(decoded);
            Ok(list)
        });
        Self {
            answer,
            readiness,
            snapshot,
        }
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
