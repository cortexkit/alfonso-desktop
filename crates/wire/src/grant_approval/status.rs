use std::sync::{Arc, Mutex, Weak};

use chrono::TimeZone;
use serde_json::json;

use super::{
    Current, Opening, Rules,
    checks::SlotKey,
    slots::{State, StatusBasis},
};
use crate::{
    approval_registration::{LiveRoute, LiveRoutes, RouteGeneration, Rules as Registration},
    wire::{
        Op, call_options,
        conn::{CancelWrite, Write},
        consent::{
            Approvals,
            observation::{ReadKind, ReadStart},
            served_time::Reading,
        },
    },
};

/// The live owners for an explicit grant status read. The read can update the
/// card, but it does not change the route's list flags or send an answer.
pub struct StatusContext<'a, Z> {
    pub approvals: &'a mut Approvals,
    pub registration: &'a Registration,
    pub routes: &'a dyn LiveRoutes,
    pub zone: &'a Z,
}

impl<Z> StatusContext<'_, Z> {
    fn current(&self, now_ms: i64) -> Current<'_, Z> {
        Current {
            approvals: self.approvals,
            registration: self.registration,
            routes: self.routes,
            zone: self.zone,
            now_ms,
        }
    }
}

/// One status query about an earlier answer, to the computer that answer went
/// to. Only this query declares grant-card support; it does not retry the
/// answer.
#[must_use]
pub struct StatusRead {
    state: Weak<Mutex<State>>,
    basis: StatusBasis,
    start: ReadStart,
    write: Write,
    automatic: Option<AutomaticClaim>,
}

/// The features the read declares: the card's own, and the computer's time.
/// A permission card's are every permission card's.
fn features(answer: &'static [&'static str]) -> Vec<&'static str> {
    use crate::wire::consent::HOUR_FEATURE;
    let time = crate::wire::consent::served_time::FEATURE;
    if answer.contains(&crate::wire::consent::GRANT_HOUR_FEATURE) {
        return answer.to_vec();
    }
    if answer.contains(&HOUR_FEATURE) {
        return answer.iter().copied().chain([time]).collect();
    }
    if answer.contains(&crate::wire::consent::GRANT_FEATURES[0]) {
        return FEATURES.to_vec();
    }
    answer.iter().copied().chain([time]).collect()
}

const FEATURES: [&str; 6] = [
    crate::wire::consent::GRANT_FEATURES[0],
    crate::wire::consent::GRANT_FEATURES[1],
    crate::wire::consent::GRANT_FEATURES[2],
    crate::wire::consent::GRANT_FEATURES[3],
    crate::wire::consent::CHOICES_FEATURE,
    crate::wire::consent::served_time::FEATURE,
];

/// Where an answer that was lost in transport stands, for a caller deciding
/// what to tell the person. It authorizes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostAnswer {
    /// The one automatic status read has not ended yet, or is still due.
    Checking,
    /// The automatic read ended without settling the answer. Only a manual
    /// check through [`Rules::begin_status`] remains.
    Unconfirmed,
}

/// Held by an automatic read for its whole life. However the read ends,
/// whether dropped, failed, malformed or not matching, dropping this records
/// that the attempt has used its one automatic read. A read that settled or
/// released the attempt leaves nothing to record.
struct AutomaticClaim {
    state: Weak<Mutex<State>>,
    basis: StatusBasis,
}

impl Drop for AutomaticClaim {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state.lock().unwrap().automatic_ended(&self.basis);
        }
    }
}

/// A completed status query, tied to the read that issued it.
#[must_use]
pub struct StatusResult {
    read: StatusRead,
    body: Option<Vec<u8>>,
    sent: std::time::Instant,
    tick: Option<crate::wire::consent::observation::Tick>,
}

impl StatusResult {
    /// Whether the card's computer answered at all.
    pub fn answered(&self) -> bool {
        self.body.is_some()
    }
}

impl StatusRead {
    pub async fn run(self) -> StatusResult {
        self.run_with(Default::default()).await
    }

    pub async fn run_with(self, declarations: crate::wire::consent::Features) -> StatusResult {
        let sent = std::time::Instant::now();
        let tick = crate::wire::consent::observation::Tick::now();
        let mut params = json!({
            "elicitationId": self.basis.facts.key.id,
            "clientFeatures": features(self.basis.facts.answer_features),
        });
        declarations.add_recovery(self.write.conn(), &mut params);
        let body = self
            .write
            .read(Op::ConsentGet, &params, call_options())
            .await
            .ok();
        StatusResult {
            read: self,
            body,
            sent,
            tick,
        }
    }
}

/// Where a card read about an answer can go now.
enum Reach {
    Route(LiveRoute),
    /// Nothing reaches the computer now. It may connect again.
    NotConnected,
    /// That computer was paired anew since: what it says now is no answer to
    /// what was sent under the earlier pairing.
    PairedAnew,
}

impl StatusBasis {
    /// The connection there is now to the computer the answer went to, under
    /// the same pairing. It can be a later one than the answer went over: an
    /// answer is mostly lost because its own connection broke.
    fn reach<Z>(&self, live: &StatusContext<'_, Z>) -> Reach {
        let facts = &self.facts;
        let route = match facts.route.generation() {
            RouteGeneration::Here(_) => live.routes.here(),
            RouteGeneration::Paired(_) => {
                match live.registration.pairing_identity(&facts.key.computer) {
                    None => return Reach::NotConnected,
                    Some(pairing) if Some(&pairing) != facts.pairing.as_ref() => {
                        return Reach::PairedAnew;
                    }
                    Some(_) => live.routes.paired(&facts.key.computer),
                }
            }
        };
        route
            .filter(|route| route.computer() == facts.key.computer)
            .map_or(Reach::NotConnected, Reach::Route)
    }

    fn live_route<Z>(&self, live: &StatusContext<'_, Z>) -> Option<LiveRoute> {
        match self.reach(live) {
            Reach::Route(route) => Some(route),
            Reach::NotConnected | Reach::PairedAnew => None,
        }
    }
}

impl Rules {
    /// Begin a single status read over the connection there is now to the
    /// computer the answer went to, even if its list is no longer fresh. A
    /// read issued before the loss cannot release the slot.
    pub fn begin_status(
        &mut self,
        live: &mut StatusContext<'_, impl TimeZone>,
        now_ms: i64,
        computer: &str,
        id: &str,
    ) -> Option<StatusRead> {
        self.recheck(&live.current(now_ms));
        let key = SlotKey {
            computer: computer.into(),
            id: id.into(),
        };
        let basis = self.state.lock().unwrap().status_basis(&key)?;
        self.status_on(live, basis, None)
    }

    /// Begin the one status read an answer lost in transport gets without a
    /// press, for either decision. Call it on each poll with the computer and
    /// card the answer was for; it returns a read at most once per uncertain
    /// attempt, and never while the write is outstanding or after the slot
    /// was freed or settled.
    ///
    /// The read goes only to the computer the answer was sent to, under the
    /// same pairing. While that computer isn't connected the read stays due,
    /// for the poll after it connects again. Once it was paired anew the read
    /// is used up without sending, so [`Self::lost_answer`] can report the
    /// answer as unconfirmed.
    pub fn begin_automatic_status(
        &mut self,
        live: &mut StatusContext<'_, impl TimeZone>,
        now_ms: i64,
        computer: &str,
        id: &str,
    ) -> Option<StatusRead> {
        self.recheck(&live.current(now_ms));
        let key = SlotKey {
            computer: computer.into(),
            id: id.into(),
        };
        let due = self.state.lock().unwrap().status_basis(&key)?;
        if matches!(due.reach(live), Reach::NotConnected) {
            return None;
        }
        // Claiming under the same lock that names the attempt means the read
        // can only ever be charged to the attempt it was begun for.
        let basis = self.state.lock().unwrap().claim_automatic(&key)?;
        let claim = AutomaticClaim {
            state: Arc::downgrade(&self.state),
            basis: basis.clone(),
        };
        self.status_on(live, basis, Some(claim))
    }

    /// Read the card `opening` shows once more, over the route it was read
    /// on. What its computer takes can change while the card stays the same,
    /// so a review asks again when it is looked at and before it is allowed.
    pub fn begin_reread(
        &mut self,
        live: &mut StatusContext<'_, impl TimeZone>,
        now_ms: i64,
        opening: &Opening,
    ) -> Option<StatusRead> {
        self.recheck(&live.current(now_ms));
        if !self.holds(opening) {
            return None;
        }
        // No attempt has this number, so the reply settles or frees none.
        let basis = StatusBasis {
            token: 0,
            facts: opening.facts.clone(),
        };
        self.status_on(live, basis, None)
    }

    /// Whether an answer lost in transport is still being checked or is now
    /// unconfirmed. None when no answer to this card is uncertain. This reads
    /// only, and starts or authorizes nothing.
    pub fn lost_answer(&self, computer: &str, id: &str) -> Option<LostAnswer> {
        self.state.lock().unwrap().lost_answer(&SlotKey {
            computer: computer.into(),
            id: id.into(),
        })
    }

    /// Whether [`Self::begin_status`] could read now for the answer to this
    /// card. False only while its computer isn't connected, and once it was
    /// paired anew. This reads only.
    pub fn status_reaches(
        &self,
        live: &StatusContext<'_, impl TimeZone>,
        computer: &str,
        id: &str,
    ) -> bool {
        let key = SlotKey {
            computer: computer.into(),
            id: id.into(),
        };
        let basis = self.state.lock().unwrap().status_basis(&key);
        basis.is_none_or(|basis| basis.live_route(live).is_some())
    }

    fn status_on(
        &self,
        live: &mut StatusContext<'_, impl TimeZone>,
        basis: StatusBasis,
        automatic: Option<AutomaticClaim>,
    ) -> Option<StatusRead> {
        let route = basis.live_route(live)?;
        let conn = route.conn()?;
        let start = live.approvals.begin_read(
            &route,
            conn,
            ReadKind::Get(basis.facts.key.id.clone()),
            live.routes,
            live.registration,
        )?;
        Some(StatusRead {
            state: Arc::downgrade(&self.state),
            basis,
            start,
            write: Write::new(conn.clone(), Arc::new(CancelWrite::default())),
            automatic,
        })
    }

    /// Apply the read once and update the slot only if that same observation
    /// was authoritative. Returns whether the displayed state changed, or
    /// None for a stale completion. No status read reports an accepted answer.
    pub fn status_finished(
        &mut self,
        live: &mut StatusContext<'_, impl TimeZone>,
        now_ms: i64,
        result: StatusResult,
    ) -> Option<bool> {
        self.recheck(&live.current(now_ms));
        let StatusRead {
            basis,
            start,
            write,
            state,
            automatic,
        } = result.read;
        if !state.ptr_eq(&Arc::downgrade(&self.state)) {
            return None;
        }
        let route = basis.live_route(live)?;
        let parsed = start.parse_get_at(result.body.as_deref(), result.tick)?;
        let matched = parsed.grant_get().and_then(|card| {
            let answered = match card.state.as_str() {
                "answered" => true,
                "pending" => false,
                _ => return None,
            };
            (card.id == basis.facts.key.id
                && basis.facts.carrier.proves_equal(card.grant_carrier()?))
            .then_some(answered)
        });
        // Keep the eligibility decision tied to this read. If the slot
        // becomes uncertain during application, this read predates that loss.
        let matched = matched.filter(|_| {
            self.state
                .lock()
                .unwrap()
                .status_began_after_loss(&basis, &start)
        });
        let changed = live.approvals.apply_observed(
            &route,
            write.conn(),
            start,
            parsed,
            live.routes,
            live.registration,
        )?;
        if let Some(answered) = matched {
            self.state.lock().unwrap().apply_status(&basis, answered);
            if answered {
                self.under_way.over(&basis.facts.kept_key());
            }
        }
        // The reply came over the link that the check above found current.
        let told = result
            .body
            .as_deref()
            .and_then(|body| Reading::of_card(body, result.sent));
        let paired = match basis.facts.route.generation() {
            RouteGeneration::Here(_) => None,
            RouteGeneration::Paired(_) => Some(basis.facts.key.computer.as_str()),
        };
        let clock = live.approvals.learn_clock(paired, told, now_ms);
        // Only after the status is applied, so a read that settles or frees
        // the slot is never reported as unconfirmed.
        drop(automatic);
        self.recheck(&live.current(now_ms));
        Some(changed || clock)
    }
}
