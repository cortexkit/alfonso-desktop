use std::collections::BTreeMap;

use super::super::served_time::Reading;
use super::corroboration::same_pending_grant;
use super::{Approvals, Card, ListEvidence, Update};
use crate::fleet_secret_card::paired;

/// A delivery from the consent watch, including notices that only retire reviews.
pub struct WatchDelivery {
    pub(in crate::wire::consent) event: WatchEvent,
    pub(in crate::wire::consent) epoch: Option<u64>,
    /// When what it reports arrived, in the order of its connection owner's
    /// [`super::super::Received`]: for a full list, before its read was
    /// asked for.
    pub(in crate::wire::consent) received: u64,
    /// What it told of the clock of the computer whose list it is about.
    pub(in crate::wire::consent) clock: Option<Reading>,
}

pub(in crate::wire::consent) enum WatchEvent {
    All(ListEvidence),
    Changed {
        card: Box<Card>,
        authoritative: bool,
    },
    Removed(String),
    Failed(String),
    Retire(Option<String>),
}

impl WatchDelivery {
    /// Only a new full list can replace the cards from an old declaration.
    pub fn is_full_list(&self) -> bool {
        matches!(self.event, WatchEvent::All(_))
    }

    /// The local consumer epoch at subscription; paired deliveries have none.
    pub fn epoch(&self) -> Option<u64> {
        self.epoch
    }

    /// The mark of when what it reports arrived
    /// ([`super::super::Received::mark`]).
    pub fn received(&self) -> u64 {
        self.received
    }

    /// What it told of the clock of the computer whose list it is about, for
    /// [`Approvals::learn_clock`].
    pub fn clock(&self) -> Option<Reading> {
        self.clock
    }

    /// The same delivery, marked as arriving at `received`: for tests that
    /// have no watch.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn received_for_tests(self, received: u64) -> Self {
        Self { received, ..self }
    }

    /// The id the watch explicitly reported as no longer pending, if any.
    pub fn departed(&self) -> Option<&str> {
        match &self.event {
            WatchEvent::Changed { card, .. } if card.state != "pending" => Some(&card.id),
            WatchEvent::Removed(id) => Some(id),
            _ => None,
        }
    }

    /// The full list a watch delivers after a reread, its `pages` read in
    /// order as the watch reads them, over this computer's connection at
    /// `epoch` (none for a paired computer's list): for tests that have no
    /// watch.
    #[cfg(any(test, feature = "test-support"))]
    pub fn listed_for_tests(pages: &[&[u8]], epoch: Option<u64>) -> Result<Self, String> {
        let mut list = ListEvidence::default();
        for page in pages {
            let sent = std::time::Instant::now();
            list.fold_page(page, super::ListPageMode::Display, |_| {})?;
            list.page_asked_at(sent);
        }
        Ok(Self {
            clock: list.clock,
            event: WatchEvent::All(list),
            epoch,
            received: 0,
        })
    }

    /// What a watch delivers when it was lost (`id` none) or when what it
    /// said about card `id` couldn't be read: for tests that have no watch.
    #[cfg(any(test, feature = "test-support"))]
    pub fn retired_for_tests(id: Option<&str>, epoch: Option<u64>) -> Self {
        Self {
            event: WatchEvent::Retire(id.map(str::to_owned)),
            epoch,
            received: 0,
            clock: None,
        }
    }
}

impl Approvals {
    /// Applies a current watch delivery. The caller checks that the watch is
    /// still on the selected connection, independently of grant facts.
    /// `deadline_computer` names the issuer only when those facts are known,
    /// even for this computer's own list. No fleet card it carries is
    /// served as something an answer may act on
    /// ([`Self::apply_watch_delivery_at`]).
    pub fn apply_watch_delivery(
        &mut self,
        computer: Option<&str>,
        deadline_computer: Option<&str>,
        delivery: WatchDelivery,
    ) -> bool {
        self.apply_watch_event(computer, deadline_computer, delivery.event)
    }

    /// Applies a watch delivery as [`Self::apply_watch_delivery`] does, and
    /// keeps what it says of the fleet cards on its list. `generation` is
    /// the list's current generation when the delivery came over it (the
    /// epoch of this computer's connection, or the paired link's binding),
    /// none when it didn't.
    ///
    /// A fleet card the delivery holds once, pending, on a list that read
    /// whole, is served over that generation; a card it serves again over
    /// the same generation keeps its standing. A delivery that holds a card
    /// twice, comes over no current generation, removes a card or says its
    /// watch was lost or failed takes the standing of what it names (every
    /// card on its list, for a loss or a full list), while the cards stay
    /// shown. Returns whether anything shown or served changed.
    pub fn apply_watch_delivery_at(
        &mut self,
        computer: Option<&str>,
        deadline_computer: Option<&str>,
        generation: Option<u64>,
        delivery: WatchDelivery,
    ) -> bool {
        self.apply_watch_event_at(computer, deadline_computer, generation, delivery.event)
    }

    /// Applies a watch delivery as [`Self::apply_watch_delivery_at`] does
    /// for paired computer `route.computer()`'s list, over `route`, the
    /// link its binding holds now at the binding's number.
    ///
    /// A delivery over a link other than the one that computer's last
    /// delivery came over, at the same binding number or another, first
    /// ends the standing of every fleet card its list held: what the old
    /// link served is no authority over the new one. The cards stay shown.
    ///
    /// Only the cards the delivery itself covers keep what a signed Allow
    /// needs of it ([`paired::Served`]): each card a full list holds once,
    /// pending, or the one card a pending update names. Each capture holds
    /// the filing, that link's allocation and an observation of its own,
    /// and lasts as long as its card keeps the standing it was captured
    /// under; a card covered again with the same filing over the same link
    /// keeps it, and one changed in place, served afresh or served over
    /// another link is captured anew. A delivery about other cards, or one
    /// that removes or retires cards, captures nothing. Returns whether
    /// anything shown, served or captured changed.
    pub fn apply_paired_watch_delivery(
        &mut self,
        route: &super::LiveRoute,
        deadline_computer: Option<&str>,
        delivery: WatchDelivery,
    ) -> bool {
        let super::RouteGeneration::Paired(number) = route.generation() else {
            return false;
        };
        let computer = route.computer().to_owned();
        let link = route.identity();
        let replaced = self
            .fleet_paired_links
            .get(&computer)
            .is_some_and(|held| *held != link);
        let before = self.fleet_served.len();
        if replaced {
            self.fleet_served
                .retain(|_, (feed, ..)| feed.as_deref() != Some(computer.as_str()));
        }
        let retired = self.fleet_served.len() != before;
        self.fleet_paired_links.insert(computer.clone(), link);
        let covered = Fleet::of(&delivery.event).covered();
        let received = delivery.received;
        let changed = self.apply_watch_event_at(
            Some(&computer),
            deadline_computer,
            Some(number),
            delivery.event,
        );
        self.capture_paired(&computer, &covered, route, received) || changed || retired
    }

    /// Keeps, for each card in `covered` that `computer`'s list serves now,
    /// what a delivery over `route` captures, unless what it holds already
    /// is that; forgets every capture whose card lost the standing it was
    /// captured under. Each card the delivery covers with a capture is
    /// marked as shown by it, at `received` ([`Self::fleet_paired_shown`]).
    /// Returns whether any capture changed.
    fn capture_paired(
        &mut self,
        computer: &str,
        covered: &[String],
        route: &super::LiveRoute,
        received: u64,
    ) -> bool {
        let served = &self.fleet_served;
        let before = self.fleet_paired.len();
        self.fleet_paired.retain(|id, (captured, _)| {
            served
                .get(id)
                .is_some_and(|(feed, _, standing)| feed.is_some() && standing == captured)
        });
        let mut changed = self.fleet_paired.len() != before;
        for id in covered {
            let Some(standing) = self
                .fleet_served
                .get(id)
                .filter(|(feed, ..)| feed.as_deref() == Some(computer))
                .map(|(_, _, standing)| *standing)
            else {
                continue;
            };
            let Some(card) = self.cards.get(id) else {
                continue;
            };
            // Settings also needs proof of which link supplied the card,
            // but only a saved key needs the request to the Credential Vault.
            if card.fleet.is_none() {
                self.fleet_paired.remove(id);
                continue;
            }
            let held = self
                .fleet_paired
                .get(id)
                .is_some_and(|(captured, held)| *captured == standing && held.serves(card, route));
            if held {
                // A card shown again by a delivery received after a reply
                // is news to whoever waits on that order.
                changed |= self.fleet_paired_seen.insert(id.clone(), received) != Some(received);
                continue;
            }
            self.fleet_observations += 1;
            changed = true;
            match paired::Served::from_watch(card, route, self.fleet_observations) {
                Some(capture) => {
                    self.fleet_paired.insert(id.clone(), (standing, capture));
                    self.fleet_paired_seen.insert(id.clone(), received);
                }
                None => {
                    self.fleet_paired.remove(id);
                }
            }
        }
        let captured = &self.fleet_paired;
        self.fleet_paired_seen
            .retain(|id, _| captured.contains_key(id));
        changed
    }

    /// Applies `update` as a watch delivery over `generation` of the list
    /// of `computer` (none for this computer's) would: for pictures and
    /// tests that have no watch. A full list is one page holding the cards.
    pub fn apply_served(
        &mut self,
        computer: Option<&str>,
        generation: Option<u64>,
        update: Update,
    ) -> bool {
        let event = match update {
            Update::All(cards) => WatchEvent::All(ListEvidence::listing(cards)),
            Update::Changed(card) => WatchEvent::Changed {
                card,
                authoritative: false,
            },
            Update::Removed(id) => WatchEvent::Removed(id),
            Update::Failed(reason) => WatchEvent::Failed(reason),
        };
        self.apply_watch_event_at(computer, None, generation, event)
    }

    pub(in crate::wire::consent) fn apply_watch_event(
        &mut self,
        computer: Option<&str>,
        deadline_computer: Option<&str>,
        event: WatchEvent,
    ) -> bool {
        self.apply_watch_event_at(computer, deadline_computer, None, event)
    }

    pub(in crate::wire::consent) fn apply_watch_event_at(
        &mut self,
        computer: Option<&str>,
        deadline_computer: Option<&str>,
        generation: Option<u64>,
        event: WatchEvent,
    ) -> bool {
        let fleet = Fleet::of(&event);
        let shown = self.apply_display_event(computer, deadline_computer, event);
        let served = self.serve_fleet(computer, generation, fleet);
        shown || served
    }

    /// What `fleet` says of the fleet cards on the list of `computer`, kept
    /// after the delivery was shown. Returns whether any card's standing
    /// changed.
    fn serve_fleet(
        &mut self,
        computer: Option<&str>,
        generation: Option<u64>,
        fleet: Fleet,
    ) -> bool {
        let before = self.fleet_served.clone();
        let on_list = |feed: &Option<String>| feed.as_deref() == computer;
        let (retired, served) = match fleet {
            Fleet::Lost => (None, Vec::new()),
            Fleet::Ended(ids) => (Some(ids), Vec::new()),
            Fleet::Listed(ids) => (None, ids),
            Fleet::Changed(id) => (Some(vec![id.clone()]), vec![id]),
        };
        match retired {
            // Every card on the list, but those served again over the
            // generation they stand on.
            None => self.fleet_served.retain(|id, (feed, at, _)| {
                !on_list(feed) || (served.contains(id) && generation == Some(*at))
            }),
            Some(ids) => self.fleet_served.retain(|id, (feed, at, _)| {
                !on_list(feed)
                    || !ids.contains(id)
                    || (served.contains(id) && generation == Some(*at))
            }),
        }
        if let Some(generation) = generation {
            for id in served {
                let fleet_here = self.held_on(&id, computer)
                    && self
                        .cards
                        .get(&id)
                        .is_some_and(|card| card.fleet.is_some() || card.plan.is_some());
                if fleet_here && !self.fleet_served.contains_key(&id) {
                    self.fleet_observations += 1;
                    self.fleet_served.insert(
                        id,
                        (
                            computer.map(str::to_owned),
                            generation,
                            self.fleet_observations,
                        ),
                    );
                }
            }
        }
        let (cards, there) = (&self.cards, &self.there);
        self.fleet_served
            .retain(|id, (feed, ..)| cards.contains_key(id) && there.get(id) == feed.as_ref());
        self.fleet_served != before
    }

    fn apply_display_event(
        &mut self,
        computer: Option<&str>,
        deadline_computer: Option<&str>,
        event: WatchEvent,
    ) -> bool {
        let update = match event {
            WatchEvent::Retire(id) => {
                self.invalidate_watch_item(computer, id.as_deref());
                return self.retire_flow_reviews(computer, id.as_deref());
            }
            WatchEvent::All(list) => {
                self.stamp_public_list_failure(computer);
                self.invalidate_watch_list(computer, deadline_computer, &list);
                Update::All(list.cards)
            }
            WatchEvent::Changed {
                card,
                authoritative,
            } => {
                self.stamp_public_list_failure(computer);
                let id = &card.id;
                let held_grant = self.held_grant(computer, id);
                if held_grant && let Some(issuer) = deadline_computer {
                    self.grant_observations
                        .remember_carrier_deadline(issuer, &card);
                }
                let exact =
                    authoritative && held_grant && same_pending_grant(&self.cards[id], &card);
                if !exact && (card.is_framed() || self.knows_grant(computer, id)) {
                    self.grant_observations.retire(
                        computer,
                        id,
                        None,
                        card.is_framed() || held_grant,
                    );
                }
                self.invalidate_displaced(computer, [&*card]);
                Update::Changed(card)
            }
            WatchEvent::Removed(id) => {
                self.stamp_public_list_failure(computer);
                self.invalidate_watch_item(computer, Some(&id));
                Update::Removed(id)
            }
            WatchEvent::Failed(reason) => {
                if !self.stamp_public_list_failure(computer) {
                    self.stamp_list_failure(computer);
                }
                Update::Failed(reason)
            }
        };
        let changed = self.apply_on_display(computer, update);
        self.remember_list_flags(computer);
        changed
    }

    fn invalidate_watch_list(
        &mut self,
        computer: Option<&str>,
        deadline_computer: Option<&str>,
        list: &ListEvidence,
    ) {
        let mut grants = self.held_grants(computer);
        grants.extend(
            list.cards
                .iter()
                .filter(|card| card.is_framed())
                .map(|card| card.id.clone()),
        );
        let mut frames = BTreeMap::new();
        for card in list.cards.iter().filter(|card| card.is_framed()) {
            if self.held_grant(computer, &card.id)
                && let Some(issuer) = deadline_computer
            {
                self.grant_observations
                    .remember_carrier_deadline(issuer, card);
            }
            frames.insert(card.id.as_str(), card);
        }
        for id in list.conflicts().filter(|id| !grants.contains(*id)) {
            self.invalidate_watch_item(computer, Some(id));
        }
        if list.invalidated {
            self.grant_observations.retire_route(computer, grants);
        } else {
            for id in grants {
                let exact = list.authoritative(&id)
                    && self.held_grant(computer, &id)
                    && frames
                        .get(id.as_str())
                        .is_some_and(|row| same_pending_grant(&self.cards[&id], row));
                if !exact {
                    self.grant_observations.retire(computer, &id, None, true);
                }
            }
        }
        self.invalidate_displaced(computer, list.cards.iter());
    }

    pub(super) fn invalidate_watch_item(&mut self, computer: Option<&str>, id: Option<&str>) {
        if let Some(id) = id {
            if self.watch_veto(computer, id) {
                let was_grant = self.held_grant(computer, id);
                self.grant_observations
                    .retire(computer, id, None, was_grant);
            }
        } else {
            self.grant_observations
                .retire_route(computer, self.held_grants(computer));
        }
    }

    pub(super) fn watch_veto(&self, computer: Option<&str>, id: &str) -> bool {
        // Only a display-capable read could introduce an unseen id after its removal.
        self.knows_grant(computer, id)
            || self
                .grant_observations
                .route(computer)
                .is_some_and(|route| route.issued_read)
    }
}

/// What a watch delivery says of the fleet cards on its list, read before
/// the delivery is shown. The grant evidence a delivery carries plays no
/// part: a fleet card stands only on being listed once, pending.
enum Fleet {
    /// The watch was lost or failed, or a list couldn't be read: no card on
    /// the list stands any more.
    Lost,
    /// These cards left the list, or the delivery about them couldn't be
    /// read.
    Ended(Vec<String>),
    /// A full list, with the fleet cards it holds once and pending: those
    /// stand, and no other card on the list does.
    Listed(Vec<String>),
    /// One fleet card, pending, delivered on its own.
    Changed(String),
}

impl Fleet {
    /// The fleet cards the delivery itself holds pending: each card a full
    /// list holds once, or the one a pending update names; none for a
    /// delivery that removes, retires or fails.
    fn covered(&self) -> Vec<String> {
        match self {
            Self::Listed(ids) => ids.clone(),
            Self::Changed(id) => vec![id.clone()],
            Self::Lost | Self::Ended(_) => Vec::new(),
        }
    }

    fn of(event: &WatchEvent) -> Self {
        let waits =
            |card: &Card| card.state == "pending" && (card.fleet.is_some() || card.plan.is_some());
        match event {
            WatchEvent::Retire(None) | WatchEvent::Failed(_) => Self::Lost,
            WatchEvent::Retire(Some(id)) | WatchEvent::Removed(id) => Self::Ended(vec![id.clone()]),
            WatchEvent::Changed { card, .. } if waits(card) => Self::Changed(card.id.clone()),
            WatchEvent::Changed { card, .. } => Self::Ended(vec![card.id.clone()]),
            WatchEvent::All(list) => Self::Listed(
                list.cards
                    .iter()
                    .filter(|card| waits(card) && list.once(&card.id))
                    .map(|card| card.id.clone())
                    .collect(),
            ),
        }
    }
}

/// A checked row supplied directly by the grant rule tests instead of a watch stream.
#[cfg(test)]
pub(crate) enum WatchItem {
    Changed(Box<Card>),
}

#[cfg(test)]
impl Approvals {
    pub(crate) fn watch_item(
        &mut self,
        route: &super::LiveRoute,
        conn: &super::Conn,
        item: WatchItem,
        live: &dyn super::LiveRoutes,
        rules: &super::Rules,
    ) -> Option<bool> {
        let route = super::ReadRoute::checked(route, conn, live, rules)?;
        let WatchItem::Changed(card) = item;
        Some(self.apply_watch_event(
            route.paired_computer(),
            Some(route.connection.computer()),
            WatchEvent::Changed {
                card,
                authoritative: true,
            },
        ))
    }

    pub(crate) fn watch_item_unreadable(
        &mut self,
        route: &super::LiveRoute,
        conn: &super::Conn,
        id: Option<&str>,
        live: &dyn super::LiveRoutes,
        rules: &super::Rules,
    ) -> Option<()> {
        let route = super::ReadRoute::checked(route, conn, live, rules)?;
        self.apply_watch_event(
            route.paired_computer(),
            None,
            WatchEvent::Retire(id.map(str::to_owned)),
        );
        Some(())
    }
}
