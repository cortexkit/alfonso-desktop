//! Window tests of the ticks after the time on the person's own entries in
//! an ask's thread: one grey tick while a question is on its way,
//! one green tick once Prefrontal holds
//! it, two green ticks once the asking Alfonso's chat has it, and none on a
//! question that wasn't recorded.

use alfonso_core::model::ThreadEntry;
use alfonso_core::panes::ask_dialog as rules;
use alfonso_core::wire::asks::{self, Asks, Refused};
use alfonso_core::wire::snapshot::{Notice, Update, notice};
use rune::{Color, Key, Runtime};
use serde_json::Value;

use super::answer_tests::{land_question, live, opened, press, sent, write};
use super::*;
use crate::AskScene;
use crate::screen_tests::{physical_return, rect_of, settle, top_of};

/// The ticks after the time on entry `at` of the open ask's thread: what a
/// screen reader hears for them, what the pointer resting on them shows,
/// and their colour.
fn ticks(rt: &Runtime<App>, at: usize) -> Option<(String, Option<String>, Option<Color>)> {
    let key = parts::ticks_key(at);
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key.as_str()) && !element.exiting)
        .map(|element| {
            (
                element.label.unwrap_or_default(),
                element.help,
                element.text_color,
            )
        })
}

/// Whether a question of the person's shows as on its way: one tick that
/// says it is being sent.
pub(super) fn on_its_way(rt: &Runtime<App>) -> bool {
    rt.elements().into_iter().any(|element| {
        element
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("ask-ticks-"))
            && element
                .label
                .as_deref()
                .is_some_and(|label| label.starts_with("Sending to "))
            && !element.exiting
    })
}

/// What the open ask's Alfonso is called in its dialog.
fn asker(rt: &Runtime<App>) -> String {
    let ask = open_ask(rt);
    rules::asker_name(ask, rt.state.model.agent(&ask.agent))
}

/// The ask open in the dialog, as the app's model holds it.
fn open_ask(rt: &Runtime<App>) -> &alfonso_core::model::Ask {
    let id = opened(rt).unwrap();
    rt.state.model.asks.iter().find(|ask| ask.id == id).unwrap()
}

/// Sends `words` from the open ask's question field.
fn ask_about_it(rt: &mut Runtime<App>, words: &'static str) {
    write(rt, ASKED, words);
    press(rt, Key::Text("q".into()));
    physical_return(rt);
}

#[test]
fn a_question_shows_one_grey_tick_until_prefrontal_records_it_then_one_green_tick() {
    let (mut rt, wire) = live(AskScene::Plain, Vec::new());
    let name = asker(&rt);
    let at = open_ask(&rt).thread.len();
    ask_about_it(&mut rt, "Which gate opens first?");
    let sending = format!("Sending to {name}");
    assert_eq!(
        ticks(&rt, at),
        Some((sending.clone(), Some(sending), Some(rt.state.palette.ink_4)))
    );
    assert!(on_its_way(&rt));
    // No line under the thread says a reply is awaited.
    assert!(
        top_of(&rt, &format!("Waiting for {name}\u{2019}s reply")).is_none(),
        "the line under the thread still says a reply is awaited"
    );

    let mut thread = open_ask(&rt).thread.clone();
    thread.push(ThreadEntry {
        who: "user".into(),
        text: "Which gate opens first?".into(),
        at_ms: sent(&wire)[0]["atMs"].as_i64().unwrap(),
        attachments: Vec::new(),
        delivered_ms: None,
    });
    land_question(&mut rt, &wire, Ok(Some(thread)));
    settle(&mut rt, 2);
    assert_eq!(
        ticks(&rt, at),
        Some((
            rules::ticks::SENT.into(),
            Some(rules::ticks::SENT.into()),
            Some(rt.state.palette.ok)
        )),
        "the question Prefrontal holds doesn't show a green tick"
    );
    assert!(!on_its_way(&rt));
}

/// The open ask's thread as each of `files`' watch notices leaves it, in
/// turn, read as the app reads the watch. The samples blank the watch's
/// counters; each notice gets its own, each later one higher.
fn watched(files: &[&str]) -> Vec<Vec<ThreadEntry>> {
    let source = asks::source();
    let mut held = Asks::default();
    held.apply(Update::All {
        rows: Vec::new(),
        at: None,
    });
    (1u64..)
        .zip(files)
        .map(|(seq, file)| {
            let sample: Value = serde_json::from_str(file).unwrap();
            let mut frame = sample["watch_pending_for_user"].clone();
            frame["asOf"]["seq"] = seq.into();
            frame["cursor"]["seq"] = seq.into();
            for entry in frame["changed"].as_array_mut().unwrap() {
                entry["version"] = seq.into();
            }
            match notice(frame.to_string().as_bytes(), source.key, source.row)
                .unwrap()
                .0
            {
                Notice::Changes(update) => held.apply(update),
                other => panic!("a change notice, not {other:?}"),
            };
            held.waiting()[0].ask.thread.clone()
        })
        .collect()
}

/// Prefrontal's watch says the later of the person's two entries, alike in
/// words and time, landed in the Alfonso's chat: that entry says it reached
/// the Alfonso, and the earlier one still says only that it was sent.
#[test]
fn the_watch_marks_only_the_entry_that_reached_the_alfonso() {
    let [before, after] = <[_; 2]>::try_from(watched(&[
        include_str!("../../../fixtures/ask-thread-delivered-v1/mixed-thread-not-landed.json"),
        include_str!("../../../fixtures/ask-thread-delivered-v1/watch-change-landed.json"),
    ]))
    .unwrap();
    assert_eq!(
        (&before[0].text, before[0].at_ms),
        (&before[2].text, before[2].at_ms)
    );
    let (mut rt, _) = live(AskScene::Plain, Vec::new());
    let id = opened(&rt).unwrap();
    let show = move |rt: &mut Runtime<App>, thread: Vec<ThreadEntry>| {
        let id = id.clone();
        rt.update(move |s, _| {
            let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
            ask.thread = thread;
        });
        settle(rt, 3);
    };
    show(&mut rt, before);
    let sent = Some((
        rules::ticks::SENT.into(),
        Some(rules::ticks::SENT.into()),
        Some(rt.state.palette.ok),
    ));
    assert_eq!(ticks(&rt, 0), sent);
    assert_eq!(ticks(&rt, 1), None, "the Fonso's reply has ticks");
    assert_eq!(ticks(&rt, 2), sent);

    show(&mut rt, after);
    let reached = format!(
        "Reached {} at {}",
        asker(&rt),
        alfonso_core::model::written_at(1_700_000_000_000, rt.state.model.now, rt.state.zone())
    );
    assert_eq!(
        ticks(&rt, 0),
        sent,
        "the earlier entry says it reached the Fonso"
    );
    assert_eq!(
        ticks(&rt, 2),
        Some((
            reached.clone(),
            Some(reached.clone()),
            Some(rt.state.palette.ok)
        )),
        "the entry that reached the Fonso didn't turn green"
    );

    // The pointer resting on the ticks shows the same words.
    let [x, y, w, h] = rect_of(&rt, &parts::ticks_key(2)).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert_eq!(
        rt.help_tooltip().map(|(words, _)| words.to_owned()),
        Some(reached)
    );
}

/// A question whose answer was lost stays in the thread with no ticks, and
/// says so under its bubble, where it can be sent again.
#[test]
fn a_question_not_recorded_shows_no_ticks_and_says_why() {
    let (mut rt, wire) = live(AskScene::Plain, Vec::new());
    let at = open_ask(&rt).thread.len();
    ask_about_it(&mut rt, "Is the lakeside path open?");
    assert!(on_its_way(&rt));
    let lost = Refused {
        maybe_sent: true,
        ..Refused::new("The link dropped")
    };
    land_question(&mut rt, &wire, Err(lost));
    settle(&mut rt, 2);
    assert_eq!(ticks(&rt, at), None, "the question turned away shows ticks");
    assert!(!on_its_way(&rt));
    assert!(
        rect_of(&rt, &parts::bubble_key(at)).is_some(),
        "the question left the thread"
    );
    assert!(top_of(&rt, rules::unsent::MAY_HAVE_BEEN_SENT).is_some());
    assert!(
        top_of(&rt, "The link dropped").is_none(),
        "the foot still says something about a question"
    );
    assert!(rect_of(&rt, unsent::SEND).is_some());
    assert_eq!(sent(&wire).len(), 1, "a refusal sent the question again");
}
