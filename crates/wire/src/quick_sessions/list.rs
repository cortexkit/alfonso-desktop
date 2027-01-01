use std::collections::BTreeMap;

use super::{
    ChatScope, Generation, OpenDraftId, OwnerKey, Personas, Retired, RetirementCause, RowKey,
    first_message::Writes,
};
use crate::wire::{quick_chat::QuickChatKey, quick_sessions::Row};

mod paging;
mod rail;
mod rows;
mod watch;

pub use paging::{
    ListDemand, ListFault, ListPurpose, PageReport, PageTicket, RejectedRow, RowRejection,
};
pub use rail::{RailLabel, RailRow, activity_order_key, held_order};
pub use watch::{SubscribeDemand, WatchId};

use paging::{Check, Scope};
use rows::{Rows, Source, covers};
use watch::Watch;

/// A rail consumer's identity, issued on acquire and invalidated on release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConsumerId(u64);

/// How much authority the last enumeration of a scope has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeStatus {
    /// No sequence of this scope has finished yet.
    NotYetRead,
    /// The latest current sequence had faults or missed watch information.
    IncompleteOrFailed,
    /// The previous result belongs to a lost link or an earlier watch.
    Stale,
    /// The latest current sequence finished cleanly, possibly with zero rows.
    Complete,
}

/// Per-owner quick-session rows and the demand to keep active rail scopes up
/// to date. Keep one instance for consumers sharing the same links.
#[derive(Debug)]
pub struct Sessions {
    owners: BTreeMap<OwnerKey, Owner>,
    consumers: BTreeMap<ConsumerId, Consumer>,
    retirements: Vec<Retired>,
    serial: u64,
    limit: u32,
    pub(super) personas: Personas,
    pub(super) writes: Writes,
}

#[derive(Debug, Default)]
struct Owner {
    link: Option<Link>,
    subscribe: Option<u64>,
    watch: Option<Watch>,
    scopes: BTreeMap<Option<String>, Scope>,
    checks: BTreeMap<OpenDraftId, Check>,
    rows: Rows,
}

#[derive(Debug)]
struct Link {
    generation: Generation,
    usable: bool,
}

#[derive(Debug)]
struct Consumer {
    owner: OwnerKey,
    project: Option<String>,
    selected: Option<RowKey>,
}

impl Sessions {
    /// Create a rail with the caller's page limit. Continuations use the same
    /// limit and filter as their first page.
    pub fn new(limit: u32) -> Self {
        Self {
            owners: BTreeMap::new(),
            consumers: BTreeMap::new(),
            retirements: Vec::new(),
            serial: 0,
            limit,
            personas: Personas::new(),
            writes: Writes::default(),
        }
    }

    /// Make a new link usable. Calling again with the same generation does
    /// not restore a link after loss. The caller must supply a new identity.
    pub fn connect(&mut self, key: &OwnerKey, generation: Generation) {
        let owner = self.owners.entry(key.clone()).or_default();
        if owner
            .link
            .as_ref()
            .is_some_and(|link| link.generation == generation)
        {
            return;
        }
        owner.withdraw_watch();
        self.writes.withdraw(key, tick(&mut self.serial));
        self.personas.connect(key, generation);
        owner.link = Some(Link {
            generation,
            usable: true,
        });
        owner.offer_subscribe(tick(&mut self.serial));
    }

    /// Withdraw this generation immediately, keeping the visible rows stale.
    /// A loss reported for any other generation has no effect.
    pub fn link_lost(&mut self, key: &OwnerKey, generation: Generation) {
        if let Some(owner) = self.owners.get_mut(key)
            && let Some(link) = &mut owner.link
            && link.generation == generation
        {
            link.usable = false;
            owner.withdraw_watch();
            self.writes.withdraw(key, tick(&mut self.serial));
            self.personas.link_lost(key, generation);
        }
    }

    /// Hold one scope. Consumers of the same scope share its enumeration;
    /// consumers on the same owner share its watch even with different filters.
    pub fn acquire(&mut self, key: &OwnerKey, project: Option<String>) -> ConsumerId {
        let stamp = tick(&mut self.serial);
        let owner = self.owners.entry(key.clone()).or_default();
        let baseline = owner.baseline();
        let scope = owner.scopes.entry(project.clone()).or_default();
        if scope.consumers == 0 && baseline.is_some() {
            scope.refresh(stamp);
        }
        scope.consumers += 1;
        owner.offer_subscribe(stamp);
        let id = ConsumerId(stamp);
        self.consumers.insert(
            id,
            Consumer {
                owner: key.clone(),
                project,
                selected: None,
            },
        );
        id
    }

    /// Release only this consumer. The last consumer of a scope invalidates
    /// its pages. The last hold on an owner also invalidates its watch.
    pub fn release(&mut self, id: ConsumerId) {
        let Some(Consumer {
            owner: key,
            project,
            ..
        }) = self.consumers.remove(&id)
        else {
            return;
        };
        let owner = self.owners.get_mut(&key).expect("consumer's owner");
        let scope = owner.scopes.get_mut(&project).expect("consumer's scope");
        scope.consumers -= 1;
        if scope.consumers == 0 {
            owner.scopes.remove(&project);
        }
        owner.release_unused_watch();
        // A row to be read once more may have waited for this scope's page.
        self.settle_models(&key);
        self.settle_renames(&key);
    }

    /// The status of a held scope, even when its projection has no rows.
    /// Returns `None` for a released consumer.
    pub fn status(&self, id: ConsumerId) -> Option<ScopeStatus> {
        let consumer = self.consumers.get(&id)?;
        let owner = self.owners.get(&consumer.owner)?;
        Some(
            owner
                .scopes
                .get(&consumer.project)?
                .status(owner.baseline()),
        )
    }

    /// All live rows in this consumer's projection, in row ID order.
    /// Use [`Self::rail`] to merge and sort projections for display.
    pub fn projection(&self, id: ConsumerId) -> impl Iterator<Item = &Row> {
        self.consumers.get(&id).into_iter().flat_map(|consumer| {
            self.owners[&consumer.owner]
                .rows
                .visible(consumer.project.as_deref())
        })
    }

    /// Look up the live row at an exact navigation address, including stale rows.
    pub fn row(&self, key: &RowKey) -> Option<&Row> {
        self.owners.get(&key.owner)?.rows.live(&key.id)
    }

    /// A clean list of the owner's whole scope can rule out a missing row,
    /// even if the app knew its ID only from a previous run.
    pub fn confirmed_absent(&self, key: &RowKey) -> bool {
        self.owners.get(&key.owner).is_some_and(|owner| {
            owner.rows.live(&key.id).is_none()
                && owner
                    .scopes
                    .get(&None)
                    .is_some_and(|scope| scope.whole_list_omits(owner.baseline(), &key.id))
        })
    }

    /// Resolve the exact chat address without normalizing runner or harness.
    pub fn chat_scope(&self, key: &RowKey) -> Option<ChatScope<'_>> {
        let (owner, state) = self.owners.get_key_value(&key.owner)?;
        let row = state.rows.live(&key.id)?;
        Some(ChatScope {
            owner,
            runner: &row.runner,
            harness: &row.harness,
            session: &row.session,
        })
    }

    /// Whether the row at `key` proves now that its owner runs `chat` at
    /// exactly that address. Without this proof, nothing may be read from or
    /// written to the chat, and it may not be shown under this row's name.
    ///
    /// Only a list page can give the proof: one that accepted the row under
    /// the owner's current watch, on the link now in use. An open receipt, a
    /// changed notice or a page of an earlier watch cannot. A page need not be
    /// the last of its list, and a list that fails or falls behind afterwards
    /// takes nothing away.
    ///
    /// The proof goes when the row is retired, when the watch or the link
    /// ends, and when a page contradicts the row. While two or more live rows
    /// of the owner share a harness and session, none of them is proved, even
    /// if their runners differ: every read and write names only that pair, so
    /// the service can't tell those rows apart. Once such a doubt is settled,
    /// only a new page restores the proof.
    ///
    /// `false` does not mean the session was deleted; only
    /// [`Self::take_retired`] reports that.
    pub fn proves(&self, key: &RowKey, chat: &QuickChatKey) -> bool {
        let Some(owner) = self.owners.get(&key.owner) else {
            return false;
        };
        let Some(watch) = &owner.watch else {
            return false;
        };
        owner.usable_generation() == Some(watch.id.generation())
            && self.chat_scope(key).is_some_and(|scope| {
                scope.owner.as_str() == chat.computer()
                    && scope.runner == chat.runner()
                    && scope.harness == chat.harness()
                    && scope.session == chat.session()
            })
            && owner.rows.proved(&key.id, watch.id.epoch())
    }

    /// Select a row in this consumer's projection, or clear its selection.
    /// An invalid selection leaves the prior one unchanged and returns false.
    pub fn select(&mut self, id: ConsumerId, key: Option<RowKey>) -> bool {
        let Some(consumer) = self.consumers.get_mut(&id) else {
            return false;
        };
        if let Some(key) = &key
            && (key.owner != consumer.owner
                || !self.owners[&key.owner]
                    .rows
                    .live(&key.id)
                    .is_some_and(|row| covers(consumer.project.as_deref(), row)))
        {
            return false;
        }
        consumer.selected = key;
        true
    }

    /// The consumer's current navigation selection. It survives refresh and
    /// loss of the link, but not retirement of the selected row.
    pub fn selection(&self, id: ConsumerId) -> Option<&RowKey> {
        self.consumers.get(&id)?.selected.as_ref()
    }

    /// Take all retirement events since the previous drain, in delivery order.
    pub fn take_retired(&mut self) -> Vec<Retired> {
        std::mem::take(&mut self.retirements)
    }

    pub(super) fn retire(&mut self, owner: &OwnerKey, ids: Vec<String>, cause: RetirementCause) {
        let Some(state) = self.owners.get_mut(owner) else {
            return;
        };
        let mut settled = false;
        for id in ids {
            if let Some(rivals) = state.rows.retire(&id) {
                settled |= rivals == 1;
                let key = RowKey {
                    owner: owner.clone(),
                    id,
                };
                self.writes.retire(&key);
                for consumer in self.consumers.values_mut() {
                    if consumer.selected.as_ref() == Some(&key) {
                        consumer.selected = None;
                    }
                }
                self.retirements.push(Retired { key, cause });
            }
        }
        // One row is left of a chat that two rows named, and only a page read
        // from now on can prove it. Ask for that page: a deletion alone asks
        // for none, so the chat would otherwise stay unproved until some other
        // session of this owner changed.
        if settled && state.baseline().is_some() {
            let now = tick(&mut self.serial);
            for scope in state.scopes.values_mut() {
                scope.refresh(now);
            }
        }
    }

    pub(super) fn usable_generation(&self, key: &OwnerKey) -> Option<Generation> {
        self.owners.get(key)?.usable_generation()
    }

    pub(super) fn issue(&mut self) -> u64 {
        tick(&mut self.serial)
    }

    pub(super) fn known_open_key(&self, owner: &OwnerKey, key: &str) -> bool {
        self.owners
            .get(owner)
            .is_some_and(|owner| owner.rows.knows_open_key(key))
    }

    pub(super) fn observe_open(
        &mut self,
        owner: &OwnerKey,
        issued: u64,
        row: Row,
    ) -> Result<(), RowRejection> {
        let now = self.issue();
        self.owners
            .get_mut(owner)
            .expect("open's owner")
            .rows
            .observe(row, Source::OpenReceipt, issued, now)
    }

    /// Gives the row that a changed model came with. A page asked for before
    /// this answer came may have been read before the change, so it no longer
    /// decides what the row shows. Whether the row is the one known.
    pub(super) fn observe_model(&mut self, owner: &OwnerKey, row: Row) -> bool {
        let now = self.issue();
        self.owners.get_mut(owner).is_some_and(|owner| {
            owner
                .rows
                .observe(row, Source::ModelReceipt, now, now)
                .is_ok()
        })
    }

    pub(super) fn observe_rename(&mut self, owner: &OwnerKey, row: Row) -> bool {
        let now = self.issue();
        self.owners
            .get_mut(owner)
            .is_some_and(|owner| owner.rows.rename(row, now))
    }

    pub(super) fn row_listed_since(&self, key: &RowKey, after: u64) -> bool {
        self.owners
            .get(&key.owner)
            .is_some_and(|owner| owner.rows.listed_since(&key.id, after))
    }

    /// Whether the row at `key` shows what was asked for after `issued`.
    pub(super) fn row_shown_since(&self, key: &RowKey, issued: u64) -> bool {
        self.owners
            .get(&key.owner)
            .is_some_and(|owner| owner.rows.shown_since(&key.id, issued))
    }

    /// Asks for `owner`'s rows once more, in every held scope. Whether any
    /// can be asked for now.
    pub(super) fn refresh_rows(&mut self, owner: &OwnerKey) -> bool {
        let now = self.issue();
        let Some(owner) = self.owners.get_mut(owner) else {
            return false;
        };
        if owner.baseline().is_none() || owner.scopes.is_empty() {
            return false;
        }
        for scope in owner.scopes.values_mut() {
            scope.refresh(now);
        }
        true
    }

    /// Whether a page of `owner`'s rows is still to be asked for or answered.
    pub(super) fn reads_rows(&self, owner: &OwnerKey) -> bool {
        self.owners
            .get(owner)
            .is_some_and(|owner| owner.scopes.values().any(Scope::reads))
    }

    pub(super) fn hold_check(
        &mut self,
        key: &OwnerKey,
        draft: OpenDraftId,
        project: Option<String>,
        request_key: String,
    ) -> bool {
        let now = self.issue();
        let Some(owner) = self.owners.get_mut(key) else {
            return false;
        };
        if owner.usable_generation().is_none() || owner.checks.contains_key(&draft) {
            return false;
        }
        let mut check = Check::new(project, request_key);
        if owner.baseline().is_some() {
            check.offer(now);
        }
        owner.checks.insert(draft, check);
        owner.offer_subscribe(now);
        true
    }

    pub(super) fn release_check(&mut self, key: &OwnerKey, draft: OpenDraftId) {
        if let Some(owner) = self.owners.get_mut(key) {
            owner.checks.remove(&draft);
            owner.release_unused_watch();
        }
    }

    pub(super) fn has_check(&self, key: &OwnerKey, draft: OpenDraftId) -> bool {
        self.owners
            .get(key)
            .is_some_and(|owner| owner.checks.contains_key(&draft))
    }
}

fn tick(serial: &mut u64) -> u64 {
    *serial = serial
        .checked_add(1)
        .expect("quick-session identity space exhausted");
    *serial
}

#[cfg(test)]
mod tests;
