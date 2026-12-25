//! What the Computers page draws from Callosum's `online` and `last_seen_ms`
//! on the account's computers: an unpaired row's heading and hollow dot, a
//! paired row's own link state, and the waiting strip's title as the watch
//! moves a computer in and out of reach of the account service.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::{
    gate::Gate,
    wire::{
        Op, SnapshotEvent,
        computers::{self, Candidate, Candidates, Device, DeviceEvent, Inventory},
        pairing as wire,
    },
};
use rune::{ElementInfo, Runtime};
use serde_json::Value;

use super::*;
use crate::source::computer_pairing;

const BOX: &str = "02d449a31fbb267c8f352e9968a79e3e";
const OFFICE: &str = "9f72ea0cf49536e3c66c787f705186df";
const ONLINE_ID: &str = "11111111111111111111111111111111";
const DATED_ID: &str = "22222222222222222222222222222222";
const PLAIN_ID: &str = "33333333333333333333333333333333";
const UNKNOWN_ID: &str = "44444444444444444444444444444444";
const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

fn case(id: &str) -> Value {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/computer-pairing-ops-v12/cases.json"
    ))
    .unwrap();
    cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap_or_else(|| panic!("missing pairing case {id}"))
        .clone()
}

fn candidate(id: &str, name: &str, platform: &str, state: &str) -> Candidate {
    Candidate {
        fingerprint: id.into(),
        name: name.into(),
        platform: platform.into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    }
}

fn device(fingerprint: &str, name: &str, tunnel: &str) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some("macos".into()),
        class: "computer".into(),
        trust: None,
        tunnel: tunnel.into(),
        carrier: None,
        last_seen: None,
        shares: Some(Vec::new()),
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    }
}

/// The status dot drawn in row `id`'s heading before its name.
fn row_dot(rt: &Runtime<App>, pane: u64, id: &str, name: &str) -> ElementInfo {
    let header =
        rect_of(rt, &format!("computers-{pane}-computer-{id}")).expect("the row's heading");
    let elements = rt.elements();
    let name_node = elements
        .iter()
        .find(|el| {
            el.text.as_deref() == Some(name)
                && !el.exiting
                && el.rect[1] >= header[1]
                && el.rect[1] + el.rect[3] <= header[1] + header[3] + 1.
        })
        .expect("the row's name");
    let dots: Vec<_> = elements
        .iter()
        .filter(|el| {
            el.radius > 0.
                && !el.exiting
                && el.rect[0] > header[0]
                && el.rect[0] + el.rect[2] <= name_node.rect[0] + 0.5
                && el.rect[1] >= header[1] - 1.
                && el.rect[1] + el.rect[3] <= header[1] + header[3] + 1.
                && el.rect[2] < 12.
        })
        .collect();
    assert_eq!(
        dots.len(),
        1,
        "one status dot before {name}'s name: {:?}",
        dots.iter()
            .map(|d| (d.rect, d.radius, d.border_color))
            .collect::<Vec<_>>()
    );
    dots[0].clone()
}

fn row_names_top(rt: &Runtime<App>, names: &[&str]) -> Vec<f32> {
    names
        .iter()
        .map(|name| top_of(rt, name).unwrap_or_else(|| panic!("missing row {name}")))
        .collect()
}

fn assert_hollow(dot: &ElementInfo, ink_3: rune::Color) {
    assert_eq!(dot.border_color, Some(ink_3), "hollow dot has its border");
    assert_eq!(dot.fill.a, 0.0, "hollow dot has no fill");
}

#[test]
fn unpaired_rows_draw_their_online_state_with_hollow_dots_and_keep_their_order() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.model.now = NOW;
        let mut online = candidate(ONLINE_ID, "Online box", "linux", "available");
        online.online = Some(true);
        let mut offline_dated = candidate(DATED_ID, "Offline dated", "linux", "available");
        offline_dated.online = Some(false);
        offline_dated.last_seen_ms = Some(NOW - 3 * DAY);
        let mut offline_plain = candidate(PLAIN_ID, "Offline plain", "windows", "available");
        offline_plain.online = Some(false);
        let unknown = candidate(UNKNOWN_ID, "Unknown box", "macos", "available");
        let mut office = candidate(OFFICE, "Office Mac", "macos", "paired");
        office.online = Some(false);
        office.last_seen_ms = Some(NOW - 3 * DAY);
        let mut removed = candidate("removed-5", "Old laptop", "windows", "unavailable");
        removed.online = Some(false);
        s.data.computers.apply_read(Ok((
            Candidates {
                registry: "synced".into(),
                automatic_shares: Some(Vec::new()),
                // The online row stands first among unpaired ones so a sort
                // by `online` would move it.
                devices: vec![
                    office,
                    online,
                    offline_dated,
                    offline_plain,
                    unknown,
                    removed,
                ],
            },
            Vec::new(),
        )));
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(Inventory {
                fingerprint: Some("a0289810032eb417274eebc4a38e6899".into()),
                name: Some("This Mac".into()),
                devices: vec![device(OFFICE, "Office Mac", "established")],
                unpaired_hub: None,
                local_network_refused: false,
                ..Inventory::default()
            }));
    });
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 3);

    // Paired first, then unpaired rows in the account's order, never sorted
    // by `online`.
    let names = [
        "Office Mac",
        "Online box",
        "Offline dated",
        "Offline plain",
        "Unknown box",
    ];
    let tops = row_names_top(&rt, &names);
    assert!(
        tops.windows(2).all(|pair| pair[0] < pair[1]),
        "rows are out of order: {tops:?}"
    );
    for (name, summary) in [
        ("Office Mac", "macOS · Connected"),
        ("Online box", "Linux · Not paired"),
        (
            "Offline dated",
            "Linux · Not paired · Offline, last seen 3 days ago",
        ),
        ("Offline plain", "Windows · Not paired · Offline"),
        ("Unknown box", "macOS · Not paired"),
    ] {
        let node = rt
            .elements()
            .into_iter()
            .find(|el| el.text.as_deref() == Some(summary) && !el.exiting)
            .unwrap_or_else(|| panic!("missing summary {summary}"));
        assert!(!node.text_cut, "summary is cut off: {summary}");
        assert!(
            rt.elements().iter().any(|el| el.role == "button"
                && el.label.as_deref() == Some(format!("{name}, {summary}").as_str())
                && el.expanded == Some(false)),
            "{name}'s row speaks its summary"
        );
    }
    assert!(top_of(&rt, "Old laptop").is_none());

    // Every unpaired row keeps the hollow not-paired dot whatever `online`
    // says; the paired row's dot is filled from its own link.
    let ink_3 = rt.state.palette.ink_3;
    let ok = rt.state.palette.ok;
    for (id, name) in [
        (ONLINE_ID, "Online box"),
        (DATED_ID, "Offline dated"),
        (PLAIN_ID, "Offline plain"),
        (UNKNOWN_ID, "Unknown box"),
    ] {
        assert_hollow(&row_dot(&rt, pane, id, name), ink_3);
    }
    let office_dot = row_dot(&rt, pane, OFFICE, "Office Mac");
    assert_eq!(office_dot.fill, ok);
    assert_eq!(office_dot.border_color, None);

    // Open the online row's strip, then let a watch notice report it offline
    // with a timestamp in the future: its heading changes while open, and a
    // closed sibling's heading changes beside it, neither moving its name.
    let online_header = rect_of(&rt, &format!("computers-{pane}-computer-{ONLINE_ID}")).unwrap();
    click(&mut rt, online_header);
    settle(&mut rt, 2);
    assert!(labelled(&rt, "Pair with Online box").is_some());
    assert_eq!(
        top_of(&rt, "Online box"),
        Some(tops[1]),
        "row moved on open"
    );
    let mut next = rt
        .state
        .data
        .computers
        .read
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .clone();
    let online_row = next
        .devices
        .iter_mut()
        .find(|c| c.fingerprint == ONLINE_ID)
        .unwrap();
    online_row.online = Some(false);
    online_row.last_seen_ms = Some(NOW + 10 * 60_000);
    let dated_row = next
        .devices
        .iter_mut()
        .find(|c| c.fingerprint == DATED_ID)
        .unwrap();
    dated_row.online = Some(true);
    dated_row.last_seen_ms = None;
    rt.update(|s, _| {
        s.data
            .apply_computer_candidates(SnapshotEvent::Notice(next, Vec::new()));
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Linux · Not paired · Offline, last seen just now").is_some());
    assert!(top_of(&rt, "Linux · Not paired · Offline, last seen 3 days ago").is_none());
    assert!(top_of(&rt, "Windows · Not paired · Offline").is_some());
    assert!(labelled(&rt, "Pair with Online box").is_none());
    assert!(top_of(&rt, "This computer isn't connected, last seen just now. Turn it on and check that CortexKit runs there, then pair it here.").is_some());
    assert_hollow(&row_dot(&rt, pane, ONLINE_ID, "Online box"), ink_3);
    let tops_after = row_names_top(&rt, &names);
    assert!(
        tops_after.windows(2).all(|pair| pair[0] < pair[1]),
        "watch changes to `online` reordered the rows: {tops_after:?}"
    );
}

fn pairing_window() -> (Runtime<App>, Rc<RefCell<Vec<Op>>>) {
    let mut rt = window_of((1200., 1100.));
    let seen: Rc<RefCell<Vec<Op>>> = Rc::new(RefCell::new(Vec::new()));
    let ops = Rc::clone(&seen);
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.model.now = 4_000_000_008_000;
        s.computer_call = Some(Box::new(move |op, _body, _deadline| {
            ops.borrow_mut().push(op);
            match op {
                Op::CallosumPairOpen => Some(Ok(serde_json::to_vec(
                    &case("computer_open_success")["reply"],
                )
                .unwrap())),
                Op::CallosumPairCancel => Some(Ok(b"{}".to_vec())),
                _ => None,
            }
        }));
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 3);
    (rt, seen)
}

fn open_build_box(rt: &mut Runtime<App>) {
    let pane = pane_id(rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(rt, 2);
    press(rt, Key::Down);
    press(rt, Key::Down);
    press(rt, Key::Enter);
    settle(rt, 2);
    assert_eq!(pick_label(rt).as_deref(), Some("Build box"));
}

fn key(rt: &mut Runtime<App>, letter: &str) {
    press(rt, Key::Text(letter.into()));
    settle(rt, 2);
}

/// Sets Build box's `online` in the held candidate list through the same
/// entry point the live watch's notices take.
fn set_box_online(rt: &mut Runtime<App>, online: Option<bool>) {
    let mut list = rt
        .state
        .data
        .computers
        .read
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .clone();
    let row = list
        .devices
        .iter_mut()
        .find(|c| c.fingerprint == BOX)
        .unwrap();
    row.online = online;
    row.last_seen_ms = None;
    rt.update(|s, _| {
        s.data
            .apply_computer_candidates(SnapshotEvent::Notice(list, Vec::new()));
    });
    settle(rt, 3);
}

#[test]
fn an_offline_unpaired_computer_only_offers_pairing_once_it_comes_online() {
    let (mut rt, seen) = pairing_window();
    set_box_online(&mut rt, Some(false));
    open_build_box(&mut rt);
    assert!(top_of(&rt, "Linux · Not paired · Offline").is_some());
    let note = "This computer isn't connected. Turn it on and check that CortexKit runs there, then pair it here.";
    assert!(top_of(&rt, note).is_some());
    assert!(top_of(&rt, "Build box isn\u{2019}t paired with This Mac.").is_none());
    assert!(labelled(&rt, "Pair with Build box").is_none());
    assert!(top_of(&rt, "Pairing id").is_none());
    crate::gate::take_authorized();
    key(&mut rt, "p");
    assert!(seen.borrow().is_empty());
    assert!(crate::gate::take_authorized().is_empty());

    set_box_online(&mut rt, Some(true));
    assert!(top_of(&rt, note).is_none());
    assert!(top_of(&rt, "Build box isn\u{2019}t paired with This Mac.").is_some());
    assert!(labelled(&rt, "Pair with Build box").is_some());
    key(&mut rt, "p");
    assert_eq!(*seen.borrow(), vec![Op::CallosumPairOpen]);
    assert_eq!(
        crate::gate::take_authorized(),
        [alfonso_core::gate::Operation {
            kind: "callosum.pairing_computer_open",
            target: BOX.into(),
            choice: "pair".into(),
        }]
    );
}

#[test]
fn the_waiting_title_follows_the_candidate_watch_without_moving_cancel() {
    let (mut rt, _seen) = pairing_window();
    open_build_box(&mut rt);
    key(&mut rt, "p");
    set_box_online(&mut rt, Some(false));
    let events = case("watch_live_to_paired")["events"]
        .as_array()
        .unwrap()
        .clone();
    let send_step = |rt: &mut Runtime<App>, event: &Value| {
        rt.update(|s, _| {
            let generation = s.data.computer_pairing.generation();
            let step = wire::step(&serde_json::to_vec(event).unwrap())
                .unwrap()
                .expect("a step this app knows");
            computer_pairing::arrive(&mut s.data, generation, Ok(step));
        });
        settle(rt, 2);
    };
    send_step(&mut rt, &events[0]);

    assert!(top_of(&rt, "Waiting for Build box to come online").is_some());
    assert!(top_of(&rt, "Waiting for Build box").is_none());
    let here = rt
        .state
        .data
        .computers
        .inventory
        .as_ref()
        .unwrap()
        .fingerprint
        .clone()
        .unwrap();
    let command = format!("ck callosum pair --computer {here}");
    let cancel = labelled(&rt, "Cancel").expect("Cancel while waiting");
    let command_y = top_of(&rt, &command).expect("the command");

    // Online by the watch: the offline words go and nothing moves.
    set_box_online(&mut rt, Some(true));
    assert!(top_of(&rt, "Waiting for Build box").is_some());
    assert!(top_of(&rt, "Waiting for Build box to come online").is_none());
    assert_eq!(
        labelled(&rt, "Cancel"),
        Some(cancel),
        "Cancel moved when online became true"
    );
    assert_eq!(top_of(&rt, &command), Some(command_y));

    // Offline again by the watch: the title changes back, Cancel stays put.
    set_box_online(&mut rt, Some(false));
    assert!(top_of(&rt, "Waiting for Build box to come online").is_some());
    assert!(top_of(&rt, "Waiting for Build box").is_none());
    assert_eq!(
        labelled(&rt, "Cancel"),
        Some(cancel),
        "Cancel moved when online became false"
    );
    assert_eq!(top_of(&rt, &command), Some(command_y));

    // Missing `online` (Callosum's `candidates_account_not_connected` shape,
    // no row carrying `online`): no offline title and nothing moves.
    let (cut_off, unreadable) = computers::list_reply(
        &serde_json::to_vec(&case("candidates_account_not_connected")["reply"]).unwrap(),
    )
    .unwrap();
    assert!(unreadable.is_empty());
    rt.update(|s, _| {
        s.data
            .apply_computer_candidates(SnapshotEvent::Notice(cut_off, Vec::new()));
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Waiting for Build box").is_some());
    assert!(top_of(&rt, "Waiting for Build box to come online").is_none());
    assert_eq!(
        labelled(&rt, "Cancel"),
        Some(cancel),
        "Cancel moved when online went missing"
    );
    assert_eq!(top_of(&rt, &command), Some(command_y));

    // And offline once more, then `Connecting`: the connecting title is
    // unchanged because a computer that connects is there.
    set_box_online(&mut rt, Some(false));
    assert!(top_of(&rt, "Waiting for Build box to come online").is_some());
    send_step(&mut rt, &events[1]);
    assert!(top_of(&rt, "Connecting to Build box\u{2026}").is_some());
    assert!(top_of(&rt, "Waiting for Build box to come online").is_none());
}
