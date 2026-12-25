//! What the tests of Send's computer check share, in the notes margin and
//! in the Artifacts reader: the recorder that plays the connection's part,
//! the kinds of press, and the window leaving and coming back while the
//! check has the keyboard.

use alfonso_core::gate::Press;
use alfonso_core::wire::Link;
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use crate::source::screen_reader::{Asked, Recorder};
use crate::state::{App, WindowId};

/// What the computer check shows for Send, in both places.
pub(crate) const SUMMARY: &str = "Send the review notes and replies";
pub(crate) const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
pub(crate) const CANCELLED: &str = "Action cancelled.";
pub(crate) const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;

/// Gives the window the recorder's connection, on epoch 8: the recorder
/// and the app name the same connection, so a check asked over another
/// would end.
pub(crate) fn connect(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
}

pub(crate) fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

pub(crate) fn asks(rt: &mut Runtime<App>) -> &mut Vec<Asked> {
    &mut recorder(rt).asks
}

/// Each check's words and whether its answer could stand for a later
/// action, as the connection was given them.
pub(crate) fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    asks(rt)
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

pub(crate) fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

/// The kind of each press that passed the gate for a send since the last
/// call.
pub(crate) fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
pub(crate) fn answer_check(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    asks(rt)[at].answer(outcome, now)
}

pub(crate) fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

pub(crate) fn declined() -> Outcome {
    Outcome::Declined {
        reason: "person".into(),
        retry_after_ms: None,
    }
}

/// The platform's shortcut key with Return, which sends from the keys.
fn send_chord() -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    }
}

/// The send chord with the physical Return key behind it, down and then
/// up as the person's own keyboard sends it, or held down and repeating.
pub(crate) fn physical_send_chord(rt: &mut Runtime<App>, repeat: bool) {
    let presses: &[bool] = if repeat { &[true] } else { &[true, false] };
    for &pressed in presses {
        let chord = send_chord();
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Enter,
                mods: chord.mods,
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat,
            },
            chord,
            None,
        );
        rt.frame(0.);
    }
}

/// The send chord with no physical key behind it, as a script or an
/// assistive tool can type it.
pub(crate) fn logical_send_chord(rt: &mut Runtime<App>) {
    rt.key(send_chord());
    rt.frame(0.);
}

/// The send chord repeating with no physical key behind it.
pub(crate) fn logical_repeat(rt: &mut Runtime<App>) {
    rt.repeat_key(send_chord());
    rt.frame(0.);
}

/// A screen reader's press on the control `key`.
pub(crate) fn assistive(rt: &mut Runtime<App>, key: &str) {
    assert!(
        rt.accessibility_action(key, Action::Click, None),
        "{key} took no press"
    );
    rt.frame(0.);
}

/// The computer check takes the keyboard while it asks: the window stops
/// being active, and waits out the gate's dwell again once it is back.
pub(crate) fn away(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
}

pub(crate) fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
}

/// Draws frames until `done`, a quarter second apart, for at most ten
/// seconds of the window's clock.
pub(crate) fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..40 {
        if done(rt) {
            return;
        }
        rt.frame(0.25);
    }
    panic!("waited in vain for {what}");
}

/// Confirms check `at` while the check has the keyboard, then brings the
/// window back and draws frames until something was sent or ten seconds
/// passed. Nothing passes the gate in the frame the window came back in:
/// the gate's dwell starts over then.
pub(crate) fn confirm_and_wait(
    rt: &mut Runtime<App>,
    at: usize,
    sent: impl Fn(&Runtime<App>) -> bool,
) {
    away(rt);
    assert!(
        answer_check(rt, at, confirmed()),
        "the check ended before its answer"
    );
    back(rt);
    rt.frame(0.);
    assert!(!sent(rt), "sent inside the gate's dwell");
    assert_eq!(admitted(rt), [], "passed the gate inside its dwell");
    until(rt, "the send after the dwell", sent);
}
