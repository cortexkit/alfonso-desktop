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
    window_sized(story, (958., height + 80.))
}

fn window_sized(story: Story, size: (f32, f32)) -> (Runtime<App>, u64) {
    let mut rt = window_of(size);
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

fn fully_visible(node: &rune::ElementInfo) -> bool {
    node.rect[2] > 0.
        && node.rect[3] > 0.
        && (node.rect[2] - node.visible[2]).abs() < 0.01
        && (node.rect[3] - node.visible[3]).abs() < 0.01
}

#[track_caller]
fn shown(rt: &Runtime<App>, matches: impl Fn(&rune::ElementInfo) -> bool) -> rune::ElementInfo {
    let node = rt
        .elements()
        .into_iter()
        .find(|node| !node.exiting && matches(node));
    let node = node.expect("expected control to be drawn");
    assert!(
        fully_visible(&node),
        "not fully in sight: {:?} at {:?}, visible {:?}",
        node.label,
        node.rect,
        node.visible
    );
    node
}

fn first_switch(rt: &mut Runtime<App>, state: &str) -> rune::ElementInfo {
    let label = format!("Agent Coordination, {state}");
    let matches = |node: &rune::ElementInfo| node.label.as_deref() == Some(label.as_str());
    for _ in 0..15 {
        if rt
            .elements()
            .iter()
            .any(|node| !node.exiting && matches(node))
        {
            return shown(rt, matches);
        }
        rt.frame(0.016);
    }
    panic!("the pane did not show {label:?}");
}

fn scroll_switches(rt: &mut Runtime<App>, scroll: &str, to_end: bool) {
    for _ in 0..15 {
        rt.update(|_, tx| {
            if to_end {
                tx.scroll_to_bottom_instant(scroll);
            } else {
                tx.scroll_to_instant(scroll, 0., 0.);
            }
        });
        rt.frame(0.016);
        // The last switch can already be mounted while the list still has
        // room to scroll. Measure the viewport, not the presence of that row.
        let reached = if to_end {
            rt.scroll_at_bottom(scroll) == Some(true)
        } else {
            rt.scroll_offset_f64(scroll)
                .is_some_and(|(_, y)| y.abs() < 0.01)
        };
        if reached {
            return;
        }
    }
    panic!(
        "the list did not reach its {}",
        if to_end { "end" } else { "start" }
    );
}

#[test]
fn device_access_unsaved_bar_stays_above_the_scrolling_list() {
    let (mut rt, pane) = window_sized(Story::Opened, (1280., 800.));
    let save = write_key(pane, PHONE, Control::Save);
    assert!(rect_of(&rt, &save).is_none());
    assert!(top_of(&rt, "Save when ready").is_none());
    let first = first_switch(&mut rt, "on");
    click(&mut rt, first.rect);
    wait_for(&mut rt, "Save");
    wait_for(&mut rt, "Save when ready");
    let save_y =
        |rt: &Runtime<App>| shown(rt, |node| node.key.as_deref() == Some(save.as_str())).rect[1];
    let initial = save_y(&rt);
    let scroll = format!("computers-{pane}");
    scroll_switches(&mut rt, &scroll, true);
    assert!((save_y(&rt) - initial).abs() < 0.01);
    let last = shown(&rt, |node| {
        node.label.as_deref() == Some("AI Model Routing, on")
    });
    let foot = rect_of(&rt, &format!("computers-{pane}-device-edits-{PHONE}")).unwrap();
    assert!(
        last.rect[1] + last.rect[3] <= foot[1],
        "the bar covers the last switch"
    );
    scroll_switches(&mut rt, &scroll, false);
    assert!((save_y(&rt) - initial).abs() < 0.01);
}

#[test]
fn device_access_unsaved_long_refusals_scroll_separately_from_switches() {
    use alfonso_core::wire::device_access::{Failure, Preview, Reason, Refusal, UseRef};

    let (mut rt, pane) = window_sized(Story::Opened, (980., 640.));
    let first = first_switch(&mut rt, "on");
    click(&mut rt, first.rect);
    rt.update(|s, _| {
        source::edit(&mut s.data, PHONE, |editor| {
            let ticket = editor.preview_request().expect("a switch changed");
            let refused = (0..30)
                .map(|i| Refusal {
                    target: UseRef {
                        module: "agents".into(),
                        surface: Some("tool".into()),
                        name: if i == 29 {
                            "asks_example_5".into()
                        } else {
                            format!("unknown_{i}")
                        },
                    },
                    reason: Reason::RequiresUnavailable,
                })
                .collect();
            editor.previewed(
                &ticket,
                Ok(Preview {
                    also_on: vec![],
                    also_off: vec![],
                    refused,
                    asks: false,
                }),
            );
        })
    });
    wait_for(&mut rt, "Can't turn on another requested use.");
    let details = details_key(pane, PHONE);
    let save = write_key(pane, PHONE, Control::Save);
    let save_at =
        |rt: &Runtime<App>| shown(rt, |node| node.key.as_deref() == Some(save.as_str())).rect;
    let initial = save_at(&rt);
    let [_, _, _, details_height] = rect_of(&rt, &details).unwrap();
    assert!((3. * DETAIL_LINE..=640. / 3.).contains(&details_height));
    assert_eq!(rt.scroll_at_bottom(&details), Some(false));

    let switches = format!("computers-{pane}");
    assert_eq!(rt.scroll_at_bottom(&switches), Some(false));
    scroll_switches(&mut rt, &switches, true);
    assert_eq!(save_at(&rt), initial);

    for _ in 0..10 {
        press_key(&mut rt, Key::Tab);
        if rt
            .elements()
            .iter()
            .any(|node| node.focused && node.key.as_deref() == Some(details.as_str()))
        {
            break;
        }
    }
    assert!(
        rt.elements()
            .iter()
            .any(|node| node.focused && node.key.as_deref() == Some(details.as_str()))
    );
    let last = |node: &rune::ElementInfo| {
        node.text
            .as_deref()
            .is_some_and(|text| text.starts_with("Can't turn on Example use 6."))
    };
    for _ in 0..15 {
        press_key(&mut rt, Key::End);
        rt.frame(0.016);
        if rt
            .elements()
            .iter()
            .any(|node| last(node) && fully_visible(node))
        {
            break;
        }
    }
    shown(&rt, last);
    assert!(rt.scroll_offset_f64(&details).is_some_and(|(_, y)| y > 0.));
    assert_eq!(save_at(&rt), initial);

    rt.update(|s, _| {
        source::edit(&mut s.data, PHONE, |editor| {
            let ticket = editor.preview_request().expect("the draft is still held");
            editor.previewed(&ticket, Err(Failure::Unknown));
        })
    });
    let problem = "Couldn't check these changes.";
    wait_for(&mut rt, problem);
    shown(&rt, |node| node.text.as_deref() == Some(problem));
    assert_eq!(rt.scroll_at_bottom(&details), Some(false));
    assert_eq!(save_at(&rt), initial);
}

#[test]
fn device_access_unsaved_closed_row_names_the_count_until_undo() {
    let (mut rt, pane) = window_sized(Story::Opened, (1280., 800.));
    let row = format!("computers-{pane}-device-{PHONE}");
    let scroll = format!("computers-{pane}");
    let save = write_key(pane, PHONE, Control::Save);
    rt.update(|_, tx| tx.scroll_to_bottom_instant(&scroll));
    wait_for(&mut rt, "AI Model Routing");
    let last = shown(&rt, |node| {
        node.label.as_deref() == Some("AI Model Routing, on")
    });
    click(&mut rt, last.rect);
    wait_for(&mut rt, "1 change not saved");
    press_key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, &save).is_none());
    let closed = shown(&rt, |node| node.key.as_deref() == Some(row.as_str()));
    assert_eq!(
        closed.label.as_deref(),
        Some("Ada’s iPhone, Phone · iOS · 1 change not saved")
    );
    let warning = shown(&rt, |node| {
        node.text.as_deref() == Some("1 change not saved")
    });
    assert_eq!(warning.text_color, Some(rt.state.palette.page_warning));
    click(&mut rt, closed.rect);
    wait_for(&mut rt, "Undo changes");
    hit(&mut rt, "Undo changes");
    assert!(rect_of(&rt, &save).is_none());
    assert!(top_of(&rt, "Save when ready").is_none());
    press_key(&mut rt, Key::Escape);
    wait_for(&mut rt, "Phone · iOS · Connected");
    assert!(top_of(&rt, "1 change not saved").is_none());
}

#[test]
fn device_access_unsaved_warning_outlasts_a_long_device_name() {
    let (mut rt, _) = window_sized(Story::Long, (1280., 800.));
    wait_for(&mut rt, "View only");
    rt.update(|s, _| {
        source::edit(&mut s.data, PHONE, |editor| {
            editor.toggle(Target::Module("approval".into()));
        });
    });
    press_key(&mut rt, Key::Escape);
    let words = "6 changes not saved";
    for width in [1280., 640.] {
        rt.set_viewport((width, 800.), 1.);
        crate::screen_tests::settle(&mut rt, 3);
        let warning = shown(&rt, |node| node.text.as_deref() == Some(words));
        assert!(
            !warning.text_cut,
            "the warning is shortened at {width} points"
        );
    }
}

#[test]
fn device_access_unsaved_close_and_quit_name_the_device_until_reverted() {
    use crate::dialog::before_closing;

    let (mut rt, _) = window_sized(Story::Opened, (1280., 800.));
    let close = |rt: &mut Runtime<App>, quit| {
        let mut asked = false;
        rt.update(|s, tx| {
            asked = if quit {
                before_closing::app(s, tx)
            } else {
                let window = s.windows.first_id();
                before_closing::window(s, window, tx)
            };
        });
        asked
    };
    assert!(!close(&mut rt, false));
    let first = first_switch(&mut rt, "on");
    click(&mut rt, first.rect);
    wait_for(&mut rt, "Save");
    for quit in [false, true] {
        assert!(close(&mut rt, quit));
        wait_for(&mut rt, alfonso_core::app_update::CLOSE_ALFONSO);
        wait_for(
            &mut rt,
            "What Ada’s iPhone may do is changed but not saved, and the change would be lost.",
        );
        hit(&mut rt, alfonso_core::app_update::KEEP_OPEN);
    }
    let first = first_switch(&mut rt, "off");
    click(&mut rt, first.rect);
    assert!(!rt.state.data.device_access[PHONE].draft());
    assert!(top_of(&rt, "Save").is_none());
    assert!(!close(&mut rt, false));
    assert!(!close(&mut rt, true));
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
fn device_access_a_computer_that_cant_ask_offers_to_set_that_up_and_keeps_the_choices() {
    let mut rt = window_of((1280., 800.));
    let mut pane = 0;
    rt.update(|s, tx| {
        pane = super::scenes::asked_stage(s, true);
        tx.focus(pane_key(pane), false);
    });
    wait_for(&mut rt, "Set up…");
    let offer = set_up_key(pane, PHONE);
    shown(&rt, |node| node.key.as_deref() == Some(offer.as_str()));
    // The sentence that tells the person to type a command gives way to it.
    assert!(top_of(&rt, "Run ck setup operator-prompt").is_none());
    let editor = |rt: &Runtime<App>| rt.state.data.device_access.get(PHONE).cloned().unwrap();
    let chosen = editor(&rt).shown();

    // Once this computer can ask, the refusal goes and the choices stay.
    rt.update(|s, _| {
        source::drop_cannot_ask(&mut s.data);
    });
    for _ in 0..15 {
        rt.frame(0.016);
    }
    assert!(rect_of(&rt, &offer).is_none());
    assert_eq!(editor(&rt).shown(), chosen);
    assert_eq!(editor(&rt).problem("mac-garden"), None);
    wait_for(&mut rt, "Save");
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

fn watched(rt: &Runtime<App>) -> bool {
    visible_devices(&rt.state).contains(PHONE)
}

fn wait_until_watched(rt: &mut Runtime<App>) {
    for _ in 0..15 {
        if watched(rt) {
            return;
        }
        rt.frame(0.016);
    }
    panic!("the open visible device asks for no watch");
}

#[test]
fn device_access_watches_only_open_visible_rows_and_mounts_only_nearby_uses() {
    let (mut rt, _) = window(Story::Long, 800.);
    wait_for(&mut rt, "View only");
    wait_until_watched(&mut rt);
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
    assert!(!watched(&rt), "a closed device doesn't keep its watch");

    let (mut rt, _) = window(Story::Long, 800.);
    wait_until_watched(&mut rt);
    rt.update(|s, _| s.show_view_keyed("Fleet"));
    assert!(!watched(&rt), "a different page keeps no device watch");
}

/// Every window's poll sets which devices are followed. Neither a window that
/// shows none, nor one that closes the same phone's row, may end what the
/// first window follows: its Save stays off until the phone's computer has
/// said what else the switches change, and that answer counts only while the
/// phone is followed.
#[test]
fn another_window_never_ends_the_watch_of_an_open_phone() {
    let (mut rt, pane) = window(Story::Opened, 800.);
    wait_until_watched(&mut rt);
    let first = rt.state.windows.first_id();
    rt.update(crate::windows::new_window);
    let second = rt.shared_window_keys()[0].to_owned();
    let in_sight = |s: &App, window: WindowId| {
        let visible = s.panes.computers.access_visible.borrow();
        visible.iter().any(|(at, ..)| *at == window)
    };
    let disclose = |rt: &mut Runtime<App>, open: Option<&str>| {
        rt.with_window(&second, |window| {
            window.update(|s, tx| {
                let which = tx.window_key();
                super::super::put_away(s, which, pane, open.map(str::to_owned));
            });
            for _ in 0..15 {
                window.frame(0.016);
            }
            let here = window.state.windows.id(window.window_key()).unwrap();
            in_sight(&window.state, here)
        })
        .expect("the second window is open")
    };
    assert!(disclose(&mut rt, Some(PHONE)), "both windows show the row");
    assert!(!disclose(&mut rt, None), "the second window closed it");
    assert!(in_sight(&rt.state, first));
    assert!(watched(&rt), "closing it there ended the first one's watch");

    rt.with_window(&second, |window| {
        window.update(|s, tx| s.open_view_keyed("Fleet", tx));
        window.frame(0.016);
    });
    assert!(watched(&rt), "a window on another page ended the watch");

    press_key(&mut rt, Key::Escape);
    assert!(!watched(&rt));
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

/// What a phone may do, changed and not saved, is lost when Alfonso closes.
/// The page stays with the switches, so the person can undo them there.
#[test]
fn device_access_unsaved_switches_hold_a_restart_until_they_are_undone() {
    use crate::module_health::recovery::restarted::{replaces_view, tests::holds_until};
    use alfonso_core::app_update::Unfinished;

    let (mut rt, _) = window(Story::Opened, 1000.);
    wait_for(&mut rt, "Agent Coordination");
    assert!(crate::unfinished::list(&rt.state).is_empty());
    press_key(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.data.device_access[PHONE].draft());
    let permissions = Unfinished::DevicePermissions("Ada’s iPhone".into());
    assert_eq!(
        crate::unfinished::list(&rt.state),
        std::slice::from_ref(&permissions)
    );
    holds_until(&mut rt, permissions, |rt| {
        assert!(!replaces_view(&rt.state, crate::state::FIRST));
        hit(rt, "Undo changes");
        assert!(!rt.state.data.device_access[PHONE].draft());
    });
}

/// Once the phone is no longer listed nothing shows its switches, so nothing
/// waits for them.
#[test]
fn switches_of_a_phone_that_is_gone_hold_nothing() {
    let (mut rt, _) = window(Story::Opened, 1000.);
    wait_for(&mut rt, "Agent Coordination");
    press_key(&mut rt, Key::Text(" ".into()));
    assert!(!crate::unfinished::list(&rt.state).is_empty());
    rt.update(|s, _| {
        let inventory = s.data.computers.inventory.as_mut().unwrap();
        inventory
            .devices
            .retain(|device| device.fingerprint != PHONE);
    });
    assert!(rt.state.data.device_access[PHONE].draft());
    assert!(crate::unfinished::list(&rt.state).is_empty());
}

mod versions {
    use std::collections::BTreeMap;

    use alfonso_core::wire::{
        computers::{AppVersion, Device, DeviceEvent},
        device_access::{Access, Class},
    };
    use rune::ElementInfo;

    use super::*;

    const V_PHONE: &str = "aa11aa11aa11aa11aa11aa11aa11aa11";
    const V_APP: &str = "bb22bb22bb22bb22bb22bb22bb22bb22";
    const NO_VER_PHONE: &str = "cc33cc33cc33cc33cc33cc33cc33cc33";

    fn version(version: &str, build: &str) -> AppVersion {
        AppVersion {
            version: version.into(),
            build: build.into(),
            seen_ms: 1_795_876_800_000,
        }
    }

    fn device(
        id: &str,
        name: &str,
        platform: &str,
        class: &str,
        app_version: Option<AppVersion>,
    ) -> Device {
        Device {
            fingerprint: id.into(),
            name: Some(name.into()),
            platform: Some(platform.into()),
            class: class.into(),
            trust: Some("verified".into()),
            tunnel: "established".into(),
            carrier: Some("direct".into()),
            app_version,
            ..Device::default()
        }
    }

    fn computers_pane(rt: &Runtime<App>) -> u64 {
        rt.state
            .view_of(crate::state::FIRST)
            .root
            .panes()
            .into_iter()
            .find(|(_, component)| *component == crate::views::Component::Computers)
            .unwrap()
            .0
    }

    fn versioned_inventory(
        s: &App,
        phone_version: AppVersion,
    ) -> alfonso_core::wire::computers::Inventory {
        let mut inventory = s.data.computers.inventory.clone().unwrap();
        // Replace our three devices cleanly so calling this again for a watch
        // update doesn't leave a second copy of the same fingerprint.
        inventory.devices.retain(|d| {
            d.fingerprint != V_PHONE && d.fingerprint != V_APP && d.fingerprint != NO_VER_PHONE
        });
        // Paired computers name a version of their own.
        for paired in inventory
            .devices
            .iter_mut()
            .filter(|d| d.class == "computer")
        {
            paired.app_version = Some(version("9.9", "999"));
        }
        inventory.devices.extend([
            device(V_PHONE, "Ada’s iPhone", "ios", "phone", Some(phone_version)),
            device(
                V_APP,
                "Alfonso on ada-mbp",
                "macos",
                "app",
                Some(version("2.4", "2.4")),
            ),
            device(NO_VER_PHONE, "Ada’s Pixel", "android", "phone", None),
        ]);
        inventory
    }

    fn window_with_versions(size: (f32, f32)) -> (Runtime<App>, u64) {
        let mut rt = window_of(size);
        rt.update(|s, _| crate::live_computers_scene(s));
        let pane = computers_pane(&rt);
        rt.update(|s, _| {
            let inventory = versioned_inventory(s, version("1.1", "553"));
            s.data
                .apply_computer_devices(DeviceEvent::Snapshot(inventory));
        });
        crate::screen_tests::settle(&mut rt, 3);
        (rt, pane)
    }

    fn head_key(pane: u64, id: &str) -> String {
        format!("computers-{pane}-device-{id}")
    }

    fn head_index(elements: &[ElementInfo], pane: u64, id: &str) -> usize {
        let key = head_key(pane, id);
        elements
            .iter()
            .position(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
            .unwrap_or_else(|| panic!("missing device head {key}"))
    }

    fn texts_under(elements: &[ElementInfo], root: usize) -> Vec<String> {
        elements
            .iter()
            .enumerate()
            .filter(|(at, e)| {
                !e.exiting
                    && e.text.is_some()
                    && std::iter::successors(elements[*at].parent, |&up| elements[up].parent)
                        .any(|up| up == root)
            })
            .map(|(_, e)| e.text.clone().unwrap())
            .collect()
    }

    fn summary_element(rt: &Runtime<App>, pane: u64, id: &str) -> ElementInfo {
        let key = summary_key(pane, id);
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
            .unwrap_or_else(|| panic!("missing summary {key}"))
    }

    #[test]
    fn device_version_shows_on_phone_and_app_rows_and_in_open_details_only_when_named() {
        let (mut rt, pane) = window_with_versions((1200., 1000.));
        let p_ink_3 = rt.state.palette.ink_3;

        let elements = rt.elements();
        let phone_head = head_index(&elements, pane, V_PHONE);
        assert_eq!(
            texts_under(&elements, phone_head),
            [
                "Ada’s iPhone",
                "Phone · iOS · Connected · Alfonso 1.1 (553)"
            ]
        );
        assert_eq!(
            elements[phone_head].label.as_deref(),
            Some("Ada’s iPhone, Phone · iOS · Connected · Alfonso 1.1 (553)")
        );
        // Quiet style and separator as the summary words beside it: 12 pt
        // regular in ink_3, in the same single line.
        let phone_summary = summary_element(&rt, pane, V_PHONE);
        let style = phone_summary.text_style.as_ref().unwrap();
        assert_eq!(style.size, 12.);
        assert_eq!(style.weight, crate::ui::REGULAR);
        assert_eq!(phone_summary.text_color, Some(p_ink_3));

        // Build equal to version leaves only the version.
        assert_eq!(
            texts_under(&elements, head_index(&elements, pane, V_APP)),
            [
                "Alfonso on ada-mbp",
                "Desktop app · macOS · Connected · Alfonso 2.4"
            ]
        );
        // A phone with no version has nothing after the state: exactly its two usual texts.
        let plain_elements = &elements;
        assert_eq!(
            texts_under(
                plain_elements,
                head_index(plain_elements, pane, NO_VER_PHONE)
            ),
            ["Ada’s Pixel", "Phone · Android · Connected"]
        );
        assert_eq!(
            top_of(&rt, "Version"),
            None,
            "no Version line while rows are closed"
        );

        // Open the versioned phone: one Version line with its words in the
        // detail facts' place and style.
        let phone_rect = rect_of(&rt, &head_key(pane, V_PHONE)).unwrap();
        click(&mut rt, phone_rect);
        crate::screen_tests::settle(&mut rt, 3);
        crate::source::device_access::edit(&mut rt.state.data, V_PHONE, |editor| {
            editor.report(Access {
                fingerprint: V_PHONE.into(),
                name: "Ada’s iPhone".into(),
                class: Class::Phone,
                profile: "mobile".into(),
                customized: false,
                revision: 1,
                modules: vec![],
            })
        });
        crate::screen_tests::settle(&mut rt, 3);
        let label_y = top_of(&rt, "Version").expect("Version label on the open row");
        let value_y = top_of(&rt, "Alfonso 1.1 (553)").expect("version value on the open row");
        assert!(
            (label_y - value_y).abs() <= 1.,
            "Version label and value share a line"
        );
        let elements = rt.elements();
        let label_at = elements
            .iter()
            .position(|e| e.text.as_deref() == Some("Version") && !e.exiting)
            .unwrap();
        let value_at = elements
            .iter()
            .position(|e| e.text.as_deref() == Some("Alfonso 1.1 (553)") && !e.exiting)
            .unwrap();
        assert!(elements[value_at].rect[0] > elements[label_at].rect[0]);
        assert_eq!(elements[value_at].text_color, Some(rt.state.palette.ink_2));

        // Opening a phone that named no version shows no Version line at all.
        let plain_rect = rect_of(&rt, &head_key(pane, NO_VER_PHONE)).unwrap();
        click(&mut rt, plain_rect);
        crate::screen_tests::settle(&mut rt, 3);
        assert_eq!(top_of(&rt, "Version"), None);
        assert_eq!(top_of(&rt, "Alfonso 1.1 (553)"), None);
        assert!(top_of(&rt, "Phone · iOS · Connected · Alfonso 1.1 (553)").is_some());
    }

    /// Phones, desktop apps and computers say it alike, last in their row.
    #[test]
    fn every_kind_of_device_says_alfonso_before_its_version() {
        let mut rt = window_of((1280., 900.));
        let scenes = crate::scene_table::picture_scenes();
        let show = scenes
            .iter()
            .find(|(name, _)| *name == "computers-device-versions");
        let show = show.unwrap().1;
        rt.update(|s, _| show(s));
        crate::screen_tests::settle(&mut rt, 3);
        for words in [
            "macOS · Connected · Alfonso 0.2.0 (214)",
            "Phone · iOS · Connected · Alfonso 1.1 (553)",
            "Desktop app · macOS · Connected · Alfonso 0.2.0",
            "Phone · Android · Connected",
        ] {
            assert!(top_of(&rt, words).is_some(), "missing {words:?}");
        }
    }

    #[test]
    fn a_new_version_from_the_watch_changes_only_that_row() {
        let (mut rt, pane) = window_with_versions((1200., 1000.));
        let stamp_before = crate::shown::Shown::version(&rt.state.data.computers);

        // Snapshot of drawn text and labels by element path, to find every
        // element that differs after the watch notice lands.
        type DrawnWords = (Option<String>, Option<String>, [f32; 4]);

        fn snapshot(rt: &Runtime<App>) -> BTreeMap<String, DrawnWords> {
            let mut map = BTreeMap::new();
            for e in rt.elements().into_iter().filter(|e| !e.exiting) {
                if e.text.is_some() || e.label.is_some() {
                    map.entry(e.path).or_insert((e.text, e.label, e.rect));
                }
            }
            map
        }

        let before = snapshot(&rt);
        let phone_summary_path = summary_element(&rt, pane, V_PHONE).path;
        let phone_head_path = {
            let elements = rt.elements();
            elements[head_index(&elements, pane, V_PHONE)].path.clone()
        };

        rt.update(|s, _| {
            let inventory = versioned_inventory(s, version("1.2", "554"));
            s.data
                .apply_computer_devices(DeviceEvent::Snapshot(inventory));
        });
        crate::screen_tests::settle(&mut rt, 3);

        assert_ne!(
            crate::shown::Shown::version(&rt.state.data.computers),
            stamp_before,
            "a change only to a version is a visible change, not swallowed"
        );
        assert_eq!(
            top_of(&rt, "Phone · iOS · Connected · Alfonso 1.1 (553)"),
            None
        );
        assert!(top_of(&rt, "Phone · iOS · Connected · Alfonso 1.2 (554)").is_some());

        let after = snapshot(&rt);
        assert_eq!(before.len(), after.len(), "no element came or went");
        let changed: Vec<&str> = before
            .iter()
            .filter_map(|(path, old)| (after.get(path) != Some(old)).then_some(path.as_str()))
            .collect();
        assert!(!changed.is_empty(), "the phone's row did change");
        for path in changed {
            assert!(
                path == phone_summary_path || path == phone_head_path,
                "version change touched an element outside that row: {path}"
            );
        }

        // Sending the very same snapshot again writes nothing and rebuilds nothing.
        let settled_stamp = crate::shown::Shown::version(&rt.state.data.computers);
        rt.update(|s, _| {
            let inventory = versioned_inventory(s, version("1.2", "554"));
            s.data
                .apply_computer_devices(DeviceEvent::Snapshot(inventory));
        });
        crate::screen_tests::settle(&mut rt, 3);
        assert_eq!(
            crate::shown::Shown::version(&rt.state.data.computers),
            settled_stamp,
            "an unchanged version does not mark the computers cell written"
        );
        assert!(top_of(&rt, "Phone · iOS · Connected · Alfonso 1.2 (554)").is_some());
    }

    #[test]
    fn a_devices_version_gives_way_first_before_the_connection_state() {
        let (mut rt, pane) = window_with_versions((1100., 1000.));
        let key = summary_key(pane, V_PHONE);
        let state_len = "Phone · iOS · Connected".len();
        let full_len = "Phone · iOS · Connected · Alfonso 1.1 (553)".len();

        assert!(!summary_element(&rt, pane, V_PHONE).text_cut);

        let mut first_cut = None;
        let mut min_visible_end = full_len;
        let mut width = 1100.;
        while width >= 300. {
            rt.set_viewport((width, 1000.), 1.);
            crate::screen_tests::settle(&mut rt, 3);
            let summary = summary_element(&rt, pane, V_PHONE);
            assert_eq!(
                summary.text.as_deref(),
                Some("Phone · iOS · Connected · Alfonso 1.1 (553)")
            );
            if summary.text_cut {
                let [x, y, w, h] = summary.rect;
                assert!(w > 0.);
                // `text_offset_at` maps points on the ellipsis to the end of the
                // hidden text, so measure the furthest source byte offset reached
                // on the glyphs drawn before it: a lower bound of the cut point.
                let mut samples = 0;
                let mut visible_end = 0;
                let mut px = x + 0.5;
                while px < x + w {
                    if let Some(offset) = rt.text_offset_at(&key, px, y + h / 2.) {
                        samples += 1;
                        if offset < full_len {
                            visible_end = visible_end.max(offset);
                        }
                    }
                    px += 1.;
                }
                assert!(samples > 0, "at width {width} summary text was not hit");
                assert!(
                    visible_end < full_len,
                    "at width {width} truncation should cut text"
                );
                if first_cut.is_none() {
                    first_cut = Some(visible_end);
                    assert!(
                        visible_end > state_len,
                        "the first cut (visible end {visible_end}) landed in the state, not the version"
                    );
                }
                min_visible_end = min_visible_end.min(visible_end);
                if min_visible_end < state_len / 2 {
                    break;
                }
            }
            width -= 3.;
        }
        assert!(
            first_cut.is_some(),
            "narrowing the window never cut the summary"
        );
        assert!(
            min_visible_end < state_len / 2,
            "test reached widths narrow enough to cut deep into the state (min visible end {min_visible_end})"
        );
    }
}
