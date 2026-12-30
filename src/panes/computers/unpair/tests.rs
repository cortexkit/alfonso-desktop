//! The question about unpairing a computer that added phones and apps here,
//! driven through a window: its presses and keys, what goes to Callosum and
//! in which order, and what the gate was asked for.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use alfonso_core::wire::computers::{Device, DeviceEvent, inventory, list_reply};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};

const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";
const PHONE: &str = "ffffffffffffffffffffffffffffffff";
const APP: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const NEW: &str = "dddddddddddddddddddddddddddddddd";
const FAILED: &str = "Unpairing did not finish. Nothing changed.";
const PHONE_ROW: &str = "Casey's phone, Phone · iOS";
const APP_ROW: &str = "Alfonso on Laptop, Desktop app · iOS";

/// What Callosum says to the unpair of one device: done, a refusal with this
/// code, or nothing yet.
#[derive(Clone, Copy)]
enum Says {
    Done,
    Refused(&'static str),
    Nothing,
}

type Sent = Rc<RefCell<Vec<String>>>;

fn list(state: &str) -> Value {
    json!({ "registry": "synced", "devices": [
        { "fingerprint": LAPTOP, "name": "Laptop", "platform": "macos", "state": state },
    ]})
}

fn devices(added: &[(&str, &str, &str)]) -> Value {
    let row = |id: &str, class: &str, name: &str| {
        json!({
            "fingerprint": id, "device_class": class, "name": name,
            "platform": "ios", "trust": "verified", "tunnel": "dormant",
        })
    };
    let mut laptop = row(LAPTOP, "computer", "Laptop");
    laptop["remote_pairing"] = json!({
        "confirm_classes": ["phone"],
        "confirmed_devices": added.iter().map(|(id, ..)| *id).collect::<Vec<_>>(),
    });
    let mut rows = vec![laptop];
    rows.extend(added.iter().map(|(id, class, name)| row(id, class, name)));
    json!({
        "self": { "fingerprint": "11111111111111111111111111111111", "account_name": "Studio" },
        "devices": rows,
    })
}

const BOTH: [(&str, &str, &str); 2] = [
    (PHONE, "phone", "Casey's phone"),
    (APP, "app", "Alfonso on Laptop"),
];

fn read(s: &mut App, value: &Value) {
    let bytes = serde_json::to_vec(value).unwrap();
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(inventory(&bytes).unwrap().0));
}

fn read_list(s: &mut App, state: &str) {
    let bytes = serde_json::to_vec(&list(state)).unwrap();
    s.data.computers.apply_read(list_reply(&bytes));
}

/// A settled window with Laptop's row open. Each unpair sent is kept in the
/// list, and `says` answers it.
fn window(says: impl Fn(&str) -> Says + 'static) -> (Runtime<App>, Sent) {
    let sent = Sent::default();
    let seen = Rc::clone(&sent);
    let mut rt = window_of((1220., 1100.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        read_list(s, "paired");
        read(s, &devices(&BOTH));
        s.computer_call = Some(Box::new(move |op, body, _| {
            assert_eq!(op, Op::CallosumUnpair);
            let body: Value = serde_json::from_slice(&body).unwrap();
            let device = body["params"]["fingerprint"].as_str().unwrap().to_owned();
            seen.borrow_mut().push(device.clone());
            match says(&device) {
                Says::Done => Some(Ok(b"{}".to_vec())),
                Says::Refused(code) => Some(Err(CallError::Module(
                    serde_json::from_value(json!({ "code": code, "message": "why" })).unwrap(),
                ))),
                Says::Nothing => None,
            }
        }));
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
    (rt, sent)
}

fn pane_of(rt: &Runtime<App>) -> u64 {
    let root = &rt.state.view_of(crate::state::FIRST).root;
    let panes = root.panes().into_iter();
    panes
        .filter(|(_, component)| *component == Component::Computers)
        .map(|(pane, _)| pane)
        .next()
        .unwrap()
}

fn press_with(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    press_with(rt, key, Mods::default());
}

fn space(rt: &mut Runtime<App>) {
    press(rt, Key::Text(" ".into()));
}

fn tab(rt: &mut Runtime<App>) {
    press(rt, Key::Tab);
}

fn back_tab(rt: &mut Runtime<App>) {
    press_with(
        rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
}

/// Clicks, long enough after the last click to be its own.
fn hit(rt: &mut Runtime<App>, label: &str) {
    pass(rt);
    let at = labelled(rt, label).unwrap_or_else(|| panic!("missing {label}"));
    click(rt, at);
    settle(rt, 2);
}

fn click_row(rt: &mut Runtime<App>) {
    pass(rt);
    let row = format!("computers-{}-computer-{LAPTOP}", pane_of(rt));
    let at = rect_of(rt, &row).unwrap();
    click(rt, at);
    settle(rt, 2);
}

fn pass(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 0.6);
    rt.frame(0.6);
    settle(rt, 1);
}

/// The label of the control that has the keyboard, and whether it is ringed.
fn focused(rt: &Runtime<App>) -> (String, bool) {
    let held = rt.elements().into_iter().find(|el| el.focused).unwrap();
    let name = held.label.or(held.key).unwrap_or_default();
    (name, held.focus_visible)
}

fn asks(rt: &Runtime<App>) -> bool {
    top_of(rt, "Unpair Laptop?").is_some()
}

/// Whether the box of the device `label` is drawn ticked, if it is drawn.
fn checked(rt: &Runtime<App>, label: &str) -> Option<bool> {
    let elements = rt.elements();
    let line = elements
        .iter()
        .find(|el| el.role == "checkbox" && el.label.as_deref() == Some(label) && !el.exiting)?;
    let inside = format!("{}/", line.path);
    let filled = rt.state.palette.picked_mark;
    Some(
        elements
            .iter()
            .any(|el| el.path.starts_with(&inside) && el.fill == filled),
    )
}

fn targets(operations: Vec<Operation>) -> Vec<String> {
    operations
        .into_iter()
        .map(|operation| {
            assert_eq!(operation.kind, "callosum.unpair");
            operation.target
        })
        .collect()
}

#[test]
fn a_computer_that_added_devices_asks_once_and_unpairs_all_that_is_ticked_in_order() {
    let (mut rt, sent) = window(|_| Says::Done);
    hit(&mut rt, "Unpair Laptop");
    assert!(
        asks(&rt)
            && top_of(
                &rt,
                "It added these here. They stay paired unless you tick them."
            )
            .is_some()
    );
    assert!(labelled(&rt, "Unpair Laptop").is_none(), "both at once");
    assert_eq!(checked(&rt, PHONE_ROW), Some(false));
    assert_eq!(checked(&rt, APP_ROW), Some(false));
    // It has no time limit.
    for _ in 0..70 {
        rt.frame(0.1);
    }
    assert!(asks(&rt), "the question went by itself");
    hit(&mut rt, APP_ROW);
    assert!(labelled(&rt, "Unpair 2").is_some());
    hit(&mut rt, PHONE_ROW);
    assert!(labelled(&rt, "Unpair all 3").is_some());
    assert!(sent.borrow().is_empty() && crate::gate::take_attempted().is_empty());
    hit(&mut rt, "Unpair all 3");
    assert_eq!(*sent.borrow(), [LAPTOP, PHONE, APP]);
    assert_eq!(
        targets(crate::gate::take_authorized()),
        [format!("{LAPTOP}/{PHONE}/{APP}")]
    );
    assert!(!asks(&rt), "the question stays after everything went");
}

#[test]
fn nothing_ticked_unpairs_the_computer_alone() {
    let (mut rt, sent) = window(|_| Says::Done);
    hit(&mut rt, "Unpair Laptop");
    hit(&mut rt, "Unpair");
    assert_eq!(*sent.borrow(), [LAPTOP]);
    assert_eq!(targets(crate::gate::take_authorized()), [LAPTOP]);
}

/// Unpair on the row and the question stand in the same place, so the second
/// click of a double click must not answer the question.
#[test]
fn a_double_click_on_unpair_only_opens_the_question() {
    let (mut rt, sent) = window(|_| Says::Done);
    hit(&mut rt, "Unpair Laptop");
    let at = labelled(&rt, "Unpair").unwrap();
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        let presses = &mut s.windows.first_mut().presses;
        let middle = [at[0] + at[2] / 2., at[1] + at[3] / 2.];
        presses.kind("unpair-laptop", Some(middle), now);
    });
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(asks(&rt) && sent.borrow().is_empty());
}

#[test]
fn a_computer_that_cant_be_unpaired_keeps_everything_and_the_question() {
    let (mut rt, sent) = window(|_| Says::Refused("fed_target_unavailable"));
    hit(&mut rt, "Unpair Laptop");
    hit(&mut rt, PHONE_ROW);
    hit(&mut rt, "Unpair 2");
    assert_eq!(
        *sent.borrow(),
        [LAPTOP],
        "a device went without its computer"
    );
    assert!(asks(&rt) && top_of(&rt, FAILED).is_some());
    assert_eq!(checked(&rt, PHONE_ROW), Some(true));
    hit(&mut rt, "Unpair 2");
    assert_eq!(*sent.borrow(), [LAPTOP, LAPTOP], "it can't be tried again");
}

#[test]
fn typing_u_never_retries_a_failed_device() {
    let (mut rt, sent) = window(|_| Says::Done);
    press(&mut rt, Key::Left);
    rt.update(|s, _| s.data.computers.added_failed = vec![(APP.into(), FAILED.into())]);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert!(labelled(&rt, "Unpair Alfonso on Laptop").is_some());
    press(&mut rt, Key::Text("u".into()));
    assert!(sent.borrow().is_empty(), "typing retried an unpair");
}

/// One device already gone counts as done; one that stays paired says so on
/// its row, where Unpair tries it again.
#[test]
fn a_device_that_stays_paired_says_so_on_its_row_and_can_be_tried_again() {
    let again = Rc::new(RefCell::new(Says::Refused("fed_target_unavailable")));
    let app = Rc::clone(&again);
    let (mut rt, sent) = window(move |device| match device {
        PHONE => Says::Refused("fed_not_paired"),
        APP => *app.borrow(),
        _ => Says::Refused("fed_not_paired"),
    });
    hit(&mut rt, "Unpair Laptop");
    hit(&mut rt, PHONE_ROW);
    hit(&mut rt, APP_ROW);
    hit(&mut rt, "Unpair all 3");
    assert_eq!(*sent.borrow(), [LAPTOP, PHONE, APP]);
    rt.update(|s, _| read_list(s, "available"));
    settle(&mut rt, 2);
    assert!(!asks(&rt) && top_of(&rt, FAILED).is_some());
    assert!(labelled(&rt, "Unpair Casey's phone").is_none());
    crate::gate::take_authorized();
    *again.borrow_mut() = Says::Done;
    hit(&mut rt, "Unpair Alfonso on Laptop");
    assert_eq!(*sent.borrow(), [LAPTOP, PHONE, APP, APP]);
    assert_eq!(targets(crate::gate::take_authorized()), [APP]);
    assert!(top_of(&rt, FAILED).is_none());
}

/// Only a device whose unpair failed offers a retry by Tab.
#[test]
fn the_keyboard_tries_a_device_that_stays_paired_again() {
    let (mut rt, sent) = window(|_| Says::Done);
    press(&mut rt, Key::Left);
    rt.update(|s, _| s.data.computers.added_failed = vec![(APP.into(), FAILED.into())]);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text("u".into()));
    assert!(sent.borrow().is_empty(), "the phone's row unpaired it");
    press(&mut rt, Key::Down);
    tab(&mut rt);
    assert_eq!(focused(&rt), ("Unpair Alfonso on Laptop".into(), true));
    press(&mut rt, Key::Enter);
    assert_eq!(*sent.borrow(), [APP]);
    assert_eq!(targets(crate::gate::take_authorized()), [APP]);
}

#[test]
fn while_it_runs_no_second_press_or_tick_does_anything() {
    let (mut rt, sent) = window(|_| Says::Nothing);
    hit(&mut rt, "Unpair Laptop");
    hit(&mut rt, PHONE_ROW);
    hit(&mut rt, "Unpair 2");
    assert_eq!(*sent.borrow(), [LAPTOP]);
    hit(&mut rt, "Unpairing…");
    hit(&mut rt, APP_ROW);
    assert_eq!(checked(&rt, APP_ROW), Some(false));
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Text("u".into()));
    assert!(!asks(&rt));
    assert!(labelled(&rt, "Unpairing…").is_some());
    assert_eq!(*sent.borrow(), [LAPTOP], "a second press sent something");
}

#[test]
fn the_open_question_follows_the_list_and_keeps_each_tick_with_its_device() {
    let (mut rt, sent) = window(|_| Says::Done);
    hit(&mut rt, "Unpair Laptop");
    hit(&mut rt, APP_ROW);
    let pane = pane_of(&rt);
    let shown = question(&rt.state, crate::state::FIRST, pane).unwrap();
    rt.update(|s, tx| {
        let added = [(NEW, "phone", "Sam's phone"), BOTH[0], BOTH[1]];
        read(s, &devices(&added));
        s.gate_clock += 0.6;
        // Pressed before the window drew the change.
        send(s, pane, &shown, tx);
    });
    assert!(sent.borrow().is_empty(), "a press for an older list went");
    assert!(crate::gate::take_attempted().is_empty());
    settle(&mut rt, 2);
    assert_eq!(checked(&rt, "Sam's phone, Phone · iOS"), Some(false));
    assert_eq!(checked(&rt, PHONE_ROW), Some(false));
    assert_eq!(checked(&rt, APP_ROW), Some(true));
    hit(&mut rt, "Unpair 2");
    assert_eq!(*sent.borrow(), [LAPTOP, APP]);
}

fn open_by_keyboard(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        tab(rt);
        if focused(rt).0 == "Unpair Laptop" {
            break;
        }
    }
    assert_eq!(focused(rt), ("Unpair Laptop".into(), true));
    press(rt, Key::Enter);
}

/// With everything it added gone, there is nothing to ask: the row has its
/// plain Unpair again, and the keyboard is back on the list.
#[test]
fn the_question_closes_once_nothing_it_added_is_left() {
    let (mut rt, sent) = window(|_| Says::Done);
    open_by_keyboard(&mut rt);
    assert_eq!(focused(&rt), ("Cancel".into(), true));
    rt.update(|s, _| read(s, &devices(&[])));
    settle(&mut rt, 3);
    assert!(!asks(&rt));
    let pane = pane_of(&rt);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && el.key.as_deref() == Some(pane_key(pane).as_str())),
        "the list did not get the keyboard back"
    );
    // The two presses of a computer that added nothing.
    open_by_keyboard(&mut rt);
    assert_eq!(focused(&rt), ("Press again to unpair".into(), true));
    assert!(sent.borrow().is_empty());
    space(&mut rt);
    assert_eq!(*sent.borrow(), [LAPTOP]);
}

#[test]
fn the_keyboard_opens_ticks_answers_and_leaves_the_question() {
    let (mut rt, sent) = window(|_| Says::Done);
    press(&mut rt, Key::Text("u".into()));
    assert!(!asks(&rt));
    open_by_keyboard(&mut rt);
    assert!(asks(&rt));
    assert_eq!(focused(&rt), ("Cancel".into(), true));
    // Escape gives the ring back to the computer's row, wherever the cursor
    // went meanwhile.
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Escape);
    assert!(!asks(&rt));
    let pane = pane_of(&rt);
    let row = format!("computers-{pane}-computer-{LAPTOP}");
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(row.as_str()) && el.item_selected),
        "the ring is not on the computer's row"
    );
    // Return on Cancel only cancels.
    open_by_keyboard(&mut rt);
    press(&mut rt, Key::Enter);
    assert!(!asks(&rt) && sent.borrow().is_empty());
    assert!(labelled(&rt, "Unpair Laptop").is_some(), "the row closed");
    // Tab goes through the ticks, Cancel and Unpair.
    open_by_keyboard(&mut rt);
    back_tab(&mut rt);
    assert_eq!(focused(&rt), (APP_ROW.into(), true));
    back_tab(&mut rt);
    assert_eq!(focused(&rt), (PHONE_ROW.into(), true));
    space(&mut rt);
    assert_eq!(checked(&rt, PHONE_ROW), Some(true));
    assert_eq!(focused(&rt).0, PHONE_ROW, "ticking moved the keyboard");
    tab(&mut rt);
    space(&mut rt);
    space(&mut rt);
    assert_eq!(checked(&rt, APP_ROW), Some(false));
    tab(&mut rt);
    assert_eq!(focused(&rt).0, "Cancel");
    tab(&mut rt);
    assert_eq!(focused(&rt), ("Unpair 2".into(), true));
    // The button keeps the keyboard when the list changes under it.
    rt.update(|s, _| {
        read(
            s,
            &devices(&[BOTH[0], BOTH[1], (NEW, "phone", "Sam's phone")]),
        )
    });
    settle(&mut rt, 2);
    assert_eq!(focused(&rt).0, "Unpair 2");
    press(&mut rt, Key::Enter);
    assert_eq!(*sent.borrow(), [LAPTOP, PHONE]);
}

/// Closing the row, as leaving the page does, drops the question and not
/// what was sent.
#[test]
fn closing_the_row_closes_the_question() {
    let (mut rt, sent) = window(|_| Says::Nothing);
    hit(&mut rt, "Unpair Laptop");
    hit(&mut rt, "Unpair");
    click_row(&mut rt);
    assert!(!asks(&rt));
    assert_eq!(rt.state.data.computers.unpairing.as_deref(), Some(LAPTOP));
    click_row(&mut rt);
    assert!(!asks(&rt) && labelled(&rt, "Unpairing…").is_some());
    assert_eq!(*sent.borrow(), [LAPTOP]);
}

/// One unpair is on its way at a time. The other computers' Unpair is off
/// until it is answered, and why the first one
/// didn't finish stays when the next one goes.
#[test]
fn another_computers_unpair_waits_for_the_one_on_its_way() {
    const SERVER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let (mut rt, sent) = window(|_| Says::Nothing);
    rt.update(|s, _| {
        let mut both = list("paired");
        both["devices"].as_array_mut().unwrap().push(json!({
            "fingerprint": SERVER, "name": "Server", "platform": "linux", "state": "paired",
        }));
        let bytes = serde_json::to_vec(&both).unwrap();
        s.data.computers.apply_read(list_reply(&bytes));
        let mut held = devices(&BOTH);
        held["devices"].as_array_mut().unwrap().push(json!({
            "fingerprint": SERVER, "device_class": "computer", "name": "Server",
            "platform": "linux", "trust": "verified", "tunnel": "dormant",
        }));
        read(s, &held);
    });
    settle(&mut rt, 2);
    hit(&mut rt, "Unpair Laptop");
    hit(&mut rt, "Unpair");
    assert_eq!(*sent.borrow(), [LAPTOP]);

    pass(&mut rt);
    let row = format!("computers-{}-computer-{SERVER}", pane_of(&rt));
    let at = rect_of(&rt, &row).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    let off = |rt: &Runtime<App>| {
        let elements = rt.elements().into_iter();
        let mut named =
            elements.filter(|el| !el.exiting && el.label.as_deref() == Some("Unpair Server"));
        named.next().map(|el| el.disabled)
    };
    assert_eq!(off(&rt), Some(true));
    for _ in 0..2 {
        pass(&mut rt);
        press(&mut rt, Key::Text("u".into()));
    }
    assert_eq!(*sent.borrow(), [LAPTOP], "a second one went beside it");

    let why = || (LAPTOP.to_owned(), "why".to_owned());
    rt.update(move |s, _| s.data.computers.apply_unpair(LAPTOP.into(), Err(why().1)));
    settle(&mut rt, 2);
    assert_eq!(off(&rt), Some(false));
    hit(&mut rt, "Unpair Server");
    hit(&mut rt, "Press again to unpair");
    assert_eq!(*sent.borrow(), [LAPTOP, SERVER]);
    assert_eq!(rt.state.data.computers.failed, Some(why()));
}

/// This app is among what Laptop added: it never offers to unpair itself.
#[test]
fn this_app_is_never_named() {
    let (mut rt, _) = window(|_| Says::Done);
    rt.update(|s, _| s.panes.computers.account.own = Some(APP.into()));
    hit(&mut rt, "Unpair Laptop");
    assert_eq!(checked(&rt, PHONE_ROW), Some(false));
    assert_eq!(checked(&rt, APP_ROW), None);
    let held: &[Device] = &rt.state.data.computers.inventory.as_ref().unwrap().devices;
    assert_eq!(held.len(), 3);
}
