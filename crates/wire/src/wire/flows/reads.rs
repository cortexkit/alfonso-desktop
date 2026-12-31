//! Which answers to an overview read count, and what a press on a flow may
//! rely on.
//!
//! Every read of an overview is numbered as it begins, for its scope. Its
//! answer is worth nothing once something newer came: another read of that
//! scope began, the watch gave notice of a change, the connection was made
//! again, or the place moved to another scope. `as_of_ms` decides none of
//! this, since two answers may carry the same one. Until a read that still
//! counts is answered, the last overview taken stays in force.
//!
//! Where the watch sends only the rows that changed, `watch.rs` has already
//! put them into the overview the watch itself sent before, never into the
//! answer to a read. So what comes here is a whole overview each time, and
//! these rules hold for it unchanged.

use std::time::Instant;

use super::{Flows, KeyNeeded, Overview, Scope};

/// Where the overviews are read from, as the app numbers it. Either number
/// changing makes every read on its way worthless.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadFrom {
    /// The connection to Subconscious, with a new number each time it is
    /// made again.
    pub link: u64,
    /// What the app reads for, such as the person's own fleet, with a new
    /// number each time that changes.
    pub source: u64,
}

/// A one-off overview read after Pause or Resume, separate from a timed read
/// or one the watch asked for. It cannot replace a newer read or notice.
pub struct ToggleRead {
    from: ReadFrom,
    serial: u64,
}

/// A read on its way.
struct OnItsWay {
    serial: u64,
    /// The digest of the notice that asked for it, when one did.
    digest: Option<String>,
    /// It was asked for outside the timed rereads.
    asked: bool,
}

/// How the reads of one scope's overview stand. At most one timed read and
/// one read asked for by a watch hint are on their way at once, so each
/// answer is known by its kind.
#[derive(Default)]
pub(super) struct ListReads {
    /// The number the next read begins as.
    next: u64,
    /// Answers to reads numbered below this count for nothing.
    counted_from: u64,
    timed: Option<OnItsWay>,
    hinted: Option<OnItsWay>,
    /// A read is owed though the watch is up: the one that would have
    /// brought a change no longer counts, or the list held was read over an
    /// earlier link.
    owed: Option<Owed>,
}

struct Owed {
    digest: Option<String>,
}

impl ListReads {
    /// Numbers a read that begins now, which ends every earlier one's worth.
    fn begin(&mut self) -> u64 {
        let serial = self.next;
        self.next += 1;
        self.counted_from = serial;
        serial
    }

    /// Every read begun so far counts for nothing.
    fn supersede(&mut self) {
        self.counted_from = self.next;
        self.owed = None;
    }

    fn counts(&self, read: &OnItsWay) -> bool {
        read.serial >= self.counted_from
    }

    fn on_their_way(&self) -> impl Iterator<Item = &OnItsWay> {
        [&self.timed, &self.hinted]
            .into_iter()
            .flatten()
            .filter(|read| self.counts(read))
    }

    /// Every read begun so far counts for nothing, with nothing newer to show
    /// in its place, so the list is owed one.
    fn owe(&mut self) {
        self.supersede();
        self.owed = Some(Owed { digest: None });
    }

    /// Ends the worth of the reads on their way, if any.
    fn interrupt(&mut self) {
        if self.on_their_way().next().is_some() {
            self.owe();
        }
    }
}

/// The keys one scope's overview in force asks for, each with the number of
/// its offer: one for as long as every overview taken lists it, and a new
/// one when it comes back after one that didn't.
#[derive(Default)]
pub(super) struct Offers(Vec<(KeyNeeded, u64)>);

/// A key as a press or an open form relies on it: the key itself, and the
/// offer of it that was pressed. An offer withdrawn never comes back, even
/// if the same key is asked for again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldKey {
    key: KeyNeeded,
    scope: Scope,
    visit: u64,
    offer: u64,
}

impl HeldKey {
    pub fn key(&self) -> &KeyNeeded {
        &self.key
    }
}

impl Flows {
    /// The restore status read can change which rows the ordinary overview includes.
    pub fn reread_after_restore(&mut self, scope: &Scope) {
        self.list_reads.entry(scope.clone()).or_default().owe();
    }

    pub(super) fn toggle_read_begins(&mut self, scope: &Scope) -> ToggleRead {
        ToggleRead {
            from: self.from,
            serial: self.list_reads.entry(scope.clone()).or_default().begin(),
        }
    }

    pub(super) fn toggle_read_counts(&self, scope: &Scope, read: ToggleRead) -> bool {
        self.from == read.from
            && self
                .list_reads
                .get(scope)
                .is_some_and(|reads| reads.counted_from == read.serial)
    }

    pub(super) fn list_reading(&self, scope: &Scope) -> bool {
        self.list_reads
            .get(scope)
            .is_some_and(|reads| reads.timed.is_some())
    }

    pub(super) fn list_owed(&self, scope: &Scope) -> bool {
        self.list_reads
            .get(scope)
            .is_some_and(|reads| reads.owed.is_some())
    }

    /// Whether the answer to a timed read, or with `hinted` to a read a hint
    /// asked for, no longer counts. An answer to a read never recorded as
    /// begun counts.
    pub(super) fn worthless(&self, scope: &Scope, hinted: bool) -> bool {
        self.list_reads.get(scope).is_some_and(|reads| {
            let read = if hinted { &reads.hinted } else { &reads.timed };
            read.as_ref().is_some_and(|read| !reads.counts(read))
        })
    }

    /// Records that the overviews are read from `from` now. When that
    /// changed, every read on its way counts for nothing, and the overviews
    /// taken before go on showing but list no key to add until one is taken
    /// from there. Says whether it changed.
    pub fn read_from(&mut self, from: ReadFrom) -> bool {
        if self.from == from {
            return false;
        }
        self.from = from;
        self.offers.clear();
        for reads in self.list_reads.values_mut() {
            reads.interrupt();
        }
        for (scope, watch) in &mut self.watches {
            // The next notice must bring an overview, even one naming the
            // same state as before.
            watch.applied_digest = None;
            // The new link's first notice may have come before this change
            // was seen, and it is not sent again.
            if watch.running && matches!(self.lists.get(scope), Some(Ok(_))) {
                self.list_reads.entry(scope.clone()).or_default().owe();
            }
        }
        true
    }

    /// Records that a paired computer's flows are read over another link
    /// now, or over none. Every read and watch of the earlier one is let go
    /// of: whatever it still answers counts for nothing. What was read
    /// stays, but no press may rely on it until an overview comes over the
    /// new link. An Uninstall readied over the old link is no longer.
    pub(super) fn over_link(&mut self, from: ReadFrom) {
        self.from = from;
        self.offers.clear();
        self.watches.clear();
        self.watch_down.clear();
        self.asked.clear();
        self.asked_details.clear();
        self.reading_details.clear();
        self.templates_reading = false;
        self.armed = None;
        for reads in self.list_reads.values_mut() {
            reads.supersede();
            reads.timed = None;
            reads.hinted = None;
        }
        for pages in self.removed.values_mut() {
            pages.interrupted();
        }
    }

    /// Has the list for `scope` read again at once, whether or not its watch
    /// is up: a change sent without an answer is settled by that read.
    pub(super) fn read_again(&mut self, scope: &Scope) {
        self.list_reads.entry(scope.clone()).or_default().owe();
    }

    /// Moves the Flows place to `scope`. A read on its way for the scope it
    /// leaves counts for nothing, so coming back never shows an answer from
    /// before, and a key held from there stands no longer.
    pub fn move_scope(&mut self, scope: Scope) {
        if self.scope == scope {
            return;
        }
        if let Some(reads) = self.list_reads.get_mut(&self.scope) {
            reads.interrupt();
        }
        self.visit += 1;
        self.scope = scope;
    }

    /// Records a timed or owed read as begun.
    pub(super) fn timed_read_begins(&mut self, scope: &Scope) {
        let reads = self.list_reads.entry(scope.clone()).or_default();
        let owed = reads.owed.take();
        let serial = reads.begin();
        reads.timed = Some(OnItsWay {
            serial,
            asked: owed.is_some(),
            digest: owed.and_then(|owed| owed.digest),
        });
        self.asked.insert(scope.clone(), Instant::now());
    }

    /// Settles the timed read on its way, whose answer succeeded when `ok`,
    /// and says whether that answer counts.
    pub(super) fn timed_read_ends(&mut self, scope: &Scope, ok: bool) -> bool {
        let reads = self.list_reads.entry(scope.clone()).or_default();
        let Some(read) = reads.timed.take() else {
            // Handed over with no read begun, it is the newest there is.
            reads.supersede();
            return true;
        };
        if !reads.counts(&read) {
            crate::log_line!("flows: dropped an overview that something newer replaced");
            return false;
        }
        if ok {
            // Without a notice's digest there is no telling which state this
            // is, so the next notice is read whatever it names.
            if let Some(watch) = self.watches.get_mut(scope) {
                watch.applied_digest = read.digest;
            }
        } else if read.asked {
            // The change it was asked for is still unread: timed reads go on
            // until one brings it.
            self.watch_down.insert(scope.clone());
        }
        true
    }

    /// Settles the read a hint asked for, and says whether its answer
    /// counts. The watch may then ask for another.
    pub(super) fn hinted_read_ends(&mut self, scope: &Scope) -> bool {
        let reads = self.list_reads.entry(scope.clone()).or_default();
        let Some(read) = reads.hinted.take() else {
            return true;
        };
        if reads.counts(&read) {
            return true;
        }
        if let Some(watch) = self.watches.get_mut(scope) {
            watch.hint_reading = false;
        }
        crate::log_line!("flows: dropped an overview that something newer replaced");
        false
    }

    /// Takes the watch's notice that the overview is now the one `digest`
    /// names, and gives the digest when a read for it is to start now. While
    /// a hint's read is on its way for an earlier notice, that read counts
    /// for nothing and the list is owed one instead.
    pub(super) fn hinted(&mut self, scope: &Scope, digest: String) -> Option<String> {
        let watch = self.watches.entry(scope.clone()).or_default();
        let reads = self.list_reads.entry(scope.clone()).or_default();
        if watch.has_digest(&digest) {
            // The overview held is the one the notice names; a read on its
            // way began before the notice and could only bring an older one.
            reads.supersede();
            return None;
        }
        let renewed = reads
            .on_their_way()
            .any(|read| read.digest.as_deref() == Some(&digest))
            || reads
                .owed
                .as_ref()
                .is_some_and(|owed| owed.digest.as_deref() == Some(&digest));
        if renewed {
            return None;
        }
        reads.supersede();
        if watch.read_hint(&digest) {
            let serial = reads.begin();
            reads.hinted = Some(OnItsWay {
                serial,
                digest: Some(digest.clone()),
                asked: true,
            });
            return Some(digest);
        }
        reads.owed = Some(Owed {
            digest: Some(digest),
        });
        None
    }

    /// The watch gave a whole overview: nothing begun before it counts.
    pub(super) fn noticed(&mut self, scope: &Scope) {
        self.list_reads
            .entry(scope.clone())
            .or_default()
            .supersede();
    }

    /// The watch closed because nothing shows the list, so nothing is owed.
    pub(super) fn watch_closed(&mut self, scope: &Scope) {
        if let Some(reads) = self.list_reads.get_mut(scope) {
            reads.owed = None;
        }
    }

    /// Which stored copy of flow `id` an overview taken now lists: a number
    /// that grows each time one first lists the flow as an attempt alone. A
    /// copy stored after such an attempt is another copy, even when every
    /// fact of it reads the same, so what acted on the earlier one must not
    /// act on it.
    pub fn copy_number(&self, id: &str) -> u64 {
        self.copies.get(id).copied().unwrap_or_default()
    }

    /// Lets go of what is held of each flow that `next` first lists as an
    /// attempt alone: its details, a read of them on its way, a readied
    /// uninstall and the last one's failure were a stored copy's, which may
    /// come back under the same id as another copy.
    fn drop_replaced_copies(&mut self, scope: &Scope, next: &Overview) {
        let unstored = |overview: &Overview, id: &str| {
            overview
                .flows
                .iter()
                .any(|flow| flow.id == id && !flow.stored())
        };
        for flow in next.flows.iter().filter(|flow| !flow.stored()) {
            if let Some(Ok(held)) = self.lists.get(scope)
                && unstored(held, &flow.id)
            {
                continue;
            }
            *self.copies.entry(flow.id.clone()).or_default() += 1;
            self.details.remove(&flow.id);
            self.asked_details.remove(&flow.id);
            if let Some(counts) = self.reading_details.get_mut(&flow.id) {
                *counts = false;
            }
            self.armed.take_if(|(id, _)| *id == flow.id);
            self.failed.take_if(|(id, _)| *id == flow.id);
        }
    }

    /// Takes note of `next`, the overview about to be in force for `scope`:
    /// where it was read from, and which keys it goes on asking for.
    pub(super) fn takes_force(&mut self, scope: &Scope, next: &Overview) {
        self.drop_replaced_copies(scope, next);
        self.taken_from.insert(scope.clone(), self.from);
        let before = std::mem::take(self.offers.entry(scope.clone()).or_default());
        let offers = next
            .flows
            .iter()
            .flat_map(super::Flow::keys_asked)
            .map(|key| {
                let kept = before.0.iter().find(|(old, _)| *old == key);
                let offer = kept.map_or_else(
                    || {
                        self.offered += 1;
                        self.offered
                    },
                    |(_, offer)| *offer,
                );
                (key, offer)
            })
            .collect();
        self.offers.insert(scope.clone(), Offers(offers));
    }

    fn offer(&self, scope: &Scope, key: &KeyNeeded) -> Option<u64> {
        let offers = &self.offers.get(scope)?.0;
        offers
            .iter()
            .find(|(offered, _)| offered == key)
            .map(|(_, offer)| *offer)
    }

    /// Whether the overview the place shows lists `id` as an attempt alone,
    /// of which basal has no details to read.
    pub(super) fn details_unavailable(&self, id: &str) -> bool {
        matches!(self.lists.get(&self.scope), Some(Ok(overview))
            if overview.flows.iter().any(|flow| flow.id == id && !flow.stored()))
    }

    /// The overview of `scope`, when it was taken from where the overviews
    /// are read now.
    fn in_force(&self, scope: &Scope) -> Option<&Overview> {
        let overview = self.lists.get(scope)?.as_ref().ok()?;
        (self.taken_from.get(scope) == Some(&self.from)).then_some(overview)
    }

    pub(super) fn is_in_force(&self, scope: &Scope) -> bool {
        self.in_force(scope).is_some()
    }

    /// The keys the flow `id` in `scope`'s overview waits for that the
    /// person can add at `clock`, the app's clock in milliseconds since the
    /// Unix epoch, in basal's order. They come from the last overview taken
    /// and nowhere else.
    pub fn keys_needed(&self, scope: &Scope, id: &str, clock: i64) -> Vec<KeyNeeded> {
        let flow = self
            .in_force(scope)
            .and_then(|overview| overview.flows.iter().find(|flow| flow.id == id));
        let mut keys = flow.map(super::Flow::keys_asked).unwrap_or_default();
        keys.retain(|asked| clock < asked.key.expires_at_ms);
        keys
    }

    /// The first moment after `clock` at which one of [`Self::keys_needed`]
    /// can no longer be added.
    pub fn next_key_deadline(&self, scope: &Scope, id: &str, clock: i64) -> Option<i64> {
        self.keys_needed(scope, id, clock)
            .iter()
            .map(|asked| asked.key.expires_at_ms)
            .min()
    }

    /// Holds `key` for a press or a form, if the place's overview lists it
    /// at `clock`.
    pub fn hold_key(&self, key: &KeyNeeded, clock: i64) -> Option<HeldKey> {
        let held = HeldKey {
            key: key.clone(),
            scope: self.scope.clone(),
            visit: self.visit,
            offer: self.offer(&self.scope, key)?,
        };
        self.key_stands(&held, clock).then_some(held)
    }

    /// Whether `held` can still be added at `clock`: the place never left
    /// its scope, the overviews are read from the same place, and every one
    /// taken since lists the very same key by the same kind of attempt. A
    /// notice whose read is on its way or failed changes nothing.
    pub fn key_stands(&self, held: &HeldKey, clock: i64) -> bool {
        held.visit == self.visit
            && held.scope == self.scope
            && self.offer(&held.scope, &held.key) == Some(held.offer)
            && self
                .keys_needed(&held.scope, &held.key.key.flow_id, clock)
                .contains(&held.key)
    }
}

#[cfg(test)]
mod tests;
