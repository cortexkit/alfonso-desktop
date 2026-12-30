use rune::{Key, KeyEvent, Mods, Runtime};

use super::super::approvals_scenes::{OWN_KEY, own_example, own_sample};
use super::*;
use crate::screen_tests::{held_click, offered, settle, top_of, window_of};
use alfonso_core::panes::approval_key::{HERE_REMOVED, HERE_ROW_LABEL, HERE_WAITING, READY};

const OWN_ALLOW: &str = "Allow: Approve permission requests";
const OWN_OFF: &str = "Turn off: Approve permission requests";

fn window(setup: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window_of((1280., 860.));
    rt.update(|s, _| {
        setup(s);
        s.windows.first_mut().gate.look_only();
    });
    rt
}

fn wait_for(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..20 {
        if ready(rt) {
            return;
        }
        settle(rt, 1);
    }
    assert!(
        ready(rt),
        "the expected Computers controls never came into sight; focus is on {:?}",
        focused(rt)
    );
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|el| el.focused)
        .and_then(|el| el.label)
}

fn tab(rt: &mut Runtime<App>, shift: bool) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
}

#[test]
fn computers_approver_list_buttons_are_named_and_in_tab_order() {
    let mut rt = window(scenes::waiting);
    const BUTTONS: [&str; 4] = [
        "Allow Juniper Phone",
        "Don’t allow Juniper Phone",
        "Remove Fern Laptop",
        "Allow Old Phone",
    ];
    wait_for(&mut rt, |rt| {
        BUTTONS.iter().all(|label| offered(rt, label).is_some())
    });
    let first = rt
        .elements()
        .into_iter()
        .find(|el| el.label.as_deref() == Some(BUTTONS[0]))
        .unwrap();
    assert_eq!(first.role, "button");
    let pane = rt
        .state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .unwrap()
        .0;
    rt.update(|_, tx| tx.focus(super::super::pane_key(pane), false));
    settle(&mut rt, 1);
    for label in &BUTTONS {
        tab(&mut rt, false);
        wait_for(&mut rt, |rt| focused(rt).as_deref() == Some(label));
    }
    for label in BUTTONS[..3].iter().rev() {
        tab(&mut rt, true);
        wait_for(&mut rt, |rt| focused(rt).as_deref() == Some(label));
    }
}

#[test]
fn computers_approver_list_presses_reach_the_gate_with_exact_decisions_but_cannot_send_in_a_test() {
    let mut rt = window(scenes::waiting);
    for (label, id, choice) in [
        ("Allow Juniper Phone", "juniper", "allow:1"),
        ("Don’t allow Juniper Phone", "juniper", "deny:1"),
        ("Remove Fern Laptop", "fern", "remove:1"),
        ("Allow Old Phone", "old", "allow:1"),
    ] {
        wait_for(&mut rt, |rt| offered(rt, label).is_some());
        crate::gate::take_attempted();
        crate::gate::take_authorized();
        let rect = offered(&rt, label).unwrap();
        held_click(&mut rt, rect);
        let attempts = crate::gate::take_attempted();
        assert_eq!(attempts.len(), 1, "{label}");
        assert_eq!(attempts[0].kind, "approver.decide");
        assert_eq!(attempts[0].target, id);
        assert_eq!(attempts[0].choice, choice);
        assert!(crate::gate::take_authorized().is_empty());
    }
}

#[test]
fn computers_approver_list_a_press_held_across_a_revision_sends_nothing() {
    let mut rt = window(scenes::waiting);
    let label = "Allow Juniper Phone";
    wait_for(&mut rt, |rt| offered(rt, label).is_some());
    let [x, y, w, h] = offered(&rt, label).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 1);
    rt.update(|s, _| scenes::setup(s, Some("Juniper Phone"), "2"));
    wait_for(&mut rt, |rt| {
        rt.elements().iter().any(|el| {
            el.label.as_deref() == Some(label)
                && el.key.as_deref().is_some_and(|key| key.ends_with("-2"))
        })
    });
    crate::gate::take_attempted();
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn computers_approver_list_reserves_room_for_actions_and_older_services_show_nothing() {
    let mut rt = window(scenes::long);
    wait_for(&mut rt, |rt| top_of(rt, "Other devices").is_some());
    let buttons: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| {
            el.focusable
                && el
                    .label
                    .as_deref()
                    .is_some_and(|label| label.contains("JuniperPhoneWithAnUnusuallyLong"))
        })
        .collect();
    assert_eq!(buttons.len(), 2);
    assert!(buttons.iter().all(|el| el.rect[0] + el.rect[2] < 900.));
    rt.update(|s, _| {
        s.data.approvers.offer(None);
    });
    wait_for(&mut rt, |rt| top_of(rt, "Other devices").is_none());
    rt.update(|s, _| scenes::setup(s, None, "3"));
    wait_for(&mut rt, |rt| offered(rt, "Allow A phone").is_some());
}

#[test]
fn computers_own_approver_controls_are_named_and_in_tab_order() {
    let mut rt = window(|s| own_example(s, "waiting", "1", true));
    wait_for(&mut rt, |rt| offered(rt, OWN_ALLOW).is_some());
    assert!(rt.elements().iter().any(|el| {
        !el.exiting
            && el.role == "group"
            && el
                .label
                .as_deref()
                .is_some_and(|label| label.contains(HERE_ROW_LABEL) && label.contains(HERE_WAITING))
    }));
    let pane = rt
        .state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .unwrap()
        .0;
    rt.update(|_, tx| tx.focus(super::super::pane_key(pane), false));
    settle(&mut rt, 1);
    for label in [
        OWN_ALLOW,
        OWN_OFF,
        "Allow Juniper Phone",
        "Don’t allow Juniper Phone",
    ] {
        tab(&mut rt, false);
        wait_for(&mut rt, |rt| focused(rt).as_deref() == Some(label));
    }
    for label in ["Allow Juniper Phone", OWN_OFF, OWN_ALLOW] {
        tab(&mut rt, true);
        wait_for(&mut rt, |rt| focused(rt).as_deref() == Some(label));
    }
}

#[test]
fn computers_own_approver_held_press_cannot_authorize_a_new_revision() {
    let mut rt = window(|s| own_example(s, "waiting", "1", false));
    wait_for(&mut rt, |rt| offered(rt, OWN_ALLOW).is_some());
    let [x, y, w, h] = offered(&rt, OWN_ALLOW).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 1);
    rt.update(|s, _| {
        let serial = s.data.approvers.reading();
        s.data
            .approvers
            .read(1, serial, Ok(own_sample("waiting", "2", false)));
    });
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(crate::gate::take_attempted().is_empty());
    let rect = offered(&rt, OWN_ALLOW).unwrap();
    held_click(&mut rt, rect);
    let attempts = crate::gate::take_attempted();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].kind, "approver.decide");
    assert_eq!(attempts[0].target, OWN_KEY);
    assert_eq!(attempts[0].choice, "allow:2");
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn computers_own_approver_answer_changes_the_line_without_moving_the_row_below() {
    let mut rt = window(|s| own_example(s, "removed", "1", true));
    wait_for(&mut rt, |rt| top_of(rt, HERE_REMOVED).is_some());
    let below = top_of(&rt, "Other devices").unwrap();
    let allow = rt.state.data.approvers.own(OWN_KEY).unwrap().allow.unwrap();
    rt.update(|s, _| s.data.approvers.deciding(allow.clone()));
    wait_for(&mut rt, |rt| top_of(rt, words::VERIFYING).is_some());
    assert!(offered(&rt, OWN_ALLOW).is_none() && offered(&rt, OWN_OFF).is_none());
    assert_eq!(top_of(&rt, "Other devices"), Some(below));
    rt.update(|s, _| {
        s.data
            .approvers
            .decided(&allow, Ok(own_sample("removed", "2", true)));
        let serial = s.data.approvers.reading();
        s.data
            .approvers
            .read(1, serial, Ok(own_sample("removed", "2", true)));
    });
    wait_for(&mut rt, |rt| {
        top_of(rt, words::NOT_VERIFIED).is_some() && offered(rt, OWN_ALLOW).is_some()
    });
    assert_eq!(top_of(&rt, "Other devices"), Some(below));
    rt.update(|s, _| {
        let serial = s.data.approvers.reading();
        s.data
            .approvers
            .read(1, serial, Ok(own_sample("taken", "3", true)));
    });
    wait_for(&mut rt, |rt| {
        top_of(rt, READY).is_some() && offered(rt, OWN_OFF).is_some()
    });
    assert_eq!(top_of(&rt, "Other devices"), Some(below));
}
