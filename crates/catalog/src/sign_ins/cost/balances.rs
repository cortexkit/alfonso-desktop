use std::sync::Arc;

use super::identity::{Identity, base_key, metered_allowance};
use super::{CalendarRevision, Demand};
use crate::wire::Request;
use crate::wire::allowance::{self, Balance, Failure, Left};
use crate::wire::connectors::{Connector, cost::Allowance};

const REFRESH_MS: u64 = 30_000;

#[derive(Debug, Default, PartialEq, Eq)]
pub enum BalanceState {
    #[default]
    Pending,
    Active {
        used: String,
        left: String,
        computers_missing: Vec<String>,
    },
    UnitNotBilled,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum BalanceWork {
    Read(ReadTicket),
    Deadline(u64),
    None,
}

#[derive(Debug)]
pub struct ReadTicket {
    issuer: Arc<()>,
    serial: u64,
    key: String,
}

impl PartialEq for ReadTicket {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial && Arc::ptr_eq(&self.issuer, &other.issuer)
    }
}

impl Eq for ReadTicket {}

impl ReadTicket {
    pub fn credential_key(&self) -> &str {
        &self.key
    }

    /// Build the one-credential read without sending it.
    pub fn request(&self) -> Request {
        allowance::left_request(&[self.credential_key()]).expect("ticket has a nonblank key")
    }
}

#[derive(Default)]
pub(super) struct Balances {
    subject: Option<ReadSubject>,
    state: BalanceState,
    read: Read,
    // A serial is unique only within its issuer. A ticket keeps that issuer's
    // identity alive even if the coordinator itself has been dropped.
    issuer: Arc<()>,
    last_serial: u64,
}

#[derive(PartialEq, Eq)]
struct ReadSubject {
    identity: Identity,
    calendar_revision: CalendarRevision,
}

#[derive(Default)]
enum Read {
    #[default]
    Idle,
    Live {
        serial: u64,
        invalidated: bool,
    },
    WaitingSince(u64),
}

impl Balances {
    pub(super) fn retire(&mut self) {
        self.subject = None;
        self.state = BalanceState::Pending;
        self.read = Read::Idle;
    }

    pub(super) fn state(&self) -> &BalanceState {
        &self.state
    }

    pub(super) fn state_for(&self, row: &Connector) -> &BalanceState {
        // A draw can follow an expansion before the next demand poll. Never
        // show the former key's figures on the newly opened row.
        if self
            .subject
            .as_ref()
            .is_some_and(|s| s.identity == Identity::of(row))
        {
            &self.state
        } else {
            &BalanceState::Pending
        }
    }

    pub(super) fn configured_allowance(&self) -> Option<&Allowance> {
        self.subject.as_ref()?.identity.allowance()
    }

    pub(super) fn read_is_live(&self, ticket: &ReadTicket) -> bool {
        matches!(self.read, Read::Live { serial, .. } if serial == ticket.serial)
            && Arc::ptr_eq(&self.issuer, &ticket.issuer)
    }

    pub(super) fn accept_inventory(
        &mut self,
        rows: &[Connector],
        demand: Demand<'_>,
    ) -> BalanceWork {
        self.update_subject(rows, demand);
        self.work(demand.now)
    }

    pub(super) fn poll(
        &mut self,
        rows: &[Connector],
        demand: Demand<'_>,
        external_invalidation: bool,
    ) -> BalanceWork {
        // The coordinator already verified the snapshot is still the accepted
        // delivery. Only a new selection or calendar revision needs a lookup.
        if !self.subject.as_ref().is_some_and(|subject| {
            demand.expanded_key == Some(subject.identity.key.as_str())
                && demand.calendar_revision == subject.calendar_revision
        }) {
            self.update_subject(rows, demand);
        }
        if external_invalidation && self.subject.is_some() {
            self.invalidate();
        }
        self.work(demand.now)
    }

    pub(super) fn invalidate_key(&mut self, key: &str) -> bool {
        if self.subject.as_ref().is_some_and(|s| s.identity.key == key) {
            self.invalidate();
            true
        } else {
            false
        }
    }

    fn invalidate(&mut self) {
        self.state = BalanceState::Pending;
        match &mut self.read {
            Read::Live { invalidated, .. } => *invalidated = true,
            _ => self.read = Read::Idle,
        }
    }

    fn update_subject(&mut self, rows: &[Connector], demand: Demand<'_>) {
        let subject = demand
            .expanded_key
            .and_then(|key| base_key(rows, key))
            .filter(|row| metered_allowance(&row.cost).is_some())
            .map(|row| ReadSubject {
                identity: Identity::of(row),
                calendar_revision: demand.calendar_revision,
            });
        if self.subject != subject {
            self.retire();
            self.subject = subject;
        }
    }

    pub(super) fn work(&mut self, now: u64) -> BalanceWork {
        let Some(subject) = &self.subject else {
            return BalanceWork::None;
        };
        match self.read {
            Read::Live { .. } => return BalanceWork::None,
            Read::WaitingSince(finished) => {
                // If the deadline exceeds the clock's range, it cannot become due.
                let Some(deadline) = finished.checked_add(REFRESH_MS) else {
                    return BalanceWork::None;
                };
                if now < deadline {
                    return BalanceWork::Deadline(deadline);
                }
            }
            Read::Idle => {}
        }
        let serial = self
            .last_serial
            .checked_add(1)
            .expect("balance tickets exhausted");
        self.last_serial = serial;
        self.read = Read::Live {
            serial,
            invalidated: false,
        };
        BalanceWork::Read(ReadTicket {
            issuer: Arc::clone(&self.issuer),
            serial,
            key: subject.identity.key.clone(),
        })
    }

    pub(super) fn complete(
        &mut self,
        ticket: &ReadTicket,
        now: u64,
        reply: Result<Left, Failure>,
        month: &str,
        time_zone: &str,
    ) -> BalanceWork {
        self.finish(ticket, now, |configured| {
            let Ok(mut report) = reply else {
                return BalanceState::Unavailable;
            };
            if report.month != month || report.time_zone != time_zone || report.keys.len() != 1 {
                return BalanceState::Unavailable;
            }
            let Some(key) = report.keys.remove(ticket.credential_key()) else {
                return BalanceState::Unavailable;
            };
            match key.balance {
                Balance::Active {
                    allowance,
                    used,
                    left,
                } if &allowance == configured => BalanceState::Active {
                    used,
                    left,
                    computers_missing: key.computers_missing,
                },
                Balance::UnitNotBilled { allowance } if &allowance == configured => {
                    BalanceState::UnitNotBilled
                }
                _ => BalanceState::Unavailable,
            }
        })
    }

    pub(super) fn abandon(&mut self, ticket: &ReadTicket, now: u64) -> BalanceWork {
        self.finish(ticket, now, |_| BalanceState::Unavailable)
    }

    fn finish(
        &mut self,
        ticket: &ReadTicket,
        now: u64,
        exposed: impl FnOnce(&Allowance) -> BalanceState,
    ) -> BalanceWork {
        if !self.read_is_live(ticket) {
            return BalanceWork::None;
        }
        if matches!(
            self.read,
            Read::Live {
                invalidated: true,
                ..
            }
        ) {
            self.read = Read::Idle;
        } else {
            let configured = self
                .configured_allowance()
                .expect("live read has an allowance");
            self.state = exposed(configured);
            self.read = Read::WaitingSince(now);
        }
        self.work(now)
    }
}
