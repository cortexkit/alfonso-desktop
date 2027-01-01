//! A command card's third answer, "Always allow these programs for this
//! project", in a window: drawn only when Cingulate serves it, answered in
//! one press that asks the computer's check, with the box for the project's
//! other worktrees going with it.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::wire::consent::{AnswerRequest, sandbox_escape::Choice};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{Dialog, sandbox_scenes, sandbox_tests::seen};
use crate::screen_tests::{click, labelled, rect_of, top_of, window_of};
use crate::state::App;

const RUN: &str = "option-1";
const ALWAYS: &str = "option-2";
const DECLINE: &str = "option-3";
const BOX: &str = "sandbox-worktrees";
const BOX_LABEL: &str = "Also in this project\u{2019}s other worktrees";
const LABEL: &str = "Always allow these programs for this project";
const WARNING: &str = "The Fonso can make these programs run any code, through their options or the project’s build files, with your full access.";
const CONFIRM: &str = "Verify it\u{2019}s you…";
type Wire = Rc<RefCell<Vec<Arc<AnswerRequest>>>>;

fn samples() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/sandbox-escape-v1/always.json"
    ))
    .unwrap()
}

fn wait(rt: &mut Runtime<App>, what: &str, expected: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        rt.frame(1. / 60.);
        if expected(rt) {
            return;
        }
    }
    panic!("the command approval did not reach {what}");
}

/// A window with the card `record` makes open, the gate settled, and every
/// answer caught on its way instead of sent.
fn window(record: fn(i64) -> Value) -> (Runtime<App>, Wire) {
    let mut rt = window_of((900., 1100.));
    let wire = Wire::default();
    let output = wire.clone();
    rt.update(move |s, _| {
        let now = crate::screen_tests::approval_time();
        s.model.now = now;
        sandbox_scenes::install(s, &record(now));
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            output.borrow_mut().push(request.clone());
            None
        }));
    });
    wait(&mut rt, "its command", |rt| {
        rect_of(rt, "sandbox-command").is_some()
    });
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    (rt, wire)
}

fn with_worktrees(now: i64) -> Value {
    sandbox_scenes::always_vector(now, true)
}

fn without_worktrees(now: i64) -> Value {
    sandbox_scenes::always_vector(now, false)
}

fn advertise_card_checks(rt: &mut Runtime<App>, module: &'static str) {
    rt.update(move |s, _| {
        let list = serde_json::from_value(json!({
            "generation": 3,
            "modules": [{"module_id":module, "nonce_verified":true, "ready":true,
                "roles":[], "control_ops":[], "capabilities":{
                    "provides":["sandbox-escape-card-presence/v1"],
                    "requires":[], "must_never_reach":[]
                }}]
        }))
        .unwrap();
        s.data
            .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(&list));
    });
    crate::screen_tests::settle(rt, 4);
}

#[test]
fn a_local_command_without_a_check_asks_for_a_second_press_and_then_says_sending() {
    use super::rules::PRESS_AGAIN_TO_ALLOW;
    for (button, choice) in [(RUN, Choice::RunOnce), (ALWAYS, Choice::Always)] {
        let (mut rt, wire) = window(with_worktrees);
        advertise_card_checks(&mut rt, "other");
        assert!(labelled(&rt, &super::sandbox_tests::spoken("Run once", 1)).is_some());
        advertise_card_checks(&mut rt, "cingulate");
        assert!(labelled(&rt, "Run once, 1").is_some());
        assert!(labelled(&rt, &format!("{LABEL}, 2")).is_some());
        assert!(labelled(&rt, "Don't run, 3").is_some());
        for i in 0..3 {
            assert!(rect_of(&rt, &format!("ask-option-{i}-check")).is_none());
        }
        let places = |rt: &Runtime<App>| [RUN, ALWAYS, DECLINE].map(|row| rect_of(rt, row));
        let before = places(&rt);
        hit(&mut rt, button);
        wait(&mut rt, "the answer readied", |rt| {
            top_of(rt, PRESS_AGAIN_TO_ALLOW).is_some()
        });
        assert!(wire.borrow().is_empty(), "one press ran the command");
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(places(&rt), before, "the answers moved");
        // The other answer only readies itself, and waiting lets go of it.
        let other = if button == RUN { ALWAYS } else { RUN };
        rt.frame(1.);
        hit(&mut rt, other);
        assert!(wire.borrow().is_empty(), "a press on each ran one");
        rt.frame(5.);
        wait(&mut rt, "nothing readied", |rt| {
            top_of(rt, PRESS_AGAIN_TO_ALLOW).is_none()
        });
        hit(&mut rt, button);
        rt.frame(1.);
        hit(&mut rt, button);
        wait(&mut rt, "a pending answer", |rt| {
            top_of(rt, super::approval::sheet::SENDING).is_some()
        });
        assert!(top_of(&rt, CONFIRM).is_none());
        assert!(seen(&rt, super::approval::sandbox::computer_check()).is_none());
        assert_eq!(wire.borrow().len(), 1);
        assert_eq!(wire.borrow()[0].choice(), choice.id());
        key(&mut rt, Key::Text("1".into()));
        assert_eq!(wire.borrow().len(), 1);
    }
}

#[test]
fn ticking_the_box_lets_go_of_the_answer_readied_without_it() {
    let (mut rt, wire) = window(with_worktrees);
    advertise_card_checks(&mut rt, "cingulate");
    hit(&mut rt, ALWAYS);
    rt.frame(1.);
    hit(&mut rt, BOX);
    hit(&mut rt, ALWAYS);
    assert!(wire.borrow().is_empty(), "the box changed what was readied");
    rt.frame(1.);
    hit(&mut rt, ALWAYS);
    assert_eq!(wire.borrow().len(), 1);
    let body: Value = serde_json::from_slice(wire.borrow()[0].body()).unwrap();
    assert_eq!(body["params"]["includeWorktrees"], true);
}

#[test]
fn a_local_command_requesting_a_check_keeps_both_badges_and_its_confirmation() {
    let (mut rt, wire) = window(|now| {
        let mut card = with_worktrees(now);
        card["requirePresence"] = json!(true);
        card
    });
    advertise_card_checks(&mut rt, "cingulate");
    assert!(labelled(&rt, &super::sandbox_tests::spoken("Run once", 1)).is_some());
    assert!(labelled(&rt, &super::sandbox_tests::spoken(LABEL, 2)).is_some());
    assert!(labelled(&rt, "Don't run, 3").is_some());
    hit(&mut rt, ALWAYS);
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(crate::gate::take_attempted().len(), 1);
    assert_waiting(&mut rt, &wire);
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
    click(rt, rect);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn ticked(rt: &Runtime<App>) -> bool {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.sandbox_worktrees,
        _ => panic!("the card is open"),
    }
}

/// The one answer sent is the sample's `case`, for this card, and the gate
/// was asked once, for exactly that answer and the box as it went.
fn assert_sent(wire: &Wire, case: &str, worktrees: Option<bool>) {
    let requests = wire.borrow();
    assert_eq!(requests.len(), 1, "one press sends one answer");
    let request = &requests[0];
    let mut params = samples()[case]["params"].clone();
    params["elicitationId"] = json!(request.id());
    let body: Value = serde_json::from_slice(request.body()).unwrap();
    assert_eq!(
        body,
        json!({"method": "consent.answer", "params": params}),
        "the answer as the sample {case} sends it"
    );
    assert!(request.checks_command(), "the computer's check is asked");
    assert!(request.timeout() >= Duration::from_secs(300));
    let operation = super::approval::command_operation(request.id(), Choice::Always, worktrees);
    assert_eq!(
        crate::gate::take_attempted(),
        std::slice::from_ref(&operation)
    );
    assert_eq!(crate::gate::take_authorized(), [operation]);
}

/// After the press the third answer waits on the computer's check with Run
/// once's words, and no answer can be pressed again meanwhile.
fn assert_waiting(rt: &mut Runtime<App>, wire: &Wire) {
    let line = super::approval::sandbox::computer_check();
    wait(rt, "the computer's check", |rt| {
        top_of(rt, CONFIRM).is_some() && seen(rt, line).is_some()
    });
    assert!(
        top_of(rt, LABEL).is_none(),
        "the pressed answer says what it waits for"
    );
    assert!(seen(rt, line).unwrap() > top_of(rt, "Don't run").unwrap());
    for (button, digit) in [(RUN, "1"), (ALWAYS, "2"), (DECLINE, "3")] {
        hit(rt, button);
        key(rt, Key::Text(digit.into()));
    }
    assert_eq!(wire.borrow().len(), 1, "nothing more is sent");
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn sandbox_always_is_drawn_only_when_cingulate_serves_it() {
    let (rt, _) = window(|now| sandbox_scenes::vector(now, false));
    assert!(labelled(&rt, &super::sandbox_tests::spoken("Run once", 1)).is_some());
    assert!(labelled(&rt, "Don't run, 2").is_some());
    for gone in [LABEL, WARNING, "Programs", "Project", BOX_LABEL] {
        assert!(top_of(&rt, gone).is_none(), "{gone} on today's card");
    }
    assert!(rect_of(&rt, BOX).is_none());

    let (rt, _) = window(without_worktrees);
    assert!(labelled(&rt, &super::sandbox_tests::spoken("Run once", 1)).is_some());
    assert!(labelled(&rt, &super::sandbox_tests::spoken(LABEL, 2)).is_some());
    assert!(labelled(&rt, "Don't run, 3").is_some());
    for shown in [
        "Project",
        "/example/orchard",
        "Programs",
        "/example/bin/inventory",
        "/example/bin/report",
    ] {
        assert!(top_of(&rt, shown).is_some(), "{shown} is drawn");
    }
    let below = |above: &str, below: &str| {
        assert!(
            top_of(&rt, above).unwrap() < top_of(&rt, below).unwrap(),
            "{above} above {below}"
        )
    };
    below("Shell", "Project");
    below("/example/bin/inventory", "/example/bin/report");
    below("Run once", LABEL);
    below(LABEL, WARNING);
    below(WARNING, "Don't run");
    assert!(
        rect_of(&rt, BOX).is_none(),
        "no box without other worktrees"
    );

    let (rt, _) = window(with_worktrees);
    assert!(labelled(&rt, BOX_LABEL).is_some());
    assert!(!ticked(&rt), "the box starts unticked");
    let below = |above: &str, below: &str| {
        assert!(
            top_of(&rt, above).unwrap() < top_of(&rt, below).unwrap(),
            "{above} above {below}"
        )
    };
    below(WARNING, BOX_LABEL);
    below(BOX_LABEL, "/example/orchard-spring");
    below("/example/orchard-spring", "/example/orchard-autumn");
    below("/example/orchard-autumn", "Don't run");
}

#[test]
fn sandbox_always_one_press_asks_the_computers_check_with_the_box_ticked() {
    let (mut rt, wire) = window(with_worktrees);
    hit(&mut rt, BOX);
    assert!(ticked(&rt));
    assert!(wire.borrow().is_empty(), "the box sends nothing");
    assert!(crate::gate::take_attempted().is_empty());
    hit(&mut rt, ALWAYS);
    assert_sent(&wire, "always-with-checkbox", Some(true));
    assert_waiting(&mut rt, &wire);
}

#[test]
fn sandbox_always_unticked_says_so_in_the_answer_and_to_the_gate() {
    let (mut rt, wire) = window(with_worktrees);
    key(&mut rt, Key::Text("2".into()));
    let requests = wire.borrow();
    assert_eq!(requests.len(), 1);
    let body: Value = serde_json::from_slice(requests[0].body()).unwrap();
    assert_eq!(body["params"]["includeWorktrees"], false);
    assert_eq!(
        crate::gate::take_attempted(),
        [super::approval::command_operation(
            requests[0].id(),
            Choice::Always,
            Some(false)
        )]
    );
}

#[test]
fn sandbox_always_space_ticks_the_box_when_it_has_the_keyboard() {
    let (mut rt, wire) = window(with_worktrees);
    rt.update(|_, tx| crate::ui::focus(tx, BOX.to_string()));
    rt.frame(0.);
    key(&mut rt, Key::Text(" ".into()));
    wait(&mut rt, "the box ticked", ticked);
    key(&mut rt, Key::Text(" ".into()));
    wait(&mut rt, "the box unticked", |rt| !ticked(rt));
    key(&mut rt, Key::Text(" ".into()));
    wait(&mut rt, "the box ticked again", ticked);
    assert!(wire.borrow().is_empty(), "the box sends nothing");
    hit(&mut rt, ALWAYS);
    assert_sent(&wire, "always-with-checkbox", Some(true));
}

#[test]
fn sandbox_always_without_worktrees_sends_no_box() {
    let (mut rt, wire) = window(without_worktrees);
    key(&mut rt, Key::Text("2".into()));
    assert_sent(&wire, "always-without-checkbox", None);
    assert_waiting(&mut rt, &wire);
}

#[test]
fn sandbox_always_moves_dont_run_to_three_and_never_sends_the_box_with_it() {
    let (mut rt, wire) = window(with_worktrees);
    hit(&mut rt, BOX);
    key(&mut rt, Key::Text("3".into()));
    let requests = wire.borrow();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].choice(), "decline");
    assert!(!requests[0].checks_command(), "declining asks no check");
    assert_eq!(requests[0].timeout(), Duration::from_secs(20));
    let body: Value = serde_json::from_slice(requests[0].body()).unwrap();
    assert!(body["params"].get("includeWorktrees").is_none());
    assert!(top_of(&rt, CONFIRM).is_none());
}

/// The command card's answer pressed by `press` as often as it asks for where
/// no check follows, twice to run it and once to refuse: the choices sent and
/// the operations the window's gate passed.
fn answer_without_a_check(
    row: &str,
    press: impl Fn(&mut Runtime<App>),
) -> (Vec<String>, Vec<alfonso_core::gate::Operation>) {
    let (mut rt, wire) = window(with_worktrees);
    advertise_card_checks(&mut rt, "cingulate");
    let _ = crate::gate::take_authorized();
    if row != DECLINE {
        press(&mut rt);
        assert!(wire.borrow().is_empty(), "one press ran the command");
        rt.frame(1.);
    }
    press(&mut rt);
    crate::screen_tests::settle(&mut rt, 3);
    let choices = wire
        .borrow()
        .iter()
        .map(|request| request.choice().to_owned())
        .collect();
    (choices, crate::gate::take_authorized())
}

#[test]
fn return_on_a_focused_command_answer_answers_as_its_number_key_does() {
    use super::approval_tests::return_keys::{physical_number, return_on};
    for (digit, row) in [('1', RUN), ('3', DECLINE)] {
        let by_number = answer_without_a_check(row, |rt| physical_number(rt, digit));
        assert_eq!(by_number.0.len(), 1, "the number key answers");
        let by_return = answer_without_a_check(row, |rt| return_on(rt, row));
        assert_eq!(by_return, by_number, "Return on the focused {row}");
    }
}
