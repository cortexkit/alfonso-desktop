//! What an ask shows once its Fonso answered the person's notes on its document:
//! on its card, on the document's row, and until when.

use alfonso_core::history::Document;
use alfonso_core::wire::reviews as review;
use rune::{Key, KeyEvent, Runtime};
use std::time::{Duration, Instant};

use super::notes_with_answer_scenes::{answered, loose_answered};
use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

const NOW: &str = "art_handout_2";
const EARLIER: &str = "art_handout_1";
const ON_ROW: &str = "attachment-0-answered";
const LOOSE_MARK: &str = "ask-loose-answer-new";
const REVIEW: &str = "rv_handout";

fn window(on: &'static str, opened: bool) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| answered(s, on, opened));
    settle(&mut rt, 4);
    rt
}

/// The version of the document that the ask shows beside the question.
fn shown(rt: &Runtime<App>) -> Option<String> {
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the ask is open")
    };
    match opened.document.as_ref()?.document() {
        Document::Attachment { artifact, .. } => Some(artifact.clone()),
        Document::Artifact { id } => Some(id.clone()),
        _ => None,
    }
}

fn wait_for(rt: &mut Runtime<App>, message: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let until = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        assert!(Instant::now() < until, "{message}");
        rt.frame(1. / 60.);
    }
}

fn answered_at(s: &App) -> i64 {
    s.model
        .asks
        .iter()
        .find_map(|ask| ask.reviews.iter().find(|r| r.id == REVIEW)?.answered_at)
        .unwrap()
}

fn open_reviewed_ask(s: &mut App) {
    let ask = s
        .model
        .asks
        .iter()
        .find(|ask| ask.reviews.iter().any(|r| r.id == REVIEW))
        .unwrap();
    let id = ask.id.clone();
    assert!(open(s, By::Itself(s.windows.first_id()), &id));
}

#[test]
fn the_loose_row_opens_its_document_and_reading_the_notes_clears_the_marks() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        *s.windows.first_mut().window_active = true;
        loose_answered(s, Some(EARLIER), true, false);
    });
    let mark = format!("{} answered your notes", name(&rt));
    wait_for(&mut rt, "the ask's card marks the answer", |rt| {
        top_of(rt, &mark).is_some()
    });
    rt.update(|s, _| open_reviewed_ask(s));
    wait_for(&mut rt, "the loose row marks the answer", |rt| {
        rect_of(rt, LOOSE_MARK).is_some()
    });
    let row_words = format!("{mark} on an earlier document");
    assert!(crate::screen_tests::labelled(&rt, &row_words).is_some());
    rt.update(|_, tx| crate::ui::focus(tx, parts::LOOSE_ANSWER));
    rt.key(KeyEvent::from(Key::Enter));
    wait_for(
        &mut rt,
        "the earlier document opens with its notes panel",
        |rt| shown(rt).as_deref() == Some(EARLIER) && rect_of(rt, "notes-margin").is_some(),
    );
    let id = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| !ask.reviews.is_empty())
        .unwrap()
        .id
        .clone();
    assert_eq!(rt.state.documents.last(&id, 0), None);
    let at = answered_at(&rt.state);
    assert!(
        rt.state.data.seen_reviews.is_new(REVIEW, at),
        "the notes have not arrived"
    );

    rt.update(|s, _| {
        s.data.reviews.apply_read(
            REVIEW.into(),
            Ok((
                review::Detail {
                    id: REVIEW.into(),
                    document: review::Document::Artifact {
                        artifact: EARLIER.into(),
                    },
                    subject: None,
                    rounds: Vec::new(),
                    notes: vec![review::Note {
                        id: "ramp-note".into(),
                        kind: "question".into(),
                        round: 1,
                        anchor: None,
                        text: "How long is the ramp?".into(),
                        replacement: None,
                        state: "open".into(),
                        reason: None,
                        replies: vec![review::Reply {
                            id: "ramp-answer".into(),
                            agent: true,
                            text: "It is 18 metres long.".into(),
                            at,
                        }],
                    }],
                },
                Vec::new(),
            )),
        );
    });
    wait_for(&mut rt, "the answer was shown and marked seen", |rt| {
        top_of(rt, "It is 18 metres long.").is_some()
            && !rt.state.data.seen_reviews.is_new(REVIEW, at)
    });
    rt.key(KeyEvent::from(Key::Escape));
    wait_for(&mut rt, "the row stays without its blue mark", |rt| {
        top_of(rt, &row_words).is_some() && rect_of(rt, LOOSE_MARK).is_none()
    });
    rt.key(KeyEvent::from(Key::Escape));
    wait_for(&mut rt, "the ask's card is visible again", |rt| {
        top_of(rt, "Can the handout go to the printer like this?").is_some()
            && rect_of(rt, parts::LOOSE_ANSWER).is_none()
    });
    assert!(top_of(&rt, &mark).is_none());
}

#[test]
fn a_loose_answer_without_a_document_is_seen_only_in_an_active_person_driven_window() {
    for look_only in [false, true] {
        let mut rt = window_of((1440., 900.));
        rt.update(|s, _| {
            let window = s.windows.first_mut();
            *window.window_active = false;
            if look_only {
                window.gate.look_only();
            }
            loose_answered(s, None, true, true);
        });
        wait_for(
            &mut rt,
            "the answer is marked while the window is inactive",
            |rt| rect_of(rt, LOOSE_MARK).is_some(),
        );
        let words = format!("{} answered your notes", name(&rt));
        assert!(top_of(&rt, &words).is_some());
        assert!(crate::screen_tests::labelled(&rt, &words).is_none());
        let at = answered_at(&rt.state);
        assert!(rt.state.data.seen_reviews.is_new(REVIEW, at));
        rt.update(|s, _| *s.windows.first_mut().window_active = true);
        if look_only {
            settle(&mut rt, 4);
            assert!(rt.state.data.seen_reviews.is_new(REVIEW, at));
            assert!(rect_of(&rt, LOOSE_MARK).is_some());
        } else {
            wait_for(
                &mut rt,
                "seeing the row clears the mark but keeps the words",
                |rt| {
                    !rt.state.data.seen_reviews.is_new(REVIEW, at)
                        && top_of(rt, &words).is_some()
                        && rect_of(rt, LOOSE_MARK).is_none()
                },
            );
        }
    }
}

#[test]
fn the_loose_answer_still_has_a_card_and_opens_when_no_files_are_left() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| loose_answered(s, Some(EARLIER), false, true));
    wait_for(&mut rt, "the attachment card shows the loose row", |rt| {
        rect_of(rt, strip::ATTACHMENTS).is_some() && rect_of(rt, parts::LOOSE_ANSWER).is_some()
    });
    assert!(rect_of(&rt, "attachment-0").is_none());
    let row = rect_of(&rt, parts::LOOSE_ANSWER).unwrap();
    click(&mut rt, row);
    assert_eq!(shown(&rt).as_deref(), Some(EARLIER));
}

fn name(rt: &Runtime<App>) -> String {
    let ask = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| !ask.reviews.is_empty());
    rt.state.agent(&ask.unwrap().agent).unwrap().name.clone()
}

#[test]
fn the_documents_row_says_that_notes_were_answered_and_opens_their_version() {
    let mut rt = window(NOW, true);
    let words = format!("{} answered your notes", name(&rt));
    assert!(top_of(&rt, &words).is_some());
    let button = |rt: &Runtime<App>| {
        let all = rt.elements();
        let line = all.iter().find(|e| e.key.as_deref() == Some(ON_ROW));
        line.is_some_and(|e| e.role == "button")
    };
    assert!(!button(&rt), "the row itself opens the version they are on");
    let row = rect_of(&rt, "attachment-0").unwrap();
    click(&mut rt, row);
    assert_eq!(shown(&rt).as_deref(), Some(NOW));

    let mut rt = window(EARLIER, true);
    let words = format!("{words} on the earlier version");
    assert!(top_of(&rt, &words).is_some());
    assert!(button(&rt));
    let line = rect_of(&rt, ON_ROW).unwrap();
    click(&mut rt, line);
    assert_eq!(shown(&rt).as_deref(), Some(EARLIER));
}

#[test]
fn the_card_says_it_until_the_answers_were_read() {
    let mut rt = window(EARLIER, false);
    let words = format!("{} answered with a new version", name(&rt));
    assert!(top_of(&rt, &words).is_some());
    rt.update(|s, _| s.data.seen_reviews.open("rv_handout", s.model.now));
    settle(&mut rt, 3);
    assert!(top_of(&rt, &words).is_none());
    let changed = format!("{} changed the document", name(&rt));
    assert!(top_of(&rt, &changed).is_some());
}

/// Going back to the version before doesn't make the current one new again, and
/// what was opened is written down for the next start.
#[test]
fn an_opened_version_is_kept_and_reading_the_one_before_leaves_it_so() {
    let dir = std::env::temp_dir().join(format!("alfonso-opened-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rt = window(NOW, true);
    let config = dir.clone();
    rt.update(move |s, _| *s.documents = crate::panes::document::State::load(Some(&config)));
    let id = rt.state.model.asks.iter().find(|a| !a.reviews.is_empty());
    let id = id.unwrap().id.clone();
    let last = |rt: &Runtime<App>| rt.state.documents.last(&id, 0).map(str::to_owned);
    rt.update(|s, _| change_reading(s, Some(0), Some(EARLIER.into()), None, None));
    assert_eq!(last(&rt).as_deref(), Some(EARLIER));
    rt.update(|s, _| change_reading(s, Some(0), None, None, None));
    assert_eq!(last(&rt).as_deref(), Some(NOW));
    rt.update(|s, _| change_reading(s, Some(0), Some(EARLIER.into()), None, None));
    assert_eq!(last(&rt).as_deref(), Some(NOW));

    rt.state.saves.wait(std::time::Duration::from_secs(5));
    let kept = crate::panes::document::State::load(Some(&dir));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(kept.last(&id, 0), Some(NOW));
}
