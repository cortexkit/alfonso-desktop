use super::{Generation, Owner, OwnerKey, RetirementCause, Sessions, tick};
use crate::wire::quick_sessions::{self as wire, Request};

/// A level of demand to subscribe on one usable owner and generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubscribeDemand {
    owner: OwnerKey,
    generation: Generation,
    offered: u64,
}

impl SubscribeDemand {
    /// The owner to subscribe to.
    pub fn owner(&self) -> &OwnerKey {
        &self.owner
    }

    /// The link on which demand was offered.
    pub fn generation(&self) -> Generation {
        self.generation
    }
}

/// The opaque attribution for one watch's notices and end, including when a
/// new watch replaces it on the same generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchId {
    owner: OwnerKey,
    generation: Generation,
    epoch: u64,
}

impl WatchId {
    /// The computer to which the subscription belongs.
    pub fn owner(&self) -> &OwnerKey {
        &self.owner
    }

    /// The link on which the subscription was taken.
    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }
}

#[derive(Debug)]
pub(super) struct Watch {
    pub(super) id: WatchId,
    pub(super) last: Option<u64>,
}

impl Sessions {
    /// Inspect subscribe demand without consuming it. After an end, the
    /// caller decides when to take the replacement; there is no retry timer.
    pub fn subscribe_demand(&self) -> impl Iterator<Item = SubscribeDemand> + '_ {
        self.owners.iter().filter_map(|(key, owner)| {
            Some(SubscribeDemand {
                owner: key.clone(),
                generation: owner.link.as_ref()?.generation,
                offered: owner.subscribe?,
            })
        })
    }

    /// Take current demand and issue a new watch epoch. A stale or previously
    /// taken offer does not issue a request. Pass the epoch back on every frame.
    pub fn take_subscribe(&mut self, demand: &SubscribeDemand) -> Option<(WatchId, Request)> {
        let owner = self.owners.get_mut(&demand.owner)?;
        if owner.usable_generation() != Some(demand.generation)
            || owner.subscribe != Some(demand.offered)
        {
            return None;
        }
        let id = WatchId {
            owner: demand.owner.clone(),
            generation: demand.generation,
            epoch: tick(&mut self.serial),
        };
        owner.subscribe = None;
        owner.watch = Some(Watch {
            id: id.clone(),
            last: None,
        });
        Some((id, wire::watch()))
    }

    /// Whether this watch still belongs to the owner, including while its
    /// first notice is pending. The caller can stop reading a withdrawn watch.
    pub fn is_current_watch(&self, id: &WatchId) -> bool {
        self.owners
            .get(&id.owner)
            .and_then(|owner| owner.watch.as_ref())
            .is_some_and(|watch| &watch.id == id)
    }

    /// Deliver a clean end, refusal, or other termination of a watch. Only
    /// its current epoch ends. Rail scopes keep their prior status as stale.
    pub fn watch_ended(&mut self, id: &WatchId) {
        if let Some(owner) = self.owners.get_mut(&id.owner)
            && owner.watch.as_ref().is_some_and(|watch| &watch.id == id)
        {
            owner.withdraw_watch();
            owner.offer_subscribe(tick(&mut self.serial));
            self.writes.reads_ended(&id.owner);
        }
    }

    /// Deliver a bare watch frame. Old epochs are ignored without decoding.
    /// A malformed baseline withdraws the epoch; later malformed frames
    /// dirty reads but cannot retire rows.
    pub fn watch_notice(&mut self, id: &WatchId, body: &[u8]) {
        let Some(owner) = self.owners.get_mut(&id.owner) else {
            return;
        };
        let Some(watch) = owner.watch.as_mut().filter(|watch| &watch.id == id) else {
            return;
        };
        let decoded = wire::decode_notice(body);
        let baseline = watch.last.is_none();
        if baseline && !matches!(&decoded, Ok(notice) if notice.changed.is_some()) {
            self.watch_ended(id);
            return;
        }
        let now = tick(&mut self.serial);
        let (dirty, changed, deleted) = match decoded {
            Ok(notice) => {
                let missed = watch
                    .last
                    .is_some_and(|last| last.checked_add(1) != Some(notice.version));
                watch.last = Some(notice.version);
                (missed, notice.changed, notice.deleted)
            }
            Err(error) => {
                if let Some(version) = error.version {
                    watch.last = Some(version);
                }
                (true, None, None)
            }
        };
        if let Some(ids) = &changed {
            for id in ids {
                owner.rows.changed(id, now);
            }
        }
        if baseline {
            for check in owner.checks.values_mut() {
                check.offer(now);
            }
        } else if dirty {
            owner.checks.retain(|_, check| !check.has_started());
            owner.release_unused_watch();
        }
        if dirty || changed.is_some() {
            for scope in owner.scopes.values_mut() {
                if dirty {
                    scope.dirty();
                }
                scope.refresh(now);
            }
        }
        if let Some(ids) = deleted {
            self.retire(&id.owner, ids, RetirementCause::WatchDeletion);
        }
    }
}

impl Owner {
    pub(super) fn usable_generation(&self) -> Option<Generation> {
        self.link
            .as_ref()
            .filter(|link| link.usable)
            .map(|link| link.generation)
    }

    pub(super) fn baseline(&self) -> Option<u64> {
        let watch = self.watch.as_ref()?;
        watch.last.map(|_| watch.id.epoch())
    }

    pub(super) fn offer_subscribe(&mut self, now: u64) {
        if self.usable_generation().is_some() && self.watch.is_none() && self.held() {
            self.subscribe.get_or_insert(now);
        }
    }

    fn held(&self) -> bool {
        !self.scopes.is_empty() || !self.checks.is_empty()
    }

    pub(super) fn release_unused_watch(&mut self) {
        if !self.held() {
            self.withdraw_watch();
        }
    }

    pub(super) fn withdraw_watch(&mut self) {
        self.watch = None;
        self.subscribe = None;
        self.checks.clear();
        for scope in self.scopes.values_mut() {
            scope.outdate();
        }
    }
}
