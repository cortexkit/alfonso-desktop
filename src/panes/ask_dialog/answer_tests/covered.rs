//! What comes back for an answer while the person has something else open
//! over its question, such as a photo from the thread, or has closed it.

use super::*;
use crate::dialog::one_holder::By;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::state::FIRST;

const WORDS: &str = "Yes, print it.";

fn cover(s: &mut App, which: impl Which) {
    s.cover_with_reader(which, Dialog::SettingsProtection("cover".into()), None);
}

fn press_send(rt: &mut Runtime<App>) {
    rt.frame(1.);
    let button = rect_of(rt, &format!("{OWN_WORDS}-send")).expect("the button that sends");
    click_at(rt, button, 0.);
    settle(rt, 2);
}

/// A question closed while its answer is on its way says so when it is
/// opened again, and takes no second one. An answer that wasn't taken in the
/// meantime is named at the next opening, once.
#[test]
fn an_answer_refused_after_its_question_closed_is_named_at_the_next_opening() {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ANSWER, WORDS);
    press_send(&mut rt);
    close_and_open_again(&mut rt, &id);
    assert!(!send::can_act(&rt.state, FIRST), "another answer could go");
    let mut labels = rt.elements().into_iter().filter_map(|drawn| drawn.label);
    assert!(labels.any(|label| label == answer::SENDING_ANSWER_LABEL));

    rt.update(|s, _| s.close_dialog(FIRST));
    let refused = Refused {
        answered: true,
        ..Refused::new("Not accepted.")
    };
    land_question(&mut rt, &wire, Err(refused));
    assert!(listed(&rt, &id));
    let words = "Your answer wasn\u{2019}t sent. Not accepted.";
    for (says, opening) in [(true, "the next"), (false, "a later")] {
        let id = id.clone();
        rt.update(move |s, _| assert!(open(s, By::Itself(s.windows.first_id()), &id)));
        settle(&mut rt, 3);
        assert!(send::can_act(&rt.state, FIRST));
        assert_eq!(top_of(&rt, words).is_some(), says, "{opening} opening");
        rt.update(|s, _| s.close_dialog(FIRST));
        settle(&mut rt, 2);
    }
    assert_eq!(sent(&wire).len(), 1);
}

/// An answer that may have arrived is kept in the question to go again, and
/// isn't called unsent.
#[test]
fn an_answer_lost_after_its_question_closed_is_not_called_unsent() {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ANSWER, WORDS);
    press_send(&mut rt);
    rt.update(|s, _| s.close_dialog(FIRST));
    land_question(&mut rt, &wire, Err(lost()));
    close_and_open_again(&mut rt, &id);
    assert!(top_of(&rt, answer::RETRY_DRAFT).is_some());
    let mut texts = rt.elements().into_iter().filter_map(|drawn| drawn.text);
    assert!(!texts.any(|text| text.starts_with("Your answer wasn\u{2019}t sent")));
}

/// An answer that is taken closes its question alone: what the person looks
/// at over it stays, and nothing answered comes back under it.
#[test]
fn a_taken_answer_closes_its_question_under_what_covers_it() {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ANSWER, WORDS);
    press_send(&mut rt);
    assert_eq!(sent(&wire).len(), 1);
    rt.update(|s, _| cover(s, FIRST));
    settle(&mut rt, 2);
    land_question(&mut rt, &wire, Ok(None));
    settle(&mut rt, 2);
    assert!(!listed(&rt, &id));
    let window = rt.state.windows.first();
    assert!(
        matches!(&*window.dialog, Some(Dialog::SettingsProtection(_))),
        "what covered the question closed"
    );
    assert!(window.covered_dialogs.is_empty(), "the question stayed");
    rt.update(|s, _| s.close_dialog(FIRST));
    assert!(rt.state.windows.first().dialog.is_none());
}

/// The first window's poll takes the reply for a question that another
/// window holds under something else. The question must not say for good
/// that its answer is being sent.
#[test]
fn a_refused_answer_reaches_a_covered_question_in_another_window() {
    let (mut rt, b) = two_windows();
    let wire = Shared::default();
    let asks = rt.state.model.asks.iter();
    let mut asks = asks.filter(|ask| ask.kind == AskKind::Ask && ask.hire.is_none());
    let id = asks.next().expect("the sample has an ask").id.clone();
    let calls = wire.clone();
    rt.update(move |s, _| {
        list_asks(s);
        s.model.source = Source::Live;
        s.panes.ask_dialog.wire = Some(Box::new(move |asked, send| {
            send.call_started = true;
            let mut wire = calls.borrow_mut();
            wire.record(send);
            wire.held = Some((asked.clone(), send.clone()));
            None
        }));
    });
    let ask = id.clone();
    in_window(&mut rt, &b, move |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        assert!(open(s, By::Press(tx), &ask));
        field_editor(s, tx.window_key(), &ask, ANSWER)
            .after
            .insert(WORDS);
        keep_field(s, tx.window_key(), &ask, ANSWER);
    });
    rt.with_window(&b, |window| {
        settle(window, 3);
        press_send(window);
    })
    .expect("the second window is open");
    assert_eq!(sent(&wire).len(), 1);
    in_window(&mut rt, &b, |s, tx| cover(s, tx.window_key()));

    let refused = Refused {
        answered: true,
        ..Refused::new("Not accepted.")
    };
    land_question(&mut rt, &wire, Err(refused));
    in_window(&mut rt, &b, |s, tx| s.close_dialog(tx.window_key()));
    rt.with_window(&b, |window| {
        settle(window, 3);
        assert!(top_of(window, "Not accepted.").is_some());
    })
    .expect("the second window is open");
    match &*rt.state.windows.get(Some(b.as_str())).dialog {
        Some(Dialog::Ask(opened)) => assert!(!opened.exchange.sending, "it sends for good"),
        _ => panic!("the question is open"),
    }
}
