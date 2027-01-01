use alfonso_core::account_login::Standing;
use alfonso_fed::RuntimeState;

use super::*;

fn empty(rt: &mut Runtime<App>, standing: Option<Standing>, registry: &str) {
    rt.update(|s, _| {
        s.panes.computers.account =
            crate::source::desktop_account::Driver::for_test(RuntimeState::NotJoined {
                reason: None,
            });
        s.panes.computers.add_here = crate::source::account_login::Driver::pictured(standing, None);
        let Some(Ok(list)) = &mut s.data.computers.read else {
            panic!("a list")
        };
        list.devices.clear();
        list.registry = registry.into();
        s.data.computers.inventory.as_mut().unwrap().devices.clear();
    });
    settle(rt, 3);
}

#[test]
fn no_account_offers_one_card_and_keeps_a_phone_that_was_added_before() {
    let service = Service::default();
    let (mut rt, _) = window(&service);
    empty(&mut rt, None, "waiting");
    assert!(!shows(&rt, rules::SIGN_IN_TITLE));
    assert!(offered(&rt, rules::SIGN_IN).is_none());
    assert!(offered(&rt, rules::OPEN).is_none());

    empty(&mut rt, Some(Standing::NotIn), "waiting");
    let local_key = format!("computers-{}-computer-this-computer", pane(&rt));
    let local = rect_of(&rt, &local_key).expect("the local computer row");
    shown(&rt, rules::SIGN_IN_TITLE);
    shown(&rt, rules::SIGN_IN_WORDS);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.label.as_deref() == Some(rules::SIGN_IN))
            .count(),
        1
    );
    assert!(!shows(
        &rt,
        "Your other computers show here once this computer is in your account."
    ));
    assert!(!shows(&rt, "PHONES AND APPS"));
    assert!(!shows(&rt, rules::NONE));
    assert!(offered(&rt, rules::OPEN).is_none());

    let (list, _) = alfonso_core::wire::computers::inventory(
        &serde_json::to_vec(&json!({"devices":[row(json!({}))]})).unwrap(),
    )
    .unwrap();
    rt.update(|s, _| s.data.computers.inventory.as_mut().unwrap().devices = list.devices);
    settle(&mut rt, 3);
    shown(&rt, "Ada’s phone");
    shown(&rt, "PHONES AND APPS · 1");
    assert!(offered(&rt, rules::OPEN).is_none());
    assert_eq!(rect_of(&rt, &local_key), Some(local));
}

#[test]
fn no_account_for_the_app_only_keeps_the_join_card_after_the_phones() {
    let (mut rt, _) = window(&Service::default());
    empty(&mut rt, Some(Standing::In("account".into())), "synced");
    let phone = offered(&rt, rules::OPEN).expect("add phone");
    let join = offered(&rt, "Join your account").expect("join your account");
    assert!(phone[1] < join[1]);
    shown(
        &rt,
        "This app can’t open the chats on your other computers yet.",
    );
    assert!(!shows(&rt, rules::SIGN_IN_TITLE));
}

#[test]
fn no_account_list_to_ready_changes_the_heading_button_without_moving_the_page() {
    let (mut rt, _) = window(&Service::default());
    empty(&mut rt, Some(Standing::In("account".into())), "waiting");
    let geometry = |rt: &Runtime<App>| {
        let heading = format!("computers-{}-phones", pane(rt));
        (
            rect_of(rt, &heading).expect("a phone heading"),
            offered(rt, "Join your account").expect("the join card"),
        )
    };
    let before = geometry(&rt);
    shown(&rt, rules::READING_ACCOUNT);
    assert!(offered(&rt, rules::OPEN).is_none());
    assert!(crate::panes::computers::phone_command(&rt.state).is_none());

    rt.update(|s, _| {
        s.data
            .computers
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .registry = "synced".into();
    });
    settle(&mut rt, 3);
    assert_eq!(geometry(&rt), before);
    assert!(!shows(&rt, rules::READING_ACCOUNT));
    assert!(offered(&rt, rules::OPEN).is_some());
}

#[test]
fn no_account_key_and_command_open_sign_in_instead_of_sending_a_code() {
    for palette in [false, true] {
        let service = Service::default();
        let (mut rt, _) = window(&service);
        empty(&mut rt, Some(Standing::NotIn), "waiting");
        if palette {
            rt.update(|s, _| {
                crate::panes::commands::open(s, crate::state::FIRST);
                crate::panes::commands::scene_query(s, rules::SIGN_IN_COMMAND);
            });
            settle(&mut rt, 3);
            shown(&rt, rules::SIGN_IN_COMMAND);
            key(&mut rt, Key::Enter);
        } else {
            letter(&mut rt, "a");
        }
        assert!(!is_open(&rt));
        assert!(labelled(&rt, "Passkey").is_some());
        assert!(service.take().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }
}

fn recorded_refusal(id: &str) -> Answer {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/pairing-qr-open-refusals-v1-pretag/cases.json"
    ))
    .unwrap();
    let case = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == id)
        .expect("recorded open refusal");
    Some(Err(CallError::Module(
        serde_json::from_value(case["outcome"]["error"].clone()).unwrap(),
    )))
}

fn transient() -> Answer {
    recorded_refusal("still-starting")
}

#[test]
fn no_account_code_refusals_show_their_sentence_and_only_an_available_action() {
    for (id, title, words, action) in [
        (
            "not-in-account",
            "Sign in first",
            "A phone can be added once this computer is in your account.",
            Some(rules::SIGN_IN),
        ),
        (
            "device-list-missing",
            "Not ready yet",
            "This computer hasn’t read your account’s devices yet. That takes a moment.",
            Some(rules::TRY_AGAIN),
        ),
        (
            "nobody-can-connect",
            "No connection",
            "No other device can reach this computer right now. Check its network.",
            Some(rules::TRY_AGAIN),
        ),
        (
            "any-other-failure",
            "No code right now",
            "This computer couldn’t make a code.",
            None,
        ),
    ] {
        let service = Service::default();
        service.opening.borrow_mut().push_back(recorded_refusal(id));
        let (mut rt, _) = window(&service);
        letter(&mut rt, "a");
        shown(&rt, title);
        shown(&rt, words);
        assert!(offered(&rt, rules::CLOSE).is_some());
        assert_eq!(control_label(&rt, ACT).as_deref(), action);
        assert!(!shows(&rt, "storage backend: pairing invariant: refused"));
        assert_eq!(service.take(), open_calls());
    }
}

fn open_calls() -> [(String, Value); 1] {
    [call("pairing_qr_open", json!({"class":"phone"}))]
}

fn advance(rt: &mut Runtime<App>, clock: &Cell<i64>, millis: i64) {
    clock.set(NOW + millis);
    rt.update(|s, _| s.wake_for_poll());
    settle(rt, 3);
}

#[test]
fn no_account_list_refusal_stays_making_for_one_two_and_four_seconds_with_one_gate_press() {
    let service = Service::default();
    service
        .opening
        .borrow_mut()
        .extend((0..4).map(|_| transient()));
    let (mut rt, clock) = window(&service);
    letter(&mut rt, "a");
    assert_eq!(service.take(), open_calls());
    for at in [1_000, 3_000, 7_000] {
        advance(&mut rt, &clock, at - 1);
        shown(&rt, rules::MAKING);
        assert!(service.take().is_empty());
        advance(&mut rt, &clock, at);
        assert_eq!(service.take(), open_calls());
    }
    shown(&rt, "Not ready yet");
    assert!(offered(&rt, rules::TRY_AGAIN).is_some());
    assert!(offered(&rt, rules::NEW_CODE).is_none());
    assert_eq!(crate::gate::take_authorized(), [open_operation()]);
}

#[test]
fn no_account_list_refusal_never_sends_after_ten_seconds_or_close() {
    for close in [false, true] {
        let service = Service::default();
        service.opening.borrow_mut().push_back(transient());
        let (mut rt, clock) = window(&service);
        letter(&mut rt, "a");
        assert_eq!(service.take(), open_calls());
        if close {
            key(&mut rt, Key::Escape);
            assert!(!is_open(&rt));
        }
        advance(&mut rt, &clock, if close { 1_000 } else { 10_001 });
        assert!(service.take().is_empty());
        if !close {
            shown(&rt, "Not ready yet");
        }
    }
}

#[test]
fn no_account_code_retry_button_keeps_its_rectangle_and_keyboard_until_the_answer() {
    let service = Service::default();
    service.slow.set(true);
    let (mut rt, clock) = window(&service);
    letter(&mut rt, "a");
    arrive(&mut rt, Event::Opened(Err(wire::Refusal::Unanswered)));
    shown(&rt, "CortexKit didn’t answer.");
    advance(&mut rt, &clock, 7_000);
    assert_eq!(
        service.take(),
        open_calls(),
        "a lost answer is not sent again"
    );
    assert!(offered(&rt, rules::NEW_CODE).is_none());
    tab_to(&mut rt, ACT);
    let before = rect_of(&rt, ACT).expect("Try again's button");
    rt.update(|s, _| s.gate_clock += 1.);
    key(&mut rt, Key::Enter);
    shown(&rt, rules::MAKING);
    assert_eq!(rect_of(&rt, ACT), Some(before));
    assert_eq!(focused(&rt).as_deref(), Some(ACT));
    assert_eq!(service.take(), open_calls());
    arrive(
        &mut rt,
        Event::Opened(Err(wire::Refusal::Open(OpenRefusal::Failed(None)))),
    );
    assert!(rect_of(&rt, ACT).is_none());
    assert_eq!(focused(&rt).as_deref(), Some(LEAVE));
    assert_eq!(
        crate::gate::take_authorized(),
        [open_operation(), open_operation()]
    );
}

#[test]
fn no_account_code_dialog_keeps_the_focused_confirmation_button_while_checking() {
    let service = Service::default();
    service.words.borrow_mut().push_back(None);
    let (mut rt, _) = window(&service);
    letter(&mut rt, "a");
    notice(&mut rt, "claimed_name_present");
    type_words(&mut rt);
    service.take();
    tab_to(&mut rt, ACT);
    let before = rect_of(&rt, ACT).expect("the confirmation button");
    rt.update(|s, _| s.gate_clock += 1.);
    key(&mut rt, Key::Enter);
    shown(&rt, rules::CHECKING);
    assert_eq!(rect_of(&rt, ACT), Some(before));
    assert_eq!(focused(&rt).as_deref(), Some(ACT));
    assert_eq!(service.take(), [confirmed()]);
    key(&mut rt, Key::Enter);
    assert!(service.take().is_empty());
}
