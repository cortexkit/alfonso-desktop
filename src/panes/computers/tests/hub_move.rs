//! Choosing a new main computer in a window, over Callosum's recorded reply:
//! one press on a computer's button runs one move, by pointer or by key, and
//! only for what the person was shown.

use alfonso_core::gate::Gate;
use alfonso_core::panes::computers::hub_move::{MAKE_MAIN, TAKES_A_WHILE, TITLE};
use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory, inventory};
use serde_json::{Value, json};

use super::*;
use crate::source::main_computer::Script;

const HERE: &str = "f05fcd1fe8d7be51f79bf91c6b7cf285";
const STUDIO: &str = "425ed4e4a36b30ea21b90e21c712c649";
const ATTIC: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const MAKE_STUDIO: &str = "Make it the main one: Studio";

/// Callosum's recorded reply after Workshop was removed from the account,
/// with Studio connected and Attic, which is off, beside it.
fn removed() -> Inventory {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/hub-conflicts-v1.3-pretag/cases-v1.3.json"
    ))
    .unwrap();
    let mut held = inventory(&serde_json::to_vec(&cases["removed"]).unwrap())
        .unwrap()
        .0;
    held.name = Some("Laptop".into());
    held.devices[0].tunnel = "established".into();
    held.devices.push(Device {
        fingerprint: ATTIC.into(),
        name: Some("Attic".into()),
        tunnel: "closed:not_running".into(),
        ..held.devices[0].clone()
    });
    held
}

fn snapshot(rt: &mut Runtime<App>, inventory: Inventory) {
    rt.update(|s, _| {
        let event = DeviceEvent::Snapshot(inventory);
        s.data.computers.apply_devices(event);
    });
    settle(rt, 3);
}

fn window() -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        let computers = Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: Vec::new(),
        };
        s.data.computers.apply_read(Ok((computers, vec![])));
        s.main_computer_run.script = Some(Script::default());
    });
    snapshot(&mut rt, removed());
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 3);
    rt
}

fn started(rt: &Runtime<App>) -> &[Vec<String>] {
    &rt.state.main_computer_run.script.as_ref().unwrap().started
}

/// Past the time a button takes no press after it came up.
fn read_it(rt: &mut Runtime<App>) {
    rt.frame(0.6);
    settle(rt, 1);
}

/// Waits until `words` show, a few frames at most.
fn shown(rt: &mut Runtime<App>, words: &str) {
    for _ in 0..20 {
        if top_of(rt, words).is_some() {
            return;
        }
        settle(rt, 1);
    }
    panic!("missing {words}");
}

fn hit(rt: &mut Runtime<App>, label: &str) {
    let at = labelled(rt, label).unwrap_or_else(|| panic!("missing {label}"));
    click(rt, at);
    settle(rt, 2);
}

/// What the program prints as it ends while Attic is off.
fn attic_is_off() -> String {
    json!({"computers": [
        {"name": "Laptop", "fingerprint": HERE, "this_computer": true, "state": "done"},
        {"name": "Studio", "fingerprint": STUDIO, "this_computer": false, "state": "done"},
        {"name": "Attic", "fingerprint": ATTIC, "this_computer": false, "state": "offline"},
    ], "new_hub_id": "00"})
    .to_string()
}

fn ends(rt: &mut Runtime<App>, number: u64, exit: i32, stdout: &str, stderr: &str) {
    rt.update(|s, _| {
        s.main_computer_run.play_move(number, exit, stdout, stderr);
        s.wake_for_poll();
    });
    settle(rt, 3);
}

#[test]
fn a_new_main_computer_takes_one_press_for_one_named_computer() {
    let mut rt = window();
    shown(&mut rt, TITLE);
    shown(&mut rt, "Not connected");
    assert!(labelled(&rt, "Make it the main one: Laptop").is_some());
    assert!(
        labelled(&rt, "Make it the main one: Attic").is_none(),
        "a computer that is off can't take over"
    );
    let at = labelled(&rt, MAKE_STUDIO).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(
        started(&rt).is_empty(),
        "a button that just came up took a press"
    );
    read_it(&mut rt);
    crate::gate::take_authorized();
    click(&mut rt, at);
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(
        started(&rt),
        [["hub", "move", STUDIO, "--json"].map(str::to_owned)]
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(
        (passed[0].kind, passed[0].target.as_str()),
        ("hub.move", STUDIO)
    );
    shown(&mut rt, "Making Studio your main computer\u{2026}");
    shown(&mut rt, TAKES_A_WHILE);
    assert!(labelled(&rt, MAKE_STUDIO).is_none());

    // Callosum names the new one long before the program has ended.
    let named = Inventory {
        hub: Some(STUDIO.into()),
        unpaired_hub: None,
        ..removed()
    };
    snapshot(&mut rt, named);
    shown(&mut rt, "Making Studio your main computer\u{2026}");
    ends(&mut rt, 1, 0, &attic_is_off(), "");
    shown(&mut rt, "Studio is your main computer.");
    shown(&mut rt, "Attic will follow when it\u{2019}s back.");
    read_it(&mut rt);
    hit(&mut rt, "Done");
    assert!(top_of(&rt, "Studio is your main computer.").is_none());
    assert_eq!(started(&rt).len(), 1);
}

#[test]
fn a_new_main_computer_goes_by_keyboard_alone() {
    let mut rt = window();
    read_it(&mut rt);
    let pane = pane_id(&rt);
    let on = |rt: &Runtime<App>, control: &str| {
        let key = crate::panes::computers::hub_move::control_key(pane, control);
        rt.elements()
            .into_iter()
            .any(|item| item.item_selected && item.key.as_deref() == Some(key.as_str()))
    };
    press(&mut rt, Key::Up);
    assert!(on(&rt, STUDIO), "Attic, which is off, is no stop");
    press(&mut rt, Key::Up);
    assert!(on(&rt, HERE));
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(
        started(&rt),
        [["hub", "move", HERE, "--json"].map(str::to_owned)]
    );
    ends(
        &mut rt,
        1,
        1,
        "",
        "Not moved: the target is unavailable. Try again when it reconnects.\n",
    );
    shown(&mut rt, "It didn\u{2019}t work. Nothing has changed.");
    shown(
        &mut rt,
        "The target is unavailable. Try again when it reconnects.",
    );
    // The buttons are back, and a press after the failure is a new one.
    read_it(&mut rt);
    hit(&mut rt, MAKE_STUDIO);
    assert_eq!(started(&rt).len(), 2);
    ends(&mut rt, 2, 1, "", "Not moved: the change was declined.\n");
    shown(&mut rt, TITLE);
    assert!(top_of(&rt, "It didn\u{2019}t work. Nothing has changed.").is_none());
}

/// Workshop's place was taken from another computer while the button was
/// held: the card goes, and letting go sends nothing.
#[test]
fn a_new_main_computer_that_another_one_chose_meanwhile_starts_nothing() {
    let mut rt = window();
    read_it(&mut rt);
    let [x, y, w, h] = labelled(&rt, MAKE_STUDIO).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.frame(0.);
    // The same card, over another connection to the service.
    rt.update(|s, _| {
        s.data.sign_ins_transport_epoch = Some(41);
        crate::shown::Shown::touch(&s.data.hub_move);
    });
    settle(&mut rt, 2);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt, 2);
    assert!(started(&rt).is_empty());
    let named = Inventory {
        hub: Some(ATTIC.into()),
        unpaired_hub: None,
        ..removed()
    };
    snapshot(&mut rt, named);
    assert!(top_of(&rt, TITLE).is_none(), "the card goes by itself");
}

#[test]
fn a_window_a_script_drives_makes_no_new_main_computer() {
    let mut rt = window();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    read_it(&mut rt);
    hit(&mut rt, MAKE_STUDIO);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(started(&rt).is_empty());
    assert!(top_of(&rt, MAKE_MAIN).is_some());
    // Without a program to play, a sample window starts none.
    rt.update(|s, _| s.main_computer_run.script = None);
    read_it(&mut rt);
    hit(&mut rt, MAKE_STUDIO);
    assert_eq!(rt.state.main_computer_run.live_attempts, 0);
}
