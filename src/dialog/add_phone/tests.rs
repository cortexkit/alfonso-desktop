//! Adding a phone in a window over a stand-in Connected Devices: each test
//! checks what the person sees and the exact calls that left.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::one_holder::Activation;
use alfonso_core::wire::Op;
use alfonso_core::wire::phone_code as wire;
use rune::{KeyEvent, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::dialog::one_holder;
use crate::screen_tests::{click, labelled, offered, rect_of, settle, top_of, window_of};
use crate::source::computer_actions::TestSubscription;
use crate::source::phone_code::Event;
use crate::views::Component;

mod no_account;

const WINDOW: u64 = 42;
const NOW: i64 = 1_792_500_000_000;
const PHONE: &str = "4bb06f8e4e3a7715d201d573d0aa4237";
/// The text the recorded reply has in the place of a real code.
const CODE: &str = "<exact QR text>";
const TYPED: &str = "  River apple\u{a0}cloud  LAMP ";
const WORDS: &str = "river apple cloud lamp";
/// The second window's key.
const B: &str = "b";

type Answer = Option<Result<Vec<u8>, CallError>>;
/// A request as it left, with how long it may take, where that is set.
type Sent = (Value, Option<Duration>);

fn ok(body: Value) -> Answer {
    Some(Ok(serde_json::to_vec(&body).unwrap()))
}

fn refused(code: &str, message: &str, detail: Option<Value>) -> Answer {
    let mut body = ErrorBody::new(code, message);
    body.detail = detail;
    Some(Err(CallError::Module(body)))
}

/// Callosum's recorded answers to opening and to ending a window.
fn recorded(id: &str) -> Answer {
    let set: Value =
        serde_json::from_str(include_str!("../../../fixtures/pairing-qr-ops-v2/ops.json")).unwrap();
    let case = set["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap()
        .clone();
    ok(case["outcome"]["response"].clone())
}

/// A phone's row in the device list.
fn row(more: Value) -> Value {
    let mut row = json!({
        "fingerprint": PHONE, "name": "Ada\u{2019}s phone", "device_class": "phone",
        "trust": "verified", "tunnel": "dialing", "shares": [],
    });
    for (key, value) in more.as_object().unwrap() {
        row[key] = value.clone();
    }
    row
}

/// What left, and what the service answers each time it is asked. An answer
/// of none is one that is still on its way.
#[derive(Clone, Default)]
struct Service {
    sent: Rc<RefCell<Vec<Sent>>>,
    /// Answers to the words, in order.
    words: Rc<RefCell<VecDeque<Answer>>>,
    /// The phones the device list holds.
    phones: Rc<RefCell<Vec<Value>>>,
    /// The answer to opening a window is on its way.
    slow: Rc<Cell<bool>>,
    opening: Rc<RefCell<VecDeque<Answer>>>,
}

impl Service {
    /// The calls since the last time, each as its operation and its params.
    fn take(&self) -> Vec<(String, Value)> {
        self.sent
            .borrow_mut()
            .drain(..)
            .map(|(body, _)| {
                let name = body["method"].as_str().unwrap();
                let name = name.strip_prefix("callosum.").unwrap().to_owned();
                (name, body["params"].clone())
            })
            .collect()
    }

    fn answer(&self, op: Op) -> Answer {
        match op {
            Op::CallosumPhoneCodeOpen if self.slow.get() => None,
            Op::CallosumPhoneCodeOpen => self
                .opening
                .borrow_mut()
                .pop_front()
                .unwrap_or_else(|| recorded("without-group")),
            Op::CallosumPhoneCodeCancel => recorded("cancel-open"),
            Op::CallosumPhoneCodeConfirm => self
                .words
                .borrow_mut()
                .pop_front()
                .expect("words nobody answers"),
            Op::CallosumDevicesRead => ok(json!({ "devices": *self.phones.borrow() })),
            other => panic!("nobody asked for {other:?}"),
        }
    }
}

fn call(op: &str, params: Value) -> (String, Value) {
    (op.to_owned(), params)
}

fn opened() -> [(String, Value); 2] {
    [
        call("pairing_qr_open", json!({ "class": "phone" })),
        call("pairing_qr_watch", json!({ "window_id": WINDOW })),
    ]
}

fn confirmed() -> (String, Value) {
    call(
        "pairing_qr_confirm",
        json!({ "window_id": WINDOW, "words": WORDS }),
    )
}

fn cancelled() -> (String, Value) {
    call("pairing_qr_cancel", json!({ "window_id": WINDOW }))
}

/// Computers over `service`, in a window that has settled.
fn window(service: &Service) -> (Runtime<App>, Rc<Cell<i64>>) {
    let mut rt = window_of((1200., 1100.));
    let clock = Rc::new(Cell::new(NOW));
    let time = clock.clone();
    let (calls, watches) = (service.clone(), service.clone());
    rt.update(move |s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.add_here = crate::source::account_login::Driver::pictured(
            Some(alfonso_core::account_login::Standing::In(
                "test-account".into(),
            )),
            None,
        );
        *s.data.adds_phones = true;
        s.test_clock = Some(time);
        s.computer_call = Some(Box::new(move |op, body, deadline| {
            let body = serde_json::from_slice(&body).unwrap();
            calls.sent.borrow_mut().push((body, deadline));
            calls.answer(op)
        }));
        s.computer_subscription = Some(Box::new(move |body| {
            let body = serde_json::from_slice(&body).unwrap();
            watches.sent.borrow_mut().push((body, None));
            Ok(TestSubscription {
                notices: VecDeque::new(),
                ends: false,
            })
        }));
    });
    rt.window_focus(true);
    let pane = pane(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(crate::holder::pane_key(pane), false);
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    (rt, clock)
}

fn pane(rt: &Runtime<App>) -> u64 {
    let root = &rt.state.view_of(crate::state::FIRST).root;
    let (pane, _) = root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .unwrap();
    pane
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn letter(rt: &mut Runtime<App>, letter: &str) {
    key(rt, Key::Text(letter.into()));
}

/// Tab until the control `wanted` has the keyboard.
fn tab_to(rt: &mut Runtime<App>, wanted: &str) {
    for _ in 0..6 {
        if focused(rt).as_deref() == Some(wanted) {
            return;
        }
        key(rt, Key::Tab);
    }
    panic!("Tab doesn't reach {wanted}: {:?}", focused(rt));
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.focused)
        .and_then(|element| element.key)
}

/// Clicks the control `label`, later than any double click.
fn hit(rt: &mut Runtime<App>, label: &str) {
    rt.update(|s, _| s.gate_clock += 1.);
    let at = offered(rt, label).unwrap_or_else(|| panic!("no button {label}"));
    click(rt, at);
    settle(rt, 3);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

#[track_caller]
fn shown(rt: &Runtime<App>, words: &str) {
    assert!(shows(rt, words), "missing {words}");
}

fn is_open(rt: &Runtime<App>) -> bool {
    matches!(*rt.state.windows.first().dialog, Some(Dialog::AddPhone(_)))
}

fn arrive(rt: &mut Runtime<App>, event: Event) {
    rt.update(|s, _| {
        let number = Shown::peek(&s.data.phone_code).attempt().number();
        let now = s.app_clock_ms();
        phone_code::arrive(&mut s.data, number, event, now);
    });
    settle(rt, 3);
}

/// Hands the window one of the states Callosum recorded, as its watch does.
fn notice(rt: &mut Runtime<App>, id: &str) {
    let set: Value = serde_json::from_str(include_str!(
        "../../../fixtures/pairing-qr-watch-v3/events.json"
    ))
    .unwrap();
    let case = set["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap();
    let bytes = case["event_json"].as_str().unwrap().as_bytes();
    let notice = wire::notice(bytes)
        .unwrap()
        .expect("a state this app knows");
    arrive(rt, Event::Notice(notice));
}

fn granted() -> Answer {
    ok(json!({ "result": "granted" }))
}

/// One of Callosum's recorded replies to `pairing_qr_confirm`, byte for byte.
fn recorded_confirm(id: &str) -> Vec<u8> {
    let set: Value = serde_json::from_str(include_str!(
        "../../../fixtures/pairing-qr-watch-v3/confirm.json"
    ))
    .unwrap();
    let case = set["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap_or_else(|| panic!("no recorded confirm reply {id}"));
    case["reply_json"].as_str().unwrap().as_bytes().to_vec()
}

fn confirm_answer(id: &str) -> Answer {
    Some(Ok(recorded_confirm(id)))
}

fn operation(kind: &'static str, target: &str, choice: &str) -> Operation {
    Operation {
        kind,
        target: target.into(),
        choice: choice.into(),
    }
}

fn open_operation() -> Operation {
    operation("callosum.pairing_qr_open", "phone", "add")
}

fn words_operation() -> Operation {
    operation("callosum.pairing_qr_confirm", "42", "add")
}

/// The words Ada types into the field that has the keyboard.
fn type_words(rt: &mut Runtime<App>) {
    assert_eq!(focused(rt).as_deref(), Some(FIELD), "the field takes them");
    letter(rt, TYPED);
}

#[test]
fn a_phone_is_added_by_keyboard_alone() {
    let service = Service::default();
    let (mut rt, clock) = window(&service);
    service.words.borrow_mut().push_back(granted());
    letter(&mut rt, "a");
    assert_eq!(service.take(), opened());
    assert_eq!(crate::gate::take_authorized(), [open_operation()]);
    shown(&rt, "Add a phone");
    shown(&rt, "This code works for 5:00");
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.label.as_deref() == Some(rules::CODE_LABEL))
    );
    notice(&mut rt, "open");
    notice(&mut rt, "foreign_attempt");
    shown(&rt, rules::STRANGER);

    clock.set(NOW + 60_000);
    notice(&mut rt, "claimed_name_present");
    shown(&rt, "Add iPhone?");
    shown(&rt, "2:00 left");
    key(&mut rt, Key::Enter);
    assert_eq!(service.take(), [], "no words are nothing to send");
    type_words(&mut rt);
    service.phones.borrow_mut().push(row(json!({})));
    key(&mut rt, Key::Enter);
    let deadline = service.sent.borrow()[0].1;
    assert_eq!(deadline, Some(Duration::from_secs(300)));
    assert_eq!(
        service.take(),
        [confirmed(), call("devices_read", json!({}))]
    );
    assert_eq!(crate::gate::take_authorized(), [words_operation()]);
    shown(&rt, "iPhone is added");

    // The watch says it too, and ends; nothing more is asked.
    notice(&mut rt, "granted");
    arrive(&mut rt, Event::Unfollowed);
    tab_to(&mut rt, LEAVE);
    key(&mut rt, Key::Enter);
    assert!(!is_open(&rt));
    assert_eq!(service.take(), [], "a phone that is in is never cancelled");
    shown(&rt, "PHONES AND APPS \u{b7} 1");
    shown(&rt, "Ada\u{2019}s phone");
    assert_eq!(
        focused(&rt).as_deref(),
        Some(crate::holder::pane_key(pane(&rt)).as_str())
    );
}

#[test]
fn a_phone_is_added_by_pointer_after_the_person_said_no_once() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    let no = "You declined. Nothing was added.";
    service.words.borrow_mut().extend([
        refused(
            "fed_operator_confirmation_refused",
            no,
            Some(json!({ "reason": "declined" })),
        ),
        ok(json!({
            "result": "granted",
            "proof": { "state": "refused", "reason": "unlocked" },
        })),
    ]);
    hit(&mut rt, rules::OPEN);
    assert_eq!(service.take(), opened());
    notice(&mut rt, "claimed_name_null");
    shown(&rt, "Add the phone?");
    type_words(&mut rt);
    hit(&mut rt, "Add phone");
    assert_eq!(service.take(), [confirmed()]);
    shown(&rt, no);
    assert_eq!(focused(&rt).as_deref(), Some(FIELD), "to try again");
    hit(&mut rt, "Add phone");
    assert_eq!(
        service.take(),
        [confirmed(), call("devices_read", json!({}))]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [open_operation(), words_operation(), words_operation()]
    );
    shown(&rt, rules::UNCONFIRMED_TITLE);
    hit(&mut rt, rules::DONE);
    assert!(!is_open(&rt));
    assert_eq!(service.take(), []);
}

/// While the system asks the person, the page says so and takes nothing.
#[test]
fn the_words_wait_for_the_systems_question_and_go_once() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    service.words.borrow_mut().push_back(None);
    letter(&mut rt, "a");
    notice(&mut rt, "claimed_name_present");
    type_words(&mut rt);
    service.take();
    key(&mut rt, Key::Enter);
    assert_eq!(service.take(), [confirmed()]);
    shown(&rt, rules::CHECKING);
    key(&mut rt, Key::Enter);
    assert!(labelled(&rt, "Add phone").is_none(), "it takes no press");
    // Escape ends the window, and with it the system's question.
    key(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
    assert_eq!(service.take(), [cancelled()]);
    // The answer that comes for it now changes nothing.
    arrive(
        &mut rt,
        Event::Answered(Ok(wire::Reply::Granted { proof: None })),
    );
    assert!(!is_open(&rt));
    assert_eq!(service.take(), []);
}

#[test]
fn wrong_words_add_nothing_and_a_new_code_starts_afresh() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    let wrong = ok(json!({ "result": "mismatch" }));
    service.words.borrow_mut().push_back(wrong);
    letter(&mut rt, "a");
    notice(&mut rt, "claimed_name_present");
    type_words(&mut rt);
    key(&mut rt, Key::Enter);
    notice(&mut rt, "declined");
    shown(&rt, "The phone wasn\u{2019}t added");
    let Some(Dialog::AddPhone(held)) = &*rt.state.windows.first().dialog else {
        panic!("the dialog stays");
    };
    assert!(held.words.text.is_empty(), "the words are forgotten");
    service.take();
    crate::gate::take_authorized();
    tab_to(&mut rt, ACT);
    key(&mut rt, Key::Enter);
    assert_eq!(service.take(), opened());
    assert_eq!(crate::gate::take_authorized(), [open_operation()]);
    shown(&rt, "This code works for 5:00");
}

#[test]
fn a_code_that_ran_out_says_so_and_counts_down_until_then() {
    let service = Service::default();
    let (mut rt, clock) = window(&service);
    letter(&mut rt, "a");
    shown(&rt, "This code works for 5:00");
    clock.set(NOW + 28_000);
    rt.frame(1.);
    settle(&mut rt, 1);
    shown(&rt, "This code works for 4:32");
    notice(&mut rt, "expired");
    shown(&rt, "The code ran out");
    settle(&mut rt, 2);
    assert!(
        rt.wake_deadline().is_none_or(|due| due > 2.),
        "a page that counts nothing asks for no frame"
    );
    service.take();
    hit(&mut rt, rules::CLOSE);
    assert!(!is_open(&rt));
    assert_eq!(service.take(), [], "it is over already");
}

#[test]
fn leaving_before_and_after_a_scan_ends_the_window_once() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    letter(&mut rt, "a");
    key(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
    let mut expected = opened().to_vec();
    expected.push(cancelled());
    assert_eq!(service.take(), expected);
    settle(&mut rt, 5);
    assert_eq!(service.take(), []);

    hit(&mut rt, rules::OPEN);
    notice(&mut rt, "claimed_name_present");
    hit(&mut rt, rules::CANCEL);
    assert!(!is_open(&rt));
    assert_eq!(service.take(), expected);

    // Closed before the window's own answer came: it is ended when it does.
    service.slow.set(true);
    letter(&mut rt, "a");
    shown(&rt, rules::MAKING);
    let number = Shown::peek(&rt.state.data.phone_code).attempt().number();
    key(&mut rt, Key::Escape);
    assert_eq!(service.take(), [opened()[0].clone()]);
    let late = wire::Opened {
        window: WINDOW,
        code: wire::Secret::new(CODE),
        expires_at: NOW + 300_000,
    };
    rt.update(|s, _| {
        let event = Event::Opened(Ok(wire::Reply::Opened(late)));
        phone_code::arrive(&mut s.data, number, event, NOW);
    });
    settle(&mut rt, 2);
    assert_eq!(service.take(), [cancelled()]);
    assert!(!is_open(&rt));
}

#[test]
fn a_watch_that_breaks_off_looks_at_the_devices_once() {
    for phones in [vec![], vec![row(json!({}))]] {
        let service = Service::default();
        let (mut rt, _) = window(&service);
        letter(&mut rt, "a");
        notice(&mut rt, "claimed_name_present");
        service.take();
        let there = !phones.is_empty();
        service.phones.replace(phones);
        arrive(&mut rt, Event::Unfollowed);
        assert_eq!(service.take(), [call("devices_read", json!({}))]);
        assert_eq!(shows(&rt, "iPhone is added"), there);
        assert_eq!(shows(&rt, "The phone wasn\u{2019}t added"), !there);
        key(&mut rt, Key::Escape);
        // What nobody saw end may still wait for the phone.
        let left = if there { vec![] } else { vec![cancelled()] };
        assert_eq!(service.take(), left);
    }
}

/// The attempt belongs to the app: in another window it goes on as it was,
/// with what was typed, and closing that window ends it.
#[test]
fn the_dialog_moves_to_another_window_and_ends_with_it() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    letter(&mut rt, "a");
    notice(&mut rt, "claimed_name_present");
    type_words(&mut rt);
    service.take();
    rt.update(|s, _| {
        s.open_test_window(B);
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(now);
    });
    // Brought forward where the system allows it.
    one_holder::answer_raises(Activation::Activated);
    let press = |rt: &mut Runtime<App>| {
        rt.set_window_key(Some(B));
        rt.update(|s, tx| open(s, Purpose::Add, tx));
        rt.set_window_key(None);
        settle(rt, 3);
    };
    press(&mut rt);
    assert!(is_open(&rt));
    one_holder::answer_raises(Activation::Denied);
    press(&mut rt);
    assert!(!is_open(&rt));
    let moved = match &*rt.state.windows.get(Some(B)).dialog {
        Some(Dialog::AddPhone(held)) => rules::typed(&held.words.text),
        _ => None,
    };
    assert_eq!(moved.as_deref(), Some(WORDS));
    assert_eq!(service.take(), [], "moving it asks for nothing");

    service.words.borrow_mut().push_back(None);
    rt.set_window_key(Some(B));
    rt.update(act);
    rt.set_window_key(None);
    settle(&mut rt, 3);
    assert_eq!(service.take(), [confirmed()]);
    rt.update(|s, _| crate::placement::forget_window(s, Some(B)));
    assert_eq!(service.take(), [cancelled()]);
    settle(&mut rt, 3);
    assert_eq!(service.take(), []);
}

/// Puts one phone in the list, as its row in Connected Devices' answer has
/// it, and the cursor on it.
fn with_phone(rt: &mut Runtime<App>, more: Value) {
    let bytes = serde_json::to_vec(&json!({ "devices": [row(more)] })).unwrap();
    let (list, _) = alfonso_core::wire::computers::inventory(&bytes).unwrap();
    rt.update(|s, _| s.data.computers.inventory = Some(list));
    settle(rt, 2);
    key(rt, Key::End);
}

#[test]
fn a_phone_that_isnt_confirmed_is_checked_again() {
    let check = [
        call("pairing_qr_open", json!({ "attest": PHONE })),
        call("pairing_qr_watch", json!({ "window_id": WINDOW })),
    ];
    let refused = json!({ "proof": { "state": "refused", "reason": "unlocked" } });
    // An iPhone's row never names a proof: it only lacks the word that there
    // is one.
    for (more, by_key) in [(refused, false), (json!({ "platform": "ios" }), true)] {
        let service = Service::default();
        let (mut rt, _) = window(&service);
        with_phone(&mut rt, more);
        if by_key {
            shown(
                &rt,
                "This computer can\u{2019}t confirm this phone. It hasn\u{2019}t proved yet that \
                 it runs the released app.",
            );
            letter(&mut rt, "r");
        } else {
            hit(&mut rt, rules::CHECK_AGAIN);
        }
        assert_eq!(service.take(), check);
        assert_eq!(
            crate::gate::take_authorized(),
            [operation("callosum.pairing_qr_open", PHONE, "check")]
        );
        shown(&rt, "Check this phone again");
        notice(&mut rt, "claimed_name_present");
        shown(&rt, "Check iPhone?");
        type_words(&mut rt);
        service.words.borrow_mut().push_back(granted());
        let proven = row(json!({ "pairing_release_build": true }));
        service.phones.borrow_mut().push(proven);
        hit(&mut rt, "Check phone");
        assert_eq!(
            service.take(),
            [confirmed(), call("devices_read", json!({}))]
        );
        shown(&rt, "iPhone is confirmed");
        key(&mut rt, Key::Escape);
        assert!(offered(&rt, rules::CHECK_AGAIN).is_none(), "it is proven");
        letter(&mut rt, "r");
        assert_eq!(service.take(), [], "and its key does nothing");
    }
}

/// An older Connected Devices has no button and no key, and a row that says
/// nothing of a proof is not read as a phone without one.
#[test]
fn an_older_service_shows_nothing_of_all_this() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    let hints = |rt: &Runtime<App>| {
        let mut keys = Vec::new();
        let s = InWindow::new(&rt.state, crate::state::FIRST);
        crate::panes::computers::add_phone_hints(&s, Some(pane(rt)), &mut keys);
        keys
    };
    with_phone(&mut rt, json!({}));
    assert!(labelled(&rt, rules::OPEN).is_some());
    assert_eq!(
        hints(&rt),
        [("a", "Add a phone"), ("r", "Check this phone again")]
    );
    rt.update(|s, _| *s.data.adds_phones = false);
    settle(&mut rt, 2);
    assert!(labelled(&rt, rules::OPEN).is_none());
    assert!(offered(&rt, rules::CHECK_AGAIN).is_none());
    assert_eq!(hints(&rt), []);
    letter(&mut rt, "a");
    letter(&mut rt, "r");
    assert!(!is_open(&rt));
    assert_eq!(service.take(), []);
}

#[test]
fn a_look_only_window_sends_nothing() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    with_phone(&mut rt, json!({}));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    letter(&mut rt, "a");
    letter(&mut rt, "r");
    hit(&mut rt, rules::OPEN);
    hit(&mut rt, rules::CHECK_AGAIN);
    assert!(!is_open(&rt));
    assert_eq!(service.take(), []);
    assert_eq!(crate::gate::take_authorized(), []);
}

/// The code's text reaches the screen only as its picture.
#[test]
fn the_codes_text_is_nowhere_but_in_its_picture() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    letter(&mut rt, "a");
    for element in rt.elements() {
        for text in [&element.text, &element.label, &element.key] {
            assert!(!text.as_deref().unwrap_or_default().contains(CODE));
        }
    }
    // Once the page has gone, so has the picture.
    assert!(Shown::peek(&rt.state.data.phone_code).code().is_some());
    notice(&mut rt, "claimed_name_null");
    assert!(Shown::peek(&rt.state.data.phone_code).code().is_none());
}

/// The recorded `already_paired` claim says so quietly beside the words and
/// changes nothing else; no other recorded claim carries the sentence.
#[test]
fn only_an_already_paired_claim_says_it_is_already_paired() {
    let set: Value = serde_json::from_str(include_str!(
        "../../../fixtures/pairing-qr-watch-v3/events.json"
    ))
    .unwrap();
    let mut claimed = Vec::new();
    for case in set["cases"].as_array().unwrap() {
        let event: Value = serde_json::from_str(case["event_json"].as_str().unwrap()).unwrap();
        if event["state"] == "claimed" {
            claimed.push((
                case["id"].as_str().unwrap().to_owned(),
                event["already_paired"] == true,
            ));
        }
    }
    assert!(
        claimed
            .iter()
            .any(|(id, paired)| id == "claimed_already_paired" && *paired)
    );

    for (id, paired) in claimed {
        let service = Service::default();
        let (mut rt, _) = window(&service);
        letter(&mut rt, "a");
        assert_eq!(service.take(), opened());
        crate::gate::take_authorized();
        notice(&mut rt, &id);
        let said = rt
            .elements()
            .into_iter()
            .find(|element| {
                !element.exiting
                    && element.text.as_deref().is_some_and(|text| {
                        text.contains("is already paired here. Pairing it again starts afresh.")
                    })
            })
            .and_then(|element| element.text);
        if paired {
            assert_eq!(
                said.as_deref(),
                Some("iPhone is already paired here. Pairing it again starts afresh."),
                "{id}"
            );
            assert_eq!(focused(&rt).as_deref(), Some(FIELD));
            assert!(
                Shown::peek(&rt.state.data.phone_code)
                    .attempt()
                    .takes_words()
            );
            // The person can still add it by the words as before.
            type_words(&mut rt);
            service
                .words
                .borrow_mut()
                .push_back(confirm_answer("granted"));
            service.phones.borrow_mut().push(row(json!({})));
            key(&mut rt, Key::Enter);
            assert_eq!(
                service.take(),
                [confirmed(), call("devices_read", json!({}))]
            );
            assert!(!shows(
                &rt,
                "iPhone is already paired here. Pairing it again starts afresh."
            ));
        } else {
            assert_eq!(said, None, "{id}");
        }
    }

    // Without a name the page's own word for the phone stands in it.
    let service = Service::default();
    let (mut rt, _) = window(&service);
    letter(&mut rt, "a");
    arrive(
        &mut rt,
        Event::Notice(wire::Notice::Claimed {
            name: None,
            fingerprint: PHONE.into(),
            already_paired: true,
        }),
    );
    shown(
        &rt,
        "The phone is already paired here. Pairing it again starts afresh.",
    );
}

#[test]
fn a_claim_by_another_device_after_an_already_paired_one_takes_the_sentence_away() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    letter(&mut rt, "a");
    notice(&mut rt, "claimed_already_paired");
    shown(
        &rt,
        "iPhone is already paired here. Pairing it again starts afresh.",
    );
    arrive(
        &mut rt,
        Event::Notice(wire::Notice::Claimed {
            name: Some("Pixel".into()),
            fingerprint: "b7e21c04b7e21c04b7e21c04b7e21c04".into(),
            already_paired: false,
        }),
    );
    assert!(!shows(
        &rt,
        "iPhone is already paired here. Pairing it again starts afresh."
    ));
    assert!(!shows(
        &rt,
        "Pixel is already paired here. Pairing it again starts afresh."
    ));
    shown(&rt, "Add Pixel?");
}

fn check_opened() -> [(String, Value); 2] {
    [
        call("pairing_qr_open", json!({ "attest": PHONE })),
        call("pairing_qr_watch", json!({ "window_id": WINDOW })),
    ]
}

/// Opens Check this phone again… from a phone's row in the list, over
/// `service`, and reaches its words.
fn scanned_check(service: &Service, by_key: bool) -> Runtime<App> {
    let (mut rt, _) = window(service);
    let more = if by_key {
        json!({ "platform": "ios" })
    } else {
        json!({ "proof": { "state": "refused", "reason": "unlocked" } })
    };
    with_phone(&mut rt, more);
    if by_key {
        letter(&mut rt, "r");
    } else {
        hit(&mut rt, rules::CHECK_AGAIN);
    }
    assert_eq!(service.take(), check_opened());
    crate::gate::take_authorized();
    notice(&mut rt, "claimed_name_present");
    shown(&rt, "Check iPhone?");
    type_words(&mut rt);
    rt
}

fn words_forgotten(rt: &Runtime<App>) {
    assert_eq!(rect_of(rt, FIELD), None, "no field for the words");
    assert_eq!(labelled(rt, rules::WORDS), None);
    assert!(
        !Shown::peek(&rt.state.data.phone_code)
            .attempt()
            .takes_words()
    );
    match &*rt.state.windows.first().dialog {
        Some(Dialog::AddPhone(opened)) => assert!(opened.words.text.is_empty()),
        _ => panic!("the dialog stays open"),
    }
}

/// The spoken label of the control with `key`, where a dialog's heading also
/// has a Close button of its own.
fn control_label(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .and_then(|element| element.label)
}

#[test]
fn each_reason_ends_the_code_with_its_sentence_and_button() {
    // `confirm.json` has no reply with an unknown `reason`, so that one
    // answer is written by hand; the others are Callosum's recorded bytes.
    let unknown = ok(json!({ "result": "mismatch", "reason": "a_reason_from_later" }));
    for (answer, reason, sentence) in [
        (
            confirm_answer("device_not_available"),
            Some("device_not_available"),
            "iPhone isn’t in your account any more.",
        ),
        (
            confirm_answer("device_changed"),
            Some("device_changed"),
            "Something changed while you were pairing. Show a new code.",
        ),
        (
            unknown,
            Some("a_reason_from_later"),
            "The words were right, but the phone couldn’t be paired. Show a new code.",
        ),
        (
            confirm_answer("wrong_words"),
            None,
            "These aren’t the words the phone showed. If you didn’t mistype them, another device may have used the code.",
        ),
    ] {
        let service = Service::default();
        let (mut rt, _) = window(&service);
        service.words.borrow_mut().push_back(answer);
        letter(&mut rt, "a");
        notice(&mut rt, "claimed_name_present");
        type_words(&mut rt);
        service.take();
        crate::gate::take_authorized();
        key(&mut rt, Key::Enter);
        assert_eq!(service.take(), [confirmed()]);
        assert_eq!(crate::gate::take_authorized(), [words_operation()]);

        // The watch ends the window afterwards; that doesn't replace what
        // the answer to the words said.
        notice(&mut rt, "declined");
        arrive(&mut rt, Event::Unfollowed);

        shown(&rt, sentence);
        if reason.is_some() {
            assert!(!shows(&rt, rules::Over::Mismatch.words(&Purpose::Add)));
        }
        words_forgotten(&rt);
        // As after a code that ran out, the page holds the keyboard first,
        // and Tab then Return reach and press New code.
        assert_eq!(
            focused(&rt).as_deref(),
            Some(SURFACE),
            "focus starts on the page"
        );
        assert_eq!(control_label(&rt, LEAVE).as_deref(), Some(rules::CLOSE));
        assert_eq!(control_label(&rt, ACT).as_deref(), Some(rules::NEW_CODE));
        tab_to(&mut rt, ACT);
        assert_eq!(focused(&rt).as_deref(), Some(ACT));
        rt.update(|s, _| s.gate_clock += 1.);
        key(&mut rt, Key::Enter);
        assert_eq!(service.take(), opened());
        assert_eq!(crate::gate::take_authorized(), [open_operation()]);
        shown(&rt, "This code works for 5:00");
    }
}

/// Even when the watch says `declined` before the words' own answer comes,
/// a `reason` answer is the one the page shows, and closing sends no cancel.
#[test]
fn a_reason_wins_over_a_decline_already_heard_from_the_watch() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    service.words.borrow_mut().push_back(None);
    letter(&mut rt, "a");
    assert_eq!(service.take(), opened());
    crate::gate::take_authorized();
    notice(&mut rt, "claimed_name_present");
    type_words(&mut rt);
    key(&mut rt, Key::Enter);
    assert_eq!(service.take(), [confirmed()]);
    shown(&rt, rules::CHECKING);
    notice(&mut rt, "declined");
    shown(&rt, rules::CHECKING);

    let write = wire::Write::Confirm {
        window: WINDOW,
        words: wire::Secret::new(WORDS),
    };
    let answer = wire::reply(&write, &recorded_confirm("device_changed")).unwrap();
    arrive(&mut rt, Event::Answered(Ok(answer)));
    shown(
        &rt,
        "Something changed while you were pairing. Show a new code.",
    );
    words_forgotten(&rt);
    assert_eq!(focused(&rt).as_deref(), Some(SURFACE));

    key(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
    assert_eq!(service.take(), [], "the window is over already");
}

#[test]
fn unproved_again_reasons_offer_pair_again_into_a_fresh_pairing() {
    for (reason, by_key) in [("not_a_verified_phone", false), ("no_proof", true)] {
        let service = Service::default();
        let mut rt = scanned_check(&service, by_key);
        service.words.borrow_mut().push_back(confirm_answer(reason));
        if by_key {
            key(&mut rt, Key::Enter);
        } else {
            hit(&mut rt, "Check phone");
        }
        assert_eq!(service.take(), [confirmed()]);
        assert_eq!(
            crate::gate::take_authorized(),
            [operation("callosum.pairing_qr_confirm", "42", "check")]
        );
        shown(
            &rt,
            "This phone couldn\u{2019}t show that it\u{2019}s paired here. Pair it again.",
        );
        words_forgotten(&rt);
        assert_eq!(labelled(&rt, rules::NEW_CODE), None);
        assert_eq!(labelled(&rt, rules::PAIR_AGAIN), rect_of(&rt, ACT));
        assert_eq!(focused(&rt).as_deref(), Some(SURFACE));

        tab_to(&mut rt, ACT);
        assert_eq!(focused(&rt).as_deref(), Some(ACT));
        rt.update(|s, _| s.gate_clock += 1.);
        key(&mut rt, Key::Enter);
        assert_eq!(service.take(), opened(), "Pair again opens a phone pairing");
        assert_eq!(crate::gate::take_authorized(), [open_operation()]);
        shown(&rt, "Add a phone");
        assert!(!shows(&rt, "Check this phone again"));
    }
}

#[test]
fn paired_otherwise_offers_only_close_as_its_primary_button() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    service
        .words
        .borrow_mut()
        .push_back(confirm_answer("paired_otherwise"));
    letter(&mut rt, "a");
    assert_eq!(service.take(), opened());
    crate::gate::take_authorized();
    notice(&mut rt, "claimed_name_present");
    type_words(&mut rt);
    key(&mut rt, Key::Enter);
    assert_eq!(service.take(), [confirmed()]);
    assert_eq!(crate::gate::take_authorized(), [words_operation()]);

    shown(
        &rt,
        "iPhone is paired here in another way, for example as a computer. Unpair it first.",
    );
    words_forgotten(&rt);
    assert_eq!(rect_of(&rt, LEAVE), None);
    assert_eq!(labelled(&rt, rules::NEW_CODE), None);
    assert_eq!(labelled(&rt, rules::PAIR_AGAIN), None);
    assert_eq!(control_label(&rt, ACT).as_deref(), Some(rules::CLOSE));

    assert_eq!(focused(&rt).as_deref(), Some(SURFACE));
    tab_to(&mut rt, ACT);
    assert_eq!(focused(&rt).as_deref(), Some(ACT));
    key(&mut rt, Key::Enter);
    assert!(!is_open(&rt), "Close closes the dialog");
    assert_eq!(
        service.take(),
        [],
        "neither a new code nor a cancel is sent"
    );
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn without_a_reason_a_check_keeps_todays_proof_and_new_code_behaviour() {
    // A refused proof with no `reason` is not a pairing failure from `reason`:
    // it lands on the unconfirmed page with Done, as before.
    let service = Service::default();
    let mut rt = scanned_check(&service, false);
    service.words.borrow_mut().push_back(ok(json!({
        "result": "mismatch",
        "proof": { "state": "refused", "reason": "unlocked" },
    })));
    key(&mut rt, Key::Enter);
    shown(&rt, rules::UNCONFIRMED_TITLE);
    assert!(labelled(&rt, rules::DONE).is_some());
    assert_eq!(labelled(&rt, rules::NEW_CODE), None);

    // A `reason` on a check still offers New code, which checks the same phone
    // again rather than starting Add a phone.
    for reason in ["device_changed", "device_not_available"] {
        let service = Service::default();
        let mut rt = scanned_check(&service, false);
        service.words.borrow_mut().push_back(confirm_answer(reason));
        key(&mut rt, Key::Enter);
        assert_eq!(service.take(), [confirmed()]);
        crate::gate::take_authorized();
        assert_eq!(control_label(&rt, ACT).as_deref(), Some(rules::NEW_CODE));
        assert!(rect_of(&rt, LEAVE).is_some());
        tab_to(&mut rt, ACT);
        rt.update(|s, _| s.gate_clock += 1.);
        key(&mut rt, Key::Enter);
        assert_eq!(service.take(), check_opened(), "{reason}");
        assert_eq!(
            crate::gate::take_authorized(),
            [operation("callosum.pairing_qr_open", PHONE, "check")]
        );
        shown(&rt, "This code works for 5:00");
    }
}

/// A screen reader's press on Add a phone has the computer ask the person
/// before a code opens.
#[test]
fn a_screen_readers_add_a_phone_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first, key_of};
    let service = Service::default();
    let opens = service.clone();
    asks_first(
        &mut || window(&service).0,
        &Control {
            key: &|rt| key_of(rt, "Add a phone\u{2026}"),
            readies: false,
            question: "Add a phone",
            sent: &|_| {
                let opened = |(body, _): &&Sent| body["method"] == "callosum.pairing_qr_open";
                opens.sent.borrow().iter().filter(opened).count()
            },
        },
    );
}
