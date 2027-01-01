use std::{cell::RefCell, rc::Rc, time::Duration};

use alfonso_core::gate::Gate;
use alfonso_core::wire::{
    Op,
    computers::{Candidate, Device, DeviceEvent, Inventory, RemotePairing, Share},
};
use rune::{PhysicalInput, PhysicalKeyCode};
use serde_json::json;
use subc_client_rs::CallError;

use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::source::computer_actions::{Calls, Subscriptions, TestSubscription};

mod app_pairing;

const COMPUTER: &str = "cccccccccccccccccccccccccccccccc";
const PHONE: &str = "ffffffffffffffffffffffffffffffff";
const APP: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const ATTEMPT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SYSTEM_DEADLINE: Duration = Duration::from_secs(300);
const LIST: &[u8] = br#"{"method":"callosum.remote_pairing_candidates_read","params":{}}"#;
const WATCH: &[u8] = br#"{"method":"callosum.remote_pairing_watch","params":{}}"#;
const OPEN: &[u8] = br#"{"method":"callosum.remote_pairing_open","params":{"class":"app","device":"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee","target":"cccccccccccccccccccccccccccccccc"}}"#;

type Answer = Option<Result<Vec<u8>, CallError>>;
type Entry = (Op, Vec<u8>, Option<Duration>);

#[derive(Clone, Default)]
struct CallsSeen(Rc<RefCell<Vec<Entry>>>);

impl CallsSeen {
    fn calls(&self, mut answer: impl FnMut(Op) -> Answer + 'static) -> Calls {
        let seen = self.clone();
        Box::new(move |op, body, deadline| {
            seen.0.borrow_mut().push((op, body, deadline));
            answer(op)
        })
    }

    fn watch(&self, mut answer: impl FnMut() -> TestSubscription + 'static) -> Subscriptions {
        let seen = self.clone();
        Box::new(move |body| {
            seen.0
                .borrow_mut()
                .push((Op::CallosumRemotePairingWatch, body, None));
            Ok(answer())
        })
    }

    fn ops(&self) -> Vec<Op> {
        self.0.borrow().iter().map(|(op, ..)| *op).collect()
    }

    fn expect(&self, at: usize, op: Op, bytes: &[u8]) {
        let seen = self.0.borrow();
        assert_eq!(seen[at].0, op);
        assert_eq!(seen[at].1, bytes);
    }
}

fn device(id: &str, name: &str, class: &str) -> Device {
    Device {
        fingerprint: id.into(),
        name: Some(name.into()),
        platform: Some("linux".into()),
        class: class.into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    }
}

fn readings(s: &mut App) {
    crate::pane_alone(s, Component::Computers);
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![Candidate {
                fingerprint: COMPUTER.into(),
                name: "Test workshop".into(),
                platform: "linux".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
        },
        vec![],
    )));
    let mut computer = device(COMPUTER, "Test workshop", "computer");
    computer.shares = Some(vec![Share {
        module: "vault-test".into(),
        share: "testing".into(),
        label: "Read test vault".into(),
        enabled: false,
        needs_review: false,
    }]);
    computer.remote_pairing = Some(RemotePairing {
        confirm_classes: vec!["app".into()],
        confirmed_devices: vec![PHONE.into()],
        one_app: false,
    });
    let mut phone = device(PHONE, "Test handset", "phone");
    phone.vault_held = Some(true);
    s.data.computers.inventory = Some(Inventory {
        fingerprint: Some("11111111111111111111111111111111".into()),
        name: Some("Test station".into()),
        devices: vec![computer, phone],
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
}

fn closed_window(seen: &CallsSeen, answer: impl FnMut(Op) -> Answer + 'static) -> Runtime<App> {
    let mut rt = window_of((1220., 1100.));
    rt.update(|s, _| {
        readings(s);
        s.computer_call = Some(seen.calls(answer));
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 4);
    rt
}

fn window(seen: &CallsSeen, answer: impl FnMut(Op) -> Answer + 'static) -> Runtime<App> {
    let mut rt = closed_window(seen, answer);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    rt
}

fn answer(op: Op) -> Answer {
    let bytes = match op {
        Op::CallosumRemotePairingCandidatesRead => serde_json::to_vec(&json!({"devices": [
            {"fingerprint": PHONE, "short_fingerprint": "ffffffff", "name": "Spare handset", "platform": "android", "class": "phone"},
            {"fingerprint": APP, "short_fingerprint": "eeeeeeee", "name": "Test app", "platform": "linux", "class": "app"},
        ]})).unwrap(),
        Op::CallosumRemotePairingOpen => serde_json::to_vec(&json!({"attempt_id": ATTEMPT})).unwrap(),
        _ => b"{}".to_vec(),
    };
    Some(Ok(bytes))
}

fn code(id: &str, words: &str, now: i64) -> Vec<u8> {
    serde_json::to_vec(
        &json!({"state": "code", "attempt_id": id, "code": words, "confirm_by_ms": now + 120_000}),
    )
    .unwrap()
}

fn watch(rt: &mut Runtime<App>, seen: &CallsSeen, notices: Vec<Vec<u8>>, ends: bool) {
    let mut notices = Some(notices);
    rt.update(|s, _| {
        s.computer_subscription = Some(seen.watch(move || TestSubscription {
            notices: notices.take().unwrap_or_default().into(),
            ends,
        }));
    });
}

fn key(rt: &mut Runtime<App>, letter: &str) {
    press(rt, Key::Text(letter.into()));
}

fn hit(rt: &mut Runtime<App>, label: &str) {
    let at = offered(rt, label).unwrap_or_else(|| panic!("missing button {label}"));
    click(rt, at);
    settle(rt, 2);
}

fn wait(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 100.).round() as usize {
        rt.frame(0.01);
    }
}

fn open_app(rt: &mut Runtime<App>) {
    hit(rt, "Add a phone or app to Test workshop");
    press(rt, Key::Down);
    press(rt, Key::Enter);
    settle(rt, 3);
}

#[test]
fn typing_u_neither_arms_nor_confirms_unpair() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    assert!(offered(&rt, "Unpair Test workshop").is_some());
    key(&mut rt, "u");
    key(&mut rt, "u");
    assert!(calls.ops().is_empty(), "typing unpaired a computer");
    assert!(offered(&rt, "Unpair Test workshop").is_some());
    hit(&mut rt, "Unpair Test workshop");
    key(&mut rt, "u");
    assert!(calls.ops().is_empty(), "typing confirmed an armed button");
    assert!(offered(&rt, "Press again to unpair").is_some());
}

#[test]
fn unpair_arms_before_sending_once_and_expires_if_left_alone() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    hit(&mut rt, "Unpair Test workshop");
    assert!(calls.ops().is_empty(), "the first press sent an unpair");
    assert!(labelled(&rt, "Press again to unpair").is_some());
    wait(&mut rt, 5.1);
    assert!(labelled(&rt, "Unpair Test workshop").is_some());
    assert!(calls.ops().is_empty());
    hit(&mut rt, "Unpair Test workshop");
    assert!(labelled(&rt, "Press again to unpair").is_some());
    // Both the click counter and the armed button use the window clock.
    // A second click inside the double-click interval must not confirm.
    rt.frame(0.6);
    hit(&mut rt, "Press again to unpair");
    assert_eq!(calls.ops(), [Op::CallosumUnpair]);
    calls.expect(0, Op::CallosumUnpair, br#"{"method":"callosum.unpair","params":{"fingerprint":"cccccccccccccccccccccccccccccccc"}}"#);
}

/// The first press on the main computer's Unpair brings the sentence about
/// what that costs, which stays long enough to be read.
#[test]
fn unpairing_the_main_computer_says_what_that_costs_before_the_second_press() {
    const COSTS: &str = "Test workshop is your main computer. Until you pair again, this computer \
                         shares no rooms, Fonso moves or memories with the others.";
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    hit(&mut rt, "Unpair Test workshop");
    assert!(top_of(&rt, COSTS).is_none(), "it isn't the main computer");
    wait(&mut rt, 5.1);
    rt.update(|s, _| {
        let mut inventory = s.data.computers.inventory.clone().unwrap();
        inventory.hub = Some(COMPUTER.into());
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, COSTS).is_none(), "nothing was pressed");
    hit(&mut rt, "Unpair Test workshop");
    assert!(top_of(&rt, COSTS).is_some());
    wait(&mut rt, 10.);
    assert!(top_of(&rt, COSTS).is_some());
    assert!(calls.ops().is_empty());
    key(&mut rt, "u");
    assert!(calls.ops().is_empty());
    rt.frame(0.6);
    hit(&mut rt, "Press again to unpair");
    assert_eq!(calls.ops(), [Op::CallosumUnpair]);
}

#[test]
fn sharing_passes_the_gate_and_sends_once() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    hit(&mut rt, "Read test vault");
    assert!(
        calls.ops().is_empty(),
        "a sharing switch did not wait for the gate"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    // The second click of a double click is no press.
    wait(&mut rt, 0.6);
    hit(&mut rt, "Read test vault");
    assert_eq!(calls.ops(), [Op::CallosumSharingSet]);
    calls.expect(0, Op::CallosumSharingSet, br#"{"method":"callosum.sharing_set","params":{"enabled":true,"fingerprint":"cccccccccccccccccccccccccccccccc","module":"vault-test","share":"testing"}}"#);
    for (needs_review, words, enabled) in
        [(true, "Review", true), (false, "Read test vault", false)]
    {
        rt.update(|s, _| {
            let share = &mut s.data.computers.inventory.as_mut().unwrap().devices[0]
                .shares
                .as_mut()
                .unwrap()[0];
            share.enabled = true;
            share.needs_review = needs_review;
        });
        wait(&mut rt, 0.6);
        hit(&mut rt, words);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&calls.0.borrow().last().unwrap().1)
                .unwrap()["params"]["enabled"],
            enabled
        );
    }
    assert_eq!(calls.ops(), [Op::CallosumSharingSet; 3]);
}

/// A switch the person's confirmation is missing for says why in Callosum's
/// own sentence, once and with nothing beside it; an older Callosum's refusal
/// keeps the app's words. Neither is sent again.
#[test]
fn a_switch_without_a_confirmation_shows_why_once() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/computer-pairing-ops-v12/cases.json"
    ))
    .unwrap();
    let recorded = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "sharing_refused")
        .unwrap()["error"]
        .clone();
    let older = json!({
        "code": "fed_operator_confirmation_refused",
        "message": "operator confirmation declined or unavailable; sharing unchanged",
    });
    let sentence = "You declined. Sharing is unchanged.";
    let today = "Not turned on: the prompt was declined or could not be shown. Nothing changed.";
    for (error, shown, not_shown) in [(recorded, sentence, today), (older, today, sentence)] {
        let calls = CallsSeen::default();
        let mut rt = window(&calls, move |op| match op {
            Op::CallosumSharingSet => Some(Err(CallError::Module(
                serde_json::from_value(error.clone()).unwrap(),
            ))),
            _ => answer(op),
        });
        hit(&mut rt, "Read test vault");
        let drawn = |words: &str| {
            rt.elements()
                .iter()
                .filter(|el| !el.exiting && el.text.as_deref() == Some(words))
                .count()
        };
        assert_eq!((drawn(shown), drawn(not_shown)), (1, 0), "{shown}");
        wait(&mut rt, 1.);
        assert_eq!(calls.ops(), [Op::CallosumSharingSet]);
    }
}

/// A PIN or a password can be typed into this window by mistake, when the one
/// that asked for it has just closed. With a row open that must not take one
/// of its rights away.
#[test]
fn typed_digits_change_no_right_of_the_open_computer() {
    let calls = CallsSeen::default();
    let mut rt = closed_window(&calls, answer);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(offered(&rt, "Read test vault").is_some());
    assert!(top_of(&rt, "Add phones").is_some());
    crate::gate::take_attempted();
    for digit in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"] {
        key(&mut rt, digit);
        assert!(crate::gate::take_attempted().is_empty(), "{digit}");
    }
    assert!(calls.ops().is_empty());
}

#[test]
fn closing_the_chooser_row_puts_away_the_unsent_choice() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    hit(&mut rt, "Add a phone or app to Test workshop");
    assert!(labelled(&rt, "Add Spare handset to Test workshop").is_some());
    press(&mut rt, Key::Left);
    assert!(labelled(&rt, "Add Spare handset to Test workshop").is_none());
    assert!(rt.state.panes.computers.adding.is_none());
    press(&mut rt, Key::Enter);
    assert!(labelled(&rt, "Add Spare handset to Test workshop").is_none());
    assert_eq!(calls.ops(), [Op::CallosumRemotePairingCandidatesRead]);
}

#[test]
fn remote_pairing_pointer_controls_return_to_the_pane_without_a_ring() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    let pane = pane_key(pane_id(&rt));
    let now = rt.state.model.now;
    watch(&mut rt, &calls, vec![code(ATTEMPT, "019 872", now)], false);
    for control in [
        "Add a phone or app to Test workshop",
        "Add Test app to Test workshop",
        "Cancel",
    ] {
        hit(&mut rt, control);
        let focused = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(&pane) && el.focused)
            .unwrap_or_else(|| panic!("{control} did not focus the pane"));
        assert!(
            !focused.focus_visible,
            "{control} ringed the Computers pane"
        );
    }
}

#[test]
fn picking_an_app_opens_one_attempt_and_shows_its_code() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    let now = rt.state.model.now;
    watch(&mut rt, &calls, vec![code(ATTEMPT, "019 872", now)], false);
    hit(&mut rt, "Add a phone or app to Test workshop");
    calls.expect(0, Op::CallosumRemotePairingCandidatesRead, LIST);
    assert!(labelled(&rt, "Add Spare handset to Test workshop").is_some());
    assert!(top_of(&rt, "Desktop app · Linux · eeeeeeee").is_some());
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(
        calls.ops(),
        [
            Op::CallosumRemotePairingCandidatesRead,
            Op::CallosumRemotePairingOpen,
            Op::CallosumRemotePairingWatch
        ]
    );
    calls.expect(1, Op::CallosumRemotePairingOpen, OPEN);
    calls.expect(2, Op::CallosumRemotePairingWatch, WATCH);
    assert!(top_of(&rt, "Check that Test app shows the same code.").is_some());
    assert!(top_of(&rt, "019 872").is_some());
}

#[test]
fn pairing_matches_on_two_presses_but_decline_and_cancel_each_send_once() {
    for (action, op, body) in [
        ("match", Op::CallosumRemotePairingConfirm, &br#"{"method":"callosum.remote_pairing_confirm","params":{"attempt_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","decision":"confirm"}}"#[..]),
        ("decline", Op::CallosumRemotePairingConfirm, &br#"{"method":"callosum.remote_pairing_confirm","params":{"attempt_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","decision":"decline"}}"#[..]),
        ("cancel", Op::CallosumRemotePairingCancel, &br#"{"method":"callosum.remote_pairing_cancel","params":{"attempt_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}"#[..]),
    ] {
        let calls = CallsSeen::default();
        let mut rt = window(&calls, move |which| if which == op { None } else { answer(which) });
        let now = rt.state.model.now;
        watch(&mut rt, &calls, vec![code(ATTEMPT, "019 872", now)], false);
        open_app(&mut rt);
        match action {
            "match" => {
                hit(&mut rt, "They match");
                assert_eq!(calls.ops().len(), 3, "one press confirmed the codes");
                assert!(labelled(&rt, "Press again: they match").is_some());
                key(&mut rt, "m");
                assert!(top_of(&rt, "Verify it\u{2019}s you if this computer asks.").is_some());
                assert_eq!(calls.0.borrow()[3].2, Some(SYSTEM_DEADLINE));
            }
            "decline" => hit(&mut rt, "They don’t match"),
            "cancel" => key(&mut rt, "c"),
            _ => unreachable!(),
        }
        assert_eq!(calls.ops().len(), 4);
        calls.expect(3, op, body);
    }
}

/// The first window's poll looks at the readied button of every window. The
/// clock of a window opened later is far behind its own, and the button must
/// stay readied there for the second press.
#[test]
fn they_match_stays_readied_in_a_window_opened_later() {
    let (mut rt, b) = two_windows();
    let calls = CallsSeen::default();
    let seen = calls.clone();
    rt.update(move |s, _| {
        readings(s);
        s.computer_call = Some(seen.calls(|op| match op {
            Op::CallosumRemotePairingConfirm => None,
            op => answer(op),
        }));
    });
    let now = rt.state.model.now;
    watch(&mut rt, &calls, vec![code(ATTEMPT, "019 872", now)], false);
    rt.frame(30.);
    in_window(&mut rt, &b, |s, tx| {
        s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx);
    });
    let panes = rt.state.view_of(Some(b.as_str())).root.panes();
    let (pane, _) = panes
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("the second window shows Computers");
    rt.with_window(&b, |window| {
        window.window_focus(true);
        // Coming to the front starts the gate's wait over, so this is after.
        window.update(move |s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
            tx.focus(pane_key(pane), false);
        });
        settle(window, 4);
        press(window, Key::Down);
        press(window, Key::Right);
        open_app(window);
        // By key, so that it doesn't matter where in this window the button is.
        assert!(offered(window, "They match").is_some(), "no code came");
        key(window, "m");
        settle(window, 1);
        let armed = window.state.panes.computers.match_armed;
        assert!(
            labelled(window, "Press again: they match").is_some(),
            "one press readies it; readied until {armed:?}"
        );
    })
    .expect("the second window is open");

    // The first window's poll.
    settle(&mut rt, 3);
    rt.with_window(&b, |window| {
        settle(window, 1);
        assert!(
            labelled(window, "Press again: they match").is_some(),
            "the first window let it go"
        );
        key(window, "m");
    })
    .expect("the second window is open");
    let ops = calls.ops();
    let confirms = ops
        .iter()
        .filter(|op| **op == Op::CallosumRemotePairingConfirm);
    assert_eq!(confirms.count(), 1, "the second press confirms: {ops:?}");
}

#[test]
fn a_lost_open_is_never_resent_and_check_again_only_watches() {
    let mut first_open = true;
    let calls = CallsSeen::default();
    let mut rt = window(&calls, move |op| {
        if op == Op::CallosumRemotePairingOpen && std::mem::take(&mut first_open) {
            Some(Err(CallError::OutcomeUnknown("lost reply".into())))
        } else {
            answer(op)
        }
    });
    watch(&mut rt, &calls, vec![], true);
    open_app(&mut rt);
    wait(&mut rt, 1.1);
    assert_eq!(
        calls.ops(),
        [
            Op::CallosumRemotePairingCandidatesRead,
            Op::CallosumRemotePairingOpen
        ],
        "the lost reply caused a resend"
    );
    assert!(
        top_of(
            &rt,
            "No answer came back from Test workshop. Adding may have started."
        )
        .is_some()
    );
    hit(&mut rt, "Check again");
    assert_eq!(
        calls.ops(),
        [
            Op::CallosumRemotePairingCandidatesRead,
            Op::CallosumRemotePairingOpen,
            Op::CallosumRemotePairingWatch
        ]
    );
    calls.expect(2, Op::CallosumRemotePairingWatch, WATCH);
    hit(&mut rt, "Done");
    assert!(labelled(&rt, "Check again").is_none());
}

#[test]
fn check_again_after_a_lost_open_cannot_adopt_an_unbound_code() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |op| {
        if op == Op::CallosumRemotePairingOpen {
            Some(Err(CallError::OutcomeUnknown("lost reply".into())))
        } else {
            answer(op)
        }
    });
    let now = rt.state.model.now;
    watch(&mut rt, &calls, vec![code(OTHER, "786 091", now)], false);
    open_app(&mut rt);
    hit(&mut rt, "Check again");
    assert_eq!(calls.ops().last(), Some(&Op::CallosumRemotePairingWatch));
    assert!(
        top_of(&rt, "786 091").is_none(),
        "the card showed an unbound code"
    );
    assert!(rt.state.data.remote_pairing.attempt_id.is_none());
    for label in ["They match", "They don’t match", "Cancel"] {
        assert!(labelled(&rt, label).is_none());
    }
    key(&mut rt, "m");
    key(&mut rt, "m");
    key(&mut rt, "n");
    key(&mut rt, "c");
    assert_eq!(calls.ops().len(), 3);
    assert!(labelled(&rt, "Check again").is_some());
    assert!(labelled(&rt, "Done").is_some());
}

#[test]
fn check_again_with_a_known_id_ignores_other_attempts() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    rt.update(|s, tx| {
        s.show_view_keyed("Focus");
        s.set_shown_root(alfonso_core::views::Node::pane(1, Component::Computers));
        let pane = s
            .shown_panes(tx.window_key())
            .into_iter()
            .find(|(_, kind)| *kind == Component::Computers)
            .unwrap()
            .0;
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    let failed = serde_json::to_vec(
        &json!({"state":"failed", "attempt_id":ATTEMPT, "reason":"fed_target_unavailable"}),
    )
    .unwrap();
    watch(&mut rt, &calls, vec![failed], true);
    open_app(&mut rt);
    assert!(!rt.state.data.remote_pairing.watching());
    assert_eq!(
        rt.state.data.remote_pairing.attempt_id.as_deref(),
        Some(ATTEMPT)
    );
    let now = rt.state.model.now;
    watch(&mut rt, &calls, vec![code(OTHER, "786 091", now)], false);
    key(&mut rt, "r");
    settle(&mut rt, 2);
    assert_eq!(
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::CallosumRemotePairingWatch)
            .count(),
        2,
        "the Computers pane must take r for Check again before Replace does"
    );
    assert!(top_of(&rt, "786 091").is_none());
    assert_eq!(
        rt.state.data.remote_pairing.attempt_id.as_deref(),
        Some(ATTEMPT)
    );
    assert!(
        top_of(
            &rt,
            "Test workshop isn’t connected for this right now. Nothing was added."
        )
        .is_some()
    );
}

fn pointer_down(rt: &mut Runtime<App>, label: &str) -> (f32, f32) {
    let [x, y, w, h] = offered(rt, label).unwrap_or_else(|| panic!("missing hold {label}"));
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    (x, y)
}

fn pointer_up(rt: &mut Runtime<App>, (x, y): (f32, f32)) {
    rt.pointer_up(x, y);
    rt.frame(0.);
}

fn switch_named(rt: &Runtime<App>, label: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| !el.exiting && el.role == "switch" && el.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing switch {label}"))
}

#[test]
fn computers_each_on_switch_takes_one_press_by_pointer_space_or_return() {
    for (index, label, expected) in [
        (0, "Read test vault", Op::CallosumSharingSet),
        (1, "Add phones", Op::CallosumRemotePairingPermissionSet),
        (
            2,
            "Add desktop apps",
            Op::CallosumRemotePairingPermissionSet,
        ),
    ] {
        for by_key in [None, Some(Key::Text(" ".into())), Some(Key::Enter)] {
            let calls = CallsSeen::default();
            let mut rt = window(&calls, |_| None);
            rt.update(|s, _| {
                let device = &mut s.data.computers.inventory.as_mut().unwrap().devices[0];
                device.shares.as_mut().unwrap()[0].enabled = true;
                device
                    .remote_pairing
                    .as_mut()
                    .unwrap()
                    .confirm_classes
                    .push("phone".into());
            });
            settle(&mut rt, 2);
            let before = switch_named(&rt, label);
            assert_eq!(before.fill, rt.state.palette.ink);
            if let Some(key) = by_key {
                for _ in 0..=index {
                    press(&mut rt, Key::Tab);
                }
                assert!(
                    switch_named(&rt, label).focused,
                    "Tab did not reach {label}"
                );
                press(&mut rt, key);
            } else {
                hit(&mut rt, label);
            }
            assert_eq!(calls.ops(), [expected]);
            let after = switch_named(&rt, label);
            assert_eq!(after.rect, before.rect);
            assert_eq!(
                after.fill, rt.state.palette.ink,
                "the service has not confirmed off"
            );
            assert!(after.disabled);
        }
    }
}

#[test]
fn computers_hold_button_goes_back_on_escape_an_outside_press_and_release() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |_| None);
    let label = "Add phones";
    let hold = "Hold to turn on";
    let assert_off = |rt: &Runtime<App>| {
        assert_eq!(switch_named(rt, label).fill, rt.state.palette.control_rule);
        assert!(offered(rt, hold).is_none());
        assert!(calls.ops().is_empty());
    };
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    assert!(switch_named(&rt, label).focused);
    press(&mut rt, Key::Enter);
    assert!(offered(&rt, hold).is_some());
    press(&mut rt, Key::Escape);
    assert_off(&rt);

    hit(&mut rt, label);
    assert!(offered(&rt, hold).is_some());
    let y = top_of(&rt, "COMPUTERS").unwrap();
    click(&mut rt, [400., y, 4., 4.]);
    settle(&mut rt, 2);
    assert_off(&rt);

    hit(&mut rt, label);
    let at = pointer_down(&mut rt, hold);
    assert!(rt.state.windows.first().holds.is_holding());
    pointer_up(&mut rt, at);
    settle(&mut rt, 2);
    assert_off(&rt);
}

#[test]
fn computers_an_off_desktop_app_switch_needs_a_full_keyboard_hold() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |_| None);
    rt.update(|s, _| {
        s.data.computers.inventory.as_mut().unwrap().devices[0]
            .remote_pairing
            .as_mut()
            .unwrap()
            .confirm_classes
            .clear();
    });
    settle(&mut rt, 2);
    for _ in 0..3 {
        press(&mut rt, Key::Tab);
    }
    assert!(switch_named(&rt, "Add desktop apps").focused);
    press(&mut rt, Key::Text(" ".into()));
    assert!(offered(&rt, "Hold to turn on: Add desktop apps").is_some());
    assert!(calls.ops().is_empty());
    let key = |rt: &mut Runtime<App>, pressed| {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Space,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Text(" ".into()),
                mods: Mods::default(),
            },
            Some(' '),
        );
        rt.frame(0.);
    };
    key(&mut rt, true);
    assert!(rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 1.65);
    assert_eq!(calls.ops(), [Op::CallosumRemotePairingPermissionSet]);
    key(&mut rt, false);
    assert_eq!(
        switch_named(&rt, "Add desktop apps").fill,
        rt.state.palette.control_rule
    );
}

fn physical(rt: &mut Runtime<App>, letter: char, pressed: bool, repeat: bool) {
    let code = match letter {
        ' ' => PhysicalKeyCode::Space,
        'v' => PhysicalKeyCode::KeyV,
        _ => unreachable!(),
    };
    rt.physical_key_input(
        PhysicalInput::Key {
            key: code,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed,
            repeat,
        },
        KeyEvent {
            key: Key::Text(letter.to_string()),
            mods: Mods::default(),
        },
        Some(letter),
    );
    rt.frame(0.);
}

#[test]
fn permission_on_needs_a_full_physical_hold_and_shows_the_system_prompt_wait() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |_| None);
    let label = "Hold to turn on";
    // A click on the held button is no hold, and puts the switch back.
    hit(&mut rt, "Add phones");
    hit(&mut rt, label);
    // The first press of the space bar only offers the hold.
    physical(&mut rt, ' ', true, false);
    physical(&mut rt, ' ', false, false);
    assert!(offered(&rt, label).is_some());
    physical(&mut rt, ' ', true, true);
    assert!(!rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 3.1);
    assert!(
        calls.ops().is_empty(),
        "a press, tap or key repeat sent a permission"
    );
    physical(&mut rt, ' ', true, false);
    assert!(rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 0.7);
    physical(&mut rt, ' ', true, true);
    physical(&mut rt, ' ', false, false);
    wait(&mut rt, 3.1);
    assert!(calls.ops().is_empty(), "a released hold sent a permission");
    hit(&mut rt, "Add phones");
    let at = pointer_down(&mut rt, label);
    assert!(rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 1.49);
    assert!(calls.ops().is_empty(), "a hold sent before 1.5 seconds");
    assert!(top_of(&rt, "Keep holding…").is_some());
    wait(&mut rt, 0.15);
    assert_eq!(calls.ops(), [Op::CallosumRemotePairingPermissionSet]);
    calls.expect(0, Op::CallosumRemotePairingPermissionSet, br#"{"method":"callosum.remote_pairing_permission_set","params":{"app":true,"fingerprint":"cccccccccccccccccccccccccccccccc","phone":true}}"#);
    assert_eq!(calls.0.borrow()[0].2, Some(SYSTEM_DEADLINE));
    let phone = switch_named(&rt, "Add phones");
    assert!(phone.disabled);
    assert_eq!(phone.fill, rt.state.palette.control_rule);
    assert!(top_of(&rt, "Verify it\u{2019}s you if this computer asks.").is_some());
    pointer_up(&mut rt, at);
    assert_eq!(calls.ops().len(), 1);
}

#[test]
fn permission_off_needs_one_press_and_keeps_the_other_class() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    hit(&mut rt, "Add desktop apps");
    assert_eq!(calls.ops(), [Op::CallosumRemotePairingPermissionSet]);
    calls.expect(0, Op::CallosumRemotePairingPermissionSet, br#"{"method":"callosum.remote_pairing_permission_set","params":{"app":false,"fingerprint":"cccccccccccccccccccccccccccccccc","phone":false}}"#);
    assert!(!rt.state.windows.first().holds.is_holding());
}

#[test]
fn vault_access_requires_the_full_hold_by_pointer_and_v() {
    for by_key in [false, true] {
        let calls = CallsSeen::default();
        let mut rt = window(&calls, |_| None);
        let at = if by_key {
            press(&mut rt, Key::End);
            physical(&mut rt, 'v', true, false);
            None
        } else {
            Some(pointer_down(&mut rt, "Hold to allow vault use"))
        };
        assert!(rt.state.windows.first().holds.is_holding());
        wait(&mut rt, 1.49);
        assert!(calls.ops().is_empty());
        wait(&mut rt, 0.15);
        assert_eq!(calls.ops(), [Op::CallosumVaultHoldClear]);
        calls.expect(0, Op::CallosumVaultHoldClear, br#"{"method":"callosum.vault_hold_clear","params":{"clear":true,"fingerprint":"ffffffffffffffffffffffffffffffff"}}"#);
        assert_eq!(calls.0.borrow()[0].2, Some(SYSTEM_DEADLINE));
        assert!(top_of(&rt, "Verify it\u{2019}s you if this computer asks.").is_some());
        if let Some(at) = at {
            pointer_up(&mut rt, at);
        } else {
            physical(&mut rt, 'v', false, false);
        }
        assert_eq!(calls.ops().len(), 1);
    }
}

#[test]
fn refusal_and_hourly_limit_show_on_their_card_and_never_resend() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |op| match op {
        Op::CallosumRemotePairingPermissionSet => Some(Err(CallError::Module(
            serde_json::from_value(json!({
                "code":"fed_operator_confirmation_refused", "message":"refused", "retryable":false,
            }))
            .unwrap(),
        ))),
        _ => answer(op),
    });
    hit(&mut rt, "Add desktop apps");
    assert!(
        top_of(
            &rt,
            "Not changed: verifying it\u{2019}s you didn\u{2019}t complete."
        )
        .is_some()
    );
    let failed = serde_json::to_vec(&json!({"state":"failed", "attempt_id":ATTEMPT, "reason":"fed_pairing_busy", "retry_after_s":1800})).unwrap();
    watch(&mut rt, &calls, vec![failed], true);
    open_app(&mut rt);
    assert!(
        top_of(
            &rt,
            "Test workshop has had too many pairing attempts this hour. Try again in 30 min."
        )
        .is_some()
    );
    wait(&mut rt, 1.0);
    assert_eq!(
        calls.ops(),
        [
            Op::CallosumRemotePairingPermissionSet,
            Op::CallosumRemotePairingCandidatesRead,
            Op::CallosumRemotePairingOpen,
            Op::CallosumRemotePairingWatch
        ]
    );
}

#[test]
fn a_scripted_window_sends_nothing_and_never_starts_a_hold() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    hit(&mut rt, "Unpair Test workshop");
    assert!(offered(&rt, "Press again to unpair").is_none());
    for key_name in ["u", "u", "1", "3"] {
        key(&mut rt, key_name);
    }
    hit(&mut rt, "Read test vault");
    hit(&mut rt, "Add desktop apps");
    hit(&mut rt, "Add phones");
    let at = pointer_down(&mut rt, "Hold to turn on");
    assert!(!rt.state.windows.first().holds.is_holding());
    wait(&mut rt, 3.1);
    pointer_up(&mut rt, at);
    physical(&mut rt, ' ', true, false);
    assert!(!rt.state.windows.first().holds.is_holding());
    physical(&mut rt, ' ', false, false);
    press(&mut rt, Key::End);
    physical(&mut rt, 'v', true, false);
    assert!(!rt.state.windows.first().holds.is_holding());
    physical(&mut rt, 'v', false, false);
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Down);
    open_app(&mut rt);
    assert_eq!(calls.ops(), [Op::CallosumRemotePairingCandidatesRead]);
}

use crate::screen_tests::rect_of;

/// A watch notice replacing the devices, as the live devices watch lands one.
fn devices_now(s: &mut App, devices: Vec<Device>) {
    use alfonso_core::wire::computers::DeviceEvent;
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(Inventory {
            fingerprint: Some("11111111111111111111111111111111".into()),
            name: Some("Test station".into()),
            devices,
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        }));
}

/// A read of the paired computers landing with `computers`, as
/// (fingerprint, name).
fn computers_now(s: &mut App, computers: &[(&str, &str)]) {
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: computers
                .iter()
                .map(|(fingerprint, name)| Candidate {
                    fingerprint: (*fingerprint).into(),
                    name: (*name).into(),
                    platform: "linux".into(),
                    state: "paired".into(),
                    online: None,
                    last_seen_ms: None,
                })
                .collect(),
        },
        vec![],
    )));
}

/// The devices the window starts with, as `readings` sets them.
fn devices_at_start(rt: &Runtime<App>) -> Vec<Device> {
    rt.state
        .data
        .computers
        .inventory
        .as_ref()
        .unwrap()
        .devices
        .clone()
}

/// Draws the window at rest, applies `change` as a notice lands, and checks
/// the frame after it built the Computers pane again: a kept pane's controls
/// act on what the pane shows after the change only because the change
/// builds it again.
fn change_under(rt: &mut Runtime<App>, change: impl FnOnce(&mut App)) {
    use crate::screen_tests::pane_cells::{after_change, assert_kept};
    assert_kept(rt);
    let pane = pane_id(rt);
    let built = after_change(rt, change);
    assert!(
        built.contains(&pane),
        "the change did not build the Computers pane again: {built:?}"
    );
    crate::gate::take_authorized();
}

/// The requests that went out, and the operations the gate passed as
/// (operation target, operation choice).
type Out = (Vec<(Op, Vec<u8>)>, Vec<(String, String)>);

/// What went out after the change, with the operation the gate passed for
/// each.
fn sent_after(calls: &CallsSeen, from: usize) -> Out {
    let sent = calls.0.borrow()[from..]
        .iter()
        .map(|(op, body, _)| (*op, body.clone()))
        .collect();
    let passed = crate::gate::take_authorized()
        .into_iter()
        .map(|operation| (operation.target, operation.choice))
        .collect();
    (sent, passed)
}

#[test]
fn unpair_after_the_computer_under_it_changed_requires_opening_and_arming_the_new_row() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    let pane = pane_id(&rt);
    let button = rect_of(&rt, &format!("computers-{pane}-unpair-{COMPUTER}")).unwrap();
    click(&mut rt, button);
    assert!(labelled(&rt, "Press again to unpair").is_some());
    let mut devices = devices_at_start(&rt);
    devices[0].fingerprint = OTHER.into();
    devices[0].name = Some("Test bench".into());
    change_under(&mut rt, |s| {
        computers_now(s, &[(OTHER, "Test bench")]);
        devices_now(s, devices);
    });
    assert!(
        rect_of(&rt, &format!("computers-{pane}-unpair-{OTHER}")).is_none(),
        "the replacement row must not inherit the old row's disclosure"
    );
    let from = calls.0.borrow().len();
    click(&mut rt, button);
    assert_eq!(calls.0.borrow().len(), from, "the vanished button acted");
    let replacement = rect_of(&rt, &format!("computers-{pane}-computer-{OTHER}"))
        .expect("the replacement computer");
    assert_ne!(
        rt.state.windows.first().panes.computers.open(pane),
        Some(OTHER)
    );
    click(&mut rt, replacement);
    let button = rect_of(&rt, &format!("computers-{pane}-unpair-{OTHER}")).unwrap();
    click(&mut rt, button);
    assert!(
        calls.0.borrow().len() == from,
        "a press after the change sent at once"
    );
    // Away from the first click, so it is a press and not the second click
    // of a double click.
    click(&mut rt, [button[0] + 10., button[1], button[2], button[3]]);
    let (sent, passed) = sent_after(&calls, from);
    assert_eq!(
        sent,
        [(
            Op::CallosumUnpair,
            format!(r#"{{"method":"callosum.unpair","params":{{"fingerprint":"{OTHER}"}}}}"#)
                .into_bytes()
        )]
    );
    assert_eq!(passed, [(OTHER.to_string(), "unpair".to_string())]);
}

#[test]
fn unpair_readied_for_a_computer_that_left_sends_nothing() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    let pane = pane_id(&rt);
    let button = rect_of(&rt, &format!("computers-{pane}-unpair-{COMPUTER}")).unwrap();
    click(&mut rt, button);
    let mut devices = devices_at_start(&rt);
    devices.remove(0);
    change_under(&mut rt, |s| {
        computers_now(s, &[]);
        devices_now(s, devices);
    });
    assert!(rect_of(&rt, &format!("computers-{pane}-unpair-{COMPUTER}")).is_none());
    let from = calls.0.borrow().len();
    click(&mut rt, button);
    assert_eq!(sent_after(&calls, from), (vec![], vec![]));
}

#[test]
fn a_sharing_switch_after_the_share_turned_on_turns_it_off() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, answer);
    let button = offered(&rt, "Read test vault").expect("the share is off");
    let mut devices = devices_at_start(&rt);
    devices[0].shares.as_mut().unwrap()[0].enabled = true;
    change_under(&mut rt, |s| devices_now(s, devices));
    let from = calls.0.borrow().len();
    click(&mut rt, button);
    let (sent, passed) = sent_after(&calls, from);
    assert_eq!(
        sent,
        [(
            Op::CallosumSharingSet,
            br#"{"method":"callosum.sharing_set","params":{"enabled":false,"fingerprint":"cccccccccccccccccccccccccccccccc","module":"vault-test","share":"testing"}}"#.to_vec()
        )]
    );
    assert_eq!(
        passed,
        [(format!("{COMPUTER}/vault-test/testing"), "off".to_string())]
    );
}

#[test]
fn permission_switches_after_the_classes_changed_act_on_the_switch_shown() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |_| None);
    let pane = pane_id(&rt);
    let phone = rect_of(&rt, &format!("computers-{pane}-permit-{COMPUTER}-Phone")).unwrap();
    let app = rect_of(
        &rt,
        &format!("computers-{pane}-permit-{COMPUTER}-Desktop app"),
    )
    .unwrap();
    assert_eq!(
        switch_named(&rt, "Add desktop apps").fill,
        rt.state.palette.ink
    );
    // Phones may now add devices here and apps may not.
    let mut devices = devices_at_start(&rt);
    devices[0].remote_pairing.as_mut().unwrap().confirm_classes = vec!["phone".into()];
    change_under(&mut rt, |s| devices_now(s, devices));
    let from = calls.0.borrow().len();
    // The app switch is now off. The same click only reveals its hold button.
    click(&mut rt, app);
    assert_eq!(sent_after(&calls, from), (vec![], vec![]));
    assert!(offered(&rt, "Hold to turn on").is_some());
    rt.frame(1.);
    // The phone switch was a hold; it turns off with one press now.
    click(&mut rt, phone);
    let (sent, passed) = sent_after(&calls, from);
    assert_eq!(
        sent,
        [(
            Op::CallosumRemotePairingPermissionSet,
            br#"{"method":"callosum.remote_pairing_permission_set","params":{"app":false,"fingerprint":"cccccccccccccccccccccccccccccccc","phone":false}}"#.to_vec()
        )]
    );
    assert_eq!(passed, [(format!("{COMPUTER}/Phone"), "off".to_string())]);
}

#[test]
fn a_permission_hold_after_the_classes_changed_turns_on_the_class_shown() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |_| None);
    let pane = pane_id(&rt);
    let app = rect_of(
        &rt,
        &format!("computers-{pane}-permit-{COMPUTER}-Desktop app"),
    )
    .unwrap();
    // Neither class may add devices any more.
    let mut devices = devices_at_start(&rt);
    devices[0].remote_pairing.as_mut().unwrap().confirm_classes = vec![];
    change_under(&mut rt, |s| devices_now(s, devices));
    let from = calls.0.borrow().len();
    click(&mut rt, app);
    let at = pointer_down(&mut rt, "Hold to turn on");
    wait(&mut rt, 3.15);
    pointer_up(&mut rt, at);
    let (sent, passed) = sent_after(&calls, from);
    assert_eq!(
        sent,
        [(
            Op::CallosumRemotePairingPermissionSet,
            br#"{"method":"callosum.remote_pairing_permission_set","params":{"app":true,"fingerprint":"cccccccccccccccccccccccccccccccc","phone":false}}"#.to_vec()
        )]
    );
    assert_eq!(
        passed,
        [(format!("{COMPUTER}/Desktop app"), "on".to_string())]
    );
}

#[test]
fn a_vault_hold_after_the_phone_under_it_changed_clears_the_phone_shown() {
    let calls = CallsSeen::default();
    let mut rt = window(&calls, |_| None);
    let at = offered(&rt, "Hold to allow vault use").unwrap();
    let mut devices = devices_at_start(&rt);
    devices[1].fingerprint = APP.into();
    devices[1].name = Some("Spare handset".into());
    change_under(&mut rt, |s| devices_now(s, devices));
    let from = calls.0.borrow().len();
    let (x, y) = (at[0] + at[2] / 2., at[1] + at[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    wait(&mut rt, 3.15);
    pointer_up(&mut rt, (x, y));
    let (sent, passed) = sent_after(&calls, from);
    assert_eq!(
        sent,
        [(
            Op::CallosumVaultHoldClear,
            format!(r#"{{"method":"callosum.vault_hold_clear","params":{{"clear":true,"fingerprint":"{APP}"}}}}"#)
                .into_bytes()
        )]
    );
    assert_eq!(passed, [(APP.to_string(), "allow".to_string())]);
}

/// Unpair readies itself with the first press. At a screen reader's second
/// one the computer asks the person, and the press after that unpairs.
#[test]
fn a_screen_readers_unpair_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first, key_of};
    let calls = std::cell::RefCell::new(CallsSeen::default());
    asks_first(
        &mut || {
            let fresh = CallsSeen::default();
            let rt = window(&fresh, answer);
            *calls.borrow_mut() = fresh;
            rt
        },
        &Control {
            key: &|rt| key_of(rt, "Unpair Test workshop"),
            readies: true,
            question: "Unpair Test workshop",
            sent: &|_| {
                let ops = calls.borrow().ops();
                ops.iter().filter(|op| **op == Op::CallosumUnpair).count()
            },
        },
    );
}
