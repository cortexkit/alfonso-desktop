use std::time::{Duration, Instant};

use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{FixedOffset, Utc};
use serde_json::{Value, json};

use crate::{
    approval_registration::{Action, ApprovalKey, Keys, LiveRoute, Pairing, Slot},
    gate::{DWELL, Gate, Press},
    grant_review::edit_fixture,
    wire::{
        conn::{Conn, PairedError, PairedFuture, PairedLink, PairedStream},
        consent::{Card, Update, observation::ReadKind},
        paired_approval::{
            PairingFacts,
            registration::{
                ApprovalPublicKey, Eligibility, RegisteredFacts, StatusObservation, StatusReply,
            },
        },
    },
};

mod automation_tests;
mod bundle_tests;
mod choices_tests;
mod first_allow_tests;
mod phase_tests;
mod registration_tests;
mod setup_tests;
mod sign_in_tests;
mod signing_tests;
mod transport_tests;
mod vault_tests;

pub(super) const COMPUTER: &str = "filing computer";
const LINK: u64 = 7;
const NOW: i64 = 1_794_355_300_123;
const OWNER: u64 = 10;

struct NoTransport;

impl PairedLink for NoTransport {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("a grant reservation must not call transport")
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("a grant reservation must not open a watch")
    }
}

struct Routes(Conn);

impl Default for Routes {
    fn default() -> Self {
        Self(Conn::Paired {
            fingerprint: COMPUTER.into(),
            name: None,
            link: Arc::new(NoTransport),
        })
    }
}

impl LiveRoutes for Routes {
    fn here(&self) -> Option<LiveRoute> {
        None
    }

    fn paired(&self, computer: &str) -> Option<LiveRoute> {
        (computer == COMPUTER)
            .then(|| LiveRoute::paired(LINK, self.0.clone()))
            .flatten()
    }
}

pub(super) struct Fixture {
    approvals: Approvals,
    routes: Routes,
    registration: Registration,
    example: Value,
    pub(super) id: String,
}

impl Fixture {
    pub(super) fn new(index: usize, registered: bool) -> Self {
        Self::with_routes(index, registered, Routes::default())
    }

    fn with_routes(index: usize, registered: bool, routes: Routes) -> Self {
        let mut suite: Value =
            serde_json::from_str(fixture!("bot-grants-served-v1/cases.json")).unwrap();
        let example = suite["cases"][index].take();
        let id = example["paired_desktop_get"]["reply"]["result"]["elicitationId"]
            .as_str()
            .unwrap()
            .into();
        let mut fixture = Self {
            approvals: Approvals::default(),
            routes,
            registration: Registration::new(missing_keys()),
            example,
            id,
        };
        fixture.registration.pair(pairing(1));
        fixture.registration.observe_links([(COMPUTER, LINK)]);
        if registered {
            fixture.register();
        }
        fixture.relist();
        fixture
    }

    fn register(&mut self) {
        let key = URL_SAFE_NO_PAD
            .decode(
                self.example["signer_public_key_sec1_b64url"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
        let key =
            ApprovalKey::from_public(ApprovalPublicKey::P256(key.as_slice().try_into().unwrap()))
                .unwrap();
        self.register_key(key);
    }

    fn register_key(&mut self, key: ApprovalKey) {
        let fingerprint = hex::encode(key.fingerprint());
        self.registration.observe_keys(Keys {
            approval: Slot::Found(key),
            deposit: Slot::Missing,
        });
        let identity = self.registration.pairing_identity(COMPUTER).unwrap();
        let (_, Action::ReadStatus(ticket, _)) = self
            .registration
            .read_status_on(COMPUTER, &self.routes)
            .unwrap()
        else {
            panic!("expected a paired status read")
        };
        self.registration.status_finished_on(
            &self.routes,
            &ticket,
            Ok(StatusObservation {
                reply: StatusReply::Registered(RegisteredFacts {
                    pairing: PairingFacts {
                        computer: identity.remote_static_key().into(),
                        pairing_id: identity.pairing_id().into(),
                        device_fingerprint: identity.device_fingerprint().into(),
                    },
                    approval_key_fingerprint: fingerprint,
                }),
                eligibility: Eligibility::Eligible {
                    since_ms: u64::try_from(NOW + 100).unwrap(),
                },
            }),
        );
    }

    pub(super) fn record(&self) -> Value {
        self.example["paired_desktop_get"]["reply"]["result"].clone()
    }

    pub(super) fn card(&self) -> &Card {
        &self.approvals.cards[&self.id]
    }

    fn current(&self) -> Current<'_, Utc> {
        self.at(NOW, &Utc)
    }

    fn at<'a, Z>(&'a self, now_ms: i64, zone: &'a Z) -> Current<'a, Z> {
        Current {
            approvals: &self.approvals,
            registration: &self.registration,
            routes: &self.routes,
            zone,
            now_ms,
        }
    }

    fn list_record(&mut self, record: Value) {
        self.observe(ReadKind::List, &json!({"result": {"records": [record]}}));
    }

    fn relist(&mut self) {
        self.observe(
            ReadKind::List,
            &self.example["paired_desktop_list"]["reply"].clone(),
        );
    }

    fn observe(&mut self, kind: ReadKind, reply: &Value) {
        let route = self.routes.paired(COMPUTER).unwrap();
        let conn = route.conn().unwrap();
        let list = matches!(kind, ReadKind::List);
        let start = self
            .approvals
            .begin_read(&route, conn, kind, &self.routes, &self.registration)
            .unwrap();
        let body = serde_json::to_vec(reply).unwrap();
        let parsed = if list {
            start.parse_list(&[&body]).unwrap()
        } else {
            start.parse_get(Some(&body)).unwrap()
        };
        self.approvals
            .apply_observed(
                &route,
                conn,
                start,
                parsed,
                &self.routes,
                &self.registration,
            )
            .unwrap();
    }

    fn open(&self, rules: &mut Rules, window: u64) -> Opening {
        rules.open(&self.current(), window, &self.id).unwrap()
    }
}

pub(super) fn missing_keys() -> Keys {
    Keys {
        approval: Slot::Missing,
        deposit: Slot::Missing,
    }
}

pub(super) fn pairing(device_key: u8) -> Pairing {
    Pairing {
        computer: COMPUTER.into(),
        pairing_id: "pairing".into(),
        remote_static_key: "remote".into(),
        device_key: [device_key; 32],
    }
}

fn pressed(window: u64, intent: &Intent) -> (Gate, Instant) {
    let mut gate = Gate::default();
    let active = Instant::now();
    let now = active + DWELL;
    gate.set_active(window, true, active);
    authorize(&mut gate, intent, now);
    (gate, now)
}

fn authorize(gate: &mut Gate, intent: &Intent, now: Instant) {
    gate.authorize(intent.operation().clone(), Press::Direct, now)
        .unwrap();
}

#[test]
fn a_grant_spends_the_wrong_windows_press_without_reserving() {
    let fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let intent = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let op = intent.operation().clone();
    let (mut wrong, now) = pressed(OWNER + 1, &intent);
    assert_eq!(
        rules
            .start(&fixture.current(), &mut wrong, now, intent)
            .err(),
        Some(Refusal::NotAuthorized),
        "another settled window cannot spend the owner's grant press"
    );
    assert!(
        !wrong.authorized(&op, now),
        "the attempted start spent the gate"
    );

    let intent = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    gate.look_only();
    assert_eq!(
        gate.authorize(intent.operation().clone(), Press::Direct, now),
        Err(crate::gate::Refusal::NotAPress)
    );
    assert_eq!(
        rules
            .start(&fixture.current(), &mut gate, now, intent)
            .err(),
        Some(Refusal::NotAuthorized)
    );

    let intent = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    assert!(
        rules
            .start(&fixture.current(), &mut gate, now, intent)
            .unwrap()
            .is_reserved()
    );
}

#[test]
fn identical_intents_cannot_spend_each_others_authorizations() {
    let fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let a = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let b = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &a);
    assert_ne!(a.operation(), b.operation());
    assert_eq!(
        rules.start(&fixture.current(), &mut gate, now, b).err(),
        Some(Refusal::NotAuthorized)
    );
    assert!(!gate.authorized(a.operation(), now));

    let mut other_rules = Rules::default();
    let other = fixture.open(&mut other_rules, OWNER);
    let c = other_rules
        .prepare(&fixture.current(), &other, Decision::Decline)
        .unwrap();
    assert_ne!(a.operation(), c.operation());
}

#[test]
fn dropping_or_replacing_the_dialog_retires_its_intents_even_for_identical_reviews() {
    let fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    for replace in [false, true] {
        let opening = fixture.open(&mut rules, OWNER);
        let old = rules
            .prepare(&fixture.current(), &opening, Decision::Decline)
            .unwrap();
        let op = old.operation().clone();
        let (mut gate, now) = pressed(OWNER, &old);
        let new = if replace {
            let new = fixture.open(&mut rules, OWNER);
            assert_eq!(
                rules
                    .prepare(&fixture.current(), &opening, Decision::Decline)
                    .err(),
                Some(Refusal::Unavailable)
            );
            drop(opening);
            Some(new)
        } else {
            drop(opening);
            None
        };
        assert_eq!(
            rules.start(&fixture.current(), &mut gate, now, old).err(),
            Some(Refusal::Unavailable)
        );
        assert!(!gate.authorized(&op, now));
        let new = new.unwrap_or_else(|| fixture.open(&mut rules, OWNER));
        let intent = rules
            .prepare(&fixture.current(), &new, Decision::Decline)
            .unwrap();
        authorize(&mut gate, &intent, now);
        assert!(
            rules
                .start(&fixture.current(), &mut gate, now, intent)
                .unwrap()
                .is_reserved()
        );
    }
}

#[test]
fn decisions_share_a_slot_across_windows_and_release_requires_a_fresh_press() {
    let fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let first = fixture.open(&mut rules, OWNER);
    let second = fixture.open(&mut rules, OWNER + 1);
    for (a, b) in [
        (Decision::Allow, Decision::Decline),
        (Decision::Decline, Decision::Allow),
    ] {
        let intent = rules.prepare(&fixture.current(), &first, a).unwrap();
        let (mut gate, now) = pressed(OWNER, &intent);
        let reserved = rules
            .start(&fixture.current(), &mut gate, now, intent)
            .unwrap();
        let busy = rules.prepare(&fixture.current(), &second, b).unwrap();
        let busy_op = busy.operation().clone();
        let (mut other_gate, then) = pressed(OWNER + 1, &busy);
        assert_eq!(
            rules
                .start(&fixture.current(), &mut other_gate, then, busy)
                .err(),
            Some(Refusal::Busy)
        );
        assert!(!other_gate.authorized(&busy_op, then));

        let old = rules.prepare(&fixture.current(), &second, b).unwrap();
        authorize(&mut other_gate, &old, then);
        drop(reserved);
        assert_eq!(
            rules
                .start(&fixture.current(), &mut other_gate, then, old)
                .err(),
            Some(Refusal::NotAuthorized)
        );
        let fresh = rules.prepare(&fixture.current(), &second, b).unwrap();
        authorize(&mut other_gate, &fresh, then);
        assert!(
            rules
                .start(&fixture.current(), &mut other_gate, then, fresh)
                .unwrap()
                .is_reserved()
        );
    }
}

#[test]
fn a_retired_reservations_drop_cannot_release_its_replacement() {
    let fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    let owner = fixture.open(&mut rules, OWNER);
    let a = rules
        .prepare(&fixture.current(), &owner, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &a);
    let a = rules.start(&fixture.current(), &mut gate, now, a).unwrap();
    drop(owner);
    assert!(!a.is_reserved());

    let next = fixture.open(&mut rules, OWNER);
    let b = rules
        .prepare(&fixture.current(), &next, Decision::Decline)
        .unwrap();
    authorize(&mut gate, &b, now);
    let b = rules.start(&fixture.current(), &mut gate, now, b).unwrap();
    drop(a);
    assert!(
        b.is_reserved(),
        "a late drop must not release the newer attempt"
    );
}

#[test]
fn invalidation_then_identical_get_does_not_restore_the_opening() {
    let mut fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let a = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &a);
    fixture.relist();
    let held = rules.start(&fixture.current(), &mut gate, now, a).unwrap();
    let stale = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    authorize(&mut gate, &stale, now);

    let route = fixture.routes.paired(COMPUTER).unwrap();
    fixture
        .approvals
        .watch_item_unreadable(
            &route,
            route.conn().unwrap(),
            Some(&fixture.id),
            &fixture.routes,
            &fixture.registration,
        )
        .unwrap();
    fixture.observe(
        ReadKind::Get(fixture.id.clone()),
        &json!({"result": fixture.record()}),
    );
    assert_eq!(
        rules.start(&fixture.current(), &mut gate, now, stale).err(),
        Some(Refusal::NotAuthorized)
    );
    assert!(!held.is_reserved());
    let new = fixture.open(&mut rules, OWNER);
    let next = rules
        .prepare(&fixture.current(), &new, Decision::Decline)
        .unwrap();
    authorize(&mut gate, &next, now);
    assert!(
        rules
            .start(&fixture.current(), &mut gate, now, next)
            .unwrap()
            .is_reserved()
    );
}

#[test]
fn registration_changes_retire_allow_but_do_not_retire_decline() {
    let mut fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let allow = rules
        .prepare(&fixture.current(), &opening, Decision::Allow)
        .unwrap();
    let decline = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &allow);

    fixture.registration.observe_keys(missing_keys());
    fixture.register();
    assert_eq!(
        rules.start(&fixture.current(), &mut gate, now, allow).err(),
        Some(Refusal::Unavailable)
    );
    authorize(&mut gate, &decline, now);
    let started = rules
        .start(&fixture.current(), &mut gate, now, decline)
        .unwrap();
    fixture.registration.observe_keys(missing_keys());
    rules.recheck(&fixture.current());
    assert!(started.is_reserved());
    assert_eq!(
        rules
            .prepare(&fixture.current(), &opening, Decision::Allow)
            .err(),
        Some(Refusal::Unavailable)
    );
}

#[test]
fn pairing_change_and_repair_never_transfer_either_decisions_press() {
    for (decision, unpair) in [
        (Decision::Decline, false),
        (Decision::Allow, false),
        (Decision::Decline, true),
        (Decision::Allow, true),
    ] {
        let mut fixture = Fixture::new(0, true);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let intent = rules
            .prepare(&fixture.current(), &opening, decision)
            .unwrap();
        let (mut gate, now) = pressed(OWNER, &intent);
        if unpair {
            fixture.registration.unpair(COMPUTER);
        } else {
            fixture.registration.pair(pairing(2));
        }
        fixture.registration.pair(pairing(1));
        assert_eq!(
            rules
                .start(&fixture.current(), &mut gate, now, intent)
                .err(),
            Some(Refusal::Unavailable)
        );
        fixture.relist();
        let opening = fixture.open(&mut rules, OWNER);
        assert!(
            rules
                .prepare(&fixture.current(), &opening, Decision::Decline)
                .is_ok()
        );
    }
}

#[test]
fn allow_checks_permission_time_at_preparation_and_again_after_the_press() {
    let mut fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let issued = fixture.card().grant_review().unwrap().issued_at_ms();
    let at = fixture.at(issued - 300_000, &Utc);
    let early = fixture.at(issued - 300_001, &Utc);
    let allow = rules.prepare(&at, &opening, Decision::Allow).unwrap();
    assert_eq!(
        rules.prepare(&early, &opening, Decision::Allow).err(),
        Some(Refusal::Unavailable)
    );
    assert!(rules.prepare(&early, &opening, Decision::Decline).is_ok());
    let (mut gate, now) = pressed(OWNER, &allow);
    assert_eq!(
        rules.start(&early, &mut gate, now, allow).err(),
        Some(Refusal::Unavailable)
    );

    let allow = rules.prepare(&at, &opening, Decision::Allow).unwrap();
    authorize(&mut gate, &allow, now);
    assert!(
        rules
            .start(&at, &mut gate, now, allow)
            .unwrap()
            .is_reserved(),
        "until revoked is an approvable permission lifetime"
    );

    let mut finite = fixture.record();
    let expiry = NOW + 1000;
    edit_fixture(&mut finite, |payload, card, _| {
        payload["expires_at_ms"] = json!(expiry);
        card["expires_at_ms"] = json!(expiry);
    });
    fixture.list_record(finite);
    let opening = fixture.open(&mut rules, OWNER);
    let allow = rules
        .prepare(&fixture.at(expiry - 1, &Utc), &opening, Decision::Allow)
        .unwrap();
    let expired = fixture.at(expiry, &Utc);
    assert_eq!(
        rules.prepare(&expired, &opening, Decision::Allow).err(),
        Some(Refusal::Unavailable)
    );
    assert!(rules.prepare(&expired, &opening, Decision::Decline).is_ok());
    authorize(&mut gate, &allow, now);
    assert_eq!(
        rules.start(&expired, &mut gate, now, allow).err(),
        Some(Refusal::Unavailable)
    );
}

#[test]
fn projection_failure_removes_only_allow_and_changed_dates_retire_it() {
    let mut fixture = Fixture::new(0, true);
    let zone = FixedOffset::east_opt(3_600).unwrap();
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let allow = rules
        .prepare(&fixture.current(), &opening, Decision::Allow)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &allow);
    assert_eq!(
        rules
            .start(&fixture.at(NOW, &zone), &mut gate, now, allow)
            .err(),
        Some(Refusal::Unavailable)
    );

    let mut unprojectable = fixture.record();
    edit_fixture(&mut unprojectable, |payload, card, _| {
        let far_future = json!(9_007_199_254_740_991_i64);
        payload["expires_at_ms"] = far_future.clone();
        card["expires_at_ms"] = far_future;
    });
    fixture.list_record(unprojectable);
    assert!(fixture.card().grant_review().is_some());
    assert!(fixture.card().expires_at.is_some());
    let opening = fixture.open(&mut rules, OWNER);
    assert_eq!(
        rules
            .prepare(&fixture.at(NOW, &zone), &opening, Decision::Allow)
            .err(),
        Some(Refusal::Unavailable)
    );
    let decline = rules
        .prepare(&fixture.at(NOW, &zone), &opening, Decision::Decline)
        .unwrap();
    authorize(&mut gate, &decline, now);
    assert!(
        rules
            .start(&fixture.at(NOW, &zone), &mut gate, now, decline)
            .unwrap()
            .is_reserved()
    );
}

#[test]
fn either_decision_checks_the_shared_deadline_and_authoritative_observation() {
    for decision in [Decision::Allow, Decision::Decline] {
        let mut fixture = Fixture::new(0, true);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let intent = rules
            .prepare(&fixture.current(), &opening, decision)
            .unwrap();
        let (mut gate, now) = pressed(OWNER, &intent);
        let expired = fixture.at(fixture.card().expires_at.unwrap(), &Utc);
        assert_eq!(
            rules.prepare(&expired, &opening, decision).err(),
            Some(Refusal::Unavailable)
        );
        assert_eq!(
            rules.start(&expired, &mut gate, now, intent).err(),
            Some(Refusal::Unavailable)
        );

        let opening = fixture.open(&mut rules, OWNER);
        let intent = rules
            .prepare(&fixture.current(), &opening, decision)
            .unwrap();
        authorize(&mut gate, &intent, now);
        let untyped = Update::Changed(Box::new(fixture.card().clone()));
        fixture.approvals.apply_there(COMPUTER, untyped);
        assert_eq!(
            rules.prepare(&fixture.current(), &opening, decision).err(),
            Some(Refusal::Unavailable)
        );
        assert_eq!(
            rules
                .start(&fixture.current(), &mut gate, now, intent)
                .err(),
            Some(Refusal::Unavailable)
        );
    }
}

#[test]
fn both_served_bot_cases_can_reserve_allow_after_registration() {
    for (index, now_ms) in [(0, NOW), (1, 1_800_000_000_000)] {
        let fixture = Fixture::new(index, true);
        let mut rules = Rules::default();
        let current = fixture.at(now_ms, &Utc);
        let opening = rules.open(&current, OWNER, &fixture.id).unwrap();
        let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
        let (mut gate, now) = pressed(OWNER, &intent);
        assert!(
            rules
                .start(&current, &mut gate, now, intent)
                .unwrap()
                .is_reserved()
        );
    }
}
