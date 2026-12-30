//! Provenance for grant reads, kept separately from the displayed cards.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, atomic::AtomicU64},
};

use crate::approval_registration::{
    ConnectionIdentity, LiveRoute, LiveRoutes, PairingStamp, RouteGeneration, Rules,
};

use super::{Approvals, Card, Conn, Update};

mod corroboration;
mod issue_time;
mod list_transport;
mod parsing;
pub(super) use parsing::get_record;
mod timeline;
mod visit;
mod watch;

pub use corroboration::GrantListFlight;
use issue_time::IssueTime;
pub(crate) use issue_time::Tick;
pub(super) use list_transport::call_list_page;
pub use list_transport::read_grant_list;
pub(super) use parsing::{ListEvidence, ListPageMode, read_row};
use timeline::Deadlines;
pub(crate) use timeline::{GrantClock, ReadStamp};
pub use visit::{GrantReadMark, GrantVisitMarker};
pub use watch::WatchDelivery;
pub(super) use watch::WatchEvent;
#[cfg(test)]
pub(crate) use watch::WatchItem;

pub enum ReadKind {
    List,
    Get(String),
}

/// A read issued on the selected connection. Its kind, route and order cannot
/// be changed when the reply arrives.
pub struct ReadStart {
    origin: Arc<AtomicU64>,
    number: u64,
    route: ReadRoute,
    kind: ReadKind,
    display: bool,
}

/// A checked reply bound to the read it was parsed for.
pub struct ObservedRead {
    origin: Arc<AtomicU64>,
    number: u64,
    evidence: ReadEvidence,
    get_time: Option<IssueTime>,
}

impl ObservedRead {
    /// What a list's reply told of the clock of the computer it came from,
    /// for [`Approvals::learn_clock`].
    pub fn clock(&self) -> Option<super::served_time::Reading> {
        match &self.evidence {
            ReadEvidence::List(list) => list.clock,
            _ => None,
        }
    }

    /// Only `parse_get` can put a checked record for the requested id here.
    /// This is evidence about the body, not its freshness: use it only if
    /// `apply_observed` accepts this same read. A display change alone does
    /// not distinguish an identical record from an invalidation.
    pub(crate) fn grant_get(&self) -> Option<&Card> {
        match &self.evidence {
            ReadEvidence::Get(Some(card)) if card.has_positive_grant_identity() => Some(card),
            _ => None,
        }
    }
}

impl ReadStart {
    fn observed(&self, evidence: ReadEvidence) -> ObservedRead {
        ObservedRead {
            origin: self.origin.clone(),
            number: self.number,
            evidence,
            get_time: None,
        }
    }

    fn matches_reply(
        &self,
        owner: &GrantObservations,
        route: &ReadRoute,
        reply: &ObservedRead,
    ) -> bool {
        self.route == *route
            && Arc::ptr_eq(&self.origin, &owner.origin)
            && Arc::ptr_eq(&self.origin, &reply.origin)
            && self.number == reply.number
    }
}

// Only the consent reader may construct these inputs after checking the wire reply.
enum ReadEvidence {
    List(ListEvidence),
    ListFailed(String),
    Get(Option<Box<Card>>),
}

#[derive(Clone, PartialEq, Eq)]
struct ReadRoute {
    connection: ConnectionIdentity,
    pairing: Option<PairingStamp>,
}

impl ReadRoute {
    fn checked(
        route: &LiveRoute,
        conn: &Conn,
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) -> Option<Self> {
        route.matches_conn(conn).then_some(())?;
        Self::selected(route, live, rules)
    }

    fn selected(route: &LiveRoute, live: &dyn LiveRoutes, rules: &Rules) -> Option<Self> {
        let connection = route.identity();
        connection.matches_live(live).then_some(())?;
        let pairing = match connection.generation() {
            RouteGeneration::Here(_) => None,
            RouteGeneration::Paired(_) => Some(
                rules
                    .pairing_identity(connection.computer())?
                    .stamp()
                    .clone(),
            ),
        };
        Some(Self {
            connection,
            pairing,
        })
    }

    fn paired_computer(&self) -> Option<&str> {
        self.pairing.as_ref().map(|_| self.connection.computer())
    }
}

#[derive(PartialEq, Eq)]
struct GrantObservation {
    route: ReadRoute,
    frame: [u8; 32],
}

#[derive(Default)]
struct GrantEntry {
    // Replacing and then restoring a frame must not revive an earlier authorization.
    opening: u64,
    retirement: u64,
    event: u64,
    observation: Option<GrantObservation>,
    time: Option<IssueTime>,
    was_grant: bool,
}

#[derive(Clone, Copy, Default)]
struct ListFlags {
    read: bool,
    failed: bool,
}

#[derive(Default)]
struct GrantRoute {
    entries: BTreeMap<String, GrantEntry>,
    invalidated: u64,
    full_list: u64,
    list_failure: u64,
    fresh: Option<ReadRoute>,
    flags: ListFlags,
    issued_read: bool,
}

#[derive(Default)]
pub(super) struct GrantObservations {
    origin: Arc<AtomicU64>,
    deadlines: Mutex<Deadlines>,
    // The local computer has its own bucket because legacy local updates do
    // not name it. Its grant observations still identify the actual computer.
    here: GrantRoute,
    paired: BTreeMap<String, GrantRoute>,
}

impl GrantObservations {
    fn route(&self, computer: Option<&str>) -> Option<&GrantRoute> {
        match computer {
            None => Some(&self.here),
            Some(computer) => self.paired.get(computer),
        }
    }

    fn route_mut(&mut self, computer: Option<&str>) -> &mut GrantRoute {
        match computer {
            None => &mut self.here,
            Some(computer) => self.paired.entry(computer.to_owned()).or_default(),
        }
    }

    fn entry(&self, computer: Option<&str>, id: &str) -> Option<&GrantEntry> {
        self.route(computer)?.entries.get(id)
    }

    fn observe(
        &mut self,
        event: u64,
        id: &str,
        observation: GrantObservation,
        replaced: bool,
        time: Option<IssueTime>,
    ) {
        let computer = observation.route.paired_computer();
        let same = self
            .entry(computer, id)
            .and_then(|e| e.observation.as_ref())
            == Some(&observation);
        let opening = (!same || replaced).then(|| self.next_number());
        let entry = self
            .route_mut(computer)
            .entries
            .entry(id.to_owned())
            .or_default();
        entry.was_grant = true;
        entry.event = event;
        // A fresh reply about the same permission can give a newer clock
        // reading, or none at all. Never carry the previous reading over.
        entry.time = time;
        if let Some(opening) = opening {
            entry.opening = opening;
            if replaced {
                entry.retirement = opening;
            }
            entry.observation = Some(observation);
        }
    }

    fn retire(&mut self, computer: Option<&str>, id: &str, event: Option<u64>, was_grant: bool) {
        let opening = self.next_number();
        let entry = self
            .route_mut(computer)
            .entries
            .entry(id.to_owned())
            .or_default();
        entry.was_grant |= was_grant;
        entry.retire(opening, event.unwrap_or(opening));
    }

    fn retire_route(&mut self, computer: Option<&str>, held: BTreeSet<String>) {
        let number = self.next_number();
        self.route_mut(computer).invalidate(number, held);
    }

    pub(super) fn keep_computers(&mut self, paired: impl Fn(&str) -> bool) {
        let removed: Vec<_> = self
            .paired
            .keys()
            .filter(|computer| !paired(computer))
            .cloned()
            .collect();
        for computer in removed {
            self.retire_route(Some(&computer), BTreeSet::new());
            let route = self.route_mut(Some(&computer));
            route.fresh = None;
            route.flags = ListFlags::default();
        }
    }
}

impl GrantEntry {
    fn retire(&mut self, opening: u64, event: u64) {
        debug_assert!(opening > self.opening);
        self.opening = opening;
        self.retirement = opening;
        self.event = event;
        self.observation = None;
        self.time = None;
    }
}

impl GrantRoute {
    fn latest_event(&self, id: &str) -> u64 {
        self.invalidated
            .max(self.entries.get(id).map_or(0, |entry| entry.event))
    }

    fn invalidate(&mut self, number: u64, held: BTreeSet<String>) {
        debug_assert!(number > self.invalidated);
        for id in held {
            self.entries.entry(id).or_default().was_grant = true;
        }
        for entry in self.entries.values_mut() {
            entry.retire(number, number);
        }
        self.invalidated = number;
    }
}

impl Approvals {
    /// Starts a read only on the current route and the connection actually
    /// used. The result is single-use and belongs to these approvals.
    pub fn begin_read(
        &mut self,
        route: &LiveRoute,
        conn: &Conn,
        kind: ReadKind,
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) -> Option<ReadStart> {
        let route = ReadRoute::checked(route, conn, live, rules)?;
        Some(self.begin_on(route, kind))
    }

    /// Applies a whole list read over `route`, which in a test can be this
    /// computer's own without a transport.
    #[cfg(test)]
    pub(crate) fn list_for_test(
        &mut self,
        route: &LiveRoute,
        body: &[u8],
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) {
        let selected = || ReadRoute::selected(route, live, rules).unwrap();
        let start = self.begin_on(selected(), ReadKind::List);
        let parsed = start.parse_list(&[body]).unwrap();
        self.apply_on_observed(selected(), start, parsed).unwrap();
    }

    /// A single pending card, timed as a status read would be on this route.
    #[cfg(test)]
    pub(crate) fn timed_get_for_test(
        &mut self,
        route: &LiveRoute,
        id: &str,
        body: &[u8],
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) {
        let selected = || ReadRoute::selected(route, live, rules).unwrap();
        let start = self.begin_on(selected(), ReadKind::Get(id.into()));
        let parsed = start.parse_get_at(Some(body), Tick::now()).unwrap();
        self.apply_on_observed(selected(), start, parsed).unwrap();
    }

    fn begin_on(&mut self, route: ReadRoute, kind: ReadKind) -> ReadStart {
        if matches!(kind, ReadKind::List) {
            self.stamp_public_list_failure(route.paired_computer());
        }
        self.grant_observations
            .route_mut(route.paired_computer())
            .issued_read = true;
        self.read_start(route, kind, true)
    }

    fn read_start(&self, route: ReadRoute, kind: ReadKind, display: bool) -> ReadStart {
        ReadStart {
            origin: self.grant_observations.origin.clone(),
            number: self.grant_observations.next_number(),
            route,
            kind,
            display,
        }
    }

    /// Applies evidence only when the issued read still names the current
    /// connection and pairing. Returns whether the displayed state changed,
    /// or `None` if the completion does not match the read or a get is stale.
    pub fn apply_observed(
        &mut self,
        route: &LiveRoute,
        conn: &Conn,
        start: ReadStart,
        parsed: ObservedRead,
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) -> Option<bool> {
        let route = ReadRoute::checked(route, conn, live, rules)?;
        self.apply_on_observed(route, start, parsed)
    }

    fn apply_on_observed(
        &mut self,
        route: ReadRoute,
        start: ReadStart,
        parsed: ObservedRead,
    ) -> Option<bool> {
        if !start.display || !start.matches_reply(&self.grant_observations, &route, &parsed) {
            return None;
        }
        match (start.kind, parsed.evidence) {
            (ReadKind::List, ReadEvidence::List(cards)) => {
                Some(self.apply_list_observation(&route, start.number, cards))
            }
            (ReadKind::List, ReadEvidence::ListFailed(reason)) => {
                Some(self.apply_on(route.paired_computer(), Update::Failed(reason)))
            }
            (ReadKind::Get(id), ReadEvidence::Get(card)) => {
                self.apply_get_observation(&route, start.number, &id, card, parsed.get_time)
            }
            _ => None,
        }
    }

    fn apply_list_observation(
        &mut self,
        route: &ReadRoute,
        event: u64,
        mut list: ListEvidence,
    ) -> bool {
        let computer = route.paired_computer();
        self.stamp_public_list_failure(computer);

        let current = self.grant_observations.route(computer).unwrap();
        let superseded = event < current.full_list;
        let mut grant_ids = self.held_grants(computer);
        grant_ids.extend(list.grant_ids().cloned());
        grant_ids.extend(
            list.cards
                .iter()
                .filter(|card| card.is_framed())
                .map(|card| card.id.clone()),
        );

        // A newer removal has no displayed row. Keep its absence when the
        // older list tries to introduce a row at that id, even an ordinary one.
        let preserved: BTreeSet<_> = grant_ids
            .iter()
            .chain(list.cards.iter().filter_map(|card| {
                let id = &card.id;
                (!self.held_on(id, computer)
                    && current.entries.get(id).is_some_and(|entry| entry.was_grant))
                .then_some(id)
            }))
            .filter(|id| superseded || current.latest_event(id) > event)
            .cloned()
            .collect();
        grant_ids.retain(|id| !preserved.contains(id));
        list.cards.retain(|card| !preserved.contains(&card.id));
        if !superseded {
            for card in &list.cards {
                if list.authoritative(&card.id) {
                    self.grant_observations.remember_deadline(route, card);
                }
            }
        }
        list.cards.extend(
            preserved
                .iter()
                .filter(|id| self.held_on(id, computer))
                .map(|id| self.cards[id].clone()),
        );

        let replaced: BTreeSet<_> = list
            .cards
            .iter()
            .filter(|card| {
                grant_ids.contains(&card.id)
                    && list.authoritative(&card.id)
                    && self.replaces_displayed_frame(computer, card)
            })
            .map(|card| card.id.clone())
            .collect();
        self.invalidate_displaced(computer, list.cards.iter());
        let changed = self.apply_on_display(computer, Update::All(std::mem::take(&mut list.cards)));
        self.remember_list_flags(computer);
        if superseded {
            return changed;
        }

        let current = self.grant_observations.route_mut(computer);
        current.full_list = event;
        if list.invalidated {
            current.invalidated = current.invalidated.max(event);
            current.list_failure = current.list_failure.max(event);
        } else if event > current.list_failure {
            current.fresh = Some(route.clone());
        }
        for id in list.conflicts().filter(|id| !grant_ids.contains(*id)) {
            if self
                .grant_observations
                .route(computer)
                .unwrap()
                .latest_event(id)
                <= event
            {
                self.grant_observations
                    .retire(computer, id, Some(event), false);
            }
        }
        for id in grant_ids {
            if list.authoritative(&id) {
                self.observe_displayed_grant(
                    route,
                    event,
                    &id,
                    replaced.contains(&id),
                    list.issue_time(&id),
                );
            } else {
                self.grant_observations
                    .retire(computer, &id, Some(event), true);
            }
        }
        changed
    }

    fn apply_get_observation(
        &mut self,
        route: &ReadRoute,
        event: u64,
        id: &str,
        card: Option<Box<Card>>,
        time: Option<IssueTime>,
    ) -> Option<bool> {
        let computer = route.paired_computer();
        let current = self.grant_observations.route(computer).unwrap();
        if event <= current.full_list || event <= current.latest_event(id) {
            return None;
        }
        let Some(card) = card.filter(|card| card.id == id && card.has_positive_grant_identity())
        else {
            let was_grant = self.held_grant(computer, id);
            self.grant_observations
                .retire(computer, id, Some(event), was_grant);
            return Some(false);
        };
        // A grant Get has its own update path; a Get is not a full list read.
        let replaced = self.replaces_displayed_frame(computer, &card);
        self.grant_observations.remember_deadline(route, &card);
        self.invalidate_displaced(computer, [&*card]);
        let changed = self.apply_on_display(computer, Update::Changed(card));
        self.observe_displayed_grant(route, event, id, replaced, time);
        Some(changed)
    }

    fn replaces_displayed_frame(&self, computer: Option<&str>, incoming: &Card) -> bool {
        self.cards.get(&incoming.id).is_some_and(|held| {
            let filing = self.computer_of(&incoming.id);
            // Only a local read can take an id already filed on another computer.
            (filing == computer && held != incoming) || (computer.is_none() && filing.is_some())
        })
    }

    fn observe_displayed_grant(
        &mut self,
        route: &ReadRoute,
        event: u64,
        id: &str,
        replaced: bool,
        time: Option<IssueTime>,
    ) {
        let computer = route.paired_computer();
        let frame = self
            .held_on(id, computer)
            .then(|| &self.cards[id])
            .filter(|card| card.state == "pending" && card.has_positive_grant_identity())
            .and_then(Card::grant_frame_fingerprint);
        match frame {
            Some(frame) => self.grant_observations.observe(
                event,
                id,
                GrantObservation {
                    route: route.clone(),
                    frame,
                },
                replaced,
                time,
            ),
            None => self
                .grant_observations
                .retire(computer, id, Some(event), true),
        }
    }

    /// Returns the displayed card and its opening number, which changes when
    /// a grant is replaced or invalidated. Both the row and its route's full
    /// list must have been observed on the live connection and pairing.
    /// The caller still checks the pending grant's scope, expiry and review.
    pub fn observed_grant(
        &self,
        route: &LiveRoute,
        id: &str,
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) -> Option<(&Card, u64)> {
        self.grant_on(&ReadRoute::selected(route, live, rules)?, id)
    }

    /// The number of the last list failure recorded for `computer`'s list
    /// (none for this computer's own), or zero before any. It only grows,
    /// and a later successful read leaves it as it is, so a reader that
    /// compares it across two looks can tell a failure came in between even
    /// when the list was read again before the second look. A lost
    /// connection and a list reply that invalidated its grants count too.
    pub fn grant_list_failure(&self, computer: Option<&str>) -> u64 {
        self.grant_observations
            .route(computer)
            .map_or(0, |route| route.list_failure)
    }

    fn grant_on(&self, route: &ReadRoute, id: &str) -> Option<(&Card, u64)> {
        let computer = route.paired_computer();
        let flags = self.list_flags(computer);
        let current = self.grant_observations.route(computer)?;
        if !flags.read || flags.failed || current.fresh.as_ref() != Some(route) {
            return None;
        }
        let entry = current.entries.get(id)?;
        let observation = entry.observation.as_ref()?;
        let card = self.cards.get(id)?;
        (self.computer_of(id) == computer
            && card.id == id
            && card.state == "pending"
            && card.has_positive_grant_identity()
            && card.grant_frame_fingerprint() == Some(observation.frame)
            && observation.route == *route)
            .then_some((card, entry.opening))
    }

    fn held_grants(&self, computer: Option<&str>) -> BTreeSet<String> {
        self.cards
            .iter()
            .filter(|(id, card)| card.is_framed() && self.computer_of(id) == computer)
            .map(|(id, _)| id.clone())
            .collect()
    }

    fn knows_grant(&self, computer: Option<&str>, id: &str) -> bool {
        self.held_grant(computer, id) || self.grant_observations.entry(computer, id).is_some()
    }

    fn held_grant(&self, computer: Option<&str>, id: &str) -> bool {
        self.held_on(id, computer) && self.cards[id].is_framed()
    }

    fn invalidate_displaced<'a>(
        &mut self,
        computer: Option<&str>,
        incoming: impl IntoIterator<Item = &'a Card>,
    ) {
        if computer.is_some() {
            return;
        }
        for card in incoming.into_iter().filter(|card| card.state == "pending") {
            if let Some(paired) = self.computer_of(&card.id)
                && self.knows_grant(Some(paired), &card.id)
            {
                let was_grant = self.held_grant(Some(paired), &card.id);
                let paired = paired.to_owned();
                self.grant_observations
                    .retire(Some(&paired), &card.id, None, was_grant);
            }
        }
    }

    fn list_flags(&self, computer: Option<&str>) -> ListFlags {
        match computer {
            None => ListFlags {
                read: self.read,
                failed: self.failed.is_some(),
            },
            Some(computer) => self
                .listed_on(computer)
                .map_or(ListFlags::default(), |list| ListFlags {
                    read: list.read,
                    failed: list.failed.is_some(),
                }),
        }
    }

    pub(super) fn remember_list_flags(&mut self, computer: Option<&str>) {
        let flags = self.list_flags(computer);
        self.grant_observations.route_mut(computer).flags = flags;
    }

    /// Notices a public failure before a successful list can erase the flag.
    pub(super) fn stamp_public_list_failure(&mut self, computer: Option<&str>) -> bool {
        let flags = self.list_flags(computer);
        let shadow = self.grant_observations.route(computer);
        let failure = match shadow {
            None => flags.failed,
            Some(shadow) => {
                (!shadow.flags.failed && flags.failed)
                    || (shadow.fresh.is_some() && shadow.flags.read && !flags.read)
            }
        };
        if failure {
            self.stamp_list_failure(computer);
            self.grant_observations.route_mut(computer).flags = flags;
        }
        failure
    }

    pub(super) fn stamp_list_failure(&mut self, computer: Option<&str>) {
        self.grant_observations
            .retire_route(computer, self.held_grants(computer));
        let route = self.grant_observations.route_mut(computer);
        route.list_failure = route.invalidated;
        route.fresh = None;
    }

    pub(super) fn invalidate_untyped(&mut self, computer: Option<&str>, update: &Update) {
        match update {
            Update::All(cards) => {
                let mut grants = self.held_grants(computer);
                grants.extend(
                    cards
                        .iter()
                        .filter(|card| card.is_framed())
                        .map(|card| card.id.clone()),
                );
                let mut ids = grants.clone();
                if let Some(known) = self.grant_observations.route(computer) {
                    ids.extend(known.entries.keys().cloned());
                }
                for id in ids {
                    self.grant_observations
                        .retire(computer, &id, None, grants.contains(&id));
                }
                self.invalidate_displaced(computer, cards.iter());
            }
            Update::Changed(card) => {
                if card.is_framed() || self.knows_grant(computer, &card.id) {
                    let was_grant = card.is_framed() || self.held_grant(computer, &card.id);
                    self.grant_observations
                        .retire(computer, &card.id, None, was_grant);
                }
                self.invalidate_displaced(computer, [&**card]);
            }
            Update::Removed(id) => {
                // A read already in flight could contain an id we have never
                // seen. With no grant or such a read, keep no grant entry.
                if self.watch_veto(computer, id) {
                    let was_grant = self.held_grant(computer, id);
                    self.grant_observations
                        .retire(computer, id, None, was_grant);
                }
            }
            Update::Failed(_) => {}
        }
    }

    pub(super) fn invalidate_untyped_forget(&mut self, id: &str) {
        let computer = self.computer_of(id);
        if self.knows_grant(computer, id) {
            let was_grant = self.held_grant(computer, id);
            let computer = computer.map(str::to_owned);
            self.grant_observations
                .retire(computer.as_deref(), id, None, was_grant);
        }
    }
}

#[cfg(test)]
mod tests;
