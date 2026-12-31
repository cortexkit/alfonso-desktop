//! Each step of a computer's row stands in sight when it comes up, with its
//! main button, on a small window and under a long list.

use alfonso_core::setup::join::samples::recording;
use alfonso_core::wire::computers::{DeviceEvent, HubConflict, Share};

use super::*;
use crate::screen_tests::rect_of;
use crate::source::main_computer::Script;

const SIZES: [(f32, f32); 2] = [(1440., 900.), (980., 640.)];

/// The window with the unpaired computer's row open, the last of ten.
fn far_down(size: (f32, f32), seen: &CallsSeen) -> Runtime<App> {
    let mut rt = unpaired_in(size, seen);
    rt.update(|s, _| {
        if let Some(Ok(list)) = &mut s.data.computers.read {
            let one = list.devices[0].clone();
            let more = (0..9).map(|n| Candidate {
                fingerprint: format!("{n:032x}"),
                name: format!("Computer {n}"),
                ..one.clone()
            });
            list.devices.splice(0..0, more);
        }
    });
    settle(&mut rt, 3);
    rt
}

fn state_of(rt: &mut Runtime<App>, state: &str) {
    rt.update(|s, _| {
        if let Some(Ok(list)) = &mut s.data.computers.read {
            let last = list.devices.iter_mut().find(|c| c.fingerprint == id());
            last.unwrap().state = state.into();
        }
    });
    settle(rt, 2);
}

fn snapshot(rt: &mut Runtime<App>, change: impl FnOnce(&mut Device)) {
    rt.update(|s, _| {
        let mut inventory = s.data.computers.inventory.clone().unwrap();
        change(&mut inventory.devices[0]);
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    });
    settle(rt, 3);
}

/// Asserts that a button `label` lies inside the pane, whole. The account's
/// card above can have one of the same name, scrolled out of sight.
fn in_sight(rt: &Runtime<App>, step: &str, label: &str) {
    let pane = rect_of(rt, &pane_key(pane_id(rt))).unwrap();
    let all = rt.elements().into_iter();
    let buttons: Vec<[f32; 4]> = all
        .filter(|e| e.label.as_deref() == Some(label) && e.focusable && !e.exiting)
        .map(|e| e.rect)
        .collect();
    let inside =
        |button: &[f32; 4]| button[1] >= pane[1] && button[1] + button[3] <= pane[1] + pane[3];
    assert!(
        buttons.iter().any(inside),
        "{step}: {label} at {buttons:?} is out of the pane {pane:?}"
    );
}

fn offset(rt: &Runtime<App>) -> f32 {
    let key = format!("computers-{}", pane_id(rt));
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
        .unwrap()
        .scrolled[1]
}

/// Six things the computer may do here, with long names.
fn shares() -> Vec<Share> {
    (0..6)
        .map(|n| Share {
            module: "vault-test".into(),
            share: format!("share-{n}"),
            label: format!("Use the saved sign-ins and secrets of project number {n} here"),
            enabled: true,
            needs_review: false,
        })
        .collect()
}

/// From the pairing to the last step, each step's main button lies inside
/// the pane once it has come up.
#[test]
fn onward_each_steps_main_button_comes_into_sight() {
    for size in SIZES {
        let seen = CallsSeen::default();
        let mut rt = far_down(size, &seen);
        rt.update(|s, _| {
            s.main_computer_run.script = Some(Script::default());
            *s.data.hub_commands = Some(true);
        });
        press(&mut rt, Key::End);
        press(&mut rt, Key::Left);
        press(&mut rt, Key::Right);
        settle(&mut rt, 4);
        in_sight(&rt, "unpaired", &format!("Pair with {NAME}"));
        key(&mut rt, "p");
        settle(&mut rt, 3);
        in_sight(&rt, "waiting", "Cancel");
        notice(&mut rt, code());
        settle(&mut rt, 3);
        in_sight(&rt, "code", "They match");
        key(&mut rt, "m");
        // Paired: both computers have something, so the person chooses.
        snapshot(&mut rt, |device| {
            device.shares = Some(shares());
            device.hub_conflict = Some(HubConflict {
                their_hub_fingerprint: id(),
                their_hub_name: Some(NAME.into()),
            });
        });
        notice(
            &mut rt,
            wire::Step::Paired {
                name: NAME.into(),
                typed: false,
                took_place_of: None,
            },
        );
        state_of(&mut rt, "paired");
        wait_until(&mut rt, "finding out", |rt| {
            shows(rt, "Checking which computer leads…")
        });
        rt.update(|s, _| s.main_computer_run.play(recording("not-now"), 0, 3, None));
        rt.frame(21.);
        settle(&mut rt, 4);
        in_sight(&rt, "choice", &format!("Join {NAME}"));
        press(&mut rt, Key::Escape);
        settle(&mut rt, 4);
        // The choice went to the top of the page, and the row went on.
        assert!(shows(&rt, NEXT), "the row didn't go on");
        in_sight(&rt, "add the app", "Pair this app");
        in_sight(&rt, "add the app", "Show all");
        app_granted(&mut rt);
        approvals_read(&mut rt);
        settle(&mut rt, 4);
        in_sight(&rt, "set up", "Set up");
        approvals_on(&mut rt);
        settle(&mut rt, 4);
        in_sight(&rt, "ready", "Done");
    }
}

/// The step in which Alfonso isn't in the account yet: what the computer may
/// do stays folded, so the button stays by its sentence, and v opens the
/// list without moving the page.
#[test]
fn onward_the_list_folds_so_that_the_button_stays_near() {
    for size in SIZES {
        let seen = CallsSeen::default();
        let mut rt = far_down(size, &seen);
        rt.update(|s, _| {
            s.panes.computers.account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        });
        press(&mut rt, Key::End);
        press(&mut rt, Key::Left);
        press(&mut rt, Key::Right);
        key(&mut rt, "p");
        notice(&mut rt, code());
        key(&mut rt, "m");
        snapshot(&mut rt, |device| device.shares = Some(shares()));
        computers_paired(&mut rt);
        state_of(&mut rt, "paired");
        settle(&mut rt, 4);
        in_sight(&rt, "join", "Join your account");
        assert!(shows(
            &rt,
            "Test workshop can now do 6 things on Test station."
        ));
        read_it(&mut rt);
        let before = offset(&rt);
        key(&mut rt, "v");
        settle(&mut rt, 4);
        assert!(labelled(&rt, "Show less").is_some());
        assert!((offset(&rt) - before).abs() < 1., "a line moved the page");
    }
}

/// A step that comes up while the person scrolls waits until they are done.
#[test]
fn onward_a_new_step_doesnt_move_the_page_under_the_persons_hand() {
    let seen = CallsSeen::default();
    let mut rt = far_down((980., 640.), &seen);
    press(&mut rt, Key::End);
    press(&mut rt, Key::Left);
    press(&mut rt, Key::Right);
    key(&mut rt, "p");
    settle(&mut rt, 4);
    let [x, y, w, h] = rect_of(&rt, &pane_key(pane_id(&rt))).unwrap();
    rt.wheel(x + w / 2., y + h / 2., 60.);
    settle(&mut rt, 1);
    let there = offset(&rt);
    notice(&mut rt, code());
    settle(&mut rt, 3);
    assert!((offset(&rt) - there).abs() < 1., "the page moved");
    wait(&mut rt, 1.2);
    in_sight(&rt, "code", "They match");
}
