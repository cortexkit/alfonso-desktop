use std::{cell::RefCell, rc::Rc, time::Duration};

use alfonso_core::{gate::Gate, wire::Op};
use rune::{Key, KeyEvent, Mods, Runtime, accesskit::Role};
use serde_json::Value;

use super::{scenes::*, *};
use crate::{
    screen_tests::{click, labelled, rect_of, settle, top_of, window_of},
    views::Component,
};

type Calls = Rc<RefCell<Vec<(Op, Value, Option<Duration>)>>>;

fn window(
    supported: bool,
    result: Result<Vec<u8>, subc_client_rs::CallError>,
) -> (Runtime<App>, Calls) {
    window_with_reply(supported, Some(result))
}

fn window_with_reply(
    supported: bool,
    mut answer: Option<Result<Vec<u8>, subc_client_rs::CallError>>,
) -> (Runtime<App>, Calls) {
    let mut rt = window_of((1440., 900.));
    let calls = Calls::default();
    let seen = calls.clone();
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        unreadable(&mut s.data);
        catalog(&mut s.data, supported);
        s.computer_call = Some(Box::new(move |op, bytes, deadline| {
            if op != Op::CallosumStartAnew {
                return None;
            }
            seen.borrow_mut()
                .push((op, serde_json::from_slice(&bytes).unwrap(), deadline));
            answer.take()
        }));
    });
    rt.window_focus(true);
    let window = rt.state.windows.first_id();
    let pane = rt
        .state
        .shown_panes(window)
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

fn response(case: &str) -> Vec<u8> {
    serde_json::to_vec(&recording(case)["reply"]).unwrap()
}

fn read(rt: &mut Runtime<App>, case: &str) {
    rt.update(|s, _| health(&mut s.data, case));
    settle(rt, 1);
}

fn until(rt: &mut Runtime<App>, question: &str, predicate: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..20 {
        if predicate(rt) {
            return;
        }
        settle(rt, 1);
    }
    assert!(predicate(rt), "{question}");
}

fn shown(rt: &mut Runtime<App>, words: &str) {
    until(rt, words, |rt| top_of(rt, words).is_some());
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn open(rt: &mut Runtime<App>) {
    shown(rt, rules::OPEN);
    rt.frame(0.6);
    let at = labelled(rt, rules::OPEN).unwrap();
    click(rt, at);
    shown(rt, rules::QUESTION);
}

fn confirm(rt: &mut Runtime<App>) {
    rt.frame(0.6);
    let at = rect_of(rt, dialog::CONFIRM).unwrap();
    click(rt, at);
}

#[test]
fn verification_words_start_anew_app_only_skips_both_notices() {
    let (mut rt, calls) = window_with_reply(true, None);
    read(&mut rt, "missing");
    rt.update(|s, _| crate::source::verification_words::pictured(&mut s.data, "app_only"));
    open(&mut rt);
    assert!(top_of(&rt, computer_check::VERIFY).is_none());
    assert!(labelled(&rt, rules::CONFIRM).is_some());
    confirm(&mut rt);
    shown(&mut rt, STARTING);
    assert!(top_of(&rt, computer_check::WAITING).is_none());
    assert_eq!(calls.borrow().len(), 1);
}

#[test]
fn verification_words_late_setting_keeps_the_start_anew_button_in_place() {
    let (mut rt, _) = window_with_reply(true, None);
    read(&mut rt, "missing");
    open(&mut rt);
    shown(&mut rt, computer_check::VERIFY);
    let button = rect_of(&rt, dialog::CONFIRM).unwrap();
    let title = top_of(&rt, rules::QUESTION).unwrap();
    rt.update(|s, _| crate::source::verification_words::pictured(&mut s.data, "app_only"));
    until(&mut rt, "setting answered without an announcement", |rt| {
        top_of(rt, computer_check::VERIFY).is_none() && labelled(rt, rules::CONFIRM).is_some()
    });
    assert_eq!(rect_of(&rt, dialog::CONFIRM).unwrap(), button);
    assert_eq!(top_of(&rt, rules::QUESTION).unwrap(), title);
}

#[test]
fn computers_start_anew_opens_and_closes_with_live_health_and_catalog() {
    let (mut rt, calls) = window(true, Ok(response("starting_anew")));
    shown(&mut rt, "Your computers couldn’t be read.");
    read(&mut rt, "another");
    shown(&mut rt, "This computer has another computer’s identity");
    assert!(top_of(&rt, "Your computers couldn’t be read.").is_none());
    open(&mut rt);
    read(&mut rt, "ready");
    until(&mut rt, "question closed when the issue cleared", |rt| {
        top_of(rt, rules::QUESTION).is_none()
    });
    assert!(labelled(&rt, rules::OPEN).is_none());
    read(&mut rt, "missing");
    shown(&mut rt, "This computer’s identity is gone");
    open(&mut rt);
    read(&mut rt, "another");
    until(&mut rt, "question closed when its review changed", |rt| {
        top_of(rt, rules::QUESTION).is_none()
    });
    rt.update(|s, _| catalog(&mut s.data, false));
    shown(&mut rt, "Your computers couldn’t be read.");
    assert!(labelled(&rt, rules::OPEN).is_none());
    assert!(calls.borrow().is_empty());
}

#[test]
fn computers_start_anew_has_keyboard_controls_and_spoken_verification() {
    let (mut rt, calls) = window(true, Ok(response("starting_anew_restart_by_hand")));
    read(&mut rt, "missing");
    shown(&mut rt, rules::OPEN);
    rt.frame(0.6);
    key(&mut rt, Key::Home);
    key(&mut rt, Key::Enter);
    shown(&mut rt, rules::QUESTION);
    let spoken = format!(
        "{}, {}",
        rules::CONFIRM,
        computer_check::badge_spoken(computer_check::badge())
    );
    let query = |rt: &Runtime<App>| {
        let tree = rt.accessibility_tree();
        let button = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Button && node.label() == Some(&spoken));
        button.is_some_and(|(id, _)| tree.focus == *id)
    };
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Dialog && node.label() == Some(rules::QUESTION))
    );
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Button && node.label() == Some("Cancel"))
    );
    assert!(
        !query(&rt),
        "opening the dialog doesn't focus the confirming button"
    );
    assert!(calls.borrow().is_empty());
    for _ in 0..8 {
        if query(&rt) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert!(query(&rt), "Tab reaches the spoken confirmation");
    key(&mut rt, Key::Enter);
    shown(&mut rt, rules::STARTED);
    shown(&mut rt, rules::COMMAND);
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CallosumStartAnew,
            recording("starting_anew")["request"].clone(),
            Some(Duration::from_secs(300))
        )]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn computers_start_anew_lost_reply_only_waits_for_health() {
    let (mut rt, calls) = window(
        true,
        Err(subc_client_rs::CallError::OutcomeUnknown(
            "test lost reply".into(),
        )),
    );
    read(&mut rt, "missing");
    open(&mut rt);
    confirm(&mut rt);
    shown(
        &mut rt,
        "Alfonso doesn’t know whether that worked. It’s looking.",
    );
    read(&mut rt, "missing");
    assert!(rt.state.data.start_anew.review().is_none());
    rt.update(|s, _| {
        let mut report = s.data.health.callosum_identity().unwrap();
        report.probed = Some(u64::MAX);
        report.issue = None;
        s.data.start_anew.observe(Some(3), Some(report));
    });
    until(&mut rt, "health removed the warning", |rt| {
        labelled(rt, rules::OPEN).is_none()
    });
    assert_eq!(calls.borrow().len(), 1);
}
