//! A question that a Fonso asked another one instead of the person: its card, the
//! dialog that only shows it, and what happens when it changes under the reader.

use std::time::Instant;

use alfonso_core::gate::DWELL;
use alfonso_core::model::Closing;
use alfonso_core::wire::asks;
use alfonso_core::wire::snapshot::Update;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::with_fonso_scenes::{ANSWERED, OPEN, both, chat, open, page, read, reply};
use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

const ANSWER: &str = include_str!("../../../fixtures/ask-recipient-v1/get-answered.json");
const PERSON: &str = include_str!("../../../fixtures/ask-recipient-v1/get-person.json");

/// A window with the asking Fonso's chat, and the names of both Fonsos.
fn window(size: (f32, f32)) -> (Runtime<App>, String, String) {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        chat(s, "Should I continue?");
    });
    settle(&mut rt, 4);
    let (asker, fonso) = both(&rt.state);
    let name = |id: &str| rt.state.model.agent(id).unwrap().name.clone();
    let (asker, fonso) = (name(&asker), name(&fonso));
    (rt, asker, fonso)
}

/// Draws until `ready`, which `what` says in words.
fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..200 {
        if ready(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("never: {what}");
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

/// The key of the card on which `question` stands.
fn card(rt: &Runtime<App>, question: &str) -> String {
    let found = rt.elements().into_iter().find(|e| {
        e.label.as_deref() == Some(question)
            && e.key.as_deref().is_some_and(|key| key.starts_with("ask-"))
    });
    found.and_then(|e| e.key).expect("the question's card")
}

fn press_card(rt: &mut Runtime<App>, question: &str) {
    let key = card(rt, question);
    let at = rect_of(rt, &key).unwrap();
    click(rt, at);
    settle(rt, 3);
}

fn opened(rt: &Runtime<App>) -> &Opened {
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the question isn't open")
    };
    opened
}

/// Presses `key` as the person does, with the keyboard in the dialog itself, where its
/// own keys count.
fn press(rt: &mut Runtime<App>, key: &str) {
    let inside = rt
        .elements()
        .into_iter()
        .any(|e| e.focused && e.key.as_deref() == Some(SURFACE));
    assert!(inside, "the dialog doesn't have the keyboard");
    let pressed = match key {
        "enter" => Key::Enter,
        letter => Key::Text(letter.into()),
    };
    match key {
        "k" | "q" => {
            rt.key(KeyEvent {
                key: pressed,
                mods: Mods::default(),
            });
            settle(rt, 2);
        }
        _ => super::answer_tests::physical(rt, pressed),
    }
}

/// Every control that answers, ends, keeps or asks about a question.
const CONTROLS: [&str; 5] = [
    "option-1",
    "option-2",
    super::send::DISMISS,
    QUESTION,
    OWN_WORDS,
];

fn no_controls(rt: &Runtime<App>) {
    for key in CONTROLS {
        assert!(rect_of(rt, key).is_none(), "{key} is offered");
    }
}

/// The Fonso that had the question passes it on: the list of the asks waiting on the
/// person has it from now on, as Agent Coordination records such a one.
fn pass_on(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let mut row = reply(s, PERSON, OPEN)["result"].clone();
        row["deliver"] = "desktop".into();
        let body = serde_json::to_vec(&serde_json::json!({"result": [row]})).unwrap();
        let (rows, unreadable) = asks::pending(&body).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let mut ask = rows[0].ask.clone();
        ask.agent = both(s).0;
        s.data.asks.apply(Update::All { rows, at: None });
        s.model.asks.push(ask);
    });
}

#[test]
fn the_cards_say_who_was_asked_who_answered_and_what_waits() {
    let (rt, _, fonso) = window((1200., 900.));
    // The name is the fleet's, not the recording's.
    assert_ne!(fonso, "Ada");
    assert!(says(&rt, &format!("Asked {fonso}")));
    assert!(says(&rt, &format!("Waits for {fonso}")));
    assert!(says(&rt, &format!("{fonso} answered \u{b7} Continue")));
    for wrong in ["Asked you", "Asks you", "Closed", "Waiting for your answer"] {
        assert!(!says(&rt, wrong), "{wrong}");
    }
}

#[test]
fn a_question_with_another_fonso_opens_to_be_read_and_takes_nothing() {
    for size in [(1440., 900.), (700., 900.)] {
        let (mut rt, asker, fonso) = window(size);
        press_card(&mut rt, "Should I continue?");
        assert_eq!(opened(&rt).id, OPEN);
        let line = format!("{asker} asked {fonso}, not you. {fonso} answers it.");
        for words in [line.as_str(), "Continue", "Wait", "harbour-chart.md"] {
            assert!(says(&rt, words), "{size:?}: {words}");
        }
        no_controls(&rt);
        // None of the keys that act on a question of the person's does here.
        crate::gate::take_authorized();
        for key in ["1", "2", "d", "d", "k", "q", "enter"] {
            press(&mut rt, key);
        }
        assert!(opened(&rt).armed.is_none() && opened(&rt).keep.note.is_none());
        assert!(!opened(&rt).exchange.sending);
        assert_eq!(crate::gate::take_authorized(), []);
        no_controls(&rt);
    }
}

#[test]
fn a_file_of_such_a_question_can_be_read_and_takes_no_notes() {
    let (mut rt, ..) = window((1440., 900.));
    rt.update(|s, _| {
        use alfonso_core::wire::artifacts::{Content, Described};
        let text = b"# The harbour\n\nThe east pier is closed.\n".to_vec();
        let described = Described {
            kind: "file".into(),
            title: "harbour-chart.md".into(),
            mime: "text/markdown".into(),
            made_by: None,
            url: None,
            byte_count: Some(text.len() as u64),
            source_path: None,
        };
        let content = Content::Bytes {
            mime: "text/markdown".into(),
            bytes: std::sync::Arc::new(text),
            sealed: true,
            at: Instant::now(),
        };
        crate::panes::document::sample_artifact(s, "art_chart", described, content);
    });
    press_card(&mut rt, "Should I continue?");
    let file = |rt: &mut Runtime<App>| {
        rt.update(|s, tx| super::set_reading(s, Some(0), Some(tx)));
        settle(rt, 6);
        let reads = rt.elements().into_iter().any(|e| {
            let text = e.text.as_deref();
            text.is_some_and(|text| text.contains("The east pier is closed."))
        });
        assert!(reads, "the file isn't shown");
        opened(rt).document.as_ref().unwrap().takes_notes()
    };
    assert!(!file(&mut rt), "there is nobody to send a note to");
    // The same file of the same question, once that is the person's.
    rt.update(|s, tx| super::set_reading(s, None, Some(tx)));
    pass_on(&mut rt);
    until(&mut rt, "it was passed on", |rt| {
        opened(rt).closed.is_none()
    });
    assert!(file(&mut rt));
}

/// While the dialog shows it, the question is passed on: it becomes the person's own in
/// the same place, and its new controls take no press meant for what was there before.
#[test]
fn a_question_passed_on_becomes_the_persons_own_in_place() {
    let (mut rt, _, fonso) = window((1440., 900.));
    press_card(&mut rt, "Should I continue?");
    let frame = |rt: &Runtime<App>| rect_of(rt, SURFACE).unwrap();
    let words = |rt: &Runtime<App>| top_of(rt, "Checks are green.").unwrap();
    let (size, at) = (frame(&rt), words(&rt));
    pass_on(&mut rt);
    until(&mut rt, "it can be answered now", |rt| {
        rect_of(rt, "option-1").is_some()
    });
    assert!(rect_of(&rt, super::send::DISMISS).is_some());
    assert!(!says(&rt, &format!("Waits for {fonso}")));
    assert!(
        says(&rt, "Waiting for your answer"),
        "the card says so, too"
    );
    assert_eq!(frame(&rt), size, "the dialog changed its size");
    let context = rt.elements().into_iter().find(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("Checks are green."))
    });
    assert_eq!(context.unwrap().rect[1].round(), at, "what was read moved");

    press(&mut rt, "d");
    assert!(opened(&rt).armed.is_none(), "a press right after counted");
    // Still within the pause, which counts from the change and not from the last press.
    rt.frame(DWELL.as_secs_f64() / 2.);
    press(&mut rt, "d");
    assert!(opened(&rt).armed.is_none(), "a press in the pause counted");
    rt.frame(DWELL.as_secs_f64() / 2. + 0.1);
    press(&mut rt, "d");
    let armed = opened(&rt).armed.is_some();
    assert!(armed, "a press after the pause counts");
}

#[test]
fn an_answer_given_meanwhile_shows_in_the_open_question() {
    let (mut rt, _, fonso) = window((1440., 900.));
    press_card(&mut rt, "Should I continue?");
    let at = top_of(&rt, "harbour-chart.md");
    let size = rect_of(&rt, SURFACE);
    rt.update(|s, _| {
        let read = read(s, ANSWER, OPEN);
        s.data.closed_ask_reads.push((OPEN.into(), Ok(Some(read))));
    });
    settle(&mut rt, 4);
    let head = format!("{fonso} answered \u{b7} 4m ago");
    assert!(says(&rt, &head), "{head}");
    assert!(rect_of(&rt, "ask-not-yours").is_none());
    assert_eq!(top_of(&rt, "harbour-chart.md"), at, "what was read moved");
    assert_eq!(rect_of(&rt, SURFACE), size, "the dialog changed its size");
    no_controls(&rt);

    // A read that left before the answer lands after it and changes nothing.
    let mut late = None;
    rt.update(|s, _| {
        let open = include_str!("../../../fixtures/ask-recipient-v1/get-open.json");
        late = Some(land_closed(s, OPEN, Ok(Some(read(s, open, OPEN)))));
    });
    assert_eq!(late, Some(false));
    settle(&mut rt, 2);
    assert!(says(&rt, &head));
}

/// The call that filed the question says that it is over, so the app reads it again.
#[test]
fn the_calls_end_has_the_question_read_again() {
    let (mut rt, ..) = window((1200., 900.));
    let due = |rt: &Runtime<App>| rt.state.data.ask_calls.ending_due(OPEN, Instant::now());
    assert!(!due(&rt));
    rt.update(|s, _| {
        let (asker, _) = both(s);
        let page = page(s, "Should I continue?", true);
        crate::chat::scenes::give_page(s, &asker, &page, crate::chat::levels::Level::Activity);
    });
    until(&mut rt, "the question is due again", due);
    let ended = rt.state.data.ask_calls.ending(ANSWERED);
    assert!(ended.is_some() && !rt.state.data.ask_calls.ending_due(ANSWERED, Instant::now()));
}

/// It isn't the person's work: it is on no list of what waits for them, which every
/// badge, row and notification comes from, and it is as soon as it was passed on.
#[test]
fn a_question_with_another_fonso_counts_nowhere_as_the_persons() {
    let waits = |s: &App| {
        let (asker, _) = both(s);
        (
            s.model.open_asks(None).len(),
            s.model.open_asks(Some(&asker)).len(),
            s.data.asks.waiting().len(),
        )
    };
    let bare = window_of((1200., 900.));
    let (mut rt, ..) = window((1200., 900.));
    assert_eq!(waits(&rt.state), waits(&bare.state));
    let before = waits(&rt.state);
    pass_on(&mut rt);
    settle(&mut rt, 2);
    let after = waits(&rt.state);
    assert_eq!(after, (before.0 + 1, before.1 + 1, before.2 + 1));
}

#[test]
fn a_question_that_ended_without_an_answer_keeps_todays_words() {
    let (mut rt, _, fonso) = window((1200., 900.));
    rt.update(|s, _| {
        let ended = include_str!("../../../fixtures/ask-recipient-v1/get-ended.json");
        let read = read(s, ended, OPEN);
        assert!(matches!(read.1, Closing::Cancelled { .. }));
        let calls = &mut s.data.ask_calls;
        calls.apply_ending(OPEN, Ok(Some(read)), Instant::now());
    });
    settle(&mut rt, 3);
    assert!(says(&rt, "Cancelled"));
    assert!(says(&rt, &format!("Asked {fonso}")));
    rt.update(|s, _| {
        let (asker, _) = both(s);
        open(s, &asker, OPEN);
    });
    settle(&mut rt, 3);
    assert!(says(&rt, "Outcome".to_uppercase().as_str()));
    no_controls(&rt);
}

/// A service that answers nothing for such a question leaves the card as it was.
#[test]
fn an_older_service_leaves_the_card_words_alone() {
    let (mut rt, ..) = window((1200., 900.));
    rt.update(|s, _| {
        s.data.ask_calls = alfonso_core::wire::ask_calls::AskCalls::default().into();
        let calls = &mut s.data.ask_calls;
        calls.apply_ending(OPEN, Ok(None), Instant::now());
        calls.apply_ending(ANSWERED, Ok(None), Instant::now());
    });
    settle(&mut rt, 3);
    assert!(says(&rt, "Closed") && says(&rt, "Asked you"));
}
