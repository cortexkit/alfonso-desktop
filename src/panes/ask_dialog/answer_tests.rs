//! Window tests of answering an ask from its dialog. None of them reaches a
//! module: a live window here has no connection, and a test's wire stands
//! in for it, seeing each request as it would go and answering it, or
//! holding the answer back for the test to land later.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use alfonso_core::gate::Gate;
use alfonso_core::model::{AskKind, Source, ThreadEntry};
use alfonso_core::panes::ask_dialog::{self as rules, answer};
use alfonso_core::wire::Op;
use alfonso_core::wire::asks::{self, Pending, PhotoSend, Refused};
use alfonso_core::wire::snapshot::Update;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::Value;

use super::*;
use crate::screen_tests::{physical_return, rect_of, settle, top_of, window_of};
use crate::source::{AskReply, AskSend};
use crate::{AskScene, ask_scene};

mod checks;
mod covered;
mod follow_up;

/// What the test's wire was given: each request's params, as the bytes
/// that would go, and the send held back for the test to answer.
#[derive(Default)]
pub(super) struct Wire {
    sent: Vec<Vec<u8>>,
    /// The operation of each request, in the same order.
    ops: Vec<Op>,
    held: Option<(AskSend, PhotoSend)>,
}

impl Wire {
    /// Takes a request as it would go.
    pub(super) fn record(&mut self, send: &PhotoSend) {
        self.sent.push(serde_json::to_vec(&send.params).unwrap());
        self.ops.push(send.op);
    }
}

pub(super) type Shared = Rc<RefCell<Wire>>;

/// A window on the design sample with `which`'s pinned ask open, made a
/// live window with no connection, its gate settled, and a wire that
/// answers each send with the next of `replies`, or holds it back when
/// they are used up. A form was read to its last question.
pub(super) fn live(
    which: AskScene,
    replies: Vec<Result<Option<Vec<ThreadEntry>>, Refused>>,
) -> (Runtime<App>, Shared) {
    live_with((1400., 900.), which, replies, |_| {})
}

fn live_with(
    size: (f32, f32),
    which: AskScene,
    replies: Vec<Result<Option<Vec<ThreadEntry>>, Refused>>,
    configure: impl FnOnce(&mut App),
) -> (Runtime<App>, Shared) {
    let mut rt = window_of(size);
    let shared = live_in(&mut rt, which, replies, configure);
    (rt, shared)
}

fn live_in(
    rt: &mut Runtime<App>,
    which: AskScene,
    replies: Vec<Result<Option<Vec<ThreadEntry>>, Refused>>,
    configure: impl FnOnce(&mut App),
) -> Shared {
    let shared = Shared::default();
    let wire = shared.clone();
    let mut replies = replies.into_iter();
    rt.update(move |s, _| {
        ask_scene(s, which);
        configure(s);
        list_asks(s);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.wire = Some(Box::new(move |sent, send| {
            // What would leave this computer: the request as it goes.
            send.call_started = true;
            let mut wire = wire.borrow_mut();
            wire.record(send);
            let reply = replies.next();
            if reply.is_none() {
                wire.held = Some((sent.clone(), send.clone()));
            }
            reply
        }));
    });
    settle(rt, 3);
    let form = matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened))
        if opened.taken.form.is_some());
    if form {
        crate::screen_tests::read_form(rt);
    }
    shared
}

/// Lists the window's ordinary asks on this computer, as this computer's
/// asks watch would list the questions the window shows: a live window
/// sends only about a question its computer lists as the dialog shows it.
pub(super) fn list_asks(s: &mut App) {
    let rows = s
        .model
        .asks
        .iter()
        .filter(|ask| ask.kind == AskKind::Ask && ask.hire.is_none())
        .map(|ask| Pending {
            asker_agent: Some(ask.agent.clone()),
            ask: ask.clone(),
            hire_decision: None,
            asker_session: None,
            head_agent: None,
            settled: false,
            deliver: None,
            revision: 1,
            reply_deliver: Vec::new(),
            revision_deliver: None,
            review_notice: None,
        })
        .collect();
    s.data.asks.apply(Update::All { rows, at: None });
}

/// The ask open in the dialog, by its id.
pub(super) fn opened(rt: &Runtime<App>) -> Option<String> {
    match rt.state.windows.first().dialog.as_ref()? {
        Dialog::Ask(opened) => Some(opened.id.clone()),
        _ => None,
    }
}

/// The requests sent so far, read as JSON.
pub(super) fn sent(wire: &Shared) -> Vec<Value> {
    wire.borrow()
        .sent
        .iter()
        .map(|bytes| serde_json::from_slice(bytes).unwrap())
        .collect()
}

/// The operation of each request sent so far.
pub(super) fn ops(wire: &Shared) -> Vec<Op> {
    wire.borrow().ops.clone()
}

/// A click `dx` points right of the middle of `rect`, and the frame after
/// it. Clicks that follow at once in the same place are a double click, so
/// presses meant as presses of their own are made apart.
fn click_at(rt: &mut Runtime<App>, rect: [f32; 4], dx: f32) {
    let (x, y) = (rect[0] + rect[2] / 2. + dx, rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

pub(super) fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// The key `key` from the person's own keyboard, down and up with the
/// physical key behind it, and the frames after. A key with no physical
/// key behind it may come from a program, and the computer check confirms
/// a send it makes first.
pub(super) fn physical(rt: &mut Runtime<App>, key: Key) {
    physical_with(rt, key, Mods::default());
}

/// Cmd+Return (Ctrl+Return off macOS) from the person's own keyboard.
pub(super) fn physical_chord(rt: &mut Runtime<App>) {
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    physical_with(rt, Key::Enter, mods);
}

fn physical_with(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    let (code, base) = match &key {
        Key::Enter => (PhysicalKeyCode::Enter, None),
        Key::Escape => (PhysicalKeyCode::Escape, None),
        Key::Text(text) => match text.as_str() {
            "1" => (PhysicalKeyCode::Digit1, Some('1')),
            "2" => (PhysicalKeyCode::Digit2, Some('2')),
            "3" => (PhysicalKeyCode::Digit3, Some('3')),
            "d" => (PhysicalKeyCode::KeyD, Some('d')),
            _ => panic!("no physical key for {text}"),
        },
        _ => panic!("no physical key for {key:?}"),
    };
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods,
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: key.clone(),
                mods,
            },
            base,
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

/// `seconds` on the window's clock, a twentieth of a second a frame.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 20.).round() as usize {
        rt.frame(0.05);
    }
}

/// Writes `words` into field `field` of the open ask.
pub(super) fn write(rt: &mut Runtime<App>, field: &'static str, words: &'static str) {
    let id = opened(rt).unwrap();
    rt.update(move |s, _| super::edit_field(s, &id, field, |edit| edit.replace_text(words)));
    settle(rt, 2);
}

/// The open ask's first option's label.
fn first_option(rt: &Runtime<App>) -> String {
    let id = opened(rt).unwrap();
    let ask = rt.state.model.asks.iter().find(|ask| ask.id == id).unwrap();
    ask.options[0].label.clone()
}

/// Whether the ask is among the fleet's asks.
fn listed(rt: &Runtime<App>, id: &str) -> bool {
    rt.state.model.asks.iter().any(|ask| ask.id == id)
}

/// Whether the keyboard is in the field drawn as `key`.
fn typing_in(rt: &Runtime<App>, key: &str) -> bool {
    let Some(field) = rect_of(rt, key) else {
        return false;
    };
    rt.elements().into_iter().any(|element| {
        let [x, y, ..] = element.rect;
        element.focused
            && !element.exiting
            && (field[0]..=field[0] + field[2]).contains(&x)
            && (field[1]..=field[1] + field[3]).contains(&y)
    })
}

const READIED: &str = "Press again to answer";

fn hold_send_across_edit(
    scene: AskScene,
    button: &str,
    field: &'static str,
    before: &'static str,
    after: &'static str,
) -> Value {
    let (mut rt, wire) = live(scene, vec![]);
    write(&mut rt, field, before);
    let rect = rect_of(&rt, button).unwrap();
    let [x, y, w, h] = rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    write(&mut rt, field, after);
    assert_eq!(rect_of(&rt, button), Some(rect));
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(
        sent(&wire).is_empty(),
        "the old press sent {:?}",
        sent(&wire)
    );
    assert_eq!(
        rt.state
            .panes
            .ask_dialog
            .written(&opened(&rt).unwrap(), field),
        after
    );
    let rect = rect_of(&rt, button).unwrap();
    click_at(&mut rt, rect, 9.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1);
    sent(&wire).remove(0)
}

#[test]
fn a_held_answer_button_cannot_send_replacement_words() {
    let body = hold_send_across_edit(
        AskScene::Plain,
        &format!("{OWN_WORDS}-send"),
        ANSWER,
        "Monday",
        "Friday",
    );
    assert_eq!(body["answer"], "Friday");
}

#[test]
fn a_held_question_button_cannot_send_replacement_words() {
    let body = hold_send_across_edit(
        AskScene::Plain,
        &format!("{QUESTION}-send"),
        ASKED,
        "Monday?",
        "Friday?",
    );
    assert_eq!(body["requestText"], "Friday?");
}

#[test]
fn a_held_form_button_cannot_send_replacement_words() {
    let body = hold_send_across_edit(
        AskScene::Form,
        "send-answers",
        "form/retry_window",
        "15",
        "45",
    );
    assert_eq!(body["answers"]["retry_window"], 45);
}

#[test]
fn return_picks_an_ask_name_before_the_next_return_sends_once() {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = opened(&rt).unwrap();
    press(&mut rt, Key::Text("q".into()));
    press(&mut rt, Key::Text("Can @".into()));
    assert!(rect_of(&rt, "mention-list").is_some());
    physical_return(&mut rt);
    assert!(
        sent(&wire).is_empty(),
        "Return sent while the ask names list was open"
    );
    let field = super::shown_field(&rt.state, &id, ASKED).unwrap();
    assert_eq!(field.pills().count(), 1);
    let text = field.text.trim().to_owned();
    assert!(text.starts_with("Can @"));
    assert!(rect_of(&rt, "mention-list").is_none());
    physical_return(&mut rt);
    physical_return(&mut rt);
    settle(&mut rt, 3);
    let requests = sent(&wire);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["requestText"], text);
    // Once Prefrontal records it, the thread draws it, the name as a name.
    let mut held = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .unwrap()
        .thread
        .clone();
    held.push(ThreadEntry {
        who: "user".into(),
        text: text.clone(),
        at_ms: rt.state.model.now,
        attachments: Vec::new(),
        delivered_ms: None,
    });
    land_question(&mut rt, &wire, Ok(Some(held)));
    settle(&mut rt, 2);
    let thread: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.contains("ask-bubble-"))
        .filter_map(|e| e.text)
        .collect();
    // Rune marks the inline name apart from the surrounding bidirectional text.
    let linked = format!("Can \u{2066}{}\u{2069}", text.strip_prefix("Can ").unwrap());
    assert!(
        thread.contains(&linked),
        "sent mention is missing from {thread:?}"
    );
}

#[test]
fn a_quoted_ask_question_sends_once_through_the_gate_and_edit_restores_the_fields() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(Refused::new("Not accepted"))]);
    let id = opened(&rt).unwrap();
    let draft_id = id.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s));
        let draft = super::field_editor(s, crate::state::FIRST, &draft_id, ASKED);
        draft.after.insert("About the map:");
        assert!(draft.add("The north gate closes.\nUse the lower path."));
        draft.after.insert("Can we mark that?");
        super::publish_field(s, crate::state::FIRST, &draft_id, ASKED);
    });
    settle(&mut rt, 2);
    press(&mut rt, Key::Text("q".into()));
    physical_return(&mut rt);
    assert!(
        sent(&wire).is_empty(),
        "the question bypassed the input gate"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    physical_return(&mut rt);
    settle(&mut rt, 3);
    let requests = sent(&wire);
    assert_eq!(requests.len(), 1);
    let text =
        "About the map:\n\n> The north gate closes.\n> Use the lower path.\n\nCan we mark that?";
    assert_eq!(
        requests[0]["requestText"], text,
        "the sent question lost its quote"
    );
    let at = requests[0]["atMs"].as_i64().unwrap();
    let expected_request = serde_json::to_vec(&asks::clarify_params(&id, text, at)).unwrap();
    assert_eq!(wire.borrow().sent, [expected_request]);
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation,
        Some(answer::asking(&id, text))
    );
    // Refused, it stays in the thread; Edit puts it back as it was written.
    assert!(rect_of(&rt, "ask-quote-0").is_none());
    let edit = rect_of(&rt, unsent::EDIT).expect("Edit is offered");
    click_at(&mut rt, edit, 0.);
    settle(&mut rt, 2);
    let draft = rt.state.panes.ask_dialog.composer(&id, ASKED).unwrap();
    assert_eq!(
        draft.quotes[0].quote,
        "The north gate closes.\nUse the lower path."
    );
    assert_eq!(draft.quotes[0].before, "About the map:");
    assert_eq!(draft.text, "Can we mark that?");
    assert!(rect_of(&rt, "ask-quote-0").is_some());
}

#[test]
fn one_press_readies_an_option_and_a_second_answers_through_the_gate() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    let id = opened(&rt).unwrap();
    let label = first_option(&rt);
    let words = rt
        .elements()
        .into_iter()
        .find(|element| {
            element.path.split('/').any(|part| part == "option-1")
                && element.text.as_deref() == Some(&label)
        })
        .expect("the first option's words are drawn");
    let mut option = words.rect;
    option[2] = words.text_size.unwrap()[0].min(option[2]);
    click_at(&mut rt, option, 0.);
    assert!(sent(&wire).is_empty(), "one press answered");
    assert!(
        top_of(&rt, READIED).is_some(),
        "the option's tag doesn't say it is readied"
    );

    click_at(&mut rt, option, 12.);
    settle(&mut rt, 2);
    let sent = sent(&wire);
    assert_eq!(sent.len(), 1, "the second press sent nothing, or more");
    let at = sent[0]["answeredAt"].as_i64().expect("a time");
    assert_eq!(sent[0], asks::checked_answer_params(&id, &label, 1, at));
    assert!(opened(&rt).is_none(), "the dialog stayed open");
    assert!(!listed(&rt, &id), "the ask is still listed");
}

/// An option answers without what the person wrote in the box for their own
/// words. The first press says so, and after the second the words are with the
/// closed question, where they can be copied or thrown away.
#[test]
fn an_option_says_it_leaves_the_typed_answer_and_keeps_it_with_the_question() {
    const WORDS: &str = "Yes, but only the test page";
    for by_key in [false, true] {
        let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
        let id = opened(&rt).unwrap();
        let label = first_option(&rt);
        let ask = rt.state.model.asks.iter().find(|ask| ask.id == id);
        let ask = ask.unwrap().clone();
        write(&mut rt, ANSWER, WORDS);
        assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), WORDS);
        let option = rect_of(&rt, "option-1").unwrap();
        if by_key {
            physical(&mut rt, Key::Text("1".into()));
        } else {
            click_at(&mut rt, option, 0.);
        }
        assert!(sent(&wire).is_empty(), "one press answered");
        assert!(top_of(&rt, "Press again to answer without your text").is_some());
        assert!(top_of(&rt, READIED).is_none());
        if by_key {
            physical(&mut rt, Key::Text("1".into()));
        } else {
            click_at(&mut rt, option, 12.);
        }
        settle(&mut rt, 2);
        assert_eq!(sent(&wire).len(), 1);
        assert_eq!(sent(&wire)[0]["answer"], label.as_str());
        assert!(opened(&rt).is_none(), "the dialog stayed open");
        assert_eq!(rt.state.drafts.ask_writing(&id).as_deref(), Some(WORDS));

        let row = alfonso_core::model::ClosedAsk {
            id: id.clone(),
            question: ask.q.clone(),
            outcome: "answered".into(),
            answer: Some(label),
            closed_at: rt.state.model.now,
            ..alfonso_core::model::ClosedAsk::default()
        };
        rt.update(move |s, _| {
            let by = crate::dialog::one_holder::By::Itself(s.windows.first_id());
            super::open_closed(s, by, &ask.agent, &row).unwrap();
        });
        settle(&mut rt, 3);
        assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), WORDS);
        for control in ["ask-copy-draft-answer", "ask-discard-draft-answer"] {
            assert!(rect_of(&rt, control).is_some(), "no {control}");
        }
    }
}

/// The words an answer is made of are done with once it was taken.
#[test]
fn an_answer_in_the_persons_own_words_leaves_nothing_behind() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ANSWER, "Ship it on Friday");
    let button = rect_of(&rt, &format!("{OWN_WORDS}-send")).unwrap();
    click_at(&mut rt, button, 0.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(rt.state.drafts.ask_writing(&id), None);
}

#[test]
fn waiting_controls_in_place_ask_answers() {
    use crate::test_support::waiting;

    let send = format!("{OWN_WORDS}-send");
    let retry = format!("retry-{ANSWER}");
    for (key, replies) in [(&send, vec![]), (&retry, vec![Err(lost())])] {
        let (mut rt, wire) = live(AskScene::Plain, replies);
        write(&mut rt, ANSWER, "Ship it on Friday");
        if key == &retry {
            let button = rect_of(&rt, &send).unwrap();
            click_at(&mut rt, button, 0.);
            settle(&mut rt, 2);
            pass(&mut rt, 1.);
        }
        rt.update(|_, tx| crate::ui::focus(tx, key.as_str()));
        settle(&mut rt, 2);
        let before = sent(&wire).len();
        let report = waiting::observe(
            &mut rt,
            key,
            |_| wire.borrow().sent.len() == before + 1,
            |rt| queue_reply(rt, &wire, Ok(None)),
            |rt| opened(rt).is_none(),
        );
        assert!(
            report.while_waiting().is_empty(),
            "{key}: {:#?}",
            report.while_waiting()
        );
        assert_eq!(report.focus_problem(), None, "{key}");
    }
}

#[test]
fn the_two_clicks_of_a_double_click_ready_the_option_and_send_nothing() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    let option = rect_of(&rt, "option-1").unwrap();
    click_at(&mut rt, option, 0.);
    click_at(&mut rt, option, 0.);
    settle(&mut rt, 2);
    assert!(sent(&wire).is_empty(), "a double click answered");
    assert!(
        top_of(&rt, READIED).is_some(),
        "the first click didn't ready it"
    );
    assert!(opened(&rt).is_some());
}

#[test]
fn after_the_readying_time_a_press_readies_again_and_sends_nothing() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    let option = rect_of(&rt, "option-1").unwrap();
    click_at(&mut rt, option, 0.);
    assert!(top_of(&rt, READIED).is_some());
    pass(&mut rt, answer::ARMED_FOR.as_secs_f64() + 0.2);
    assert!(
        top_of(&rt, READIED).is_none(),
        "the tag stayed after its time"
    );

    click_at(&mut rt, option, 12.);
    assert!(sent(&wire).is_empty(), "a press after the time answered");
    assert!(
        top_of(&rt, READIED).is_some(),
        "it didn't ready the option again"
    );
    click_at(&mut rt, option, 24.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "the press after it didn't answer");
}

#[test]
fn a_number_key_presses_its_option_and_a_held_keys_repeat_sends_nothing() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    let id = opened(&rt).unwrap();
    let label = first_option(&rt);
    let one = KeyEvent {
        key: Key::Text("1".into()),
        mods: Mods::default(),
    };
    // A repeat alone readies nothing.
    rt.repeat_key(one.clone());
    settle(&mut rt, 2);
    assert!(
        top_of(&rt, READIED).is_none(),
        "a repeat readied the option"
    );
    // The key readies, and its held repeat doesn't answer.
    physical(&mut rt, one.key.clone());
    assert!(
        top_of(&rt, READIED).is_some(),
        "the key didn't ready the option"
    );
    rt.repeat_key(one.clone());
    settle(&mut rt, 2);
    assert!(sent(&wire).is_empty(), "a held key's repeat answered");
    // A second press of the key answers.
    physical(&mut rt, one.key.clone());
    let sent = sent(&wire);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["answer"], label.as_str());
    assert_eq!(sent[0]["requestID"], id.as_str());
}

#[test]
fn own_words_send_trimmed_on_return_and_on_the_button_and_an_empty_field_sends_nothing() {
    // Return in an empty field sends nothing.
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    press(&mut rt, Key::Enter);
    assert!(typing_in(&rt, OWN_WORDS), "Return didn't reach the field");
    physical_return(&mut rt);
    assert!(sent(&wire).is_empty(), "an empty field sent something");
    write(&mut rt, ANSWER, "   ");
    physical_return(&mut rt);
    assert!(sent(&wire).is_empty(), "a blank field sent something");

    // Return sends what is written, trimmed, on one press.
    write(&mut rt, ANSWER, "  Ship it on Friday \n");
    physical_return(&mut rt);
    settle(&mut rt, 2);
    let words = sent(&wire);
    assert_eq!(words.len(), 1);
    assert_eq!(words[0]["answer"], "Ship it on Friday");
    assert!(
        opened(&rt).is_none(),
        "the answer was taken and the dialog stayed"
    );

    // So does the button.
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    write(&mut rt, ANSWER, "\tNext week ");
    let button = rect_of(&rt, &format!("{OWN_WORDS}-send")).expect("the send button");
    click_at(&mut rt, button, 0.);
    settle(&mut rt, 2);
    let words = sent(&wire);
    assert_eq!(words.len(), 1);
    assert_eq!(words[0]["answer"], "Next week");
}

#[test]
fn multiline_answer_keeps_the_half_answer_and_updates_the_foot_while_open() {
    const FIRST: &str = "Yes, but only under two conditions:";
    const SECOND: &str = "Keep the original and make a copy.";
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    press(&mut rt, Key::Enter);
    assert!(typing_in(&rt, OWN_WORDS));
    press(&mut rt, Key::Text(FIRST.into()));

    let hints = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.split('/').any(|part| part == "dialog-hints"))
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
    };
    let enter = alfonso_core::input::RETURN;
    assert!(
        hints(&rt)
            .windows(2)
            .any(|line| line == [enter, "Send answer"])
    );
    rt.update(|s, _| s.input.plain = alfonso_core::input::KeyChoice::NewLine);
    settle(&mut rt, 2);
    let changed = hints(&rt);
    assert!(
        changed
            .windows(3)
            .any(|line| line == ["Shift", enter, "Send answer"]),
        "{changed:?}"
    );
    assert!(
        changed.windows(2).any(|line| line == [enter, "New line"]),
        "{changed:?}"
    );

    let id = opened(&rt).unwrap();
    physical_return(&mut rt);
    assert!(sent(&wire).is_empty());
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ANSWER),
        format!("{FIRST}\n")
    );
    press(&mut rt, Key::Text(SECOND.into()));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: shift,
    });
    settle(&mut rt, 2);
    assert!(sent(&wire).is_empty(), "a repeat alone must not send");
    physical_with(&mut rt, Key::Enter, shift);
    let answers = sent(&wire);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["answer"], format!("{FIRST}\n{SECOND}"));
}

#[test]
fn multiline_clarification_sends_both_lines_from_its_box_and_quote_field() {
    for quote in [false, true] {
        let (mut rt, wire) = live(AskScene::Plain, vec![]);
        let id = opened(&rt).unwrap();
        rt.update(move |s, _| {
            s.input.plain = alfonso_core::input::KeyChoice::NewLine;
            if quote {
                let draft = super::field_editor(s, crate::state::FIRST, &id, ASKED);
                assert!(draft.add("The original plan."));
                super::publish_field(s, crate::state::FIRST, &id, ASKED);
            }
        });
        press(&mut rt, Key::Text("q".into()));
        assert!(typing_in(&rt, QUESTION));
        if quote {
            press(&mut rt, Key::Up);
        }
        press(&mut rt, Key::Text("Could you confirm".into()));
        physical_return(&mut rt);
        assert!(sent(&wire).is_empty());
        let id = opened(&rt).unwrap();
        let draft = rt.state.panes.ask_dialog.composer(&id, ASKED).unwrap();
        let text = if quote {
            &draft.quotes[0].before
        } else {
            &draft.text
        };
        assert_eq!(
            text, "Could you confirm\n",
            "writing above a quote: {quote}"
        );
        press(&mut rt, Key::Text("which copy?".into()));
        physical_with(
            &mut rt,
            Key::Enter,
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
        let questions = sent(&wire);
        assert_eq!(questions.len(), 1);
        let text = questions[0]["requestText"].as_str().unwrap();
        assert!(text.contains("Could you confirm\nwhich copy?"), "{text:?}");
        assert_eq!(text.contains("The original plan."), quote);
    }
}

#[test]
fn multiline_answer_accepts_both_configured_chords_without_interrupting() {
    for mods in [
        Mods {
            cmd: true,
            ..Mods::default()
        },
        Mods {
            alt: true,
            ..Mods::default()
        },
    ] {
        let (mut rt, wire) = live_with((1400., 900.), AskScene::Plain, vec![Ok(None)], |s| {
            s.input.plain = alfonso_core::input::KeyChoice::NewLine;
            s.input.command_return = alfonso_core::input::KeyChoice::Interrupt;
            s.input.option_return = alfonso_core::input::KeyChoice::Interrupt;
        });
        press(&mut rt, Key::Enter);
        press(&mut rt, Key::Text("Keep both copies.".into()));
        physical_with(&mut rt, Key::Enter, mods);
        let answers = sent(&wire);
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0]["answer"], "Keep both copies.");
    }
}

#[test]
fn a_form_with_a_number_out_of_range_is_marked_and_a_valid_one_sends_its_revision() {
    let (mut rt, wire) = live(AskScene::Form, vec![Ok(None)]);
    let id = opened(&rt).unwrap();
    let revision = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .and_then(|ask| ask.form.as_ref())
        .map(|form| form.revision)
        .unwrap();
    // The retry window takes 5 to 60, on steps of 5.
    write(&mut rt, "form/retry_window", "90");
    let button = rect_of(&rt, "send-answers").unwrap();
    click_at(&mut rt, button, 0.);
    assert!(sent(&wire).is_empty(), "a form that can't be sent was sent");
    assert!(
        rect_of(&rt, "form-marked-4").is_some(),
        "the question out of range isn't marked"
    );
    assert!(top_of(&rt, "Enter a number from 5 to 60.").is_some());
    assert!(top_of(&rt, answer::FIX_MARKED).is_some());

    write(&mut rt, "form/retry_window", "45");
    // Cmd+Return (Ctrl+Return off macOS) sends it as Send answers does.
    physical_chord(&mut rt);
    settle(&mut rt, 2);
    let sent = sent(&wire);
    assert_eq!(sent.len(), 1, "a valid form wasn't sent");
    assert_eq!(sent[0]["expectedRevision"], revision);
    assert_eq!(sent[0]["answers"]["retry_window"], 45);
    assert_eq!(sent[0]["answers"]["route"], "project");
    assert_eq!(sent[0]["requestID"], id.as_str());
    assert!(opened(&rt).is_none());
}

/// Send clears the field, not the recovery copy. Refusal restores the
/// draft and only a confirmed send removes it from the drafts file.
#[test]
fn a_question_moves_to_the_thread_but_stays_saved_until_recorded() {
    let (mut rt, wire) = live(AskScene::Plain, Vec::new());
    let id = opened(&rt).unwrap();
    let question = "Why not wait for the tests?";
    let drawn = |rt: &rune::Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| {
                e.path.contains("ask-bubble-") && e.text.as_deref() == Some(question) && !e.exiting
            })
            .count()
    };
    let saved = |rt: &rune::Runtime<App>| {
        rt.state
            .drafts
            .get(&alfonso_core::drafts::ask_key(&id, ASKED))
            .map(|draft| draft.message())
    };
    // Typed, so the field saves its words as a person's typing does.
    press(&mut rt, Key::Text("q".into()));
    assert!(
        typing_in(&rt, QUESTION),
        "q didn't reach the question's field"
    );
    press(&mut rt, Key::Text(question.into()));
    assert_eq!(drawn(&rt), 0);
    let thread = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .unwrap()
        .thread
        .len();
    physical_return(&mut rt);
    assert_eq!(sent(&wire)[0]["requestText"], question);
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        "",
        "the question stayed in the box after Send"
    );
    assert_eq!(
        saved(&rt).as_deref(),
        Some(question),
        "the drafts file lost it"
    );
    assert_eq!(drawn(&rt), 1, "the thread should show one pending bubble");
    assert!(super::tick_tests::on_its_way(&rt));

    // Refused: it stays in the thread, with the reason under it.
    let refusal = Refused {
        answered: true,
        ..Refused::new("Prefrontal refused: busy (busy)")
    };
    let (asked, send) = wire.borrow_mut().held.take().unwrap();
    rt.update(move |s, _| {
        s.data.ask_replies.push(AskReply {
            sent: asked,
            send,
            result: Err(refusal),
        })
    });
    settle(&mut rt, 2);
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "");
    assert_eq!(saved(&rt).as_deref(), Some(question));
    assert_eq!(drawn(&rt), 1);
    assert!(top_of(&rt, "Not sent: Prefrontal refused: busy (busy)").is_some());
    assert!(!super::tick_tests::on_its_way(&rt));

    // Recorded: the thread holds it, and the field and the file are empty.
    let again = rect_of(&rt, unsent::SEND).unwrap();
    click_at(&mut rt, again, 0.);
    let (asked, send) = wire.borrow_mut().held.take().unwrap();
    let mut held = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .unwrap()
        .thread
        .clone();
    held.push(ThreadEntry {
        who: "user".into(),
        text: question.into(),
        at_ms: rt.state.model.now,
        attachments: Vec::new(),
        delivered_ms: None,
    });
    rt.update(move |s, _| {
        s.data.ask_replies.push(AskReply {
            sent: asked,
            send,
            result: Ok(Some(held)),
        })
    });
    settle(&mut rt, 2);
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "");
    assert_eq!(
        saved(&rt),
        None,
        "the recorded question stayed in the drafts file"
    );
    let now = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .unwrap()
        .thread
        .len();
    assert_eq!(now, thread + 1, "the thread doesn't hold it");
    assert_eq!(drawn(&rt), 1);
    assert!(
        top_of(&rt, question).is_some(),
        "the thread doesn't draw it"
    );
    assert!(!super::tick_tests::on_its_way(&rt));
    assert!(opened(&rt).is_some(), "a question closed the dialog");
    assert_eq!(sent(&wire).len(), 2);
}

const NEW_QUESTION: &str = "Which gate should the volunteers use?";

fn tall_thread(
    size: (f32, f32),
    configure: impl FnOnce(&mut alfonso_core::model::Ask),
) -> (Runtime<App>, Shared) {
    live_with(size, AskScene::Form, Vec::new(), |s| {
        let now = s.model.now;
        let ask = s.model.asks.last_mut().unwrap();
        assert_eq!(ask.form.as_ref().unwrap().questions.len(), 6);
        ask.thread = (0..8)
            .map(|at| ThreadEntry {
                who: "agent".into(),
                text: format!("Field note {at}. The trail crosses the northern ridge, bends around the lake and ends by the old observatory."),
                at_ms: now - (8 - at) * 60_000,
                attachments: Vec::new(),
                delivered_ms: None,
            })
            .collect();
        configure(ask);
    })
}

fn submit_question(rt: &mut Runtime<App>) {
    write(rt, ASKED, NEW_QUESTION);
    press(rt, Key::Text("q".into()));
    assert!(typing_in(rt, QUESTION));
    physical_return(rt);
}

fn bubble_in_view(rt: &Runtime<App>, viewport: &str, index: usize) -> bool {
    let [_, view_y, _, view_h] = rect_of(rt, viewport).unwrap();
    let Some([_, y, _, h]) = rect_of(rt, &parts::bubble_key(index)) else {
        return false;
    };
    let field = rect_of(rt, QUESTION).unwrap();
    y >= view_y - 1. && y + h <= view_y + view_h + 1. && y + h <= field[1]
}

pub(super) fn land_question(
    rt: &mut Runtime<App>,
    wire: &Shared,
    result: Result<Option<Vec<ThreadEntry>>, Refused>,
) {
    queue_reply(rt, wire, result);
    rt.frame(0.);
}

fn queue_reply(
    rt: &mut Runtime<App>,
    wire: &Shared,
    result: Result<Option<Vec<ThreadEntry>>, Refused>,
) {
    let (asked, send) = wire.borrow_mut().held.take().unwrap();
    rt.update(move |s, _| {
        s.data.ask_replies.push(AskReply {
            sent: asked,
            send,
            result,
        })
    });
}

fn take_question(rt: &mut Runtime<App>, wire: &Shared) {
    let mut thread = rt.state.model.asks.last().unwrap().thread.clone();
    thread.push(ThreadEntry {
        who: "user".into(),
        text: NEW_QUESTION.into(),
        at_ms: rt.state.model.now,
        attachments: Vec::new(),
        delivered_ms: None,
    });
    land_question(rt, wire, Ok(Some(thread)));
}

/// The same bubble stays in sight from the send until it is recorded.
#[test]
fn a_sent_question_is_in_sight_on_its_way_and_once_recorded() {
    for (size, viewport) in [
        ((1400., 900.), "ask-details"),
        ((710., 680.), "ask-sections"),
    ] {
        let (mut rt, wire) = tall_thread(size, |_| {});
        assert!(
            !bubble_in_view(&rt, viewport, 7),
            "opening jumped to the thread end"
        );
        submit_question(&mut rt);
        assert_eq!(sent(&wire)[0]["requestText"], NEW_QUESTION);
        assert!(
            bubble_in_view(&rt, viewport, 8),
            "the question on its way is not in sight in {viewport}"
        );
        assert!(super::tick_tests::on_its_way(&rt));
        take_question(&mut rt, &wire);
        assert!(
            bubble_in_view(&rt, viewport, 8),
            "the recorded question is not in sight in {viewport}"
        );
        assert!(!super::tick_tests::on_its_way(&rt));
    }
}

fn incoming_reply(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let now = s.model.now;
        s.model.asks.last_mut().unwrap().thread.push(ThreadEntry {
            who: "agent".into(),
            text: "Use the north gate. The path by the lake is closed today.".into(),
            at_ms: now + 1,
            attachments: Vec::new(),
            delivered_ms: None,
        });
    });
    rt.frame(0.);
}

#[test]
fn an_incoming_ask_reply_follows_only_while_at_the_thread_end() {
    for reading_earlier in [false, true] {
        let (mut rt, wire) = tall_thread((1400., 900.), |_| {});
        submit_question(&mut rt);
        take_question(&mut rt, &wire);
        let viewport = "ask-details";
        if reading_earlier {
            let [x, y, w, h] = rect_of(&rt, viewport).unwrap();
            rt.wheel(x + w / 2., y + h / 2., 85.);
            rt.frame(0.);
        }
        assert_eq!(rt.scroll_at_bottom(viewport), Some(!reading_earlier));
        let stationary = rect_of(&rt, &parts::bubble_key(3));
        incoming_reply(&mut rt);
        assert_eq!(bubble_in_view(&rt, viewport, 9), !reading_earlier);
        if reading_earlier {
            assert_eq!(
                rect_of(&rt, &parts::bubble_key(3)),
                stationary,
                "the reply moved what was in view"
            );
        }
        assert!(
            rect_of(&rt, "ask-new-9").is_some(),
            "the reply did not get its New mark"
        );
    }
}

#[test]
fn a_refused_question_stays_in_the_thread_without_moving_the_reader() {
    for refused_immediately in [false, true] {
        let (mut rt, wire) = tall_thread((1400., 900.), |_| {});
        if refused_immediately {
            rt.update(|s, _| s.panes.ask_dialog.wire = Some(Box::new(|_, _| Some(Err(busy())))));
        } else {
            submit_question(&mut rt);
        }
        rt.update(|_, tx| tx.scroll_to_y("ask-details", 55.));
        rt.frame(0.);
        let stationary = rect_of(&rt, &parts::bubble_key(3));
        if refused_immediately {
            submit_question(&mut rt);
        } else {
            land_question(&mut rt, &wire, Err(busy()));
        }
        let id = opened(&rt).unwrap();
        assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "");
        if refused_immediately {
            // The person's own send goes to the thread's end, where the
            // question now stands with its line.
            settle(&mut rt, 3);
            assert!(bubble_in_view(&rt, "ask-details", 8));
            let line = rect_of(&rt, unsent::LINE).expect("no line under the question");
            let view = rect_of(&rt, "ask-details").unwrap();
            assert!(line[1] + line[3] <= view[1] + view[3] + 1.);
        } else {
            assert_eq!(
                rect_of(&rt, &parts::bubble_key(3)),
                stationary,
                "the refusal moved the thread"
            );
        }
    }
}

#[test]
fn later_typing_stays_through_a_question_taken_back_or_sent_again() {
    for (reply, retry) in [
        (busy(), false),
        (busy(), true),
        (lost(), true),
        (lost(), false),
    ] {
        let (mut rt, wire) = live(AskScene::Plain, vec![]);
        let id = opened(&rt).unwrap();
        let key = ask_key(&id, ASKED);
        press(&mut rt, Key::Text("q".into()));
        press(&mut rt, Key::Text("First?".into()));
        physical_return(&mut rt);
        press(&mut rt, Key::Text("Next?".into()));
        assert_eq!(sent(&wire).len(), 1);
        assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "Next?");
        let both = "First?\n\nNext?";
        assert_eq!(rt.state.drafts.get(&key).unwrap().text, both);
        land_question(&mut rt, &wire, Err(reply));
        settle(&mut rt, 3);
        assert_eq!(sent(&wire).len(), 1);
        assert!(!super::tick_tests::on_its_way(&rt));
        if retry {
            let button = rect_of(&rt, unsent::SEND).unwrap();
            click_at(&mut rt, button, 0.);
            settle(&mut rt, 2);
            assert!(super::tick_tests::on_its_way(&rt));
            let sends = sent(&wire);
            assert_eq!(sends.len(), 2);
            assert_eq!(sends[0], sends[1]);
            land_question(&mut rt, &wire, Ok(None));
            settle(&mut rt, 2);
            assert_eq!(rt.state.drafts.get(&key).unwrap().text, "Next?");
            assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "Next?");
        } else {
            assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "Next?");
            let button = rect_of(&rt, unsent::EDIT).unwrap();
            click_at(&mut rt, button, 0.);
            settle(&mut rt, 2);
            assert_eq!(sent(&wire).len(), 1);
            assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), both);
            assert_eq!(rt.state.drafts.get(&key).unwrap().text, both);
        }
    }
}

#[test]
fn a_reopened_question_still_sending_shows_once_and_edit_keeps_its_quote() {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = opened(&rt).unwrap();
    rt.update(|s, tx| {
        let draft = super::field_editor(s, tx.window_key(), &id, ASKED);
        assert!(draft.add("Earlier words"));
        draft.after.insert("My question?");
        super::keep_field(s, tx.window_key(), &id, ASKED);
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Text("q".into()));
    physical_return(&mut rt);
    assert!(super::tick_tests::on_its_way(&rt));
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(&mut rt, 2);
    rt.update(|s, _| {
        super::open(s, By::Itself(s.windows.first_id()), &id);
    });
    settle(&mut rt, 3);
    assert!(super::tick_tests::on_its_way(&rt));
    assert!(rect_of(&rt, "ask-quote-0").is_none());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "");
    assert_eq!(
        rt.state
            .drafts
            .get(&ask_key(&id, ASKED))
            .unwrap()
            .quotes
            .len(),
        1
    );
    land_question(&mut rt, &wire, Err(busy()));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "ask-quote-0").is_none());
    let edit = rect_of(&rt, unsent::EDIT).expect("Edit is offered");
    click_at(&mut rt, edit, 0.);
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "ask-quote-0").is_some());
    let draft = rt.state.panes.ask_dialog.composer(&id, ASKED).unwrap();
    assert_eq!(draft.text, "My question?");
    assert_eq!(draft.quotes[0].quote, "Earlier words");
    assert_eq!(sent(&wire).len(), 1);
}

#[test]
fn a_watch_echo_before_a_lost_reply_keeps_one_question_and_the_later_answer() {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = opened(&rt).unwrap();
    let start = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .unwrap()
        .thread
        .len();
    submit_question(&mut rt);
    let at = sent(&wire)[0]["atMs"].as_i64().unwrap();
    let entry = |who: &str, text: &str, at_ms| ThreadEntry {
        who: who.into(),
        text: text.into(),
        at_ms,
        attachments: vec![],
        delivered_ms: None,
    };
    rt.update(|s, _| {
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .thread
            .push(entry("user", "From another device", at - 1))
    });
    settle(&mut rt, 3);
    assert!(super::tick_tests::on_its_way(&rt));
    rt.update(|s, _| {
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .thread
            .extend([
                entry("user", NEW_QUESTION, at),
                entry("agent", "My reply.", at + 1),
            ])
    });
    settle(&mut rt, 3);
    assert!(!super::tick_tests::on_its_way(&rt));
    land_question(&mut rt, &wire, Err(lost()));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, unsent::LINE).is_none());
    assert!(rt.state.drafts.get(&ask_key(&id, ASKED)).is_none());
    assert_eq!(
        rt.state
            .model
            .asks
            .iter()
            .find(|ask| ask.id == id)
            .unwrap()
            .thread
            .len(),
        start + 3
    );
    assert!(rect_of(&rt, &parts::bubble_key(start + 2)).is_some());
    assert!(rect_of(&rt, &parts::bubble_key(start + 3)).is_none());
    assert_eq!(sent(&wire).len(), 1);
}

#[test]
fn closing_a_wide_asks_attachment_resumes_the_previous_thread_position() {
    use alfonso_core::model::{Attached, Attachment};

    for at_end in [false, true] {
        let (mut rt, _) = tall_thread((1400., 900.), |ask| {
            ask.attachments.push(Attachment {
                title: "Trail notes".into(),
                index: 0,
                what: Attached::File {
                    artifact: "trail-notes".into(),
                    mime: Some("text/markdown".into()),
                    bytes: None,
                    source_path: None,
                    attached_at_ms: None,
                    earlier: Vec::new(),
                },
            });
        });
        let viewport = "ask-details";
        rt.update(|_, tx| {
            if at_end {
                tx.scroll_to_bottom_instant(viewport)
            } else {
                tx.scroll_to_y(viewport, 55.)
            }
        });
        rt.frame(0.);
        assert_eq!(rt.scroll_at_bottom(viewport), Some(at_end));
        let stationary = rect_of(&rt, &parts::bubble_key(3));
        rt.update(|s, tx| super::set_reading(s, Some(0), Some(tx)));
        rt.frame(0.);
        assert!(rect_of(&rt, viewport).is_none());
        assert!(rect_of(&rt, QUESTION).is_none());
        incoming_reply(&mut rt);
        rt.update(|s, tx| super::set_reading(s, None, Some(tx)));
        rt.frame(0.);
        assert_eq!(rt.scroll_at_bottom(viewport), Some(at_end));
        if at_end {
            assert!(bubble_in_view(&rt, viewport, 8));
        } else {
            assert_eq!(
                rect_of(&rt, &parts::bubble_key(3)),
                stationary,
                "closing the attachment lost the previous scroll offset"
            );
        }
    }
}

#[test]
fn dismiss_takes_two_presses() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None)]);
    let id = opened(&rt).unwrap();
    crate::gate::take_authorized();
    let dismiss = rect_of(&rt, "dismiss").unwrap();
    click_at(&mut rt, dismiss, 0.);
    assert!(sent(&wire).is_empty(), "one press dismissed");
    assert!(crate::gate::take_authorized().is_empty());
    assert!(top_of(&rt, rules::dismiss_label(true)).is_some());
    // The second press lands well away from the first. No time passes
    // between the two in this window, so two presses near one point are a
    // double click, which the input gate refuses. The armed button is wider
    // and grows to the left, and how far depends on the system's font, so a
    // fixed offset from its middle can land on the first press's point.
    let armed = rect_of(&rt, "dismiss").unwrap();
    let first = dismiss[0] + dismiss[2] / 2.;
    let (left, right) = (armed[0] + 8., armed[0] + armed[2] - 8.);
    let far = if (left - first).abs() > (right - first).abs() {
        left
    } else {
        right
    };
    assert!((far - first).abs() > 16., "no room for a second press");
    click_at(&mut rt, armed, far - (armed[0] + armed[2] / 2.));
    settle(&mut rt, 2);
    assert_eq!(crate::gate::take_authorized(), [answer::dismissing(&id)]);
    let sent = sent(&wire);
    assert_eq!(sent.len(), 1);
    let at = sent[0]["at"].as_i64().unwrap();
    assert_eq!(sent[0], asks::checked_dismiss_params(&id, 1, at));
    assert!(opened(&rt).is_none());
    assert!(!listed(&rt, &id));
}

#[test]
fn a_closed_ask_keeps_the_typed_part_when_dictation_finishes_late() {
    let (mut rt, wire) = live(AskScene::Plain, vec![]);
    let id = opened(&rt).unwrap();
    press(&mut rt, Key::Text("q".into()));
    press(&mut rt, Key::Text("Keep this sentence.".into()));
    rt.update(|s, _| s.model.asks.retain(|ask| ask.id != id));
    settle(&mut rt, 4);
    assert_eq!(
        rt.state.drafts.ask_writing(&id).as_deref(),
        Some("Keep this sentence.")
    );
    rt.update(|s, tx| {
        super::voice_words(s, tx.window_key(), &id, false, |box_| {
            box_.insert(" And my last words.");
        });
    });
    settle(&mut rt, 3);
    let result = rt.state.drafts.ask_writing(&id).unwrap();
    assert!(result.contains("Keep this sentence."), "{result}");
    assert!(result.contains("And my last words."), "{result}");
    assert!(sent(&wire).is_empty());
}

#[test]
fn a_closed_ask_keeps_only_the_unsent_revision_when_the_send_finishes_late() {
    for edited in [false, true] {
        let (mut rt, wire) = live(AskScene::Plain, vec![]);
        let id = opened(&rt).unwrap();
        press(&mut rt, Key::Text("q".into()));
        press(&mut rt, Key::Text("First question".into()));
        physical_return(&mut rt);
        assert_eq!(sent(&wire)[0]["requestText"], "First question");
        rt.update(|s, _| {
            if edited {
                super::replace_field(s, &id, ASKED, "My next question");
            }
            s.model.asks.retain(|ask| ask.id != id);
        });
        settle(&mut rt, 3);
        // While the question is on its way, its reply still says whether the
        // ask closed or moved to another computer, so nothing is offered as
        // left over yet. The words written since stand in the box.
        assert!(rect_of(&rt, "ask-copy-draft").is_none());
        assert_eq!(
            rt.state.panes.ask_dialog.written(&id, ASKED),
            if edited { "My next question" } else { "" }
        );
        land_question(&mut rt, &wire, Ok(None));
        settle(&mut rt, 3);
        assert_eq!(
            rt.state.drafts.ask_writing(&id).as_deref(),
            edited.then_some("My next question")
        );
        assert_eq!(rect_of(&rt, "ask-copy-draft").is_some(), edited);
        assert_eq!(sent(&wire).len(), 1);
    }
}

#[test]
fn a_closed_ask_keeps_long_quoted_text_and_rejects_an_old_discard() {
    use crate::panes::document::outside;
    for size in [(980., 640.), (1728., 1080.)] {
        let (mut rt, wire) = live_with(size, AskScene::Form, vec![], |_| {});
        let id = opened(&rt).unwrap();
        let last = "Last line\n".repeat(40);
        rt.update(|s, tx| {
            let draft = super::field_editor(s, tx.window_key(), &id, ASKED);
            draft.after.insert("First line");
            assert!(draft.add("From the original ask"));
            draft.after.insert(&last);
            super::keep_field(s, tx.window_key(), &id, ASKED);
            s.model.asks.retain(|ask| ask.id != id);
        });
        settle(&mut rt, 4);
        let copy = rect_of(&rt, "ask-copy-draft").unwrap();
        let discard = rect_of(&rt, "ask-discard-draft").unwrap();
        let body = rect_of(&rt, &composer_key(MentionField::Question)).unwrap();
        for [x, y, w, h] in [copy, discard, body] {
            assert!(
                x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                "{size:?}: {x} {y} {w} {h}"
            );
        }
        outside::start_recording_copies();
        click_at(&mut rt, copy, 0.);
        assert_eq!(
            outside::finish_recording_copies(),
            [format!("First line\n\n> From the original ask\n\n{last}")]
        );
        click_at(&mut rt, discard, 0.);
        settle(&mut rt, 2);
        let confirm = rect_of(&rt, "ask-discard-draft-confirm").unwrap();
        rt.update(|s, _| super::replace_field(s, &id, ASKED, "Newer words"));
        click_at(&mut rt, confirm, 0.);
        settle(&mut rt, 2);
        assert_eq!(
            rt.state.drafts.ask_writing(&id).as_deref(),
            Some("First line\n\n> From the original ask\n\nNewer words")
        );
        assert!(sent(&wire).is_empty());
    }
}

#[test]
fn a_closed_ask_refusal_leaves_the_words_but_no_retry() {
    let over = Refused {
        closed: true,
        ..Refused::new("This ask is already closed.")
    };
    let (mut rt, wire) = live(AskScene::Form, vec![Err(over)]);
    let id = opened(&rt).unwrap();
    let words = "I have a correction to the scope.";
    press(&mut rt, Key::Text("q".into()));
    press(&mut rt, Key::Text(words.into()));
    physical_return(&mut rt);
    settle(&mut rt, 4);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(sent(&wire)[0]["requestText"], words);
    assert!(!listed(&rt, &id));
    assert_eq!(
        rt.state
            .drafts
            .get(&ask_key(&id, ASKED))
            .map(|d| d.text.as_str()),
        Some(words)
    );
    assert!(
        rect_of(&rt, QUESTION).is_some(),
        "the words are not in their box"
    );
    assert!(rt.state.panes.ask_dialog.sent_questions.is_empty());
    for key in [send::SEND_ANSWERS, unsent::SEND, unsent::EDIT] {
        assert!(rect_of(&rt, key).is_none(), "offered {key}");
    }
    physical_return(&mut rt);
    settle(&mut rt, 3);
    assert_eq!(sent(&wire).len(), 1);
}

#[test]
fn a_refusal_that_the_ask_is_over_offers_nothing_and_one_that_it_was_revised_shows_it() {
    let over = Refused {
        closed: true,
        answered: true,
        ..Refused::new("This ask is already answered.")
    };
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(over)]);
    let option = rect_of(&rt, "option-1").unwrap();
    click_at(&mut rt, option, 0.);
    click_at(&mut rt, option, 12.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1);
    assert!(
        opened(&rt).is_some(),
        "an ask that is over closed the dialog"
    );
    assert!(top_of(&rt, "This ask is already answered.").is_some());
    assert!(
        rect_of(&rt, "dismiss").is_none(),
        "an ask that is over offers Dismiss"
    );
    click_at(&mut rt, option, 24.);
    click_at(&mut rt, option, 36.);
    physical(&mut rt, Key::Text("1".into()));
    physical(&mut rt, Key::Text("1".into()));
    assert_eq!(sent(&wire).len(), 1, "an ask that is over sent again");

    let revised = Refused {
        revised: true,
        answered: true,
        ..Refused::new("This question changed while you were answering.")
    };
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(revised), Ok(None)]);
    let id = opened(&rt).unwrap();
    let edited = "Deploy the release tonight instead?";
    let changed = id.clone();
    rt.update(move |s, _| {
        let ask = s
            .model
            .asks
            .iter_mut()
            .find(|ask| ask.id == changed)
            .unwrap();
        ask.q = edited.into();
    });
    settle(&mut rt, 2);
    physical(&mut rt, Key::Text("1".into()));
    physical(&mut rt, Key::Text("1".into()));
    assert_eq!(sent(&wire).len(), 1);
    assert!(
        top_of(&rt, edited).is_some(),
        "the current version doesn't show"
    );
    assert!(top_of(&rt, "This question changed while you were answering.").is_some());
    // The person can answer the current version.
    physical(&mut rt, Key::Text("1".into()));
    physical(&mut rt, Key::Text("1".into()));
    assert_eq!(sent(&wire).len(), 2);
}

#[test]
fn with_no_reply_the_send_is_kept_and_the_next_press_sends_the_same_bytes() {
    let lost = Refused {
        maybe_sent: true,
        ..Refused::new("The send stopped: the link dropped")
    };
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(lost), Ok(None)]);
    write(&mut rt, ANSWER, "Ship it on Friday");
    let button = rect_of(&rt, &format!("{OWN_WORDS}-send")).unwrap();
    click_at(&mut rt, button, 0.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1);
    assert!(opened(&rt).is_some());
    let card = rect_of(&rt, &format!("retry-{ANSWER}")).expect("the kept send isn't shown");
    assert!(
        rect_of(&rt, OWN_WORDS).is_none(),
        "the field shows beside the kept send"
    );
    assert!(top_of(&rt, answer::RETRY_DRAFT).is_some());

    // Nothing is sent again by the app on its own, whatever time passes.
    pass(&mut rt, 6.);
    assert_eq!(sent(&wire).len(), 1, "the app sent again by itself");
    // A later request would carry a later time.
    std::thread::sleep(Duration::from_millis(5));
    click_at(&mut rt, card, 0.);
    settle(&mut rt, 2);
    let bytes = wire.borrow().sent.clone();
    assert_eq!(bytes.len(), 2, "the press didn't send again");
    assert_eq!(
        bytes[1], bytes[0],
        "the retry isn't the kept send, byte for byte"
    );
    assert!(
        opened(&rt).is_none(),
        "the answer was taken and the dialog stayed"
    );
}

/// The first answer got no reply and is kept, and the person changes their
/// mind: the option they press is the one that goes, by pointer and by key,
/// whether the kept answer was another option or their own words.
#[test]
fn another_option_pressed_beside_a_kept_answer_is_the_one_that_goes() {
    for (own_words, by_key) in [(false, false), (false, true), (true, false)] {
        let (mut rt, wire) = live(AskScene::Plain, vec![Err(lost()), Ok(None)]);
        let id = opened(&rt).unwrap();
        let labels: Vec<String> = {
            let ask = rt.state.model.asks.iter().find(|ask| ask.id == id).unwrap();
            ask.options
                .iter()
                .map(|option| option.label.clone())
                .collect()
        };
        let case = format!("own words: {own_words}, by key: {by_key}");
        let first = if own_words {
            write(&mut rt, ANSWER, "Ship it on Friday");
            let button = rect_of(&rt, &format!("{OWN_WORDS}-send")).unwrap();
            click_at(&mut rt, button, 0.);
            "Ship it on Friday"
        } else {
            physical(&mut rt, Key::Text("1".into()));
            physical(&mut rt, Key::Text("1".into()));
            &labels[0]
        };
        settle(&mut rt, 2);
        assert_eq!(sent(&wire)[0]["answer"], first, "{case}");
        assert!(rect_of(&rt, &format!("retry-{ANSWER}")).is_some(), "{case}");

        if by_key {
            physical(&mut rt, Key::Text("2".into()));
            assert_eq!(sent(&wire).len(), 1, "{case}: one press sent it");
            physical(&mut rt, Key::Text("2".into()));
        } else {
            let option = rect_of(&rt, "option-2").unwrap();
            click_at(&mut rt, option, 0.);
            assert_eq!(sent(&wire).len(), 1, "{case}: one press sent it");
            click_at(&mut rt, option, 12.);
        }
        settle(&mut rt, 2);
        let answers = sent(&wire);
        assert_eq!(answers.len(), 2, "{case}");
        assert_eq!(answers[1]["answer"], labels[1].as_str(), "{case}");
        assert!(opened(&rt).is_none(), "{case}: the dialog stayed");
        let kept = rt.state.panes.ask_dialog.kept_send(&id, ANSWER);
        assert!(kept.is_none(), "{case}: the first answer is still kept");
    }
}

/// Pressing the option that was kept sends that very request again, so one that
/// did arrive isn't answered twice.
#[test]
fn the_kept_option_pressed_again_goes_as_it_was() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(lost()), Ok(None)]);
    for _ in 0..2 {
        physical(&mut rt, Key::Text("1".into()));
        physical(&mut rt, Key::Text("1".into()));
        std::thread::sleep(Duration::from_millis(5));
        settle(&mut rt, 2);
    }
    let bytes = wire.borrow().sent.clone();
    assert_eq!(bytes.len(), 2);
    assert_eq!(bytes[0], bytes[1]);
}

#[test]
fn a_window_a_script_drives_sends_nothing_whatever_is_pressed() {
    let (mut rt, wire) = live(AskScene::Plain, vec![Ok(None); 8]);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let option = rect_of(&rt, "option-1").unwrap();
    click_at(&mut rt, option, 0.);
    click_at(&mut rt, option, 12.);
    assert!(
        sent(&wire).is_empty(),
        "a scripted window sent an option's answer"
    );
    physical(&mut rt, Key::Text("1".into()));
    physical(&mut rt, Key::Text("1".into()));
    assert!(
        sent(&wire).is_empty(),
        "a scripted window sent a number key's answer"
    );
    let dismiss = rect_of(&rt, "dismiss").unwrap();
    click_at(&mut rt, dismiss, 0.);
    click_at(&mut rt, dismiss, 12.);
    write(&mut rt, ANSWER, "Ship it");
    press(&mut rt, Key::Enter);
    physical_return(&mut rt);
    write(&mut rt, ASKED, "Why?");
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Text("q".into()));
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert!(sent(&wire).is_empty(), "a scripted window sent something");
    assert!(opened(&rt).is_some());

    let (mut rt, wire) = live(AskScene::Form, vec![Ok(None); 2]);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let id = opened(&rt);
    let button = rect_of(&rt, "send-answers").unwrap();
    click_at(&mut rt, button, 0.);
    physical_chord(&mut rt);
    assert!(sent(&wire).is_empty(), "a scripted window sent a form");
    assert_eq!(opened(&rt), id);
}

#[test]
fn on_sample_data_an_answer_sends_nothing_and_the_ask_leaves_the_samples_list() {
    let mut rt = window_of((1400., 900.));
    let shared = Shared::default();
    let wire = shared.clone();
    rt.update(move |s, _| {
        ask_scene(s, AskScene::Plain);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
            wire.borrow_mut()
                .sent
                .push(serde_json::to_vec(&send.params).unwrap());
            Some(Ok(None))
        }));
    });
    settle(&mut rt, 3);
    assert!(rt.state.sample());
    let id = opened(&rt).unwrap();
    assert!(listed(&rt, &id));
    physical(&mut rt, Key::Text("1".into()));
    physical(&mut rt, Key::Text("1".into()));
    assert!(sent(&shared).is_empty(), "the sample sent an answer");
    assert!(rt.state.data.ask_replies.is_empty());
    assert!(opened(&rt).is_none(), "the dialog stayed open");
    assert!(!listed(&rt, &id), "the ask is still on the sample's list");
}

/// A refusal that leaves the ask open and keeps nothing: Prefrontal
/// answered, not that the ask is over nor that it changed.
fn busy() -> Refused {
    Refused {
        answered: true,
        ..Refused::new("Prefrontal refused: busy (busy)")
    }
}

/// A send that left with no answer back, which is kept.
fn lost() -> Refused {
    Refused {
        maybe_sent: true,
        ..Refused::new("The send stopped: the link dropped")
    }
}

#[test]
fn clicking_own_words_moves_focus_to_the_form_field_without_a_ring() {
    let (mut rt, _wire) = live(AskScene::Form, vec![]);
    let choice = rect_of(&rt, "choice-0-own").expect("the form offers own words");
    click_at(&mut rt, choice, 0.);
    let field_path = format!("/{}/", super::parts::form_field(0));
    for _ in 0..12 {
        if let Some(field) = rt
            .elements()
            .into_iter()
            .find(|el| el.path.contains(&field_path) && el.focused)
        {
            assert!(!field.focus_visible, "the own words press ringed the field");
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("the own words field did not take focus");
}

#[test]
fn edit_instead_puts_a_kept_send_back_in_its_fields_and_a_new_send_goes_with_new_words() {
    // Own words.
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(lost()), Ok(None)]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ANSWER, "Ship it on Friday");
    let button = rect_of(&rt, &format!("{OWN_WORDS}-send")).unwrap();
    click_at(&mut rt, button, 0.);
    settle(&mut rt, 2);
    assert!(
        rect_of(&rt, &format!("retry-{ANSWER}")).is_some(),
        "the send wasn't kept"
    );
    write(&mut rt, ANSWER, "");
    let edit = rect_of(&rt, &format!("{ANSWER}-edit")).expect("Edit instead is offered");
    click_at(&mut rt, edit, 0.);
    settle(&mut rt, 2);
    let surface = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(SURFACE) && el.focused)
        .expect("Edit instead returned focus to the dialog");
    assert!(
        !surface.focus_visible,
        "the Edit instead press ringed the dialog"
    );
    assert_eq!(sent(&wire).len(), 1, "Edit instead sent something");
    assert!(
        rect_of(&rt, &format!("retry-{ANSWER}")).is_none(),
        "the kept send's card stayed"
    );
    assert!(rect_of(&rt, OWN_WORDS).is_some(), "the field isn't back");
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ANSWER),
        "Ship it on Friday",
        "the kept words aren't back in their field"
    );
    assert!(
        top_of(&rt, answer::MAY_HAVE_ARRIVED).is_some(),
        "the dialog no longer says the earlier send may have arrived"
    );
    write(&mut rt, ANSWER, "Ship it on Monday");
    std::thread::sleep(Duration::from_millis(5));
    // Apart from the first click on the button, which Edit instead's press
    // doesn't end the run of: the same place at once is a double click.
    let button = rect_of(&rt, &format!("{OWN_WORDS}-send")).unwrap();
    click_at(&mut rt, button, 8.);
    settle(&mut rt, 2);
    let words = sent(&wire);
    assert_eq!(words.len(), 2, "the edited words weren't sent");
    assert_eq!(words[1]["answer"], "Ship it on Monday");
    assert!(
        words[1]["answeredAt"].as_i64() > words[0]["answeredAt"].as_i64(),
        "the new request carries the kept send's time"
    );
    assert_ne!(wire.borrow().sent[1], wire.borrow().sent[0]);
    assert!(
        opened(&rt).is_none(),
        "the answer was taken and the dialog stayed"
    );

    // A form: its answers and picks come back.
    let (mut rt, wire) = live(AskScene::Form, vec![Err(lost()), Ok(None)]);
    let picked = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.picks[0].clone(),
        _ => panic!("the ask dialog closed"),
    };
    let id = opened(&rt).unwrap();
    let admin = rect_of(&rt, "choice-0-0").expect("the first choice");
    click_at(&mut rt, admin, 0.);
    write(&mut rt, "form/retry_window", "45");
    let button = rect_of(&rt, "send-answers").unwrap();
    click_at(&mut rt, button, 0.);
    settle(&mut rt, 2);
    assert!(
        rect_of(&rt, "retry-form").is_some(),
        "the form's answers weren't kept"
    );
    assert!(rect_of(&rt, "form-question-0").is_none());
    // Picks and words changed after the send are put back by Edit instead.
    rt.update(|s, _| {
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
            opened.picks[0] =
                answer::first_entered(&opened.taken.form.as_ref().unwrap().questions[0]);
        }
    });
    write(&mut rt, "form/retry_window", "15");
    let edit = rect_of(&rt, &format!("{ANSWER}-edit")).expect("Edit instead is offered");
    click_at(&mut rt, edit, 0.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "Edit instead sent a form");
    assert!(
        rect_of(&rt, "retry-form").is_none(),
        "the kept answers stayed"
    );
    assert!(
        rect_of(&rt, "form-question-0").is_some(),
        "the questions aren't back"
    );
    assert_eq!(
        picked(&rt),
        answer::Entered::Choice(Some(answer::Pick::Option("admin".into())), String::new()),
        "the kept pick isn't back"
    );
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, "form/retry_window"),
        "45",
        "the kept number isn't back"
    );
    assert!(top_of(&rt, answer::MAY_HAVE_ARRIVED).is_some());
    write(&mut rt, "form/retry_window", "50");
    std::thread::sleep(Duration::from_millis(5));
    let button = rect_of(&rt, "send-answers").unwrap();
    click_at(&mut rt, button, 12.);
    settle(&mut rt, 2);
    let forms = sent(&wire);
    assert_eq!(forms.len(), 2, "the edited answers weren't sent");
    assert_eq!(forms[1]["answers"]["retry_window"], 50);
    assert_eq!(forms[1]["answers"]["route"], "admin");
    assert!(forms[1]["answeredAt"].as_i64() > forms[0]["answeredAt"].as_i64());

    // While a send is on its way, Edit instead does nothing.
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(lost())]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ANSWER, "Ship it on Friday");
    let button = rect_of(&rt, &format!("{OWN_WORDS}-send")).unwrap();
    click_at(&mut rt, button, 0.);
    settle(&mut rt, 2);
    let card = rect_of(&rt, &format!("retry-{ANSWER}")).unwrap();
    click_at(&mut rt, card, 0.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 2, "the kept send didn't go again");
    assert!(wire.borrow().held.is_some(), "the send isn't on its way");
    let edit = rect_of(&rt, &format!("{ANSWER}-edit")).expect("Edit instead is drawn");
    click_at(&mut rt, edit, 0.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 2);
    assert!(
        rt.state.panes.ask_dialog.kept_send(&id, ANSWER).is_some(),
        "Edit instead released a send on its way"
    );
    assert!(rect_of(&rt, &format!("retry-{ANSWER}")).is_some());
}

#[test]
fn a_held_return_sends_once_and_a_fresh_return_sends_again() {
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    // The own-words field.
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(busy()), Err(busy())]);
    write(&mut rt, ANSWER, "Ship it");
    press(&mut rt, Key::Enter);
    assert!(typing_in(&rt, OWN_WORDS), "Return didn't reach the field");
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "Return didn't send");
    assert!(top_of(&rt, "Prefrontal refused: busy (busy)").is_some());
    rt.repeat_key(enter.clone());
    settle(&mut rt, 2);
    rt.repeat_key(enter.clone());
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "a held Return sent the answer again");
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 2, "a fresh Return didn't send");

    // The question field.
    let (mut rt, wire) = live(AskScene::Plain, vec![Err(busy()), Err(busy())]);
    let id = opened(&rt).unwrap();
    write(&mut rt, ASKED, "Why now?");
    press(&mut rt, Key::Text("q".into()));
    assert!(
        typing_in(&rt, QUESTION),
        "q didn't reach the question's field"
    );
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "Return didn't send the question");
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "");
    rt.repeat_key(enter.clone());
    settle(&mut rt, 2);
    rt.repeat_key(enter);
    settle(&mut rt, 2);
    assert_eq!(
        sent(&wire).len(),
        1,
        "a held Return sent the question again"
    );
    // Taken back to edit, the box has the keyboard and a fresh Return
    // sends it.
    let edit = rect_of(&rt, unsent::EDIT).unwrap();
    click_at(&mut rt, edit, 0.);
    settle(&mut rt, 2);
    assert!(
        typing_in(&rt, QUESTION),
        "the question taken back has no keyboard"
    );
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(
        sent(&wire).len(),
        2,
        "a fresh Return didn't send the question"
    );
}

/// What each field of the open form holds besides its words.
fn form_picks(rt: &Runtime<App>) -> Vec<answer::Entered> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.picks.clone(),
        _ => panic!("no ask is open"),
    }
}

/// Picks, by a press, an option of the open form's first choice question
/// that it doesn't start at. Returns the question's place in the form.
fn pick_another_option(rt: &mut Runtime<App>) -> usize {
    let (question, option) = match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => {
            let form = opened.taken.form.as_ref().expect("the ask is a form");
            form.questions
                .iter()
                .enumerate()
                .find_map(|(at, question)| {
                    let QuestionKind::Single(options) = &question.kind else {
                        return None;
                    };
                    let first = answer::first_entered(question);
                    let other = options.iter().position(|option| {
                        first
                            != answer::Entered::Choice(
                                Some(answer::Pick::Option(option.id.clone())),
                                String::new(),
                            )
                    })?;
                    Some((at, other))
                })
                .expect("a single choice with an option it doesn't start at")
        }
        _ => panic!("no ask is open"),
    };
    let choice = rect_of(rt, &format!("choice-{question}-{option}")).expect("the option is drawn");
    click_at(rt, choice, 0.);
    settle(rt, 2);
    question
}

/// Closes the ask's dialog, as a stray Escape or a press outside it does,
/// and opens the same ask again.
fn close_and_open_again(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(rt, 2);
    assert!(opened(rt).is_none(), "the dialog stayed open");
    let id = id.to_owned();
    rt.update(move |s, _| {
        assert!(
            open(
                s,
                crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                &id
            ),
            "the ask didn't open again"
        )
    });
    settle(rt, 3);
}

/// An ask closed by mistake opens again as the person left it: what they
/// picked in its form comes back, not the agent's recommendation.
#[test]
fn a_forms_picks_come_back_when_its_ask_is_closed_and_opened_again() {
    let (mut rt, wire) = live(AskScene::Form, Vec::new());
    let id = opened(&rt).unwrap();
    let start = form_picks(&rt);
    let question = pick_another_option(&mut rt);
    let left = form_picks(&rt);
    assert_ne!(left[question], start[question], "the press picked nothing");
    close_and_open_again(&mut rt, &id);
    assert_eq!(form_picks(&rt), left, "the pick didn't come back");
    assert!(sent(&wire).is_empty(), "keeping a pick sent something");
    // Picked back to where the form starts, nothing is kept for it.
    rt.update(|s, _| {
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
            opened.picks = start.clone();
        }
        send::keep_form(s, crate::state::FIRST);
    });
    let key = ask_key(&id, answer::kept_form::FIELD);
    assert!(
        rt.state.drafts.get(&key).is_none(),
        "an untouched form kept a record"
    );
}

/// The same after the app was closed: the picks are in the drafts file, and
/// a suggestion the person cleared from a field stays cleared.
#[test]
fn a_forms_picks_and_a_cleared_suggestion_survive_a_restart() {
    let folder = std::env::temp_dir().join(format!("alfonso-ask-form-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (mut rt, _wire) = live(AskScene::Form, Vec::new());
    let id = opened(&rt).unwrap();
    let config = folder.clone();
    rt.update(move |s, _| *s.drafts = DraftsFile::open(Some(&config)));
    let question = pick_another_option(&mut rt);
    // A text or number field that starts with the agent's suggestion.
    let (cleared, name) = match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened
            .taken
            .form
            .as_ref()
            .unwrap()
            .questions
            .iter()
            .enumerate()
            .find_map(|(at, question)| {
                let starts = answer::first_entered(question);
                let suggested = matches!(
                    starts,
                    answer::Entered::Text(ref text) | answer::Entered::Number(ref text)
                        if !text.is_empty()
                );
                suggested.then(|| (at, field_name(question).unwrap()))
            })
            .expect("a field that starts with a suggestion"),
        _ => panic!("no ask is open"),
    };
    let (ask, field) = (id.clone(), name.clone());
    rt.update(move |s, _| {
        super::edit_field(s, &ask, &field, |edit| edit.replace_text(""));
        super::keep_field(s, crate::state::FIRST, &ask, &field);
        send::typed(s, crate::state::FIRST, cleared);
    });
    let left = form_picks(&rt);
    // The drafts file is written a moment after the last change.
    settle(&mut rt, 90);
    let saved = std::fs::read_to_string(folder.join("drafts.json")).unwrap();
    assert!(
        saved.contains(&ask_key(&id, answer::kept_form::FIELD)),
        "the picks aren't in the drafts file"
    );

    // A new window, which has never had this ask open, reads that file.
    let (mut rt, wire) = live(AskScene::Form, Vec::new());
    let (config, ask) = (folder.clone(), id.clone());
    rt.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        s.panes.ask_dialog.drafts.clear();
        *s.drafts = DraftsFile::open(Some(&config));
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &ask
        ));
    });
    settle(&mut rt, 3);
    let again = form_picks(&rt);
    assert_eq!(again[question], left[question], "the pick didn't survive");
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, &name),
        "",
        "the cleared suggestion came back"
    );
    assert!(sent(&wire).is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A question the agent changed while the ask was closed starts afresh,
/// as it does when the agent changes it under an open dialog.
#[test]
fn a_question_changed_while_the_ask_was_closed_starts_at_its_recommendation() {
    let (mut rt, _wire) = live(AskScene::Form, Vec::new());
    let id = opened(&rt).unwrap();
    let question = pick_another_option(&mut rt);
    let ask = id.clone();
    rt.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        let held = s.model.asks.iter_mut().find(|held| held.id == ask).unwrap();
        held.form.as_mut().unwrap().questions[question].title = "Asked another way".into();
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &ask
        ));
    });
    settle(&mut rt, 3);
    let asked = match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => {
            opened.taken.form.as_ref().unwrap().questions[question].clone()
        }
        _ => panic!("no ask is open"),
    };
    assert_eq!(form_picks(&rt)[question], answer::first_entered(&asked));
}
