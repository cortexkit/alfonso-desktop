//! Letting another computer keep a sign-in, in a window over a recorded route
//! that stands for the vault: where "Move…" shows, what its dialog sends and
//! when it sends nothing, and what the row says while the sign-in is on its
//! way, once it is there, and after an answer that was lost.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{
    Effect, InventoryWatch, Read, ReadKind, WriteBody, WriteId, WriteKind,
};
use alfonso_core::sign_ins::uses::{self, Listing};
use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};
use rune::{Key, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{focused, key, pane_key, rect_of, text, wait, window_of, words};
use crate::dialog::Dialog;
use crate::panes::sign_ins::move_dialog::{CANCEL, MOVE, choice_key};
use crate::panes::sign_ins::moving::{move_key, stop_key};
use crate::panes::sign_ins::route::{self, Arrival, StandIn};
use crate::panes::sign_ins::{TITLE, scenes, wants_computers};
use crate::screen_tests::click;
use crate::state::App;

const SAMPLES: &str = include_str!("../../../../fixtures/login-move-v1-pretag/vectors.json");
const WORK: &str = "oauth:work";
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";
const CAN: &[&str] = &["login-move/v1"];

#[derive(Default)]
struct Recorded {
    writes: Vec<(WriteId, WriteKind, Value)>,
    reads: Vec<Read>,
    watch: Option<InventoryWatch>,
}

thread_local! {
    static RECORDED: RefCell<Recorded> = RefCell::default();
}

fn record(effect: Effect) {
    RECORDED.with_borrow_mut(|recorded| match effect {
        Effect::Write { id, kind, body } => {
            let WriteBody::Plain((_, _, body)) = body else {
                panic!("no secret belongs to a move");
            };
            let body = serde_json::from_slice(&body).unwrap();
            recorded.writes.push((id, kind, body));
        }
        Effect::Read(read) => recorded.reads.push(read),
        Effect::WatchInventory(watch) => recorded.watch = Some(watch),
        Effect::WatchSession(_) => {}
        Effect::AtHome { .. } => panic!("a sign-in move cannot be sent from a copy"),
        Effect::OpenPage(_) | Effect::CopyText(_) => panic!("a window effect went to the route"),
    });
}

fn writes() -> Vec<Value> {
    RECORDED.with_borrow(|recorded| {
        let writes = recorded.writes.iter();
        writes.map(|(_, _, body)| body["params"].clone()).collect()
    })
}

fn is_list(read: &&Read) -> bool {
    read.kind == ReadKind::List
}

fn list_reads() -> usize {
    RECORDED.with_borrow(|recorded| recorded.reads.iter().filter(is_list).count())
}

fn samples() -> Value {
    serde_json::from_str(SAMPLES).unwrap()
}

fn case(name: &str) -> Value {
    let samples = samples();
    let mut cases = samples["operator_op"].as_array().unwrap().iter();
    cases.find(|case| case["name"] == name).unwrap().clone()
}

fn on_its_way() -> Value {
    samples()["connectors_list_row"].clone()
}

fn kept_here() -> Value {
    let mut row = on_its_way();
    row.as_object_mut().unwrap().remove("moving");
    row
}

fn kept_on_studio() -> Value {
    let mut row = kept_here();
    row["home_computer"] = json!(member(STUDIO));
    row
}

fn member(fingerprint: &str) -> String {
    format!("fed-computer:{fingerprint}")
}

fn device(fingerprint: &str, name: &str, tunnel: &str) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some("macos".into()),
        class: "computer".into(),
        trust: Some("verified".into()),
        tunnel: tunnel.into(),
        ..Device::default()
    }
}

fn studio() -> Device {
    device(STUDIO, "Mac Studio", "established")
}

fn laptop() -> Device {
    device(LAPTOP, "Laptop", "established")
}

/// Connected Devices says that this computer is paired with `devices`.
fn pair(s: &mut App, devices: Vec<Device>) {
    s.data
        .apply_computer_devices(DeviceEvent::Snapshot(Inventory {
            devices,
            ..Inventory::default()
        }));
}

/// The module catalog says what the vault here can do.
fn declare(s: &mut App, provides: &[&str]) {
    declare_on(s, 1, provides);
}

fn declare_on(s: &mut App, link: u64, provides: &[&str]) {
    let modules = serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": "claustrum", "ready": true, "roles": [], "control_ops": [],
        "nonce_verified": true,
        "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
    }]}))
    .unwrap();
    s.data.local_vault.observe(link, Some(&modules));
}

/// The place over the recorded route, with `row` in the vault's list, open or
/// not, and paired with `devices`.
fn window(row: Value, open: bool, provides: &[&str], devices: Vec<Device>) -> Runtime<App> {
    RECORDED.with_borrow_mut(|recorded| *recorded = Recorded::default());
    let mut rt = window_of((1280., 800.));
    let id = row["id"].as_str().unwrap().to_owned();
    rt.update(|s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let (vault, watch) = scenes::inventory_and_watch(vec![row.clone()], false, Vec::new());
        let state = &mut *s.panes.sign_ins;
        state.vault = vault;
        state.run_effect = Some(|_, effect, _| record(effect));
        state.route.stand_in = Some(StandIn {
            link: Some(1),
            run: |_, effect, _| record(effect),
            home: |_, _| {},
        });
        record(Effect::WatchInventory(watch));
        route::opened_on_for_test(s, 1);
        route::open_for_test(s);
        declare(s, provides);
        pair(s, devices);
        if open {
            assert!(s.panes.sign_ins.vault.open_row(&id));
        }
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt.window_focus(true);
    rt.frame(0.);
    // Opening the page refreshes even a cached inventory. Move and Stop
    // cannot send a request until that read succeeds.
    wait(&mut rt, "the opening inventory read", |_| list_reads() == 1);
    relist(&mut rt, row);
    assert!(rt.state.panes.sign_ins.vault.rows_writable());
    rt
}

fn movable() -> Runtime<App> {
    window(kept_here(), true, CAN, vec![studio()])
}

fn listing(rt: &Runtime<App>) -> Listing {
    let rows = rt.state.panes.sign_ins.vault.rows().unwrap();
    Listing::new(uses::sections(&rows[0])[0], rows[0].id.as_str())
}

fn move_button(rt: &Runtime<App>) -> String {
    move_key(1, &listing(rt))
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rect_of(rt, key).is_some()
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| shows(rt, control));
    // A press of its own, not the second one of a double click.
    rt.frame(1.);
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

fn dialog_open(rt: &Runtime<App>) -> bool {
    let dialog = rt.state.windows.first().dialog.as_ref();
    matches!(dialog, Some(Dialog::MoveSignIn(_)))
}

/// Opens the dialog with the row's own button.
fn ask(rt: &mut Runtime<App>) {
    let button = move_button(rt);
    press(rt, &button);
    wait(rt, "the dialog opens", dialog_open);
    wait(rt, "its button shows", |rt| shows(rt, MOVE));
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
}

fn answer(rt: &mut Runtime<App>, reply: Result<Value, CallError>) {
    let (id, kind) = RECORDED.with_borrow(|recorded| {
        let (id, kind, _) = recorded.writes.last().unwrap();
        (*id, *kind)
    });
    let reply = reply.map(|reply| serde_json::to_vec(&reply).unwrap());
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(id, kind, reply), tx);
    });
    settle(rt);
}

fn lost() -> CallError {
    CallError::OutcomeUnknown("lost reply".into())
}

/// The last list read the place asked for, answered with `row`.
fn relist(rt: &mut Runtime<App>, row: Value) {
    let read = RECORDED.with_borrow(|recorded| {
        let mut reads = recorded.reads.iter().rev();
        reads.find(is_list).cloned().unwrap()
    });
    rt.update(move |s, tx| {
        let reply = serde_json::to_vec(&json!({"result": {"rows": [row]}})).unwrap();
        route::apply(s, Arrival::Read(read, Ok(reply)), tx);
    });
    settle(rt);
}

/// The list read again after the vault's watch said that it changed.
fn changed(rt: &mut Runtime<App>, row: Value) {
    let watch = RECORDED.with_borrow(|recorded| recorded.watch.unwrap());
    rt.update(move |s, tx| {
        let body = br#"{"kind":"changed","epoch":"test","seq":1,"version":"1"}"#.to_vec();
        route::apply(s, Arrival::Inventory(watch, body), tx);
    });
    relist(rt, row);
}

/// Nothing of it shows for a vault that doesn't say it can move a sign-in,
/// also when its list has a sign-in on its way.
#[test]
fn nothing_shows_until_the_vault_here_says_it_can() {
    let mut rt = window(kept_here(), true, &["connect-ref-bound/v1"], vec![studio()]);
    settle(&mut rt);
    let button = move_button(&rt);
    assert!(!shows(&rt, &button));
    assert!(!words(&rt, "Kept on"));
    assert!(!wants_computers(&rt.state), "nothing is followed for it");
    rt.update(|s, _| declare(s, CAN));
    wait(&mut rt, "the button shows", |rt| shows(rt, &button));
    assert!(words(&rt, "Kept on") && words(&rt, "This computer"));
    assert!(wants_computers(&rt.state));

    let mut rt = window(on_its_way(), true, &[], vec![studio()]);
    settle(&mut rt);
    assert!(!words(&rt, "On its way to Mac Studio"));
    assert!(!words(&rt, "Kept on"));
    let mut rt = window(kept_on_studio(), true, &[], vec![studio()]);
    settle(&mut rt);
    // The sample also has an added date on the same line.
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.split(" · ").any(|part| part == "Kept on Mac Studio"))
    }));
    assert!(!words(&rt, "Kept on"), "the header already says where");
    assert!(!words(&rt, "Move it from Mac Studio."));
}

#[test]
fn no_button_for_a_key_for_a_sign_in_kept_elsewhere_or_without_a_paired_computer() {
    let mut a_key = kept_here();
    a_key["kind"] = json!("api_key");
    let phone = Device {
        class: "phone".into(),
        ..studio()
    };
    let unpaired = Device {
        trust: Some("tombstoned".into()),
        ..studio()
    };
    for (why, row, devices) in [
        ("a key", a_key, vec![studio()]),
        ("no computer", kept_here(), vec![]),
        ("a phone", kept_here(), vec![phone]),
        ("one unpaired", kept_here(), vec![unpaired]),
    ] {
        let mut rt = window(row, true, CAN, devices);
        settle(&mut rt);
        assert!(!shows(&rt, &move_button(&rt)), "{why}");
        assert!(!words(&rt, "Kept on"), "{why}: no line that leads nowhere");
    }
    let mut rt = window(kept_on_studio(), true, CAN, vec![studio()]);
    settle(&mut rt);
    assert!(!shows(&rt, &move_button(&rt)));
    assert!(words(&rt, "Move it from Mac Studio."));
}

#[test]
fn one_press_sends_one_call_that_names_the_computer_the_button_names() {
    let mut rt = window(kept_here(), true, CAN, vec![studio(), laptop()]);
    ask(&mut rt);
    assert!(writes().is_empty(), "opening it sends nothing");
    press(&mut rt, MOVE);
    assert!(writes().is_empty(), "two to choose from and none chosen");
    press(&mut rt, &choice_key(&member(STUDIO)));
    wait(&mut rt, "the button names it", |rt| {
        words(rt, "Move to Mac Studio")
    });
    assert!(writes().is_empty(), "choosing sends nothing");
    press(&mut rt, MOVE);
    wait(&mut rt, "the call goes", |_| writes().len() == 1);
    assert_eq!(writes()[0], case("moved")["params"]);
    wait(&mut rt, "it says so", |rt| words(rt, "Moving\u{2026}"));
    press(&mut rt, MOVE);
    press(&mut rt, &choice_key(&member(LAPTOP)));
    assert_eq!(writes().len(), 1);

    answer(&mut rt, Ok(case("moved")["reply"].clone()));
    assert!(dialog_open(&rt), "until the list says so");
    relist(&mut rt, kept_on_studio());
    wait(&mut rt, "the dialog closes", |rt| !dialog_open(rt));
    assert!(words(&rt, "Moved. Mac Studio keeps it from now on."));
    assert_eq!(focused(&rt), Some(pane_key(1)));
    assert_eq!(writes().len(), 1);
}

/// With one computer to choose from it is chosen, and all of it works from the
/// keyboard. One that isn't connected can't be chosen.
#[test]
fn the_keyboard_chooses_and_a_computer_that_is_off_cant_be_chosen() {
    let off = device(LAPTOP, "Laptop", "closed:not_running");
    let mut rt = window(kept_here(), true, CAN, vec![studio(), off]);
    ask(&mut rt);
    assert!(words(&rt, "Move to Mac Studio"));
    assert!(words(
        &rt,
        "macOS \u{b7} Not connected. Has to be on for the move."
    ));
    press(&mut rt, &choice_key(&member(LAPTOP)));
    assert!(words(&rt, "Move to Mac Studio"));

    rt.update(|s, _| pair(s, vec![studio(), laptop()]));
    wait(&mut rt, "two can take it", |rt| words(rt, "Move"));
    let (first, second) = (choice_key(&member(LAPTOP)), choice_key(&member(STUDIO)));
    let wanted = first.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, wanted));
    wait(&mut rt, "a row has the keyboard", |rt| {
        focused(rt) == Some(first.clone())
    });
    key(&mut rt, Key::Down);
    wait(&mut rt, "the next one has it", |rt| {
        focused(rt) == Some(second.clone())
    });
    text(&mut rt, " ");
    wait(&mut rt, "Space chose it", |rt| {
        words(rt, "Move to Mac Studio")
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closes it", |rt| !dialog_open(rt));
    assert!(writes().is_empty());
}

/// A press on the button drawn for a computer that went off, got another name,
/// was unpaired or gave way to another since: it sends nothing, whether or not
/// the window was drawn again in between.
#[test]
fn a_computer_that_changed_between_drawing_and_pressing_sends_nothing() {
    let changes: [fn() -> Vec<Device>; 4] = [
        || vec![device(STUDIO, "Mac Studio", "closed:not_running")],
        || vec![device(STUDIO, "Attic", "established")],
        Vec::new,
        || vec![laptop()],
    ];
    for (at, change) in changes.into_iter().enumerate() {
        for drawn_again in [false, true] {
            let mut rt = movable();
            ask(&mut rt);
            rt.frame(1.);
            let [x, y, w, h] = rect_of(&rt, MOVE).unwrap();
            rt.pointer_move(x + w / 2., y + h / 2.);
            rt.pointer_down(x + w / 2., y + h / 2.);
            rt.update(|s, _| pair(s, change()));
            if drawn_again {
                settle(&mut rt);
            }
            rt.pointer_up(x + w / 2., y + h / 2.);
            settle(&mut rt);
            assert!(
                writes().is_empty(),
                "change {at}, drawn again {drawn_again}"
            );
        }
    }
    // The same press over nothing changed goes.
    let mut rt = movable();
    ask(&mut rt);
    press(&mut rt, MOVE);
    assert_eq!(writes().len(), 1);
}

/// The row alone says that it is on its way: nothing here was pressed, as
/// after the app started again or when another program made the move.
#[test]
fn a_sign_in_on_its_way_says_so_after_a_restart_and_stop_ends_it() {
    let mut rt = window(on_its_way(), false, CAN, vec![studio()]);
    wait(&mut rt, "the closed row says it", |rt| {
        words(rt, "On its way to Mac Studio")
    });
    rt.update(|s, _| assert!(s.panes.sign_ins.vault.open_row(WORK)));
    let waits = "Mac Studio hasn\u{2019}t answered yet. The sign-in goes on working for now.";
    wait(&mut rt, "the open row says more", |rt| words(rt, waits));
    let stop = stop_key(1, &listing(&rt));
    assert!(!shows(&rt, &move_button(&rt)));
    press(&mut rt, &stop);
    wait(&mut rt, "Stop sends", |_| writes().len() == 1);
    assert_eq!(writes()[0], case("stopped")["params"]);
    press(&mut rt, &stop);
    assert_eq!(writes().len(), 1, "once");
    answer(&mut rt, Ok(case("stopped")["reply"].clone()));
    relist(&mut rt, kept_here());
    let button = move_button(&rt);
    wait(&mut rt, "it can be moved again", |rt| shows(rt, &button));
    assert!(!words(&rt, "On its way to Mac Studio"));
    assert_eq!(writes().len(), 1);
}

/// Stop held down while the row changes under it stops no other move.
#[test]
fn stop_is_for_the_move_it_was_drawn_for() {
    let mut rt = window(on_its_way(), true, CAN, vec![studio(), laptop()]);
    let stop = stop_key(1, &listing(&rt));
    wait(&mut rt, "Stop shows", |rt| shows(rt, &stop));
    let [x, y, w, h] = rect_of(&rt, &stop).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    let mut another = on_its_way();
    another["moving"]["to"] = json!(member(LAPTOP));
    changed(&mut rt, another);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt);
    assert!(writes().is_empty());
}

#[test]
fn a_lost_answer_is_read_back_from_the_list_and_nothing_goes_again() {
    for (now, says) in [
        (on_its_way(), "On its way to Mac Studio"),
        (kept_on_studio(), "Moved. Mac Studio keeps it from now on."),
    ] {
        let mut rt = movable();
        ask(&mut rt);
        press(&mut rt, MOVE);
        let reads = list_reads();
        answer(&mut rt, Err(lost()));
        assert_eq!(list_reads(), reads + 1, "the list is read at once");
        assert!(dialog_open(&rt) && words(&rt, "Moving\u{2026}"));
        relist(&mut rt, now);
        wait(&mut rt, "the dialog closes", |rt| !dialog_open(rt));
        assert!(words(&rt, says), "{says}");
        assert_eq!(writes().len(), 1);
    }
    let mut rt = movable();
    ask(&mut rt);
    press(&mut rt, MOVE);
    answer(&mut rt, Err(lost()));
    relist(&mut rt, kept_here());
    assert!(dialog_open(&rt), "nothing changed, and the dialog says why");
    assert!(words(&rt, "The vault didn\u{2019}t answer in time."));
    assert!(words(&rt, "Move to Mac Studio"));
    assert_eq!(writes().len(), 1);
}

/// Why the vault didn't: in the dialog while it is open, and under the row
/// once it was closed before the answer. Each is said in one place.
#[test]
fn a_refusal_shows_in_the_dialog_or_under_the_row() {
    let old = "Update CortexKit on Mac Studio first.";
    let mut rt = movable();
    ask(&mut rt);
    press(&mut rt, MOVE);
    answer(&mut rt, Ok(case("older_vault")["reply"].clone()));
    let said = |rt: &Runtime<App>| {
        let elements = rt.elements();
        let said = elements.iter().filter(|e| !e.exiting);
        said.filter(|e| e.text.as_deref() == Some(old)).count()
    };
    assert!(dialog_open(&rt));
    assert_eq!(said(&rt), 1);
    press(&mut rt, CANCEL);
    wait(&mut rt, "it closes", |rt| !dialog_open(rt));
    assert_eq!(said(&rt), 0, "it was read");

    ask(&mut rt);
    press(&mut rt, MOVE);
    press(&mut rt, CANCEL);
    wait(&mut rt, "it closes before the answer", |rt| {
        !dialog_open(rt)
    });
    assert!(words(&rt, "Moving to Mac Studio\u{2026}"));
    answer(&mut rt, Ok(case("older_vault")["reply"].clone()));
    assert_eq!(said(&rt), 1);
    assert_eq!(writes().len(), 2, "one for each press");
}

/// The page stays as it is while a connection comes back, and a press made
/// meanwhile sends nothing.
#[test]
fn a_connection_that_goes_takes_nothing_from_the_page_and_sends_nothing() {
    let mut rt = movable();
    ask(&mut rt);
    let link = |rt: &mut Runtime<App>, link: Option<u64>| {
        rt.update(move |s, _| {
            let stand_in = s.panes.sign_ins.route.stand_in.as_mut();
            stand_in.unwrap().link = link;
        });
        settle(rt);
    };
    link(&mut rt, None);
    assert!(dialog_open(&rt));
    assert!(words(&rt, "Kept on") && words(&rt, "Move to Mac Studio"));
    press(&mut rt, MOVE);
    assert!(writes().is_empty());

    // The next connection's vault hasn't said yet what it can do.
    link(&mut rt, Some(2));
    relist(&mut rt, kept_here());
    assert!(words(&rt, "Kept on") && words(&rt, "Move to Mac Studio"));
    press(&mut rt, MOVE);
    assert!(writes().is_empty());
    rt.update(|s, _| declare_on(s, 2, CAN));
    settle(&mut rt);
    press(&mut rt, MOVE);
    assert_eq!(writes().len(), 1);
}

/// A window that a script drives sends nothing.
#[test]
fn a_window_that_only_looks_moves_nothing() {
    let mut rt = movable();
    ask(&mut rt);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, MOVE);
    assert!(writes().is_empty());
}
