//! Removing a computer from the account, driven through a window: opening
//! the question, where the keyboard starts, and what each press asks the
//! gate for. Nothing is sent yet, so the steps after a press are put in by
//! hand, as Connected Devices' answers will be.

use alfonso_core::account_login::Secret;
use alfonso_core::gate::{Gate, Operation};
use alfonso_core::wire::computers::{DeviceEvent, inventory, list_reply};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::*;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
use crate::state::FIRST;

const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";
const OLD: &str = "dddddddddddddddddddddddddddddddd";
const PHONE: &str = "ffffffffffffffffffffffffffffffff";
const HERE: &str = "11111111111111111111111111111111";
const QUESTION: &str = "Remove Laptop from your account?";
const CONTINUE: &str = "Continue in your browser";

/// A settled window with this computer, Laptop, which is paired and added
/// Casey's phone, and a computer the account has removed. Laptop's row is
/// open and the list has the keyboard.
fn window() -> Runtime<App> {
    let mut rt = window_of((1220., 1100.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        let row = |id: &str, name: &str, state: &str| {
            json!({ "fingerprint": id, "name": name, "platform": "macos", "state": state })
        };
        let list = json!({ "registry": "synced", "devices": [
            row(LAPTOP, "Laptop", "paired"), row(OLD, "Old", "unavailable"),
        ]});
        let bytes = serde_json::to_vec(&list).unwrap();
        s.data.computers.apply_read(list_reply(&bytes));
        let device = |id: &str, class: &str, name: &str| {
            json!({
                "fingerprint": id, "device_class": class, "name": name,
                "platform": "ios", "trust": "verified", "tunnel": "dormant",
            })
        };
        let mut laptop = device(LAPTOP, "computer", "Laptop");
        laptop["remote_pairing"] = json!({
            "confirm_classes": ["phone"], "confirmed_devices": [PHONE],
        });
        let devices = json!({
            "self": { "fingerprint": HERE, "account_name": "Studio" },
            "devices": [laptop, device(PHONE, "phone", "Casey's phone")],
        });
        let bytes = serde_json::to_vec(&devices).unwrap();
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory(&bytes).unwrap().0));
        // A press here must reach no service.
        s.computer_call = Some(Box::new(|op, _, _| panic!("{op:?} was sent")));
    });
    rt.window_focus(true);
    let pane = pane_of(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 4);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    rt
}

fn pane_of(rt: &Runtime<App>) -> u64 {
    let root = &rt.state.view_of(FIRST).root;
    root.panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .unwrap()
        .0
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn letter(rt: &mut Runtime<App>, key: &str) {
    press(rt, Key::Text(key.into()));
}

/// Clicks, long enough after the last click to be its own.
fn hit(rt: &mut Runtime<App>, label: &str) {
    pass(rt);
    let at = labelled(rt, label).unwrap_or_else(|| panic!("missing {label}"));
    click(rt, at);
    settle(rt, 2);
}

fn pass(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 0.6);
    rt.frame(0.6);
    settle(rt, 1);
}

/// Whether a screen reader is told `label` anywhere, on a control or not.
fn told(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| el.label.as_deref() == Some(label) && !el.exiting)
}

/// The key of the control that has the keyboard.
fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements().into_iter().find(|el| el.focused)?.key
}

fn dialog(rt: &Runtime<App>) -> Option<&Opened> {
    opened(&rt.state, rt.state.windows.first_id())
}

fn stands(rt: &Runtime<App>) -> Option<&State> {
    state(&rt.state, LAPTOP)
}

/// Puts Laptop's removal at `next`, as the answer to its request will.
fn answer(rt: &mut Runtime<App>, next: State) {
    rt.update(|s, _| {
        let held = &mut s.panes.computers.removals[0].removal;
        held.id = Some("removal-1".into());
        held.state = next;
    });
    settle(rt, 3);
}

fn sign_in_step() -> State {
    State::SignIn {
        phrase: Secret::new("K7QF-2MXD-R9TW"),
        until_ms: 1_798_123_800_000,
    }
}

fn started(way: &str) -> Vec<Operation> {
    vec![Operation {
        kind: "callosum.account_removal_start",
        target: LAPTOP.into(),
        choice: way.into(),
    }]
}

#[test]
fn the_button_and_its_key_open_the_question_with_the_keyboard_on_cancel() {
    let mut rt = window();
    hit(&mut rt, rules::REMOVE);
    assert!(top_of(&rt, QUESTION).is_some());
    assert_eq!(focused(&rt).as_deref(), Some(CANCEL));
    // Return on Cancel asks for nothing.
    press(&mut rt, Key::Enter);
    assert!(dialog(&rt).is_none());
    letter(&mut rt, rules::KEY);
    assert!(top_of(&rt, QUESTION).is_some());
    assert_eq!(focused(&rt).as_deref(), Some(CANCEL));
    press(&mut rt, Key::Escape);
    assert!(dialog(&rt).is_none());
    assert!(stands(&rt).is_none());
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn one_press_on_continue_makes_one_gate_operation() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    let at = labelled(&rt, CONTINUE).unwrap();
    hit(&mut rt, CONTINUE);
    assert_eq!(crate::gate::take_authorized(), started("github"));
    assert_eq!(stands(&rt), Some(&State::Asking));
    assert!(top_of(&rt, "Asking the account service\u{2026}").is_some());
    // The second click of a double click lands where the button was.
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(crate::gate::take_attempted().len() <= 1);
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn the_way_picked_in_the_menu_is_the_way_the_gate_is_asked_for() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, "How you sign in, GitHub");
    hit(&mut rt, "a passkey");
    assert!(crate::gate::take_attempted().is_empty(), "picking asked");
    hit(&mut rt, CONTINUE);
    assert_eq!(crate::gate::take_authorized(), started("passkey"));
}

/// Each new page is a press and an operation of its own.
#[test]
fn start_over_asks_for_a_new_page() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    crate::gate::take_authorized();
    answer(&mut rt, sign_in_step());
    assert!(top_of(&rt, "K7QF-2MXD-R9TW").is_some());
    assert_eq!(focused(&rt).as_deref(), Some(SURFACE));
    hit(&mut rt, "Start over");
    assert_eq!(crate::gate::take_authorized(), started("github"));
    assert_eq!(stands(&rt), Some(&State::Asking));
}

#[test]
fn cancel_names_the_removal_and_its_end_closes_the_dialog() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    answer(&mut rt, sign_in_step());
    crate::gate::take_authorized();
    hit(&mut rt, "Cancel");
    let asked = crate::gate::take_authorized();
    assert_eq!(asked, [rules::cancel("removal-1")]);
    assert!(dialog(&rt).is_some(), "it closed before it was cancelled");
    answer(&mut rt, State::Refused(rules::Reason::Cancelled));
    assert!(dialog(&rt).is_none());
    assert!(stands(&rt).is_none());
}

/// Before the first answer there is no removal to name, so nothing goes out.
#[test]
fn cancel_before_the_answer_only_forgets() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    crate::gate::take_attempted();
    hit(&mut rt, "Cancel");
    assert!(dialog(&rt).is_none() && stands(&rt).is_none());
    assert!(crate::gate::take_attempted().is_empty());
}

/// Closing the dialog leaves the removal going, with the row's other
/// buttons off, and the row's button opens it again.
#[test]
fn a_closed_dialog_opens_again_from_the_row_while_the_removal_goes_on() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    answer(
        &mut rt,
        State::Approval {
            removes_at_ms: None,
        },
    );
    crate::gate::take_attempted();
    hit(&mut rt, "Close");
    assert!(dialog(&rt).is_none());
    assert!(told(
        &rt,
        "Laptop, macOS \u{b7} Being removed, waits for your yes"
    ));
    // Unpair still stands there, and neither its key nor a click presses it.
    assert!(told(&rt, "Unpair Laptop") && labelled(&rt, "Unpair Laptop").is_none());
    letter(&mut rt, "u");
    assert!(top_of(&rt, "Unpair Laptop?").is_none());
    hit(&mut rt, rules::SHOW);
    assert!(top_of(&rt, "Waiting for your yes").is_some());
    assert!(crate::gate::take_attempted().is_empty());
}

/// The end is said once. After it was read, the row asks anew.
#[test]
fn a_refusal_that_was_read_is_forgotten() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    press(&mut rt, Key::Escape);
    assert!(dialog(&rt).is_none());
    answer(&mut rt, State::Refused(rules::Reason::Declined));
    assert!(stands(&rt).is_some(), "it was forgotten before it was read");
    letter(&mut rt, rules::KEY);
    assert!(top_of(&rt, "You said no.").is_some());
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(stands(&rt).is_none());
    letter(&mut rt, rules::KEY);
    assert!(top_of(&rt, QUESTION).is_some());
}

/// An open dialog says that the removal goes on somewhere else; with it
/// closed, nothing does.
#[test]
fn a_removal_started_again_elsewhere_is_said_only_in_an_open_dialog() {
    let replaced = || State::Refused(rules::Reason::Replaced);
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    answer(&mut rt, replaced());
    let said = "This removal was started again somewhere else, for example in a terminal. \
                It goes on there.";
    assert!(top_of(&rt, said).is_some());
    hit(&mut rt, "Close");
    settle(&mut rt, 2);
    assert!(stands(&rt).is_none());
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    press(&mut rt, Key::Escape);
    answer(&mut rt, replaced());
    assert!(dialog(&rt).is_none() && stands(&rt).is_none());
}

#[test]
fn unpairs_question_leads_to_this_one() {
    let mut rt = window();
    letter(&mut rt, "u");
    assert!(top_of(&rt, "Unpair Laptop?").is_some());
    hit(&mut rt, rules::FROM_UNPAIR_SPOKEN);
    assert!(top_of(&rt, "Unpair Laptop?").is_none());
    assert!(top_of(&rt, QUESTION).is_some());
    assert_eq!(focused(&rt).as_deref(), Some(CANCEL));
}

#[test]
fn neither_this_computers_row_nor_a_removed_ones_has_the_button() {
    let mut rt = window();
    let pane = pane_of(&rt);
    letter(&mut rt, "e");
    for id in [alfonso_core::panes::computers::LOCAL_ROW, OLD] {
        pass(&mut rt);
        let row = rect_of(&rt, &format!("computers-{pane}-computer-{id}")).unwrap();
        click(&mut rt, row);
        settle(&mut rt, 2);
        assert!(labelled(&rt, rules::REMOVE).is_none(), "{id}");
        letter(&mut rt, rules::KEY);
        assert!(dialog(&rt).is_none(), "{id}");
    }
}

#[test]
fn a_phones_row_asks_about_the_phone() {
    let mut rt = window();
    let pane = pane_of(&rt);
    pass(&mut rt);
    let row = rect_of(&rt, &format!("computers-{pane}-device-{PHONE}")).unwrap();
    click(&mut rt, row);
    settle(&mut rt, 2);
    hit(&mut rt, rules::REMOVE);
    assert!(top_of(&rt, "Remove Casey's phone from your account?").is_some());
}

/// A window a script drives shows the question, and Continue does nothing.
#[test]
fn a_window_that_only_looks_asks_for_nothing() {
    let mut rt = window();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    assert!(top_of(&rt, QUESTION).is_some());
    assert!(stands(&rt).is_none());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn done_crosses_a_key_out_and_the_list_stays_until_all_are() {
    let mut rt = window();
    letter(&mut rt, rules::KEY);
    hit(&mut rt, CONTINUE);
    let key = |id: &str, name: &str| KeyRow {
        id: id.into(),
        name: name.into(),
        provider: None,
        action: rules::KeyAction::ChangeKey,
        done: false,
    };
    rt.update(|s, _| {
        let now = s.model.now;
        let held = &mut s.panes.computers.removals[0].removal;
        held.keys = Keys::Rows(vec![key("one", "First key"), key("two", "Second key")]);
        held.removed_at_ms = Some(now);
    });
    let removed = State::Removed {
        both_gone: true,
        delivered: true,
    };
    answer(&mut rt, removed);
    hit(&mut rt, "First key: Done");
    assert!(labelled(&rt, "First key: Done").is_none());
    assert!(told(&rt, "First key, done"));
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(stands(&rt).is_some(), "a list with an open key went");
    letter(&mut rt, rules::KEY);
    hit(&mut rt, "Second key: Done");
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(stands(&rt).is_none());
}
