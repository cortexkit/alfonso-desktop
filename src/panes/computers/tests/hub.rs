//! The cards about the hub above the list of computers, over Callosum's
//! recorded replies: the pairing card's button opens the hub's pairing once
//! through the input gate, by pointer or by Enter on its cursor stop, and a
//! card about two hubs names its commands only once the daemon says it has
//! them.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::computers::hub as cards;
use alfonso_core::wire::{
    Op,
    computers::{Device, DeviceEvent, HubConflict, UnpairedHub},
};
use serde_json::Value;
use subc_client_rs::CallError;

use super::*;

/// Build box's pairing id, as Callosum's recorded list of computers has it:
/// a computer this one can pair with, here the hub the others use.
const BOX: &str = "02d449a31fbb267c8f352e9968a79e3e";

type Seen = Rc<RefCell<Vec<Op>>>;

/// Callosum's recorded reply to opening a pairing window with Build box.
fn recorded(op: Op) -> Option<Result<Vec<u8>, CallError>> {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/computer-pairing-ops-v12/cases.json"
    ))
    .unwrap();
    let case = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "computer_open_success")
        .unwrap();
    (op == Op::CallosumPairOpen).then(|| Ok(serde_json::to_vec(&case["reply"]).unwrap()))
}

/// Changes the recorded inventory as Callosum's next snapshot would.
fn snapshot(s: &mut App, change: impl FnOnce(&mut alfonso_core::wire::computers::Inventory)) {
    let mut inventory = s.data.computers.inventory.clone().unwrap();
    change(&mut inventory);
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(inventory));
}

/// The Computers place from Callosum's recorded replies, in a settled
/// window with the pane focused, where Build box is the hub this computer
/// isn't paired with. Every call is kept in `seen`.
fn window(seen: &Seen) -> Runtime<App> {
    let mut rt = window_of((1200., 1100.));
    let calls = Rc::clone(seen);
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.model.now = 4_000_000_008_000;
        snapshot(s, |inventory| {
            inventory.unpaired_hub = Some(UnpairedHub {
                fingerprint: BOX.into(),
                name: "Build box".into(),
                reason: None,
            });
        });
        s.computer_call = Some(Box::new(move |op, _, _| {
            calls.borrow_mut().push(op);
            recorded(op)
        }));
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 3);
    rt
}

/// Waits a few frames for `words` to show, as a whole line of text.
fn shown(rt: &mut Runtime<App>, words: &str) -> f32 {
    for _ in 0..10 {
        if let Some(top) = top_of(rt, words) {
            return top;
        }
        settle(rt, 1);
    }
    panic!("missing {words}");
}

fn opened_with_build_box() -> Operation {
    Operation {
        kind: "callosum.pairing_computer_open",
        target: BOX.into(),
        choice: "pair".into(),
    }
}

/// The card stands above the list; its button opens the pairing with the
/// hub once, through the gate, and opens the hub's row, where the pairing
/// shows. The button then rests and sends nothing more.
#[test]
fn computers_hub_pair_button_opens_the_hubs_pairing_once_through_the_gate() {
    let seen = Seen::default();
    let mut rt = window(&seen);
    let card = shown(&mut rt, cards::UNPAIRED_TITLE);
    shown(
        &mut rt,
        "Your other computers use Build box as their main computer. Until this computer is \
         paired with Build box, it shares no rooms, Fonso moves or memories with them.",
    );
    shown(&mut rt, cards::CODE_NOTE);
    assert!(card < shown(&mut rt, "This Mac"), "the card comes first");
    crate::gate::take_authorized();
    let at = labelled(&rt, "Pair with Build box").expect("the card's button");
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(*seen.borrow(), [Op::CallosumPairOpen]);
    assert_eq!(crate::gate::take_authorized(), [opened_with_build_box()]);
    shown(&mut rt, "Waiting for Build box");
    assert_eq!(pick_label(&rt).as_deref(), Some("Build box"));
    let resting = labelled(&rt, "Pairing with Build box\u{2026}").expect("the resting button");
    assert!(labelled(&rt, "Pair with Build box").is_none());
    click(&mut rt, resting);
    settle(&mut rt, 2);
    assert_eq!(seen.borrow().len(), 1, "a resting button sends nothing");
}

/// The card's button is the cursor's first stop, above this computer's row,
/// where the cursor starts; Enter on it opens the pairing as a click does.
#[test]
fn computers_hub_pair_button_is_the_first_cursor_stop_and_enter_presses_it() {
    let seen = Seen::default();
    let mut rt = window(&seen);
    let pane = pane_id(&rt);
    let key = crate::panes::computers::hub::pair_key(pane);
    let on_button = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .any(|item| item.item_selected && item.key.as_deref() == Some(key.as_str()))
    };
    assert_eq!(pick_label(&rt).as_deref(), Some("This Mac"));
    assert!(!on_button(&rt));
    press(&mut rt, Key::Up);
    assert!(on_button(&rt));
    assert_eq!(pick_label(&rt), None);
    press(&mut rt, Key::Down);
    assert_eq!(pick_label(&rt).as_deref(), Some("This Mac"));
    press(&mut rt, Key::End);
    press(&mut rt, Key::Home);
    assert!(on_button(&rt));
    crate::gate::take_authorized();
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(*seen.borrow(), [Op::CallosumPairOpen]);
    assert_eq!(crate::gate::take_authorized(), [opened_with_build_box()]);
    assert_eq!(pick_label(&rt).as_deref(), Some("Build box"));
    shown(&mut rt, "Waiting for Build box");
}

/// A paired computer that uses its own hub gets a card above the list. It
/// names the commands only once this computer's daemon lists the capability
/// that says `ck hub join` is installed; before the daemon has answered it
/// says neither that the command is there nor that it isn't.
#[test]
fn computers_hub_conflict_names_commands_only_once_the_daemon_lists_them() {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        // As people have the app until settling the main computer in it is
        // switched on.
        s.main_computer_run.switched_off = true;
    });
    let (paired, name) = {
        let list = rt
            .state
            .data
            .computers
            .read
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        let paired = list
            .devices
            .iter()
            .find(|c| c.state == "paired")
            .expect("a recorded paired computer");
        (paired.fingerprint.clone(), paired.name.clone())
    };
    rt.update(|s, _| {
        snapshot(s, |inventory| {
            // The paired computer's entry among this computer's devices,
            // naming its own hub.
            inventory
                .devices
                .retain(|device| device.fingerprint != paired);
            inventory.devices.push(Device {
                fingerprint: paired.clone(),
                name: Some(name.clone()),
                platform: Some("macos".into()),
                class: "computer".into(),
                trust: None,
                tunnel: "established".into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: Some(HubConflict {
                    their_hub_fingerprint: paired.clone(),
                    their_hub_name: None,
                }),
                ..Device::default()
            });
        });
    });
    settle(&mut rt, 3);
    let title = shown(
        &mut rt,
        &format!("Choose one main computer for This Mac and {name}"),
    );
    assert!(title < shown(&mut rt, "This Mac"), "the card comes first");
    let keep = "Keep this computer as the main computer";
    assert!(top_of(&rt, keep).is_none());
    assert!(top_of(&rt, cards::NOT_YET).is_none());

    rt.update(|s, _| *s.data.hub_commands = Some(false));
    shown(&mut rt, cards::NOT_YET);
    assert!(top_of(&rt, keep).is_none());

    rt.update(|s, _| *s.data.hub_commands = Some(true));
    shown(&mut rt, keep);
    shown(&mut rt, &format!("On {name}, run:"));
    shown(&mut rt, "ck hub join \"This Mac\"");
    shown(&mut rt, cards::CLOSING);
    assert!(top_of(&rt, cards::NOT_YET).is_none());
    let title = alfonso_core::panes::computers::main_computer::TITLE;
    assert!(
        top_of(&rt, title).is_none(),
        "the ck here is too old for it"
    );
}
