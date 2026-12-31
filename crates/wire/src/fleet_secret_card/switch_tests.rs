//! The app's answers to fleet cards switched off and on, offline and from
//! end to end. One computer's Approvals, here a recorder that lists a fleet
//! card only to a reader declaring `secret-use-envelope`, as its own
//! recordings show, is followed, answered once and read back, as this
//! computer's list and as a paired computer's.
//!
//! Off, that list never holds the card: nothing is shown, no Allow could
//! go, and a later read of the list proves nothing about an answer. On, the
//! card is listed, takes exactly the answers its filing and its route's
//! checks allow, and the same read tells whether the filing still waits or
//! is gone. Every other recorded card is listed and answered alike either
//! way.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration as Span;

use serde_json::{Value, json};

use super::local::replies::{Chosen, Committed, chosen};
use super::local::{self, AttemptKey, Attempts};
use super::readback::{Fold, Readback, Step, Target};
use super::samples::{V19, card, changed, record, recording};
use super::{
    MOST_SAFE, Refusal, Route, allow_enabled, decline, offers_allow, paired, switched_for_tests,
};
use crate::approval_registration::{Keys, LiveRoute, Rules, Slot};
use crate::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream, Write,
};
use crate::wire::consent::{
    self, AnswerRequest, Approvals, Card, FLEET_FEATURES, Received, list_features, recheck_answer,
    send_fleet_choice, watch_on,
};
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::home::{self, Home};
use crate::wire::{Op, call_options};

/// What every read of a list declares while the app answers no fleet card,
/// written out.
const HIDING: [&str; 18] = [
    "option-group",
    "secret-use-approval",
    "sandbox-escape-approval",
    "vault-access-approval",
    "sandbox-escape-always",
    "transient-preview",
    "transient-preview-once",
    "option-presence",
    "vault-recovery-passkey",
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
    "flow-install-grants",
    "flow-install-entry-statements",
    "flow-install-fleet-statements",
    "served-time",
    "secret-rule-port",
];

/// What it declares while the app answers them, written out.
const DECLARING: [&str; 24] = [
    "option-group",
    "secret-use-approval",
    "sandbox-escape-approval",
    "vault-access-approval",
    "sandbox-escape-always",
    "transient-preview",
    "transient-preview-once",
    "option-presence",
    "vault-recovery-passkey",
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
    "flow-install-grants",
    "flow-install-entry-statements",
    "flow-install-fleet-statements",
    "served-time",
    "secret-rule-port",
    "secret-use-envelope",
    "grant-card-alternatives",
    "secret-hour",
    "grant-hour",
    "secret-sign-in",
    "secret-program-input",
];

fn listed(on: bool) -> &'static [&'static str] {
    if on { &DECLARING } else { &HIDING }
}

/// What a read of the lists here declares. Every one goes over a paired
/// computer's link, where settings cards are always asked for, too.
fn declared(on: bool) -> Value {
    json!(
        [
            listed(on),
            &[
                "folder-choice",
                "grant-card-batch-64",
                "option-grant",
                "config-plan",
                "config-plan-files"
            ]
        ]
        .concat()
    )
}

const ROUTES: [Route; 2] = [Route::Local, Route::Paired];

/// The epoch of this computer's connection, or the number of the paired
/// link's binding.
const GENERATION: u64 = 7;

/// The id of an ordinary card every list here holds before the fleet cards.
const ORDINARY: &str = "el_ordinary";

fn ordinary() -> Value {
    json!({
        "elicitationId": ORDINARY, "kind": "consent", "state": "pending", "title": "Ordinary",
        "options": [
            {"id": "approve", "label": "Approve", "effect": "grant"},
            {"id": "decline", "label": "Decline", "effect": "decline"},
        ],
    })
}

/* ------------------------------------------- one computer's Approvals */

/// Approvals on one computer. It writes down everything it is asked, lists
/// what waits one card a page, leaves fleet cards out for a reader that
/// doesn't declare their feature, and answers an answer as the test says.
#[derive(Default)]
struct Service {
    waiting: Mutex<Vec<Value>>,
    asked: Mutex<Vec<(String, Value)>>,
    /// What each answer comes back with, in turn; lost once none is left.
    replies: Mutex<VecDeque<Value>>,
}

impl Service {
    fn holding(waiting: Vec<Value>) -> Arc<Self> {
        Arc::new(Self {
            waiting: Mutex::new(waiting),
            ..Self::default()
        })
    }

    /// Connects to it over a link, as the computer `fingerprint` serves it.
    fn conn(self: &Arc<Self>, fingerprint: &str) -> Conn {
        Conn::Paired {
            fingerprint: fingerprint.into(),
            name: None,
            link: self.clone(),
        }
    }

    fn wait_for(&self, waiting: Vec<Value>) {
        *self.waiting.lock().unwrap() = waiting;
    }

    fn page(&self, params: &Value) -> Value {
        let features = params["clientFeatures"].as_array().unwrap();
        let declares = features.contains(&json!("secret-use-envelope"));
        let chooses = features.contains(&json!("grant-card-alternatives"));
        let listed: Vec<Value> = self
            .waiting
            .lock()
            .unwrap()
            .iter()
            .filter(|record| declares || record.pointer("/secretUse/computer").is_none())
            .filter(|record| chooses || record.pointer("/grant/alternatives").is_none())
            .cloned()
            .collect();
        let at = params
            .get("continuation")
            .map_or(0, |next| next["after"].as_u64().unwrap() as usize);
        let mut page = json!({"records": listed.iter().skip(at).take(1).collect::<Vec<_>>()});
        if at + 1 < listed.len() {
            page["continuation"] = json!({"after": at + 1});
        }
        json!({"result": page})
    }

    fn asked(&self, method: &str) -> Vec<Value> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(asked, _)| asked == method)
            .map(|(_, params)| params.clone())
            .collect()
    }

    /// Every read asked for so far, of the list or its watch, declared
    /// exactly `features`, and at least one of each was asked.
    fn every_read_declared(&self, features: &Value, why: &str) {
        for method in ["consent.watch_pending", "consent.list_pending"] {
            let asked = self.asked(method);
            assert!(!asked.is_empty(), "{why}: no {method}");
            for params in asked {
                assert_eq!(params["clientFeatures"], *features, "{why}: {method}");
            }
        }
    }
}

impl PairedLink for Service {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        _: Span,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        assert_eq!(module, "cingulate");
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["method"], "consent.list_pending", "only a list");
        self.asked
            .lock()
            .unwrap()
            .push(("consent.list_pending".into(), body["params"].clone()));
        let page = serde_json::to_vec(&self.page(&body["params"])).unwrap();
        Box::pin(async move { Ok(page) })
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: crate::wire::ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        _: Span,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        assert_eq!(module, "cingulate");
        assert!(payload.is_none());
        let body: Value = serde_json::from_slice(&head).unwrap();
        self.asked.lock().unwrap().push((
            body["method"].as_str().unwrap().to_owned(),
            body["params"].clone(),
        ));
        let reply = self.replies.lock().unwrap().pop_front();
        Box::pin(async move {
            reply
                .map(|reply| serde_json::to_vec(&reply).unwrap())
                .ok_or(PairedError::Failed(PairedFailure::TimedOut))
        })
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _: Span,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        assert_eq!(module, "cingulate");
        self.asked
            .lock()
            .unwrap()
            .push((method.into(), serde_json::from_slice(&params).unwrap()));
        Box::pin(async { Ok(Box::new(Reread(true)) as Box<dyn PairedStream>) })
    }
}

/// A watch that says once to read the whole list, and then ends.
struct Reread(bool);

impl PairedStream for Reread {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        let first = std::mem::take(&mut self.0);
        Box::pin(async move { Ok(first.then(|| br#"{"type":"reread"}"#.to_vec())) })
    }
}

/// What the app holds of the list `conn` reaches once its watch delivered
/// it whole, as this computer's list or as the paired computer's.
async fn followed(conn: &Conn, route: Route) -> Approvals {
    let mut first = None;
    watch_on(conn.clone(), Received::default(), |delivery| {
        first = Some(delivery);
        false
    })
    .await;
    let delivery = first.expect("the watch delivered its list");
    let mut approvals = Approvals::default();
    match route {
        Route::Local => {
            approvals.apply_watch_delivery_at(None, None, Some(GENERATION), delivery);
        }
        Route::Paired => {
            let live = LiveRoute::paired(GENERATION, conn.clone()).unwrap();
            approvals.apply_paired_watch_delivery(&live, None, delivery);
        }
    }
    approvals
}

/// Reads the list `conn` reaches once for `target`, as the app does after
/// an answer whose reply proved nothing.
async fn read_back(conn: &Conn, target: Target) -> Readback {
    let mut fold = Fold::new(
        target,
        0,
        crate::wire::consent::Features::default().for_route(conn.paired_fingerprint().is_some()),
    );
    let mut params = fold.first();
    loop {
        let reply = conn.call(Op::ConsentList, &params, call_options()).await;
        match fold.page(&reply, 1) {
            Step::Page(next) => params = next,
            Step::Done(readback) => return readback,
        }
    }
}

/* ------------------------------------------------ the cards and routes */

/// A recording's records, in order.
fn listed_in(list: &str) -> Vec<Value> {
    recording(V19, list)["reply"]["result"]["records"]
        .as_array()
        .unwrap()
        .clone()
}

/// The fingerprint of the vault member `record`'s computer names, which is
/// also the one a paired computer serves its list under.
fn member(record: &Value) -> String {
    record["secretUse"]["computer"]["member_id"]
        .as_str()
        .unwrap()
        .strip_prefix("fed-computer:")
        .unwrap()
        .to_owned()
}

fn feed(route: Route, fingerprint: &str) -> decline::Feed {
    match route {
        Route::Local => decline::Feed::Local { epoch: GENERATION },
        Route::Paired => decline::Feed::Paired {
            computer: fingerprint.to_owned(),
            binding: Some(GENERATION),
            pairing: None,
        },
    }
}

/// The vault's explicit fleet home here, confirming for `fingerprint`.
fn fleet_home(fingerprint: &str) -> Home {
    home::decode(
        format!(
            r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{fingerprint}"}}}}}}"#
        )
        .as_bytes(),
    )
    .unwrap()
}

fn local_facts<'a>(machine: &'a str, home: &'a Home) -> local::Facts<'a> {
    local::Facts {
        machine: Some(machine),
        collides: false,
        home: Some(home),
        duration: Some(Duration::Once),
        serving: local::Serving {
            epoch: GENERATION,
            list: 1,
            home: 1,
        },
    }
}

/// Whether `card`'s Allow passes every check `route` makes of it, but for a
/// paired computer's readiness. The computer's machine id comes from this
/// test, as the app learns it from the computer itself and never from the
/// card, and it is not the fingerprint the list is served under.
fn passes_its_route(
    card: &Card,
    route: Route,
    approvals: &Approvals,
    conn: &Conn,
    fingerprint: &str,
) -> bool {
    const MACHINE: &str = "22222222222222222222222222222222";
    assert_ne!(fingerprint, MACHINE);
    let now = card.created_at + 60_000;
    match route {
        Route::Local => {
            let home = fleet_home(fingerprint);
            local::review(card, &local_facts(MACHINE, &home), now).is_ok()
        }
        Route::Paired => {
            let live = LiveRoute::paired(GENERATION, conn.clone()).unwrap();
            let served = approvals
                .fleet_paired_served(&card.id)
                .expect("captured as its watch delivered it");
            let rules = Rules::new(Keys {
                approval: Slot::Missing,
                deposit: Slot::Missing,
            });
            let facts = paired::Facts {
                served,
                live: &live,
                paired: &[(fingerprint, Some(MACHINE))],
                local_machine: None,
                registrations: &rules,
                readiness: None,
                duration: Duration::Once,
                window: 1,
                opening: 1,
                review_revision: 0,
            };
            paired::awaiting(card, &facts, now).is_ok()
        }
    }
}

/* -------------------------------------------------------------- tests */

/// The one statement of what this build is set to. A build that doesn't
/// answer fleet cards changes `super::ANSWERS` and this test; every other
/// test sets the switch it needs for itself, or passes either way.
#[test]
fn this_build_answers_fleet_cards_and_asks_for_them() {
    assert!(allow_enabled());
    assert_eq!(json!(list_features()), json!(DECLARING));
}

/// Switching it changes only the read features of fleet secret-use cards.
/// An answer to a card without an hour from the yes keeps its features.
#[test]
fn the_switch_adds_only_the_fleet_read_features() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        assert_eq!(list_features(), listed(on));
        assert!(!FLEET_FEATURES.contains(&"grant-card-alternatives"));
        assert_eq!(
            json!(FLEET_FEATURES),
            json!(["secret-use-approval", "secret-use-envelope"])
        );
    }
}

/// What a listed card takes, once the app answers fleet cards.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Takes {
    /// Allow, on either route, once that route's own checks pass; and
    /// Decline.
    Both,
    Decline,
    /// Shown, with no answer at all.
    Nothing,
}

/// The served v1.9 cards, and synthetic controls made from them.
fn cards() -> Vec<(&'static str, Value, Takes)> {
    let mut cards = Vec::new();
    for name in [
        "v4-get.json",
        "v4-flat-host-get.json",
        "v4-flat-prefix-get.json",
        "v4-flat-login-get.json",
        "vault-worker-get.json",
        "local-v2-get.json",
        "local-v2-ssh-get.json",
        "local-desktop-v4-get.json",
        "local-desktop-local-v2-get.json",
    ] {
        cards.push((name, record(name), Takes::Both));
    }
    for name in [
        "null-agent-v4-get.json",
        "null-agent-local-v2-sudo-get.json",
        "null-agent-local-v2-ssh-get.json",
        "unmatched-member-get.json",
    ] {
        cards.push((name, record(name), Takes::Decline));
    }
    let edited = |edit: &dyn Fn(&mut Value)| {
        let mut record = record("v4-get.json");
        edit(&mut record);
        record
    };
    let allow = json!({"id": "allow", "label": "Allow", "effect": "grant"});
    let decline = json!({"id": "decline", "label": "Decline", "effect": "decline"});
    cards.extend([
        (
            "filed by the coding tools",
            edited(&|r| r["requesterLabel"] = json!("reserved:aft")),
            Takes::Decline,
        ),
        (
            "a list to pick from",
            edited(&|r| r["cardPicks"] = json!(null)),
            Takes::Decline,
        ),
        (
            "two requests",
            edited(&|r| {
                let item = r["secretUse"]["items"][0].clone();
                r["secretUse"]["items"].as_array_mut().unwrap().push(item);
            }),
            Takes::Decline,
        ),
        (
            "a duration it can't offer",
            changed(&record("v4-get.json"), |statement| {
                statement["durations"] = json!(["permanent"]);
            }),
            Takes::Decline,
        ),
        (
            "no Decline",
            edited(&|r| r["options"] = json!([allow])),
            Takes::Nothing,
        ),
        (
            "two Declines, one unlabelled",
            edited(&|r| {
                r["options"] = json!([allow, decline, {"id": "decline", "effect": "decline"}]);
            }),
            Takes::Nothing,
        ),
        (
            "a Decline that grants",
            edited(&|r| {
                r["options"] =
                    json!([allow, {"id": "decline", "label": "Decline", "effect": "grant"}]);
            }),
            Takes::Nothing,
        ),
    ]);
    cards
}

/// What the app asks to be listed and what it can answer change together,
/// on either list. Off, no fleet card is listed, and one held some other
/// way takes no Allow. On, each is listed, shown and served; Allow is
/// offered only on one the vault filed for a named Fonso whose route's
/// checks pass, and only a filing with one usable Decline takes that
/// Decline: listing a card never makes it answerable. The ordinary card
/// beside them is listed either way.
#[tokio::test]
async fn a_fleet_card_is_listed_exactly_when_the_app_can_answer_it() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        for route in ROUTES {
            for (name, record, takes) in cards() {
                let why = format!("{name}, {route:?}, on {on}");
                let fingerprint = member(&record);
                let service = Service::holding(vec![ordinary(), record.clone()]);
                let conn = service.conn(&fingerprint);
                let approvals = followed(&conn, route).await;
                service.every_read_declared(&declared(on), &why);
                assert!(approvals.cards.contains_key(ORDINARY), "{why}");
                let filed = card(&record);
                assert!(filed.fleet.is_some(), "{why}: read as a fleet card");
                let id = &filed.id;
                assert_eq!(approvals.cards.get(id), on.then_some(&filed), "{why}");
                assert_eq!(
                    approvals.fleet_served(id),
                    on.then_some(GENERATION),
                    "{why}"
                );
                assert_eq!(
                    offers_allow(&filed, route),
                    on && takes == Takes::Both,
                    "{why}: Allow"
                );
                if on {
                    assert_eq!(
                        passes_its_route(&filed, route, &approvals, &conn, &fingerprint),
                        takes == Takes::Both,
                        "{why}: its route"
                    );
                }
                // A Decline never waits for the switch, only for the card.
                assert_eq!(
                    decline::review(&filed, feed(route, &fingerprint), 1).is_some(),
                    takes != Takes::Nothing,
                    "{why}: Decline"
                );
                for choice in ["allow", "decline"] {
                    assert_eq!(
                        AnswerRequest::new(&filed, choice, Vec::new()).is_ok(),
                        choice == "decline" && takes != Takes::Nothing,
                        "{why}: an ordinary answer of {choice}"
                    );
                }
            }
        }
    }
}

/// A Fonso's own request for a secret, which the vault files as a permission
/// card that offers a choice: Approvals leaves it out for a reader that doesn't
/// ask for such cards, and then nobody at a computer ever sees the question.
/// The app is shown it on either list exactly while it can answer it.
#[tokio::test]
async fn a_card_that_offers_a_choice_of_records_is_listed_and_can_be_answered() {
    let record = crate::grant_review::choices_tests::recorded();
    for on in [true, false] {
        let _set = switched_for_tests(on);
        for route in ROUTES {
            let fingerprint = "10000000000000000000000000000000";
            let service = Service::holding(vec![ordinary(), record.clone()]);
            let conn = service.conn(fingerprint);
            let approvals = followed(&conn, route).await;
            let filed = card(&record);
            let why = format!("{route:?}, on {on}");
            let listed = approvals.cards.contains_key("el_1");
            assert_eq!(listed, on, "{why}: the question reaches the person");
            assert_eq!(approvals.cards.get("el_1"), on.then_some(&filed), "{why}");
            assert!(approvals.cards.contains_key(ORDINARY));
            service.every_read_declared(&declared(on), "a choice of records");
            assert!(filed.offers_records(), "{why}");
            assert_eq!(offers_allow(&filed, route), on, "{why}: Allow");
            assert!(
                decline::review(&filed, feed(route, fingerprint), 1).is_some(),
                "{why}: Decline"
            );
            if on {
                assert!(
                    passes_its_route(&filed, route, &approvals, &conn, fingerprint),
                    "{why}: its route"
                );
            }
        }
    }
}

/// One Decline of the second card each recorded local list holds goes to
/// either list as the recorded answer, once. Its reply is lost, so its own
/// list is read back, page by page: with the filing listed unchanged, with
/// another filing under its id, and without it. Off, that list hides the
/// filing in every one of these, and none proves anything, its absence
/// least of all. On, the first shows it waiting and the last shows it gone.
/// The read sends nothing, and the recorded receipt of the same answer
/// settles this computer's.
#[tokio::test]
async fn a_lost_decline_on_either_list_is_told_only_by_a_list_that_declares_the_feature() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        for route in ROUTES {
            for (list, answer) in [
                (
                    "local-desktop-v4-list.json",
                    "local-desktop-v4-decline.json",
                ),
                (
                    "local-desktop-local-v2-list.json",
                    "local-desktop-local-v2-decline.json",
                ),
            ] {
                let why = format!("{list}, {route:?}, on {on}");
                let records = listed_in(list);
                let filed = card(&records[1]);
                let fingerprint = member(&records[1]);
                let waiting = [vec![ordinary()], records.clone()].concat();
                let service = Service::holding(waiting.clone());
                let conn = service.conn(&fingerprint);
                let approvals = followed(&conn, route).await;
                assert_eq!(approvals.cards.len(), if on { 3 } else { 1 }, "{why}");
                assert_eq!(
                    approvals.cards.get(&filed.id),
                    on.then_some(&filed),
                    "{why}"
                );

                let review = decline::review(&filed, feed(route, &fingerprint), 1).unwrap();
                let target = Target::new(review.card(), review.filing());
                let handoff = review.hand_off();
                let write = Write::new(conn.clone(), Arc::default());
                let lost = send_fleet_choice(&write, handoff.request()).await;
                assert_eq!(handoff.returned(&lost), decline::Declined::Unproven);
                let recorded = recording(V19, answer);
                assert_eq!(
                    service.asked("consent.answer"),
                    [recorded["params"].clone()],
                    "{why}"
                );

                let told = |readback| if on { readback } else { Readback::Unknown };
                let read = || read_back(&conn, target.clone());
                assert_eq!(read().await, told(Readback::Pending), "{why}: waiting");
                let mut other = waiting.clone();
                other[2]["noAnswer"] = json!("Another filing under the same id.");
                service.wait_for(other);
                assert_eq!(read().await, Readback::Unknown, "{why}: another filing");
                service.wait_for(vec![ordinary(), records[0].clone()]);
                assert_eq!(read().await, told(Readback::Absent), "{why}: gone");

                service.every_read_declared(&declared(on), &why);
                assert_eq!(
                    service.asked("consent.answer").len(),
                    1,
                    "{why}: sent again"
                );
                if route == Route::Local {
                    let receipt = Ok(serde_json::to_vec(&recorded["reply"]).unwrap());
                    assert_eq!(handoff.returned(&receipt), decline::Declined::Taken);
                }
            }
        }
    }
}

/// This computer's Allow of the first card each recorded local list holds:
/// off, no review is made and nothing goes. On, the vault takes one commit
/// naming the card, and its grant takes the one recorded choice. With that
/// choice's reply lost, the list read back shows the filing waiting, and
/// then the filing listed again, unchanged, is shown and served and takes
/// nothing more, Allow or Decline; gone from the list, it is told gone.
#[tokio::test]
async fn a_local_allow_goes_once_and_its_filing_listed_again_takes_nothing_more() {
    const MACHINE: &str = "22222222222222222222222222222222";
    for (list, answer) in [
        ("local-desktop-v4-list.json", "local-desktop-v4-allow.json"),
        (
            "local-desktop-local-v2-list.json",
            "local-desktop-local-v2-allow.json",
        ),
    ] {
        let records = listed_in(list);
        let fingerprint = member(&records[0]);
        let home = fleet_home(&fingerprint);
        let filed = card(&records[0]);
        let now = filed.created_at + 60_000;
        {
            let _off = switched_for_tests(false);
            let service = Service::holding(records.clone());
            let approvals = followed(&service.conn(&fingerprint), Route::Local).await;
            assert!(approvals.cards.is_empty(), "{list}: hidden");
            assert_eq!(
                local::review(&filed, &local_facts(MACHINE, &home), now).err(),
                Some(Refusal::Off),
                "{list}"
            );
            assert!(service.asked("consent.answer").is_empty(), "{list}");
        }
        let _on = switched_for_tests(true);
        let service = Service::holding(records.clone());
        let conn = service.conn(&fingerprint);
        let approvals = followed(&conn, Route::Local).await;
        let shown = &approvals.cards[&filed.id];
        let review = || local::review(shown, &local_facts(MACHINE, &home), now).unwrap();
        let mut attempts = Attempts::default();
        attempts
            .hand_on(1, review().issue(now).unwrap(), now)
            .unwrap();
        let key = review().key();
        let commit = attempts.commit_of(&key).unwrap().request().clone();
        assert_eq!(commit.op, Op::VaultSecretApprove);
        assert_eq!(commit.params["card_ref"], json!(filed.id));
        let granted = json!({"result": {"results": [
            {"request_id": review().request_id(), "outcome": "granted"}
        ]}});
        let outcome = attempts
            .commit_returned(&key, &Ok(serde_json::to_vec(&granted).unwrap()), now)
            .unwrap();
        assert_eq!(outcome, Committed::Granted);
        let choice = attempts.choose(&key, &review(), now).expect("one choice");
        assert!(attempts.choose(&key, &review(), now).is_none(), "a second");
        let write = Write::new(conn.clone(), Arc::default());
        let lost = send_fleet_choice(&write, &choice).await;
        assert_eq!(chosen(&lost), Chosen::Unproven);
        attempts.chose(&key, &Chosen::Unproven, "");
        assert_eq!(
            service.asked("consent.answer"),
            [recording(V19, answer)["params"].clone()],
            "{list}"
        );

        let drawn = review();
        let target = || Target::new(drawn.card(), drawn.filing());
        assert_eq!(read_back(&conn, target()).await, Readback::Pending);
        let again = followed(&conn, Route::Local).await;
        assert_eq!(again.cards.get(&filed.id), Some(&filed), "still shown");
        assert_eq!(again.fleet_served(&filed.id), Some(GENERATION));
        for machine in [Some(MACHINE), None] {
            let key = AttemptKey::decline(&filed, machine).unwrap();
            for at in [now, MOST_SAFE] {
                assert!(!attempts.free(&key, at), "{list}: a second Allow");
            }
            assert!(!attempts.shows_allow(&key), "{list}: Allow shown");
            assert!(!attempts.declines(&key), "{list}: a Decline after");
        }
        service.wait_for(vec![records[1].clone()]);
        assert_eq!(read_back(&conn, target()).await, Readback::Absent);
        assert_eq!(service.asked("consent.answer").len(), 1, "{list}");
        service.every_read_declared(&declared(true), list);
    }
}

/// An ordinary card's read after a doubtful answer declares what the list
/// declares, on every page, and finds what it found before.
#[tokio::test]
async fn an_ordinary_cards_recheck_declares_what_the_list_declares_and_finds_the_same() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        let mut last = ordinary();
        last["elicitationId"] = json!("el_last");
        let service = Service::holding(vec![ordinary(), record("v4-get.json"), last]);
        let conn = service.conn("workshop");
        let found = recheck_answer(&conn, "el_last", crate::wire::consent::Features::default())
            .await
            .unwrap();
        assert_eq!(found.0.map(|card| card.id), Some("el_last".to_owned()));
        assert_eq!(
            recheck_answer(&conn, "el_gone", crate::wire::consent::Features::default())
                .await
                .unwrap()
                .0,
            None
        );
        let asked = service.asked("consent.list_pending");
        // Its own page for each card listed: the fleet card only when asked for.
        let pages = if on { 3 } else { 2 };
        assert_eq!(asked.len(), 2 * pages, "on {on}");
        for (at, params) in asked.iter().enumerate() {
            assert_eq!(params["clientFeatures"], declared(on), "on {on}");
            let after = at % pages;
            assert_eq!(
                params.get("continuation"),
                (after > 0).then(|| json!({"after": after})).as_ref(),
                "on {on}"
            );
        }
    }
}

/// The older reader's recorded list, which left the feature out, holds
/// none of the cards, whatever this build is set to.
#[test]
fn the_older_readers_recording_still_shows_no_fleet_card() {
    let older = recording(V19, "older-reader-list.json");
    assert_eq!(
        older["params"]["clientFeatures"],
        json!(["secret-use-approval"])
    );
    let reply = serde_json::to_vec(&older["reply"]).unwrap();
    for on in [false, true] {
        let _set = switched_for_tests(on);
        let (cards, next, skipped) = consent::page(&reply).unwrap();
        assert!(cards.is_empty() && next.is_none() && skipped.is_empty());
    }
}
