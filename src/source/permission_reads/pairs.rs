//! Which computer and Fonso pairs an email rule's save holds, and the read
//! each computer owes after a save's reply or its loss.
//!
//! A save of an email rule reserves its computer and Fonso before the
//! request can leave ([`PairTicket`]). While the pair is reserved no other
//! save for it may go, from any window. A save that never left releases it
//! at once. Any other end, a reply or a loss, leaves the pair reserved until
//! that computer's permissions have been read whole again by a read begun
//! after that end, one that says Plexus answered with its whole list of
//! grants ([`Debt`]). Nothing here sends the save again, or takes a row that
//! looks like it for its success.

use std::collections::BTreeMap;
use std::time::Instant;

use alfonso_core::wire::permissions::{InventoryRead, ListReply, REREAD};

use crate::shown::Shown;
use crate::source::Data;

impl Data {
    /// Reserves `agent` on `at` for one email rule save, at the first
    /// moment its request could leave. None while another save holds the
    /// pair, from this window or any other: that press is dropped, never
    /// queued. The pair's epoch moves on ([`Self::email_pair_epoch`]), so
    /// every other press held for it can tell it must be made again.
    pub(crate) fn reserve_email_pair(
        &mut self,
        at: PermissionsAt,
        agent: &str,
    ) -> Option<PairTicket> {
        self.permission_reads.pairs.reserve(at, agent)
    }

    /// Whether a save holds `agent` on `at`: one whose request may still
    /// leave or hasn't answered, or one whose computer hasn't been read
    /// back since.
    pub(crate) fn email_pair_reserved(&self, at: &PermissionsAt, agent: &str) -> bool {
        self.permission_reads.pairs.reserved(at, agent)
    }

    /// How many times `agent` on `at` has been reserved.
    pub(crate) fn email_pair_epoch(&self, at: &PermissionsAt, agent: &str) -> u64 {
        self.permission_reads.pairs.epoch(at, agent)
    }

    /// The save holding `ticket` ended. `owes_read` is false only for a
    /// request known never to have left: it releases the pair and owes
    /// nothing. Any other end, a confirmation, a refusal, an answer this
    /// app can't confirm or a loss, makes the computer's schedule read the
    /// whole list again ([`Self::force_permission_read`] with `whole`),
    /// even with no pane or dialog open, and holds the pair until a read
    /// begun after now brings the whole list with Plexus's grants.
    pub(crate) fn email_add_settled(&mut self, ticket: PairTicket, owes_read: bool) {
        let at = ticket.at.clone();
        self.permission_reads.pairs.settle(ticket, owes_read);
        if !owes_read {
            return;
        }
        match at {
            PermissionsAt::Here => {
                self.force_permission_read(true);
                let sequence = Shown::peek(&self.permissions).read_sequence();
                self.permission_reads.debt = Some(Debt::from(sequence));
            }
            PermissionsAt::Paired(machine) => self.permission_reads.paired.owe(&machine),
        }
    }

    /// The earliest time after `now` at which a computer's owed read, held
    /// back after a read that didn't pay, may go again; none when no wait
    /// ends later than `now`. A wait that has already ended is passed over
    /// before the earliest is taken: its computer may be offline, or have a
    /// read on its way, and must not hide another computer's wait.
    pub(super) fn owed_read_wake(&self, now: Instant) -> Option<Instant> {
        let reads = &self.permission_reads;
        reads
            .debt
            .iter()
            .chain(reads.paired.debts())
            .filter_map(Debt::next)
            .filter(|at| *at > now)
            .min()
    }
}

/// Whose permissions a schedule reads: this computer's own, over the app's
/// connection, or a paired computer's, by its machine id, over that
/// computer's own link.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum PermissionsAt {
    Here,
    Paired(String),
}

/// The reservation of one computer and Fonso for one save. It is used up
/// by [`super::super::Data::email_add_settled`], once.
#[must_use = "a reservation is released only when its save settles"]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PairTicket {
    at: PermissionsAt,
    agent: String,
    number: u64,
}

impl PairTicket {
    pub(crate) fn at(&self) -> &PermissionsAt {
        &self.at
    }

    pub(crate) fn agent(&self) -> &str {
        &self.agent
    }
}

/// How a pair is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    /// A save holding the ticket with this number may still leave, or has
    /// and hasn't settled.
    Reserved(u64),
    /// Its save settled in a way the computer's permissions must show: the
    /// pair is held until that computer's debt is paid.
    Owed,
}

/// Every reserved pair, and how many times each pair has been reserved.
#[derive(Default)]
pub(crate) struct Pairs {
    issued: u64,
    held: BTreeMap<(PermissionsAt, String), Hold>,
    epochs: BTreeMap<(PermissionsAt, String), u64>,
}

impl Pairs {
    /// Reserves `agent` on `at` for one save, unless a save already holds
    /// it.
    pub(super) fn reserve(&mut self, at: PermissionsAt, agent: &str) -> Option<PairTicket> {
        let key = (at, agent.to_owned());
        if self.held.contains_key(&key) {
            return None;
        }
        self.issued += 1;
        let number = self.issued;
        self.held.insert(key.clone(), Hold::Reserved(number));
        *self.epochs.entry(key.clone()).or_default() += 1;
        let (at, agent) = key;
        Some(PairTicket { at, agent, number })
    }

    pub(super) fn reserved(&self, at: &PermissionsAt, agent: &str) -> bool {
        self.held.contains_key(&(at.clone(), agent.to_owned()))
    }

    /// Moves on each time the pair is reserved, so a press held for the
    /// pair before can tell that another save took it since.
    pub(super) fn epoch(&self, at: &PermissionsAt, agent: &str) -> u64 {
        self.epochs
            .get(&(at.clone(), agent.to_owned()))
            .copied()
            .unwrap_or_default()
    }

    /// The save holding `ticket` ended. One that never left releases the
    /// pair, unless something else already holds it. Any other end holds
    /// it until its computer's debt is paid: even a ticket that no longer
    /// holds its pair, as a save that may have reached the computer must be
    /// read back there.
    pub(super) fn settle(&mut self, ticket: PairTicket, owes_read: bool) {
        let key = (ticket.at, ticket.agent);
        let holds = self.held.get(&key) == Some(&Hold::Reserved(ticket.number));
        if owes_read {
            self.held.insert(key, Hold::Owed);
        } else if holds {
            self.held.remove(&key);
        }
    }

    /// `at` was read whole after every save on it that settled: each pair
    /// held for those saves is released. A save still unsettled keeps its
    /// own pair.
    pub(super) fn discharge(&mut self, at: &PermissionsAt) {
        self.held
            .retain(|(held, _), hold| held != at || *hold != Hold::Owed);
    }
}

/// The read a computer owes after a save's reply or its loss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Debt {
    /// The number of the computer's last read begun when the latest save
    /// settled. Only a read numbered above it was begun after, and can pay.
    after: u64,
    /// When the owed read may start again after one that didn't pay; none
    /// for as soon as no read is on its way.
    next: Option<Instant>,
}

impl Debt {
    /// A debt owed from now, when the computer's last read begun is
    /// numbered `sequence`.
    pub(super) fn from(sequence: u64) -> Self {
        Self {
            after: sequence,
            next: None,
        }
    }

    /// Whether the owed read must still wait at `now`.
    pub(super) fn held_back(&self, now: Instant) -> bool {
        self.next.is_some_and(|at| now < at)
    }

    /// When the owed read may start again, if it waits.
    pub(super) fn next(&self) -> Option<Instant> {
        self.next
    }

    /// Takes in the end of read `sequence` at `now`, `covered` when it
    /// brought the whole list with Plexus's grants. Says whether it paid.
    /// A read begun before the latest save settled changes nothing; any
    /// other that didn't pay lets the owed read go again only after
    /// [`REREAD`], so a computer that keeps answering that way starts no
    /// loop.
    pub(super) fn landed(&mut self, sequence: u64, covered: bool, now: Instant) -> bool {
        if sequence <= self.after {
            return false;
        }
        if covered {
            return true;
        }
        self.next = Some(now + REREAD);
        false
    }
}

/// Whether `reply` is the whole list with Plexus's answer in it: Plexus
/// answered `ok` with an array of grants, even an empty one.
pub(super) fn covers(reply: &Result<ListReply, String>) -> bool {
    matches!(
        reply,
        Ok(ListReply {
            read: InventoryRead::Full(_),
            plexus_covered: true,
            ..
        })
    )
}
