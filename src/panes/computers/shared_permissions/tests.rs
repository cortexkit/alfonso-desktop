use std::{cell::RefCell, rc::Rc, time::Duration};

use alfonso_core::{gate::Gate, wire::Op};
use rune::{Key, KeyEvent, Mods, Runtime, accesskit::Role};
use serde_json::{Value, json};

use super::{scenes::*, *};
use crate::{
    panes::computers::{Storyboard, storyboard},
    screen_tests::{click, labelled, settle, top_of, window_of},
    views::Component,
};

type Calls = Rc<RefCell<Vec<(Op, Value, Option<Duration>)>>>;

fn result(case: &str) -> Vec<u8> {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/shared-permissions-use-v1/cases.json"
    ))
    .unwrap();
    let row = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == case)
        .unwrap();
    serde_json::to_vec(&row["reply"]).unwrap()
}

fn window(result: Result<Vec<u8>, subc_client_rs::CallError>) -> (Runtime<App>, Calls) {
    window_with_reply(Some(result))
}

fn window_with_reply(
    mut answer: Option<Result<Vec<u8>, subc_client_rs::CallError>>,
) -> (Runtime<App>, Calls) {
    let mut rt = window_of((1440., 900.));
    let calls = Calls::default();
    let seen = calls.clone();
    rt.update(|s, _| {
        storyboard(s, Storyboard::Rest);
        catalog(&mut s.data, true);
        s.computer_call = Some(Box::new(move |op, bytes, deadline| {
            if op != Op::CallosumSharedPermissionsUse {
                return None;
            }
            seen.borrow_mut()
                .push((op, serde_json::from_slice(&bytes).unwrap(), deadline));
            answer.take()
        }));
    });
    rt.window_focus(true);
    let pane = rt
        .state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, kind)| *kind == Component::Computers)
        .unwrap()
        .0;
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), true);
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    (rt, calls)
}

fn until(rt: &mut Runtime<App>, text: &str, visible: bool) {
    for _ in 0..20 {
        if top_of(rt, text).is_some() == visible {
            return;
        }
        settle(rt, 1);
    }
    assert_eq!(top_of(rt, text).is_some(), visible, "{text}");
}

fn spoken() -> String {
    format!("{}, then verify it’s you", rules::ALLOW)
}

#[test]
fn verification_words_shared_permissions_prompt_shows_both_notices() {
    let (mut rt, calls) = window_with_reply(None);
    rt.update(|s, _| {
        crate::source::verification_words::pictured(&mut s.data, "prompt");
        health(&mut s.data, "callosum", "work_not_confirmed", 10);
    });
    until(&mut rt, computer_check::VERIFY, true);
    rt.frame(0.6);
    let button = labelled(&rt, &spoken()).unwrap();
    click(&mut rt, button);
    until(&mut rt, computer_check::WAITING, true);
    assert!(top_of(&rt, ALLOWING).is_none());
    assert_eq!(calls.borrow().len(), 1);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

#[test]
fn computers_shared_permissions_has_one_gated_key_press_and_no_dialog() {
    let (mut rt, calls) = window(Ok(result("yes_after_join_devices_to_pair_again")));
    rt.update(|s, _| health(&mut s.data, "callosum", "work_not_confirmed", 10));
    until(&mut rt, rules::PAUSED, true);
    assert!(top_of(&rt, rules::PAUSED).unwrap() < top_of(&rt, "Test VM").unwrap());
    rt.frame(0.6);
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Button && node.label() == Some(&spoken()))
    );
    key(&mut rt, Key::Home);
    key(&mut rt, Key::Enter);
    until(&mut rt, rules::ALLOWED, true);
    assert!(top_of(&rt, "These devices belong to the old account. Pair them again once they’re in this one: Pocket, a device without a name.").is_some());
    assert!(
        !rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Dialog)
    );
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CallosumSharedPermissionsUse,
            json!({"method":"callosum.shared_permissions_use", "params":{"use":true}}),
            Some(Duration::from_secs(300))
        )]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    rt.frame(0.6);
    let done = labelled(&rt, rules::DONE).unwrap();
    click(&mut rt, done);
    until(&mut rt, rules::ALLOWED, false);
    assert!(top_of(&rt, rules::PAUSED).is_none());
    assert_eq!(calls.borrow().len(), 1);
}

#[test]
fn computers_shared_permissions_needs_the_local_cause_and_served_operation() {
    let (mut rt, calls) = window(Ok(result("yes_after_join")));
    rt.update(|s, _| health(&mut s.data, "other", "work_not_confirmed", 10));
    settle(&mut rt, 2);
    assert!(labelled(&rt, &spoken()).is_none());
    rt.update(|s, _| health(&mut s.data, "callosum", "permissions_paused", 11));
    settle(&mut rt, 2);
    assert!(labelled(&rt, &spoken()).is_none());
    rt.update(|s, _| {
        health(&mut s.data, "callosum", "work_not_confirmed", 12);
        catalog(&mut s.data, false);
    });
    settle(&mut rt, 2);
    assert!(labelled(&rt, &spoken()).is_none());
    rt.update(|s, _| {
        catalog(&mut s.data, true);
        s.windows.first_mut().gate.look_only();
    });
    until(&mut rt, rules::PAUSED, true);
    rt.frame(0.6);
    let allow = labelled(&rt, &spoken()).unwrap();
    click(&mut rt, allow);
    assert!(calls.borrow().is_empty());
}

#[test]
fn computers_shared_permissions_lost_reply_does_not_send_it_again() {
    let (mut rt, calls) = window(Err(subc_client_rs::CallError::OutcomeUnknown(
        "test lost reply".into(),
    )));
    rt.update(|s, _| health(&mut s.data, "callosum", "work_not_confirmed", 10));
    until(&mut rt, rules::PAUSED, true);
    rt.frame(0.6);
    let allow = labelled(&rt, &spoken()).unwrap();
    click(&mut rt, allow);
    assert!(rt.state.data.shared_permissions.review().is_none());
    rt.update(|s, _| health(&mut s.data, "callosum", "work_not_confirmed", 10));
    settle(&mut rt, 2);
    assert!(rt.state.data.shared_permissions.review().is_none());
    assert_eq!(calls.borrow().len(), 1);
    rt.update(|s, _| health(&mut s.data, "callosum", "permissions_paused", u64::MAX));
    until(&mut rt, rules::PAUSED, false);
    assert_eq!(calls.borrow().len(), 1);
}
