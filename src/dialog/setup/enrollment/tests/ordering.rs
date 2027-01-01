use std::sync::OnceLock;

use alfonso_core::setup::inputs::Entry;
use serde_json::{Value, json};

use super::*;
use crate::dialog::setup as ui;
use crate::source::setup::Recording;

const SEARCH: &str = "Search by meaning";
const FINISHED: &str = "CortexKit is set up";
const FULL_INSTALL: &str =
    include_str!("../../../../../fixtures/ck-setup-stream-v1/full-install.jsonl");
const NOT_CONFIRMED: &str =
    include_str!("../../../../../fixtures/login-pair-new-computer-v1/not-confirmed.jsonl");
const CONNECT_ONLY: &str = include_str!(
    "../../../../../fixtures/login-pair-new-computer-v1/in-the-account-but-connected-with-nothing.jsonl"
);
const SIGN_IN: &str =
    include_str!("../../../../../fixtures/login-pair-sign-in-json-v1/joined.jsonl");

pub(super) fn wait_for_program(rt: &mut Runtime<App>, program: Program) {
    for _ in 0..30 {
        if rt.state.setup_run.enrollment.started.contains(&program) {
            return;
        }
        settle(rt, 1);
    }
    panic!("never started {program:?}");
}

fn stream(offer_first: bool) -> &'static str {
    static FIRST: OnceLock<String> = OnceLock::new();
    static SECOND: OnceLock<String> = OnceLock::new();
    let slot = if offer_first { &FIRST } else { &SECOND };
    slot.get_or_init(|| {
        let line = |source: &str, at: usize| -> Value {
            serde_json::from_str(source.lines().nth(at).unwrap()).unwrap()
        };
        let offer = line(scenes::STREAM, 13);
        let search = line(FULL_INSTALL, 41);
        let mut lines = (0..13)
            .map(|at| line(scenes::STREAM, at))
            .collect::<Vec<_>>();
        lines.extend(if offer_first {
            [offer, search]
        } else {
            [search, offer]
        });
        // A part can still report progress while the installer is waiting
        // for its question to be answered.
        lines.push(line(scenes::STREAM, 7));
        lines.extend((16..18).map(|at| line(scenes::STREAM, at)));
        lines
            .into_iter()
            .enumerate()
            .map(|(at, mut value)| {
                value["seq"] = json!(at + 1);
                value.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn frame(stdout: &'static str, lines: usize, exit: Option<i32>) -> Runtime<App> {
    let mut rt = window_of((1024., 768.));
    rt.update(|s, _| {
        let owner = s.windows.first_id();
        ui::begin(
            s,
            owner,
            Entry::RunAgain,
            Some(Recording::Stream {
                stdout,
                lines,
                exit,
            }),
        );
        ui::show_full(s, owner);
        s.set_run(Run::classify(false, false, false, false, false).with_setup(true));
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(scenes::NOW as i64)));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    rt
}

fn advance(
    rt: &mut Runtime<App>,
    stdout: &'static str,
    from: usize,
    through: usize,
    exit: Option<i32>,
) {
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, stdout, from, through, exit)
    });
}

fn answers(rt: &mut Runtime<App>) -> Vec<Value> {
    let mut answers = Vec::new();
    rt.update(|s, _| answers = s.setup_run.take_inputs());
    answers
        .iter()
        .map(|line| serde_json::from_slice(line.as_bytes()).unwrap())
        .collect()
}

#[test]
fn code_displaces_only_an_untouched_question_and_puts_it_back_afterwards() {
    let refused: Value = serde_json::from_str(NOT_CONFIRMED.lines().last().unwrap()).unwrap();
    for offer_first in [true, false] {
        let stdout = stream(offer_first);
        let mut rt = frame(stdout, 14, None);
        until(
            &mut rt,
            if offer_first {
                super::super::READY
            } else {
                SEARCH
            },
        );
        if !offer_first {
            assert!(rt.state.setup_run.enrollment.started.is_empty());
        }
        advance(&mut rt, stdout, 14, 16, None);
        until(&mut rt, super::super::READY);
        assert!(!show(&rt, SEARCH));
        wait_for_program(&mut rt, Program::Add);
        change(&mut rt, |flow| {
            flow.line(br#"{"event":"confirm"}"#, scenes::NOW);
        });
        until(&mut rt, super::super::VERIFY_CODE);
        assert!(!show(&rt, SEARCH));
        let denied = offer_first;
        if denied {
            change(&mut rt, |flow| {
                flow.line(refused.to_string().as_bytes(), scenes::NOW);
                flow.ended(Some(4));
            });
            until(&mut rt, refused["message"].as_str().unwrap());
        } else {
            change(&mut rt, |flow| {
                flow.line(scenes::CODE, scenes::NOW);
            });
            until(&mut rt, "The code is shown in your own window.");
        }
        key(&mut rt, Key::Escape);
        until(&mut rt, SEARCH);
        assert!(answers(&mut rt).is_empty());
        physical_return(&mut rt);
        assert_eq!(
            answers(&mut rt),
            [json!({"type":"answer","id":3,"choice":0})]
        );
    }
}

#[test]
fn a_question_with_a_choice_or_keyboard_focus_goes_before_the_password() {
    for picked in [true, false] {
        let stdout = stream(false);
        let mut rt = frame(stdout, 14, None);
        until(&mut rt, SEARCH);
        let choice = usize::from(picked);
        if picked {
            key(&mut rt, Key::Down);
            rt.update(|_, tx| tx.focus(ui::SURFACE, false));
        } else {
            rt.update(|_, tx| tx.focus(ui::draw::choice_key(choice), false));
        }
        settle(&mut rt, 2);
        advance(&mut rt, stdout, 14, 16, None);
        settle(&mut rt, 3);
        assert!(show(&rt, SEARCH));
        assert!(rt.state.setup_run.enrollment.started.is_empty());
        rt.update(|_, tx| tx.focus(ui::SURFACE, false));
        settle(&mut rt, 2);
        assert!(show(&rt, SEARCH));
        physical_return(&mut rt);
        assert_eq!(
            answers(&mut rt),
            [json!({"type":"answer","id":3,"choice":choice})]
        );
        until(&mut rt, super::super::READY);
        wait_for_program(&mut rt, Program::Add);
    }
}

fn begin_review(rt: &mut Runtime<App>) {
    until(rt, super::super::READY);
    wait_for_program(rt, Program::Add);
    change(rt, |flow| {
        flow.line(scenes::ADDED, scenes::NOW);
        flow.ended(Some(0));
    });
    until(rt, "connects after Continue");
}

#[test]
fn the_deferred_question_and_its_install_work_go_before_join() {
    let stdout = stream(true);
    let mut rt = frame(stdout, 16, None);
    begin_review(&mut rt);
    assert!(!show(&rt, SEARCH));
    physical_return(&mut rt);
    until(&mut rt, SEARCH);
    wait_for_program(&mut rt, Program::Accept);
    finish_accept(&mut rt);
    assert!(show(&rt, SEARCH));
    physical_return(&mut rt);
    assert_eq!(
        answers(&mut rt),
        [json!({"type":"answer","id":3,"choice":0})]
    );
    for _ in 0..4 {
        settle(&mut rt, 1);
        assert!(show(&rt, "Setting up CortexKit"));
        assert!(!show(&rt, super::super::TITLE_ADDED));
        assert!(!show(&rt, FINISHED));
    }
    assert!(
        !rt.state
            .setup_run
            .enrollment
            .started
            .contains(&Program::Join)
    );
    advance(&mut rt, stdout, 16, 18, None);
    joined_frames(&mut rt);
    assert!(
        !rt.state
            .setup_run
            .enrollment
            .started
            .contains(&Program::Join)
    );
    advance(&mut rt, stdout, 18, 18, Some(0));
    wait_for_program(&mut rt, Program::Join);
    joined_frames(&mut rt);
}

fn finish_accept(rt: &mut Runtime<App>) {
    change(rt, |flow| {
        flow.line(br#"{"event":"accepted"}"#, scenes::NOW);
        flow.line(
            br#"{"event":"done","accepted":true,"account":"made-up-account","works_with":[]}"#,
            scenes::NOW,
        );
        flow.ended(Some(0));
    });
}

fn joined_frames(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        settle(rt, 1);
        assert!(show(rt, super::super::TITLE_ADDED));
        assert!(!show(rt, FINISHED));
        assert!(rect_of(rt, "setup-open-app").is_none());
    }
}

#[test]
fn every_frame_after_continue_waits_for_the_join_answer() {
    const JOIN: &str =
        include_str!("../../../../../fixtures/setup-add-computer-v1-pretag/shared.jsonl");
    let mut rt = frame(scenes::STREAM, 14, None);
    begin_review(&mut rt);
    physical_return(&mut rt);
    joined_frames(&mut rt);
    finish_accept(&mut rt);
    joined_frames(&mut rt);
    assert!(show(&rt, super::super::GETTING_OTHERS_READY));
    advance(&mut rt, scenes::STREAM, 14, 18, None);
    joined_frames(&mut rt);
    assert!(
        !rt.state
            .setup_run
            .enrollment
            .started
            .contains(&Program::Join)
    );
    advance(&mut rt, scenes::STREAM, 18, 18, Some(0));
    joined_frames(&mut rt);
    assert!(
        rt.state
            .setup_run
            .enrollment
            .started
            .contains(&Program::Join)
    );
    let mut lines = JOIN.lines();
    change(&mut rt, |flow| {
        flow.line(lines.next().unwrap().as_bytes(), scenes::NOW);
    });
    joined_frames(&mut rt);
    change(&mut rt, |flow| {
        flow.line(lines.next().unwrap().as_bytes(), scenes::NOW);
        flow.ended(Some(0));
    });
    until(&mut rt, WORKS);
    assert!(!show(&rt, FINISHED));
    physical_return(&mut rt);
    for _ in 0..4 {
        settle(&mut rt, 1);
        assert!(show(&rt, FINISHED));
        assert!(!show(&rt, super::super::TITLE_ADDED));
    }
}

#[test]
fn reopening_setup_before_continue_returns_to_the_added_review() {
    let mut rt = frame(scenes::STREAM, 18, Some(0));
    begin_review(&mut rt);
    rt.update(crate::dialog::close_now);
    settle(&mut rt, 3);
    assert!(!show(&rt, super::super::TITLE_ADDED));
    rt.update(|s, tx| ui::open(s, Entry::RunAgain, ui::SURFACE, true, tx));
    until(&mut rt, "connects after Continue");
    assert_eq!(rt.state.setup_run.enrollment.started, [Program::Add]);
    physical_return(&mut rt);
    wait_for_program(&mut rt, Program::Accept);
}

fn assert_no_default_return(rt: &mut Runtime<App>, words: &str) {
    until(rt, words);
    rt.update(|_, tx| tx.focus(ui::SURFACE, false));
    settle(rt, 1);
    assert!(
        !show(rt, alfonso_core::input::RETURN),
        "Enter hint on {words}"
    );
    physical_return(rt);
    assert!(show(rt, words), "Enter left {words}");
}

#[test]
fn return_does_not_skip_code_confirmation_or_sign_in_pages() {
    use scenes::Sample;
    let mut rt = window_of((1024., 768.));
    for (sample, words) in [
        (Sample::Preparing, super::super::READY),
        (Sample::Code, "3141 5926 5358"),
        (Sample::Confirm, super::super::VERIFY_CODE),
        (Sample::Taken, super::super::ALLOW),
        (Sample::Waiting, "Waiting for Maya’s phone"),
    ] {
        rt.update(|s, _| scenes::show(s, sample));
        assert_no_default_return(&mut rt, words);
    }

    let mut rt = live_frame(false);
    let line = CONNECT_ONLY
        .lines()
        .find(|line| line.contains(r#""event":"add""#))
        .unwrap();
    change(&mut rt, |flow| {
        flow.line(line.as_bytes(), scenes::NOW);
    });
    assert_no_default_return(&mut rt, "Connect with your other computers");

    rt.update(|_, tx| tx.focus("setup-add-sign-in", false));
    settle(&mut rt, 2);
    physical_return(&mut rt);
    assert_no_default_return(&mut rt, "Getting sign-in ready…");
    change(&mut rt, |flow| {
        flow.ended(None);
    });
    wait_for_program(&mut rt, Program::SignIn);
    for (event, words) in [
        ("link", "Continue in your browser."),
        ("signed_in", "This computer joins"),
        ("code", "Type this code on another device in your account."),
    ] {
        let line = SIGN_IN
            .lines()
            .find(|line| line.contains(&format!(r#""event":"{event}""#)))
            .unwrap();
        change(&mut rt, |flow| {
            flow.line(line.as_bytes(), scenes::NOW);
        });
        assert_no_default_return(&mut rt, words);
    }
}
