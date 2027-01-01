use std::sync::mpsc::channel;

use super::*;
use crate::screen_tests::{labelled, top_of};
use crate::source::desktop_account::Driver;
use crate::source::setup::enrollment::resume;

const COMES_ALONG: &str =
    include_str!("../../../../../fixtures/login-pair-earlier-work-v1-pretag/it-comes-along.jsonl");
const STAYS_APART: &str =
    include_str!("../../../../../fixtures/login-pair-earlier-work-v1-pretag/it-stays-apart.jsonl");
const QUESTION: &str = "This computer was in another account. Confirm that it’s you to bring its chats, saved keys and permissions along.";
const APART: &str = "Your earlier work on this computer stays apart. You can bring it in later, in Alfonso under Computers.";
const ADDED: &str = "This computer is added";
const CONTINUE: &str = "setup-add-continue";

fn setup_review() -> Runtime<App> {
    let mut rt = window_of((1024., 768.));
    rt.update(|s, _| {
        scenes::show(s, scenes::Sample::MacReview);
        s.data
            .setup
            .as_mut()
            .unwrap()
            .enrollment
            .as_mut()
            .unwrap()
            .sample = false;
        s.set_run(Run::classify(false, false, false, false, false).with_setup(true));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    until(&mut rt, ADDED);
    rt
}

fn computers_review() -> Runtime<App> {
    const STATUS: &[u8] = include_bytes!(
        "../../../../../fixtures/login-pair-new-computer-v1.1-pretag/status-before-continue.jsonl"
    );
    const REVIEW: &[u8] = include_bytes!(
        "../../../../../fixtures/login-pair-new-computer-v1/setup-closed-before-continue-then-called-again.jsonl"
    );
    let mut rt = window_of((1200., 1100.));
    let (status, status_in) = channel();
    let (review, review_in) = channel();
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.set_run(Run::classify(false, false, false, false, false));
        s.panes.computers.account =
            Driver::for_test(alfonso_fed::RuntimeState::NotJoined { reason: None });
        Driver::read_companion_continue_for_test(&mut s.data);
        s.setup_run.enrollment.resume.status_script = Some(status_in);
        s.setup_run.enrollment.resume.review_script = Some(review_in);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    status.send(resume::recorded((0, STATUS), None)).unwrap();
    let reopen = |rt: &Runtime<App>| labelled(rt, crate::dialog::setup::CONTINUE_ADDED);
    for _ in 0..30 {
        if reopen(&rt).is_some() {
            break;
        }
        settle(&mut rt, 1);
    }
    let rect = reopen(&rt).expect("reopen the review from Computers");
    click(&mut rt, rect);
    review
        .send(resume::recorded((0, STATUS), Some((0, REVIEW))))
        .unwrap();
    until(&mut rt, ADDED);
    assert!(rt.state.setup_run.enrollment.started.is_empty());
    rt
}

fn enter_status(rt: &mut Runtime<App>, text: &str) {
    // The invisible text sizing the slot isn't the painted status.
    for _ in 0..30 {
        if rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some("setup-add-status")
                && e.text.as_deref() == Some(text)
        }) {
            return;
        }
        settle(rt, 1);
    }
    panic!("the Continue status never showed {text:?}");
}

fn press_continue(rt: &mut Runtime<App>) -> [f32; 4] {
    settle(rt, 35);
    crate::gate::take_authorized();
    let button = rect_of(rt, CONTINUE).unwrap();
    click(rt, button);
    ordering::wait_for_program(rt, Program::Accept);
    enter_status(rt, "Connecting this computer…");
    assert_eq!(crate::gate::take_authorized().len(), 1);
    button
}

#[test]
fn earlier_work_recordings_in_setup_and_computers() {
    for frame in [setup_review, computers_review] {
        for (recording, stays) in [(COMES_ALONG, false), (STAYS_APART, true)] {
            let mut rt = frame();
            let places = |rt: &Runtime<App>| {
                (
                    top_of(rt, ADDED),
                    rect_of(rt, "setup-add-computers"),
                    rect_of(rt, CONTINUE),
                )
            };
            let before = places(&rt);
            assert!(before.0.is_some() && before.1.is_some() && before.2.is_some());
            let button = press_continue(&mut rt);
            assert_eq!(places(&rt), before);

            let mut lines = recording.lines();
            let accepted = lines.next().unwrap();
            change(&mut rt, |flow| {
                flow.line(accepted.as_bytes(), scenes::NOW);
            });
            enter_status(&mut rt, QUESTION);
            assert_eq!(places(&rt), before);
            let confirm = lines.next().unwrap();
            change(&mut rt, |flow| {
                flow.line(confirm.as_bytes(), scenes::NOW);
            });
            physical_return(&mut rt);
            click(&mut rt, button);
            for _ in 0..3 {
                settle(&mut rt, 1);
                assert_eq!(places(&rt), before);
            }
            enter_status(&mut rt, QUESTION);
            assert!(crate::gate::take_authorized().is_empty());
            assert_eq!(rt.state.setup_run.enrollment.started, [Program::Accept]);

            let done = lines.next().unwrap();
            change(&mut rt, |flow| {
                flow.line(done.as_bytes(), scenes::NOW);
                flow.ended(Some(0));
            });
            ordering::wait_for_program(&mut rt, Program::Join);
            assert!(!show(&rt, APART));
            change(&mut rt, |flow| {
                flow.line(scenes::JOINED, scenes::NOW);
                flow.ended(Some(0));
            });
            until(&mut rt, WORKS);
            assert_eq!(top_of(&rt, ADDED), before.0);
            let [x, y, w, h] = rect_of(&rt, super::super::MAIN).unwrap();
            assert_eq!([x + w, y, h], [button[0] + button[2], button[1], button[3]]);
            assert_eq!(show(&rt, APART), stays);
            if stays {
                let area = rect_of(&rt, "setup-add-computers").unwrap();
                assert!(top_of(&rt, APART).unwrap() >= area[1] + area[3]);
            }
            assert!(crate::gate::take_authorized().is_empty());
        }
    }
}

#[test]
fn earlier_work_connection_unconfirmed_offers_only_a_retry_of_join() {
    let mut rt = setup_review();
    press_continue(&mut rt);
    change(&mut rt, |flow| {
        for line in COMES_ALONG.lines() {
            flow.line(line.as_bytes(), scenes::NOW);
        }
        flow.ended(Some(0));
    });
    ordering::wait_for_program(&mut rt, Program::Join);
    change(&mut rt, |flow| {
        flow.line(
            br#"{"schema":"ck.setup.join/v1","event":"accepted"}"#,
            scenes::NOW,
        );
        flow.line(br#"{"schema":"ck.setup.join/v1","event":"refused","code":"connection_unconfirmed","message":"This computer is added. CortexKit couldn't see yet whether it connects with your other computers. Try again."}"#, scenes::NOW);
        flow.ended(Some(0));
    });
    enter_status(
        &mut rt,
        "This computer is added. CortexKit couldn’t see yet whether it connects with your other computers.",
    );
    assert!(top_of(&rt, ADDED).is_some());
    assert!(rect_of(&rt, CONTINUE).is_none());
    assert!(rect_of(&rt, "setup-add-undo").is_none());
    assert_eq!(
        rt.state.setup_run.enrollment.started,
        [Program::Accept, Program::Join]
    );
    physical_return(&mut rt);
    for _ in 0..30 {
        if rt.state.setup_run.enrollment.started.len() == 3 {
            break;
        }
        settle(&mut rt, 1);
    }
    assert_eq!(
        rt.state.setup_run.enrollment.started,
        [Program::Accept, Program::Join, Program::Join]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
}
