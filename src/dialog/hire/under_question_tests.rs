//! A click on a question's notification while the hire form is open: the
//! question stands over the form, and the form is there as it was once the
//! question closes, with what came back for it meanwhile.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use alfonso_core::gate::{DWELL, Gate, Operation, Press};
use alfonso_core::model::AskKind;
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Runtime};

use super::tests::{fill, reef, sent, until, window};
use super::*;
use crate::dialog::Dialog;
use crate::screen_tests::{click_notification, keyboard_at, rect_of, settle};
use crate::state::FIRST;

const TYPED: &str = "Triage new GitHub issues for this project.";

/// The first two questions of the sample.
fn questions(rt: &Runtime<App>) -> [String; 2] {
    let asks = rt.state.model.asks.iter();
    let mut asks = asks.filter(|ask| ask.kind == AskKind::Ask && ask.hire.is_none());
    let mut next = || {
        asks.next()
            .expect("the sample has two questions")
            .id
            .clone()
    };
    [next(), next()]
}

/// The questions the first window shows, from the open dialog down, with
/// `form` for the hire form.
fn stack(rt: &Runtime<App>) -> Vec<String> {
    let window = rt.state.windows.first();
    let covered = window.covered_dialogs.iter().rev();
    window
        .dialog
        .iter()
        .chain(covered.map(|(dialog, _)| dialog))
        .map(|dialog| match dialog {
            Dialog::Ask(opened) => opened.id.clone(),
            Dialog::Hire(_) => "form".into(),
            _ => "another".into(),
        })
        .collect()
}

fn escape(rt: &mut Runtime<App>) {
    rt.key(KeyEvent::from(Key::Escape));
    settle(rt, 3);
}

fn form(rt: &Runtime<App>) -> &Opened {
    opened(&rt.state, FIRST).expect("the form is open")
}

#[test]
fn a_clicked_question_stands_over_the_hire_form_and_leaves_it_as_it_was() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    let [first, second] = questions(&rt);
    let at = keyboard_at(&rt).expect("the form has the keyboard");
    assert_eq!(at, PURPOSE);

    click_notification(&mut rt, &first);
    assert_eq!(stack(&rt), [first.as_str(), "form"]);
    assert_ne!(keyboard_at(&rt).as_deref(), Some(PURPOSE));
    // Another question takes the place of that one, not of the form.
    click_notification(&mut rt, &second);
    assert_eq!(stack(&rt), [second.as_str(), "form"]);

    escape(&mut rt);
    assert_eq!(stack(&rt), ["form"]);
    assert_eq!(form(&rt).purpose.text, TYPED);
    assert_eq!(form(&rt).name.text, "hiree");
    assert!(rect_of(&rt, HIRE).is_some(), "the form isn't drawn");
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PURPOSE));
    rt.key(KeyEvent::from(Key::Text(" Daily.".into())));
    settle(&mut rt, 2);
    assert_eq!(form(&rt).purpose.text, format!("{TYPED} Daily."));
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

/// The question that came up is new to the person: a press right after the
/// click counts for nothing, and one after the usual wait does.
#[test]
fn a_press_on_the_question_over_a_form_waits_its_usual_time() {
    let (mut rt, _) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    let [question, _] = questions(&rt);
    let allowed = |rt: &mut Runtime<App>| {
        let seen = Rc::new(Cell::new(false));
        let out = seen.clone();
        rt.update(move |s, _| {
            let operation = Operation {
                kind: "ask.answer",
                target: "the question".into(),
                choice: "Yes".into(),
            };
            out.set(s.allows_press(FIRST, "option", &operation, Press::Direct));
        });
        seen.get()
    };
    // The gate other tests pin as settled never waits again.
    rt.update(|s, _| {
        let long_ago = crate::gate::now(s) - DWELL * 2;
        let mut gate = Gate::default();
        gate.set_active(s.windows.number(FIRST), true, long_ago);
        *s.windows.first_mut().gate = gate;
    });
    assert!(allowed(&mut rt), "the form had been there for a while");
    click_notification(&mut rt, &question);
    assert!(
        !allowed(&mut rt),
        "a press on the page that just came counted"
    );
    // The gate's clock follows the frames'.
    let step = Duration::from_millis(50);
    for _ in 0..=DWELL.as_millis() / step.as_millis() {
        rt.frame(step.as_secs_f64());
    }
    assert!(allowed(&mut rt));
}

/// Where no form is open, a question takes the place of the one before.
#[test]
fn a_clicked_question_still_takes_the_place_of_another() {
    let (mut rt, _) = window(&["hire-supervised-resumed"]);
    let [first, second] = questions(&rt);
    click_notification(&mut rt, &first);
    click_notification(&mut rt, &second);
    assert_eq!(stack(&rt), [second]);
}

/// The answer to the hire comes while the question covers the form.
#[test]
fn what_the_form_sent_lands_in_it_under_the_question() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    let [question, _] = questions(&rt);
    // The hire is on its way, as Hire leaves the form.
    let on_its_way = Rc::new(RefCell::new(None));
    let out = on_its_way.clone();
    rt.update(move |s, _| {
        let opened = opened_mut(s, FIRST).unwrap();
        let (_, request, name) = opened
            .form
            .request(&opened.purpose.text, &opened.name.text, opened.key)
            .expect("a filled form");
        opened.page = Page::Making(Box::new(Making::new(name, request.clone(), None)));
        *out.borrow_mut() = Some((request, opened.opening().to_owned()));
    });
    click_notification(&mut rt, &question);
    assert_eq!(stack(&rt), [question.as_str(), "form"]);

    let (request, opening) = on_its_way.take().unwrap();
    rt.update(move |s, _| {
        source::send_at(s, FIRST, Call::Hire(request), opening, WritePlace::Here);
        s.wake_for_poll();
    });
    settle(&mut rt, 3);
    assert_eq!(stack(&rt), [question.as_str(), "form"]);
    escape(&mut rt);
    until(&mut rt, "the hire started", |s| {
        matches!(
            opened(s, FIRST).map(|opened| &opened.page),
            Some(Page::Making(making)) if making.started() == Some("agent_00000004")
        )
    });
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1, "it hired twice");
}
