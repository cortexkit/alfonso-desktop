//! Park for later and Unpark when the press may not be the person's own:
//! what asks the computer check, what passes the input gate and when, what
//! the test's wire sees go, and which changes end a check still waiting.
//! Each count is kept apart: the checks asked, the presses the gate passed,
//! and the requests that went.

use std::time::Duration;

use alfonso_core::gate::{EXPIRY, Gate, Operation, Press};
use alfonso_core::wire::Link;
use rune::accesskit::Action;
use rune::{PhysicalInput, PhysicalKeyCode};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::*;
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::WindowId;

const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";

/// The two writes, as the tests press them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// Park for later in the note step, with [`NOTE_WITH`] written.
    Park,
    /// Unpark on a parked question.
    Unpark,
}

use Act::{Park, Unpark};

impl Act {
    /// The control its foot offers, which a pointer or a screen reader
    /// presses.
    fn control(self) -> &'static str {
        match self {
            Park => keep::KEEP_SEND,
            Unpark => keep::STOP,
        }
    }

    /// What the computer check shows.
    fn summary(self) -> &'static str {
        match self {
            Park => "Park the selected question for later",
            Unpark => "Unpark the selected question",
        }
    }

    /// What the gate passes for it on question `id`.
    fn operation(self, id: &str) -> Operation {
        answer::keeping(id, &self.keep())
    }

    fn keep(self) -> Keep {
        match self {
            Park => Keep::with_note(NOTE_WITH),
            Unpark => Keep::Stop,
        }
    }

    /// Prefrontal's recorded exchange for it.
    fn sample(self) -> &'static str {
        match self {
            Park => samples::KEEP_WITH_NOTE,
            Unpark => samples::CLEAR,
        }
    }

    /// The mark the question has once it went.
    fn after(self) -> Option<KeptForLater> {
        match self {
            Park => Some(KeptForLater {
                note: Some(NOTE_WITH.into()),
                at: None,
            }),
            Unpark => None,
        }
    }
}

/// The ways a press reaches Park for later or Unpark.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// A click on the foot's button.
    Pointer,
    /// The person's own Return in the note, or k on a parked question,
    /// down and up with the physical key behind it.
    PhysicalKey,
    /// The same key with no physical key behind it.
    LogicalKey,
    /// A screen reader's press on the foot's button.
    Reader,
}

use How::{LogicalKey, PhysicalKey, Pointer, Reader};

impl How {
    /// Whether the person's own pointer or keyboard pressed: it writes at
    /// once.
    fn direct(self) -> bool {
        matches!(self, Pointer | PhysicalKey)
    }
}

/// A live window on the sample's plain ask, parked or not as `act` needs,
/// with the note step open and [`NOTE_WITH`] written for [`Park`]. The
/// connection is the recorder's, on epoch 8, so a check asked here reaches
/// no computer, and the wire answers each write with the act's recorded
/// reply.
fn ready(act: Act) -> (Runtime<App>, Sent, String) {
    let kept = match act {
        Park => None,
        Unpark => Some(KeptForLater {
            note: Some("Waits on the budget.".into()),
            at: None,
        }),
    };
    let (mut rt, sent, id) = live(kept, vec![act.sample(), act.sample()]);
    connect(&mut rt);
    if act == Park {
        click(&mut rt, keep::KEEP);
        typed(&mut rt, NOTE_WITH);
    }
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, sent, id)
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

/// Puts the keyboard in the note, where a screen reader's press on the
/// foot may have taken it from.
fn into_note(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus(keep::NOTE.to_owned(), true));
    settle(rt, 2);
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

/// The kind of each press that passed the gate for a write since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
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

/// The key `key` with the physical key `code` behind it, down and then up
/// as the person's own keyboard sends it, or held down and repeating.
fn physical(rt: &mut Runtime<App>, code: PhysicalKeyCode, key: Key, repeat: bool) {
    let base = match &key {
        Key::Text(letter) => letter.chars().next(),
        _ => None,
    };
    let presses: &[bool] = if repeat { &[true] } else { &[true, false] };
    for &pressed in presses {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat,
            },
            KeyEvent {
                key: key.clone(),
                mods: Mods::default(),
            },
            base,
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

/// Presses `act` by `how`, and draws the frames after.
fn press(rt: &mut Runtime<App>, act: Act, how: How) {
    match (act, how) {
        (_, Pointer) => click(rt, act.control()),
        (_, Reader) => {
            assert!(
                rt.accessibility_action(act.control(), Action::Click, None),
                "{act:?} took no press"
            );
            rt.frame(0.);
            settle(rt, 2);
        }
        (Park, PhysicalKey) => enter(rt),
        (Park, LogicalKey) => key(rt, Key::Enter),
        (Unpark, PhysicalKey) => physical(rt, PhysicalKeyCode::KeyK, Key::Text("k".into()), false),
        (Unpark, LogicalKey) => key(rt, Key::Text("k".into())),
    }
}

/// Asks one check for `act` by a screen reader's press.
fn open_check(rt: &mut Runtime<App>, act: Act) {
    let before = asks(rt).len();
    press(rt, act, Reader);
    assert_eq!(asks(rt).len(), before + 1, "{act:?} asked no check");
    assert_eq!(summaries(rt)[before], (act.summary().to_owned(), false));
}

/// The note as the dialog holds it, if the note step is open.
fn note(rt: &Runtime<App>) -> Option<String> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.keep.note.as_ref().map(|note| note.text.clone()),
        _ => None,
    }
}

/// Whether a keep or stop shows on its way in the dialog.
fn on_its_way(rt: &Runtime<App>) -> bool {
    matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.keep.sending)
}

/// Asserts that nothing was put to the gate, passed it, or went since the
/// last look, and that the dialog still stands as `act` was pressed: the
/// note as written and the question's mark as it was.
fn assert_nothing_went(rt: &mut Runtime<App>, sent: &Sent, id: &str, act: Act, case: &str) {
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(crate::gate::take_authorized(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
    assert!(sent.borrow().is_empty(), "{case}: {:?}", sent.borrow());
    assert!(!on_its_way(rt), "{case}: shown on its way");
    match act {
        Park => assert_eq!(kept(rt, id), None, "{case}"),
        Unpark => assert!(kept(rt, id).is_some(), "{case}"),
    }
}

/// Asserts that `act` passed the gate once as a `press` and went once, as
/// Prefrontal recorded its request, and that its reply landed.
fn assert_went(rt: &mut Runtime<App>, sent: &Sent, id: &str, act: Act, press: Press, case: &str) {
    assert_eq!(
        crate::gate::take_authorized(),
        [act.operation(id)],
        "{case}"
    );
    assert_eq!(admitted(rt), [press], "{case}");
    assert_eq!(*sent.borrow(), [request(act.sample(), id)], "{case}");
    settle(rt, 3);
    assert_eq!(kept(rt, id), act.after(), "{case}");
    assert_eq!(note(rt), None, "{case}: the note step stayed open");
    settle(rt, 10);
    assert_eq!(sent.borrow().len(), 1, "{case}: went again on its own");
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

// A click on Park for later or Unpark, the person's own Return in the note
// and their own k on a parked question write at once, through the gate
// once, asking nothing. A screen reader's press, and the same keys with no
// physical key behind them, ask one computer check first, which no answer
// may stand for later: until it is confirmed nothing is put to the gate,
// nothing goes, the note stays as written and nothing shows on its way.
// Once confirmed, while the check had the keyboard, the write waits out
// the gate's dwell in the window back in front, then passes the gate once
// as a screen reader's press and goes once.
#[test]
fn park_and_unpark_by_each_kind_of_press_ask_once_or_write_at_once() {
    for act in [Park, Unpark] {
        // The presses that may not be the person's own come first: they
        // are the ones a press handler that skips the check gets wrong.
        for how in [LogicalKey, Reader, Pointer, PhysicalKey] {
            let case = format!("{act:?} by {how:?}");
            let (mut rt, sent, id) = ready(act);
            press(&mut rt, act, how);
            if how.direct() {
                assert_eq!(summaries(&mut rt), [], "{case} asked");
                assert_went(&mut rt, &sent, &id, act, Press::Direct, &case);
            } else {
                assert_eq!(
                    summaries(&mut rt),
                    [(act.summary().to_owned(), false)],
                    "{case}"
                );
                settle(&mut rt, 4);
                assert_nothing_went(&mut rt, &sent, &id, act, &format!("{case} before"));
                if act == Park {
                    assert_eq!(note(&rt).as_deref(), Some(NOTE_WITH), "{case}");
                }
                away(&mut rt);
                assert!(answer(&mut rt, 0, confirmed()), "{case}: the check ended");
                back(&mut rt);
                rt.frame(0.);
                assert_nothing_went(&mut rt, &sent, &id, act, &format!("{case} in the dwell"));
                until(&mut rt, "the write after the dwell", |_| {
                    !sent.borrow().is_empty()
                });
                assert_went(&mut rt, &sent, &id, act, Press::Assistive, &case);
            }
            assert_eq!(
                summaries(&mut rt).len(),
                usize::from(!how.direct()),
                "{case}"
            );
            assert_eq!(spoken(&mut rt), [], "{case}");
        }
    }
}

// A held key's repeat, physical or not, and any press in a window that
// hasn't settled or that a script drives, asks nothing and sends nothing.
#[test]
fn a_repeat_an_unsettled_or_a_scripted_window_asks_and_sends_nothing() {
    for act in [Park, Unpark] {
        for case in [
            "physical repeat",
            "logical repeat",
            "unsettled reader",
            "unsettled pointer",
            "scripted reader",
            "scripted key",
        ] {
            let label = format!("{act:?}, {case}");
            let (mut rt, sent, id) = ready(act);
            rt.update(move |s, _| {
                if case.starts_with("unsettled") {
                    *s.windows.first_mut().gate = Gate::default();
                } else if case.starts_with("scripted") {
                    s.windows.first_mut().gate.look_only();
                }
            });
            let held = match act {
                Park => KeyEvent::from(Key::Enter),
                Unpark => KeyEvent::from(Key::Text("k".into())),
            };
            match case {
                "physical repeat" => {
                    let code = match act {
                        Park => PhysicalKeyCode::Enter,
                        Unpark => PhysicalKeyCode::KeyK,
                    };
                    physical(&mut rt, code, held.key.clone(), true);
                }
                "logical repeat" => {
                    rt.repeat_key(held);
                    rt.frame(0.);
                }
                "unsettled reader" | "scripted reader" => press(&mut rt, act, Reader),
                "unsettled pointer" => press(&mut rt, act, Pointer),
                _ => press(&mut rt, act, LogicalKey),
            }
            settle(&mut rt, 4);
            assert_eq!(summaries(&mut rt), [], "{label} asked");
            assert_nothing_went(&mut rt, &sent, &id, act, &label);
            assert_eq!(spoken(&mut rt), [], "{label}");
        }
    }
}

// A check that is declined, whose answer is lost or comes too late to be
// used, that the person's own press on the same control ends, or that
// closing the dialog, opening the same question again or leaving the page
// ends, passes nothing at the gate and sends nothing, and takes no late
// answer. After any of these but the direct press, which writes once
// itself, a fresh press asks again and writes once.
#[test]
fn an_ended_check_sends_nothing_and_a_fresh_press_writes_once() {
    for act in [Park, Unpark] {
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
            let (mut rt, sent, id) = ready(act);
            open_check(&mut rt, act);
            let mut said = Vec::new();
            match case {
                "declined" => {
                    assert!(answer(&mut rt, 0, declined()), "{label}");
                    rt.frame(0.);
                    said.push((first(&rt), CANCELLED));
                }
                "lost" => {
                    asks(&mut rt)[0].lose();
                    rt.frame(0.);
                    said.push((first(&rt), UNAVAILABLE));
                }
                "expired" => {
                    // An answer that reached the app longer ago than the
                    // gate lets a confirmation stand.
                    let now = crate::gate::now(&rt.state);
                    let at = now - EXPIRY - Duration::from_secs(1);
                    assert!(asks(&mut rt)[0].answer(confirmed(), at), "{label}");
                    rt.frame(0.);
                    said.push((first(&rt), UNAVAILABLE));
                }
                "direct press" => press(&mut rt, act, Pointer),
                "closed" => {
                    rt.update(|s, _| s.close_dialog(s.windows.first_id()));
                    settle(&mut rt, 3);
                }
                "the same question opened again" => {
                    let again = id.clone();
                    rt.update(move |s, _| {
                        s.close_dialog(s.windows.first_id());
                        crate::panes::ask_dialog::open(
                            s,
                            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                            &again,
                        );
                    });
                    settle(&mut rt, 3);
                    if act == Park {
                        click(&mut rt, keep::KEEP);
                        typed(&mut rt, NOTE_WITH);
                    }
                }
                _ => {
                    rt.update(|s, _| s.show_view_keyed(crate::views::SETTINGS_PLACE));
                    settle(&mut rt, 3);
                }
            }
            assert!(asks(&mut rt)[0].closed(), "{label}: the check still waits");
            if !matches!(case, "declined" | "lost" | "expired") {
                assert!(
                    !answer(&mut rt, 0, confirmed()),
                    "{label}: the window still took the answer"
                );
            }
            settle(&mut rt, 4);
            assert_eq!(spoken(&mut rt), said, "{label}");
            if case == "direct press" {
                assert_went(&mut rt, &sent, &id, act, Press::Direct, &label);
                continue;
            }
            assert_nothing_went(&mut rt, &sent, &id, act, &label);
            if matches!(case, "closed" | "another page") {
                continue;
            }
            open_check(&mut rt, act);
            assert!(answer(&mut rt, 1, confirmed()), "{label}: the fresh check");
            rt.frame(0.);
            assert_went(&mut rt, &sent, &id, act, Press::Assistive, &label);
        }
    }
}

/// Changes the question as the window's computer lists it, and as the
/// model shows it, in place.
fn change_ask(s: &mut App, id: &str, change: impl Fn(&mut alfonso_core::model::Ask)) {
    let mut row = s.data.asks.listed_on(None, id).unwrap().clone();
    change(&mut row.ask);
    if let Some(held) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
        change(held);
    }
    s.data.asks.apply(Update::All {
        rows: vec![row],
        at: None,
    });
}

/// Lists the question again with its row changed by `change`; the model
/// keeps the question as it was shown.
fn change_row(s: &mut App, id: &str, change: impl Fn(&mut Pending)) {
    let mut row = s.data.asks.listed_on(None, id).unwrap().clone();
    change(&mut row);
    s.data.asks.apply(Update::All {
        rows: vec![row],
        at: None,
    });
}

/// Undo in the note, as a script's edit command sends it.
fn undo(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods::default(),
    });
    settle(rt, 3);
}

// A check on Park for later ends, silently and sending nothing, when the
// note is edited, even back to the words that were pressed by an undo or by
// deleting what was added, and when the note step is cancelled and opened
// again with the same words. A caret moving in the note leaves it to
// finish. Where it ended, a fresh press keeps the question with the note as
// it stands then.
#[test]
fn a_park_check_ends_on_any_edit_to_the_note_even_one_undone() {
    let holding = ["the caret moved"];
    for case in [
        "edited",
        "edited and undone",
        "edited and deleted again",
        "cancelled and opened again",
    ]
    .into_iter()
    .chain(holding)
    {
        let (mut rt, sent, id) = ready(Park);
        open_check(&mut rt, Park);
        into_note(&mut rt);
        match case {
            "edited" => typed(&mut rt, " Soon."),
            "edited and undone" => {
                // A caret move ends the run of typing that wrote the
                // note, so the undo takes back only what follows. The edit
                // and its undo come in one frame, so no look at the note
                // between them sees other words.
                key(&mut rt, Key::Left);
                key(&mut rt, Key::Right);
                rt.key(KeyEvent::from(Key::Text(" Soon.".into())));
                undo(&mut rt);
            }
            "edited and deleted again" => {
                rt.key(KeyEvent::from(Key::Text("!".into())));
                key(&mut rt, Key::Backspace);
            }
            "cancelled and opened again" => {
                click(&mut rt, keep::KEEP_CANCEL);
                click(&mut rt, keep::KEEP);
                typed(&mut rt, NOTE_WITH);
            }
            _ => {
                key(&mut rt, Key::Left);
                key(&mut rt, Key::Right);
            }
        }
        rt.frame(0.);
        let holds = holding.contains(&case);
        let now = if case == "edited" {
            format!("{NOTE_WITH} Soon.")
        } else {
            NOTE_WITH.to_owned()
        };
        assert_eq!(note(&rt), Some(now), "{case}");
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        rt.frame(0.);
        settle(&mut rt, 4);
        if holds {
            assert_went(&mut rt, &sent, &id, Park, Press::Assistive, case);
            continue;
        }
        assert_nothing_went(&mut rt, &sent, &id, Park, case);
        assert_eq!(spoken(&mut rt), [], "{case}");
        if case == "edited" {
            continue;
        }
        open_check(&mut rt, Park);
        assert!(answer(&mut rt, 1, confirmed()), "{case}: the fresh check");
        rt.frame(0.);
        assert_went(&mut rt, &sent, &id, Park, Press::Assistive, case);
    }
}

// A check on Park for later or Unpark ends, silently and sending nothing,
// when the question is asked again or changed under the same id, passes to
// another Alfonso, or leaves the list, and when a parked question's note
// is renewed. A change before the answer and one after it, while the write
// waits out the gate's dwell, both end it. The same list read again, and
// another question arriving, leave it to finish.
#[test]
fn a_change_to_the_question_ends_a_check_on_either_side_of_the_answer() {
    let holding = ["the same list again", "another question listed"];
    for act in [Park, Unpark] {
        for after in [false, true] {
            for case in [
                "asked again under the same id",
                "a new revision",
                "another Alfonso",
                "left the list",
                "note renewed",
            ]
            .into_iter()
            .chain(holding)
            {
                if case == "note renewed" && act == Park {
                    continue;
                }
                let label = format!("{act:?}, {case}, after the answer: {after}");
                let (mut rt, sent, id) = ready(act);
                open_check(&mut rt, act);
                if after {
                    away(&mut rt);
                    assert!(answer(&mut rt, 0, confirmed()), "{label}");
                    back(&mut rt);
                    rt.frame(0.);
                }
                let changed = id.clone();
                rt.update(move |s, _| match case {
                    "asked again under the same id" => {
                        change_ask(s, &changed, |ask| ask.at += 60_000)
                    }
                    "a new revision" => change_row(s, &changed, |row| row.revision += 1),
                    "another Alfonso" => {
                        change_ask(s, &changed, |ask| ask.agent.push_str("-other"))
                    }
                    "left the list" => {
                        s.data.asks.apply(Update::All {
                            rows: Vec::new(),
                            at: None,
                        });
                    }
                    "note renewed" => change_ask(s, &changed, |ask| {
                        ask.kept = Some(KeptForLater {
                            note: Some("Waits on the review.".into()),
                            at: None,
                        });
                    }),
                    "the same list again" => change_row(s, &changed, |_| {}),
                    _ => {
                        let mut other = s.data.asks.listed_on(None, &changed).unwrap().clone();
                        other.ask.id.push_str("-other");
                        let row = s.data.asks.listed_on(None, &changed).unwrap().clone();
                        s.data.asks.apply(Update::All {
                            rows: vec![row, other],
                            at: None,
                        });
                    }
                });
                rt.frame(0.);
                let holds = holding.contains(&case);
                if !after {
                    assert_eq!(
                        asks(&mut rt)[0].cancelled(),
                        !holds,
                        "{label}: whether the check ended"
                    );
                    assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{label}");
                    rt.frame(0.);
                }
                settle(&mut rt, 2);
                if holds {
                    until(&mut rt, "the write", |_| !sent.borrow().is_empty());
                    assert_went(&mut rt, &sent, &id, act, Press::Assistive, &label);
                } else {
                    for _ in 0..12 {
                        rt.frame(0.25);
                    }
                    assert_nothing_went(&mut rt, &sent, &id, act, &label);
                }
                assert_eq!(spoken(&mut rt), [], "{label}");
            }
        }
    }
}

// Changes from the connection that a single poll takes together, the
// first changing the question or the link it is read over and the next
// putting it back, still end a check: each change is looked at as it
// reaches the app's data, before the model catches up. The same list
// again, taken the same way, leaves it to finish.
#[test]
fn a_question_changed_and_put_back_in_one_batch_of_arrivals_ends_a_check() {
    let holding = ["the same list again"];
    for act in [Park, Unpark] {
        for case in [
            "asked again and put back",
            "left the list and came back",
            "parked mark changed and put back",
            "link lost and back",
        ]
        .into_iter()
        .chain(holding)
        {
            let label = format!("{act:?}, {case}");
            let (mut rt, sent, id) = ready(act);
            open_check(&mut rt, act);
            let changed = id.clone();
            rt.update(move |s, _| {
                let row = s.data.asks.listed_on(None, &changed).unwrap().clone();
                let list = |s: &mut App, rows: Vec<Pending>| {
                    s.data.asks.apply(Update::All { rows, at: None });
                    s.screen_reader.arrived(&s.data, &s.model);
                };
                match case {
                    "asked again and put back" => {
                        let mut again = row.clone();
                        again.ask.at += 60_000;
                        again.revision = 1;
                        list(s, vec![again]);
                    }
                    "left the list and came back" => list(s, Vec::new()),
                    "parked mark changed and put back" => {
                        let mut marked = row.clone();
                        marked.ask.kept = match marked.ask.kept {
                            Some(_) => None,
                            None => Some(KeptForLater {
                                note: None,
                                at: None,
                            }),
                        };
                        list(s, vec![marked]);
                    }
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
                list(s, vec![row]);
            });
            rt.frame(0.);
            let holds = holding.contains(&case);
            assert_eq!(
                asks(&mut rt)[0].cancelled(),
                !holds,
                "{label}: whether the check ended"
            );
            assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{label}");
            rt.frame(0.);
            settle(&mut rt, 4);
            if holds {
                assert_went(&mut rt, &sent, &id, act, Press::Assistive, &label);
            } else {
                assert_nothing_went(&mut rt, &sent, &id, act, &label);
            }
            assert_eq!(spoken(&mut rt), [], "{label}");
        }
    }
}

// Opening the note step, and cancelling it, are moves within the dialog
// that write nothing: they ask no check, by any kind of press, and leave
// the gate and the wire alone.
#[test]
fn opening_or_cancelling_the_note_step_asks_nothing() {
    for how in [Pointer, Reader] {
        let (mut rt, sent, id) = live(None, vec![]);
        connect(&mut rt);
        settle(&mut rt, 2);
        crate::gate::take_authorized();
        for control in [keep::KEEP, keep::KEEP_CANCEL] {
            match how {
                Pointer => click(&mut rt, control),
                _ => {
                    assert!(rt.accessibility_action(control, Action::Click, None));
                    rt.frame(0.);
                    settle(&mut rt, 2);
                }
            }
            assert_eq!(
                note(&rt).is_some(),
                control == keep::KEEP,
                "{how:?} on {control}"
            );
        }
        assert_eq!(summaries(&mut rt), [], "{how:?} asked");
        assert_eq!(crate::gate::take_authorized(), [], "{how:?}");
        assert_eq!(admitted(&mut rt), [], "{how:?}");
        assert!(sent.borrow().is_empty(), "{how:?}");
        assert_eq!(kept(&rt, &id), None, "{how:?}");
    }
}
