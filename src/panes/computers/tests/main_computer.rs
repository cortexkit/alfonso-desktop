//! Settling the main computer in a window, over CortexKit's recorded lines:
//! one press on Join runs one join, by pointer or by key, and only for what
//! the person was shown.

use alfonso_core::gate::Gate;
use alfonso_core::panes::computers::main_computer as rules;
use alfonso_core::setup::join::samples::recording;
use alfonso_core::wire::computers::{Device, DeviceEvent, HubConflict, Inventory};

use super::*;
use crate::source::main_computer::Script;

const LAPTOP: &str = "a94e3b17c0d258f671ab9e04d3c5620f";
const SERVER: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const JOIN: &str = "Join server";

#[test]
fn computers_resume_go_on_stays_put_during_typing_or_scrolling() {
    for typing in [true, false] {
        let mut rt = window_of((980., 640.));
        rt.update(|s, _| {
            let (_, scene) = super::super::main_computer::scenes::SCENES
                .iter()
                .find(|(name, _)| *name == "computers-main-failed-later")
                .unwrap();
            scene(s);
            if let Some(Ok(list)) = &mut s.data.computers.read {
                let template = list.devices[0].clone();
                list.devices.extend((1..25).map(|id| Candidate {
                    fingerprint: format!("{id:032x}"),
                    name: format!("Computer {id}"),
                    ..template.clone()
                }));
            }
        });
        settle(&mut rt, 4);
        let pane = pane_id(&rt);
        let scroll = format!("computers-{pane}");
        let target = rt
            .state
            .data
            .main_computer
            .cards(&rt.state.data.computers, &rt.state.data.computer_pairing)
            .into_iter()
            .find(|card| {
                card.buttons()
                    .iter()
                    .any(|button| button.action == rules::Action::GoOn)
            })
            .expect("an unfinished main computer card")
            .hub;
        if typing {
            rt.update(|s, tx| {
                let window = s.windows.id_of(tx.window_key());
                crate::panes::computers::open_row(
                    s,
                    window,
                    pane,
                    alfonso_core::panes::computers::LOCAL_ROW,
                );
                crate::panes::computers::rename::show_for_scene(s, window, pane, "My laptop", true);
            });
            settle(&mut rt, 3);
            assert!(rt.elements().iter().any(|el| el.focused
                && el.key.as_deref() == Some(&crate::panes::computers::rename::field_key(pane))));
            rt.ime(rune::Ime::Commit(" at home".into()));
        }
        rt.update(|_, tx| tx.scroll_by(scroll.clone(), 0., -720.));
        settle(&mut rt, 2);
        if !typing {
            let [x, y, w, h] = rect_of(&rt, &scroll).unwrap();
            rt.wheel_event(rune::WheelEvent::new(0., -60.).at(x + w - 24., y + h / 2.));
            settle(&mut rt, 1);
        }
        rt.update(|s, _| s.panes.computers.resume_sight.paired(target.clone()));
        settle(&mut rt, 2);
        assert_eq!(
            rt.state.panes.computers.resume_sight.target(),
            Some(target.as_str()),
            "moved while {}",
            if typing { "typing" } else { "scrolling" }
        );
        if typing {
            press(&mut rt, Key::Escape);
        }
        rt.frame(1.2);
        settle(&mut rt, 3);
        assert_eq!(
            rt.state.panes.computers.resume_sight.target(),
            Some(target.as_str())
        );
        rt.update(|s, _| crate::pane_alone(s, Component::Board));
        settle(&mut rt, 2);
        rt.update(|s, _| crate::pane_alone(s, Component::Computers));
        settle(&mut rt, 4);
        assert!(rt.state.panes.computers.resume_sight.target().is_none());
        assert!(labelled(&rt, "Go on").is_some());
    }
}

fn device(conflict: bool) -> Device {
    Device {
        fingerprint: SERVER.into(),
        name: Some("server".into()),
        platform: Some("linux".into()),
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        introduced_by: None,
        proof: None,
        hub_conflict: conflict.then(|| HubConflict {
            their_hub_fingerprint: SERVER.into(),
            their_hub_name: Some("server".into()),
        }),
        ..Device::default()
    }
}

fn inventory(s: &mut App, conflict: bool) {
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(Inventory {
            fingerprint: Some(LAPTOP.into()),
            name: Some("laptop".into()),
            devices: vec![device(conflict)],
            unpaired_hub: None,
            hub: None,
            identity_in_use_elsewhere: false,
            local_network_refused: false,
            local_network_name: None,
            missing_links: None,
            introduction_rows_incomplete: false,
            companion: Default::default(),
        }));
}

/// laptop, paired with server, each its own main computer, with the page
/// shown, a program to play and the keyboard on the pane.
fn window() -> Runtime<App> {
    window_with(|_| {})
}

fn window_with(before: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        before(s);
        crate::pane_alone(s, Component::Computers);
        s.data.computers.apply_read(Ok((
            Candidates {
                registry: "synced".into(),
                automatic_shares: None,
                devices: vec![Candidate {
                    fingerprint: SERVER.into(),
                    name: "server".into(),
                    platform: "linux".into(),
                    state: "paired".into(),
                    online: None,
                    last_seen_ms: None,
                }],
            },
            vec![],
        )));
        inventory(s, true);
        *s.data.hub_commands = Some(true);
        s.main_computer_run.script = Some(Script::default());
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

fn script(rt: &Runtime<App>) -> &Script {
    rt.state.main_computer_run.script.as_ref().unwrap()
}

/// Plays the lines `from` to `through` of a recording, and the program's
/// exit after the last.
fn play(rt: &mut Runtime<App>, name: &str, from: usize, through: usize) {
    let lines = recording(name).lines().count();
    let exit = (through >= lines).then_some(0);
    rt.update(|s, _| {
        s.main_computer_run
            .play(recording(name), from, through, exit);
    });
    settle(rt, 3);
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

/// Past the time a button takes no press after it came up.
fn read_it(rt: &mut Runtime<App>) {
    rt.frame(0.6);
    settle(rt, 1);
}

/// The window with the program at its first question.
fn asked() -> Runtime<App> {
    let mut rt = window();
    assert_eq!(
        script(&rt).started,
        [["hub", "join", SERVER, "--stream"].map(str::to_owned)]
    );
    play(&mut rt, "one-stays-one-merges", 0, 3);
    shown(&mut rt, rules::TITLE);
    rt
}

const YES: &str = r#"{"type":"answer","id":1,"choice":0}"#;

fn hit(rt: &mut Runtime<App>, label: &str) {
    let at = labelled(rt, label).unwrap_or_else(|| panic!("missing {label}"));
    click(rt, at);
    settle(rt, 2);
}

/// The card's button, by pointer: the answer goes once, through the gate,
/// and the steps take the boxes' place. The second question is a press of
/// its own.
#[test]
fn main_computer_one_press_on_join_answers_the_program_once() {
    let mut rt = asked();
    let at = labelled(&rt, JOIN).expect("the box's button");
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(
        script(&rt).written.is_empty(),
        "a button that just came up took a press"
    );
    read_it(&mut rt);
    crate::gate::take_authorized();
    click(&mut rt, at);
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(script(&rt).written, [YES]);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(
        (passed[0].kind, passed[0].target.as_str()),
        ("hub.join", SERVER)
    );
    play(&mut rt, "one-stays-one-merges", 3, 5);
    shown(&mut rt, "Verify it's you on this computer.");
    shown(&mut rt, rules::GO_ON_WORKING);
    assert!(labelled(&rt, JOIN).is_none());
    play(&mut rt, "one-stays-one-merges", 5, 10);
    shown(&mut rt, "1 Fonso stays on this computer.");
    read_it(&mut rt);
    hit(&mut rt, "Go on");
    assert_eq!(script(&rt).written.len(), 2);
    play(&mut rt, "one-stays-one-merges", 10, 16);
    shown(&mut rt, "server is your main computer.");
    read_it(&mut rt);
    hit(&mut rt, "Done");
    assert!(top_of(&rt, "server is your main computer.").is_none());
    assert_eq!(script(&rt).started.len(), 1);
}

/// The keyboard alone reaches the card's button above the list, and Enter
/// presses it.
#[test]
fn main_computer_goes_by_keyboard_alone() {
    let mut rt = asked();
    read_it(&mut rt);
    let pane = pane_id(&rt);
    let on = |rt: &Runtime<App>, control: &str| {
        let key = crate::panes::computers::main_computer::control_key(
            pane,
            SERVER,
            control,
            crate::panes::computers::main_computer::Place::Top,
        );
        rt.elements()
            .into_iter()
            .any(|item| item.item_selected && item.key.as_deref() == Some(key.as_str()))
    };
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, Key::Up);
    assert!(on(&rt, "copy"));
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(clipboard.content().unwrap().text(), "ck hub join laptop");
    press(&mut rt, Key::Up);
    assert!(on(&rt, "join"));
    assert!(script(&rt).written.is_empty());
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(script(&rt).written, [YES]);
}

/// The connection the card was drawn over is another one by the time the
/// button is let go: nothing is sent. The same press on the card as it is
/// drawn now goes through.
#[test]
fn main_computer_a_press_on_what_has_changed_since_sends_nothing() {
    let mut rt = asked();
    read_it(&mut rt);
    let [x, y, w, h] = labelled(&rt, JOIN).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.frame(0.);
    rt.update(|s, _| {
        s.data.sign_ins_transport_epoch = Some(41);
        crate::shown::Shown::touch(&s.data.main_computer);
    });
    settle(&mut rt, 2);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt, 2);
    assert!(script(&rt).written.is_empty());
    read_it(&mut rt);
    hit(&mut rt, JOIN);
    assert_eq!(script(&rt).written, [YES]);
}

/// The other computer joins this one while the card is open: the card goes,
/// and the program's question is left.
#[test]
fn main_computer_the_card_goes_with_its_conflict() {
    let mut rt = asked();
    rt.update(|s, _| inventory(s, false));
    settle(&mut rt, 3);
    assert!(top_of(&rt, rules::TITLE).is_none());
    assert_eq!(script(&rt).closed, 1);
    assert!(script(&rt).written.is_empty());
}

/// A window a script drives shows the card and joins nothing.
#[test]
fn main_computer_a_window_a_script_drives_joins_nothing() {
    let mut rt = asked();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    read_it(&mut rt);
    hit(&mut rt, JOIN);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(script(&rt).written.is_empty());
}

/// Without a program to play, a sample window starts none, whatever it shows.
#[test]
fn main_computer_a_sample_window_starts_no_program() {
    let mut rt = window();
    rt.update(|s, _| s.main_computer_run.script = None);
    settle(&mut rt, 3);
    assert_eq!(rt.state.main_computer_run.live_attempts, 0);
}

/// This computer added another with a code, and nobody has pressed Continue there
/// yet. Its own main computer starts nothing here, over the window that says it is
/// added. Afterwards the page's card only asks.
#[test]
fn main_computer_starts_nothing_for_a_computer_being_added() {
    let row = |waiting_there: bool| {
        alfonso_core::wire::computer_add::adds(
            serde_json::json!({"offered": true, "adds": [{
                "request": "01J00000000000000000000002", "name": "server",
                "fingerprint": SERVER, "step": "added", "waiting_there": waiting_there,
            }]})
            .to_string()
            .as_bytes(),
        )
        .unwrap()
    };
    let mut rt = window_with(|s| s.data.computer_add.adds = Some(row(true)));
    rt.frame(30.);
    settle(&mut rt, 3);
    assert!(script(&rt).started.is_empty());
    assert!(labelled(&rt, JOIN).is_none());
    rt.update(|s, _| s.data.computer_add.adds = Some(row(false)));
    settle(&mut rt, 3);
    assert!(script(&rt).started.is_empty());
    rt.frame(121.);
    settle(&mut rt, 3);
    assert_eq!(
        script(&rt).started,
        [["hub", "join", SERVER, "--stream"].map(str::to_owned)]
    );
    assert!(script(&rt).written.is_empty());
}
