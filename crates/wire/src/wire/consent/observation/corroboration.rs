use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, atomic::AtomicU64};

use super::{Approvals, Card, Conn, LiveRoute, LiveRoutes, Rules};
use super::{ObservedRead, ReadEvidence, ReadKind, ReadRoute, ReadStart};

/// Identifies one in-flight grant list without exposing its ordering number.
#[derive(Clone)]
pub struct GrantListFlight {
    origin: Arc<AtomicU64>,
    computer: Option<String>,
    number: u64,
}

impl PartialEq for GrantListFlight {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin) && self.number == other.number
    }
}

impl Eq for GrantListFlight {}

impl Approvals {
    /// Starts a full list that can corroborate displayed grants but cannot update the display.
    pub fn begin_grant_list(
        &self,
        route: &LiveRoute,
        conn: &Conn,
        live: &dyn LiveRoutes,
        rules: &Rules,
    ) -> Option<(ReadStart, GrantListFlight)> {
        let route = ReadRoute::checked(route, conn, live, rules)?;
        let computer = route.paired_computer().map(str::to_owned);
        let start = self.read_start(route, ReadKind::List, false);
        let flight = GrantListFlight {
            origin: start.origin.clone(),
            computer,
            number: start.number,
        };
        Some((start, flight))
    }

    /// Checks ordering only. The caller still checks the visit and the live connection.
    pub fn can_join_grant_list(
        &self,
        flight: &GrantListFlight,
        computer: Option<&str>,
        id: &str,
    ) -> bool {
        Arc::ptr_eq(&flight.origin, &self.grant_observations.origin)
            && flight.computer.as_deref() == computer
            && self
                .grant_observations
                .route(computer)
                .is_none_or(|current| {
                    flight.number >= current.full_list
                        && flight.number > current.latest_event(id)
                        && flight.number > current.list_failure
                })
    }

    /// Applies a completed grant list to the current filing route, returning only the ids
    /// corroborated by this read. A stale or unsuccessful read corroborates nothing.
    pub fn settle_grant_list(
        &mut self,
        route: &LiveRoute,
        start: ReadStart,
        reply: ObservedRead,
        live: &dyn LiveRoutes,
        rules: &Rules,
        now_ms: i64,
    ) -> BTreeSet<String> {
        let Some(route) = ReadRoute::selected(route, live, rules) else {
            return BTreeSet::new();
        };
        self.settle_grant_list_on(route, start, reply, now_ms)
    }

    fn settle_grant_list_on(
        &mut self,
        route: ReadRoute,
        start: ReadStart,
        reply: ObservedRead,
        now_ms: i64,
    ) -> BTreeSet<String> {
        let mut observed = BTreeSet::new();
        let computer = route.paired_computer();
        let flags = self.list_flags(computer);
        if start.display
            || !start.matches_reply(&self.grant_observations, &route, &reply)
            || !flags.read
            || flags.failed
        {
            return observed;
        }
        let Some(current) = self.grant_observations.route(computer) else {
            return observed;
        };
        let event = start.number;
        if event < current.full_list {
            return observed;
        }
        let list = match reply.evidence {
            ReadEvidence::List(list) if event > current.invalidated => list,
            ReadEvidence::List(_) | ReadEvidence::ListFailed(_) => {
                self.retire_grant_list_entries(computer, event, true);
                return observed;
            }
            ReadEvidence::Get(_) => return observed,
        };

        let grants: BTreeSet<_> = self
            .held_grants(computer)
            .into_iter()
            .filter(|id| current.latest_event(id) <= event)
            .collect();
        let mut rows = BTreeMap::new();
        for card in &list.cards {
            if grants.contains(&card.id) {
                // A valid delivery deadline can keep an earlier answer on record,
                // even when the list does not confirm the displayed card.
                self.grant_observations.remember_deadline(&route, card);
                rows.insert(card.id.as_str(), card);
            }
        }
        if list.invalidated {
            self.retire_grant_list_entries(computer, event, false);
            let current = self.grant_observations.route_mut(computer);
            current.invalidated = current.invalidated.max(event);
            current.list_failure = current.list_failure.max(event);
            return observed;
        }

        for id in grants {
            if list.authoritative(&id)
                && rows
                    .get(id.as_str())
                    .is_some_and(|row| same_pending_grant(&self.cards[&id], row))
                && self.can_verify_filing(computer, &id, now_ms)
            {
                let told = rows[id.as_str()].served_takes_list();
                self.learn_takes_list(computer, vec![(id.clone(), told)]);
                self.observe_displayed_grant(&route, event, &id, false, list.issue_time(&id));
                observed.insert(id);
            } else {
                self.grant_observations
                    .retire(computer, &id, Some(event), true);
            }
        }
        let current = self.grant_observations.route_mut(computer);
        current.full_list = event;
        if event > current.list_failure {
            current.fresh = Some(route);
        }
        observed
    }

    fn retire_grant_list_entries(
        &mut self,
        computer: Option<&str>,
        event: u64,
        observed_only: bool,
    ) {
        let current = self.grant_observations.route(computer).unwrap();
        if current.invalidated > event {
            return;
        }
        let ids: Vec<_> = current
            .entries
            .iter()
            .filter(|(_, entry)| {
                entry.event <= event && (!observed_only || entry.observation.is_some())
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.grant_observations
                .retire(computer, &id, Some(event), false);
        }
    }
}

pub(super) fn same_pending_grant(held: &Card, incoming: &Card) -> bool {
    held.state == "pending"
        && incoming.has_positive_grant_identity()
        && held.has_positive_grant_identity()
        && held
            .grant_frame_fingerprint()
            .is_some_and(|frame| incoming.grant_frame_fingerprint() == Some(frame))
        && held == incoming
}
