//! Window tests of what a question sent from the ask dialog changes on
//! screen. Its box empties, losing the quote it carried, and the question
//! joins the end of the thread with its ticks. Nothing else moves, appears
//! or disappears, frame by frame, from the Return that sends it, through
//! Prefrontal's stored reply and the watch's read of the thread after it,
//! to the ticks that say the asking Alfonso's chat has it.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::model::{Source, ThreadEntry};
use alfonso_core::wire::asks::PhotoSend;
use rune::{ElementInfo, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use super::send_scenes::{ASKED_WORDS, QUOTE, open_form, thread};
use super::*;
use crate::screen_tests::{settle, window_of};
use crate::source::{AskReply, AskSend};

/// Where the agent's reply, which carries a file, is in the thread, and
/// where the question sent lands after it.
const REPLY: usize = 1;
const SENT: usize = 2;

/// What the test's wire was given: each request's params, and the send
/// held back for the test to answer.
#[derive(Default)]
struct Wire {
    sent: Vec<serde_json::Value>,
    held: Option<(AskSend, PhotoSend)>,
}

/// A live window with the sample's form ask open: a form that scrolls in
/// its own column, photos taken with the answers and with questions, and a
/// thread whose agent's reply carries a file. Its gate is settled and its
/// wire holds every send back for the test to answer.
fn window() -> (Runtime<App>, Rc<RefCell<Wire>>) {
    let mut rt = window_of((1400., 900.));
    let shared = Rc::new(RefCell::new(Wire::default()));
    let wire = shared.clone();
    rt.update(move |s, _| {
        open_form(s).expect("the form scene opened no ask");
        super::answer_tests::list_asks(s);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.wire = Some(Box::new(move |sent, send| {
            let mut wire = wire.borrow_mut();
            wire.sent.push(send.params.clone());
            wire.held = Some((sent.clone(), send.clone()));
            None
        }));
    });
    settle(&mut rt, 3);
    (rt, shared)
}

fn opened_id(rt: &Runtime<App>) -> String {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.id.clone(),
        _ => panic!("the ask is not open"),
    }
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
}

/// Return from the person's own keyboard going down, or with `pressed`
/// false coming back up, for the next frame to take. A Return with no
/// physical key behind it may come from a program, and the computer check
/// confirms a send it makes first.
fn physical_return(rt: &mut Runtime<App>, pressed: bool) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed,
            repeat: false,
        },
        KeyEvent::from(Key::Enter),
        None,
    );
}

/// Whether the element at `at` is `ancestor` or drawn inside it.
fn within(elements: &[ElementInfo], mut at: usize, ancestor: usize) -> bool {
    loop {
        if at == ancestor {
            return true;
        }
        match elements[at].parent {
            Some(parent) => at = parent,
            None => return false,
        }
    }
}

/// Everything the test follows, as one frame draws it.
#[derive(Clone, Debug, PartialEq)]
struct Shot {
    /// The dialog's own surface.
    surface: Option<[f32; 4]>,
    /// The first option of the form in sight at the top of its column.
    form_top: Option<(String, [f32; 4])>,
    /// The foot's key hints, each its keys and words.
    hints: Vec<String>,
    /// The paperclip in the question's box.
    question_clip: Option<[f32; 4]>,
    /// The paperclip under the form's photos.
    form_clip: Option<[f32; 4]>,
    /// The file chip above the agent's reply, and the reply's bubble.
    chip: Option<[f32; 4]>,
    reply: Option<[f32; 4]>,
    /// The question's send button, and its fill: the accent while there is
    /// something to send, quiet once there is not.
    send: Option<([f32; 4], rune::Color)>,
    /// The bubble of the question sent, once it shows.
    sent: Option<[f32; 4]>,
}

fn shot(rt: &Runtime<App>) -> Shot {
    let elements = rt.elements();
    let find = |key: &str| {
        elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    let rect = |key: &str| find(key).map(|e| e.rect);
    let column = rect("ask-sections").expect("the form's column");
    let form_top = elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("choice-"))
                && e.path.split('/').any(|part| part == "ask-sections")
                && e.rect[1] >= column[1]
        })
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .map(|e| (e.key.clone().unwrap_or_default(), e.rect));
    let hints = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            !e.exiting
                && e.parent
                    .is_some_and(|parent| elements[parent].key.as_deref() == Some("dialog-hints"))
        })
        .map(|(hint, _)| {
            let words: Vec<&str> = elements
                .iter()
                .enumerate()
                .filter(|(at, e)| !e.exiting && within(&elements, *at, hint))
                .filter_map(|(_, e)| e.text.as_deref())
                .collect();
            words.join(" ")
        })
        .collect();
    let send = find(&format!("{QUESTION}-send")).map(|button| (button.rect, button.fill));
    Shot {
        surface: rect(SURFACE),
        form_top,
        hints,
        question_clip: rect(&format!("{QUESTION}-photos")),
        form_clip: rect("form-photos"),
        chip: rect(&format!("ask-thread-photo-{REPLY}-0")),
        reply: rect(&parts::bubble_key(REPLY)),
        send,
        sent: rect(&parts::bubble_key(SENT)),
    }
}

/// What the person saw before the send, and each frame after it, named by
/// the step of the send it shows.
struct Story {
    before: Shot,
    after: Vec<(String, Shot)>,
    /// The send button's fill while there is nothing to send.
    quiet: rune::Color,
}

/// Four frames a sixtieth of a second apart, as a screen shows them, then
/// the frame once everything came to rest; each recorded under `step`.
fn frames(rt: &mut Runtime<App>, step: &str, after: &mut Vec<(String, Shot)>) {
    for frame in 1..=4 {
        rt.frame(1. / 60.);
        after.push((format!("{step}, frame {frame}"), shot(rt)));
    }
    settle(rt, 30);
    after.push((format!("{step}, at rest"), shot(rt)));
}

/// The ask's thread in the model, replaced by `thread`, as a read of it
/// would.
fn read_thread(rt: &mut Runtime<App>, thread: Vec<ThreadEntry>) {
    let id = opened_id(rt);
    rt.update(move |s, _| {
        if let Some(ask) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
            ask.thread = thread;
        }
    });
}

/// The form's column scrolled to its end, a question with a quote written
/// in its box, sent with Return, and then each step of its send.
fn sent_question() -> Story {
    let (mut rt, wire) = window();
    let id = opened_id(&rt);
    rt.update(|_, tx| tx.scroll_to_bottom_instant("ask-sections"));
    settle(&mut rt, 3);
    let draft_id = id.clone();
    rt.update(move |s, _| {
        let draft = super::field_editor(s, crate::state::FIRST, &draft_id, ASKED);
        assert!(draft.add(QUOTE));
        draft.after.insert(ASKED_WORDS);
        super::publish_field(s, crate::state::FIRST, &draft_id, ASKED);
    });
    settle(&mut rt, 2);
    // q gives the question's box the keyboard.
    key(&mut rt, Key::Text("q".into()));
    settle(&mut rt, 30);
    let before = shot(&rt);
    assert!(before.form_top.is_some(), "no option of the form in sight");
    assert!(
        before
            .hints
            .iter()
            .any(|hint| hint.contains(rules::SEND_ANSWERS)),
        "the foot doesn't offer to send the answers: {:?}",
        before.hints
    );
    assert!(
        before
            .hints
            .iter()
            .any(|hint| hint.contains("Send question")),
        "the foot doesn't offer to send the question: {:?}",
        before.hints
    );
    assert_eq!(
        before.send.map(|(_, fill)| fill),
        Some(rt.state.palette.main_fill),
        "the send button isn't lit"
    );
    assert!(before.question_clip.is_some() && before.form_clip.is_some());
    assert!(before.chip.is_some() && before.reply.is_some());

    let mut after = Vec::new();
    physical_return(&mut rt, true);
    frames(&mut rt, "on its way", &mut after);
    physical_return(&mut rt, false);
    let sent = wire.borrow().sent.clone();
    assert_eq!(sent.len(), 1, "Return didn't send the question once");
    let at = sent[0]["atMs"].as_i64().unwrap();
    let text = sent[0]["requestText"].as_str().unwrap().to_string();
    assert!(text.contains(QUOTE) && text.contains(ASKED_WORDS));

    let now = rt.state.model.now;
    let question = |delivered_ms| ThreadEntry {
        who: "user".into(),
        text: text.clone(),
        at_ms: at,
        attachments: Vec::new(),
        delivered_ms,
    };
    let mut held = thread(now);
    held.push(question(None));
    // Prefrontal's reply to a question carries the thread as it stores
    // it, which names no entry's files.
    let stored: Vec<ThreadEntry> = held
        .iter()
        .cloned()
        .map(|entry| ThreadEntry {
            attachments: Vec::new(),
            ..entry
        })
        .collect();
    let (asked, send) = wire.borrow_mut().held.take().expect("the send held back");
    rt.update(move |s, _| {
        s.data.ask_replies.push(AskReply {
            sent: asked,
            send,
            result: Ok(Some(stored)),
        })
    });
    frames(&mut rt, "stored", &mut after);
    read_thread(&mut rt, held.clone());
    frames(&mut rt, "read again", &mut after);
    let mut delivered = held;
    delivered[SENT] = question(Some(now));
    read_thread(&mut rt, delivered);
    frames(&mut rt, "delivered", &mut after);
    Story {
        before,
        after,
        quiet: rt.state.palette.sheet_3,
    }
}

/// Each frame after the send at which `look` of it differs from `look` of
/// the frame before the send, with both.
fn changed<T: PartialEq + std::fmt::Debug>(
    story: &Story,
    look: impl Fn(&Shot) -> T,
) -> Vec<String> {
    let before = look(&story.before);
    story
        .after
        .iter()
        .filter(|(_, shot)| look(shot) != before)
        .map(|(step, shot)| format!("{step}: {:?} (before: {before:?})", look(shot)))
        .collect()
}

#[test]
fn a_sent_question_leaves_the_form_column_where_it_was_scrolled() {
    let story = sent_question();
    let moved = changed(&story, |shot| shot.form_top.clone());
    assert!(moved.is_empty(), "the form's column moved: {moved:#?}");
}

#[test]
fn a_sent_question_keeps_every_key_in_the_foot_but_its_own() {
    let story = sent_question();
    // With its box empty, Return has no question to send.
    let changes = changed(&story, |shot| {
        shot.hints
            .iter()
            .filter(|hint| !hint.contains("Send question"))
            .cloned()
            .collect::<Vec<_>>()
    });
    assert!(changes.is_empty(), "the foot's keys changed: {changes:#?}");
    let after = &story.after.last().unwrap().1;
    assert!(
        !after
            .hints
            .iter()
            .any(|hint| hint.contains("Send question")),
        "the foot offers to send an empty question: {:?}",
        after.hints
    );
}

#[test]
fn a_sent_question_keeps_both_paperclips_in_place() {
    let story = sent_question();
    let question = changed(&story, |shot| shot.question_clip);
    assert!(
        question.is_empty(),
        "the question box's paperclip moved or went: {question:#?}"
    );
    let form = changed(&story, |shot| shot.form_clip);
    assert!(
        form.is_empty(),
        "the form photos' paperclip moved or went: {form:#?}"
    );
}

#[test]
fn the_agents_file_and_reply_stay_through_prefrontals_stored_reply() {
    let story = sent_question();
    let chip = changed(&story, |shot| shot.chip);
    assert!(
        chip.is_empty(),
        "the file chip above the Fonso's reply moved or went: {chip:#?}"
    );
    let reply = changed(&story, |shot| shot.reply);
    assert!(reply.is_empty(), "the Fonso's reply moved: {reply:#?}");
    // The receipt changes the ticks, not the position of the bubble.
    let sent: Vec<_> = story.after.iter().map(|(_, shot)| shot.sent).collect();
    assert!(
        sent[0].is_some() && sent.iter().all(|at| *at == sent[0]),
        "the question recorded didn't stay at the thread's end: {sent:?}"
    );
}

#[test]
fn the_send_button_quiets_in_the_frame_its_question_goes() {
    let story = sent_question();
    let quiet = story.quiet;
    let moved = changed(&story, |shot| shot.send.map(|(rect, _)| rect));
    assert!(moved.is_empty(), "the send button moved: {moved:#?}");
    // Colours ease from one to the next by default: the button must not
    // still show the accent, or any colour on its way from it, once its
    // question is on its way.
    let lit: Vec<_> = story
        .after
        .iter()
        .filter(|(_, shot)| shot.send.map(|(_, fill)| fill) != Some(quiet))
        .map(|(step, shot)| format!("{step}: {:?}", shot.send))
        .collect();
    assert!(
        lit.is_empty(),
        "the send button wasn't quiet once its question went: {lit:#?}"
    );
}

#[test]
fn a_sent_question_leaves_the_dialog_where_it_was() {
    let story = sent_question();
    let moved = changed(&story, |shot| shot.surface);
    assert!(
        moved.is_empty(),
        "the dialog moved or changed size: {moved:#?}"
    );
}
