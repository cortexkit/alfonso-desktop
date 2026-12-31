//! Computers that introduce each other, over Callosum's recorded replies: the
//! lines about pairs under the list and their button, the line under a
//! pairing's code, the third switch of a computer's row, the question about
//! unpairing, all of it by pointer and by key, and nothing of it on a service
//! that doesn't list the operation.

use std::{cell::RefCell, rc::Rc, time::Duration};

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::wire::computers::introductions::{LinkState, MissingLink};
use alfonso_core::wire::computers::{Computers, DeviceEvent, Inventory, inventory, list_reply};
use alfonso_core::wire::{Op, pairing as wire};
use rune::{PhysicalInput, PhysicalKeyCode};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

const STUDIO: &str = "53478650902321eca613e5b638a18b2e";
const LAPTOP: &str = "563178cd0442e9e27edfc5837991a6b7";
const SERVER: &str = "80b46baa117fd1cda07a7a0f1e07e5a5";
const MINI: &str = "a7f1c0de52b94e6d83a1f0967cbd2e45";
const SHED: &str = "b60d3e81fa2749c5907be4c81d25f3a6";
const LINE: &str = "laptop isn’t paired with server.";
const PAIR: &str = "Pair them: laptop and server";
const PAIRING: &str = "Pairing…: laptop and server";

type Answer = Option<Result<Vec<u8>, CallError>>;
type Seen = Rc<RefCell<Vec<(Op, Value, Option<Duration>)>>>;

fn case(name: &str) -> Value {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/introduce-v1/operations.json"
    ))
    .unwrap();
    let cases = cases["cases"].as_array().unwrap();
    let found = cases.iter().find(|case| case["name"] == name);
    found.unwrap_or_else(|| panic!("no case {name}")).clone()
}

fn recorded_inventory(name: &str) -> Inventory {
    let bytes = serde_json::to_vec(&case(name)["reply"]).unwrap();
    inventory(&bytes).unwrap().0
}

fn refused(name: &str) -> Answer {
    let reply = serde_json::from_value(case(name)["reply"].clone()).unwrap();
    Some(Err(CallError::Module(reply)))
}

fn read_list(held: &mut Computers, rows: &[(&str, &str, &str)]) {
    let rows: Vec<_> = rows
        .iter()
        .map(|(id, name, state)| {
            json!({ "fingerprint": id, "name": name, "platform": "macos", "state": state })
        })
        .collect();
    let list = json!({ "registry": "synced", "devices": rows });
    held.apply_read(list_reply(&serde_json::to_vec(&list).unwrap()));
}

const BOTH: [(&str, &str, &str); 2] = [(LAPTOP, "laptop", "paired"), (SERVER, "server", "paired")];

/// A settled window of the Computers page with what `prepare` reads, over a
/// connection whose catalog lists introductions. Each call is kept in `seen`
/// and answered by `answer`.
fn window(
    seen: &Seen,
    mut answer: impl FnMut(Op) -> Answer + 'static,
    prepare: impl FnOnce(&mut Computers),
) -> Runtime<App> {
    let calls = Rc::clone(seen);
    let mut rt = window_of((1220., 1100.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        s.data.computers.introduction_epoch = Some(2);
        prepare(&mut s.data.computers);
        s.computer_call = Some(Box::new(move |op, body, deadline| {
            let body = serde_json::from_slice(&body).unwrap();
            calls.borrow_mut().push((op, body, deadline));
            answer(op)
        }));
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 4);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    rt
}

fn two_unpaired(held: &mut Computers) {
    read_list(held, &BOTH);
    held.inventory = Some(recorded_inventory("missing_link_not_paired"));
}

fn device(id: &str, name: &str) -> alfonso_core::wire::computers::Device {
    alfonso_core::wire::computers::Device {
        fingerprint: id.into(),
        name: Some(name.into()),
        class: "computer".into(),
        trust: Some("verified".into()),
        tunnel: "established".into(),
        ..Default::default()
    }
}

fn not_paired(left: &str, right: &str) -> MissingLink {
    MissingLink {
        left: left.into(),
        right: right.into(),
        state: LinkState::NotPaired,
        waiting_for: None,
        on: None,
        reason: None,
    }
}

/// Four pairs that aren't paired, among four computers.
fn four_unpaired(held: &mut Computers) {
    two_unpaired(held);
    let inventory = held.inventory.as_mut().unwrap();
    inventory.devices.push(device(MINI, "mini"));
    inventory.devices.push(device(SHED, "shed"));
    inventory.missing_links = Some(vec![
        not_paired(LAPTOP, SERVER),
        not_paired(LAPTOP, MINI),
        not_paired(SERVER, MINI),
        not_paired(MINI, SHED),
    ]);
}

fn ops(seen: &Seen) -> Vec<Op> {
    seen.borrow().iter().map(|(op, ..)| *op).collect()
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

fn letter(rt: &mut Runtime<App>, key: &str) {
    press(rt, Key::Text(key.into()));
    settle(rt, 2);
}

fn key(rt: &mut Runtime<App>, key: Key, shift: bool) {
    let mods = Mods {
        shift,
        ..Mods::default()
    };
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

fn focused(rt: &Runtime<App>) -> String {
    let held = rt.elements().into_iter().find(|el| el.focused).unwrap();
    held.label.or(held.key).unwrap_or_default()
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

fn has_label(rt: &Runtime<App>, label: &str) -> bool {
    let elements = rt.elements();
    elements
        .iter()
        .any(|el| el.label.as_deref() == Some(label) && !el.exiting)
}

fn introduced() -> Operation {
    Operation {
        kind: "callosum.introduce",
        target: format!("{LAPTOP}/{SERVER}"),
        choice: r#"["laptop","server"]"#.into(),
    }
}

/// One press sends one request that names both computers; while it waits on
/// the system's question the button says so, and neither it nor its key sends
/// another.
#[test]
fn pair_them_sends_one_request_that_names_the_pair() {
    for by_key in [false, true] {
        let seen = Seen::default();
        let mut rt = window(&seen, |_| None, two_unpaired);
        let line = top_of(&rt, LINE).expect("the line about the two");
        assert!(top_of(&rt, "laptop").unwrap() < line, "under the list");
        assert!(shows(&rt, "Verify it’s you"));
        if by_key {
            letter(&mut rt, "h");
        } else {
            hit(&mut rt, PAIR);
        }
        assert_eq!(ops(&seen), [Op::CallosumIntroduce], "by key: {by_key}");
        let (_, body, deadline) = seen.borrow()[0].clone();
        assert_eq!(
            body,
            json!({ "method": "callosum.introduce", "params": { "left": LAPTOP, "right": SERVER } })
        );
        assert_eq!(deadline, Some(Duration::from_secs(300)));
        assert_eq!(crate::gate::take_authorized(), [introduced()]);
        assert!(has_label(&rt, PAIRING) && !has_label(&rt, PAIR));
        assert!(labelled(&rt, PAIRING).is_none(), "it still takes the focus");
        let button = rt.elements().into_iter();
        let button = button
            .filter(|el| el.label.as_deref() == Some(PAIRING))
            .map(|el| el.rect)
            .next()
            .unwrap();
        pass(&mut rt);
        click(&mut rt, button);
        letter(&mut rt, "h");
        assert_eq!(ops(&seen).len(), 1, "a second press sent another");
        assert_eq!(top_of(&rt, LINE), Some(line), "the line moved");
    }
}

/// A press acts on the line the person saw. When a name changes under the
/// pointer or before a key arrives, nothing goes until the next press.
#[test]
fn a_line_that_changed_since_it_was_drawn_refuses_the_press() {
    let rename = |s: &mut App| {
        let mut inventory = s.data.computers.inventory.clone().unwrap();
        inventory.devices[1].name = Some("server two".into());
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
        read_list(
            &mut s.data.computers,
            &[
                (LAPTOP, "laptop", "paired"),
                (SERVER, "server two", "paired"),
            ],
        );
    };
    let seen = Seen::default();
    let mut rt = window(&seen, |_| None, two_unpaired);
    let [x, y, w, h] = labelled(&rt, PAIR).unwrap();
    let (x, y) = (x + w / 4., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| rename(s));
    rt.frame(0.);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(shows(&rt, "laptop isn’t paired with server two."));
    assert!(ops(&seen).is_empty(), "the old press went out");
    assert!(crate::gate::take_attempted().is_empty());
    hit(&mut rt, "Pair them: laptop and server two");
    assert_eq!(ops(&seen), [Op::CallosumIntroduce]);

    let seen = Seen::default();
    let mut rt = window(&seen, |_| None, two_unpaired);
    rt.update(|s, _| rename(s));
    letter(&mut rt, "h");
    assert!(ops(&seen).is_empty(), "the key pressed an unseen line");
    letter(&mut rt, "h");
    assert_eq!(ops(&seen), [Op::CallosumIntroduce]);
}

/// Why a press didn't go through stands under its own line in the danger ink,
/// and the lines above it stay where they are.
#[test]
fn a_failure_stands_under_its_line_and_the_lines_above_stay() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        |_| refused("introduce_declined"),
        |held| {
            two_unpaired(held);
            let inventory = held.inventory.as_mut().unwrap();
            inventory.devices.push(device(MINI, "mini"));
            inventory.missing_links = Some(vec![
                not_paired(LAPTOP, MINI),
                not_paired(LAPTOP, SERVER),
                not_paired(SERVER, MINI),
            ]);
        },
    );
    let above = top_of(&rt, "laptop isn’t paired with mini.");
    let line = top_of(&rt, LINE).unwrap();
    hit(&mut rt, PAIR);
    let why = "You declined, so nothing changed.";
    let failure = top_of(&rt, why).expect("why nothing changed");
    assert_eq!(top_of(&rt, "laptop isn’t paired with mini."), above);
    assert_eq!(top_of(&rt, LINE), Some(line));
    assert!(line < failure);
    assert!(failure < top_of(&rt, "server isn’t paired with mini.").unwrap());
    let danger = rt.state.palette.danger;
    let elements = rt.elements();
    let drawn = elements.iter().find(|el| el.text.as_deref() == Some(why));
    assert_eq!(drawn.unwrap().text_color, Some(danger));
    assert_eq!(ops(&seen), [Op::CallosumIntroduce], "sent again by itself");
    assert!(labelled(&rt, PAIR).is_some(), "it can be pressed again");
}

/// A lost answer reads the paired computers once and sends nothing again.
#[test]
fn a_lost_answer_reads_the_page_again_and_sends_nothing() {
    let seen = Seen::default();
    let answer = |op| match op {
        Op::CallosumIntroduce => Some(Ok(b"{}".to_vec())),
        _ => {
            let reply = &case("missing_link_waiting_for_account")["reply"];
            Some(Ok(serde_json::to_vec(reply).unwrap()))
        }
    };
    let mut rt = window(&seen, answer, two_unpaired);
    hit(&mut rt, PAIR);
    assert_eq!(ops(&seen), [Op::CallosumIntroduce, Op::CallosumDevicesRead]);
    assert!(shows(&rt, "laptop and server are being paired…"));
    assert!(!has_label(&rt, PAIR));
}

/// More than three lines are one sentence until Show, whose double click
/// doesn't press the button that comes up in its place.
#[test]
fn more_than_three_lines_fold_and_show_opens_them() {
    let sentence = "4 pairs of your computers aren’t paired with each other.";
    let show = "Show: Computers that aren’t paired with each other";
    let seen = Seen::default();
    let mut rt = window(&seen, |_| None, four_unpaired);
    assert!(shows(&rt, sentence) && !shows(&rt, LINE));
    pass(&mut rt);
    let at = labelled(&rt, show).unwrap();
    click(&mut rt, at);
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(shows(&rt, LINE) && !shows(&rt, sentence));
    assert!(shows(&rt, "mini isn’t paired with shed."));
    assert!(ops(&seen).is_empty());

    let mut rt = window(&seen, |_| None, four_unpaired);
    letter(&mut rt, "h");
    assert!(shows(&rt, LINE) && ops(&seen).is_empty());
    letter(&mut rt, "h");
    assert_eq!(ops(&seen), [Op::CallosumIntroduce]);
    assert_eq!(seen.borrow()[0].1["params"]["right"], SERVER);
}

/// Tab goes from the page through each line's button in reading order and then
/// on, and Return and Space press the one that has the focus.
#[test]
fn the_lines_work_with_tab_return_and_space() {
    for enter in [true, false] {
        let seen = Seen::default();
        let mut rt = window(&seen, |_| None, four_unpaired);
        let page = focused(&rt);
        key(&mut rt, Key::Tab, false);
        assert!(focused(&rt).starts_with("Show: "));
        key(&mut rt, Key::Enter, false);
        key(&mut rt, Key::Tab, false);
        assert_eq!(focused(&rt), PAIR);
        key(&mut rt, Key::Tab, false);
        assert_eq!(focused(&rt), "Pair them: laptop and mini");
        key(&mut rt, Key::Tab, true);
        assert_eq!(focused(&rt), PAIR);
        key(&mut rt, Key::Tab, false);
        let pressed = if enter {
            Key::Enter
        } else {
            Key::Text(" ".into())
        };
        key(&mut rt, pressed, false);
        assert_eq!(ops(&seen), [Op::CallosumIntroduce], "Return: {enter}");
        assert_eq!(seen.borrow()[0].1["params"]["right"], MINI);
        assert_eq!(focused(&rt), page, "the page has the keyboard again");
    }
}

/// The row of a computer that left the account names the ones that were paired
/// through it and stay; without any, it says nothing of it.
#[test]
fn the_row_of_a_removed_computer_names_what_stays_paired_through_it() {
    for through in [true, false] {
        let seen = Seen::default();
        let mut rt = window(
            &seen,
            |_| None,
            |held| {
                introduced_by_studio(held);
                let inventory = held.inventory.as_mut().unwrap();
                let mut mini = device(MINI, "mini");
                mini.introduced_by = inventory.devices[1].introduced_by.clone();
                inventory.devices.push(mini);
                if !through {
                    for device in &mut inventory.devices {
                        device.introduced_by = None;
                    }
                }
                inventory
                    .devices
                    .retain(|device| device.fingerprint != STUDIO);
                read_list(
                    held,
                    &[
                        (LAPTOP, "laptop", "paired"),
                        (MINI, "mini", "paired"),
                        (STUDIO, "studio", "unavailable"),
                    ],
                );
            },
        );
        letter(&mut rt, "e");
        open_row(&mut rt, "studio");
        let line = "Paired here through studio, and still paired: laptop, mini.";
        assert_eq!(shows(&rt, line), through);
        assert!(shows(&rt, "Removed from the account"));
        assert!(!has_label(&rt, PAIR) && ops(&seen).is_empty());
    }
}

/// A window that only looks shows the lines, and no press in it goes out.
#[test]
fn a_window_that_only_looks_shows_the_lines_and_sends_nothing() {
    let seen = Seen::default();
    let mut rt = window(&seen, |_| None, two_unpaired);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut rt, 2);
    assert!(shows(&rt, LINE));
    hit(&mut rt, PAIR);
    letter(&mut rt, "h");
    assert!(ops(&seen).is_empty());
    assert!(rt.state.data.computers.introduction.sending.is_none());
}

/// This computer is server: laptop came to it through studio, which also added
/// a phone and an app here.
fn introduced_by_studio(held: &mut Computers) {
    read_list(
        held,
        &[(STUDIO, "studio", "paired"), (LAPTOP, "laptop", "paired")],
    );
    let mut inventory = recorded_inventory("introduced_by");
    let remote = inventory.devices[0].remote_pairing.as_mut().unwrap();
    remote.confirmed_devices = vec!["phone".into(), "app".into()];
    for (id, class, name) in [("phone", "phone", "handset"), ("app", "app", "desk app")] {
        let mut added = device(id, name);
        added.class = class.into();
        inventory.devices.push(added);
    }
    held.inventory = Some(inventory);
}

fn open_row(rt: &mut Runtime<App>, name: &str) {
    for _ in 0..4 {
        if pick_label(rt).as_deref() == Some(name) {
            break;
        }
        press(rt, Key::Down);
    }
    assert_eq!(pick_label(rt).as_deref(), Some(name));
    press(rt, Key::Right);
    settle(rt, 3);
}

/// Opens the switch `button` for a hold, and holds the space bar on it for
/// `seconds`, as a person does.
fn hold_space(rt: &mut Runtime<App>, button: &str, seconds: f64) {
    let at = rect_of(rt, button).expect("the switch");
    crate::screen_tests::click(rt, at);
    pass(rt);
    for pressed in [true, false] {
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
        if pressed {
            wait(rt, seconds);
        }
    }
    pass(rt);
}

fn wait(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 100.).round() as usize {
        rt.frame(0.01);
    }
}

/// The open row says through which computer it was paired, and its third
/// switch turns on only after a whole hold, by pointer or by the space bar.
#[test]
fn the_row_names_its_introducer_and_its_third_switch_takes_a_hold() {
    let seen = Seen::default();
    let answer = |_| Some(Ok(b"{}".to_vec()));
    let mut rt = window(&seen, answer, introduced_by_studio);
    open_row(&mut rt, "laptop");
    assert!(shows(&rt, "Paired through studio"));
    let apps = top_of(&rt, "Add desktop apps").unwrap();
    assert!(apps < top_of(&rt, "Add computers").unwrap());
    let button = format!("computers-{}-permit-{LAPTOP}-computer", pane_id(&rt));
    hold_space(&mut rt, &button, 0.7);
    assert!(ops(&seen).is_empty(), "a short press turned it on");
    hold_space(&mut rt, &button, 1.7);
    for seconds in [0.7, 1.7] {
        let at = rect_of(&rt, &button).expect("the third switch");
        crate::screen_tests::click(&mut rt, at);
        pass(&mut rt);
        let [x, y, w, h] = rect_of(&rt, &button).expect("the hold button");
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        wait(&mut rt, seconds);
        rt.pointer_up(x, y);
        pass(&mut rt);
    }
    assert_eq!(
        ops(&seen),
        [Op::CallosumRemotePairingPermissionSet; 2],
        "one whole hold of the key and one of the pointer"
    );
    for (_, body, _) in &*seen.borrow() {
        assert_eq!(
            body["params"],
            json!({ "fingerprint": LAPTOP, "phone": false, "app": false, "computer": true })
        );
    }
    let gone = crate::gate::take_authorized();
    let target = format!("{LAPTOP}/computer");
    assert!(
        gone.iter()
            .any(|op| op.target == target && op.choice == "on")
    );

    // Studio may add computers already: turning that off takes one press.
    press(&mut rt, Key::Left);
    press(&mut rt, Key::Up);
    open_row(&mut rt, "studio");
    assert!(!shows(&rt, "Paired through studio"));
    let button = format!("computers-{}-permit-{STUDIO}-computer", pane_id(&rt));
    let at = rect_of(&rt, &button).expect("studio's third switch");
    crate::screen_tests::click(&mut rt, at);
    pass(&mut rt);
    let last = seen.borrow().last().unwrap().1["params"].clone();
    assert_eq!(
        last,
        json!({ "fingerprint": STUDIO, "phone": true, "app": true, "computer": false })
    );
}

/// Unpairing studio asks about laptop too, between the phone and the app, with
/// no tick of its own; ticked by key, it goes after studio.
#[test]
fn unpairing_asks_about_the_computers_that_came_through_it() {
    let seen = Seen::default();
    let answer = |_| Some(Ok(b"{}".to_vec()));
    let mut rt = window(&seen, answer, introduced_by_studio);
    open_row(&mut rt, "studio");
    hit(&mut rt, "Unpair studio");
    assert!(shows(
        &rt,
        "Added through studio. They stay paired unless you tick them."
    ));
    let boxes: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| el.role == "checkbox" && !el.exiting)
        .filter_map(|el| el.label)
        .collect();
    assert_eq!(boxes.len(), 3);
    assert!(boxes[0].starts_with("handset, "));
    assert_eq!(boxes[1], "laptop, a computer");
    assert!(boxes[2].starts_with("desk app, "));
    let pane = pane_id(&rt);
    let ticked = |rt: &Runtime<App>| {
        let own = &rt.state.windows.first().panes.computers;
        own.panes[&pane].unpair.as_ref().unwrap().ticked.clone()
    };
    assert!(ticked(&rt).is_empty(), "something was ticked in advance");
    for _ in 0..8 {
        if focused(&rt) == "laptop, a computer" {
            break;
        }
        key(&mut rt, Key::Tab, true);
    }
    assert_eq!(focused(&rt), "laptop, a computer");
    letter(&mut rt, " ");
    assert_eq!(ticked(&rt), [LAPTOP]);
    assert!(ops(&seen).is_empty());
    hit(&mut rt, "Unpair 2");
    let sent: Vec<_> = seen
        .borrow()
        .iter()
        .map(|(op, body, _)| {
            assert_eq!(*op, Op::CallosumUnpair);
            body["params"]["fingerprint"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(sent, [STUDIO, LAPTOP]);
}

/// A computer that was ticked and couldn't be unpaired says so in its own row,
/// whose Unpair still takes two presses.
#[test]
fn a_ticked_computer_that_stays_says_why_and_readies_before_it_unpairs() {
    let seen = Seen::default();
    let answer = |_| Some(Ok(b"{}".to_vec()));
    let mut rt = window(&seen, answer, |held| {
        introduced_by_studio(held);
        held.added_failed = vec![(LAPTOP.into(), "It didn't finish.".into())];
    });
    open_row(&mut rt, "laptop");
    assert!(shows(&rt, "It didn't finish."));
    hit(&mut rt, "Unpair laptop");
    assert!(ops(&seen).is_empty(), "one press unpaired it");
    hit(&mut rt, "Press again to unpair");
    assert_eq!(ops(&seen), [Op::CallosumUnpair]);
}

/// A pairing with laptop, whose code names server as also to be paired.
fn code(rt: &mut Runtime<App>) {
    let notice = case("pairing_watch_code_also_pairs")["notice"].clone();
    let notice = wire::notice(&serde_json::to_vec(&notice).unwrap())
        .unwrap()
        .unwrap();
    rt.update(|s, _| {
        let confirm_by = match &notice.step {
            wire::Step::Code { confirm_by, .. } => *confirm_by,
            other => panic!("not a code: {other:?}"),
        };
        s.model.now = confirm_by - 60_000;
        let pairing = &mut s.data.computer_pairing;
        let generation = pairing.begin(LAPTOP, "laptop");
        pairing.change(generation, |session| session.window = Some(7));
        assert!(pairing.apply_notice(generation, Ok(notice)));
    });
    settle(rt, 3);
}

fn also_mini(s: &mut App) {
    let pairing = &mut s.data.computer_pairing;
    let generation = pairing.generation();
    pairing.change(generation, |session| {
        let also = session.also_pairs.as_mut().unwrap();
        also.push(wire::AlsoPair {
            fingerprint: MINI.into(),
            name: Some("mini".into()),
        });
    });
}

/// Under the code stands which computers follow, and "They match", by pointer
/// or key, goes only for the names that stood there.
#[test]
fn they_match_goes_only_for_the_names_that_stood_under_the_code() {
    let line = "laptop is then also paired with server.";
    let changed = "laptop is then also paired with server and mini.";
    for by_key in [false, true] {
        let seen = Seen::default();
        let mut rt = window(
            &seen,
            |_| None,
            |held| {
                two_unpaired(held);
                let inventory = held.inventory.as_mut().unwrap();
                inventory.missing_links = None;
                inventory.devices.remove(0);
                read_list(
                    held,
                    &[
                        (SERVER, "server", "paired"),
                        (LAPTOP, "laptop", "available"),
                    ],
                );
            },
        );
        open_row(&mut rt, "laptop");
        code(&mut rt);
        let question = top_of(&rt, "Do both computers show this code?").unwrap();
        assert!(question < top_of(&rt, line).unwrap());
        if by_key {
            rt.update(|s, _| also_mini(s));
            letter(&mut rt, "m");
        } else {
            let [x, y, w, h] = labelled(&rt, "They match").unwrap();
            rt.pointer_move(x + w / 2., y + h / 2.);
            rt.pointer_down(x + w / 2., y + h / 2.);
            rt.frame(0.);
            rt.update(|s, _| also_mini(s));
            rt.frame(0.);
            rt.pointer_up(x + w / 2., y + h / 2.);
            settle(&mut rt, 2);
        }
        assert!(shows(&rt, changed));
        assert!(
            ops(&seen).is_empty(),
            "an old look was taken, key: {by_key}"
        );
        if by_key {
            letter(&mut rt, "m");
        } else {
            hit(&mut rt, "They match");
        }
        assert_eq!(ops(&seen), [Op::CallosumPairConfirm], "key: {by_key}");
        let gone = crate::gate::take_authorized();
        assert_eq!(gone.len(), 1);
        assert!(gone[0].choice.contains(SERVER) && gone[0].choice.contains(MINI));
    }
}

/// With the switch off, and on a service that doesn't list the operation, no
/// connection is held for introductions, and nothing of all this is drawn.
#[test]
fn nothing_is_drawn_without_a_connection_that_lists_introductions() {
    let seen = Seen::default();
    let mut rt = window(
        &seen,
        |_| None,
        |held| {
            introduced_by_studio(held);
            held.introduction_epoch = None;
            held.inventory.as_mut().unwrap().missing_links = Some(vec![not_paired(STUDIO, LAPTOP)]);
        },
    );
    let silent = |rt: &Runtime<App>| {
        for element in rt.elements() {
            let words = [element.text, element.label];
            for words in words.into_iter().flatten() {
                for told in [
                    "isn’t paired with",
                    "Pair them",
                    "Paired through",
                    "Add computers",
                ] {
                    assert!(!words.contains(told), "{words}");
                }
            }
        }
    };
    silent(&rt);
    letter(&mut rt, "h");
    open_row(&mut rt, "laptop");
    silent(&rt);
    // The same reads speak once the connection lists the operation.
    rt.update(|s, _| s.data.computers.introduction_epoch = Some(2));
    settle(&mut rt, 2);
    assert!(shows(&rt, "Paired through studio"));
    assert!(shows(&rt, "Add computers"));
    assert!(shows(&rt, "studio isn’t paired with laptop."));
}

/// A screen reader's Pair them has the computer ask the person first.
#[test]
fn a_screen_readers_pair_them_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first, key_of};
    let seen = Seen::default();
    asks_first(
        &mut || {
            seen.borrow_mut().clear();
            window(&seen, |_| None, two_unpaired)
        },
        &Control {
            key: &|rt| key_of(rt, PAIR),
            readies: false,
            question: "Pair two of your computers with each other",
            sent: &|_| ops(&seen).len(),
        },
    );
}
