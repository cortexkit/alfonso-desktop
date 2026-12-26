//! Window tests of a form that goes on below the edge: its button counts the
//! questions still to read and reads on, by pointer and by key, and only after
//! the last one was in sight does it send the answers.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::model::{Form, Source};
use alfonso_core::panes::ask_dialog as rules;
use rune::{ElementInfo, Runtime};
use serde_json::Value;

use super::answer_tests::{list_asks, physical_chord};
use super::{Dialog, send::SEND_ANSWERS};
use crate::screen_tests::{click, read_form, rect_of, settle, window_of};
use crate::state::App;
use crate::{AskScene, ask_scene};

/// The person's window, and the smallest one the app opens in.
const SIZES: [(f32, f32); 2] = [(1280., 820.), (1000., 620.)];
type Sent = Rc<RefCell<Vec<Value>>>;

/// A window whose sample form `change` changed first, with the requests it
/// sends.
fn window(size: (f32, f32), change: impl Fn(&mut Form) + 'static) -> (Runtime<App>, Sent) {
    let mut rt = window_of(size);
    let sent = Sent::default();
    let wire = sent.clone();
    rt.update(move |s, _| {
        ask_scene(s, AskScene::Form);
        let id = match &*s.windows.first().dialog {
            Some(Dialog::Ask(opened)) => opened.id.clone(),
            _ => panic!("the sample form is open"),
        };
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        change(ask.form.as_mut().unwrap());
        list_asks(s);
        let by = crate::dialog::one_holder::By::Itself(s.windows.first_id());
        super::open(s, by, &id);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
            send.call_started = true;
            wire.borrow_mut().push(send.params.clone());
            Some(Ok(None))
        }));
    });
    settle(&mut rt, 4);
    (rt, sent)
}

fn button(rt: &Runtime<App>) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(SEND_ANSWERS) && !element.exiting)
        .expect("the form's button is drawn")
}

fn says(rt: &Runtime<App>) -> String {
    button(rt).label.unwrap_or_default()
}

fn hit(rt: &mut Runtime<App>) {
    let rect = button(rt).rect;
    click(rt, rect);
    settle(rt, 3);
}

/// Time enough that the next click is no part of a double click.
fn rest(rt: &mut Runtime<App>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// How many questions the button counts, if it counts any.
fn counted(rt: &Runtime<App>) -> Option<usize> {
    let words = says(rt);
    let (count, rest) = words.split_once(' ')?;
    rest.starts_with("more question")
        .then(|| count.parse().unwrap())
}

fn reached(rt: &Runtime<App>) -> usize {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.reached.question,
        _ => panic!("the form is open"),
    }
}

/// Page by page, by the button or by its key: the count goes down to none,
/// nothing is sent on the way, and the keyboard is on the first question that
/// came into sight.
#[test]
fn a_form_reads_on_to_its_last_question_before_it_sends() {
    for size in SIZES {
        for by_key in [false, true] {
            let (mut rt, sent) = window(size, |_| {});
            let place = button(&rt).rect;
            let mut left = counted(&rt).expect("questions follow below the edge");
            let mut presses = 0;
            while let Some(now) = counted(&rt) {
                assert!(now <= left, "{size:?}: {now} after {left}");
                left = now;
                let next = {
                    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
                        panic!("the form is open")
                    };
                    opened.taken.form.as_ref().unwrap().questions.len() - left
                };
                if by_key {
                    physical_chord(&mut rt)
                } else {
                    hit(&mut rt)
                }
                assert!(sent.borrow().is_empty(), "{size:?}: sent on the way");
                assert_eq!(reached(&rt), next, "{size:?}: the first question to read");
                assert!(rect_of(&rt, &format!("form-question-{next}")).is_some());
                assert_eq!(button(&rt).rect, place, "{size:?}: the button moved");
                presses += 1;
                assert!(presses < 20, "{size:?}: the last question never came");
            }
            assert_eq!(says(&rt), rules::SEND_ANSWERS, "{size:?}");
            if !by_key {
                // One quick click more was meant for reading on.
                hit(&mut rt);
                assert!(sent.borrow().is_empty(), "{size:?}: sent by a double click");
                rest(&mut rt);
            }
            if by_key {
                physical_chord(&mut rt)
            } else {
                hit(&mut rt)
            }
            assert_eq!(sent.borrow().len(), 1, "{size:?}, by key: {by_key}");
        }
    }
}

/// A form that fits sends at once.
#[test]
fn a_form_that_fits_says_send_answers_at_once() {
    let (mut rt, sent) = window(SIZES[0], |form| form.questions.truncate(1));
    assert_eq!(says(&rt), rules::SEND_ANSWERS);
    hit(&mut rt);
    assert_eq!(sent.borrow().len(), 1);
}

/// Scrolling back up takes nothing back; a form its agent changed has to be
/// read again.
#[test]
fn a_changed_form_is_read_afresh() {
    let (mut rt, sent) = window(SIZES[1], |_| {});
    read_form(&mut rt);
    assert_eq!(says(&rt), rules::SEND_ANSWERS);
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!("the form is open")
        };
        let form = opened.taken.form.as_mut().unwrap();
        form.revision += 1;
        let id = opened.id.clone();
        let form = form.clone();
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        ask.form = Some(form);
        list_asks(s);
    });
    settle(&mut rt, 4);
    assert!(counted(&rt).is_some(), "{}", says(&rt));
    physical_chord(&mut rt);
    assert!(sent.borrow().is_empty());
}
