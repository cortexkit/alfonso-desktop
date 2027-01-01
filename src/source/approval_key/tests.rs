//! Window tests of answering a paired computer's approvals: set-up's order
//! and refusals, the one-press rule against the dialog, never signing a
//! request twice, expiry, and Decline with no check. The key store is in
//! memory and no call leaves: the tests read what the source would run.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::approval_registration::{Action, Failure};
use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::panes::approval_key::{self as words, System};
use alfonso_core::presence_approval::Availability;
use alfonso_core::wire::consent::served_time::Reading;
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::registration::{
    ConfirmRefusal, ConfirmReply, RegisteredFacts, StatusReply, VouchRefusal,
};
use rune::Runtime;
use serde_json::{Value, json};

use super::owner::{Chain, Seat, Surface};
use super::presence_ui::{self, Phase};
use crate::dialog::Dialog;
use crate::screen_tests::window_of;
use crate::state::App;

const VM: &str = "test-vm-fingerprint";
/// A summary and its digest, as Connected Devices' sample request carries
/// them (`desktop-approver-v2.6`, `presence_watch.opened`).
const SUMMARY: &str = "Confirm this action \u{2713}";
const SUMMARY_SHA256: &str =
    "sha256:91b87a27a43ca72a9fe473883bbc5360c15918fde268a1eb8b4e7cde3bfb2ddf";

fn facts() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: super::TEST_DEVICE_FINGERPRINT.into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

fn notice(id: &str, expires_at_ms: i64) -> Value {
    let facts = facts();
    json!({
        "request_id": id,
        "asked_by": "Fonsos and Projects",
        "summary": SUMMARY,
        "summary_sha256": SUMMARY_SHA256,
        "expires_at_ms": expires_at_ms,
        "computer": facts.computer,
        "device_fingerprint": facts.device_fingerprint,
        "pairing_id": facts.pairing_id,
    })
}

/// A window whose desktop is set up for Test VM (`registered`), with a live
/// presence watch on it.
fn window(registered: bool) -> (Runtime<App>, alfonso_core::presence_approval::Watch) {
    let mut rt = window_of((900., 700.));
    let mut watch = None;
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.test_clock = Some(Rc::new(Cell::new(1_800_000_000_000)));
        s.data.approval_keys.test_bind(VM, &facts(), registered);
        // A Mac's keys ask for no check from the daemon, so the build
        // server's Linux doesn't turn every Approve away for want of one.
        s.data.approval_keys.system = System::Mac;
        watch = Some(s.data.approval_keys.test_open_watch(VM));
    });
    rt.frame(0.);
    (rt, watch.unwrap())
}

fn now(rt: &Runtime<App>) -> i64 {
    rt.state.app_clock_ms()
}

fn set_now(rt: &mut Runtime<App>, at: i64) {
    rt.update(|s, _| s.test_clock.as_ref().unwrap().set(at));
    rt.frame(0.);
}

/// Test VM asks: the notice arrives on its watch.
fn ask(rt: &mut Runtime<App>, watch: &alfonso_core::presence_approval::Watch, id: &str) {
    let expires = now(rt) + 120_000;
    let at = now(rt);
    rt.update(|s, _| {
        s.data
            .approval_keys
            .test_notice(watch, &notice(id, expires), at)
    });
    rt.frame(0.);
    rt.frame(0.);
}

/// The press on Test VM's card, which waits for the request it causes.
fn card_press(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let operation = Operation {
            kind: "ask.answer",
            target: "card".into(),
            choice: words::VERIFY_TO_APPROVE.into(),
        };
        let which = s.windows.first_id();
        assert_eq!(
            presence_ui::allows_expecting(
                s,
                which,
                "card",
                &operation,
                Press::Direct,
                VM,
                "card-1"
            ),
            Some(true)
        );
    });
}

fn dialog_for(rt: &Runtime<App>) -> Option<String> {
    match &*rt.state.windows.get(rt.state.windows.first_id()).dialog {
        Some(Dialog::Presence(opened)) => Some(opened.key.1.clone()),
        _ => None,
    }
}

fn planned(rt: &Runtime<App>, kind: &str) -> usize {
    rt.state
        .data
        .approval_keys
        .test_planned()
        .into_iter()
        .filter(|planned| *planned == kind)
        .count()
}

fn phase(rt: &Runtime<App>, id: &str) -> Option<Phase> {
    rt.state
        .data
        .approval_keys
        .requests
        .get(&(VM.to_owned(), id.to_owned()))
        .map(|held| held.phase)
}

fn key(id: &str) -> (String, String) {
    (VM.to_owned(), id.to_owned())
}

fn broadcast(rt: &mut Runtime<App>, watch: &alfonso_core::presence_approval::Watch) {
    let at = now(rt);
    let mut group = notice("broadcast", at + 120_000);
    group["any_device"] = json!(true);
    group["computer_name"] = json!("Hosted Computer");
    rt.update(|s, _| s.data.approval_keys.test_notice(watch, &group, at));
    rt.frame(0.);
    rt.frame(0.);
}

#[test]
fn a_shared_notice_for_another_pairing_neither_opens_setup_nor_claims_the_request_id() {
    for field in ["computer", "device_fingerprint", "pairing_id"] {
        let (mut rt, watch) = window(true);
        let at = now(&rt);
        let mut wrong = notice("broadcast", at + 120_000);
        wrong["any_device"] = json!(true);
        wrong["computer_name"] = json!("Hosted Computer");
        wrong[field] = json!("different");
        rt.update(|s, _| s.data.approval_keys.test_notice(&watch, &wrong, at));
        rt.frame(0.);
        rt.frame(0.);
        left_everywhere(&rt, "broadcast");
        assert!(
            rt.state.data.approval_keys.test_planned().is_empty(),
            "{field}"
        );

        // Every device's notice carries the same request id.
        broadcast(&mut rt, &watch);
        assert_eq!(dialog_for(&rt).as_deref(), Some("broadcast"));
        assert_eq!(phase(&rt, "broadcast"), Some(Phase::Open));
        assert!(drawn(&rt, "Hosted Computer"));
        assert!(rt.state.data.approval_keys.test_planned().is_empty());
    }
}

#[test]
fn cancelling_the_system_check_closes_only_the_shared_prompt() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "other");
    broadcast(&mut rt, &watch);
    assert_eq!(dialog_for(&rt).as_deref(), Some("broadcast"));
    approve_in_dialog(&mut rt, "broadcast");
    assert_eq!(planned(&rt, "sign"), 1);
    sign(&mut rt, true);
    assert_eq!(planned(&rt, "answer"), 0);
    assert_eq!(dialog_for(&rt).as_deref(), Some("other"));
    assert_eq!(planned(&rt, "sign"), 0);
    assert!(rt.state.data.approval_keys.cells.waiting.is_empty());
    broadcast(&mut rt, &watch);
    assert_eq!(dialog_for(&rt).as_deref(), Some("other"));
}

#[test]
fn losing_the_watch_dismisses_the_shared_prompt_without_declining() {
    let (mut rt, watch) = window(true);
    broadcast(&mut rt, &watch);
    assert_eq!(dialog_for(&rt).as_deref(), Some("broadcast"));
    let at = now(&rt);
    rt.update(|s, _| s.data.approval_keys.test_watch_ended(VM, &watch, at));
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(planned(&rt, "sign"), 0);
    assert_eq!(planned(&rt, "answer"), 0);
    assert_eq!(dialog_for(&rt), None);
    assert!(rt.state.data.approval_keys.cells.waiting.is_empty());
    let mut next = None;
    rt.update(|s, _| next = Some(s.data.approval_keys.test_open_watch(VM)));
    rt.frame(0.);
    broadcast(&mut rt, &watch);
    assert_eq!(dialog_for(&rt), None, "no fresh notice yet");
    broadcast(&mut rt, &next.unwrap());
    assert_eq!(dialog_for(&rt).as_deref(), Some("broadcast"));
    assert_eq!(planned(&rt, "sign"), 0);
    assert_eq!(planned(&rt, "answer"), 0);
}

#[test]
fn a_shared_prompt_explains_the_effect_of_decline_and_close() {
    let (mut rt, watch) = window(true);
    broadcast(&mut rt, &watch);
    assert!(drawn(
        &rt,
        "Close hides it here. Decline ends it on all devices."
    ));
    assert!(drawn(&rt, "2:00 left"));
    assert!(drawn(&rt, "on Hosted Computer"));
    assert!(
        !drawn(&rt, words::FOOT),
        "a shared prompt claimed only this computer can answer"
    );
    rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    rt.frame(0.);
    assert_eq!(dialog_for(&rt), None);
    assert!(rt.state.data.approval_keys.cells.waiting.is_empty());
    assert_eq!(planned(&rt, "answer"), 0);
    assert_eq!(planned(&rt, "sign"), 0);
}

#[test]
fn a_confirmation_shows_recorded_folder_prompts_and_distinguishes_literal_codes() {
    use sha2::{Digest, Sha256};

    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/projects-place-v1/paired-approval-prompts.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 6);
    let recorded = rows.iter().map(|row| {
        let text = row["prompt"].as_str().unwrap();
        assert!(!text.contains('\n'));
        (text, text)
    });
    // Older senders may supply raw controls. A printable escape sequence
    // must not look like the code used to expose a real control character.
    let controls = [
        ("one\ntwo\u{202e}", r"one\u{000A}two\u{202E}"),
        (r"one\u{000A}two\u{202E}", r"one\\u{000A}two\\u{202E}"),
    ];
    for (summary, shown) in recorded.chain(controls) {
        let digest = format!("sha256:{}", hex::encode(Sha256::digest(summary)));
        for shared in [false, true] {
            let (mut rt, watch) = window(true);
            let at = now(&rt);
            let mut request = notice("folders", at + 120_000);
            request["asked_by"] = json!("Fonsos\nand Projects");
            request["summary"] = json!(summary);
            request["summary_sha256"] = json!(digest);
            if shared {
                request["any_device"] = json!(true);
                request["computer_name"] = json!("Field\nComputer");
            }
            rt.update(|s, _| s.data.approval_keys.test_notice(&watch, &request, at));
            rt.frame(0.);
            rt.frame(0.);
            assert_eq!(dialog_for(&rt).as_deref(), Some("folders"));
            let original = &rt.state.data.approval_keys.requests[&key("folders")].request;
            assert_eq!(original.summary, summary);
            assert_eq!(original.summary_sha256, digest);
            assert!(drawn(&rt, r"Fonsos\u{000A}and Projects"));
            if shared {
                assert!(drawn(&rt, r"Field\u{000A}Computer"));
                assert!(!drawn(&rt, words::FOOT));
            }
            assert!(drawn(&rt, shown), "{shown}, shared={shared}");
            assert_eq!(planned(&rt, "sign"), 0);
            assert_eq!(planned(&rt, "answer"), 0);
        }
    }
}

#[test]
fn only_a_targeted_prompt_claims_exclusive_access() {
    for system in [System::Mac, System::Windows, System::Linux] {
        let (mut rt, watch) = window(true);
        rt.update(|s, _| s.data.approval_keys.system = system);
        ask(&mut rt, &watch, "single");
        assert!(drawn(
            &rt,
            "You can answer only on the computer showing this window."
        ));
        assert!(!drawn(&rt, "Only this computer can answer"));
        assert!(drawn(&rt, "Expires in 2:00."));
        assert!(!drawn(&rt, "all devices"));
        let end = now(&rt) + 120_001;
        set_now(&mut rt, end);
        rt.frame(0.);
        assert!(drawn(&rt, words::EXPIRED));
        assert!(!drawn(&rt, "all devices"));
        assert_eq!(planned(&rt, "answer"), 0);

        let (mut rt, watch) = window(true);
        rt.update(|s, _| s.data.approval_keys.system = system);
        broadcast(&mut rt, &watch);
        assert!(drawn(
            &rt,
            "Close hides it here. Decline ends it on all devices."
        ));
        assert!(!drawn(&rt, words::FOOT));
        let end = now(&rt) + 120_001;
        set_now(&mut rt, end);
        rt.frame(0.);
        // Unlike a targeted request, a shared one closes at expiry.
        assert_eq!(dialog_for(&rt), None);
        assert_eq!(phase(&rt, "broadcast"), None);
        assert!(!drawn(&rt, words::FOOT));
        assert!(!drawn(&rt, "all devices"));
        assert_eq!(planned(&rt, "sign"), 0);
        assert_eq!(planned(&rt, "answer"), 0);
    }
}

#[test]
fn closing_a_shared_prompt_rejects_a_late_unlock_and_remembers_only_that_request() {
    let dir = std::env::temp_dir().join(format!("alfonso-shared-check-{}", std::process::id()));
    let (mut rt, watch) = window(true);
    let at = now(&rt);
    rt.update(|s, _| s.data.approval_keys.load_dismissals(&dir, at));
    broadcast(&mut rt, &watch);
    approve_in_dialog(&mut rt, "broadcast");
    assert_eq!(planned(&rt, "sign"), 1);
    rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    sign(&mut rt, false);
    assert_eq!(planned(&rt, "answer"), 0);
    assert_eq!(dialog_for(&rt), None);
    drop(rt);
    let saved = std::fs::read_to_string(dir.join("closed-confirmations.json")).unwrap();
    let marks: std::collections::BTreeMap<String, u64> = serde_json::from_str(&saved).unwrap();
    assert_eq!(marks.len(), 1);
    let (digest, until) = marks.first_key_value().unwrap();
    assert_eq!(digest.len(), 64);
    assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(*until, (at + 120_000) as u64);
    let (mut rt, watch) = window(true);
    rt.update(|s, _| s.data.approval_keys.load_dismissals(&dir, at));
    broadcast(&mut rt, &watch);
    assert_eq!(dialog_for(&rt), None);
    assert!(rt.state.data.approval_keys.cells.waiting.is_empty());
    ask(&mut rt, &watch, "different");
    assert_eq!(dialog_for(&rt).as_deref(), Some("different"));
    set_now(&mut rt, at + 1);
    broadcast(&mut rt, &watch);
    assert_eq!(dialog_for(&rt).as_deref(), Some("broadcast"));
    assert_eq!(planned(&rt, "answer"), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_unrelated_broadcast_can_never_spend_a_paired_card_press() {
    let (mut rt, watch) = window(true);
    card_press(&mut rt);
    let at = now(&rt);
    broadcast(&mut rt, &watch);
    assert_eq!(planned(&rt, "sign"), 0);
    assert_eq!(dialog_for(&rt).as_deref(), Some("broadcast"));
    assert!(drawn(&rt, "Hosted Computer"));
    assert_eq!(phase(&rt, "broadcast"), Some(Phase::Open));
    let withdrawn = json!({"request_id":"broadcast","ended":"withdrawn"});
    rt.update(|s, _| s.data.approval_keys.test_notice(&watch, &withdrawn, at));
    rt.frame(0.);
    rt.frame(0.);
    assert_ne!(phase(&rt, "broadcast"), Some(Phase::Open));
    assert_eq!(planned(&rt, "sign"), 0);
}

/// A request that follows the card's press within ten seconds opens the
/// check at once, with no dialog; a second request inside those ten
/// seconds finds the press spent and gets the dialog.
#[test]
fn the_cards_press_opens_one_check_directly_and_a_second_request_gets_the_dialog() {
    let (mut rt, watch) = window(true);
    card_press(&mut rt);
    ask(&mut rt, &watch, "r1");
    assert_eq!(
        dialog_for(&rt),
        None,
        "no dialog for the request the press caused"
    );
    assert_eq!(phase(&rt, "r1"), Some(Phase::Checking { direct: true }));
    assert_eq!(planned(&rt, "sign"), 1);
    ask(&mut rt, &watch, "r2");
    assert_eq!(dialog_for(&rt).as_deref(), Some("r2"));
    assert_eq!(phase(&rt, "r2"), Some(Phase::Open));
    assert_eq!(planned(&rt, "sign"), 1, "the second waits for a press");
}

/// A request more than ten seconds after the card's press, or with no
/// press, opens the dialog and starts no check.
#[test]
fn a_request_past_the_ten_seconds_gets_the_dialog() {
    let (mut rt, watch) = window(true);
    card_press(&mut rt);
    // Eleven seconds of the window's clock, which the gate reads.
    rt.frame(11.);
    ask(&mut rt, &watch, "late");
    assert_eq!(
        dialog_for(&rt).as_deref(),
        Some("late"),
        "phase {:?}, planned {:?}",
        phase(&rt, "late"),
        rt.state.data.approval_keys.test_planned()
    );

    assert_eq!(planned(&rt, "sign"), 0);
}

/// However often Approve is pressed, a request is signed once: it stays
/// held while its check is open and while its answer is out.
#[test]
fn a_request_is_never_signed_twice() {
    let (mut rt, watch) = window(true);
    card_press(&mut rt);
    ask(&mut rt, &watch, "r1");
    assert_eq!(planned(&rt, "sign"), 1);
    for _ in 0..2 {
        // A second apart, so the gate takes each as a fresh press and only
        // the presence rules can refuse it.
        rt.frame(1.);
        rt.update(|s, _| {
            let which = s.windows.first_id();
            presence_ui::approve(s, which, &key("r1"), "presence-approve", Press::Direct);
        });
        rt.frame(0.);
    }
    assert_eq!(planned(&rt, "sign"), 1, "a second signature was started");
}

/// Past its expiry a request can't be approved and says so; at its hard
/// end, ten seconds later, it and its dialog go.
#[test]
fn an_expired_request_takes_no_answer_and_leaves_ten_seconds_later() {
    let (mut rt, watch) = window(true);
    let start = now(&rt);
    ask(&mut rt, &watch, "r1");
    assert_eq!(dialog_for(&rt).as_deref(), Some("r1"));
    set_now(&mut rt, start + 120_000);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presence_ui::approve(s, which, &key("r1"), "presence-approve", Press::Direct);
    });
    assert_eq!(planned(&rt, "sign"), 0, "nothing signed past the expiry");
    set_now(&mut rt, start + 130_001);
    rt.frame(0.);
    assert!(rt.state.data.approval_keys.requests.is_empty());
    assert_eq!(dialog_for(&rt), None);
}

#[test]
fn presence_expiry_on_the_filing_computer_controls_words_and_answers() {
    for skew in [600_000, -600_000] {
        let (mut rt, watch) = window(true);
        let here = now(&rt);
        rt.update(|s, _| {
            let reading = Reading::for_tests(here + skew, std::time::Instant::now());
            assert!(s.data.approvals.learn_clock(Some(VM), Some(reading), here));
        });
        let clock = rt.state.data.approvals.clock_on(Some(VM));
        let there = clock.their_time(here);
        assert!((there - here - skew).abs() < 1_000);

        let arrive = |rt: &mut Runtime<App>, id, expires| {
            rt.update(|s, _| {
                s.data
                    .approval_keys
                    .test_notice_on(&watch, &notice(id, expires), here, clock);
            });
            rt.frame(0.);
        };

        arrive(&mut rt, "over", there - 1);
        assert_eq!(dialog_for(&rt).as_deref(), Some("over"));
        assert!(drawn(&rt, words::EXPIRED));
        assert_eq!(focusable(&rt, "presence-approve"), Some(false));
        approve_in_dialog(&mut rt, "over");
        assert_eq!(planned(&rt, "sign"), 0);

        arrive(&mut rt, "open", there + 119_501);
        assert_eq!(dialog_for(&rt).as_deref(), Some("open"));
        assert!(drawn(&rt, "Expires in 2:00."));
        assert_eq!(focusable(&rt, "presence-approve"), Some(true));
        let keys = &rt.state.data.approval_keys;
        assert_eq!(
            keys.presence
                .rows(&keys.registration, |_| there as u64)
                .map(|row| (row.request.request_id.as_str(), row.availability))
                .collect::<Vec<_>>(),
            [
                ("over", Availability::Expired),
                ("open", Availability::Answerable)
            ]
        );

        rt.update(|s, _| s.close_dialog(s.windows.first_id()));
        rt.frame(0.);
        assert_eq!(rt.state.data.approval_keys.cells.waiting.len(), 1);
        let waiting = &rt.state.data.approval_keys.cells.waiting[0];
        assert_eq!(waiting.request_id, "open");
        assert_eq!(
            waiting.clock.our_time(waiting.expires_at_ms),
            here + 119_501
        );
        rt.update(|s, _| {
            let which = s.windows.first_id();
            crate::dialog::presence::open(
                s,
                crate::dialog::one_holder::By::Itself(which),
                key("open"),
            );
        });
        rt.frame(0.);
        approve_in_dialog(&mut rt, "open");
        assert_eq!(planned(&rt, "sign"), 1);

        // A signature that comes back at the filing computer's exact cutoff
        // no longer gives permission to send, even between local seconds.
        let end = here + 119_501;
        set_now(&mut rt, end);
        assert!(drawn(&rt, words::EXPIRED));
        rt.update(|s, _| s.data.approval_keys.test_sign_on(false, end, clock));
        assert_eq!(planned(&rt, "answer"), 0);
    }
}

/// Decline answers no with no signature and no check of the person.
#[test]
fn decline_sends_one_answer_with_no_check() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "r1");
    let _ = crate::gate::take_authorized();
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presence_ui::decline(s, which, &key("r1"), "presence-decline", Press::Direct);
    });
    assert_eq!(planned(&rt, "answer"), 1);
    assert_eq!(planned(&rt, "sign"), 0);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "presence.decline");
    assert_eq!(phase(&rt, "r1"), Some(Phase::Sending { decline: true }));
}

/// Set up, pressed on a stand-in row seat. Every test that uses it settles
/// the set-up's steps before the window draws again, so no poll ever looks
/// for that row.
fn set_up(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let seat = Seat {
            window: s.windows.first_id(),
            surface: Surface::Row(1),
            control: "row".into(),
        };
        crate::source::approval_key::presses::set_up(s, seat, VM, Press::Direct);
    });
}

fn confirmed(rt: &mut Runtime<App>, reply: Result<ConfirmReply, Failure<ConfirmRefusal>>) {
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
            panic!("set-up starts with Connected Devices on this computer");
        };
        keys.test_confirmed(&ticket, reply);
    });
}

/// Set up asks Connected Devices on this computer first, and only once it
/// has registered the key goes to the vault there; a refusal says what the
/// person can do and sends nothing more; a lost answer is read, never sent
/// again.
#[test]
fn set_up_confirms_then_registers_and_refusals_say_why() {
    let (mut rt, _) = window(false);
    set_up(&mut rt);
    assert_eq!(rt.state.data.approval_keys.test_planned(), ["confirm"]);
    let fingerprint = {
        let keys = &rt.state.data.approval_keys;
        let view = keys.view(VM);
        assert_eq!(
            view.busy,
            Some(alfonso_core::approval_registration::Busy::SettingUp)
        );
        hex_fingerprint(&rt)
    };
    confirmed(
        &mut rt,
        Ok(ConfirmReply::Registered(RegisteredFacts {
            pairing: facts(),
            approval_key_fingerprint: fingerprint,
        })),
    );
    assert_eq!(rt.state.data.approval_keys.test_planned(), ["vault"]);
    assert!(rt.state.data.approval_keys.test_registered(VM).is_some());

    let (mut rt, _) = window(false);
    set_up(&mut rt);
    confirmed(
        &mut rt,
        Err(Failure::Refused(ConfirmRefusal::VouchRefused(
            VouchRefusal::NotAllowed,
        ))),
    );
    assert!(rt.state.data.approval_keys.test_planned().is_empty());
    let view = rt.state.data.approval_keys.view(VM);
    assert_eq!(
        words::refusal(&view.facts("Test VM", "mac-garden", System::Mac)).map(|r| r.words),
        Some(words::not_allowed("Test VM", "mac-garden"))
    );

    let (mut rt, _) = window(false);
    set_up(&mut rt);
    confirmed(
        &mut rt,
        Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
    );
    assert_eq!(
        rt.state.data.approval_keys.test_planned(),
        ["status"],
        "an answer that didn't arrive is read, not sent again"
    );
}

fn hex_fingerprint(rt: &Runtime<App>) -> String {
    let keys = &rt.state.data.approval_keys;
    match keys.view(VM).key {
        words::KeyState::Found { .. } => {}
        other => panic!("the key in memory: {other:?}"),
    }
    keys.test_fingerprint()
}

fn turn_off(rt: &mut Runtime<App>) {
    rt.frame(1.);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        crate::source::approval_key::presses::turn_off(s, which, VM, "row", Press::Direct);
    });
    assert_eq!(
        rt.state.data.approval_keys.test_planned(),
        ["remove"],
        "Turn off sends one removal and asks for no check"
    );
}

fn withdrawn(rt: &mut Runtime<App>, watch: &alfonso_core::presence_approval::Watch, id: &str) {
    let at = now(rt);
    rt.update(|s, _| {
        s.data.approval_keys.test_notice(
            watch,
            &json!({"request_id": id, "ended": "withdrawn"}),
            at,
        )
    });
    rt.frame(0.);
    rt.frame(0.);
}

fn left_everywhere(rt: &Runtime<App>, id: &str) {
    assert_eq!(dialog_for(rt), None, "no dialog left asking");
    assert!(
        rt.state.data.approval_keys.cells.waiting.is_empty(),
        "nothing left in Approvals"
    );
    assert!(
        !matches!(
            phase(rt, id),
            Some(
                Phase::Open | Phase::Checking { .. } | Phase::Sending { .. } | Phase::Ended { .. }
            )
        ),
        "{:?}",
        phase(rt, id)
    );
}

/// After Turn off, Test VM withdraws the request it had open for this
/// desktop: whichever arrives first, the removal's answer or the notice,
/// the request leaves every screen at once and is never offered again.
#[test]
fn a_request_withdrawn_by_turn_off_leaves_without_a_word() {
    for notice_first in [false, true] {
        let (mut rt, watch) = window(true);
        ask(&mut rt, &watch, "r1");
        assert_eq!(dialog_for(&rt).as_deref(), Some("r1"));
        turn_off(&mut rt);
        if notice_first {
            withdrawn(&mut rt, &watch, "r1");
            rt.update(|s, _| s.data.approval_keys.test_removed(VM));
        } else {
            rt.update(|s, _| s.data.approval_keys.test_removed(VM));
            rt.frame(0.);
            withdrawn(&mut rt, &watch, "r1");
        }
        rt.frame(0.);
        rt.frame(0.);
        left_everywhere(&rt, "r1");
        // Its hard end passes without it coming back.
        let later = now(&rt) + 130_001;
        set_now(&mut rt, later);
        rt.frame(0.);
        assert!(rt.state.data.approval_keys.requests.is_empty());
        assert_eq!(dialog_for(&rt), None);
    }
}

/// Withdrawn with this computer still set up there (Test VM changed its
/// mind): the dialog says so, its buttons off, and closes ten seconds later.
#[test]
fn a_request_withdrawn_while_set_up_says_so_then_closes() {
    let (mut rt, watch) = window(true);
    let start = now(&rt);
    ask(&mut rt, &watch, "r1");
    withdrawn(&mut rt, &watch, "r1");
    assert_eq!(dialog_for(&rt).as_deref(), Some("r1"));
    assert!(matches!(
        phase(&rt, "r1"),
        Some(Phase::Ended {
            words: words::WITHDRAWN,
            ..
        })
    ));
    set_now(&mut rt, start + 10_001);
    rt.frame(0.);
    assert_eq!(dialog_for(&rt), None);
}

/// Whether `words` are drawn anywhere in the window, for somebody to see.
fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|node| {
        !node.exiting
            && node.opacity > 0.
            && node
                .text
                .as_deref()
                .is_some_and(|text| text.contains(words))
    })
}

/// Whether the control keyed `key` is drawn and can take the keyboard.
fn focusable(rt: &Runtime<App>, key: &str) -> Option<bool> {
    rt.elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some(key))
        .map(|node| node.focusable)
}

fn other(rt: &Runtime<App>) -> String {
    rt.state.data.approval_computer_name(VM)
}

/// Approve in the open dialog, a second after the last press.
fn approve_in_dialog(rt: &mut Runtime<App>, id: &str) {
    rt.frame(1.);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presence_ui::approve(s, which, &key(id), "presence-approve", Press::Direct);
    });
    rt.frame(0.);
}

fn sign(rt: &mut Runtime<App>, cancel: bool) {
    let at = now(rt);
    rt.update(|s, _| s.data.approval_keys.test_sign(cancel, at));
    rt.frame(0.);
    rt.frame(0.);
}

fn reply(rt: &mut Runtime<App>, reply: Result<Vec<u8>, subc_client_rs::CallError>) {
    let at = now(rt);
    rt.update(|s, _| s.data.approval_keys.test_answer(reply, at));
    rt.frame(0.);
    rt.frame(0.);
}

/// An answer that didn't end the request is shown as core left it: not
/// sent and open again, or of unknown result and held, never sent again;
/// one sent straight from a card's press shows its outcome in the dialog.
#[test]
fn an_answer_that_did_not_end_the_request_says_how_it_went_and_is_not_sent_again() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "r1");
    approve_in_dialog(&mut rt, "r1");
    sign(&mut rt, false);
    assert_eq!(phase(&rt, "r1"), Some(Phase::Sending { decline: false }));
    reply(
        &mut rt,
        Err(subc_client_rs::CallError::NotSent("no link".into())),
    );
    assert_eq!(phase(&rt, "r1"), Some(Phase::Open), "left sending");
    assert!(drawn(&rt, words::UNSENT));
    assert_eq!(focusable(&rt, "presence-approve"), Some(true), "open again");
    assert_eq!(planned(&rt, "answer"), 0, "sent again by itself");

    let (mut rt, watch) = window(true);
    card_press(&mut rt);
    ask(&mut rt, &watch, "r2");
    assert_eq!(dialog_for(&rt), None);
    sign(&mut rt, false);
    reply(&mut rt, Ok(b"not a reply".to_vec()));
    assert_eq!(
        dialog_for(&rt).as_deref(),
        Some("r2"),
        "a direct press's outcome left hidden"
    );
    assert!(drawn(&rt, &words::outcome_unknown(&other(&rt), true)));
    assert_eq!(focusable(&rt, "presence-approve"), Some(false));
    assert_eq!(focusable(&rt, "presence-decline"), Some(false));
    assert_eq!(planned(&rt, "answer"), 0);
    // Once the watch has closed, nothing is being checked any more.
    let at = now(&rt);
    rt.update(|s, _| s.data.approval_keys.test_watch_ended(VM, &watch, at));
    rt.frame(0.);
    rt.frame(0.);
    assert!(drawn(&rt, &words::outcome_unknown(&other(&rt), false)));
    assert!(!drawn(&rt, &words::checking(&other(&rt))));
    assert_eq!(focusable(&rt, "presence-approve"), Some(false));
    assert_eq!(focusable(&rt, "presence-decline"), Some(false));
}

/// The first check follows the card without a dialog. After a timeout,
/// approving in the dialog and getting another timeout must not stack a
/// second copy of this request behind the first.
#[test]
fn one_confirmation_dialog_per_request_after_timeouts_or_cancellation() {
    let (mut rt, watch) = window(true);
    card_press(&mut rt);
    ask(&mut rt, &watch, "r1");
    assert_eq!(dialog_for(&rt), None);
    for (attempt, cancel) in [false, false, true].into_iter().enumerate() {
        if attempt != 0 {
            approve_in_dialog(&mut rt, "r1");
        }
        assert_eq!(planned(&rt, "sign"), 1);
        sign(&mut rt, cancel);
        if !cancel {
            assert_eq!(planned(&rt, "answer"), 1);
            reply(
                &mut rt,
                Err(subc_client_rs::CallError::NotSent("deadline".into())),
            );
            assert!(drawn(&rt, words::UNSENT));
        }
        assert_eq!(dialog_for(&rt).as_deref(), Some("r1"));
        let w = rt.state.windows.get(rt.state.windows.first_id());
        assert!(
            !w.covered_dialogs.iter().any(|(dialog, _)| {
                matches!(dialog, Dialog::Presence(open) if open.key == key("r1"))
            }),
            "duplicate confirmation after attempt {}",
            attempt + 1
        );
        assert_eq!(planned(&rt, "sign"), 0);
        assert_eq!(planned(&rt, "answer"), 0);
    }
    ask(&mut rt, &watch, "r2");
    assert_eq!(dialog_for(&rt).as_deref(), Some("r2"));
    assert_eq!(planned(&rt, "sign"), 0);
    assert!(
        rt.state.data.approval_keys.cells.waiting.is_empty(),
        "the covered dialog is already open"
    );
}

/// A check cancelled after its request ended there never brings the
/// request back to be answered.
#[test]
fn a_late_cancelled_check_does_not_reopen_an_ended_request() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "r1");
    approve_in_dialog(&mut rt, "r1");
    assert_eq!(phase(&rt, "r1"), Some(Phase::Checking { direct: false }));
    withdrawn(&mut rt, &watch, "r1");
    sign(&mut rt, true);
    assert!(
        matches!(
            phase(&rt, "r1"),
            Some(Phase::Ended {
                words: words::WITHDRAWN,
                ..
            })
        ),
        "{:?}",
        phase(&rt, "r1")
    );
    assert_eq!(focusable(&rt, "presence-approve"), Some(false));
}

/// A decline on its way reads Declining…, and no button takes the keyboard.
#[test]
fn a_decline_on_its_way_reads_declining() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "r1");
    rt.frame(1.);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presence_ui::decline(s, which, &key("r1"), "presence-decline", Press::Direct);
    });
    rt.frame(0.);
    rt.frame(0.);
    assert!(drawn(&rt, words::DECLINING));
    assert!(!drawn(&rt, words::APPROVING));
    assert_eq!(focusable(&rt, "presence-decline"), Some(false));
    assert_eq!(focusable(&rt, "presence-approve"), Some(false));
}

/// Expired before the answer arrived: the dialog says so and takes no
/// press.
#[test]
fn an_answer_that_arrives_after_the_expiry_says_so() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "r1");
    approve_in_dialog(&mut rt, "r1");
    sign(&mut rt, false);
    reply(
        &mut rt,
        Ok(br#"{"error":{"code":"fed_presence_expired"}}"#.to_vec()),
    );
    assert!(drawn(&rt, words::EXPIRED_BEFORE_ANSWER));
    assert_eq!(focusable(&rt, "presence-approve"), Some(false));
    assert_eq!(focusable(&rt, "presence-decline"), Some(false));
}

/// A request asking while this computer isn't set up there shows set-up as
/// the Computers row does; a typed confirmation of the set-up the dialog
/// started shows Connected Devices' own words beside Confirm and Cancel,
/// and the dialog's Cancel sends nothing.
#[test]
fn the_dialog_shows_set_up_and_a_typed_confirmations_words() {
    let (mut rt, watch) = window(false);
    ask(&mut rt, &watch, "r1");
    assert_eq!(dialog_for(&rt).as_deref(), Some("r1"));
    assert!(drawn(&rt, words::SET_UP_APPROVALS));
    press_control(&mut rt, "presence-approve");
    confirmed(&mut rt, Err(Failure::Refused(typed_refusal())));
    rt.frame(0.);
    rt.frame(0.);
    assert!(drawn(&rt, TYPED_SUMMARY), "Confirm with its words unseen");
    assert!(drawn(&rt, words::CONFIRM));
    assert!(
        focusable(&rt, "presence-cancel").is_some(),
        "Cancel beside Confirm"
    );
    press_control(&mut rt, "presence-cancel");
    rt.frame(0.);
    rt.frame(0.);
    assert!(!drawn(&rt, TYPED_SUMMARY));
    assert!(rt.state.data.approval_keys.test_planned().is_empty());
}

#[test]
fn holding_set_up_in_a_confirmation_never_approves_the_request() {
    set_up_becomes_approve(false);
}

#[test]
fn holding_set_up_never_approves_a_shared_request() {
    set_up_becomes_approve(true);
}

fn set_up_becomes_approve(shared: bool) {
    let (mut rt, watch) = window(false);
    let id = if shared {
        broadcast(&mut rt, &watch);
        "broadcast"
    } else {
        ask(&mut rt, &watch, "r1");
        "r1"
    };
    rt.frame(1.);
    assert!(drawn(&rt, words::SET_UP_APPROVALS));
    let control = "presence-approve";
    let [x, y, w, h] = crate::screen_tests::rect_of(&rt, control).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    // Setup from the Computers row finishes while the pointer is down.
    set_up(&mut rt);
    let fingerprint = hex_fingerprint(&rt);
    confirmed(
        &mut rt,
        Ok(ConfirmReply::Registered(RegisteredFacts {
            pairing: facts(),
            approval_key_fingerprint: fingerprint,
        })),
    );
    rt.update(|s, _| s.data.approval_keys.test_vault_stored());
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(dialog_for(&rt).as_deref(), Some(id));
    assert!(!drawn(&rt, words::SET_UP_APPROVALS));
    assert_eq!(focusable(&rt, control), Some(true));
    let [left, top, width, height] = crate::screen_tests::rect_of(&rt, control).unwrap();
    let (x, y) = (left + width / 2., top + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(planned(&rt, "sign"), 0, "Set up became Approve");
    assert_eq!(planned(&rt, "answer"), 0);
    press_control(&mut rt, control);
    assert_eq!(planned(&rt, "sign"), 1);
    if shared {
        withdrawn(&mut rt, &watch, id);
        sign(&mut rt, false);
        assert_eq!(planned(&rt, "answer"), 0);
        assert_eq!(planned(&rt, "sign"), 0);
    }
}

#[test]
fn return_on_set_up_waits_for_the_approve_button_to_be_painted() {
    let (mut rt, watch) = window(false);
    ask(&mut rt, &watch, "r1");
    rt.frame(1.);
    assert!(drawn(&rt, words::SET_UP_APPROVALS));
    let reply = StatusReply::Registered(RegisteredFacts {
        pairing: facts(),
        approval_key_fingerprint: hex_fingerprint(&rt),
    });
    let at = now(&rt);
    rt.update(|s, _| {
        s.data
            .approval_keys
            .test_read(VM, 1, 0, Ok(super::unverified(reply)), at)
    });
    crate::screen_tests::physical_return(&mut rt);
    assert_eq!(planned(&rt, "sign"), 0);
    assert_eq!(planned(&rt, "answer"), 0);
    rt.frame(1.);
    assert!(!drawn(&rt, words::SET_UP_APPROVALS));
    crate::screen_tests::physical_return(&mut rt);
    assert_eq!(planned(&rt, "sign"), 1);
}

#[test]
fn holding_approve_never_checks_the_next_confirmation() {
    hold_across_the_next_confirmation("presence-approve", "sign");
}

#[test]
fn holding_decline_never_answers_the_next_confirmation() {
    hold_across_the_next_confirmation("presence-decline", "answer");
}

fn hold_across_the_next_confirmation(control: &str, action: &str) {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "first");
    rt.frame(1.);
    assert_eq!(dialog_for(&rt).as_deref(), Some("first"));
    let [x, y, w, h] = crate::screen_tests::rect_of(&rt, control).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    ask(&mut rt, &watch, "second");
    assert_eq!(dialog_for(&rt).as_deref(), Some("second"));
    let [left, top, width, height] = crate::screen_tests::rect_of(&rt, control).unwrap();
    let (x, y) = (left + width / 2., top + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(planned(&rt, "sign"), 0);
    assert_eq!(planned(&rt, "answer"), 0);
    press_control(&mut rt, control);
    assert_eq!(planned(&rt, action), 1);
    assert_eq!(phase(&rt, "first"), Some(Phase::Open));
    assert_ne!(phase(&rt, "second"), Some(Phase::Open));
}

/// The summary of the typed confirmation in Connected Devices' sample.
pub(super) const TYPED_SUMMARY: &str =
    "Let Alfonso on this computer answer approvals from \"Test VM\"?";

/// The typed confirmation Connected Devices' sample asks for
/// (`desktop-approver-v2.6`, `approval_key_confirm.typed.initial`).
pub(super) fn typed_refusal() -> ConfirmRefusal {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/callosum-desktop-approver-v2.6/cases.json"
    ))
    .unwrap();
    let body = sample
        .pointer("/approval_key_confirm/typed/initial/reply")
        .and_then(|reply| reply.as_str())
        .unwrap();
    let Err(alfonso_core::wire::paired_approval::ReplyError::Refused(refusal)) =
        alfonso_core::wire::paired_approval::registration::decode_confirm(
            format!("{{\"error\":{body}}}").as_bytes(),
        )
    else {
        panic!("the sample's typed confirmation");
    };
    refusal
}

/// Clicks the control keyed `key`, a second after the last press.
fn press_control(rt: &mut Runtime<App>, key: &str) {
    rt.frame(1.);
    let rect = crate::screen_tests::rect_of(rt, key).expect("the control drawn");
    crate::screen_tests::click(rt, rect);
    rt.frame(0.);
    rt.frame(0.);
}

/// A status read that failed is tried again after a pause, growing; one
/// sent before a later write is set aside, never taken as the state now.
#[test]
fn a_failed_status_read_is_tried_again_and_a_late_one_is_set_aside() {
    let (mut rt, _) = window(false);
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let writes = keys.test_writes(VM);
        keys.test_status(VM, writes, Err(Failure::Unreachable), 0);
        assert_eq!(
            keys.test_status_retry(VM),
            Some((2_000, std::time::Duration::from_secs(2)))
        );
        keys.test_status(VM, writes, Err(Failure::Unreachable), 2_000);
        assert_eq!(
            keys.test_status_retry(VM),
            Some((6_000, std::time::Duration::from_secs(4)))
        );
        // A write starts; a reply to a read sent before it says Registered.
        let before = keys.test_last_status(VM);
        keys.test_write(VM);
        let stale = StatusReply::Registered(RegisteredFacts {
            pairing: facts(),
            approval_key_fingerprint: "other".into(),
        });
        keys.test_status(VM, writes, Ok(stale), 3_000);
        assert_eq!(
            keys.test_last_status(VM),
            before,
            "a late read taken as now"
        );
        // The same read after the write is taken.
        let now_writes = keys.test_writes(VM);
        keys.test_status(VM, now_writes, Ok(StatusReply::None(facts())), 4_000);
        assert_eq!(keys.test_status_retry(VM), None);
    });
}

/// A watch that delivers is healthy: its next end pauses from the first
/// step again.
#[test]
fn a_healthy_watch_starts_its_pauses_afresh() {
    let (mut rt, watch) = window(true);
    rt.update(|s, _| {
        s.data
            .approval_keys
            .test_reopen(VM, Some((0, std::time::Duration::from_secs(60))))
    });
    ask(&mut rt, &watch, "r1");
    assert_eq!(rt.state.data.approval_keys.test_reopen_of(VM), None);
}

/// Turn off whose answer never came reads as being checked once its one
/// read goes, not as setting up or off, and nothing is sent again.
#[test]
fn a_turn_off_whose_answer_was_lost_reads_as_checking() {
    let (mut rt, _) = window(true);
    turn_off(&mut rt);
    rt.update(|s, _| s.data.approval_keys.test_removal_lost(VM));
    assert_eq!(rt.state.data.approval_keys.test_planned(), ["read status"]);
    // The poll sends the one read it queued, as the source runs it.
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(super::Planned::ReadStatus(computer)) = keys.planned.pop() else {
            panic!("the lost Turn off queues one read");
        };
        let read = keys.registration.read_status(&computer);
        assert!(
            matches!(read, Some(Action::ReadStatus(..))),
            "the queued read didn't go as a read"
        );
    });
    let keys = &rt.state.data.approval_keys;
    let view = keys.view(VM);
    let row = words::paired_row(
        &view.facts("Test VM", "mac-garden", System::Mac),
        &view.permit(),
    );
    assert_eq!(row.status, words::READING);
    assert_eq!(row.button, "");
    assert!(!row.turn_off && !row.cancel, "a control while it reads");
    assert!(keys.test_planned().is_empty(), "something was sent again");
}

/// Unpaired, or turned off, while its dialog is open, or under another
/// dialog: the request leaves every screen at once.
#[test]
fn a_request_this_computer_no_longer_answers_leaves_open_and_covered_dialogs() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "r1");
    ask(&mut rt, &watch, "r2");
    // The second request's dialog opened over the first's.
    assert_eq!(dialog_for(&rt).as_deref(), Some("r2"));
    assert_eq!(
        rt.state.windows.first().covered_dialogs.len(),
        1,
        "the first under the second"
    );
    rt.update(|s, _| s.data.approval_keys.test_drop_requests(VM));
    // One poll clears both: the covered one is not left to come back.
    rt.frame(0.);
    assert_eq!(dialog_for(&rt), None);
    assert!(rt.state.windows.first().covered_dialogs.is_empty());
    rt.frame(0.);
    assert!(rt.state.data.approval_keys.cells.waiting.is_empty());
}

/// A label drawn on option `index`'s row of the open card.
fn option_label(rt: &Runtime<App>, index: usize) -> Option<String> {
    let key = format!("ask-option-{index}-label");
    rt.elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some(key.as_str()))
        .and_then(|node| node.text)
}

/// Test VM's vault access card on this computer, not set up there yet:
/// set-up stands in Allow's place, and a typed confirmation of the set-up
/// the card started shows Connected Devices' words beside Confirm, so
/// nothing confirms unseen words. Only the card that started it can cancel
/// it: another surface's Cancel does nothing, and the card's own brings
/// set-up back and sends nothing.
#[test]
fn a_paired_vault_card_shows_a_typed_confirmations_words_beside_confirm() {
    let (mut rt, _) = window(false);
    let id = typed_on_vault_card(&mut rt);
    assert_eq!(option_label(&rt, 0).as_deref(), Some(words::CONFIRM));
    assert!(drawn(&rt, TYPED_SUMMARY), "Confirm with its words unseen");
    let first = rt.state.windows.first_id();
    assert_eq!(
        super::owner::row_observer(&rt.state, first, VM, 1),
        Some(alfonso_core::panes::approval_key::Observer::SameWindow),
        "a Computers row under the card offers its confirmation"
    );
    let attempt = rt
        .state
        .data
        .approval_keys
        .attempt(&Chain::SetUp(VM.into()))
        .flatten()
        .expect("the card's attempt");
    rt.frame(1.);
    // Neither another card nor a Computers row can confirm or clear it.
    for surface in [Surface::Card("another-card".into()), Surface::Row(1)] {
        rt.update(|s, _| {
            let seat = Seat {
                window: s.windows.first_id(),
                surface: surface.clone(),
                control: "cancel".into(),
            };
            let chain = Chain::SetUp(VM.into());
            super::presses::cancel(s, seat.clone(), &chain, &attempt, Press::Direct);
            super::presses::set_up(s, seat.clone(), VM, Press::Direct);
            super::presses::confirm_setup(s, seat, VM, &attempt, Press::Direct);
        });
        assert!(
            rt.state.data.approval_keys.test_planned().is_empty(),
            "{surface:?} confirmed the card's confirmation"
        );
        assert!(
            rt.state
                .data
                .approval_keys
                .registration
                .confirmation_summary(VM)
                .is_some(),
            "{surface:?} cancelled the card's confirmation"
        );
    }
    rt.update(|s, _| {
        let seat = Seat {
            window: s.windows.first_id(),
            surface: Surface::Card(id.clone()),
            control: "cancel".into(),
        };
        let chain = Chain::SetUp(VM.into());
        super::presses::cancel(s, seat, &chain, &attempt, Press::Direct);
    });
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(
        option_label(&rt, 0).as_deref(),
        Some(words::SET_UP_APPROVALS)
    );
    assert!(!drawn(&rt, TYPED_SUMMARY));
    assert!(rt.state.data.approval_keys.test_planned().is_empty());
}

/// Opens Test VM's vault access card, presses its Set up approvals, and
/// answers the confirmation that sends with the sample's typed
/// confirmation; gives the card's id. The card owns that confirmation.
fn typed_on_vault_card(rt: &mut Runtime<App>) -> String {
    let card = alfonso_core::wire::consent::card(
        &crate::panes::ask_dialog::vault_access_scenes::record("grant"),
    )
    .unwrap();
    let id = card.id.clone();
    set_now(rt, card.expires_at.unwrap() - 9 * 60_000);
    list_on_vm(rt, vec![card]);
    open_card(rt, &id);
    assert_eq!(rt.state.data.approvals.computer_of(&id), Some(VM));
    assert_eq!(
        option_label(rt, 0).as_deref(),
        Some(words::SET_UP_APPROVALS)
    );
    press_option(rt);
    confirmed(rt, Err(Failure::Refused(typed_refusal())));
    rt.frame(0.);
    rt.frame(0.);
    id
}

/// Closing the card that started set-up forgets its typed confirmation:
/// opened again, it offers set-up afresh, with no summary, and nothing was
/// answered or registered.
#[test]
fn closing_the_owning_card_forgets_its_typed_confirmation() {
    let (mut rt, _) = window(false);
    let id = typed_on_vault_card(&mut rt);
    assert!(drawn(&rt, TYPED_SUMMARY));
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.);
    rt.frame(0.);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "Esc left the card open"
    );
    let keys = &rt.state.data.approval_keys;
    assert_eq!(keys.registration.confirmation_summary(VM), None);
    open_card(&mut rt, &id);
    assert_eq!(
        option_label(&rt, 0).as_deref(),
        Some(words::SET_UP_APPROVALS)
    );
    assert!(!drawn(&rt, TYPED_SUMMARY));
    let keys = &rt.state.data.approval_keys;
    assert!(keys.test_planned().is_empty(), "{:?}", keys.test_planned());
    assert!(keys.test_registered(VM).is_none());
}

/// Tabs through the open window, `times` times, and returns, in order,
/// the keys of the controls that took the keyboard.
fn tab_through(rt: &mut Runtime<App>, times: usize) -> Vec<String> {
    (0..times)
        .filter_map(|_| {
            rt.key(rune::KeyEvent {
                key: rune::Key::Tab,
                mods: rune::Mods::default(),
            });
            rt.frame(0.);
            rt.elements()
                .into_iter()
                .find(|node| !node.exiting && node.focused)
                .and_then(|node| node.key)
        })
        .collect()
}

/// A request whose words don't match the digest it came with can only be
/// declined: the dialog says so, Approve is off and out of Tab's reach,
/// and Decline sends one answer with no check of the person.
#[test]
fn a_request_this_computer_cant_verify_can_only_be_declined() {
    let (mut rt, watch) = window(true);
    let expires = now(&rt) + 120_000;
    let mut altered = notice("r1", expires);
    altered["summary"] = json!("Confirm another action");
    let at = now(&rt);
    rt.update(|s, _| s.data.approval_keys.test_notice(&watch, &altered, at));
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(dialog_for(&rt).as_deref(), Some("r1"));
    assert!(drawn(&rt, words::BAD_STATEMENT));
    assert_eq!(focusable(&rt, "presence-approve"), Some(false));
    assert_eq!(focusable(&rt, "presence-decline"), Some(true));
    let reached = tab_through(&mut rt, 6);
    assert!(
        reached.iter().any(|key| key == "presence-decline"),
        "Tab never reached Decline: {reached:?}"
    );
    assert!(
        !reached.iter().any(|key| key == "presence-approve"),
        "Tab reached an Approve that can't act: {reached:?}"
    );
    // Approving it anyway starts no check of the person.
    rt.frame(1.);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presence_ui::approve(s, which, &key("r1"), "presence-approve", Press::Direct);
    });
    rt.frame(0.);
    assert_eq!(planned(&rt, "sign"), 0);
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presence_ui::decline(s, which, &key("r1"), "presence-decline", Press::Direct);
    });
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(planned(&rt, "answer"), 1);
    assert_eq!(planned(&rt, "sign"), 0, "a decline asks for no check");
    assert!(drawn(&rt, words::DECLINING));
    let reached = tab_through(&mut rt, 6);
    assert!(
        !reached
            .iter()
            .any(|key| key == "presence-approve" || key == "presence-decline"),
        "Tab reached a button while the decline is on its way: {reached:?}"
    );
}

/// While the watch is closed the dialog says the computer can't be
/// reached, and neither Approve nor Decline acts or takes the keyboard;
/// once the watch is open again and the request comes again on it, Approve
/// is live again.
#[test]
fn a_request_whose_watch_closed_waits_for_it_to_open() {
    let (mut rt, watch) = window(true);
    ask(&mut rt, &watch, "r1");
    assert_eq!(focusable(&rt, "presence-approve"), Some(true));
    let at = now(&rt);
    rt.update(|s, _| s.data.approval_keys.test_watch_ended(VM, &watch, at));
    rt.frame(0.);
    rt.frame(0.);
    assert!(drawn(&rt, &words::watch_closed(&other(&rt))));
    assert_eq!(focusable(&rt, "presence-approve"), Some(false));
    assert_eq!(focusable(&rt, "presence-decline"), Some(false));
    let reached = tab_through(&mut rt, 6);
    assert!(
        !reached
            .iter()
            .any(|key| key == "presence-approve" || key == "presence-decline"),
        "{reached:?}"
    );
    rt.update(|s, _| {
        let which = s.windows.first_id();
        presence_ui::decline(s, which, &key("r1"), "presence-decline", Press::Direct);
    });
    rt.frame(0.);
    assert_eq!(
        planned(&rt, "answer"),
        0,
        "a decline went with the watch closed"
    );
    let mut reopened = None;
    rt.update(|s, _| reopened = Some(s.data.approval_keys.test_open_watch(VM)));
    ask(&mut rt, &reopened.unwrap(), "r1");
    assert!(!drawn(&rt, &words::watch_closed(&other(&rt))));
    assert_eq!(focusable(&rt, "presence-approve"), Some(true));
    assert_eq!(focusable(&rt, "presence-decline"), Some(true));
}

/// The Basal install card as Test VM lists it, needing the person there,
/// under `id`.
fn presence_card(id: &str) -> alfonso_core::wire::consent::Card {
    let list: Value = serde_json::from_str(include_str!(
        "../../../fixtures/basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ))
    .unwrap();
    let mut record = list["result"]["records"][0].clone();
    record["elicitationId"] = json!(id);
    record["requirePresence"] = json!(true);
    alfonso_core::wire::consent::card(&record).unwrap()
}

/// Lists `cards` as Test VM's, with the model's clock inside their time.
/// Test VM counts as reachable through the stand-in link pictures use,
/// which answers nothing, so the cards' choices can be pressed; no call
/// leaves the test.
fn list_on_vm(rt: &mut Runtime<App>, cards: Vec<alfonso_core::wire::consent::Card>) {
    rt.update(|s, _| {
        s.data.scene_paired(VM);
        if let Some(at) = cards.iter().filter_map(|card| card.expires_at).min() {
            s.model.now = at - 9 * 60_000;
        }
        s.data
            .approvals
            .apply_there(VM, alfonso_core::wire::consent::Update::All(cards));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    rt.frame(0.);
}

/// Opens card `id` in the window, in place of whatever is open there.
fn open_card(rt: &mut Runtime<App>, id: &str) {
    let id = id.to_owned();
    rt.update(move |s, _| {
        let which = s.windows.first_id();
        s.close_dialog(which);
        assert!(crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(which),
            &id
        ));
    });
    rt.frame(0.);
    rt.frame(0.);
    // The window's gate takes presses once the card has been in sight a
    // moment.
    rt.frame(1.);
    rt.frame(0.);
}

/// Two cards from Test VM: the press on the first opens its check, and
/// only that card waits for it; the other still offers Approve, live.
#[test]
fn only_the_pressed_card_waits_for_its_check() {
    let (mut rt, watch) = window(true);
    list_on_vm(&mut rt, vec![presence_card("vm-a"), presence_card("vm-b")]);
    rt.update(|s, _| {
        let operation = Operation {
            kind: "ask.answer",
            target: "vm-a".into(),
            choice: "Approve".into(),
        };
        let which = s.windows.first_id();
        assert_eq!(
            presence_ui::allows_expecting(s, which, "card", &operation, Press::Direct, VM, "vm-a"),
            Some(true)
        );
    });
    ask(&mut rt, &watch, "r1");
    assert_eq!(phase(&rt, "r1"), Some(Phase::Checking { direct: true }));
    let waiting = words::WAITING.to_owned();
    let guidance = "Verify it\u{2019}s you to approve this on";
    open_card(&mut rt, "vm-a");
    assert_eq!(option_label(&rt, 0).as_deref(), Some(waiting.as_str()));
    assert_eq!(focusable(&rt, "option-1"), Some(false));
    assert!(drawn(&rt, guidance));
    open_card(&mut rt, "vm-b");
    crate::screen_tests::read_card(&mut rt);
    assert_eq!(option_label(&rt, 0).as_deref(), Some(words::APPROVE));
    assert_eq!(
        focusable(&rt, "option-1"),
        Some(true),
        "the other card's Approve"
    );
    assert!(!drawn(&rt, &waiting));
    assert!(!drawn(&rt, guidance));
}

/// What a card says about the person's last press stays: the line saying
/// this computer isn't set up gives way to it, and shows without one.
#[test]
fn a_last_press_failure_is_not_covered_by_set_up_advice() {
    let (mut rt, _) = window(false);
    list_on_vm(&mut rt, vec![presence_card("vm-a"), presence_card("vm-b")]);
    let advice = format!(
        "This computer isn\u{2019}t set up to approve on {}.",
        other(&rt)
    );
    open_card(&mut rt, "vm-b");
    assert!(drawn(&rt, &advice), "the advice, with nothing else to say");
    assert_eq!(
        option_label(&rt, 0).as_deref(),
        Some(words::SET_UP_APPROVALS)
    );
    open_card(&mut rt, "vm-a");
    rt.update(|s, _| {
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
            opened.test_failed(words::UNSENT);
        }
    });
    rt.frame(0.);
    rt.frame(0.);
    assert!(drawn(&rt, words::UNSENT));
    assert!(
        !drawn(&rt, &advice),
        "the advice covered the last press's words"
    );
}

#[test]
fn holding_setup_on_a_vault_card_never_starts_an_approval() {
    let (mut rt, _) = window(false);
    let card = alfonso_core::wire::consent::card(
        &crate::panes::ask_dialog::vault_access_scenes::record("grant"),
    )
    .unwrap();
    let id = card.id.clone();
    set_now(&mut rt, card.expires_at.unwrap() - 9 * 60_000);
    list_on_vm(&mut rt, vec![card]);
    open_card(&mut rt, &id);
    assert_eq!(
        option_label(&rt, 0).as_deref(),
        Some(words::SET_UP_APPROVALS)
    );
    let [x, y, w, h] = crate::screen_tests::rect_of(&rt, "option-1").unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    // Setup from the Computers row completes before this press ends.
    set_up(&mut rt);
    let fingerprint = hex_fingerprint(&rt);
    confirmed(
        &mut rt,
        Ok(ConfirmReply::Registered(RegisteredFacts {
            pairing: facts(),
            approval_key_fingerprint: fingerprint,
        })),
    );
    rt.update(|s, _| s.data.approval_keys.test_vault_stored());
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(
        option_label(&rt, 0).as_deref(),
        Some(alfonso_core::vault_access_view::APPROVE)
    );
    assert_eq!(focusable(&rt, "option-1"), Some(true));
    let [left, top, width, height] = crate::screen_tests::rect_of(&rt, "option-1").unwrap();
    assert!((left..left + width).contains(&x) && (top..top + height).contains(&y));
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(
        rt.state.data.approval_keys.test_planned().is_empty(),
        "the setup click was spent on Allow"
    );
    rt.frame(1.);
    press_option(&mut rt);
    assert_eq!(rt.state.data.approval_keys.test_planned(), ["vault sign"]);
}

/// Allow on Test VM's vault access card, once set up there, goes once: it
/// reads Approving… while signed and sent, and once the vault has answered
/// the round is spent, so Allow stays drawn but off, the vault's answer
/// shows, and another press sends nothing.
#[test]
fn a_paired_vault_cards_spent_round_takes_no_second_allow() {
    let (mut rt, _) = window(false);
    set_up(&mut rt);
    let fingerprint = hex_fingerprint(&rt);
    confirmed(
        &mut rt,
        Ok(ConfirmReply::Registered(RegisteredFacts {
            pairing: facts(),
            approval_key_fingerprint: fingerprint,
        })),
    );
    rt.update(|s, _| s.data.approval_keys.test_vault_stored());
    let card = alfonso_core::wire::consent::card(
        &crate::panes::ask_dialog::vault_access_scenes::record("grant"),
    )
    .unwrap();
    let id = card.id.clone();
    let at = card.expires_at.unwrap() - 9 * 60_000;
    set_now(&mut rt, at);
    list_on_vm(&mut rt, vec![card]);
    open_card(&mut rt, &id);
    assert_eq!(
        option_label(&rt, 0).as_deref(),
        Some(alfonso_core::vault_access_view::APPROVE)
    );
    assert_eq!(focusable(&rt, "option-1"), Some(true), "Allow, live");
    press_option(&mut rt);
    assert_eq!(rt.state.data.approval_keys.test_planned(), ["vault sign"]);
    assert_eq!(option_label(&rt, 0).as_deref(), Some(words::APPROVING));
    assert_eq!(focusable(&rt, "option-1"), Some(false));
    let at = now(&rt);
    rt.update(|s, _| s.data.test_vault_sign(at));
    assert_eq!(rt.state.data.approval_keys.test_planned(), ["vault send"]);
    rt.update(|s, _| {
        s.data
            .test_vault_reply(alfonso_core::vault_card_approval::VaultOutcome::Refused, at)
    });
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(
        option_label(&rt, 0).as_deref(),
        Some(alfonso_core::vault_access_view::APPROVE)
    );
    assert_eq!(
        focusable(&rt, "option-1"),
        Some(false),
        "a spent round's Allow"
    );
    assert!(drawn(&rt, words::VAULT_REFUSED));
    press_option(&mut rt);
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("1".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.);
    assert!(
        rt.state.data.approval_keys.test_planned().is_empty(),
        "a spent round sent again"
    );
}

/// The answer the person just gave ends the request, and the other computer
/// says so before it replies to the answer: the dialog closes at once, and
/// never says that someone else answered.
#[test]
fn an_answer_given_here_closes_its_dialog_without_a_word() {
    for (shared, approve) in [(false, true), (false, false), (true, true), (true, false)] {
        let (mut rt, watch) = window(true);
        let id = if shared {
            broadcast(&mut rt, &watch);
            "broadcast".to_owned()
        } else {
            ask(&mut rt, &watch, "own-answer");
            "own-answer".to_owned()
        };
        rt.frame(1.);
        if approve {
            approve_in_dialog(&mut rt, &id);
            sign(&mut rt, false);
        } else {
            press_control(&mut rt, "presence-decline");
        }
        assert_eq!(planned(&rt, "answer"), 1, "{shared} {approve}");
        let at = now(&rt);
        rt.update(|s, _| {
            s.data.approval_keys.test_notice(
                &watch,
                &json!({"request_id": id, "ended": "answered"}),
                at,
            )
        });
        rt.frame(0.);
        rt.frame(0.);
        assert_eq!(dialog_for(&rt), None, "{shared} {approve}: still open");
        assert_eq!(phase(&rt, &id), None);
        for wrong in [words::ALREADY_ANSWERED, words::SHARED_ENDED] {
            assert!(!drawn(&rt, wrong), "{shared} {approve}: {wrong}");
        }
        // The answer's own reply finds nothing left to do.
        reply(&mut rt, Ok(b"{}".to_vec()));
        assert_eq!(dialog_for(&rt), None);
        assert_eq!(phase(&rt, &id), None);
    }
}

/// Clicks the card's first choice, a second after the last press.
fn press_option(rt: &mut Runtime<App>) {
    rt.frame(1.);
    let rect = crate::screen_tests::rect_of(rt, "option-1").expect("the first choice drawn");
    crate::screen_tests::click(rt, rect);
    rt.frame(0.);
    rt.frame(0.);
}

/// What the details dialog's paired actions need of this computer's
/// approvals: Connected Devices read over the computer's current link, and
/// its presence watch open on that link. Anything else is unknown, and only
/// facts read over the current link say approvals are missing.
#[test]
fn paired_details_actions_are_ready_only_over_the_current_link_with_its_watch_open() {
    use alfonso_core::panes::details_dialog::remote_actions::Approval;
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        assert_eq!(keys.details_readiness(VM, Some(1)), Approval::Unknown);
        keys.test_bind(VM, &facts(), true);
        assert_eq!(keys.pairing_id(VM), Some(facts().pairing_id.as_str()));
        // Set up, read over link 1, with no watch open yet.
        assert_eq!(keys.details_readiness(VM, Some(1)), Approval::Unknown);
        let watch = keys.test_open_watch(VM);
        keys.test_watch_over(VM, watch, 1);
        assert_eq!(keys.details_readiness(VM, Some(1)), Approval::Ready);
        // A new link: what was read and watched belongs to the old one.
        assert_eq!(keys.details_readiness(VM, Some(2)), Approval::Unknown);
        assert_eq!(keys.details_readiness(VM, None), Approval::Unknown);
    });

    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        keys.test_bind(VM, &facts(), false);
        assert_eq!(keys.details_readiness(VM, Some(1)), Approval::Missing);
        assert_eq!(keys.details_readiness(VM, Some(2)), Approval::Unknown);
    });
}

/// The approvals rows as the rules draw them in a Computers pane: a Ready
/// row through a background read, and typed confirmations whose summaries
/// can or can't be shown whole.
mod rows {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Instant;

    use alfonso_core::approval_registration::{
        Failure, LocalAction, LocalNote, LocalState, LocalTarget, Ticket,
    };
    use alfonso_core::gate::Gate;
    use alfonso_core::panes::approval_key::{self as words, System};
    use alfonso_core::panes::computers::LOCAL_ROW;
    use alfonso_core::wire::paired_approval::ReplyError;
    use alfonso_core::wire::paired_approval::local::LocalStatus;
    use alfonso_core::wire::paired_approval::registration::{
        ConfirmRefusal, Eligibility, RegisteredFacts, StatusObservation, StatusReply,
        decode_confirm,
    };
    use rune::Runtime;
    use serde_json::{Value, json};

    use super::super::Planned;
    use super::facts;
    use crate::panes::computers::{Storyboard, storyboard};
    use crate::screen_tests::{click, rect_of, settle, window_of};
    use crate::state::App;
    use crate::views::Component;

    /// Test VM, as the Computers scene lists it.
    const VM: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
    /// This computer, as the scene's inventory names it.
    const HERE: &str = "a94e3b17c0d258f671ab9e04d3c5620f";
    /// A summary over two lines, as a typed confirmation may give one.
    const TWO_LINES: &str = "Let Alfonso Desktop on this computer approve permission requests?\nIt asks for Touch ID each time you approve.";

    /// A window of `size` on Computers set up with `story`, this desktop's keys in
    /// memory, paired with its Test VM and not set up there, and presses let through.
    fn computers(size: (f32, f32), story: Storyboard) -> Runtime<App> {
        let mut rt = window_of(size);
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.test_clock = Some(Rc::new(Cell::new(1_800_000_000_000)));
            storyboard(s, story);
            let keys = &mut s.data.approval_keys;
            keys.test_bind(VM, &facts(), false);
            keys.system = System::Mac;
        });
        settle(&mut rt, 3);
        rt
    }

    fn pane(rt: &Runtime<App>) -> u64 {
        rt.state
            .shown_panes(rt.state.windows.first_id())
            .into_iter()
            .find(|(_, component)| *component == Component::Computers)
            .expect("a Computers pane")
            .0
    }

    fn button(rt: &Runtime<App>, row: &str) -> String {
        format!("computers-{}-approvals-{row}", pane(rt))
    }

    /// The control keyed `key`: its spoken label and whether it takes the
    /// keyboard.
    fn control(rt: &Runtime<App>, key: &str) -> Option<(String, bool)> {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .map(|e| (e.label.unwrap_or_default(), e.focusable))
    }

    /// Whether `words` are drawn whole somewhere in the window.
    fn drawn_whole(rt: &Runtime<App>, words: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words) && !e.text_cut)
    }

    fn drawn_anywhere(rt: &Runtime<App>, words: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
    }

    fn planned(rt: &Runtime<App>) -> Vec<&'static str> {
        rt.state.data.approval_keys.test_planned()
    }

    /// Clicks the control keyed `key`, a second after the last press.
    fn press(rt: &mut Runtime<App>, key: &str) {
        rt.frame(1.);
        let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
        click(rt, rect);
        settle(rt, 2);
    }

    /// The centre of the control keyed `key`.
    fn centre(rt: &Runtime<App>, key: &str) -> (f32, f32) {
        let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
        (x + w / 2., y + h / 2.)
    }

    /// Test VM holds this desktop's key for this device and pairing, and
    /// counts it for permission approvals.
    fn eligible(keys: &super::super::ApprovalKeys) -> StatusObservation {
        StatusObservation {
            reply: StatusReply::Registered(RegisteredFacts {
                pairing: facts(),
                approval_key_fingerprint: keys.test_fingerprint(),
            }),
            eligibility: Eligibility::Eligible {
                since_ms: 1_700_000_000_000,
            },
        }
    }

    #[test]
    fn a_known_local_computer_shows_its_approval_row_before_the_first_status() {
        let rt = computers((980., 640.), Storyboard::ThisComputer);
        let setup = button(&rt, LOCAL_ROW);
        assert!(
            drawn_whole(&rt, words::HERE_ROW_LABEL),
            "the row is missing"
        );
        assert!(drawn_whole(&rt, words::READING));
        assert!(control(&rt, &setup).is_none());
        assert!(planned(&rt).is_empty());
    }

    #[test]
    fn dropping_the_local_connection_during_setup_keeps_the_row_but_not_its_press() {
        let mut rt = computers((1280., 800.), Storyboard::ThisComputer);
        connect_here(&mut rt);
        let setup = button(&rt, LOCAL_ROW);
        let (x, y) = centre(&rt, &setup);
        rt.pointer_down(x, y);
        rt.update(|s, _| s.data.approval_keys.connection_changed());
        settle(&mut rt, 3);
        rt.pointer_up(x, y);
        settle(&mut rt, 2);
        assert!(planned(&rt).is_empty());
        assert!(control(&rt, &setup).is_none());
        assert!(
            drawn_whole(&rt, words::HERE_ROW_LABEL),
            "the row disappeared"
        );
        assert!(drawn_whole(&rt, words::READING));
        connect_here(&mut rt);
        assert_eq!(
            control(&rt, &setup),
            Some(("Set up: Approve permission requests".to_owned(), true))
        );
        assert!(planned(&rt).is_empty());
    }

    /// A read in the background leaves a Ready row's Turn off live: while
    /// it is out the row reads as it did, and a Turn off held down across
    /// its unchanged answer still removes, once.
    #[test]
    fn a_background_read_keeps_a_ready_rows_turn_off_live() {
        let mut rt = computers((1280., 800.), Storyboard::Opened);
        rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            let writes = keys.test_writes(VM);
            let ready = eligible(keys);
            keys.test_read(VM, 1, writes, Ok(ready), 0);
        });
        settle(&mut rt, 3);
        let turn_off = button(&rt, VM);
        assert_eq!(
            control(&rt, &turn_off),
            Some(("Turn off: Answer approvals that need you".to_owned(), true)),
            "a Ready row's Turn off"
        );
        assert!(drawn_whole(&rt, words::READY));
        let mut read = 0;
        rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            let writes = keys.test_writes(VM);
            read = keys.test_read_out(VM, 1, writes);
        });
        settle(&mut rt, 3);
        assert!(drawn_whole(&rt, words::READY), "the row read as checking");
        assert_eq!(
            control(&rt, &turn_off),
            Some(("Turn off: Answer approvals that need you".to_owned(), true)),
            "Turn off went while the read was out"
        );
        let at = centre(&rt, &turn_off);
        rt.frame(1.);
        rt.pointer_move(at.0, at.1);
        rt.pointer_down(at.0, at.1);
        rt.update(move |s, _| {
            let keys = &mut s.data.approval_keys;
            let same = eligible(keys);
            keys.status_read(VM, read, Ok(same), 0);
        });
        settle(&mut rt, 3);
        assert!(planned(&rt).is_empty(), "a press went down only");
        rt.pointer_up(at.0, at.1);
        settle(&mut rt, 2);
        assert_eq!(planned(&rt), ["remove"], "Turn off removes once");
    }

    /// Connected Devices' sample typed confirmation (`desktop-approver-v2.6`,
    /// `approval_key_confirm.typed.initial`) with its summary replaced by
    /// `summary`: constructed, as no recorded reply carries these summaries.
    fn typed_saying(summary: &str) -> ConfirmRefusal {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../fixtures/callosum-desktop-approver-v2.6/cases.json"
        ))
        .unwrap();
        let body = sample
            .pointer("/approval_key_confirm/typed/initial/reply")
            .and_then(Value::as_str)
            .unwrap();
        let mut error: Value = serde_json::from_str(body).unwrap();
        error["detail"]["summary"] = Value::String(summary.into());
        let reply = json!({ "error": error }).to_string();
        let Err(ReplyError::Refused(refusal)) = decode_confirm(reply.as_bytes()) else {
            panic!("a typed confirmation saying {summary:?}");
        };
        refusal
    }

    /// This computer's own Connected Devices answers over connection 1 that
    /// nothing is registered, and this computer can confirm it is the
    /// person over that connection.
    fn connect_here(rt: &mut Runtime<App>) {
        rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            keys.observe_here(
                Some(LocalTarget {
                    computer: HERE.into(),
                    epoch: 1,
                }),
                true,
            );
            let at = keys
                .planned
                .iter()
                .position(|work| matches!(work, Planned::Local(LocalAction::Status(..))))
                .expect("a new connection reads this computer once");
            let Planned::Local(LocalAction::Status(ticket, _)) = keys.planned.remove(at) else {
                unreachable!()
            };
            keys.registration
                .local_status_finished(&ticket, Ok(LocalStatus::Absent { computer: None }));
            keys.changed();
        });
        settle(rt, 2);
    }

    /// Takes the registration this computer's Set up queued, as the poll
    /// would send it.
    fn take_register(rt: &mut Runtime<App>) -> Ticket {
        let mut taken = None;
        rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            let at = keys
                .planned
                .iter()
                .position(|work| matches!(work, Planned::Local(LocalAction::Register(..))))
                .unwrap_or_else(|| panic!("Set up registers: {:?}", keys.test_planned()));
            if let Planned::Local(LocalAction::Register(ticket, _)) = keys.planned.remove(at) {
                taken = Some(ticket);
            }
        });
        taken.expect("the queued registration")
    }

    /// Presses this computer's Set up and answers its registration with a
    /// typed confirmation saying `summary`.
    fn set_up_saying(rt: &mut Runtime<App>, summary: &str) {
        let set_up = button(rt, LOCAL_ROW);
        assert_eq!(
            control(rt, &set_up),
            Some(("Set up: Approve permission requests".to_owned(), true)),
            "this computer's Set up"
        );
        press(rt, &set_up);
        let register = take_register(rt);
        let refusal = typed_saying(summary);
        rt.update(move |s, _| {
            let keys = &mut s.data.approval_keys;
            let next = keys.registration.local_register_finished(
                &register,
                Err(Failure::Refused(refusal)),
                Instant::now(),
            );
            keys.plan_local(next);
        });
        settle(rt, 3);
    }

    /// The set-up ended as refused: nothing waits for Confirm, nothing more
    /// is sent, the row says so under Set up, and a read can go next.
    fn assert_refused(rt: &mut Runtime<App>, case: &str) {
        let keys = &rt.state.data.approval_keys;
        assert!(
            keys.registration.local_confirmation().is_none(),
            "{case}: a confirmation waits"
        );
        assert_eq!(
            keys.registration.local_note(),
            Some(LocalNote::NotConfirmed),
            "{case}: not settled as refused"
        );
        assert_eq!(
            keys.registration.local_state(),
            Some(LocalState::Off),
            "{case}"
        );
        assert!(planned(rt).is_empty(), "{case}: sent {:?}", planned(rt));
        let main = button(rt, LOCAL_ROW);
        assert_eq!(
            control(rt, &main),
            Some(("Set up: Approve permission requests".to_owned(), true)),
            "{case}: the row's control"
        );
        assert!(drawn_whole(rt, words::NOT_CONFIRMED), "{case}: no note");
        let mut reads = false;
        rt.update(|s, _| {
            reads = s
                .data
                .approval_keys
                .registration
                .read_local_status()
                .is_some();
        });
        assert!(reads, "{case}: no read can follow");
    }

    /// A summary that says nothing, could hide what it shows or reads as a
    /// code or a key is never shown beside a Confirm: the set-up counts as
    /// refused and nothing is sent.
    #[test]
    fn a_summary_that_cannot_be_shown_is_a_refused_setup() {
        for (case, summary) in [
            ("empty", String::new()),
            ("whitespace", "   \n  ".to_owned()),
            (
                "code",
                "fed_operator_typed_confirmation_required".to_owned(),
            ),
            (
                "diagnostic",
                "keychain error -25300\u{1b}[31m at store.rs:42\u{1b}[0m".to_owned(),
            ),
            (
                "direction override",
                "Allow \u{202e}elbatsurt\u{202c} to approve here?".to_owned(),
            ),
            (
                "fingerprint",
                "Register key 3b9a8f2c4d1e0a7b6c5d4e3f2a1b0c9d8e7f6a5b".to_owned(),
            ),
        ] {
            let mut rt = computers((1280., 800.), Storyboard::ThisComputer);
            connect_here(&mut rt);
            set_up_saying(&mut rt, &summary);
            if !summary.trim().is_empty() {
                assert!(!drawn_anywhere(&rt, &summary), "{case}: the summary shows");
            }
            assert_refused(&mut rt, case);
        }
    }

    /// A summary over two lines shows whole, even in the narrowest window,
    /// beside a Confirm that sends once.
    #[test]
    fn a_two_line_summary_shows_whole_and_confirms_once() {
        let mut rt = computers((980., 640.), Storyboard::ThisComputer);
        connect_here(&mut rt);
        set_up_saying(&mut rt, TWO_LINES);
        assert!(drawn_whole(&rt, TWO_LINES), "the summary isn't whole");
        let confirm = button(&rt, LOCAL_ROW);
        assert_eq!(
            control(&rt, &confirm),
            Some((words::CONFIRM.to_owned(), true))
        );
        assert!(planned(&rt).is_empty());
        press(&mut rt, &confirm);
        assert_eq!(planned(&rt), ["local register"], "Confirm sends once");
    }

    /// A summary whose word fits a wide window but not a narrow one: Confirm
    /// acts while it fits. Narrowed with Confirm held down, the Confirm
    /// stops acting, the release sends nothing, and the confirmation is
    /// settled as refused. Set up again in the wide window goes as usual.
    #[test]
    fn a_summary_that_no_longer_fits_after_a_resize_is_refused() {
        const WIDE: (f32, f32) = (1280., 800.);
        const NARROW: (f32, f32) = (680., 640.);
        let mut rt = computers(WIDE, Storyboard::ThisComputer);
        connect_here(&mut rt);
        // The room a typed confirmation's words have at each size, from one
        // that fits both; its Cancel sends nothing.
        set_up_saying(&mut rt, TWO_LINES);
        let words = format!("computers-{}-approval-words-{LOCAL_ROW}", pane(&rt));
        let room = |rt: &Runtime<App>| rect_of(rt, &words).expect("the row's words")[2];
        let wide = room(&rt);
        rt.set_viewport(NARROW, 1.);
        settle(&mut rt, 3);
        let narrow = room(&rt);
        let confirm = button(&rt, LOCAL_ROW);
        assert_eq!(
            control(&rt, &confirm),
            Some((words::CONFIRM.to_owned(), true)),
            "two lines fit the narrow row"
        );
        let cancel = format!("computers-{}-approvals-cancel-{LOCAL_ROW}", pane(&rt));
        press(&mut rt, &cancel);
        assert!(planned(&rt).is_empty(), "Cancel sent something");
        rt.set_viewport(WIDE, 1.);
        settle(&mut rt, 3);
        // One word too wide for the narrow row and narrow enough for the
        // wide one.
        let mut word = String::from("Approve");
        let mut letters = "Interoperability".chars().cycle();
        while rune::text::measure(&word, &[], crate::ui::scale::TEXT, None).0 < narrow + 20. {
            word.extend(letters.next());
        }
        let width = rune::text::measure(&word, &[], crate::ui::scale::TEXT, None).0;
        assert!(
            width < wide - 20.,
            "no word fits only the wide row: {width} of {narrow}..{wide}"
        );
        let summary = format!("Let {word} approve permission requests here?");
        set_up_saying(&mut rt, &summary);
        assert_eq!(
            control(&rt, &confirm),
            Some((words::CONFIRM.to_owned(), true)),
            "the summary fits the wide window"
        );
        assert!(drawn_whole(&rt, &summary));
        let at = centre(&rt, &confirm);
        rt.frame(1.);
        rt.pointer_move(at.0, at.1);
        rt.pointer_down(at.0, at.1);
        rt.set_viewport(NARROW, 1.);
        rt.frame(0.);
        rt.pointer_up(at.0, at.1);
        settle(&mut rt, 3);
        assert_refused(&mut rt, "narrowed");
        // Set up again, wide, with a summary that fits: the earlier misfit
        // settles nothing of it.
        rt.set_viewport(WIDE, 1.);
        settle(&mut rt, 3);
        set_up_saying(&mut rt, TWO_LINES);
        assert!(
            rt.state
                .data
                .approval_keys
                .registration
                .local_confirmation()
                .is_some(),
            "the new confirmation was settled"
        );
        let confirm = button(&rt, LOCAL_ROW);
        press(&mut rt, &confirm);
        assert_eq!(planned(&rt), ["local register"], "Confirm sends once");
    }
}

/// Asking this computer's Connected Devices to add its key elsewhere goes
/// over a client that can send it again. Without proof that nothing left,
/// Connected Devices is read before the key is asked for again.
#[test]
fn a_key_confirmation_is_unsent_only_with_proof_that_no_attempt_left() {
    use subc_client_rs::CallError;
    assert!(matches!(
        super::confirm_result(Err(CallError::NotSent(
            "the last attempt never left".into()
        ))),
        Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown))
    ));
    assert!(matches!(
        super::confirm_result(Err(alfonso_core::wire::no_link())),
        Err(Failure::Unreachable)
    ));
}

/// The live transport refusal readers (`vault_result` and `status_result`)
/// read `detail.reason` beside `code` on `CallError::Module`, from both
/// recorded held refusals, and keep plain `fed_not_exposed` as `NotExposed`.
#[test]
fn transport_refusals_with_and_without_the_hold_reason_read_as_their_cases() {
    use super::{status_result, vault_result};
    use alfonso_core::approval_registration::Failure;
    use alfonso_core::wire::paired_approval::registration::{PhoneKeysRefusal, StatusRefusal};

    let v26: Value = serde_json::from_str(include_str!(
        "../../../fixtures/callosum-desktop-approver-v2.6/cases.json"
    ))
    .unwrap();
    let v21: Value = serde_json::from_str(include_str!(
        "../../../fixtures/callosum-desktop-approver-v2.1/cases.json"
    ))
    .unwrap();
    let ops_v2: Value = serde_json::from_str(include_str!(
        "../../../fixtures/remote-pairing-ops-v2/ops.json"
    ))
    .unwrap();
    let ops_v1: Value = serde_json::from_str(include_str!(
        "../../../fixtures/remote-pairing-ops-v1/ops.json"
    ))
    .unwrap();
    let ops_error = |vectors: &Value| {
        vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "vault-hold-dispatch-refused")
            .unwrap()["outcome"]["error"]
            .clone()
    };
    let inner = |sample: &Value| {
        serde_json::from_str::<Value>(sample["vault_hold"]["held"]["reply"].as_str().unwrap())
            .unwrap()
    };

    let held = [inner(&v26), ops_error(&ops_v2)];
    for value in held {
        let vault = vault_result(Err(subc_client_rs::CallError::Module(
            serde_json::from_value(value.clone()).unwrap(),
        )));
        assert_eq!(vault, Err(Failure::Refused(PhoneKeysRefusal::VaultHeld)));
        let status = status_result(Err(subc_client_rs::CallError::Module(
            serde_json::from_value(value).unwrap(),
        )));
        assert_eq!(status, Err(Failure::Refused(StatusRefusal::VaultHeld)));
    }

    let plain = [
        inner(&v21),
        ops_error(&ops_v1),
        json!({"code": "fed_not_exposed", "message": "not exposed"}),
    ];
    for value in plain {
        let vault = vault_result(Err(subc_client_rs::CallError::Module(
            serde_json::from_value(value.clone()).unwrap(),
        )));
        assert_eq!(vault, Err(Failure::Refused(PhoneKeysRefusal::NotExposed)));
        let status = status_result(Err(subc_client_rs::CallError::Module(
            serde_json::from_value(value).unwrap(),
        )));
        assert_eq!(status, Err(Failure::Refused(StatusRefusal::NotExposed)));
    }
}
