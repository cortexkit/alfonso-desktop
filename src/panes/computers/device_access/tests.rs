use std::{cell::RefCell, rc::Rc};

use alfonso_core::{gate::Gate, wire::Op};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use super::{
    scenes::{PHONE, Story, stage},
    *,
};
use crate::screen_tests::{click, labelled, rect_of, top_of, window_of};

fn window(story: Story, height: f32) -> (Runtime<App>, u64) {
    let mut rt = window_of((958., height + 80.));
    let mut pane = 0;
    rt.update(|s, tx| {
        pane = stage(s, story);
        tx.focus(pane_key(pane), false);
    });
    (rt, pane)
}

fn press_key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn wait_for(rt: &mut Runtime<App>, words: &str) {
    for _ in 0..15 {
        if top_of(rt, words).is_some() {
            return;
        }
        rt.frame(0.016);
    }
    panic!("the pane did not show {words:?}");
}

fn hit(rt: &mut Runtime<App>, label: &str) {
    let rect = labelled(rt, label).unwrap_or_else(|| panic!("missing button {label:?}"));
    click(rt, rect);
    rt.frame(0.51);
}

#[test]
fn device_access_story_states_and_keyboard_disclosure() {
    for (story, height, words) in [
        (Story::Rest, 330., "PHONES AND APPS · 2"),
        (Story::Opened, 780., "What it may use on mac-garden"),
        (Story::Module, 1000., "List chat commands"),
        (
            Story::Off,
            1320.,
            "Also turns off: Send now, which needs Send a message.",
        ),
        (Story::Armed, 1320., "Press again to save"),
        (Story::ViewOnly, 1060., "29 changes not saved"),
        (Story::Custom, 780., "Use the Phone profile"),
        (
            Story::Refused,
            1300.,
            "Couldn’t save: Ada’s iPhone is no longer paired with mac-garden.",
        ),
        (
            Story::Nothing,
            380.,
            "No module on mac-garden offers it anything to switch.",
        ),
    ] {
        let (mut rt, pane) = window(story, height);
        wait_for(&mut rt, words);
        if story == Story::Rest {
            wait_for(&mut rt, "Phone · iOS · Connected");
            press_key(&mut rt, Key::Down);
            press_key(&mut rt, Key::Down);
            press_key(&mut rt, Key::Right);
            wait_for(&mut rt, "What it may use on mac-garden");
            assert_eq!(
                rt.state.windows.first().panes.computers.open(pane),
                Some(PHONE)
            );
        }
        if story == Story::Opened {
            press_key(&mut rt, Key::Down);
            press_key(&mut rt, Key::Right);
            wait_for(&mut rt, "View only");
            press_key(&mut rt, Key::Left);
            assert!(top_of(&rt, "View only").is_none());
        }
        if story == Story::Armed {
            press_key(&mut rt, Key::Escape);
            wait_for(&mut rt, "Save");
            assert!(rt.state.data.device_access.get(PHONE).unwrap().draft());
        }
        press_key(&mut rt, Key::Escape);
        assert_eq!(
            rt.state.windows.first().panes.computers.open(pane),
            None,
            "Esc closes the open device only after any arm is cleared"
        );
    }
}

#[test]
fn device_access_save_is_gated_and_return_sends_only_the_armed_changes() {
    let (mut rt, _) = window(Story::Off, 1320.);
    wait_for(&mut rt, "Save");
    let sent = Rc::new(RefCell::new(Vec::new()));
    let received = Rc::clone(&sent);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.computer_call = Some(Box::new(move |op, bytes, _| {
            received
                .borrow_mut()
                .push((op, serde_json::from_slice::<Value>(&bytes).unwrap()));
            None
        }));
    });
    crate::gate::take_authorized();
    hit(&mut rt, "Save");
    wait_for(&mut rt, "Press again to save");
    assert!(sent.borrow().is_empty(), "the first press sends no request");
    press_key(&mut rt, Key::Enter);
    let sent = sent.borrow();
    assert_eq!(sent.len(), 1, "Return sends the armed save once");
    assert_eq!(sent[0].0, Op::CallosumDeviceAccessSave);
    let params = &sent[0].1["params"];
    assert_eq!(params["fingerprint"], PHONE);
    assert_eq!(params["revision"], 1);
    assert_eq!(
        params["changes"],
        serde_json::json!([{"module":"chat","surface":"tool","name":"send","enabled":false}])
    );
    let gate = crate::gate::take_authorized();
    assert_eq!(gate.len(), 1, "the exact write must pass the input gate");
    assert_eq!(gate[0].choice, params.to_string());
}

#[test]
fn device_access_look_only_switches_are_local_and_reset_needs_two_presses() {
    let (mut rt, _) = window(Story::Opened, 1000.);
    wait_for(&mut rt, "Agent Coordination");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press_key(&mut rt, Key::Text(" ".into()));
    assert!(
        rt.state.data.device_access.get(PHONE).unwrap().draft(),
        "Space flips the locally shown module switch"
    );
    wait_for(&mut rt, "Undo changes");
    hit(&mut rt, "Undo changes");
    assert!(!rt.state.data.device_access.get(PHONE).unwrap().draft());

    let (mut rt, pane) = window(Story::Custom, 780.);
    wait_for(&mut rt, "Use the Phone profile");
    let sent = Rc::new(RefCell::new(Vec::new()));
    let received = Rc::clone(&sent);
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.computer_call = Some(Box::new(move |op, _, _| {
            received.borrow_mut().push(op);
            None
        }));
    });
    let reset = write_key(pane, PHONE, Control::Reset);
    for _ in 0..2 {
        let rect = rect_of(&rt, &reset).expect("look-only still draws the profile button");
        click(&mut rt, rect);
        rt.frame(0.51);
    }
    assert!(
        sent.borrow().is_empty(),
        "a look-only window can't reset the profile"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt.frame(0.51);
    hit(&mut rt, "Use the Phone profile");
    wait_for(&mut rt, "Press again to use the profile");
    assert!(sent.borrow().is_empty());
    hit(&mut rt, "Press again to use the profile");
    assert_eq!(*sent.borrow(), [Op::CallosumDeviceAccessReset]);
}

#[test]
fn the_profile_reset_beside_the_device_row_is_a_compact_command() {
    use crate::screen_tests::buttons::{COMPACT, assert_flat, command};
    use crate::ui::action::Weight;
    let (mut rt, pane) = window(Story::Custom, 780.);
    wait_for(&mut rt, "Use the Phone profile");
    let reset = write_key(pane, PHONE, Control::Reset);
    // A look-only window keeps the button in sight, dimmed and out of the
    // keyboard's way.
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    rt.frame(0.51);
    let dimmed = command(&mut rt, &reset);
    assert_eq!(dimmed.rect[3], COMPACT);
    assert!(dimmed.disabled && !dimmed.focusable);
    assert_eq!(dimmed.opacity, 0.55, "a disabled plain command is dimmed");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt.frame(0.51);
    assert_flat(&mut rt, &reset, Weight::Plain, COMPACT);
    // It stands in the device's row, beside the row's own disclosure.
    let row = rect_of(&rt, &format!("computers-{pane}-device-{PHONE}")).unwrap();
    let button = command(&mut rt, &reset).rect;
    assert!(button[1] >= row[1] && button[1] + button[3] <= row[1] + row[3] + 1.);
}

#[test]
fn device_access_watches_only_open_visible_rows_and_mounts_only_nearby_uses() {
    let (mut rt, pane) = window(Story::Long, 800.);
    wait_for(&mut rt, "View only");
    let pane_set = [(pane, Component::Computers)];
    for _ in 0..15 {
        if visible_devices(&rt.state, crate::state::FIRST, &pane_set).contains(PHONE) {
            break;
        }
        rt.frame(0.016);
    }
    assert!(
        visible_devices(&rt.state, crate::state::FIRST, &pane_set).contains(PHONE),
        "the open visible device asks for a watch"
    );
    assert!(
        visible_devices(&rt.state, crate::state::FIRST, &[]).is_empty(),
        "a different page does not keep a device watch"
    );
    let built = rt
        .elements()
        .iter()
        .filter(|item| item.role == "switch")
        .count();
    assert!(
        (1..80).contains(&built),
        "only nearby uses mount, but {built} switches mounted"
    );
    assert!(top_of(&rt, "Example use 999").is_none());
    press_key(&mut rt, Key::Escape);
    assert!(
        visible_devices(&rt.state, crate::state::FIRST, &pane_set).is_empty(),
        "a closed device doesn't keep its watch"
    );
}

#[test]
fn device_access_builds_only_uses_near_viewport() {
    use crate::screen_tests::kept_rows::List;

    let before = List::DeviceAccess.count();
    let (mut rt, _) = window(Story::Long, 800.);
    wait_for(&mut rt, "View only");
    let built = List::DeviceAccess.count() - before;
    assert!(
        (1..200).contains(&built),
        "opening the list must not build distant uses: built {built}"
    );
}
