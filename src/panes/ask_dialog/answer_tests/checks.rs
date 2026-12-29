//! The dialog's sends when the press may not be the person's own: an
//! option's answer, Dismiss, an answer in the person's own words, a
//! question to the Fonso and a form's answers, and the answer and question
//! sent again after no answer came back. What asks the computer check, what
//! passes the input gate and when, what the test's wire sees go, and which
//! changes end a check still waiting. Each count is kept apart: the checks
//! asked, the presses the gate passed, and the requests that went.

use std::time::Duration;

use alfonso_core::gate::{EXPIRY, Press};
use alfonso_core::wire::Link;
use rune::accesskit::Action;
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::*;
use crate::screen_tests::{assert_same_look, let_pass, look_without};
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::WindowId;

mod dismissals;
mod versions;

const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";

/// The answer written in the person's own words, and the question to the
/// Fonso, each as the tests write it.
const WORDS: &str = "Ship it on Friday";
const ASKING: &str = "Which gate opens first?";
/// A question sent once with no answer back, and the words written in its
/// field after it left, which a retry must not send.
const FIRST: &str = "First?";
const NEXT: &str = "Next?";
/// The form's number field, and the value the tests give it.
const RETRY_WINDOW: &str = "form/retry_window";

/// The sends, as the tests press them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// The first option, readied by one press and sent by a second.
    Choice,
    /// Dismiss, readied by one press and sent by a second.
    Dismiss,
    /// The answer in the person's own words, [`WORDS`].
    OwnWords,
    /// The question to the Fonso, [`ASKING`].
    Question,
    /// The form's answers, its retry window at 45.
    Form,
    /// The answer [`WORDS`] sent again after no answer came back.
    AnswerAgain,
    /// The question [`FIRST`] sent again after no answer came back, with
    /// [`NEXT`] written in its field since.
    QuestionAgain,
}

use Act::{AnswerAgain, Choice, Dismiss, Form, OwnWords, Question, QuestionAgain};

const ACTS: [Act; 7] = [
    Choice,
    Dismiss,
    OwnWords,
    Question,
    Form,
    AnswerAgain,
    QuestionAgain,
];

impl Act {
    fn scene(self) -> AskScene {
        match self {
            Form => AskScene::Form,
            _ => AskScene::Plain,
        }
    }

    /// Whether a first press only readies it.
    fn readies(self) -> bool {
        matches!(self, Choice | Dismiss)
    }

    /// The control a pointer or a screen reader presses.
    fn control(self) -> String {
        match self {
            Choice => send::option_key(0),
            Dismiss => send::DISMISS.into(),
            OwnWords => format!("{OWN_WORDS}-send"),
            Question => format!("{QUESTION}-send"),
            Form => send::SEND_ANSWERS.into(),
            AnswerAgain => format!("retry-{ANSWER}"),
            QuestionAgain => unsent::SEND.into(),
        }
    }

    /// What the computer check shows.
    fn summary(self) -> &'static str {
        match self {
            Choice | OwnWords | AnswerAgain => "Send the selected answer",
            Dismiss => "Dismiss the selected question",
            Question | QuestionAgain => "Send a message about this question",
            Form => "Send the answers to this form",
        }
    }

    /// The field whose words or kept send it carries.
    fn field(self) -> Option<&'static str> {
        match self {
            OwnWords | AnswerAgain | Form => Some(ANSWER),
            Question | QuestionAgain => Some(ASKED),
            Choice | Dismiss => None,
        }
    }
}

/// The ways a press reaches a send.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// A click on its control.
    Pointer,
    /// The person's own key, down and up with the physical key behind it:
    /// a number key or d, Return in the field or on the kept send, or
    /// Cmd+Return in a form.
    PhysicalKey,
    /// The same key with no physical key behind it.
    LogicalKey,
    /// A screen reader's press on its control.
    Reader,
}

use How::{LogicalKey, PhysicalKey, Pointer, Reader};

impl How {
    /// Whether the person's own pointer or keyboard pressed: it sends at
    /// once.
    fn direct(self) -> bool {
        matches!(self, Pointer | PhysicalKey)
    }
}

/// What a test presses: `act` on ask `id`, whose first option is `label`.
struct Pressing {
    act: Act,
    id: String,
    label: String,
}

/// A live window on the sample's ask for `act`, listed on this computer,
/// with what `act` sends written, and for a send again, sent once with no
/// answer back. The connection is the recorder's, on epoch 8, so a check
/// asked here reaches no computer, and the wire takes every send. A
/// question's answer is held back, so that it shows on its way.
fn ready(act: Act) -> (Runtime<App>, Shared, Pressing) {
    let mut rt = window_of((1400., 900.));
    let (wire, pressing) = ready_in(&mut rt, act);
    (rt, wire, pressing)
}

fn ready_in(rt: &mut Runtime<App>, act: Act) -> (Shared, Pressing) {
    let replies = match act {
        AnswerAgain | QuestionAgain => vec![Err(lost()), Ok(None), Ok(None)],
        Question => Vec::new(),
        _ => vec![Ok(None); 3],
    };
    let wire = live_in(rt, act.scene(), replies, |_| {});
    let id = opened(rt).unwrap();
    connect(rt);
    match act {
        OwnWords => write(rt, ANSWER, WORDS),
        Question => write(rt, ASKED, ASKING),
        Form => write(rt, RETRY_WINDOW, "45"),
        AnswerAgain => {
            write(rt, ANSWER, WORDS);
            click(rt, &format!("{OWN_WORDS}-send"));
        }
        QuestionAgain => {
            write(rt, ASKED, FIRST);
            click(rt, &format!("{QUESTION}-send"));
            write(rt, ASKED, NEXT);
        }
        Choice | Dismiss => {}
    }
    settle(rt, 3);
    if matches!(act, AnswerAgain | QuestionAgain) {
        assert!(held(rt, act, &id), "{act:?}: no send was kept");
        assert!(rect_of(rt, &act.control()).is_some(), "{act:?}");
    }
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    recorder(rt).admitted.clear();
    let ask = rt.state.model.asks.iter().find(|ask| ask.id == id).unwrap();
    let label = ask.options.first().map(|option| option.label.clone());
    let label = label.unwrap_or_default();
    (wire, Pressing { act, id, label })
}

/// One window that the cases about one send use in turn, each starting as
/// in a new one ([`ready`]).
struct InTurn {
    act: Act,
    rt: Runtime<App>,
    /// The questions the window held before the first case put its own there.
    asks: Vec<alfonso_core::model::Ask>,
    /// What the window showed as the first case began; none before that.
    new: Option<Vec<String>>,
}

impl InTurn {
    fn new(act: Act) -> Self {
        let mut rt = window_of((1400., 900.));
        // A question on its way shows when it was asked. All cases ask theirs
        // in one minute, however long they take.
        let clock = std::rc::Rc::new(std::cell::Cell::new(rt.state.model.now));
        rt.update(|s, _| s.test_clock = Some(clock));
        let asks = rt.state.model.asks.clone();
        Self {
            act,
            rt,
            asks,
            new: None,
        }
    }

    /// The window for the case `what`. Everything the case before it did to
    /// the questions, their dialog and the check is dropped and made anew, as
    /// [`ready_in`] makes it, and the window must then show what it showed
    /// when it was new.
    fn ready(&mut self, what: &str) -> (&mut Runtime<App>, Shared, Pressing) {
        let rt = &mut self.rt;
        if self.new.is_some() {
            let asks = self.asks.clone();
            rt.update(|s, tx| {
                tx.blur();
                s.close_dialog(s.windows.first_id());
                *s.panes.ask_dialog = Default::default();
                *s.data.asks = Default::default();
                s.model.asks = asks;
                s.screen_reader = Default::default();
                // What the check that ended said, which goes by itself.
                *s.windows.first_mut().page_toast = None;
            });
            rt.pointer_move(-1., -1.);
            // Long enough that the next click is no second one of a pair.
            let_pass(rt, 1.);
        }
        let (wire, pressing) = ready_in(rt, self.act);
        // An option's name says which listing of the question it is from.
        let now = look_without(rt, "-for-");
        assert_same_look(&now, self.new.get_or_insert_with(|| now.clone()), what);
        (rt, wire, pressing)
    }
}

/// Whether the send that `act` repeats, about ask `id`, is still held.
fn held(rt: &Runtime<App>, act: Act, id: &str) -> bool {
    let state = &rt.state.panes.ask_dialog;
    match act {
        QuestionAgain => state.sent_questions.contains_key(id),
        _ => state.kept_send(id, ANSWER).is_some(),
    }
}

/// Gives the window the recorder's connection, on epoch 8: the recorder
/// and the app name the same connection, so a check asked over another
/// would end.
fn connect(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

fn asks(rt: &mut Runtime<App>) -> &mut Vec<Asked> {
    &mut recorder(rt).asks
}

/// Each check's words and whether its answer could stand for a later
/// action, as the connection was given them.
fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    asks(rt)
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

/// The kind of each press that passed the gate for a send since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer_check(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    asks(rt)[at].answer(outcome, now)
}

fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

fn declined() -> Outcome {
    Outcome::Declined {
        reason: "person".into(),
        retry_after_ms: None,
    }
}

/// The computer check takes the keyboard while it asks: the window stops
/// being active, and waits out the gate's dwell again once it is back.
fn away(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
}

fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
}

/// Draws frames until `done`, a quarter second apart, for at most ten
/// seconds of the window's clock.
fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..40 {
        if done(rt) {
            return;
        }
        rt.frame(0.25);
    }
    panic!("waited in vain for {what}");
}

/// A click on the control drawn as `key`, and the frames after.
fn click(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    crate::screen_tests::click(rt, rect);
    settle(rt, 3);
}

/// Two clicks on the control drawn as `key`, the second as far from the
/// first as the control, readied, reaches: no time passes between them, so
/// two clicks near one point would be a double click.
fn click_twice(rt: &mut Runtime<App>, key: &str) {
    let first = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click_at(rt, first, 0.);
    settle(rt, 2);
    let readied = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    let middle = first[0] + first[2] / 2.;
    let (left, right) = (readied[0] + 8., readied[0] + readied[2] - 8.);
    let far = if (left - middle).abs() > (right - middle).abs() {
        left
    } else {
        right
    };
    assert!((far - middle).abs() > 16., "no room for a second click");
    click_at(rt, readied, far - (readied[0] + readied[2] / 2.));
    settle(rt, 2);
}

/// A screen reader's press on the control drawn as `key`.
fn reader(rt: &mut Runtime<App>, key: &str) {
    assert!(
        rt.accessibility_action(key, Action::Click, None),
        "{key} took no press"
    );
    rt.frame(0.);
    settle(rt, 2);
}

/// The key `act` is sent with, with no physical key behind it.
fn logical(rt: &mut Runtime<App>, act: Act) {
    let event = match act {
        Choice => KeyEvent::from(Key::Text("1".into())),
        Dismiss => KeyEvent::from(Key::Text("d".into())),
        Form => KeyEvent {
            key: Key::Enter,
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        },
        _ => KeyEvent::from(Key::Enter),
    };
    rt.key(event);
    rt.frame(0.);
    settle(rt, 2);
}

/// Puts the keyboard where `act`'s key sends it: the dialog itself for an
/// option, Dismiss and a form, the field for the person's own words or a
/// question, and the kept send for a send again.
fn reach(rt: &mut Runtime<App>, act: Act) {
    let key = match act {
        AnswerAgain | QuestionAgain => act.control(),
        _ => SURFACE.to_owned(),
    };
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
    // Return on the dialog reaches the field for the person's own words,
    // and q the question's.
    match act {
        OwnWords => press(rt, Key::Enter),
        Question => press(rt, Key::Text("q".into())),
        _ => {}
    }
}

/// Presses `act` by `how`, and draws the frames after: twice for an option
/// and Dismiss, whose first press only readies them.
fn press_act(rt: &mut Runtime<App>, act: Act, how: How) {
    match how {
        Pointer if act.readies() => click_twice(rt, &act.control()),
        Pointer => click(rt, &act.control()),
        Reader => {
            for _ in 0..if act.readies() { 2 } else { 1 } {
                reader(rt, &act.control());
            }
        }
        PhysicalKey | LogicalKey => {
            reach(rt, act);
            for _ in 0..if act.readies() { 2 } else { 1 } {
                match (how, act) {
                    (LogicalKey, _) => logical(rt, act),
                    (_, Choice) => physical(rt, Key::Text("1".into())),
                    (_, Dismiss) => physical(rt, Key::Text("d".into())),
                    (_, Form) => physical_chord(rt),
                    _ => {
                        physical_return(rt);
                        settle(rt, 2);
                    }
                }
            }
        }
    }
}

/// Asks one check for `act` by a screen reader's press.
fn open_check(rt: &mut Runtime<App>, act: Act) {
    let before = asks(rt).len();
    press_act(rt, act, Reader);
    assert_eq!(asks(rt).len(), before + 1, "{act:?} asked no check");
    assert_eq!(summaries(rt)[before], (act.summary().to_owned(), false));
}

/// Whether a question of the person's shows on its way in the thread.
fn on_its_way(rt: &Runtime<App>) -> bool {
    super::super::tick_tests::on_its_way(rt)
}

/// Whether the dialog shows a send on its way.
fn sending(rt: &Runtime<App>) -> bool {
    matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.exchange.sending)
}

/// How many requests the wire took before the press: one for a send
/// again, the send it repeats.
fn before(act: Act) -> usize {
    usize::from(matches!(act, AnswerAgain | QuestionAgain))
}

/// Asserts that nothing was put to the gate, passed it, or went since the
/// window was readied, and that nothing shows on its way.
fn assert_nothing_sent(rt: &mut Runtime<App>, wire: &Shared, pressing: &Pressing, case: &str) {
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(crate::gate::take_authorized(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
    let went = wire.borrow().sent.len();
    assert_eq!(went, before(pressing.act), "{case}: {:?}", sent(wire));
    assert!(!sending(rt), "{case}: shown on its way");
    assert!(!on_its_way(rt), "{case}: a question shows on its way");
}

/// Asserts [`assert_nothing_sent`], and that what `act` sends still stands
/// as it was pressed: the words in their field and a kept send kept, the
/// field's next question beside it.
fn assert_nothing_went(rt: &mut Runtime<App>, wire: &Shared, pressing: &Pressing, case: &str) {
    assert_nothing_sent(rt, wire, pressing, case);
    let id = pressing.id.as_str();
    let state = &rt.state.panes.ask_dialog;
    match pressing.act {
        OwnWords => assert_eq!(state.written(id, ANSWER), WORDS, "{case}"),
        Question => assert_eq!(state.written(id, ASKED), ASKING, "{case}"),
        Form => assert_eq!(state.written(id, RETRY_WINDOW), "45", "{case}"),
        AnswerAgain => assert!(held(rt, pressing.act, id), "{case}"),
        QuestionAgain => {
            assert!(held(rt, pressing.act, id), "{case}");
            assert_eq!(state.written(id, ASKED), NEXT, "{case}");
        }
        Choice | Dismiss => {}
    }
}

/// Asserts that `act` passed the gate once as `press`, with exactly the
/// operation the press reviewed, and went once, with exactly the request
/// it was pressed for; and that nothing went again on its own after.
fn assert_went(
    rt: &mut Runtime<App>,
    wire: &Shared,
    pressing: &Pressing,
    press: Press,
    case: &str,
) {
    let (id, act) = (pressing.id.as_str(), pressing.act);
    let requests = sent(wire);
    assert_eq!(requests.len(), before(act) + 1, "{case}: {requests:?}");
    let request = requests.last().unwrap().clone();
    let (operation, expected) = match act {
        Choice => {
            let label = &pressing.label;
            let at = request["answeredAt"].as_i64().expect("a time");
            (
                answer::answering(id, label),
                asks::checked_answer_params(
                    id,
                    label,
                    rt.state.data.asks.pending.rows[id].revision,
                    at,
                ),
            )
        }
        Dismiss => {
            let at = request["at"].as_i64().expect("a time");
            (
                answer::dismissing(id),
                asks::checked_dismiss_params(id, rt.state.data.asks.pending.rows[id].revision, at),
            )
        }
        OwnWords => {
            let at = request["answeredAt"].as_i64().expect("a time");
            (
                answer::answering(id, WORDS),
                asks::checked_answer_params(
                    id,
                    WORDS,
                    rt.state.data.asks.pending.rows[id].revision,
                    at,
                ),
            )
        }
        Question => {
            let at = request["atMs"].as_i64().expect("a time");
            (
                answer::asking(id, ASKING),
                asks::clarify_params(id, ASKING, at),
            )
        }
        Form => {
            let at = request["answeredAt"].as_i64().expect("a time");
            let answers = serde_json::json!({
                "route": "project", "platforms": ["ios", "mac"], "codename": "Harbor",
                "notes": "", "retry_window": 45, "rollout": 0.5
            });
            let answers = answers.as_object().unwrap();
            (
                answer::answering_form(id, answers),
                asks::form_params(id, answers, 1, at),
            )
        }
        // A send again is the kept request, byte for byte.
        AnswerAgain => (answer::answering(id, WORDS), requests[0].clone()),
        QuestionAgain => (answer::asking(id, FIRST), requests[0].clone()),
    };
    assert_eq!(request, expected, "{case}");
    assert_eq!(crate::gate::take_authorized(), [operation], "{case}");
    assert_eq!(admitted(rt), [press], "{case}");
    if act == QuestionAgain {
        assert_eq!(
            rt.state.panes.ask_dialog.written(id, ASKED),
            NEXT,
            "{case}: the send again took the next question"
        );
    }
    settle(rt, 10);
    assert_eq!(
        sent(wire).len(),
        before(act) + 1,
        "{case}: went again on its own"
    );
}

/// The key that sends `act`, held down so that it repeats: from the
/// person's own keyboard when `physical`, else with no physical key behind
/// it.
fn repeat(rt: &mut Runtime<App>, act: Act, physical: bool) {
    let (event, code, base) = match act {
        Choice => (
            KeyEvent::from(Key::Text("1".into())),
            PhysicalKeyCode::Digit1,
            Some('1'),
        ),
        Dismiss => (
            KeyEvent::from(Key::Text("d".into())),
            PhysicalKeyCode::KeyD,
            Some('d'),
        ),
        Form => (
            KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    cmd: true,
                    ..Mods::default()
                },
            },
            PhysicalKeyCode::Enter,
            None,
        ),
        _ => (KeyEvent::from(Key::Enter), PhysicalKeyCode::Enter, None),
    };
    if physical {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: event.mods,
                text: None,
                consumed_mods: Mods::default(),
                pressed: true,
                repeat: true,
            },
            event,
            base,
        );
    } else {
        rt.repeat_key(event);
    }
    rt.frame(0.);
    settle(rt, 2);
}

// A click, and the person's own number key, d, Return or Cmd+Return, send
// at once, through the gate once, asking nothing, and a question shows on
// its way at once. A screen reader's press, and the same keys with no
// physical key behind them, ask one computer check first, which no answer
// may stand for later: until it is confirmed nothing is put to the gate,
// nothing goes, the words stay in their field, a kept send stays kept and
// nothing shows on its way. Once confirmed, while the check had the
// keyboard, the send waits out the gate's dwell in the window back in
// front, then passes the gate once as a screen reader's press and goes
// once, exactly as pressed: a send again goes as the request kept, byte for
// byte, and leaves the question written since in its field.
#[test]
fn each_send_by_each_kind_of_press_asks_once_or_sends_at_once() {
    for act in ACTS {
        let mut window = InTurn::new(act);
        // The presses that may not be the person's own come first: they
        // are the ones a press handler that skips the check gets wrong.
        for how in [LogicalKey, Reader, Pointer, PhysicalKey] {
            let case = format!("{act:?} by {how:?}");
            let (rt, wire, pressing) = window.ready(&case);
            press_act(rt, act, how);
            if how.direct() {
                assert_eq!(summaries(rt), [], "{case} asked");
                if act == Question {
                    assert!(on_its_way(rt), "{case}: the question isn't on its way");
                }
                assert_went(rt, &wire, &pressing, Press::Direct, &case);
            } else {
                assert_eq!(summaries(rt), [(act.summary().to_owned(), false)], "{case}");
                settle(rt, 4);
                let waiting = format!("{case} before");
                assert_nothing_went(rt, &wire, &pressing, &waiting);
                assert_eq!(opened(rt), Some(pressing.id.clone()), "{waiting}");
                away(rt);
                assert!(answer_check(rt, 0, confirmed()), "{case}: ended");
                back(rt);
                rt.frame(0.);
                let dwell = format!("{case} in the dwell");
                assert_nothing_went(rt, &wire, &pressing, &dwell);
                until(rt, "the send after the dwell", |_| {
                    wire.borrow().sent.len() > before(act)
                });
                assert_went(rt, &wire, &pressing, Press::Assistive, &case);
            }
            assert_eq!(summaries(rt).len(), usize::from(!how.direct()), "{case}");
            assert_eq!(spoken(rt), [], "{case}");
        }
    }
}

#[test]
fn a_second_assistive_press_neither_replaces_the_pending_answer_nor_sends_twice() {
    for next in [Question, Dismiss] {
        let (mut rt, wire, pressing) = ready(Question);
        open_check(&mut rt, Question);
        press_act(&mut rt, next, Reader);
        settle(&mut rt, 3);
        assert_eq!(summaries(&mut rt), [(Question.summary().to_owned(), false)]);
        assert_eq!(
            spoken(&mut rt),
            [(
                first(&rt),
                alfonso_core::panes::computer_check::ALREADY_OPEN
            )]
        );
        assert_nothing_went(&mut rt, &wire, &pressing, "second activation");
        assert!(answer_check(&mut rt, 0, confirmed()));
        until(&mut rt, "the original question", |_| {
            wire.borrow().sent.len() == 1
        });
        assert_went(
            &mut rt,
            &wire,
            &pressing,
            Press::Assistive,
            "first activation",
        );
        assert_eq!(asks(&mut rt).len(), 1);
    }
}

// A held key's repeat, physical or not, and any press in a window that
// hasn't settled or that a script drives, asks nothing and sends nothing.
#[test]
fn a_repeat_an_unsettled_or_a_scripted_window_asks_and_sends_nothing() {
    for act in ACTS {
        let mut window = InTurn::new(act);
        for case in [
            "physical repeat",
            "logical repeat",
            "unsettled reader",
            "unsettled pointer",
            "scripted reader",
            "scripted key",
        ] {
            let label = format!("{act:?}, {case}");
            let (rt, wire, pressing) = window.ready(&label);
            if case.ends_with("repeat") {
                reach(rt, act);
                if act.readies() {
                    // Readied by a press of its own, so that only the
                    // repeat could send.
                    match act {
                        Choice => physical(rt, Key::Text("1".into())),
                        _ => physical(rt, Key::Text("d".into())),
                    }
                }
                repeat(rt, act, case == "physical repeat");
            } else {
                rt.update(move |s, _| {
                    if case.starts_with("unsettled") {
                        *s.windows.first_mut().gate = Gate::default();
                    } else {
                        s.windows.first_mut().gate.look_only();
                    }
                });
                match case {
                    "unsettled reader" | "scripted reader" => press_act(rt, act, Reader),
                    "unsettled pointer" => press_act(rt, act, Pointer),
                    _ => press_act(rt, act, LogicalKey),
                }
            }
            settle(rt, 4);
            assert_eq!(summaries(rt), [], "{label} asked");
            assert_nothing_went(rt, &wire, &pressing, &label);
            assert_eq!(spoken(rt), [], "{label}");
        }
    }
}

// A check that is declined, whose answer is lost or comes too late to be
// used, that the person's own press on the same send ends, or that
// closing the dialog, opening the same question again or leaving the page
// ends, passes nothing at the gate and sends nothing, and takes no late
// answer: the words stay in their field, nothing shows on its way, and a
// kept send stays kept. After any of these but the direct press, which
// sends once itself, a fresh press asks again and sends once.
#[test]
fn an_ended_check_sends_nothing_and_a_fresh_press_sends_once() {
    for act in ACTS {
        let mut window = InTurn::new(act);
        for case in [
            "declined",
            "lost",
            "expired",
            "direct press",
            "closed",
            "the same question opened again",
            "another page",
        ] {
            let label = format!("{act:?}, {case}");
            let (rt, wire, pressing) = window.ready(&label);
            open_check(rt, act);
            let mut said = Vec::new();
            match case {
                "declined" => {
                    assert!(answer_check(rt, 0, declined()), "{label}");
                    rt.frame(0.);
                    said.push((first(rt), CANCELLED));
                }
                "lost" => {
                    asks(rt)[0].lose();
                    rt.frame(0.);
                    said.push((first(rt), UNAVAILABLE));
                }
                "expired" => {
                    // An answer that reached the app longer ago than the
                    // gate lets a confirmation stand.
                    let now = crate::gate::now(&rt.state);
                    let at = now - EXPIRY - Duration::from_secs(1);
                    assert!(asks(rt)[0].answer(confirmed(), at), "{label}");
                    rt.frame(0.);
                    said.push((first(rt), UNAVAILABLE));
                }
                "direct press" => press_act(rt, act, Pointer),
                "closed" => {
                    rt.update(|s, _| s.close_dialog(s.windows.first_id()));
                    settle(rt, 3);
                }
                "the same question opened again" => {
                    let again = pressing.id.clone();
                    rt.update(move |s, _| {
                        s.close_dialog(s.windows.first_id());
                        super::super::open(
                            s,
                            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                            &again,
                        );
                    });
                    settle(rt, 3);
                    // A form opened again is read again before it is sent.
                    if matches!(act, Form) {
                        crate::screen_tests::read_form(rt);
                    }
                }
                _ => {
                    rt.update(|s, _| s.show_view_keyed(crate::views::SETTINGS_PLACE));
                    settle(rt, 3);
                }
            }
            assert!(asks(rt)[0].closed(), "{label}: the check still waits");
            if !matches!(case, "declined" | "lost" | "expired") {
                assert!(
                    !answer_check(rt, 0, confirmed()),
                    "{label}: the window still took the answer"
                );
            }
            settle(rt, 4);
            assert_eq!(spoken(rt), said, "{label}");
            if case == "direct press" {
                assert_went(rt, &wire, &pressing, Press::Direct, &label);
                continue;
            }
            assert_nothing_went(rt, &wire, &pressing, &label);
            if matches!(case, "closed" | "another page") {
                continue;
            }
            open_check(rt, act);
            assert!(answer_check(rt, 1, confirmed()), "{label}: the fresh check");
            rt.frame(0.);
            until(rt, "the fresh send", |_| {
                wire.borrow().sent.len() > before(act)
            });
            assert_went(rt, &wire, &pressing, Press::Assistive, &label);
        }
    }
}

/// Every row this computer lists now.
fn rows(s: &App) -> Vec<Pending> {
    s.data.asks.pending.rows.values().cloned().collect()
}

/// Lists again what this computer lists, with question `id`'s row changed
/// by `change`.
fn change_row(s: &mut App, id: &str, change: impl Fn(&mut Pending)) {
    let rows = rows(s)
        .into_iter()
        .map(|mut row| {
            if row.ask.id == id {
                change(&mut row);
            }
            row
        })
        .collect();
    s.data.asks.apply(Update::All { rows, at: None });
}

/// Changes question `id` as this computer lists it, and as the window
/// holds it, in place.
fn change_ask(s: &mut App, id: &str, change: impl Fn(&mut alfonso_core::model::Ask)) {
    change_row(s, id, |row| change(&mut row.ask));
    if let Some(held) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
        change(held);
    }
}

/// The question's row as its computer lists it again under the same id
/// and revision, asking something else: its first option, or its form's
/// first question, put another way.
fn ask_otherwise(row: &mut Pending) {
    if let Some(option) = row.ask.options.first_mut() {
        option.label.push_str(" instead");
    } else if let Some(question) = row
        .ask
        .form
        .as_mut()
        .and_then(|form| form.questions.first_mut())
    {
        question.title.push_str(" instead");
    }
}

/// A reply from the Fonso added to question `id`'s thread, as its computer
/// lists it and as the window holds it: nothing the question asks changes.
fn reply_in_thread(s: &mut App, id: &str) {
    let entry = reply(s.model.now);
    change_row(s, id, |row| row.ask.thread.push(entry.clone()));
    if let Some(held) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
        held.thread.push(entry);
    }
}

/// A reply from the Fonso at `at_ms`.
fn reply(at_ms: i64) -> ThreadEntry {
    ThreadEntry {
        who: "agent".into(),
        text: "Looking into it now.".into(),
        at_ms,
        attachments: Vec::new(),
        delivered_ms: None,
    }
}

/// Gives field `field` of ask `id` the words `text` from outside the
/// window's own editors, as another window's edit reaches it.
fn edit_elsewhere(s: &mut App, id: &str, field: &str, text: &str) {
    let mut draft = s
        .panes
        .ask_dialog
        .composer(id, field)
        .cloned()
        .unwrap_or_default();
    draft.text = text.to_owned();
    super::super::set_field(s, id, field, draft);
}

/// Picks another option of the open form's first single choice that has
/// one picked, and then the one it had again.
fn pick_and_pick_back(s: &mut App) {
    let which = s.windows.first_id();
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        panic!("no ask is open");
    };
    let form = opened.taken.form.as_ref().expect("the ask is a form");
    let (question, other, original) = form
        .questions
        .iter()
        .enumerate()
        .find_map(|(at, question)| {
            let QuestionKind::Single(options) = &question.kind else {
                return None;
            };
            let answer::Entered::Choice(Some(answer::Pick::Option(picked)), _) =
                opened.picks.get(at)?
            else {
                return None;
            };
            let original = options.iter().position(|option| option.id == *picked)?;
            let other = options.iter().position(|option| option.id != *picked)?;
            Some((at, other, original))
        })
        .expect("a single choice with an option picked");
    super::super::send::choose(s, which, question, other);
    super::super::send::choose(s, which, question, original);
}

/// The changes [`a_change_to_what_was_pressed_ends_its_check`] makes, and
/// whether each leaves a check on `act` to finish.
fn change(rt: &mut Runtime<App>, pressing: &Pressing, case: &'static str) {
    let (id, act) = (pressing.id.clone(), pressing.act);
    if case == "the caret moved" {
        reach(rt, act);
        press(rt, Key::Left);
        press(rt, Key::Right);
        return;
    }
    if case == "typed and undone" {
        let field = act.field().unwrap();
        let was = rt.state.panes.ask_dialog.written(&id, field);
        reach(rt, act);
        // A caret move ends the run of typing that wrote the words, so the
        // undo takes back only what follows. The edit and its undo come in
        // one frame.
        press(rt, Key::Left);
        press(rt, Key::Right);
        rt.key(KeyEvent::from(Key::Text(" now".into())));
        rt.key(KeyEvent {
            key: Key::Command('z'),
            mods: Mods::default(),
        });
        settle(rt, 3);
        let now = rt.state.panes.ask_dialog.written(&id, field);
        assert_eq!(now, was, "{act:?}: the undo didn't put the words back");
        return;
    }
    rt.update(move |s, _| match case {
        "asked again under the same id" => change_ask(s, &id, |ask| ask.at += 60_000),
        "a new revision" => change_row(s, &id, |row| row.revision += 1),
        "listed again asking otherwise" => change_row(s, &id, ask_otherwise),
        "the agent's edit with the same revision" => {
            change_row(s, &id, ask_otherwise);
            let row = s.data.asks.pending.rows[&id].ask.clone();
            if let Some(held) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
                held.options = row.options;
                held.form = row.form;
            }
        }
        "another Fonso" => change_ask(s, &id, |ask| ask.agent.push_str("-other")),
        "left the list" => {
            let rows = rows(s).into_iter().filter(|row| row.ask.id != id).collect();
            s.data.asks.apply(Update::All { rows, at: None });
        }
        "the form revised" => change_ask(s, &id, |ask| {
            if let Some(form) = &mut ask.form {
                form.revision += 1;
            }
        }),
        "words edited elsewhere" => {
            let field = match act {
                Form => RETRY_WINDOW,
                _ => act.field().unwrap(),
            };
            edit_elsewhere(s, &id, field, "Something else");
        }
        "words edited and put back" => {
            let field = match act {
                Form => RETRY_WINDOW,
                _ => act.field().unwrap(),
            };
            let was = s.panes.ask_dialog.written(&id, field);
            edit_elsewhere(s, &id, field, "Something else");
            edit_elsewhere(s, &id, field, &was);
        }
        "a pick changed and changed back" => pick_and_pick_back(s),
        "the same list again" => change_row(s, &id, |_| {}),
        "a reply in the thread" => reply_in_thread(s, &id),
        "another question listed" => {
            let mut rows = rows(s);
            let mut other = rows.iter().find(|row| row.ask.id == id).unwrap().clone();
            other.ask.id.push_str("-other");
            rows.push(other);
            s.data.asks.apply(Update::All { rows, at: None });
        }
        "another question's words" => {
            edit_elsewhere(s, &format!("{id}-other"), ANSWER, "Unrelated words");
            edit_elsewhere(s, &format!("{id}-other"), ASKED, "Unrelated words");
        }
        _ => unreachable!("{case}"),
    });
}

/// Whether `case` can be made for `act`, and whether it leaves a check on
/// it to finish: none touches what goes, or only a field whose words a
/// send again doesn't carry.
fn applies(act: Act, case: &str) -> Option<bool> {
    let words = matches!(
        act,
        OwnWords | Question | Form | AnswerAgain | QuestionAgain
    );
    match case {
        "words edited elsewhere" => matches!(act, OwnWords | Question | Form).then_some(false),
        "typed and undone" => matches!(act, OwnWords | Question).then_some(false),
        "words edited and put back" => words.then_some(matches!(act, AnswerAgain | QuestionAgain)),
        "a pick changed and changed back" | "the form revised" => (act == Form).then_some(false),
        "the caret moved"
        | "the same list again"
        | "a reply in the thread"
        | "another question listed"
        | "another question's words" => Some(true),
        _ => Some(false),
    }
}

const CHANGES: [&str; 16] = [
    "asked again under the same id",
    "a new revision",
    "listed again asking otherwise",
    "the agent's edit with the same revision",
    "another Fonso",
    "left the list",
    "the form revised",
    "words edited elsewhere",
    "words edited and put back",
    "typed and undone",
    "a pick changed and changed back",
    "the caret moved",
    "the same list again",
    "a reply in the thread",
    "another question listed",
    "another question's words",
];

/// Opens a check on the send of `window`, makes `case`, before the check's
/// answer or, `after` it, while the send waits out the gate's dwell, and
/// sees the check end silently or send once.
fn change_during_a_check(window: &mut InTurn, case: &'static str, after: bool) {
    let act = window.act;
    let Some(holds) = applies(act, case) else {
        return;
    };
    let label = format!("{act:?}, {case}, after the answer: {after}");
    let (rt, wire, pressing) = window.ready(&label);
    open_check(rt, act);
    if after {
        away(rt);
        assert!(answer_check(rt, 0, confirmed()), "{label}");
        back(rt);
        rt.frame(0.);
    }
    change(rt, &pressing, case);
    rt.frame(0.);
    if !after {
        assert_eq!(
            asks(rt)[0].cancelled(),
            !holds,
            "{label}: whether the check ended"
        );
        assert_eq!(answer_check(rt, 0, confirmed()), holds, "{label}");
        rt.frame(0.);
    }
    settle(rt, 2);
    if holds {
        until(rt, "the send", |_| wire.borrow().sent.len() > before(act));
        assert_went(rt, &wire, &pressing, Press::Assistive, &label);
    } else {
        for _ in 0..12 {
            rt.frame(0.25);
        }
        assert_nothing_sent(rt, &wire, &pressing, &label);
    }
    assert_eq!(spoken(rt), [], "{label}");
}

// A check on any send ends, silently and sending nothing, when the
// question is asked again or changed under the same id, with a new
// revision or without one, passes to another Fonso, or leaves the list; when a form is revised, or a pick of it
// changes, even back again; and when the words that go are edited, from
// another window too, even back to the words pressed, by an undo too. A
// reply in the question's thread leaves it to finish. The same list read
// again, another question listed or written in, and the caret moving leave
// it to finish, and so does an edit of the field beside a send again,
// which goes as it was kept. Before the check's answer:
#[test]
fn a_change_to_what_was_pressed_ends_its_check() {
    for act in ACTS {
        let mut window = InTurn::new(act);
        for case in CHANGES {
            change_during_a_check(&mut window, case, false);
        }
    }
}

// ... and after it, while the send waits out the gate's dwell.
#[test]
fn a_change_to_what_was_pressed_ends_its_check_after_the_answer() {
    for act in ACTS {
        let mut window = InTurn::new(act);
        for case in CHANGES {
            change_during_a_check(&mut window, case, true);
        }
    }
}

// Changes from the connection that a single poll takes together, the
// first changing the question or the link it is read over and the next
// putting it back, still end a check: each change is looked at as it
// reaches the app's data, before the model catches up, and a question
// asked otherwise and then as before is listed in a new edition. The same
// list again, and a reply in the thread, taken the same way, leave it to
// finish.
#[test]
fn a_question_changed_and_put_back_in_one_batch_of_arrivals_ends_a_check() {
    let holding = ["the same list again", "a reply in the thread"];
    for act in ACTS {
        let mut window = InTurn::new(act);
        for case in [
            "asked again and put back",
            "asked otherwise and put back",
            "left the list and came back",
            "parked mark changed and put back",
            "link lost and back",
        ]
        .into_iter()
        .chain(holding)
        {
            let label = format!("{act:?}, {case}");
            let (rt, wire, pressing) = window.ready(&label);
            open_check(rt, act);
            let changed = pressing.id.clone();
            rt.update(move |s, _| {
                let held = rows(s);
                let list = |s: &mut App, rows: Vec<Pending>| {
                    s.data.asks.apply(Update::All { rows, at: None });
                    s.screen_reader.arrived(&s.data, &s.model);
                };
                let with = |change: &dyn Fn(&mut Pending)| {
                    let mut rows = held.clone();
                    rows.iter_mut()
                        .filter(|row| row.ask.id == changed)
                        .for_each(change);
                    rows
                };
                match case {
                    "asked again and put back" => list(
                        s,
                        with(&|row| {
                            row.ask.at += 60_000;
                            row.revision = 2;
                        }),
                    ),
                    "asked otherwise and put back" => list(s, with(&ask_otherwise)),
                    "a reply in the thread" => {
                        let entry = reply(s.model.now);
                        list(s, with(&|row| row.ask.thread.push(entry.clone())));
                    }
                    "left the list and came back" => {
                        let rows = held.iter().filter(|row| row.ask.id != changed);
                        list(s, rows.cloned().collect());
                    }
                    "parked mark changed and put back" => list(
                        s,
                        with(&|row| {
                            row.ask.kept = match row.ask.kept {
                                Some(_) => None,
                                None => Some(alfonso_core::model::KeptForLater {
                                    note: None,
                                    at: None,
                                }),
                            };
                        }),
                    ),
                    "link lost and back" => {
                        *s.data.link = Link::Connecting;
                        s.screen_reader.arrived(&s.data, &s.model);
                        *s.data.link = Link::Connected {
                            modules: 2,
                            ready: 2,
                        };
                    }
                    _ => {}
                }
                list(s, held);
            });
            rt.frame(0.);
            let holds = holding.contains(&case);
            assert_eq!(
                asks(rt)[0].cancelled(),
                !holds,
                "{label}: whether the check ended"
            );
            assert_eq!(answer_check(rt, 0, confirmed()), holds, "{label}");
            rt.frame(0.);
            settle(rt, 4);
            if holds {
                until(rt, "the send", |_| wire.borrow().sent.len() > before(act));
                assert_went(rt, &wire, &pressing, Press::Assistive, &label);
            } else {
                assert_nothing_went(rt, &wire, &pressing, &label);
            }
            assert_eq!(spoken(rt), [], "{label}");
        }
    }
}

/// What the test's wire saw go with photos: each send's photos, by name,
/// and its request.
type Carried = Rc<RefCell<Vec<(Vec<String>, Value)>>>;

/// A window as [`ready`] makes one for `act`, its ask taking photos with
/// its answers and questions, and a wire that notes each send's photos and
/// holds its answer back.
fn with_photos(act: Act) -> (Runtime<App>, Pressing, Carried) {
    let (mut rt, _) = live_with((1400., 900.), act.scene(), vec![], |s| {
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("the scene opened no ask");
        };
        let id = opened.id.clone();
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        ask.answer_photos = true;
        // Opened again, so that the dialog takes the ask as it is now.
        super::super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    });
    let id = opened(&rt).unwrap();
    connect(&mut rt);
    let carried = Carried::default();
    let wire = carried.clone();
    rt.update(move |s, _| {
        s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
            let names = send.files.iter().map(|file| file.name.clone()).collect();
            wire.borrow_mut().push((names, send.params.clone()));
            None
        }));
    });
    match act {
        OwnWords => write(&mut rt, ANSWER, WORDS),
        Question => write(&mut rt, ASKED, ASKING),
        _ => unreachable!("{act:?}"),
    }
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    let label = String::new();
    (rt, Pressing { act, id, label }, carried)
}

/// Starts preparing photo `name` for field `field` of ask `id`, which
/// stays being prepared until the returned sender is used or dropped, and
/// then is ready, or with `fails` can't be read.
fn hold_photo(
    rt: &mut Runtime<App>,
    id: &str,
    field: &'static str,
    (name, fails): (&'static str, bool),
) -> std::sync::mpsc::Sender<()> {
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let ask = id.to_owned();
    rt.update(move |s, _| {
        super::super::photos::prepare(s, crate::state::FIRST, &ask, field, vec![()], move |_| {
            wait.recv_timeout(Duration::from_secs(15))
                .map_err(|error| error.to_string())?;
            if fails {
                return Err(format!("{name} could not be read"));
            }
            rules::photos::stage(name, alfonso_core::attachments::sample_png(24, 24))
        });
    });
    settle(rt, 2);
    assert!(super::super::photos::preparing(&rt.state, id, field));
    release
}

/// Waits until no photo of ask `id` is being prepared any more.
fn prepared(rt: &mut Runtime<App>, id: &str) {
    let start = std::time::Instant::now();
    let preparing = |s: &App| {
        [ANSWER, ASKED]
            .iter()
            .any(|field| super::super::photos::preparing(s, id, field))
    };
    while preparing(&rt.state) && start.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(0.);
    }
    assert!(!preparing(&rt.state), "the photo never got ready");
    settle(rt, 3);
}

/// Prepares photo `name` for field `field` of ask `id`, and waits until it
/// is ready.
fn stage(rt: &mut Runtime<App>, id: &str, field: &'static str, name: &'static str) {
    hold_photo(rt, id, field, (name, false)).send(()).unwrap();
    prepared(rt, id);
}

/// Confirms check `at`, with the window in front all along, and waits for
/// the send.
fn confirm_and_send(rt: &mut Runtime<App>, at: usize, carried: &Carried, case: &str) {
    assert!(answer_check(rt, at, confirmed()), "{case}: the check ended");
    rt.frame(0.);
    until(rt, "the send", |_| !carried.borrow().is_empty());
    settle(rt, 3);
}

// A question with a quote and a photo, pressed by a screen reader, asks
// the check and goes once it is confirmed, carrying the photo and the
// quote exactly as pressed, and the question shows in the thread only
// then.
#[test]
fn a_question_with_a_quote_and_a_photo_goes_once_its_check_is_confirmed() {
    let (mut rt, pressing, carried) = with_photos(Question);
    let id = pressing.id.clone();
    let quoted = id.clone();
    rt.update(move |s, _| {
        let draft = super::super::field_editor(s, crate::state::FIRST, &quoted, ASKED);
        draft.after.replace_text("About the map:");
        assert!(draft.add("The north gate closes."));
        draft.after.insert("Can we mark that?");
        super::super::publish_field(s, crate::state::FIRST, &quoted, ASKED);
    });
    settle(&mut rt, 2);
    stage(&mut rt, &id, ASKED, "route.png");
    let text = "About the map:\n\n> The north gate closes.\n\nCan we mark that?";
    open_check(&mut rt, Question);
    settle(&mut rt, 4);
    assert!(carried.borrow().is_empty());
    assert_eq!(crate::gate::take_authorized(), []);
    assert!(!on_its_way(&rt), "the question shows before its check");
    let draft = rt.state.panes.ask_dialog.composer(&id, ASKED).unwrap();
    assert_eq!(draft.quotes.len(), 1, "the quote left its field");
    confirm_and_send(&mut rt, 0, &carried, "quoted");
    let carried = carried.borrow();
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].0, ["route.png"]);
    assert_eq!(carried[0].1["requestText"], text);
    assert_eq!(crate::gate::take_authorized(), [answer::asking(&id, text)]);
    assert!(
        on_its_way(&rt),
        "the question isn't on its way once it went"
    );
}

// A send pressed while a photo it would carry is still being prepared
// asks no check, and nothing goes: the dialog says it waits for the
// photo, as for a click. Once the photo is ready, a fresh press asks the
// check and goes with it.
#[test]
fn a_photo_still_being_prepared_holds_a_send_back_before_any_check() {
    for act in [OwnWords, Question] {
        let (mut rt, pressing, carried) = with_photos(act);
        let id = pressing.id.clone();
        let field = act.field().unwrap();
        let release = hold_photo(&mut rt, &id, field, ("later.png", false));
        press_act(&mut rt, act, Reader);
        settle(&mut rt, 4);
        assert_eq!(summaries(&mut rt), [], "{act:?} asked while preparing");
        assert!(carried.borrow().is_empty(), "{act:?}");
        assert_eq!(crate::gate::take_attempted(), [], "{act:?}");
        release.send(()).unwrap();
        prepared(&mut rt, &id);
        open_check(&mut rt, act);
        confirm_and_send(&mut rt, 0, &carried, &format!("{act:?}"));
        assert_eq!(carried.borrow()[0].0, ["later.png"], "{act:?}");
    }
}

// A photo starting to be prepared for the send a check waits on ends the
// check at once, even if the photo then can't be read, and so does one
// removed from it: nothing goes, and the words stay. A photo for the
// other box leaves it to finish. Where the check ended, a fresh press
// asks again and goes with the photos as they stand then.
#[test]
fn a_photo_added_or_removed_while_a_check_waits_ends_it() {
    for act in [OwnWords, Question] {
        for case in [
            "a photo prepared",
            "a photo that can't be read",
            "a photo removed",
            "a photo for the other box",
        ] {
            let label = format!("{act:?}, {case}");
            let (mut rt, pressing, carried) = with_photos(act);
            let id = pressing.id.clone();
            let field = act.field().unwrap();
            if case == "a photo removed" {
                stage(&mut rt, &id, field, "first.png");
            }
            open_check(&mut rt, act);
            let mut photos: Vec<&str> = Vec::new();
            match case {
                "a photo prepared" => {
                    stage(&mut rt, &id, field, "added.png");
                    photos.push("added.png");
                }
                "a photo that can't be read" => {
                    let release = hold_photo(&mut rt, &id, field, ("bad.png", true));
                    assert!(asks(&mut rt)[0].cancelled(), "{label}: before it failed");
                    release.send(()).unwrap();
                    prepared(&mut rt, &id);
                }
                "a photo removed" => {
                    let removed = id.clone();
                    rt.update(move |s, _| {
                        super::super::photos::remove(s, crate::state::FIRST, &removed, field, 0)
                    });
                    settle(&mut rt, 2);
                }
                _ => {
                    let other = if field == ANSWER { ASKED } else { ANSWER };
                    stage(&mut rt, &id, other, "beside.png");
                }
            }
            rt.frame(0.);
            let holds = case == "a photo for the other box";
            assert_eq!(asks(&mut rt)[0].cancelled(), !holds, "{label}");
            if holds {
                confirm_and_send(&mut rt, 0, &carried, &label);
            } else {
                assert!(!answer_check(&mut rt, 0, confirmed()), "{label}");
                settle(&mut rt, 6);
                assert!(carried.borrow().is_empty(), "{label}");
                assert_eq!(crate::gate::take_authorized(), [], "{label}");
                let words = rt.state.panes.ask_dialog.written(&id, field);
                assert!(!words.is_empty(), "{label}: the words left their field");
                assert!(!on_its_way(&rt), "{label}");
                open_check(&mut rt, act);
                confirm_and_send(&mut rt, 1, &carried, &label);
            }
            let carried = carried.borrow();
            assert_eq!(carried.len(), 1, "{label}");
            assert_eq!(carried[0].0, photos, "{label}");
            assert_eq!(spoken(&mut rt), [], "{label}");
        }
    }
}

/// Holds the pointer down on the middle of `rect`, runs `meanwhile`, and
/// lets go in the same place.
fn hold(rt: &mut Runtime<App>, rect: [f32; 4], meanwhile: impl FnOnce(&mut Runtime<App>)) {
    let [x, y, w, h] = rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    meanwhile(rt);
    rt.pointer_up(x, y);
    settle(rt, 2);
}

/// The service can update a question without changing its id, creation
/// time or label. Release must still belong to the version pressed.
fn hold_across_refiling(act: Act) {
    let (mut rt, wire, pressing) = ready(act);
    let control = act.control();
    let id = pressing.id.clone();
    if act.readies() {
        let rect = rect_of(&rt, &control).unwrap();
        click_at(&mut rt, rect, -22.);
        settle(&mut rt, 2);
        assert_eq!(sent(&wire).len(), before(act));
    }
    let rect = rect_of(&rt, &control).unwrap();
    hold(&mut rt, rect, |rt| {
        rt.update(move |s, _| {
            let revision = s.data.asks.pending.rows[&id].revision;
            change_row(s, &id, |row| row.revision += 1);
            assert_eq!(s.data.asks.pending.rows[&id].revision, revision + 1);
        });
        settle(rt, 3);
        assert_eq!(rect_of(rt, &control), Some(rect));
    });
    assert_nothing_went(&mut rt, &wire, &pressing, "revised during click");
    click_at(&mut rt, rect, 9.);
    settle(&mut rt, 2);
    assert_went(&mut rt, &wire, &pressing, Press::Direct, "fresh click");
}

#[test]
fn a_held_option_does_not_confirm_a_new_revision() {
    hold_across_refiling(Choice);
}

#[test]
fn a_changed_form_prompt_alone_invalidates_a_held_send() {
    let (mut rt, wire, pressing) = ready(Form);
    let point = held_point(&mut rt, Form);
    let id = pressing.id.clone();
    hold(&mut rt, point, |rt| {
        rt.update(move |s, _| {
            let before = s.data.asks.pending.rows[&id].clone();
            change_row(s, &id, |row| {
                row.ask.form.as_mut().unwrap().questions[0]
                    .title
                    .push_str(" instead");
            });
            let after = &s.data.asks.pending.rows[&id];
            assert_eq!(before.revision, after.revision);
            assert_eq!(before.asker_session, after.asker_session);
            assert!(alfonso_core::panes::ask_dialog::asks_differently(
                &before.ask,
                &after.ask
            ));
        });
        settle(rt, 3);
        assert_eq!(rect_of(rt, &Form.control()), Some(point));
    });
    assert_nothing_went(&mut rt, &wire, &pressing, "changed form prompt alone");
    click_at(&mut rt, point, 0.);
    settle(&mut rt, 2);
    assert_went(&mut rt, &wire, &pressing, Press::Direct, "fresh form press");
}

#[test]
fn a_held_form_or_written_message_does_not_confirm_a_new_revision() {
    for act in [OwnWords, Form, Question, AnswerAgain, QuestionAgain] {
        hold_across_refiling(act);
    }
}

#[test]
fn a_held_option_does_not_send_a_photo_added_after_the_press_began() {
    let (mut rt, pressing, carried) = with_photos(OwnWords);
    let label = first_option(&rt);
    let option = Choice.control();
    let first = rect_of(&rt, &option).unwrap();
    click_at(&mut rt, first, -25.);
    settle(&mut rt, 2);
    assert!(carried.borrow().is_empty());
    let rect = rect_of(&rt, &option).unwrap();
    hold(&mut rt, rect, |rt| {
        stage(rt, &pressing.id, ANSWER, "after.png");
        assert_eq!(rect_of(rt, &option), Some(rect));
    });
    assert!(
        carried.borrow().is_empty(),
        "the old choice sent the new photo"
    );
    assert_eq!(crate::gate::take_attempted(), []);
    click_at(&mut rt, rect, 9.);
    settle(&mut rt, 3);
    let carried = carried.borrow();
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].0, ["after.png"]);
    assert_eq!(carried[0].1["answer"], label);
}

#[test]
fn a_checked_form_retry_sends_only_the_original_six_answers() {
    let (mut rt, wire) = live(AskScene::Form, vec![Err(lost()), Ok(None)]);
    connect(&mut rt);
    write(&mut rt, RETRY_WINDOW, "45");
    click(&mut rt, send::SEND_ANSWERS);
    assert_eq!(sent(&wire).len(), 1);
    assert!(rect_of(&rt, "retry-form").is_some());
    assert_eq!(sent(&wire)[0]["answers"].as_object().unwrap().len(), 6);
    assert_eq!(sent(&wire)[0]["answers"]["retry_window"], 45);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    open_check(&mut rt, Form);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(crate::gate::take_attempted(), []);
    assert!(answer_check(&mut rt, 0, confirmed()));
    until(&mut rt, "the confirmed form retry", |_| {
        wire.borrow().sent.len() == 2
    });
    settle(&mut rt, 3);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    let wire = wire.borrow();
    assert_eq!(wire.sent.len(), 2);
    assert_eq!(wire.sent[0], wire.sent[1]);
}

/// Where a held click on `act` goes down: the middle of its control, or
/// for an option and Dismiss, readied by a click first, a point of the
/// readied control far from that click, so the two are no double click.
fn held_point(rt: &mut Runtime<App>, act: Act) -> [f32; 4] {
    let control = act.control();
    let first = rect_of(rt, &control).unwrap();
    if !act.readies() {
        return first;
    }
    click_at(rt, first, 0.);
    settle(rt, 2);
    let readied = rect_of(rt, &control).unwrap();
    let middle = first[0] + first[2] / 2.;
    let (left, right) = (readied[0] + 8., readied[0] + readied[2] - 8.);
    let far = if (left - middle).abs() > (right - middle).abs() {
        left
    } else {
        right
    };
    [far - 1., readied[1], 2., readied[3]]
}

// The computer can list a question again under its id with the same
// revision, filed from another session and asking another option. A click
// held on any send across that acts on nothing when it is let go, and a
// fresh click then acts on the question as the dialog shows it.
#[test]
fn a_held_press_does_not_act_on_a_question_listed_again_with_the_same_revision() {
    for act in ACTS {
        let case = format!("{act:?}");
        let (mut rt, wire, pressing) = ready(act);
        let point = held_point(&mut rt, act);
        assert_eq!(sent(&wire).len(), before(act), "{case}");
        let id = pressing.id.clone();
        hold(&mut rt, point, |rt| {
            rt.update(move |s, _| {
                change_row(s, &id, |row| {
                    row.asker_session = Some("ses_elsewhere".into());
                    ask_otherwise(row);
                })
            });
            settle(rt, 3);
        });
        assert_nothing_went(&mut rt, &wire, &pressing, &format!("{case}, held"));
        click_at(&mut rt, point, 0.);
        settle(&mut rt, 2);
        assert_went(&mut rt, &wire, &pressing, Press::Direct, &case);
    }
}

// A reply in the question's thread while a click is held on any send
// changes nothing the press acts on: let go, it acts once, as pressed. Only
// a question that waits in that thread moves down for the reply, and its
// button from under the pointer, so that press acts on nothing.
#[test]
fn a_held_press_acts_once_across_a_reply_in_the_thread() {
    for act in ACTS {
        let case = format!("{act:?}");
        let (mut rt, wire, pressing) = ready(act);
        let point = held_point(&mut rt, act);
        let id = pressing.id.clone();
        hold(&mut rt, point, |rt| {
            rt.update(move |s, _| reply_in_thread(s, &id));
            settle(rt, 3);
        });
        if act == QuestionAgain {
            assert_nothing_went(&mut rt, &wire, &pressing, &case);
            click(&mut rt, &act.control());
        }
        assert_went(&mut rt, &wire, &pressing, Press::Direct, &case);
    }
}

// A click held on Send while another window changes the words sends
// nothing when it is let go: the words drawn since are not what it was
// pressed on. A fresh click then sends the words as they are.
#[test]
fn an_edit_from_another_window_while_a_click_is_held_sends_nothing() {
    let (mut rt, wire, pressing) = ready(OwnWords);
    let id = pressing.id.clone();
    let button = format!("{OWN_WORDS}-send");
    let rect = rect_of(&rt, &button).unwrap();
    hold(&mut rt, rect, |rt| {
        rt.update(move |s, _| edit_elsewhere(s, &id, ANSWER, "Ship it on Monday"));
        settle(rt, 2);
        assert_eq!(rect_of(rt, &button), Some(rect));
    });
    assert!(
        sent(&wire).is_empty(),
        "the held click sent {:?}",
        sent(&wire)
    );
    assert_eq!(crate::gate::take_attempted(), []);
    let rect = rect_of(&rt, &button).unwrap();
    click_at(&mut rt, rect, 9.);
    settle(&mut rt, 2);
    let sent = sent(&wire);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["answer"], "Ship it on Monday");
}

// Dismiss readied, and a second click held on it while the computer lists
// the question again under the same id, dismisses nothing when it is let
// go: it was pressed on the question as listed before. A fresh click then
// dismisses the question as it is listed now.
#[test]
fn a_held_dismiss_sends_nothing_for_a_question_listed_again_under_its_id() {
    let (mut rt, wire, pressing) = ready(Dismiss);
    let id = pressing.id.clone();
    let first = rect_of(&rt, send::DISMISS).unwrap();
    click_at(&mut rt, first, 0.);
    settle(&mut rt, 2);
    let readied = rect_of(&rt, send::DISMISS).unwrap();
    // Held away from the first click's point, which would make the two a
    // double click.
    let middle = first[0] + first[2] / 2.;
    let far = if readied[0] + 8. < middle - 16. {
        readied[0] + 8.
    } else {
        readied[0] + readied[2] - 8.
    };
    let point = [far - 1., readied[1], 2., readied[3]];
    hold(&mut rt, point, |rt| {
        rt.update(move |s, _| change_row(s, &id, |row| row.revision += 1));
        settle(rt, 2);
    });
    assert!(sent(&wire).is_empty(), "the held click dismissed");
    assert_eq!(crate::gate::take_attempted(), []);
    click_at(&mut rt, point, 0.);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "the fresh click dismissed nothing");
    assert_eq!(
        crate::gate::take_authorized(),
        [answer::dismissing(&pressing.id)]
    );
}

// A form's answers whose check is confirmed go once; when Prefrontal turns
// them away because the form changed since, the dialog shows the form as
// it is now and nothing goes again on its own.
#[test]
fn a_checked_form_refused_as_revised_sends_nothing_again() {
    let revised = Refused {
        revised: true,
        answered: true,
        ..Refused::new("This question changed while you were answering.")
    };
    let (mut rt, wire) = live(AskScene::Form, vec![Err(revised)]);
    connect(&mut rt);
    write(&mut rt, RETRY_WINDOW, "45");
    open_check(&mut rt, Form);
    assert!(answer_check(&mut rt, 0, confirmed()));
    rt.frame(0.);
    until(&mut rt, "the send", |_| !wire.borrow().sent.is_empty());
    settle(&mut rt, 4);
    assert!(top_of(&rt, "This question changed while you were answering.").is_some());
    pass(&mut rt, 3.);
    assert_eq!(sent(&wire).len(), 1, "the refused answers went again");
    assert_eq!(summaries(&mut rt).len(), 1, "a check was asked again");
}
