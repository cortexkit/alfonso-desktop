//! What the app remembers about removals of shared permissions between
//! reads. A shared permission is one grant the person approved for several
//! of their computers; removing it asks each of those computers to drop it,
//! and the list read afterwards says, computer by computer, how far that
//! went. A row can leave the list, or the list can stop answering, before
//! every computer confirmed, so the app keeps its own record of each
//! removal it sent or saw until the list confirms it.
//!
//! One record set serves the whole app, whatever window shows the list:
//! a window keeps only its own focus, open rows and selection, and closing
//! one never drops a record. Records live for the session, in memory.
//!
//! A row is named by its identity (module, provider id, approved grant id,
//! record digest and row key); a row of the same module and id with any
//! other identity is a replacement, which inherits nothing.

use std::collections::{BTreeMap, BTreeSet};

use crate::wire::permissions::{
    CHECK_NOT_COMPLETED, Grant, Identity, Inventory, Progress, Record, Removal, RemovalScope,
    Removing, Scoped, ScopedRefusal,
};

use super::computers::REVOKE_PENDING;

/// What a row whose removal may not have happened says: the reply was
/// lost or unreadable, or the row left the list before it was confirmed.
pub const NOT_CONFIRMED: &str =
    "Removal hasn\u{2019}t been confirmed. This permission may still be in effect.";

/// What a row says when the reviewed permission changed before it was
/// removed, and what an open review says once anything it showed changed.
pub const CHANGED: &str = "This permission changed. Review it again.";

/// The removals the app sent or saw, and what blocks a new one.
#[derive(Clone, Debug, Default)]
pub struct Removals {
    operations: Vec<Operation>,
    /// Rows carrying the legacy `revoke_pending` marker: the service reports
    /// a removal it hasn't finished, for no stated scope.
    marked: Vec<Marked>,
    /// Sends whose reply was lost or couldn't be read.
    unconfirmed: Vec<Unconfirmed>,
    /// Sends pressed and not yet answered, each with the computers reviewed.
    sending: Vec<Reserved>,
    /// Sends the service refused as `row_changed`, each waiting for a whole
    /// read that shows the row as it is now.
    changed: Vec<Changed>,
    /// Every identity whose removal on all its computers completed this
    /// session. A removal never comes undone, so the same identity is never
    /// offered for removal again, and a late reply or a gap in the list
    /// can't make it pending again.
    completed: BTreeMap<Identity, Completion>,
    /// Every identity whose removal on all its computers the list reported
    /// as failed this session, with no record read for it. The computer
    /// whose service answered the list removed the grant, or found it gone,
    /// and no other computer's removal can be confirmed. It is kept apart
    /// from `completed`, as it is no success: it only ends the removal, so
    /// nothing waits on it, no notice follows its row out of the list, and
    /// the same identity is never offered for removal again. A record read
    /// for the identity, before the failure or after it, wins over it.
    failed: BTreeSet<Identity>,
    /// The sentence each row shows for the last send's reply.
    messages: BTreeMap<Identity, Message>,
}

/// A removal everywhere that every computer confirmed. Only what proves it
/// is kept: the removal's record and the computers that confirmed it, never
/// the row or the answers' times.
#[derive(Clone, Debug)]
struct Completion {
    record: Option<Record>,
    machines: BTreeSet<String>,
}

/// One removal of one identity, for one removal scope.
#[derive(Clone, Debug)]
struct Operation {
    identity: Identity,
    scope: RemovalScope,
    /// The computers it is for, fixed when it began: every computer of the
    /// grant for a removal everywhere, or the one computer this app runs on
    /// for a local one (none when no single computer was marked as this one).
    frozen: BTreeSet<String>,
    /// Each computer's answer to a removal everywhere, across reads.
    progress: Progress,
    /// The local removal was proven by the list, or every computer
    /// confirmed the removal everywhere.
    resolved: bool,
    /// The service took the send: a new review waits for a whole read
    /// begun after the read numbered this one.
    awaiting: Option<u64>,
    /// The row as it was when the removal began, for its notice.
    row: Grant,
}

#[derive(Clone, Debug)]
struct Marked {
    identity: Identity,
    row: Grant,
}

#[derive(Clone, Debug)]
struct Unconfirmed {
    identity: Identity,
    scope: RemovalScope,
    frozen: BTreeSet<String>,
    /// The number of the last read begun when the loss was taken in.
    after: u64,
    /// A whole read begun after the loss listed the same row with no
    /// removal: a new review may open, though the outcome stays unknown.
    settled: bool,
    row: Grant,
}

#[derive(Clone, Debug)]
struct Reserved {
    identity: Identity,
    scope: RemovalScope,
    frozen: BTreeSet<String>,
    row: Grant,
}

#[derive(Clone, Debug)]
struct Changed {
    identity: Identity,
    after: u64,
}

/// The sentence a row shows about the last send for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// The service took it; the list hasn't confirmed every computer.
    Accepted,
    /// The reply was lost, unreadable or unknown.
    Unconfirmed,
    Refused(ScopedRefusal),
}

impl Message {
    /// What the row says, never a raw code.
    pub fn words(self) -> &'static str {
        match self {
            Self::Accepted => REVOKE_PENDING,
            Self::Unconfirmed => NOT_CONFIRMED,
            Self::Refused(refusal) => match refusal {
                ScopedRefusal::RowChanged => CHANGED,
                ScopedRefusal::ScopeUnsupported => {
                    "This service can\u{2019}t remove the permission for the selected computers."
                }
                ScopedRefusal::PermissionsUnavailable => {
                    "Permissions aren\u{2019}t available right now."
                }
                ScopedRefusal::GrantIdRequired => "This permission needs a new review.",
                ScopedRefusal::NotAProvider => "That module no longer holds permissions.",
                ScopedRefusal::CheckNotCompleted => CHECK_NOT_COMPLETED,
                ScopedRefusal::Other => "The service refused to remove this permission.",
            },
        }
    }
}

/// What a row says while its send waits for a reply.
pub const SENDING: &str = "Revoking\u{2026}";

/// Whether a record bound to `held` may take a read naming `read`: one
/// with no record yet takes any, and a record binds once.
pub(super) fn same_record(held: Option<&Record>, read: Option<&Record>) -> bool {
    match (held, read) {
        (Some(held), Some(read)) => held == read,
        _ => true,
    }
}

impl Removals {
    /// The person pressed the review's red button to remove `grant` from
    /// `frozen`, the computers the review named for `scope`. The set is
    /// reserved now, so a read that shows the removal before the reply
    /// binds to it.
    pub fn press(&mut self, grant: &Grant, scope: RemovalScope, frozen: BTreeSet<String>) {
        let Some(identity) = grant.identity() else {
            return;
        };
        self.sending
            .retain(|reserved| reserved.identity != identity);
        self.messages.remove(&identity);
        self.sending.push(Reserved {
            identity,
            scope,
            frozen,
            row: grant.clone(),
        });
    }

    /// Takes in what the send for `identity` came to. `read` is the number
    /// of the last list read begun ([`Permissions::read_sequence`]) when the
    /// reply, or its loss, was taken in: only a whole read begun after it
    /// can lift what the reply blocks. A refusal keeps nothing but its
    /// sentence, except that `row_changed` waits for such a read.
    ///
    /// [`Permissions::read_sequence`]: crate::wire::permissions::Permissions::read_sequence
    pub fn answer(&mut self, identity: &Identity, outcome: Scoped, read: u64) {
        let reserved = self
            .sending
            .iter()
            .position(|reserved| reserved.identity == *identity)
            .map(|at| self.sending.remove(at));
        // The list already reported this removal as failed, as a read that
        // was on its way during the send can: the reply joins that end,
        // starting nothing pending and needing no sentence.
        if self.failed.contains(identity) {
            self.messages.remove(identity);
            return;
        }
        // Every computer the send was for already confirmed a removal
        // everywhere of this identity: whatever the reply says, it starts
        // nothing pending and needs no sentence.
        if reserved
            .as_ref()
            .is_some_and(|reserved| self.covered(identity, &reserved.frozen))
        {
            self.messages.remove(identity);
            return;
        }
        let message = match outcome {
            Scoped::Accepted(_) | Scoped::Unknown => {
                let Some(reserved) = reserved else {
                    return;
                };
                // A read during the send may have shown the removal already;
                // the reply then joins that removal, never starting another
                // or undoing what it holds.
                if let Some(operation) = self.operation_mut(identity, reserved.scope) {
                    operation.awaiting = Some(read);
                    if operation.resolved {
                        return;
                    }
                    if outcome == Scoped::Unknown {
                        return;
                    }
                    Message::Accepted
                } else if matches!(outcome, Scoped::Accepted(_)) {
                    self.operations.push(Operation {
                        identity: reserved.identity,
                        scope: reserved.scope,
                        frozen: reserved.frozen,
                        progress: Progress::default(),
                        resolved: false,
                        awaiting: Some(read),
                        row: reserved.row,
                    });
                    Message::Accepted
                } else {
                    self.unconfirmed.push(Unconfirmed {
                        identity: reserved.identity,
                        scope: reserved.scope,
                        frozen: reserved.frozen,
                        after: read,
                        settled: false,
                        row: reserved.row,
                    });
                    Message::Unconfirmed
                }
            }
            Scoped::Refused(refusal) => {
                if refusal == ScopedRefusal::RowChanged {
                    self.changed.push(Changed {
                        identity: identity.clone(),
                        after: read,
                    });
                }
                Message::Refused(refusal)
            }
        };
        self.messages.insert(identity.clone(), message);
    }

    /// Takes in a whole list read, numbered `sequence`
    /// ([`Permissions::read_sequence`] when it was begun). Only a read whose
    /// body was decoded in full counts; a failed read, or one that said
    /// nothing changed, changes nothing here.
    ///
    /// [`Permissions::read_sequence`]: crate::wire::permissions::Permissions::read_sequence
    pub fn read(&mut self, inventory: &Inventory, sequence: u64) {
        let listed: BTreeMap<Identity, &Grant> = inventory
            .grants
            .iter()
            .filter_map(|grant| Some((grant.identity()?, grant)))
            .collect();
        for operation in &mut self.operations {
            if operation.awaiting.is_some_and(|after| sequence > after)
                && (!inventory.catalog_incomplete || listed.contains_key(&operation.identity))
            {
                operation.awaiting = None;
            }
        }
        // A changed row may be reviewed again once a read begun after the
        // refusal lists its module completely.
        self.changed.retain(|changed| {
            sequence <= changed.after
                || (inventory.catalog_incomplete && !listed.contains_key(&changed.identity))
                || inventory
                    .missing
                    .iter()
                    .any(|missing| missing.module == changed.identity.module)
        });
        for (identity, grant) in &listed {
            // A row that couldn't be read completely says nothing reliable
            // about its removal.
            if grant
                .shared
                .as_ref()
                .is_none_or(|shared| shared.flaw.is_some())
            {
                continue;
            }
            match grant.removing() {
                Some(Removing::AllComputers(removal)) => {
                    if removal.record.is_some() {
                        // A record names a real removal, which wins over
                        // a failure read before it.
                        self.failed.remove(identity);
                    } else if self.failed.contains(identity) {
                        // A read without a record, such as one that left
                        // the service before the failure, can't undo it.
                        continue;
                    }
                    self.everywhere(identity, grant, removal);
                }
                Some(Removing::Failed) => self.failure(identity),
                Some(Removing::ThisComputer(local)) => self.here(identity, grant, local),
                Some(Removing::Unscoped) => {
                    if !self
                        .marked
                        .iter()
                        .any(|marked| marked.identity == *identity)
                    {
                        self.marked.push(Marked {
                            identity: identity.clone(),
                            row: (*grant).clone(),
                        });
                    }
                }
                Some(Removing::None) | None => {
                    // Only a whole read of the same row with neither the
                    // marker nor a removal clears the marker.
                    self.marked.retain(|marked| marked.identity != *identity);
                }
            }
        }
        let operations = &self.operations;
        let messages = &mut self.messages;
        self.unconfirmed.retain_mut(|unconfirmed| {
            let Some(grant) = listed.get(&unconfirmed.identity) else {
                // Gone before a read settled it: its notice stays. Once
                // settled, its sentence ends with the row.
                return inventory.catalog_incomplete || !unconfirmed.settled;
            };
            if sequence <= unconfirmed.after {
                return true;
            }
            if operations.iter().any(|operation| {
                operation.identity == unconfirmed.identity && operation.scope == unconfirmed.scope
            }) {
                // The read shows the removal, which now has its own record.
                if messages.get(&unconfirmed.identity) == Some(&Message::Unconfirmed) {
                    messages.remove(&unconfirmed.identity);
                }
                return false;
            }
            if matches!(grant.removing(), Some(Removing::None)) {
                unconfirmed.settled = true;
            }
            true
        });
        // A sentence ends when its row is replaced or leaves the page; an
        // unresolved removal is named by its notice instead. This is the
        // one thing here that a row from an unreachable module's last read
        // counts for: it says what the row shows, and settles nothing.
        self.messages.retain(|identity, _| {
            inventory.catalog_incomplete
                || listed.contains_key(identity)
                || inventory
                    .shown()
                    .any(|row| row.identity().as_ref() == Some(identity))
        });
        // A completed removal keeps only its identity once its row is gone.
        self.operations.retain(|operation| {
            inventory.catalog_incomplete
                || !operation.resolved
                || listed.contains_key(&operation.identity)
        });
    }

    /// A removal everywhere, as one read shows it.
    fn everywhere(&mut self, identity: &Identity, grant: &Grant, removal: &Removal) {
        // The completed removal, read again or read without its record,
        // changes nothing; a removal under another record is another
        // removal, which inherits nothing from it.
        if self.completed.get(identity).is_some_and(|completion| {
            same_record(completion.record.as_ref(), removal.record.as_ref())
        }) {
            return;
        }
        let at = match self.operations.iter().position(|operation| {
            operation.identity == *identity
                && operation.scope == RemovalScope::AllComputers
                && same_record(operation.progress.record(), removal.record.as_ref())
        }) {
            Some(at) => at,
            None => {
                let frozen = self
                    .reserved(identity, RemovalScope::AllComputers)
                    .unwrap_or_else(|| machines(grant));
                self.operations.push(Operation {
                    identity: identity.clone(),
                    scope: RemovalScope::AllComputers,
                    frozen,
                    progress: Progress::default(),
                    resolved: false,
                    awaiting: None,
                    row: grant.clone(),
                });
                self.operations.len() - 1
            }
        };
        let operation = &mut self.operations[at];
        // The search above matched the record, so this read can't name
        // another.
        let _ = operation.progress.fold(removal, &operation.frozen);
        self.marked.retain(|marked| marked.identity != *identity);
        if operation.progress.complete() && !operation.resolved {
            operation.resolved = true;
            let frozen = operation.frozen.clone();
            let record = operation.progress.record().cloned();
            self.finished(identity, frozen, record);
        }
    }

    /// A removal kept on this computer, as one read shows it: `local` is the
    /// computer it proves removed, none when no single computer is marked
    /// as this one.
    fn here(&mut self, identity: &Identity, grant: &Grant, local: Option<&str>) {
        let at = match self.operations.iter().position(|operation| {
            operation.identity == *identity && operation.scope == RemovalScope::ThisComputer
        }) {
            Some(at) => at,
            None => {
                let frozen = self
                    .reserved(identity, RemovalScope::ThisComputer)
                    .unwrap_or_else(|| local.into_iter().map(str::to_owned).collect());
                self.operations.push(Operation {
                    identity: identity.clone(),
                    scope: RemovalScope::ThisComputer,
                    frozen,
                    progress: Progress::default(),
                    resolved: false,
                    awaiting: None,
                    row: grant.clone(),
                });
                self.operations.len() - 1
            }
        };
        let covered = self.covered(identity, &self.operations[at].frozen);
        let operation = &mut self.operations[at];
        // The kept row proves the removal only on the one computer the
        // removal was frozen with; a removal frozen with none is never
        // matched to a guess. A completed removal everywhere that covers
        // it settles it too.
        if !operation.resolved
            && (covered
                || local.is_some_and(|local| {
                    operation.frozen.len() == 1 && operation.frozen.contains(local)
                }))
        {
            operation.resolved = true;
            if self.messages.get(identity) == Some(&Message::Accepted) {
                self.messages.remove(identity);
            }
        }
        self.marked.retain(|marked| marked.identity != *identity);
    }

    /// A removal everywhere that one read shows ended as failed. A record
    /// already read for the identity names a real removal, which wins: the
    /// failure changes nothing then. Otherwise it ends every removal of the
    /// identity everywhere held without a record, a send whose reply was
    /// lost, the legacy marker and the sentence about a send, so nothing
    /// stays pending and no notice follows the row out of the list.
    fn failure(&mut self, identity: &Identity) {
        let recorded = self.completed.contains_key(identity)
            || self.operations.iter().any(|operation| {
                operation.identity == *identity
                    && operation.scope == RemovalScope::AllComputers
                    && operation.progress.record().is_some()
            });
        if recorded {
            return;
        }
        self.failed.insert(identity.clone());
        self.operations.retain(|operation| {
            operation.identity != *identity || operation.scope != RemovalScope::AllComputers
        });
        self.unconfirmed.retain(|unconfirmed| {
            unconfirmed.identity != *identity || unconfirmed.scope != RemovalScope::AllComputers
        });
        self.marked.retain(|marked| marked.identity != *identity);
        if matches!(
            self.messages.get(identity),
            Some(Message::Accepted | Message::Unconfirmed)
        ) {
            self.messages.remove(identity);
        }
    }

    /// The row the person reviewed for the send of `identity` that waits
    /// for its reply.
    pub fn sent(&self, identity: &Identity) -> Option<&Grant> {
        self.sending
            .iter()
            .find(|reserved| reserved.identity == *identity)
            .map(|reserved| &reserved.row)
    }

    /// The computers reviewed for a send of `scope` that this read's
    /// removal binds to: one still waiting for its reply, or one whose
    /// reply was lost.
    fn reserved(&self, identity: &Identity, scope: RemovalScope) -> Option<BTreeSet<String>> {
        self.sending
            .iter()
            .find(|reserved| reserved.identity == *identity && reserved.scope == scope)
            .map(|reserved| reserved.frozen.clone())
            .or_else(|| {
                self.unconfirmed
                    .iter()
                    .find(|unconfirmed| {
                        unconfirmed.identity == *identity && unconfirmed.scope == scope
                    })
                    .map(|unconfirmed| unconfirmed.frozen.clone())
            })
    }

    /// Every computer confirmed the removal of `identity` everywhere under
    /// `record`. That also settles a local removal of it, and a send whose
    /// reply was lost, when every computer they were for is among those that
    /// confirmed; one naming any other computer stays as it was.
    fn finished(
        &mut self,
        identity: &Identity,
        machines: BTreeSet<String>,
        record: Option<Record>,
    ) {
        for operation in &mut self.operations {
            if operation.identity == *identity
                && operation.scope == RemovalScope::ThisComputer
                && operation.frozen.is_subset(&machines)
            {
                operation.resolved = true;
            }
        }
        let before = self.unconfirmed.len();
        self.unconfirmed.retain(|unconfirmed| {
            unconfirmed.identity != *identity || !unconfirmed.frozen.is_subset(&machines)
        });
        let settled = self.unconfirmed.len() != before;
        match self.messages.get(identity) {
            Some(Message::Accepted) => {
                self.messages.remove(identity);
            }
            Some(Message::Unconfirmed) if settled => {
                self.messages.remove(identity);
            }
            _ => {}
        }
        self.completed
            .insert(identity.clone(), Completion { record, machines });
    }

    /// Whether a removal everywhere of `identity` completed on every one of
    /// `machines`: a set of none is covered by any completion, as a local
    /// removal with no single local computer resolves only that way.
    fn covered(&self, identity: &Identity, machines: &BTreeSet<String>) -> bool {
        self.completed
            .get(identity)
            .is_some_and(|completion| machines.is_subset(&completion.machines))
    }

    fn operation_mut(
        &mut self,
        identity: &Identity,
        scope: RemovalScope,
    ) -> Option<&mut Operation> {
        self.operations
            .iter_mut()
            .rev()
            .find(|operation| operation.identity == *identity && operation.scope == scope)
    }

    /// A new review of `identity` opened: the sentence about its last send
    /// ends.
    pub fn reviewing(&mut self, identity: &Identity) {
        self.messages.remove(identity);
        self.unconfirmed
            .retain(|unconfirmed| unconfirmed.identity != *identity || !unconfirmed.settled);
    }

    /// The sentence the row of `identity` shows about its last send.
    pub fn message(&self, identity: &Identity) -> Option<&'static str> {
        if self
            .sending
            .iter()
            .any(|reserved| reserved.identity == *identity)
        {
            return Some(SENDING);
        }
        self.messages.get(identity).map(|message| message.words())
    }

    /// Whether anything held keeps a new review of `identity` from opening:
    /// an unresolved removal everywhere or the legacy marker, a send not yet
    /// answered, one answered and not yet followed by the read it waits
    /// for, or a removal everywhere that ended as failed. A local removal
    /// alone blocks only the local scope.
    pub fn blocks(&self, identity: &Identity) -> bool {
        self.sending
            .iter()
            .any(|reserved| reserved.identity == *identity)
            || self.operations.iter().any(|operation| {
                operation.identity == *identity
                    && (operation.awaiting.is_some()
                        || (operation.scope == RemovalScope::AllComputers && !operation.resolved))
            })
            || self
                .marked
                .iter()
                .any(|marked| marked.identity == *identity)
            || self
                .unconfirmed
                .iter()
                .any(|unconfirmed| unconfirmed.identity == *identity && !unconfirmed.settled)
            || self
                .changed
                .iter()
                .any(|changed| changed.identity == *identity)
            || self.failed.contains(identity)
    }

    /// Whether a removal everywhere of `identity` ended as failed this
    /// session, with no record read for it.
    pub fn failed(&self, identity: &Identity) -> bool {
        self.failed.contains(identity)
    }

    /// Whether a removal of `identity` is held that no read has confirmed:
    /// one the service took or reported, the legacy marker, or a send whose
    /// reply was lost and no read has settled.
    pub fn unresolved(&self, identity: &Identity) -> bool {
        self.operations
            .iter()
            .any(|operation| operation.identity == *identity && !operation.resolved)
            || self
                .marked
                .iter()
                .any(|marked| marked.identity == *identity)
            || self
                .unconfirmed
                .iter()
                .any(|unconfirmed| unconfirmed.identity == *identity && !unconfirmed.settled)
    }

    /// The computers of `identity`'s completed removal everywhere, if one
    /// completed this session.
    pub fn completed(&self, identity: &Identity) -> Option<&BTreeSet<String>> {
        self.completed
            .get(identity)
            .map(|completion| &completion.machines)
    }

    /// The record of `identity`'s completed removal everywhere, if one
    /// completed this session.
    pub fn completed_record(&self, identity: &Identity) -> Option<&Record> {
        self.completed
            .get(identity)
            .and_then(|completion| completion.record.as_ref())
    }

    /// `identity`'s removal everywhere, with the computers it is for: the
    /// one bound to `record` when the row names one, else the latest.
    pub fn everywhere_of(
        &self,
        identity: &Identity,
        record: Option<&Record>,
    ) -> Option<(&Progress, &BTreeSet<String>)> {
        self.operations
            .iter()
            .rev()
            .filter(|operation| {
                operation.identity == *identity && operation.scope == RemovalScope::AllComputers
            })
            .find(|operation| same_record(operation.progress.record(), record))
            .map(|operation| (&operation.progress, &operation.frozen))
    }

    /// `identity`'s local removal, if one is held: whether it is resolved,
    /// and the computers it was frozen with.
    pub fn local_of(&self, identity: &Identity) -> Option<(bool, &BTreeSet<String>)> {
        self.operations
            .iter()
            .rev()
            .find(|operation| {
                operation.identity == *identity && operation.scope == RemovalScope::ThisComputer
            })
            .map(|operation| (operation.resolved, &operation.frozen))
    }

    /// The rows of unresolved removals that `inventory` no longer lists,
    /// because they left the list, were replaced or their module stopped
    /// answering, one per identity in the order they began. Each stays
    /// until its removal is confirmed, whatever later reads show. A row
    /// still on the page as its unreachable module was last read needs none,
    /// as its card says it, unless the card couldn't be read completely.
    pub fn notices(&self, inventory: &Inventory) -> Vec<(&Identity, &Grant)> {
        let listed: BTreeSet<Identity> = inventory
            .grants
            .iter()
            .chain(
                inventory
                    .last_read
                    .iter()
                    .flat_map(|kept| &kept.grants)
                    .filter(|row| !row.flagged()),
            )
            .filter_map(Grant::identity)
            .collect();
        let mut seen = BTreeSet::new();
        self.operations
            .iter()
            .filter(|operation| !operation.resolved)
            .map(|operation| (&operation.identity, &operation.row))
            .chain(
                self.marked
                    .iter()
                    .map(|marked| (&marked.identity, &marked.row)),
            )
            .chain(
                self.unconfirmed
                    .iter()
                    .filter(|unconfirmed| !unconfirmed.settled)
                    .map(|unconfirmed| (&unconfirmed.identity, &unconfirmed.row)),
            )
            .filter(|(identity, _)| !listed.contains(*identity) && seen.insert(*identity))
            .collect()
    }
}

/// Every computer the grant was sent to.
pub(super) fn machines(grant: &Grant) -> BTreeSet<String> {
    grant
        .shared
        .iter()
        .flat_map(|shared| &shared.computers)
        .map(|computer| computer.machine_id.clone())
        .collect()
}

#[cfg(test)]
mod tests;
