//! The note under a reply another model wrote, drawn in a window from
//! Occipital's recorded replies (`fixtures/phone-reader-fallback-reason-v2`):
//! one under each reply at every detail level, worded with the catalog names
//! the app holds once they arrive, and nothing built again while the chat
//! rests.

use std::time::Instant;

use alfonso_core::wire::model_names::{KEEP_FOR, ModelName, Names};
use alfonso_core::wire::transcript::{Readable, Update, page};
use rune::Runtime;

use super::pane_cells::{after_change, assert_kept};
use super::{rect_of, settle, window_of};
use crate::chat::levels::Level;
use crate::chat::scenes::{self, Fallback};
use crate::state::App;

const PAGE: &[u8] =
    include_bytes!("../../fixtures/phone-reader-fallback-reason-v2/01-newest-page.json");

/// The recorded replies' notes, with each model by its stored id.
const BY_ID: [&str; 4] = [
    "claude-opus-4-8 answered after claude-opus-5-5 refused this request on cybersecurity grounds.",
    "claude-opus-4-8 answered after claude-opus-5-5 refused an earlier request on cybersecurity grounds.",
    "Answered by claude-opus-4-8 instead of claude-opus-5-5.",
    "claude-opus-4-8 answered after claude-opus-5-5 refused this request.",
];

/// The same notes once the catalog names both models.
const BY_NAME: [&str; 4] = [
    "Claude Opus 4.8 answered after Claude Opus 5.5 refused this request on cybersecurity grounds.",
    "Claude Opus 4.8 answered after Claude Opus 5.5 refused an earlier request on cybersecurity grounds.",
    "Answered by Claude Opus 4.8 instead of Claude Opus 5.5.",
    "Claude Opus 4.8 answered after Claude Opus 5.5 refused this request.",
];

const IDS: [&str; 2] = ["claude-opus-4-8", "claude-opus-5-5"];

/// The catalog's answer naming both models.
fn names() -> Names {
    IDS.into_iter()
        .zip(["Claude Opus 4.8", "Claude Opus 5.5"])
        .map(|(id, name)| {
            let named = ModelName {
                name: name.into(),
                provider: Some("Anthropic".into()),
                variant: None,
            };
            (id.to_string(), Some(named))
        })
        .collect()
}

/// A window `size` big showing, on its own, the chat of an Alfonso whose
/// session holds the recorded replies, through the same reads and making
/// of the chat a followed session has.
fn chat_window(size: (f32, f32)) -> (Runtime<App>, String) {
    let mut rt = window_of(size);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let shown = agent.clone();
    rt.update(move |s, _| {
        let key = ("broca".to_string(), "ses_fallback".to_string());
        let row = serde_json::from_value(serde_json::json!({
            "agentId": shown, "activity": "idle",
            "residence": {"harness": key.0, "session": key.1, "state": "active"}
        }))
        .unwrap();
        s.data.residences.rows.insert(shown.clone(), row);
        s.show_alone(shown.clone());
        s.chats.remove(&shown);
        // A test clock has the window's poll make the chats in sight from
        // what the data layer holds, as a connected window's poll does.
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
        let chats = &mut s.data.transcripts;
        chats.apply_test(&key, Update::Readable(Readable::Ready));
        chats.apply_test(&key, Update::Page(page(PAGE).unwrap()));
        // The model recording predates turnSaid. The reader can report
        // which turns ended in plain answers without repeating the rows.
        for n in 1..=4 {
            let report = chats
                .of(&key)
                .unwrap()
                .speech_report_for_test(&format!("m-reply-{n}"), false);
            chats.apply_test(&key, report);
        }
        let now = Instant::now();
        while let Some(asked) = chats.begin_wakes(&key, now) {
            chats.apply_wakes(&key, &asked, Ok(Default::default()), now);
        }
    });
    (rt, agent)
}

/// Whether some element `rt` draws has exactly the words `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Every text `rt` draws, to say what was drawn instead.
fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

/// Draws frames until `drawn` holds, for at most a second of frames.
fn until(rt: &mut Runtime<App>, drawn: impl Fn(&Runtime<App>) -> bool) -> bool {
    for _ in 0..60 {
        if drawn(rt) {
            return true;
        }
        rt.frame(1. / 60.);
    }
    drawn(rt)
}

/// The catalog's answer for both models landing at `at`, as the poll takes
/// a reply to the read it began. Whether any name changed.
fn names_arrive(rt: &mut Runtime<App>, at: Instant) -> bool {
    let ids: Vec<String> = IDS.map(String::from).into();
    let mut changed = false;
    rt.update(|s, _| {
        assert_eq!(s.data.begin_model_names(&ids, at).as_ref(), Some(&ids));
        changed = s.data.finish_model_names(Ok(names()), at);
    });
    changed
}

#[test]
fn each_reply_another_model_wrote_has_its_note_at_every_level() {
    let (mut rt, agent) = chat_window((1280., 800.));
    for level in [
        Level::Conversation,
        Level::Activity,
        Level::Work,
        Level::Everything,
    ] {
        let picked = agent.clone();
        rt.update(move |s, _| s.chat_pick(crate::state::FIRST, &picked, level));
        assert!(
            until(&mut rt, |rt| BY_ID.iter().all(|words| shows(rt, words))),
            "{level:?} draws every note: {:?}",
            texts(&rt)
        );
        for n in 1..=4 {
            assert!(
                rect_of(&rt, &format!("line-m-reply-{n}:fallback")).is_some(),
                "{level:?}: the note of reply {n}"
            );
        }
    }
    // The chat at rest is made again for nothing and builds no pane.
    assert_kept(&mut rt);
}

#[test]
fn visible_notes_request_both_recorded_models_once_without_guessing_a_provider() {
    use crate::{source::model_name_reads::wanted, state::FIRST};

    let (mut rt, agent) = chat_window((1280., 800.));
    assert!(until(&mut rt, |rt| BY_ID.iter().all(|w| shows(rt, w))));
    assert_kept(&mut rt);
    let visible = wanted(&rt.state, FIRST);
    for id in IDS {
        assert_eq!(
            visible.iter().filter(|v| v.as_str() == id).count(),
            1,
            "{visible:?}"
        );
    }
    // The pane can still own the transcript after its notes scroll away.
    rt.state.edit_chat_reader(FIRST, 2, &agent, |reader| {
        assert!(reader.saw(0..0));
    });
    let hidden = wanted(&rt.state, FIRST);
    for id in IDS {
        assert!(!hidden.iter().any(|v| v == id), "{hidden:?}");
    }
}

#[test]
fn names_from_the_catalog_reword_the_notes_and_the_same_names_build_nothing() {
    let (mut rt, _) = chat_window((1280., 800.));
    assert!(
        until(&mut rt, |rt| BY_ID.iter().all(|w| shows(rt, w))),
        "{:?}",
        texts(&rt)
    );
    assert_kept(&mut rt);
    let first = Instant::now();
    assert!(names_arrive(&mut rt, first));
    assert!(
        until(&mut rt, |rt| BY_NAME.iter().all(|w| shows(rt, w))),
        "the notes name both models from the catalog"
    );
    assert!(!BY_ID.iter().any(|words| shows(&rt, words)));
    assert_kept(&mut rt);
    for n in 1..=3 {
        let mut changed = true;
        let built = after_change(&mut rt, |s| {
            let at = first + KEEP_FOR * n;
            let ids: Vec<String> = IDS.map(String::from).into();
            assert!(s.data.begin_model_names(&ids, at).is_some());
            changed = s.data.finish_model_names(Ok(names()), at);
        });
        assert!(
            !changed && built.is_empty(),
            "the same names built {built:?}"
        );
    }
    assert!(BY_NAME.iter().all(|words| shows(&rt, words)));
}

/// What the window draws of the note keyed `key`: its line, and the words
/// in it.
fn note(rt: &Runtime<App>, key: &str) -> ([f32; 4], rune::ElementInfo) {
    let line = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    let inside = |rect: [f32; 4]| {
        rect[0] >= line[0]
            && rect[1] >= line[1]
            && rect[0] + rect[2] <= line[0] + line[2] + 0.5
            && rect[1] + rect[3] <= line[1] + line[3] + 0.5
    };
    let words = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.is_some() && inside(e.rect))
        .unwrap_or_else(|| panic!("{key} has words"));
    (line, words)
}

/// Where the words `words`, a whole reply, are drawn.
fn words_at(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.trim() == words))
        .unwrap_or_else(|| panic!("{words:?} is drawn: {:?}", texts(rt)))
        .rect
}

/// The newest reply and its note, at the chat's end, which is always in
/// sight; the note above stands clear of that reply.
#[test]
fn a_note_stands_whole_under_its_reply_at_980_and_1280() {
    for size in [(980., 640.), (1280., 800.)] {
        for scene in [Fallback::Named, Fallback::Long] {
            let mut rt = window_of(size);
            rt.update(move |s, _| scenes::model_fallback(s, scene));
            settle(&mut rt, 6);
            let (line, words) = note(&rt, "line-m-reply-4:fallback");
            let (above, _) = note(&rt, "line-m-reply-3:fallback");
            let reply = words_at(&rt, "Reply 4.");
            let at = format!("{size:?}, {}", words.text.as_deref().unwrap_or(""));
            assert!(
                words.rect[1] >= reply[1] + reply[3],
                "{at}: the note stands under its reply"
            );
            assert!(
                reply[1] >= above[1] + above[3],
                "{at}: the reply stands under the note above it"
            );
            assert!(
                words.rect[0] >= line[0] + 15.,
                "{at}: the note's sign stands before its words"
            );
            assert!(!words.text_cut, "{at}: the note's words are cut");
            assert!(
                line[0] >= 0. && line[0] + line[2] <= size.0,
                "{at}: the note leaves the window"
            );
            if scene == Fallback::Long {
                assert!(words.rect[3] > 18., "{at}: long names wrap");
            } else {
                assert_eq!(words.text.as_deref(), Some(BY_NAME[3]));
            }
        }
    }
}
