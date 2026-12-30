use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::key_import::{Step, transfer as words};
use rune::accesskit::Role;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::driver::{Answer, receive};
use super::import_scenes::transfer_recording;
use super::*;
use crate::dialog::recovery_import::{CONTINUE, opened_in};
use crate::screen_tests::{click, rect_of, window_of};

const ASK: &str = "import-ask-computer";
const MENU: &str = "import-giving-computer";
const CANCEL: &str = "import-cancel-request";
const CLOSE: &str = "import-close-request";
const STATUS: &str = "recovery.transfer_status";
const START: &str = "recovery.transfer_start";
const STOP: &str = "recovery.transfer_cancel";
const LOCAL: &str = "recovery.status";
const WANTED: &str = "722e18889b236d69f708473b0d224a18";
const STUDIO: &str = "fed-computer:222222222222222222222222f1130b7d";
const LOFT: &str = "fed-computer:33333333333333333333333333333333";
const CLOCK: i64 = 1_800_003_000_000;

thread_local! {
    static CALLS: RefCell<Vec<(Value, Purpose)>> = const { RefCell::new(Vec::new()) };
}

fn record(_: &mut App, call: Call, purpose: Purpose, _: &mut Tx) {
    let Call::Vault((_, _, body)) = call else {
        panic!("the transfer handles no key material")
    };
    CALLS.with_borrow_mut(|calls| calls.push((serde_json::from_slice(&body).unwrap(), purpose)));
}

fn key_status(kept: bool) -> Vec<u8> {
    let mut body: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/recovery-status-desktop-v1/status.this-computer-differs.json"
    ))
    .unwrap();
    body["result"]["fleet_recovery_key_id"] = WANTED.into();
    if kept {
        body["result"]["recovery_key_id"] = WANTED.into();
    }
    serde_json::to_vec(&body).unwrap()
}

fn wait(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "waiting for {reason}");
}

fn shows(rt: &Runtime<App>, line: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(line))
}

fn wait_line(rt: &mut Runtime<App>, line: &str) {
    wait(rt, line, |rt| shows(rt, line));
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    click(rt, rect_of(rt, control).unwrap());
}

fn call(rt: &mut Runtime<App>, method: &str) -> (Value, Purpose) {
    wait(rt, method, |_| {
        CALLS.with_borrow(|calls| calls.iter().any(|(body, _)| body["method"] == method))
    });
    CALLS.with_borrow_mut(|calls| {
        let at = calls
            .iter()
            .position(|(body, _)| body["method"] == method)
            .unwrap();
        calls.remove(at)
    })
}

fn land(rt: &mut Runtime<App>, purpose: Purpose, answer: Result<Vec<u8>, CallError>) {
    rt.update(move |s, tx| receive(s, purpose, Answer::Vault(answer), tx));
    rt.frame(0.);
}

fn answer(rt: &mut Runtime<App>, method: &str, reply: Vec<u8>) -> Value {
    let (body, purpose) = call(rt, method);
    land(rt, purpose, Ok(reply));
    body["params"].clone()
}

fn latest(rt: &mut Runtime<App>, case: &str) {
    assert_eq!(answer(rt, STATUS, transfer_recording(case)), json!({}));
}

fn install(s: &mut App, override_: Option<bool>) {
    s.show_view_keyed(super::super::TITLE);
    *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    let page = &mut s.panes.sign_ins.recovery;
    page.driver.run = Some(record);
    page.driver.test_now = Some(CLOCK);
    page.transfer.preview = override_;
}

fn page(override_: Option<bool>) -> Runtime<App> {
    CALLS.with_borrow_mut(Vec::clear);
    let mut rt = window_of((1280., 860.));
    rt.update(move |s, _| install(s, override_));
    answer(&mut rt, LOCAL, key_status(false));
    crate::gate::take_authorized();
    rt
}

fn open(rt: &mut Runtime<App>, case: &str) {
    latest(rt, case);
    press(rt, STRIP_ACTION);
    latest(rt, case);
    wait(rt, "the first choice is drawn", |rt| {
        rect_of(rt, ASK).is_some()
    });
}

fn assert_no_write() {
    assert!(CALLS.with_borrow(|calls| {
        calls
            .iter()
            .all(|(body, _)| body["method"] != START && body["method"] != STOP)
    }));
}

fn start(rt: &mut Runtime<App>) -> (Value, Purpose) {
    press(rt, CONTINUE);
    let (body, purpose) = call(rt, START);
    assert_eq!(body["params"]["from"], STUDIO);
    assert_eq!(body["params"]["expect_id"], WANTED);
    assert_eq!(body["params"]["replace"], true);
    let id = body["params"]["start_id"].as_str().unwrap();
    assert_eq!(id.len(), 32);
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    let ops = crate::gate::take_authorized();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].kind, START);
    assert_eq!(ops[0].target, STUDIO);
    assert!(ops[0].choice.contains(id));
    wait_line(rt, words::CHECKING);
    (body["params"].clone(), purpose)
}

fn waiting(rt: &mut Runtime<App>) {
    wait_line(rt, "Answer on Studio or on your phone.");
    assert!(rect_of(rt, CANCEL).is_some());
}

#[test]
fn recovery_transfer_stays_off_or_has_no_choice_without_an_offer() {
    for override_ in [None, Some(false), Some(true)] {
        let mut rt = page(override_);
        if override_ == Some(true) {
            latest(&mut rt, "status-no-computer");
        }
        press(&mut rt, STRIP_ACTION);
        if override_ == Some(true) {
            latest(&mut rt, "status-no-computer");
        }
        wait(&mut rt, "manual import is available", |rt| {
            rect_of(rt, CONTINUE).is_some()
        });
        assert!(rect_of(&rt, ASK).is_none());
        assert!(CALLS.with_borrow(|calls| calls.is_empty()));
    }
}

#[test]
fn recovery_transfer_offer_changed_since_drawing_sends_nothing() {
    let mut rt = page(Some(true));
    open(&mut rt, "status-one-offer");
    wait_line(&mut rt, "Ask Studio");
    let target = &opened_in(&rt.state, rt.state.windows.first_id())
        .unwrap()
        .target;
    let drawn = transfer::intent(&rt.state, target, STUDIO).unwrap();
    crate::gate::take_attempted();
    // Continue captures the offer when it is drawn. Deliver that press in
    // the same turn as a newer offer, before Rune can replace its handler.
    rt.update(move |s, tx| {
        let held = &mut s.panes.sign_ins.recovery.transfer;
        let offer = &mut held.status.as_mut().unwrap().offers[0];
        offer.sender.computer = LOFT.into();
        offer.sender.name = "Loft".into();
        crate::dialog::recovery_import::press_drawn(s, &drawn, tx);
    });
    wait_line(&mut rt, "Ask Loft");
    assert_no_write();
    assert!(
        crate::gate::take_attempted().is_empty(),
        "the stale press never reaches the gate"
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert!(
        opened_in(&rt.state, rt.state.windows.first_id())
            .is_some_and(|dialog| matches!(dialog.step, Step::Choose { .. }))
    );
}

#[test]
fn recovery_transfer_close_reopen_and_app_restart_show_the_vaults_attempt() {
    let mut rt = page(Some(true));
    open(&mut rt, "status-one-offer");
    let (_, purpose) = start(&mut rt);
    land(&mut rt, purpose, Ok(transfer_recording("start-started")));
    latest(&mut rt, "status-attempt-waiting");
    waiting(&mut rt);
    press(&mut rt, CLOSE);
    wait_line(&mut rt, words::SHOW);
    assert!(opened_in(&rt.state, rt.state.windows.first_id()).is_none());
    press(&mut rt, STRIP_ACTION);
    latest(&mut rt, "status-attempt-waiting");
    waiting(&mut rt);
    assert_no_write();

    drop(rt);
    let mut restarted = page(Some(true));
    latest(&mut restarted, "status-attempt-waiting");
    wait_line(&mut restarted, words::SHOW);
    press(&mut restarted, STRIP_ACTION);
    latest(&mut restarted, "status-attempt-waiting");
    waiting(&mut restarted);
    assert_no_write();
}

fn lose_start(rt: &mut Runtime<App>) -> String {
    let (params, purpose) = start(rt);
    land(
        rt,
        purpose,
        Err(CallError::OutcomeUnknown("start reply was lost".into())),
    );
    params["start_id"].as_str().unwrap().into()
}

#[test]
fn recovery_transfer_lost_start_keeps_the_local_question_and_recovers_a_handoff() {
    let mut rt = page(Some(true));
    open(&mut rt, "status-one-offer");
    let id = lose_start(&mut rt);
    assert_eq!(
        answer(
            &mut rt,
            STATUS,
            transfer_recording("status-by-start-id-question")
        ),
        json!({"start_id": id})
    );
    latest(&mut rt, "status-one-offer");
    wait_line(&mut rt, words::CHECKING);
    assert_no_write();
    rt.update(|s, _| s.panes.sign_ins.recovery.driver.test_now = Some(CLOCK + 10_000));
    assert_eq!(
        answer(
            &mut rt,
            STATUS,
            transfer_recording("status-by-start-id-handed-off")
        ),
        json!({"start_id": id})
    );
    latest(&mut rt, "status-attempt-waiting");
    waiting(&mut rt);
    assert_no_write();
}

#[test]
fn recovery_transfer_lost_start_without_an_open_question_checks_for_already_kept() {
    for kept in [false, true] {
        let mut rt = page(Some(true));
        open(&mut rt, "status-one-offer");
        let id = lose_start(&mut rt);
        assert_eq!(
            answer(&mut rt, STATUS, transfer_recording("status-unknown-id")),
            json!({"start_id": id})
        );
        latest(&mut rt, "status-one-offer");
        answer(&mut rt, LOCAL, key_status(kept));
        wait_line(
            &mut rt,
            if kept {
                alfonso_core::sign_ins::key_import::words::DONE_TITLE
            } else {
                words::TEMPORARY
            },
        );
        assert_no_write();
    }
}

#[test]
fn recovery_transfer_lost_cancel_reads_the_status_and_never_resends() {
    let mut rt = page(Some(true));
    latest(&mut rt, "status-attempt-waiting");
    press(&mut rt, STRIP_ACTION);
    latest(&mut rt, "status-attempt-waiting");
    waiting(&mut rt);
    press(&mut rt, CANCEL);
    let (sent, purpose) = call(&mut rt, STOP);
    assert_eq!(
        sent["params"],
        json!({"request_id":"00000000000000000000000000000001"})
    );
    let gate = crate::gate::take_authorized();
    assert_eq!(gate.len(), 1);
    assert_eq!(gate[0].kind, STOP);
    assert_eq!(
        gate[0].target,
        sent["params"]["request_id"].as_str().unwrap()
    );
    land(
        &mut rt,
        purpose,
        Err(CallError::OutcomeUnknown("cancel reply was lost".into())),
    );
    latest(&mut rt, "status-attempt-cancel-unconfirmed");
    wait_line(
        &mut rt,
        "Cancelled. Studio may still ask, but a yes there does nothing any more.",
    );
    assert!(rect_of(&rt, CANCEL).is_none());
    assert_no_write();
}

#[test]
fn recovery_transfer_cancel_past_the_last_check_still_saves_the_key() {
    let mut rt = page(Some(true));
    latest(&mut rt, "status-attempt-waiting");
    press(&mut rt, STRIP_ACTION);
    latest(&mut rt, "status-attempt-waiting");
    waiting(&mut rt);
    press(&mut rt, CANCEL);
    answer(&mut rt, STOP, transfer_recording("cancel-committing"));
    wait_line(&mut rt, words::SAVING);
    assert!(rect_of(&rt, CANCEL).is_none());
    latest(&mut rt, "status-attempt-imported");
    wait_line(
        &mut rt,
        alfonso_core::sign_ins::key_import::words::DONE_TITLE,
    );
    assert_no_write();
}

#[test]
fn recovery_transfer_new_vault_boot_leaves_the_old_start_id_behind() {
    let mut rt = page(Some(true));
    open(&mut rt, "status-one-offer");
    let id = lose_start(&mut rt);
    assert_eq!(
        answer(
            &mut rt,
            STATUS,
            transfer_recording("status-by-start-id-question")
        ),
        json!({"start_id": id})
    );
    let mut restarted: Value =
        serde_json::from_slice(&transfer_recording("status-reopened-interrupted")).unwrap();
    restarted["result"]["boot_id"] = "21212121212121212121212121212121".into();
    assert_eq!(
        answer(&mut rt, STATUS, serde_json::to_vec(&restarted).unwrap()),
        json!({})
    );
    wait_line(&mut rt, words::INTERRUPTED);
    press(&mut rt, "import-ask-again");
    wait(&mut rt, "choose again", |rt| {
        rect_of(rt, CONTINUE).is_some()
    });
    assert_eq!(call(&mut rt, STATUS).0["params"], json!({}));
    assert_no_write();
}

#[test]
fn recovery_transfer_two_windows_share_the_receiving_attempt_but_not_its_dialog() {
    use crate::dialog::one_holder::{answer_raises, take_raised};
    use crate::screen_tests::window_draws::{in_window, two_windows};
    use alfonso_core::one_holder::Activation;

    let (mut rt, second) = two_windows();
    CALLS.with_borrow_mut(Vec::clear);
    rt.update(|s, tx| {
        install(s, Some(true));
        let status = alfonso_core::wire::recovery::transfer::decode_status(Ok(
            &transfer_recording("status-attempt-waiting"),
        ))
        .unwrap();
        s.panes.sign_ins.recovery.transfer.preview_status(status);
        show_transfer(s, tx);
    });
    wait(&mut rt, "the first window holds the import dialog", |rt| {
        opened_in(&rt.state, rt.state.windows.first_id()).is_some()
    });
    for activation in [Activation::Activated, Activation::Unsupported] {
        answer_raises(activation);
        take_raised();
        in_window(&mut rt, &second, show_transfer);
        assert_eq!(take_raised(), ["main"]);
        assert!(opened_in(&rt.state, Some(second.as_str())).is_none());
    }
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    in_window(&mut rt, &second, show_transfer);
    assert!(opened_in(&rt.state, Some(second.as_str())).is_some());
    assert_no_write();
}

fn physical(rt: &mut Runtime<App>, code: PhysicalKeyCode, key: Key) {
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: key.clone(),
                mods: Mods::default(),
            },
            None,
        );
        rt.frame(0.);
    }
}

fn tab_to(rt: &mut Runtime<App>, control: &str) {
    for _ in 0..40 {
        if rt
            .elements()
            .iter()
            .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(control))
        {
            return;
        }
        physical(rt, PhysicalKeyCode::Tab, Key::Tab);
    }
    panic!("the keyboard could not reach {control}");
}

#[test]
fn recovery_transfer_keyboard_and_spoken_names_distinguish_two_studios() {
    let mut rt = page(Some(true));
    let mut twins: Value =
        serde_json::from_slice(&transfer_recording("status-two-offers-same-key")).unwrap();
    twins["result"]["offers"][1]["sender"]["name"] = "Studio".into();
    let twins = serde_json::to_vec(&twins).unwrap();
    answer(&mut rt, STATUS, twins.clone());
    tab_to(&mut rt, STRIP_ACTION);
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    answer(&mut rt, STATUS, twins);
    wait(&mut rt, "the menu is shown", |rt| {
        rect_of(rt, MENU).is_some()
    });
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::RadioButton
            && node
                .label()
                .is_some_and(|label| label.starts_with(words::ASK_COMPUTER))
    }));
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Ask one of your computers: Studio (…f1130b7d)"))
    );
    tab_to(&mut rt, MENU);
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    wait(&mut rt, "both menu items", |rt| {
        rect_of(rt, "menu-item-1").is_some()
    });
    let tree = rt.accessibility_tree();
    for name in ["Studio (…f1130b7d)", "Studio (…33333333)"] {
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(name)),
            "missing spoken name {name}"
        );
    }
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(0.);
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    wait(&mut rt, "the second computer is selected", |rt| {
        rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Ask one of your computers: Studio (…33333333)"))
    });
    tab_to(&mut rt, CONTINUE);
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert_eq!(call(&mut rt, START).0["params"]["from"], LOFT);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_no_write();
}
