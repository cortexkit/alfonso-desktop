//! A paired computer's fleet secret-use card, as Approvals serves it
//! (`fixtures/secret-use-fleet-statements-v1.9/v4-get.json`), listed here
//! from Test VM. This desktop reads the card and names, as its own rows,
//! Test VM as the computer whose list holds it, as the Computers list calls
//! it, and Study computer as the one whose vault filed it. A paired fleet card's Allow needs Test
//! VM's readiness to take this computer's approval key. In these tests that
//! readiness is only what a test supplies, never a status read, so without
//! it the card can only be declined: the decline goes to Test VM with both
//! fleet features, carries nothing signed, and nothing goes to a vault or
//! asks Test VM about this computer's approval key. The status reads that
//! give readiness outside these tests are covered in
//! `crate::source::approval_key::fleet_ready`. The same card with a computer
//! that can't be read can only be declined too, saying so.
//!
//! Only this desktop's own receipt of the very filing declined settles the
//! card: the answering device must be the one the app knows for its pairing
//! with Test VM when the Decline was handed on. A Decline goes once for the
//! whole app, whether or not that pairing was known, and never again.
//!
//! With the readiness a test supplies, and the app's answers to fleet cards
//! switched on, the signed Allow goes as [`signed_allow`] shows.
//!
//! Approvals lists such a card only to a reader that declares
//! `secret-use-envelope`, as this app does while that switch is on; Test VM
//! here lists it whatever it is asked, and what each read asked for is
//! checked where it matters.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::wire::computers::{Candidate, Candidates};
use rune::{Key, KeyEvent, Mods};

use super::super::*;
use super::{CARD, TEST_VM, allow_offered, answer, answers, cases, hit, open_from_the_bar};
use crate::screen_tests::rect_of;

/// The recorded fleet card under this test's card id, `edit`ed.
fn record(edit: impl FnOnce(&mut Value)) -> Value {
    let served = json_of(include_str!(
        "../../../../fixtures/secret-use-fleet-statements-v1.9/v4-get.json"
    ));
    let mut record = served["reply"]["result"].clone();
    record["elicitationId"] = json!(CARD);
    edit(&mut record);
    record
}

/// The card's creation time, read from the recording.
fn created_at() -> i64 {
    record(|_| {})["createdAtMs"].as_i64().unwrap()
}

fn number_key(w: &mut Paired, digit: &str) {
    w.rt.key(KeyEvent {
        key: Key::Text(digit.into()),
        mods: Mods::default(),
    });
    w.idle();
}

/// Test VM listing `records` as its pending cards, answering a decline as
/// Cingulate's recorded one and its approval-key status as Connected
/// Devices' recorded "none", and a window paired with it a minute after the
/// card was filed.
fn listed_all(records: Vec<Value>) -> (Paired, Arc<Recorder>) {
    let approver = json_of(include_str!(
        "../../../../fixtures/callosum-desktop-approver-v2.3/cases.json"
    ));
    // Connected Devices' recorded answer when no approval key is held for
    // the device asking.
    let status = approver["phone"]["status"]["reply"]
        .as_str()
        .unwrap()
        .to_owned();
    let vm = Recorder::new();
    vm.events(
        "consent.watch_pending",
        vec![bytes(&json!({"type": "reread"}))],
    )
    .reply(
        "consent.list_pending",
        bytes(&json!({"result": {"records": records}})),
    )
    .reply(
        "consent.answer",
        bytes(&cases()["decline"]["reply"]["body"]),
    )
    .reply("callosum.consent_key_status", status.into_bytes());
    let link = vm.link();
    let at = created_at() + 60_000;
    let w = window_with(move |s, _| {
        s.test_clock = Some(Rc::new(Cell::new(at)));
        s.model.now = at;
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), Some(link))],
        );
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: WORKSHOP.into(),
                name: TEST_VM.into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
            automatic_shares: None,
        }));
    });
    (w, vm)
}

/// The same, listing `record` alone, once its card has arrived.
fn listed(record: Value) -> (Paired, Arc<Recorder>) {
    let (mut w, vm) = listed_all(vec![record]);
    w.until("Test VM's card among the approvals", |rt| {
        rt.state.model.asks.iter().any(|ask| ask.id == CARD)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    assert_eq!(w.rt.state.data.approvals.computer_of(CARD), Some(WORKSHOP));
    (w, vm)
}

/// How often Test VM was asked about this computer's approval key.
fn status_reads(vm: &Recorder) -> usize {
    vm.asked()
        .iter()
        .filter(|asked| asked.method == "callosum.consent_key_status")
        .count()
}

/// The status reads the link itself makes, with nothing listed: the
/// window reads Test VM's status once per link, whatever it lists.
fn reads_for_the_link_alone() -> usize {
    let (mut w, vm) = listed_all(Vec::new());
    w.until("the link's own status read", |_| status_reads(&vm) > 0);
    w.idle();
    w.idle();
    status_reads(&vm)
}

/// Allow is never drawn, and a forced press where it stood, by its number
/// key, sends nothing; Decline, the card's second option, goes to Test VM
/// alone, as one unsigned change with both fleet features; no vault is
/// asked on either computer, no envelope is built, and Test VM is asked
/// about this computer's approval key no more often than its link alone
/// asks (`link_reads`): the card demands no status read.
fn only_decline_goes_there(w: &mut Paired, vm: &Recorder, link_reads: usize) {
    let built = alfonso_core::wire::vault_answer::envelopes_built();
    assert!(
        rect_of(&w.rt, "option-1").is_none(),
        "Allow is offered on a fleet card"
    );
    number_key(w, "1");
    number_key(w, "1");
    assert!(answers(vm).is_empty(), "a forced Allow was sent");
    crate::gate::take_authorized();
    answer(w, 1);
    w.until("the decline sent to Test VM", |_| !answers(vm).is_empty());
    assert_eq!(answers(vm), [(CARD.to_owned(), "decline".to_owned())]);
    // The press spent the card's Decline, bound to Test VM's route.
    let spent = crate::gate::take_authorized();
    assert_eq!(spent.len(), 1, "{spent:?}");
    assert_eq!(
        (spent[0].kind, spent[0].choice.as_str()),
        ("ask.answer", "Decline")
    );
    assert!(
        spent[0].target.contains(WORKSHOP) && spent[0].target.contains(CARD),
        "{}",
        spent[0].target
    );
    let sent: Vec<_> = vm.asked().into_iter().filter(|asked| asked.write).collect();
    assert_eq!(sent.len(), 1, "one change, the decline");
    assert_eq!(
        sent[0].params,
        json!({
            "choiceId": "decline",
            "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
            "elicitationId": CARD,
        }),
        "the decline carries both fleet features, no envelope and no signature"
    );
    assert_eq!(
        alfonso_core::wire::vault_answer::envelopes_built(),
        built,
        "an envelope was built"
    );
    for asked in vm.asked().into_iter().chain(w.here.asked()) {
        assert!(
            !matches!(
                asked.method.as_str(),
                "secret.approve" | "secret.approve_batch" | "access.approve" | "secret.home"
            ),
            "asked {}",
            asked.method
        );
    }
    w.idle();
    assert_eq!(status_reads(vm), link_reads, "the card asked for a status");
    assert!(
        w.here
            .asked()
            .iter()
            .all(|asked| asked.method != "consent.answer"
                && asked.method != "callosum.consent_key_status"),
        "an answer or a status read for Test VM's card went to this computer"
    );
}

#[test]
fn a_paired_fleet_secret_card_offers_only_decline_and_its_decline_goes_there_unsigned() {
    let link_reads = reads_for_the_link_alone();
    // With the switch off no Allow is offered at all. With it on, none is
    // here either, nor is Test VM asked for its readiness: it serves this
    // card under neither the fingerprint nor the machine id the card names.
    for on in [false, true] {
        let _set = alfonso_core::fleet_secret_card::switched_for_tests(on);
        let (mut w, vm) = listed(record(|_| {}));
        let card = &w.rt.state.data.approvals.cards[CARD];
        assert!(card.fleet.is_some(), "{:?}", card.vault);
        assert!(matches!(card.vault, Some(Ok(_))), "{:?}", card.vault);
        open_from_the_bar(&mut w);
        // The computer whose list holds the card, as the Computers list
        // calls it, then the one whose vault filed it, and never this one.
        w.until("the card's computer rows", |rt| {
            drawn(rt, "Computer")
                && drawn(rt, TEST_VM)
                && drawn(rt, "Issued by")
                && drawn(rt, "Study computer")
        });
        assert!(!drawn(&w.rt, "This computer"));
        only_decline_goes_there(&mut w, &vm, link_reads);
    }
}

/// The same card with a computer this app can't read: only the notice in
/// place of the request, and Decline.
#[test]
fn an_unreadable_paired_fleet_card_still_declines_unsigned() {
    let link_reads = reads_for_the_link_alone();
    let (mut w, vm) = listed(record(|record| {
        record["secretUse"]["computer"]
            .as_object_mut()
            .unwrap()
            .remove("clash");
    }));
    let card = &w.rt.state.data.approvals.cards[CARD];
    assert!(card.fleet.is_some() && matches!(card.vault, Some(Err(_))));
    open_from_the_bar(&mut w);
    w.until("the notice in place of the request", |rt| {
        drawn(
            rt,
            "This approval can’t be read here, so it can only be declined.",
        )
    });
    assert!(!drawn(&w.rt, "Issued by"), "an issuer was made up");
    only_decline_goes_there(&mut w, &vm, link_reads);
}

/// The vault's own request, naming no Fonso, as Test VM lists it: the vault
/// asks, in the card's own prompt, with no Fonso row and no line about
/// which Fonso or workers it covers; it can only be declined, there.
#[test]
fn a_paired_card_naming_no_fonso_is_drawn_as_the_vaults_own_request() {
    let link_reads = reads_for_the_link_alone();
    let served = json_of(include_str!(
        "../../../../fixtures/secret-use-fleet-statements-v1.9/null-agent-v4-get.json"
    ));
    let mut record = served["reply"]["result"].clone();
    record["elicitationId"] = json!(CARD);
    let (mut w, vm) = listed(record);
    open_from_the_bar(&mut w);
    w.until("the vault asking in the card's own prompt", |rt| {
        drawn(rt, "Credential Vault")
            && drawn(rt, "Review the vault's requested access.")
            && drawn(rt, "Issued by")
    });
    for wrong in [
        "A Fonso wants to use a secret",
        "Covers only this Fonso",
        "Covers the Fonso",
        "No Fonso was named",
    ] {
        assert!(!drawn(&w.rt, wrong), "{wrong}");
    }
    only_decline_goes_there(&mut w, &vm, link_reads);
}

/// This desktop's receipt of its Decline of the card, as Approvals records
/// one: the recorded paired Desktop Decline
/// (`paired-desktop-v4-decline.json`) for this test's card, answered by
/// `device`. Synthetic: the recording names another device.
fn receipt(device: &str) -> Vec<u8> {
    let served = json_of(include_str!(
        "../../../../fixtures/secret-use-fleet-statements-v1.9/paired-desktop-v4-decline.json"
    ));
    let mut reply = served["answer"]["reply"].clone();
    reply["result"]["elicitation"]["elicitationId"] = json!(CARD);
    reply["result"]["elicitation"]["answeredDevice"] = json!(device);
    bytes(&reply)
}

/// Records Test VM as paired under `pairing`, and gives the device this
/// desktop answers there as.
fn pair(w: &mut Paired, pairing: &str) -> String {
    let pairing = pairing.to_owned();
    w.rt.update(move |s, _| s.data.approval_keys.test_pair(WORKSHOP, &pairing));
    w.idle();
    w.rt.state
        .data
        .approval_keys
        .registration
        .pairing_identity(WORKSHOP)
        .expect("paired")
        .device_fingerprint()
        .to_owned()
}

fn still_listed(w: &Paired) -> bool {
    w.rt.state.data.approvals.cards.contains_key(CARD)
}

/// Presses Decline twice by its number key, as a forced press would, and
/// checks Test VM was sent no more than `answered` answers.
fn forced_decline_sends_nothing(w: &mut Paired, vm: &Recorder, answered: usize, why: &str) {
    assert!(rect_of(&w.rt, "option-2").is_none(), "{why}: Decline drawn");
    number_key(w, "2");
    number_key(w, "2");
    w.idle();
    assert_eq!(answers(vm).len(), answered, "{why}: a Decline went again");
}

/// Closes the card and opens it again, as a fresh opening.
fn reopen(w: &mut Paired) {
    w.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    w.idle();
    open_from_the_bar(w);
}

/// With the pairing known, this desktop's own receipt of the very filing
/// settles the card, though this computer holds no approval key on Test VM
/// and its status read there was refused: a Decline needs neither.
#[test]
fn this_desktops_receipt_settles_a_paired_decline_without_an_approval_key() {
    for refused in [false, true] {
        let (mut w, vm) = listed(record(|_| {}));
        if refused {
            vm.replace_with_refusal(
                "callosum.consent_key_status",
                json!({}),
                br#"{"code":"not_permitted","message":"refused"}"#,
            );
        }
        let device = pair(&mut w, "pairing-1");
        assert_eq!(device, crate::source::approval_key::TEST_DEVICE_FINGERPRINT);
        assert_ne!(device, "55555555555555555555555555555555");
        vm.replace_reply_when("consent.answer", json!({}), &receipt(&device));
        open_from_the_bar(&mut w);
        answer(&mut w, 1);
        w.until("the card settled", |rt| {
            !rt.state.data.approvals.cards.contains_key(CARD)
        });
        assert_eq!(answers(&vm), [(CARD.to_owned(), "decline".to_owned())]);
    }
}

/// With the pairing known, a receipt of another device's answer confirms
/// nothing: the recorded paired Desktop's, the paired phone's. The card
/// stays listed, says nothing of it, and offers no second Decline.
#[test]
fn another_devices_receipt_never_settles_a_paired_decline() {
    let phone = {
        let served = json_of(include_str!(
            "../../../../fixtures/secret-use-fleet-statements-v1.9/paired-phone-v4-decline.json"
        ));
        let mut reply = served["answer"]["reply"].clone();
        reply["result"]["elicitation"]["elicitationId"] = json!(CARD);
        bytes(&reply)
    };
    for (why, reply) in [
        (
            "the recorded desktop",
            receipt("55555555555555555555555555555555"),
        ),
        ("the paired phone", phone),
    ] {
        let (mut w, vm) = listed(record(|_| {}));
        pair(&mut w, "pairing-1");
        vm.replace_reply_when("consent.answer", json!({}), &reply);
        open_from_the_bar(&mut w);
        answer(&mut w, 1);
        w.until("the decline sent to Test VM", |_| !answers(&vm).is_empty());
        w.idle();
        w.idle();
        assert!(still_listed(&w), "{why}: settled on another's receipt");
        assert!(!drawn(&w.rt, "already answered"), "{why}");
        forced_decline_sends_nothing(&mut w, &vm, 1, why);
    }
}

/// Without the pairing known when it is handed on, a Decline still goes,
/// once, but no receipt confirms it, even one naming this desktop's device.
/// It holds the filing under every pairing with Test VM: the pairing
/// arriving afterwards offers no second Decline, in a fresh opening too.
#[test]
fn a_paired_decline_without_its_pairing_goes_once_and_nothing_confirms_it() {
    let (mut w, vm) = listed(record(|_| {}));
    assert!(
        w.rt.state
            .data
            .approval_keys
            .registration
            .pairing_identity(WORKSHOP)
            .is_none()
    );
    vm.replace_reply_when(
        "consent.answer",
        json!({}),
        &receipt(crate::source::approval_key::TEST_DEVICE_FINGERPRINT),
    );
    open_from_the_bar(&mut w);
    answer(&mut w, 1);
    w.until("the decline sent to Test VM", |_| !answers(&vm).is_empty());
    w.idle();
    w.idle();
    assert!(still_listed(&w), "confirmed without the pairing");
    pair(&mut w, "pairing-1");
    forced_decline_sends_nothing(&mut w, &vm, 1, "the pairing arrived");
    reopen(&mut w);
    forced_decline_sends_nothing(&mut w, &vm, 1, "a fresh opening");
}

/// A Decline handed on under a known pairing holds the filing once that
/// pairing is lost: no Decline is offered while the pairing isn't known,
/// in the same opening or a fresh one. Another card on Test VM's list keeps
/// its own Decline.
#[test]
fn a_known_pairings_decline_holds_after_the_pairing_is_lost() {
    let mut other = record(|_| {});
    other["elicitationId"] = json!("vm-el_2");
    let (mut w, vm) = listed_all(vec![record(|_| {}), other]);
    w.until("both of Test VM's cards", |rt| {
        ["vm-el_2", CARD]
            .iter()
            .all(|id| rt.state.model.asks.iter().any(|ask| ask.id == *id))
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    pair(&mut w, "pairing-1");
    open_from_the_bar(&mut w);
    answer(&mut w, 1);
    w.until("the decline sent to Test VM", |_| !answers(&vm).is_empty());
    w.rt.update(|s, _| s.data.approval_keys.test_unpair(WORKSHOP));
    w.idle();
    forced_decline_sends_nothing(&mut w, &vm, 1, "the pairing was lost");
    reopen(&mut w);
    forced_decline_sends_nothing(&mut w, &vm, 1, "a fresh opening");
    // The other card is another filing, with its own Decline.
    w.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    w.idle();
    hit(&mut w, crate::approvals_panel::TRIGGER, 0.);
    hit(&mut w, "approval-ask-vm-el_2", 0.);
    w.until("the other card's Decline", |rt| {
        rect_of(rt, "option-2").is_some()
    });
    answer(&mut w, 1);
    w.until("the other card's decline", |_| answers(&vm).len() == 2);
    assert_eq!(
        answers(&vm)[1],
        ("vm-el_2".to_owned(), "decline".to_owned())
    );
}

/// A paired computer's fleet card allowed from here, signed for that
/// computer, with the switch on and the readiness only a test supplies.
/// Test VM serves under the fingerprint its card's vault member
/// names ([`F`]), and the paired inventory gives it the box id the card's
/// computer names ([`M`]); this desktop answers there as its test device,
/// and signs with its approval key in a store in memory. Each of those four
/// is a different value. Nothing goes to a vault on either computer.
mod signed_allow {
    use std::sync::Mutex;

    use alfonso_approval_key::CheckOutcome;
    use alfonso_core::fleet_secret_card::{allow_for_tests, paired, switched_for_tests};
    use alfonso_core::gate::{Operation, Press};
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sha2::{Digest as _, Sha256};

    use super::*;
    use crate::panes::ask_dialog::{test_paired_allow_drawn, test_press_paired_allow};
    use crate::source::approval_key::TEST_DEVICE_FINGERPRINT;

    /// The serving fingerprint the card's vault member names.
    const F: &str = "11111111111111111111111111111111";
    /// The box id of the computer the card names.
    const M: &str = "22222222222222222222222222222222";
    /// A machine id no card names.
    const OTHER: &str = "33333333333333333333333333333333";
    const PAIRING: &str = "pairing-1";
    /// The connection to this computer, at an epoch a description can name.
    const EPOCH: u64 = 8;

    /// The card's deadline, read from the recording.
    fn deadline() -> i64 {
        record(|_| {})["expiresAtMs"].as_i64().unwrap()
    }

    /// Test VM, its watch, and a window paired with it.
    struct Filed {
        w: Paired,
        vm: Arc<Recorder>,
        /// How often Allow was pressed by the pointer here.
        presses: usize,
        /// Test VM's approvals watch, for what it says after its first
        /// listing.
        events: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    }

    fn event(value: Value) -> Vec<u8> {
        bytes(&value)
    }

    /// Test VM listing `records`, with `entries` as the paired inventory
    /// (each a fingerprint and the box id it records), a window paired with
    /// it a minute after the card was filed, once the card is served.
    fn filed_with(records: Vec<Value>, entries: &[(&str, Option<&str>)]) -> Filed {
        filed_at(records, entries, created_at() + 60_000)
    }

    /// The same, this computer's clock saying `at`.
    fn filed_at(records: Vec<Value>, entries: &[(&str, Option<&str>)], at: i64) -> Filed {
        let vm = Recorder::new();
        let events = vm.live_events("consent.watch_pending");
        events.send(event(json!({"type": "reread"}))).unwrap();
        vm.reply(
            "consent.list_pending",
            bytes(&json!({"result": {"records": records}})),
        )
        .reply(
            "consent.answer",
            bytes(&cases()["decline"]["reply"]["body"]),
        );
        let link = vm.link();
        let entries: Vec<(String, Option<String>)> = entries
            .iter()
            .map(|(fingerprint, machine)| ((*fingerprint).to_owned(), machine.map(str::to_owned)))
            .collect();
        let mut w = window_with(move |s, _| {
            s.test_clock = Some(Rc::new(Cell::new(at)));
            s.model.now = at;
            s.data.sign_ins_transport_epoch = Some(EPOCH);
            let entries: Vec<(&str, Option<&str>)> = entries
                .iter()
                .map(|(fingerprint, machine)| (fingerprint.as_str(), machine.as_deref()))
                .collect();
            s.data
                .links
                .stand_in_entries(&entries, [(F.to_owned(), Some(link))]);
            s.data.computers.read = Some(Ok(Candidates {
                registry: "synced".into(),
                devices: vec![Candidate {
                    fingerprint: F.into(),
                    name: TEST_VM.into(),
                    platform: "macos".into(),
                    state: "paired".into(),
                    online: None,
                    last_seen_ms: None,
                }],
                automatic_shares: None,
            }));
        });
        w.until("Test VM's card served", |rt| {
            rt.state.data.approvals.fleet_paired_served(CARD).is_some()
        });
        w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
        Filed {
            w,
            vm,
            presses: 0,
            events,
        }
    }

    /// The recorded card, served by Test VM with the usual inventory.
    fn filed() -> Filed {
        filed_with(vec![record(|_| {})], &[(F, Some(M))])
    }

    /// This desktop's keys in a store in memory, paired with Test VM, and
    /// Test VM's readiness for the card as served now.
    fn ready(w: &mut Paired) {
        w.rt.update(|s, _| s.data.approval_keys.test_fleet_keys(F, PAIRING));
        w.idle();
        ready_for_the_card(w);
    }

    /// Test VM's readiness to take this desktop's approval key for the card
    /// as its watch delivery last served it, eligible since it was filed.
    fn ready_for_the_card(w: &mut Paired) {
        w.rt.update(|s, _| {
            let served = s
                .data
                .approvals
                .fleet_paired_served(CARD)
                .expect("served")
                .clone();
            let keys = &mut s.data.approval_keys;
            let ready = keys.test_fleet_readiness(&served, F, created_at() as u64);
            keys.test_fleet_ready(Some(ready));
        });
        w.idle();
    }

    /// This computer's check of the person, held open until the test
    /// answers it.
    struct Check {
        asked: Arc<Mutex<usize>>,
        answer: std::sync::mpsc::Sender<CheckOutcome>,
    }

    impl Check {
        fn asked(&self) -> usize {
            *self.asked.lock().unwrap()
        }

        fn answer(&self, outcome: CheckOutcome) {
            self.answer.send(outcome).unwrap();
        }
    }

    fn check(w: &mut Paired) -> Check {
        let asked = Arc::new(Mutex::new(0));
        let (answer, answers) = std::sync::mpsc::channel();
        let answers = Mutex::new(answers);
        let seen = asked.clone();
        w.rt.update(move |s, _| {
            s.data.approval_keys.store.check_in_memory = Some(Arc::new(move |_| {
                *seen.lock().unwrap() += 1;
                // A test that ends without answering declines.
                answers
                    .lock()
                    .unwrap()
                    .recv()
                    .unwrap_or(CheckOutcome::CancelledOrDeclined)
            }));
        });
        Check { asked, answer }
    }

    fn opened_with_allow(w: &mut Paired) {
        open_from_the_bar(w);
        w.until("Allow drawn", allow_offered);
        let _ = crate::gate::take_authorized();
    }

    fn allows(vm: &Recorder) -> usize {
        answers(vm)
            .iter()
            .filter(|(_, choice)| choice == "allow")
            .count()
    }

    /// Clicks Allow once, each time a few points from where the last click
    /// was, so no two clicks make a double click.
    fn press_allow(f: &mut Filed) {
        let dx = if f.presses.is_multiple_of(2) { 0. } else { 14. };
        f.presses += 1;
        hit(&mut f.w, "option-1", dx);
    }

    /// Presses Allow once, as its one press counts, and lets the check of
    /// the person approve.
    fn press_and_approve(f: &mut Filed, check: &Check) {
        let asked = check.asked();
        press_allow(f);
        f.w.until("the check of the person", |_| check.asked() == asked + 1);
        check.answer(CheckOutcome::Approved);
    }

    /// Long enough for anything sent, or sent again, to have gone.
    fn settled(w: &mut Paired) {
        for _ in 0..3 {
            w.idle();
        }
    }

    /// Nothing went to a vault on either computer, nor asked for a home.
    fn no_vault_call(f: &Filed) {
        for asked in f.vm.asked().into_iter().chain(f.w.here.asked()) {
            assert!(
                !matches!(
                    asked.method.as_str(),
                    "secret.approve" | "secret.approve_batch" | "access.approve" | "secret.home"
                ),
                "asked {}",
                asked.method
            );
        }
    }

    fn decoded(encoded: &Value) -> (Vec<u8>, Value) {
        let bytes = URL_SAFE_NO_PAD.decode(encoded.as_str().unwrap()).unwrap();
        let value = serde_json::from_slice(&bytes).unwrap();
        (bytes, value)
    }

    /// The window's first window.
    fn first(s: &App) -> crate::state::WindowId {
        s.windows.first_id()
    }

    /// Once must authorize the website login shown by the card, not a
    /// different kind of saved secret with the same name or request ID.
    #[test]
    fn a_paired_site_login_goes_once_to_the_computer_that_asked() {
        let served = json_of(include_str!(
            "../../../../fixtures/secret-use-fleet-statements-v1.9/v4-flat-login-get.json"
        ));
        let recorded = json_of(include_str!(
            "../../../../fixtures/secret-use-fleet-statements-v1.9/v4-flat-login-answer.json"
        ));
        let mut login = served["reply"]["result"].clone();
        login["elicitationId"] = json!(CARD);
        let mut f = filed_with(vec![login], &[(F, Some(M))]);
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        assert!(f.w.rt.elements().iter().any(|e| {
            !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|t| t.contains("login.example.test"))
        }));
        press_and_approve(&mut f, &check);
        f.w.until("the paired website login", |_| allows(&f.vm) == 1);
        settled(&mut f.w);
        let writes: Vec<_> = f.vm.asked().into_iter().filter(|a| a.write).collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].method, "consent.answer");
        let (_, got) = decoded(&writes[0].params["envelope_b64url"]);
        let (_, want) = decoded(&recorded["params"]["envelope_b64url"]);
        assert_eq!(got["items"], want["items"]);
        assert_eq!(got["duration"], "once");
        assert_eq!(check.asked(), 1);
        assert!(!f.w.here.asked().iter().any(|r| r.write));
        no_vault_call(&f);
    }

    /// A ready Allow goes once: one press spends one gate operation naming
    /// the issued envelope's digest, after one check of the person; one
    /// signed change goes to Test VM alone, with both fleet features, its
    /// envelope bound to the approval key's 64-hex fingerprint, never to
    /// the serving fingerprint, the box id or the answering device. Handed
    /// on, with a reply that proves nothing of it, the filing takes nothing
    /// more, Allow or Decline, in this opening or a fresh one.
    #[test]
    fn a_ready_paired_fleet_allow_is_signed_once_and_handed_to_the_filing_link() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        press_allow(&mut f);
        f.w.until("the check of the person", |_| check.asked() == 1);
        // The system's window may stand behind this one, so the pressed row
        // says that it waits for the person, not that it sends.
        crate::screen_tests::let_pass(&mut f.w.rt, 0.6);
        let says =
            |rt: &Runtime<App>, words: &str| crate::screen_tests::top_of(rt, words).is_some();
        let waiting = alfonso_core::panes::computer_check::SHORT_WAITING;
        assert!(says(&f.w.rt, waiting));
        assert!(!says(&f.w.rt, "Sending your answer\u{2026}"));
        check.answer(CheckOutcome::Approved);
        f.w.until("the signed Allow sent to Test VM", |_| allows(&f.vm) == 1);
        settled(&mut f.w);
        assert!(!says(&f.w.rt, waiting));
        let sent: Vec<_> =
            f.vm.asked()
                .into_iter()
                .filter(|asked| asked.write)
                .collect();
        assert_eq!(sent.len(), 1, "one change");
        let params = &sent[0].params;
        assert_eq!(params["choiceId"], "allow");
        assert_eq!(params["elicitationId"], CARD);
        assert_eq!(
            params["clientFeatures"],
            json!(["secret-use-approval", "secret-use-envelope"])
        );
        assert!(params.get("expectedRound").is_none(), "{params}");
        let (bytes, envelope) = decoded(&params["envelope_b64url"]);
        let approval = f.w.rt.state.data.approval_keys.test_fingerprint();
        assert_eq!(approval.len(), 64);
        let identities = [F, M, TEST_DEVICE_FINGERPRINT, approval.as_str()];
        for (at, one) in identities.iter().enumerate() {
            assert!(
                identities[at + 1..].iter().all(|other| other != one),
                "{one} is used twice"
            );
        }
        assert_eq!(envelope["device_fingerprint"], approval);
        assert_eq!(envelope["decision"], "allow");
        assert_eq!(envelope["duration"], "once");
        let issued = created_at() + 60_000;
        assert_eq!(envelope["issued_at_ms"], issued);
        assert_eq!(envelope["grant_expires_at_ms"], issued + 600_000);
        assert!(
            params["signature_b64url"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        let digest = hex::encode(Sha256::digest(&bytes));
        assert_eq!(
            crate::gate::take_authorized(),
            [Operation {
                kind: "fleet_secret_card.allow",
                target: format!("{}:{F}{}:{CARD}", F.len(), CARD.len()),
                choice: format!(
                    "64:{digest}1:05:allow{}:{PAIRING}64:{approval}",
                    PAIRING.len()
                ),
            }]
        );
        assert_eq!(check.asked(), 1, "one check of the person");
        no_vault_call(&f);
        assert!(
            f.w.here
                .asked()
                .iter()
                .all(|asked| asked.method != "consent.answer"),
            "an answer went to this computer"
        );
        // Spent for good: nothing is offered or sent again.
        assert!(!allow_offered(&f.w.rt), "Allow offered again");
        assert!(rect_of(&f.w.rt, "option-2").is_none(), "Decline offered");
        for digit in ["1", "1", "2", "2"] {
            number_key(&mut f.w, digit);
        }
        reopen(&mut f.w);
        settled(&mut f.w);
        assert!(!allow_offered(&f.w.rt), "Allow offered in a fresh opening");
        for digit in ["1", "1", "2", "2"] {
            number_key(&mut f.w, digit);
        }
        settled(&mut f.w);
        assert_eq!(answers(&f.vm), [(CARD.to_owned(), "allow".to_owned())]);
        assert_eq!(check.asked(), 1);
    }

    /// With the switch off, a card Test VM is ready for offers no Allow, a
    /// forced press by its number key sends nothing and asks no check of
    /// the person, and its Decline still goes.
    #[test]
    fn with_the_switch_off_a_ready_paired_card_offers_no_allow() {
        let mut f = {
            let _on = allow_for_tests();
            let mut f = filed();
            ready(&mut f.w);
            f
        };
        let _off = switched_for_tests(false);
        let check = check(&mut f.w);
        open_from_the_bar(&mut f.w);
        f.w.until("Decline drawn", |rt| rect_of(rt, "option-2").is_some());
        assert!(!allow_offered(&f.w.rt));
        number_key(&mut f.w, "1");
        number_key(&mut f.w, "1");
        settled(&mut f.w);
        assert_eq!(check.asked(), 0);
        assert!(answers(&f.vm).is_empty(), "a forced Allow was sent");
        answer(&mut f.w, 1);
        f.w.until("the decline sent", |_| !answers(&f.vm).is_empty());
        assert_eq!(answers(&f.vm), [(CARD.to_owned(), "decline".to_owned())]);
        no_vault_call(&f);
    }

    /// Allow binds the box id the serving pairing's own inventory entry
    /// records, exactly once in both directions, and only while no known
    /// description of this computer names the same: a 32-hex fingerprint in
    /// its place, none, a malformed one, two entries for the serving
    /// fingerprint or two computers with the box id leave the card to its
    /// Decline, which still goes. With no description of this computer, or
    /// one naming another machine, the Allow goes.
    #[test]
    fn the_paired_allow_binds_the_box_id_its_serving_pairing_records_and_nothing_else() {
        let _on = allow_for_tests();
        for (why, entries, local, offered) in [
            ("its box id", vec![(F, Some(M))], None, true),
            (
                "this computer another",
                vec![(F, Some(M))],
                Some(OTHER),
                true,
            ),
            ("this computer the same", vec![(F, Some(M))], Some(M), false),
            ("the serving fingerprint", vec![(F, Some(F))], None, false),
            (
                "the answering device",
                vec![(F, Some(TEST_DEVICE_FINGERPRINT))],
                None,
                false,
            ),
            ("none", vec![(F, None)], None, false),
            ("a short one", vec![(F, Some("2222"))], None, false),
            ("two entries", vec![(F, Some(M)), (F, Some(M))], None, false),
            (
                "another with it",
                vec![(F, Some(M)), (OTHER, Some(M))],
                None,
                false,
            ),
        ] {
            let mut f = filed_with(vec![record(|_| {})], &entries);
            ready(&mut f.w);
            if let Some(machine) = local {
                f.w.rt.update(move |s, _| {
                    let epoch = s.data.sign_ins_transport_epoch.expect("a connection");
                    s.data
                        .approval_keys
                        .shared_description(Some((epoch, machine.to_owned())));
                });
                f.w.idle();
            }
            let check = check(&mut f.w);
            open_from_the_bar(&mut f.w);
            f.w.until(&format!("{why}: Decline drawn"), |rt| {
                rect_of(rt, "option-2").is_some()
            });
            settled(&mut f.w);
            assert_eq!(allow_offered(&f.w.rt), offered, "{why}");
            if offered {
                press_and_approve(&mut f, &check);
                f.w.until(&format!("{why}: the Allow sent"), |_| allows(&f.vm) == 1);
            } else {
                number_key(&mut f.w, "1");
                number_key(&mut f.w, "1");
                settled(&mut f.w);
                assert_eq!(check.asked(), 0, "{why}");
                assert!(answers(&f.vm).is_empty(), "{why}: a forced Allow went");
                answer(&mut f.w, 1);
                f.w.until(&format!("{why}: the Decline sent"), |_| {
                    !answers(&f.vm).is_empty()
                });
                assert_eq!(
                    answers(&f.vm),
                    [(CARD.to_owned(), "decline".to_owned())],
                    "{why}"
                );
            }
            no_vault_call(&f);
        }
    }

    /// A description of this computer that names the paired computer's box
    /// id, arriving while the person is being checked, stops the Allow
    /// before anything is handed on, with the pairing unchanged; a fresh
    /// Decline still goes.
    #[test]
    fn a_local_machine_id_matching_the_box_id_stops_the_allow_before_handoff() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        let pairing = |rt: &Runtime<App>| {
            rt.state
                .data
                .approval_keys
                .registration
                .pairing_identity(F)
                .map(|identity| identity.stamp().clone())
        };
        let before = pairing(&f.w.rt);
        press_allow(&mut f);
        f.w.until("the check of the person", |_| check.asked() == 1);
        f.w.rt.update(|s, _| {
            let epoch = s.data.sign_ins_transport_epoch.expect("a connection");
            s.data
                .approval_keys
                .shared_description(Some((epoch, M.to_owned())));
        });
        f.w.idle();
        check.answer(CheckOutcome::Approved);
        settled(&mut f.w);
        assert!(answers(&f.vm).is_empty(), "the Allow went");
        assert!(pairing(&f.w.rt) == before, "the pairing changed");
        answer(&mut f.w, 1);
        f.w.until("the Decline sent", |_| !answers(&f.vm).is_empty());
        assert_eq!(answers(&f.vm), [(CARD.to_owned(), "decline".to_owned())]);
    }

    /// The recorded card, served a minute after it was filed by Test VM's
    /// clock, while this computer's is `ahead` milliseconds ahead of it.
    fn filed_apart(ahead: i64) -> Filed {
        let served = created_at() + 60_000;
        let card = record(|card| card["servedAtMs"] = json!(served));
        filed_at(vec![card], &[(F, Some(M))], served + ahead)
    }

    /// Both the envelope and the duration it grants start on Test VM's clock.
    #[test]
    fn a_fleet_allow_uses_the_vault_clock_for_issuance_and_duration() {
        const TEN: i64 = 600_000;
        let _on = allow_for_tests();
        for ahead in [-TEN, TEN] {
            let mut f = filed_apart(ahead);
            ready(&mut f.w);
            let person = check(&mut f.w);
            opened_with_allow(&mut f.w);
            press_and_approve(&mut f, &person);
            f.w.until("the signed Allow sent to Test VM", |_| allows(&f.vm) == 1);
            let sent = f.vm.asked().into_iter().find(|asked| asked.write).unwrap();
            let (_, envelope) = decoded(&sent.params["envelope_b64url"]);
            let issued = envelope["issued_at_ms"].as_i64().unwrap();
            assert!(
                (issued - (created_at() + 60_000)).abs() < 1_000,
                "{envelope}"
            );
            assert_eq!(envelope["grant_expires_at_ms"], issued + TEN);
        }

        let mut f = filed_apart(-TEN);
        ready(&mut f.w);
        opened_with_allow(&mut f.w);
        f.w.rt.update(|s, _| {
            // The hold on what the clock read is a few milliseconds at most.
            let at = deadline() - TEN;
            s.test_clock.as_ref().unwrap().set(at);
            s.model.now = at;
        });
        f.w.until("Allow gone at the end there", |rt| !allow_offered(rt));
    }

    /// With Test VM's clock ten minutes behind, this computer's is past the
    /// card's end while the card still waits: it stays and its Decline goes.
    #[test]
    fn a_card_past_its_end_here_still_declines_on_the_computer_ten_minutes_behind() {
        let _on = allow_for_tests();
        let mut f = filed_apart(600_000);
        assert!(created_at() + 660_000 >= deadline(), "past its end here");
        ready(&mut f.w);
        open_from_the_bar(&mut f.w);
        f.w.until("Decline drawn", |rt| rect_of(rt, "option-2").is_some());
        assert!(allow_offered(&f.w.rt), "the vault can still take an Allow");
        answer(&mut f.w, 1);
        f.w.until("the decline sent to Test VM", |_| {
            answers(&f.vm) == [(CARD.to_owned(), "decline".to_owned())]
        });
    }

    /// What Test VM's watch says when card `record` changed.
    fn changed(record: &Value, cursor: u64) -> Vec<u8> {
        event(json!({"type": "changed", "card": record, "cursor": cursor}))
    }

    /// The recorded extended v4 card's flat-host twin, under this test's
    /// card id: the same id, round, computer, Fonso, request and times, and
    /// another statement.
    fn flat_host() -> Value {
        let served = json_of(include_str!(
            "../../../../fixtures/secret-use-fleet-statements-v1.9/v4-flat-host-get.json"
        ));
        let mut record = served["reply"]["result"].clone();
        record["elicitationId"] = json!(CARD);
        record
    }

    fn filing(rt: &Runtime<App>) -> Option<Value> {
        let card = rt.state.data.approvals.cards.get(CARD)?;
        Some(card.fleet.as_ref()?.member("secretUse")?.clone())
    }

    /// The Allow drawn in the first window now, with its review.
    fn drawn_now(f: &Filed) -> (usize, paired::Review) {
        test_paired_allow_drawn(&f.w.rt.state, first(&f.w.rt.state)).expect("Allow drawn")
    }

    /// A real press of `drawn` as it was drawn, whatever was drawn since,
    /// giving back the operations it spent at the gate.
    fn press_drawn(f: &mut Filed, drawn: (usize, paired::Review)) -> Vec<Operation> {
        let _ = crate::gate::take_authorized();
        f.w.rt.update(move |s, _| {
            let which = first(s);
            test_press_paired_allow(s, which, drawn, Press::Direct)
        });
        settled(&mut f.w);
        crate::gate::take_authorized()
    }

    /// A press that issued nothing spent one operation, built from what was
    /// drawn, naming no digest.
    fn spent_without_digest(spent: &[Operation], why: &str) {
        assert_eq!(spent.len(), 1, "{why}: {spent:?}");
        assert_eq!(spent[0].kind, "fleet_secret_card.allow", "{why}");
        assert!(
            spent[0].choice.starts_with("1:05:allow"),
            "{why}: {}",
            spent[0].choice
        );
    }

    /// `v4-get.json` and `v4-flat-host-get.json` swapped on the same link,
    /// after the draw and again while the person is checked: a press on the
    /// first review spends only its own operation and sends nothing, even
    /// once the first filing is back; the second is a review of its own,
    /// and while the key is unspent a fresh press of it goes, once, with
    /// its own statement. Once handed on, swapping back rearms nothing.
    #[test]
    fn a_changed_filing_under_the_same_id_takes_no_authority_from_the_drawn_review() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        let original = filing(&f.w.rt);
        let swapped = |rt: &Runtime<App>| filing(rt).is_some() && filing(rt) != original;
        let drawn = drawn_now(&f);
        f.events.send(changed(&flat_host(), 1)).unwrap();
        f.w.until("the twin listed after the draw", swapped);
        spent_without_digest(&press_drawn(&mut f, drawn.clone()), "after the draw");
        f.events.send(changed(&record(|_| {}), 2)).unwrap();
        f.w.until("the first filing back", |rt| filing(rt) == original);
        spent_without_digest(&press_drawn(&mut f, drawn), "after the swap back");
        assert_eq!(check.asked(), 0, "a stale press asked the person");
        // A fresh review of the first filing, swapped while the person is
        // checked.
        ready_for_the_card(&mut f.w);
        f.w.until("Allow drawn again", allow_offered);
        press_allow(&mut f);
        f.w.until("the check of the person", |_| check.asked() == 1);
        f.events.send(changed(&flat_host(), 3)).unwrap();
        f.w.until("the twin listed during the check", swapped);
        check.answer(CheckOutcome::Approved);
        settled(&mut f.w);
        assert!(
            answers(&f.vm).is_empty(),
            "an Allow went for a swapped card"
        );
        // The twin, reviewed afresh, on the key nothing spent.
        ready_for_the_card(&mut f.w);
        f.w.until("the twin's Allow", allow_offered);
        press_and_approve(&mut f, &check);
        f.w.until("the twin's Allow sent", |_| allows(&f.vm) == 1);
        let sent = f.vm.asked().into_iter().find(|asked| asked.write).unwrap();
        let (_, envelope) = decoded(&sent.params["envelope_b64url"]);
        let statement = flat_host()["secretUse"]["items"][0]["statement_b64url"].clone();
        let (statement, _) = decoded(&statement);
        assert_eq!(
            envelope["items"][0]["statement_sha256"],
            hex::encode(Sha256::digest(&statement))
        );
        // Swapping back rearms nothing.
        f.events.send(changed(&record(|_| {}), 4)).unwrap();
        f.w.until("the first filing back again", |rt| filing(rt) == original);
        ready_for_the_card(&mut f.w);
        settled(&mut f.w);
        assert!(!allow_offered(&f.w.rt), "a changed digest rearmed the key");
        number_key(&mut f.w, "1");
        settled(&mut f.w);
        assert_eq!(allows(&f.vm), 1);
        assert_eq!(check.asked(), 2);
        no_vault_call(&f);
    }

    /// What a change-then-restore control does between the draw and the
    /// answer of the check of the person.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Restored {
        /// The duration changed and changed back, before the press.
        Duration,
        /// Test VM's readiness lost and back, identical, during the check.
        Readiness,
        /// The card removed and listed again, during the check.
        Card,
        /// Test VM's link replaced, and the same link back, during the check.
        Link,
    }

    /// Each input of a review changed and then restored leaves the review
    /// drawn before it invalid for good: no Allow goes on it, and only a
    /// fresh press of a fresh review, on the key nothing spent, goes, once.
    #[test]
    fn an_invalidated_review_stays_invalid_when_its_inputs_come_back() {
        let _on = allow_for_tests();
        for case in [
            Restored::Duration,
            Restored::Readiness,
            Restored::Card,
            Restored::Link,
        ] {
            let mut f = filed();
            ready(&mut f.w);
            let check = check(&mut f.w);
            opened_with_allow(&mut f.w);
            let binding = |rt: &Runtime<App>| {
                rt.state
                    .data
                    .computer_bindings
                    .get(F)
                    .map(|binding| binding.number)
            };
            if case == Restored::Duration {
                let drawn = drawn_now(&f);
                number_key(&mut f.w, grants_duration_key());
                number_key(&mut f.w, grants_duration_key());
                spent_without_digest(&press_drawn(&mut f, drawn), "the duration back");
                assert_eq!(check.asked(), 0);
            }
            // The watch over the link that comes back, kept open to the end.
            let mut _returned = None;
            if case != Restored::Duration {
                press_allow(&mut f);
                f.w.until("the check of the person", |_| check.asked() == 1);
                match case {
                    Restored::Readiness => f.w.rt.update(|s, _| {
                        let served = s.data.approvals.fleet_paired_served(CARD).unwrap().clone();
                        let keys = &mut s.data.approval_keys;
                        let ready = keys.test_fleet_readiness(&served, F, created_at() as u64);
                        keys.test_fleet_ready(None);
                        keys.test_fleet_ready(Some(ready));
                    }),
                    Restored::Card => {
                        let gone = json!({"type": "removed", "elicitation_id": CARD, "cursor": 1});
                        f.events.send(event(gone)).unwrap();
                        f.w.until("the card removed", |rt| {
                            !rt.state.data.approvals.cards.contains_key(CARD)
                        });
                        f.events.send(changed(&record(|_| {}), 2)).unwrap();
                        f.w.until("the card listed again", |rt| {
                            rt.state.data.approvals.fleet_paired_served(CARD).is_some()
                        });
                    }
                    Restored::Link => {
                        let before = binding(&f.w.rt);
                        let other = Recorder::new();
                        f.w.rt.update(|s, _| {
                            s.data.links.stand_in_entries(
                                &[(F, Some(M))],
                                [(F.to_owned(), Some(other.link()))],
                            );
                        });
                        f.w.until("another link", |rt| {
                            binding(rt).is_some() && binding(rt) != before
                        });
                        let replaced = binding(&f.w.rt);
                        let again = f.vm.next_live_events("consent.watch_pending");
                        again.send(event(json!({"type": "reread"}))).unwrap();
                        let seen = observation(&f.w.rt);
                        let link = f.vm.link();
                        f.w.rt.update(|s, _| {
                            s.data
                                .links
                                .stand_in_entries(&[(F, Some(M))], [(F.to_owned(), Some(link))]);
                        });
                        f.w.until("the same link back, serving the card", |rt| {
                            binding(rt).is_some()
                                && binding(rt) != replaced
                                && observation(rt) > seen
                        });
                        _returned = Some(again);
                    }
                    Restored::Duration => unreachable!(),
                }
                f.w.idle();
                check.answer(CheckOutcome::Approved);
                settled(&mut f.w);
            }
            assert!(answers(&f.vm).is_empty(), "{case:?}: an Allow went");
            // A fresh review, on the key nothing spent, goes once.
            if matches!(case, Restored::Card | Restored::Link) {
                ready_for_the_card(&mut f.w);
                reopen(&mut f.w);
            }
            f.w.until(&format!("{case:?}: Allow drawn afresh"), allow_offered);
            press_and_approve(&mut f, &check);
            f.w.until(&format!("{case:?}: the fresh Allow sent"), |_| {
                allows(&f.vm) == 1
            });
            settled(&mut f.w);
            assert_eq!(allows(&f.vm), 1, "{case:?}");
            no_vault_call(&f);
        }
    }

    fn grants_duration_key() -> &'static str {
        alfonso_core::panes::ask_dialog::approval::grants::DURATION_KEY
    }

    /// The observation the card's capture for a signed Allow was made with.
    fn observation(rt: &Runtime<App>) -> Option<u64> {
        rt.state
            .data
            .approvals
            .fleet_paired_served(CARD)
            .map(paired::Served::observation)
    }

    /// A real press whose drawn review no longer matches, or whose card is
    /// at its deadline on the app's clock, issues no envelope: it spends its
    /// own operation, naming no digest, asks no check of the person and
    /// sends nothing. A press a millisecond before the deadline issues one
    /// and goes on to the check, and the deadline passing during the check
    /// sends nothing either.
    #[test]
    fn a_stale_or_expired_activation_spends_only_its_own_operation() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        // Stale: the readiness was observed again since the draw.
        let drawn = drawn_now(&f);
        ready_for_the_card(&mut f.w);
        spent_without_digest(&press_drawn(&mut f, drawn), "a stale review");
        let clock = |f: &mut Filed, at: i64| {
            f.w.rt
                .update(move |s, _| s.test_clock.as_ref().unwrap().set(at));
        };
        // A millisecond before the deadline on the app's clock: issued,
        // then the deadline passes while the person is checked.
        clock(&mut f, deadline() - 1);
        f.w.until("Allow still drawn", allow_offered);
        let drawn = drawn_now(&f);
        let _ = crate::gate::take_authorized();
        press_allow(&mut f);
        f.w.until("the check of the person", |_| check.asked() == 1);
        let spent = crate::gate::take_authorized();
        assert!(
            spent.len() == 1 && spent[0].choice.starts_with("64:"),
            "{spent:?}"
        );
        clock(&mut f, deadline());
        check.answer(CheckOutcome::Approved);
        settled(&mut f.w);
        assert!(answers(&f.vm).is_empty(), "an Allow went at the deadline");
        // At the deadline, a press of the review drawn a millisecond before.
        spent_without_digest(&press_drawn(&mut f, drawn), "at the deadline");
        assert_eq!(check.asked(), 1, "a refused press asked the person");
        assert!(answers(&f.vm).is_empty());
        no_vault_call(&f);
    }

    /// A review is the opening's that drew it: the card closed and opened
    /// again, with nothing else changed, draws a review of its own, and a
    /// press of the first opening's review in the second spends only its
    /// own operation, asks no check of the person and sends nothing.
    #[test]
    fn a_press_of_an_earlier_openings_review_issues_nothing() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        let before = drawn_now(&f);
        reopen(&mut f.w);
        f.w.until("Allow drawn in the new opening", allow_offered);
        spent_without_digest(&press_drawn(&mut f, before), "the first opening's review");
        settled(&mut f.w);
        assert_eq!(check.asked(), 0);
        assert!(answers(&f.vm).is_empty());
    }

    /// A check started in one opening sends nothing once the card was
    /// closed and opened again, and leaves the new opening's rows to it;
    /// only a fresh press there goes, once.
    #[test]
    fn a_check_started_in_a_closed_opening_sends_nothing() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        press_allow(&mut f);
        f.w.until("the check of the person", |_| check.asked() == 1);
        let pressed_in = opening_serial(&f.w.rt);
        reopen(&mut f.w);
        assert_ne!(opening_serial(&f.w.rt), pressed_in, "the same opening");
        assert!(
            !allow_offered(&f.w.rt),
            "Allow offered while the filing is held"
        );
        check.answer(CheckOutcome::Approved);
        f.w.until("Allow drawn again, or an answer sent", |rt| {
            allow_offered(rt) || !answers(&f.vm).is_empty()
        });
        assert!(
            answers(&f.vm).is_empty(),
            "an Allow went from a closed opening"
        );
        press_and_approve(&mut f, &check);
        f.w.until("the new opening's Allow sent", |_| allows(&f.vm) == 1);
        settled(&mut f.w);
        assert_eq!(answers(&f.vm), [(CARD.to_owned(), "allow".to_owned())]);
        assert_eq!(check.asked(), 2);
        no_vault_call(&f);
    }

    /// The serial of the dialog opening the first window shows now.
    fn opening_serial(rt: &Runtime<App>) -> Option<u64> {
        match &*rt.state.windows.first().dialog {
            Some(crate::dialog::Dialog::Ask(opened)) => Some(opened.serial()),
            _ => None,
        }
    }

    /// A real press whose filing another window holds issues no envelope:
    /// it spends its own operation, naming no digest, asks no check of the
    /// person, sends nothing and leaves the other window's hold as it was.
    #[test]
    fn an_activation_another_window_holds_the_filing_for_issues_nothing() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        let drawn = drawn_now(&f);
        let key = drawn.1.key();
        let other = paired::Owner {
            window: drawn.1.window() + 100,
            opening: drawn.1.opening() + 100,
        };
        let held = key.clone();
        f.w.rt
            .update(move |s, _| assert!(s.panes.ask_dialog.test_hold_paired_allow(&held, other)));
        spent_without_digest(&press_drawn(&mut f, drawn), "held by another window");
        assert_eq!(check.asked(), 0);
        assert!(answers(&f.vm).is_empty());
        f.w.rt.update(move |s, _| {
            assert!(
                !s.panes.ask_dialog.test_hold_paired_allow(&key, other),
                "the other window's hold was let go"
            );
        });
        assert!(
            !allow_offered(&f.w.rt),
            "Allow offered while held elsewhere"
        );
    }

    /// Once its Allow was handed on, the filing never takes another: not
    /// on an identical reread, not on an in-place refresh of its no-answer
    /// line, not with its first round spelled as an explicit zero, not in a
    /// fresh opening. Only a later round is another filing, allowed once.
    #[test]
    fn a_spent_paired_allow_never_rearms_and_only_a_later_round_is_a_new_filing() {
        let _on = allow_for_tests();
        let mut f = filed();
        ready(&mut f.w);
        let check = check(&mut f.w);
        opened_with_allow(&mut f.w);
        press_and_approve(&mut f, &check);
        f.w.until("the Allow sent", |_| allows(&f.vm) == 1);
        let mut refreshed = record(|_| {});
        refreshed["noAnswer"] = json!("Declined when no answer comes.");
        let mut zero = record(|_| {});
        zero["round"] = json!(0);
        for (why, update) in [
            ("an identical reread", event(json!({"type": "reread"}))),
            ("a refreshed no-answer line", changed(&refreshed, 1)),
            ("an explicit zero round", changed(&zero, 2)),
        ] {
            f.events.send(update).unwrap();
            settled(&mut f.w);
            ready_for_the_card(&mut f.w);
            reopen(&mut f.w);
            settled(&mut f.w);
            assert!(!allow_offered(&f.w.rt), "{why}: Allow offered again");
            number_key(&mut f.w, "1");
            settled(&mut f.w);
            assert_eq!(allows(&f.vm), 1, "{why}");
        }
        // A synthetic later round: another filing, allowed once.
        let mut later = record(|_| {});
        later["round"] = json!(1);
        f.events.send(changed(&later, 3)).unwrap();
        f.w.until("the later round listed", |rt| {
            rt.state
                .data
                .approvals
                .cards
                .get(CARD)
                .is_some_and(|card| card.round == 1)
        });
        ready_for_the_card(&mut f.w);
        reopen(&mut f.w);
        f.w.until("the later round's Allow", allow_offered);
        press_and_approve(&mut f, &check);
        f.w.until("the later round's Allow sent", |_| allows(&f.vm) == 2);
        reopen(&mut f.w);
        settled(&mut f.w);
        assert!(!allow_offered(&f.w.rt));
        assert_eq!(check.asked(), 2);
        no_vault_call(&f);
    }

    /// What becomes of a signed Allow once it was handed to Test VM: what
    /// Approvals there sent back, read as core reads it
    /// (`paired::Sent::returned`), and what that leaves the card. Test VM's
    /// answer is the recorded reply's shape around what this desktop sent,
    /// made by the test from the request itself, or a recorded refusal;
    /// the Desktop recordings' own receipts name another device and
    /// envelope, so they show only Approvals' shape.
    mod outcomes {
        use alfonso_core::fleet_secret_card::allow_enabled;
        use alfonso_core::wire::conn::{PairedError, PairedFailure};
        use alfonso_core::wire::consent::Update;

        use super::*;
        use crate::dialog::Dialog;
        use crate::panes::ask_dialog::test_paired_allow_review;

        /// The device this desktop answers as on its pairing with Test VM.
        fn answering_device(w: &Paired) -> String {
            w.rt.state
                .data
                .approval_keys
                .registration
                .pairing_identity(F)
                .expect("paired with Test VM")
                .device_fingerprint()
                .to_owned()
        }

        /// The card as served, answered `allow` by `device` with exactly
        /// what `params` sent, in the shape of Approvals' recorded reply
        /// (`paired-desktop-v4-allow.json`). Synthetic: made by this test
        /// from what went, never a recording.
        fn receipt_of(params: &Value, device: &str, edit: impl Fn(&mut Value)) -> Vec<u8> {
            let mut record = record(|_| {});
            let (envelope, _) = decoded(&params["envelope_b64url"]);
            let request = record["secretUse"]["items"][0]["request_id"].clone();
            record["state"] = json!("answered");
            record["answeredAtMs"] = json!(created_at() + 60_000);
            record["answeredChoiceId"] = json!("allow");
            record["answeredDevice"] = json!(device);
            record["secretUseAnswer"] = json!({
                "decision": "allow",
                "duration": "once",
                "envelope_b64url": params["envelope_b64url"],
                "envelope_sha256": hex::encode(Sha256::digest(&envelope)),
                "items": [{"decision": "allow", "request_id": request}],
                "signature_b64url": params["signature_b64url"],
            });
            let mut reply =
                json!({"result": {"alreadyAnswered": false, "elicitation": record, "ok": true}});
            edit(&mut reply);
            bytes(&reply)
        }

        /// Has Test VM answer every signed Allow with `made` of what it
        /// was sent.
        fn answering(f: &mut Filed, made: impl Fn(&Value) -> Vec<u8> + Send + Sync + 'static) {
            f.w.rt
                .update(move |s, _| s.data.approval_keys.test_fleet_answer(made));
        }

        /// Has Test VM answer every signed Allow with this desktop's own
        /// receipt of it, `edit`ed.
        fn receipting(f: &mut Filed, edit: impl Fn(&mut Value) + Send + Sync + 'static) {
            let device = answering_device(&f.w);
            answering(f, move |params| receipt_of(params, &device, &edit));
        }

        /// Test VM's recorded refusal of the unsigned answer: an error
        /// alone, outside any `result`.
        fn invalid() -> Vec<u8> {
            let served = json_of(include_str!(
                "../../../../fixtures/secret-use-fleet-statements-v1.9/v4-unsigned-answer.json"
            ));
            bytes(&served["reply"])
        }

        /// What Test VM answers every answer with, from now on.
        fn replying(f: &Filed, reply: Result<Vec<u8>, PairedError>) {
            f.vm.replace_answer("consent.answer", json!({}), reply);
        }

        /// The reads of Test VM's pending list, by the watch or after an
        /// answer.
        fn list_reads(vm: &Recorder) -> usize {
            vm.asked()
                .iter()
                .filter(|asked| asked.method == "consent.list_pending" && !asked.watch)
                .count()
        }

        fn writes(vm: &Recorder) -> usize {
            vm.asked().iter().filter(|asked| asked.write).count()
        }

        /// The Allow pressed once, as its one press counts, with the check
        /// of the person approving, until Test VM was sent it.
        fn allowed(f: &mut Filed, check: &Check) {
            press_and_approve(f, check);
            f.w.until("the signed Allow sent to Test VM", |_| allows(&f.vm) == 1);
        }

        /// Test VM's card ready to allow, with the check of the person.
        fn ready_card() -> (Filed, Check) {
            let mut f = filed();
            ready(&mut f.w);
            let check = check(&mut f.w);
            (f, check)
        }

        const NOT_TAKEN: &str = "The answer was not taken.";

        /// Neither choice is drawn, and a forced press of either sends
        /// nothing more, in this opening or a fresh one.
        fn nothing_more(f: &mut Filed, why: &str) {
            let sent = writes(&f.vm);
            for _ in 0..2 {
                settled(&mut f.w);
                assert!(!allow_offered(&f.w.rt), "{why}: Allow offered");
                assert!(
                    rect_of(&f.w.rt, "option-2").is_none(),
                    "{why}: Decline offered"
                );
                for digit in ["1", "1", "2", "2"] {
                    number_key(&mut f.w, digit);
                }
                settled(&mut f.w);
                assert_eq!(writes(&f.vm), sent, "{why}: something more was sent");
                reopen(&mut f.w);
            }
        }

        /// A receipt of the very answer sent, by this desktop's device, ends
        /// the review as an answer taken: the card leaves the list and its
        /// dialog closes. Nothing is read back, sent again or asked of a
        /// vault: Approvals recorded the answer, and nothing more is read
        /// into it.
        #[test]
        fn a_receipt_of_the_answer_sent_ends_the_review() {
            let _on = allow_for_tests();
            let (mut f, check) = ready_card();
            receipting(&mut f, |_| {});
            opened_with_allow(&mut f.w);
            let reads = list_reads(&f.vm);
            allowed(&mut f, &check);
            f.w.until("the card answered", |rt| {
                !rt.state.data.approvals.cards.contains_key(CARD)
            });
            settled(&mut f.w);
            assert!(
                !matches!(&*f.w.rt.state.windows.first().dialog, Some(Dialog::Ask(_))),
                "the review ended"
            );
            assert_eq!((writes(&f.vm), check.asked()), (1, 1));
            assert_eq!(list_reads(&f.vm), reads, "nothing read back");
            no_vault_call(&f);
        }

        /// Anything short of this desktop's receipt of the answer as sent
        /// proves nothing: the recorded Desktop reply (another device and
        /// envelope), a bare `ok`, the receipt with this computer's
        /// operator app on it or with another duration, an error mixed with
        /// the record, and a reply lost on the way. Each leaves the card
        /// listed, says nothing of it, reads the filing's list back once
        /// over the same link, and sends nothing more, Decline included.
        #[test]
        fn a_doubtful_or_lost_reply_only_reads_the_filings_list_back() {
            let _on = allow_for_tests();
            let recorded = {
                let served = json_of(include_str!(
                    "../../../../fixtures/secret-use-fleet-statements-v1.9/paired-desktop-v4-allow.json"
                ));
                let mut reply = served["reply"].clone();
                reply["result"]["elicitation"]["elicitationId"] = json!(CARD);
                bytes(&reply)
            };
            type Edit = Box<dyn Fn(&mut Value) + Send + Sync>;
            /// One case: its name, an edit of this desktop's own receipt
            /// made from what was sent, if Test VM answers with one, and
            /// Test VM's reply.
            type Case = (&'static str, Option<Edit>, Result<Vec<u8>, PairedError>);
            let mixed: Edit = Box::new(|reply| {
                reply["result"]["error"] = json!({"code": "elicitation_invalid_answer"});
            });
            let surface: Edit = Box::new(|reply| {
                reply["result"]["elicitation"]["answeredSurface"] = json!("operator_app");
            });
            let duration: Edit = Box::new(|reply| {
                reply["result"]["elicitation"]["secretUseAnswer"]["duration"] = json!("session");
            });
            let cases: Vec<Case> = vec![
                ("the recorded Desktop reply", None, Ok(recorded)),
                (
                    "a bare ok",
                    None,
                    Ok(bytes(&json!({"result": {"ok": true}}))),
                ),
                (
                    "an error mixed with the record",
                    Some(mixed),
                    Ok(Vec::new()),
                ),
                (
                    "this computer's operator app too",
                    Some(surface),
                    Ok(Vec::new()),
                ),
                ("another duration", Some(duration), Ok(Vec::new())),
                (
                    "lost",
                    None,
                    Err(PairedError::Failed(PairedFailure::TimedOut)),
                ),
            ];
            for (why, edit, reply) in cases {
                let (mut f, check) = ready_card();
                replying(&f, reply);
                if let Some(edit) = edit {
                    receipting(&mut f, edit);
                }
                opened_with_allow(&mut f.w);
                let reads = list_reads(&f.vm);
                allowed(&mut f, &check);
                f.w.until(&format!("{why}: the list read back"), |_| {
                    list_reads(&f.vm) == reads + 1
                });
                settled(&mut f.w);
                assert!(still_listed(&f.w), "{why}: settled");
                assert!(!drawn(&f.w.rt, NOT_TAKEN), "{why}: a refusal said");
                nothing_more(&mut f, why);
                assert_eq!(list_reads(&f.vm), reads + 1, "{why}: read back again");
                no_vault_call(&f);
            }
        }

        /// What a list declares while the app answers no fleet card, written
        /// out: such a list hides them.
        const HIDING: [&str; 23] = [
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
            "folder-choice",
            "grant-card-batch-64",
            "option-grant",
            "config-plan",
            "config-plan-files",
        ];

        /// What it declares while the app answers them, written out.
        const DECLARING: [&str; 29] = [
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
            "folder-choice",
            "grant-card-batch-64",
            "option-grant",
            "config-plan",
            "config-plan-files",
        ];

        /// What each read of Test VM's list by `watch` or not asked for, in
        /// order.
        fn list_params(vm: &Recorder, watch: bool) -> Vec<Value> {
            let method = if watch {
                "consent.watch_pending"
            } else {
                "consent.list_pending"
            };
            vm.asked()
                .into_iter()
                .filter(|asked| asked.method == method)
                .map(|asked| asked.params)
                .collect()
        }

        /// The Allow, or the Decline, handed on once to Test VM, which will
        /// answer it with `reply` when told to. Its watch and the list that
        /// followed it went out from the app's own threads, which see only
        /// what this build is set to, never what this test set for itself.
        fn handed_on(
            allow: bool,
            reply: Result<Vec<u8>, PairedError>,
        ) -> (Filed, Check, tokio::sync::oneshot::Sender<()>) {
            let (mut f, check) = ready_card();
            let features = if std::thread::spawn(allow_enabled).join().unwrap() {
                json!(DECLARING)
            } else {
                json!(HIDING)
            };
            for watch in [true, false] {
                assert_eq!(
                    list_params(&f.vm, watch),
                    [json!({"clientFeatures": features})],
                    "watch {watch}"
                );
            }
            replying(&f, reply);
            let answered = f.vm.pause_reply("consent.answer");
            opened_with_allow(&mut f.w);
            if allow {
                allowed(&mut f, &check);
            } else {
                answer(&mut f.w, 1);
                f.w.until("the Decline sent to Test VM", |_| writes(&f.vm) == 1);
            }
            (f, check, answered)
        }

        /// From now on Test VM's list holds nothing.
        fn nothing_waits(vm: &Recorder) {
            let empty = bytes(&json!({"result": {"records": []}}));
            vm.replace_reply_when("consent.list_pending", json!({}), &empty);
        }

        /// Lets Test VM's answer come back, and waits until the one read of
        /// its list that follows was answered; gives what it asked for.
        fn read_back(f: &mut Filed, answered: tokio::sync::oneshot::Sender<()>) -> Value {
            let before = list_params(&f.vm, false).len();
            let _ = answered.send(());
            f.w.until("the list read back", |_| {
                f.vm.answered("consent.list_pending") == before + 1
            });
            settled(&mut f.w);
            let mut asked = list_params(&f.vm, false);
            assert_eq!(asked.len(), before + 1, "one read");
            asked.pop().unwrap()
        }

        /// An Allow or a Decline whose reply was lost, and Test VM's list
        /// empty when it is read back. Read as before the app asked for fleet
        /// cards to be listed, that list proves nothing: the card stays, says
        /// nothing and takes nothing more. Read as the app reads it now, it
        /// shows the filing gone, and the card leaves. Neither read sends
        /// the answer again.
        #[test]
        fn a_lost_answers_filing_is_told_gone_only_by_a_list_that_declares_the_feature() {
            let _on = allow_for_tests();
            for allow in [true, false] {
                for declares in [false, true] {
                    let why = format!("Allow {allow}, declares {declares}");
                    let lost = Err(PairedError::Failed(PairedFailure::TimedOut));
                    let (mut f, check, answered) = handed_on(allow, lost);
                    nothing_waits(&f.vm);
                    let asked = {
                        // The read declares what the switch is set to as the
                        // reply lands.
                        let _set = switched_for_tests(declares);
                        read_back(&mut f, answered)
                    };
                    let features = if declares {
                        json!(DECLARING)
                    } else {
                        json!(HIDING)
                    };
                    assert_eq!(asked, json!({"clientFeatures": features}), "{why}");
                    assert_eq!(still_listed(&f.w), !declares, "{why}");
                    if !declares {
                        nothing_more(&mut f, &why);
                    }
                    assert_eq!(list_params(&f.vm, false).len(), 2, "{why}: read again");
                    assert_eq!(writes(&f.vm), 1, "{why}");
                    assert_eq!(check.asked(), usize::from(allow), "{why}");
                    no_vault_call(&f);
                }
            }
        }

        /// Another filing took the card's id while an Allow or a Decline was
        /// on its way, and what came back proves nothing: a bare `ok`, or
        /// the recorded receipt of another device. Test VM's list, read back
        /// with the feature declared and empty, would show the first filing
        /// gone; the card listed now is not that filing, so it stays, and it
        /// takes nothing more either, its key being spent.
        #[test]
        fn a_doubtful_reply_never_clears_a_card_that_replaced_its_filing() {
            let _on = allow_for_tests();
            for allow in [true, false] {
                for (name, reply) in [
                    ("a bare ok", bytes(&json!({"result": {"ok": true}}))),
                    (
                        "another device's receipt",
                        receipt("55555555555555555555555555555555"),
                    ),
                ] {
                    let why = format!("Allow {allow}, {name}");
                    let (mut f, _check, answered) = handed_on(allow, Ok(reply));
                    f.events.send(changed(&flat_host(), 1)).unwrap();
                    let replacement = flat_host()["secretUse"].clone();
                    f.w.until(&format!("{why}: the twin listed"), |rt| {
                        filing(rt).as_ref() == Some(&replacement)
                    });
                    nothing_waits(&f.vm);
                    let asked = read_back(&mut f, answered);
                    assert_eq!(asked, json!({"clientFeatures": DECLARING}), "{why}");
                    assert_eq!(
                        filing(&f.w.rt).as_ref(),
                        Some(&replacement),
                        "{why}: the replacement was cleared"
                    );
                    nothing_more(&mut f, &why);
                    assert_eq!(writes(&f.vm), 1, "{why}");
                }
            }
        }

        /// A reply that proves the filing ended without this answer says
        /// so, in the card's existing words, and claims nothing of the
        /// Allow: answered first with another choice, and expired first.
        /// The card leaves the list; nothing more is sent.
        #[test]
        fn an_ended_filing_says_how_without_claiming_the_allow() {
            let _on = allow_for_tests();
            let mut answered = record(|_| {});
            answered["state"] = json!("answered");
            answered["answeredChoiceId"] = json!("decline");
            let conflict =
                bytes(&json!({"ok": false, "code": "conflict", "elicitation": answered}));
            let expired = PairedError::Refused {
                code: "elicitation_expired".into(),
                message: "expired".into(),
                detail: None,
            };
            for (why, reply, words) in [
                ("answered first", Ok(conflict), "already answered with"),
                (
                    "expired first",
                    Err(expired),
                    "This approval expired before the answer.",
                ),
            ] {
                let (mut f, check) = ready_card();
                replying(&f, reply);
                opened_with_allow(&mut f.w);
                let reads = list_reads(&f.vm);
                allowed(&mut f, &check);
                f.w.until(&format!("{why}: said"), |rt| drawn(rt, words));
                assert!(!still_listed(&f.w), "{why}");
                settled(&mut f.w);
                assert_eq!(writes(&f.vm), 1, "{why}");
                assert_eq!(list_reads(&f.vm), reads, "{why}");
            }
        }

        /// A transport that proved the answer never left frees the filing,
        /// but only for a new press: nothing goes again by itself, Allow is
        /// offered again, and a fresh press goes, once.
        #[test]
        fn an_answer_proved_never_sent_frees_the_filing_for_a_new_press() {
            let _on = allow_for_tests();
            let (mut f, check) = ready_card();
            replying(
                &f,
                Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
            );
            opened_with_allow(&mut f.w);
            allowed(&mut f, &check);
            f.w.until("Allow offered again", allow_offered);
            assert!(still_listed(&f.w));
            // Nothing goes again by itself.
            settled(&mut f.w);
            assert_eq!((writes(&f.vm), check.asked()), (1, 1));
            replying(&f, Ok(Vec::new()));
            receipting(&mut f, |_| {});
            press_and_approve(&mut f, &check);
            f.w.until("the card answered", |rt| {
                !rt.state.data.approvals.cards.contains_key(CARD)
            });
            settled(&mut f.w);
            assert_eq!((writes(&f.vm), check.asked()), (2, 2));
            no_vault_call(&f);
        }

        /// Test VM's refusal of the answer as invalid, in the recorded
        /// error-wrapped shape, says why and leaves Allow spent. Only a
        /// delivery of Test VM's watch received after the refusal that
        /// shows the very filing still waiting frees its one Decline: the
        /// row held before frees nothing; a later identical update does,
        /// and the Decline then goes once, unsigned, with both features.
        #[test]
        fn an_invalid_answer_leaves_allow_spent_and_one_decline_after_a_later_delivery() {
            let _on = allow_for_tests();
            let (mut f, check) = ready_card();
            replying(&f, Ok(invalid()));
            opened_with_allow(&mut f.w);
            allowed(&mut f, &check);
            f.w.until("the refusal said", |rt| drawn(rt, NOT_TAKEN));
            assert!(still_listed(&f.w));
            // The row held from before the refusal frees nothing.
            nothing_more(&mut f, "the row held before");
            f.events.send(changed(&record(|_| {}), 1)).unwrap();
            f.w.until("Decline offered", |rt| rect_of(rt, "option-2").is_some());
            assert!(!allow_offered(&f.w.rt), "Allow offered again");
            answer(&mut f.w, 1);
            f.w.until("the Decline sent", |_| writes(&f.vm) == 2);
            let decline =
                f.vm.asked()
                    .into_iter()
                    .filter(|asked| asked.write)
                    .nth(1)
                    .unwrap();
            assert_eq!(
                decline.params,
                json!({
                    "choiceId": "decline",
                    "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
                    "elicitationId": CARD,
                })
            );
            settled(&mut f.w);
            // Once, for the whole app, whatever the watch shows later.
            f.events.send(changed(&record(|_| {}), 2)).unwrap();
            nothing_more(&mut f, "after the one Decline");
            assert_eq!(check.asked(), 1);
            no_vault_call(&f);
        }

        /// No observation from before the refusal frees the Decline: an
        /// update queued while the answer was on its way, and a full list
        /// Test VM's watch asked for before the refusal came that lands
        /// after it. A list that no longer holds the card frees nothing
        /// either. A full list asked for after the refusal, holding the
        /// very filing again, does.
        #[test]
        fn no_delivery_from_before_the_refusal_frees_the_decline() {
            let _on = allow_for_tests();
            let (mut f, check) = ready_card();
            replying(&f, Ok(invalid()));
            let answered = f.vm.pause_reply("consent.answer");
            opened_with_allow(&mut f.w);
            allowed(&mut f, &check);
            // Queued while the answer is on its way.
            f.events.send(changed(&record(|_| {}), 1)).unwrap();
            settled(&mut f.w);
            // A full list asked for before the refusal, landing after it.
            let listed = f.vm.pause_reply("consent.list_pending");
            let reads = list_reads(&f.vm);
            f.events.send(event(json!({"type": "reread"}))).unwrap();
            f.w.until("the list asked for", |_| list_reads(&f.vm) == reads + 1);
            let _ = answered.send(());
            f.w.until("the refusal said", |rt| drawn(rt, NOT_TAKEN));
            let _ = listed.send(());
            f.w.until("the late list landed", |_| {
                f.vm.answered("consent.list_pending") == reads + 1
            });
            nothing_more(&mut f, "a late older list");
            // A list without the card shows nothing to decline.
            f.vm.replace_reply_when(
                "consent.list_pending",
                json!({}),
                &bytes(&json!({"result": {"records": []}})),
            );
            f.events.send(event(json!({"type": "reread"}))).unwrap();
            f.w.until("the card gone from the list", |rt| {
                !rt.state.data.approvals.cards.contains_key(CARD)
            });
            settled(&mut f.w);
            assert_eq!(writes(&f.vm), 1, "something sent on an empty list");
            // Listed again after the refusal: the one Decline.
            f.vm.replace_reply_when(
                "consent.list_pending",
                json!({}),
                &bytes(&json!({"result": {"records": [record(|_| {})]}})),
            );
            f.events.send(event(json!({"type": "reread"}))).unwrap();
            f.w.until("listed again", |rt| {
                rt.state.data.approvals.fleet_paired_served(CARD).is_some()
            });
            reopen(&mut f.w);
            f.w.until("Decline offered", |rt| rect_of(rt, "option-2").is_some());
            answer(&mut f.w, 1);
            f.w.until("the Decline sent", |_| writes(&f.vm) == 2);
            assert_eq!(
                answers(&f.vm),
                [
                    (CARD.to_owned(), "allow".to_owned()),
                    (CARD.to_owned(), "decline".to_owned())
                ]
            );
            no_vault_call(&f);
        }

        /// After the refusal, the card changed under its id, or served over
        /// a link that replaced Test VM's, frees no Decline, nor does a
        /// later identical update after a reply that mixed an error with a
        /// record: that one proved nothing, and its Allow stays spent.
        #[test]
        fn a_changed_card_another_link_or_a_doubtful_reply_frees_no_decline() {
            let _on = allow_for_tests();
            let (mut f, check) = ready_card();
            replying(&f, Ok(invalid()));
            opened_with_allow(&mut f.w);
            allowed(&mut f, &check);
            f.w.until("the refusal said", |rt| drawn(rt, NOT_TAKEN));
            f.events.send(changed(&flat_host(), 1)).unwrap();
            f.w.until("the twin listed", |rt| {
                filing(rt).is_some_and(|filing| filing == flat_host()["secretUse"])
            });
            nothing_more(&mut f, "a changed card");
            // The card as filed, over a link that replaced Test VM's.
            let other = Recorder::new();
            other
                .events(
                    "consent.watch_pending",
                    vec![event(json!({"type": "reread"}))],
                )
                .reply(
                    "consent.list_pending",
                    bytes(&json!({"result": {"records": [record(|_| {})]}})),
                );
            let before = observation(&f.w.rt);
            let link = other.link();
            f.w.rt.update(|s, _| {
                s.data
                    .links
                    .stand_in_entries(&[(F, Some(M))], [(F.to_owned(), Some(link))]);
            });
            f.w.until("the card over the other link", |rt| {
                observation(rt).is_some() && observation(rt) != before
            });
            nothing_more(&mut f, "another link");
            assert_eq!(writes(&other), 0);
            // An error mixed with the record proves nothing.
            let (mut f, check) = ready_card();
            replying(&f, Ok(Vec::new()));
            receipting(&mut f, |reply| {
                reply["result"]["error"] = json!({"code": "elicitation_invalid_answer"});
            });
            opened_with_allow(&mut f.w);
            allowed(&mut f, &check);
            settled(&mut f.w);
            f.events.send(changed(&record(|_| {}), 1)).unwrap();
            nothing_more(&mut f, "after a doubtful reply");
        }

        /// The card of a paired computer's list that this computer's list
        /// now holds under the same id: this computer's list takes the id,
        /// as with the recorded local and paired cards both under `el_1`.
        fn listed_here(f: &mut Filed) {
            let local = json_of(include_str!(
                "../../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
            ));
            let mut local = local["reply"]["result"].clone();
            local["elicitationId"] = json!(CARD);
            let local = alfonso_core::wire::consent::card(&local).unwrap();
            f.w.rt.update(move |s, _| {
                crate::shown::Shown::apply(&mut s.data.approvals, |held| {
                    held.apply(Update::Changed(Box::new(local)))
                });
            });
            f.w.until("this computer's list holds the id", |rt| {
                rt.state.data.approvals.cards.contains_key(CARD)
                    && rt.state.data.approvals.computer_of(CARD).is_none()
            });
        }

        /// This computer's list takes an id first: once it holds the card's
        /// id, the paired filing is no longer reviewable, an Allow whose
        /// check of the person was under way sends nothing, and one handed
        /// on completes nothing when its receipt lands: this computer's card
        /// stays listed, and nothing more is sent.
        #[test]
        fn this_computers_list_taking_the_id_stops_the_paired_allow() {
            let _on = allow_for_tests();
            // While the check of the person is under way.
            let (mut f, check) = ready_card();
            receipting(&mut f, |_| {});
            opened_with_allow(&mut f.w);
            press_allow(&mut f);
            f.w.until("the check of the person", |_| check.asked() == 1);
            listed_here(&mut f);
            check.answer(CheckOutcome::Approved);
            settled(&mut f.w);
            assert_eq!(writes(&f.vm), 0, "an Allow went for this computer's card");
            assert!(test_paired_allow_drawn(&f.w.rt.state, first(&f.w.rt.state)).is_none());
            assert!(!allow_offered(&f.w.rt));
            // Handed on before this computer's list took the id.
            let (mut f, check) = ready_card();
            receipting(&mut f, |_| {});
            let answered = f.vm.pause_reply("consent.answer");
            opened_with_allow(&mut f.w);
            allowed(&mut f, &check);
            listed_here(&mut f);
            let _ = answered.send(());
            f.w.until("the receipt landed", |_| {
                f.vm.answered("consent.answer") == 1
            });
            settled(&mut f.w);
            assert!(
                f.w.rt.state.data.approvals.cards.contains_key(CARD)
                    && f.w.rt.state.data.approvals.computer_of(CARD).is_none(),
                "this computer's card was settled"
            );
            assert_eq!(writes(&f.vm), 1);
            assert!(
                f.w.here
                    .asked()
                    .iter()
                    .all(|asked| asked.method != "consent.answer")
            );
        }

        /// Every way of pressing Allow goes through the window's gate once:
        /// a number key, the pointer clicked, the pointer held and let go,
        /// and a press through assistive technology. Each spends one
        /// operation naming its envelope's digest, asks one check of the
        /// person, issues one envelope and sends one signed answer to Test
        /// VM, which settles. A key's repeat acts on nothing.
        #[test]
        fn every_way_of_pressing_allow_goes_through_the_gate_once() {
            let _on = allow_for_tests();
            for how in ["key", "pointer", "held", "assistive"] {
                let (mut f, check) = ready_card();
                receipting(&mut f, |_| {});
                opened_with_allow(&mut f.w);
                let _ = crate::gate::take_authorized();
                match how {
                    "key" => number_key(&mut f.w, "1"),
                    "pointer" => press_allow(&mut f),
                    "held" => {
                        let [x, y, width, height] =
                            rect_of(&f.w.rt, "option-1").expect("Allow drawn");
                        let (x, y) = (x + width / 2., y + height / 2.);
                        f.w.rt.pointer_down(x, y);
                        f.w.rt.frame(1.);
                        f.w.rt.pointer_up(x, y);
                        f.w.idle();
                    }
                    _ => {
                        let drawn = drawn_now(&f);
                        f.w.rt.update(move |s, _| {
                            let which = first(s);
                            test_press_paired_allow(s, which, drawn, Press::Assistive);
                        });
                        f.w.idle();
                    }
                }
                f.w.until(&format!("{how}: the check of the person"), |_| {
                    check.asked() == 1
                });
                check.answer(CheckOutcome::Approved);
                f.w.until(&format!("{how}: the card answered"), |rt| {
                    !rt.state.data.approvals.cards.contains_key(CARD)
                });
                settled(&mut f.w);
                let spent = crate::gate::take_authorized();
                assert!(
                    spent.len() == 1
                        && spent[0].kind == "fleet_secret_card.allow"
                        && spent[0].choice.starts_with("64:"),
                    "{how}: {spent:?}"
                );
                assert_eq!((writes(&f.vm), check.asked()), (1, 1), "{how}");
                no_vault_call(&f);
            }
            let (mut f, check) = ready_card();
            opened_with_allow(&mut f.w);
            let _ = crate::gate::take_authorized();
            let drawn = drawn_now(&f);
            f.w.rt.update(move |s, _| {
                let which = first(s);
                test_press_paired_allow(s, which, drawn, Press::Refused);
            });
            settled(&mut f.w);
            assert!(crate::gate::take_authorized().is_empty(), "a repeat");
            assert_eq!((writes(&f.vm), check.asked()), (0, 0));
        }

        /// The window that holds the filing wins. With the card moved to a
        /// second window while the first one's check of the person is under
        /// way, the second window draws no Allow, and a press of the first
        /// window's review there spends only its own operation, naming no
        /// digest, and starts no check. The first window's Allow, no longer
        /// shown there, sends nothing and frees the filing; only a fresh
        /// press in the second window then goes, once.
        #[test]
        fn the_window_holding_the_filing_wins_and_a_competitor_spends_only_its_own_press() {
            let _on = allow_for_tests();
            let (mut f, check) = ready_card();
            receipting(&mut f, |_| {});
            opened_with_allow(&mut f.w);
            let drawn = drawn_now(&f);
            press_allow(&mut f);
            f.w.until("the check of the person", |_| check.asked() == 1);
            f.w.rt.update(|s, _| {
                s.open_test_window("b");
                let b = s.windows.id_of(Some("b"));
                *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
                *s.windows.first_mut().dialog = None;
                assert!(crate::panes::ask_dialog::open(
                    s,
                    crate::dialog::one_holder::By::Itself(b),
                    CARD
                ));
            });
            let b = f.w.rt.state.windows.id_of(Some("b"));
            settled(&mut f.w);
            // Nothing draws the second window here, so nothing in it comes
            // into sight by itself.
            f.w.rt
                .update(move |s, _| crate::panes::ask_dialog::sight::read_in(s, b));
            assert!(
                test_paired_allow_review(&f.w.rt.state, b).is_none(),
                "Allow offered in the second window while the first holds it"
            );
            let _ = crate::gate::take_authorized();
            f.w.rt
                .update(move |s, _| test_press_paired_allow(s, b, drawn, Press::Direct));
            settled(&mut f.w);
            spent_without_digest(&crate::gate::take_authorized(), "the competing press");
            assert_eq!(check.asked(), 1, "a second check of the person");
            check.answer(CheckOutcome::Approved);
            settled(&mut f.w);
            assert_eq!(writes(&f.vm), 0, "the first window's Allow went");
            f.w.until("Allow offered in the second window", |rt| {
                test_paired_allow_review(&rt.state, b).is_some()
            });
            let fresh = test_paired_allow_review(&f.w.rt.state, b).unwrap();
            f.w.rt
                .update(move |s, _| test_press_paired_allow(s, b, fresh, Press::Direct));
            f.w.until("the second check of the person", |_| check.asked() == 2);
            check.answer(CheckOutcome::Approved);
            f.w.until("the second window's Allow sent", |_| writes(&f.vm) == 1);
            settled(&mut f.w);
            assert_eq!(writes(&f.vm), 1);
            no_vault_call(&f);
        }
    }
}
