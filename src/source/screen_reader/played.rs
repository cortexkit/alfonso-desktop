//! Plays a screen reader, and the system's question about its presses, in a
//! window test. The tests of each area use it to check their most telling
//! control: nothing goes before the person has confirmed exactly that.

use alfonso_core::gate::{Operation, Press};
use alfonso_core::wire::Link;
use rune::Runtime;
use rune::accesskit::Action;
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::{CONFIRMED, Recorder};
use crate::screen_tests::{click, rect_of, settle};
use crate::state::App;

/// Connects the window to a recorded system, and forgets what the gate saw.
pub(crate) fn begin(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(rt, 2);
    let _ = crate::gate::take_authorized();
}

/// [`begin`] in a window whose link a test already plays, which stays as it is.
pub(crate) fn begin_on_its_link(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let epoch = *s.data.sign_ins_transport_epoch.get_or_insert(8);
        s.screen_reader.recorded = Some(Recorder::new(epoch));
    });
    let _ = crate::gate::take_authorized();
}

/// From now on the person confirms every question the moment it is asked.
/// For a test of what a control does with a screen reader's press after
/// that, which then has to be made once more.
pub(crate) fn person_agrees(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.screen_reader.agrees = true);
}

/// A screen reader's press on `control`, and the frames after it.
pub(crate) fn activate(rt: &mut Runtime<App>, control: &str) {
    assert!(
        rt.accessibility_action(control, Action::Click, None),
        "{control} takes no press"
    );
    settle(rt, 3);
}

/// What the system was asked to say, in order.
pub(crate) fn questions(rt: &Runtime<App>) -> Vec<String> {
    let recorder = rt.state.screen_reader.recorded.as_ref().unwrap();
    recorder
        .asks
        .iter()
        .map(|ask| ask.summary.clone())
        .collect()
}

pub(crate) fn announced(rt: &Runtime<App>, words: &str) -> bool {
    rt.state
        .screen_reader
        .recorded
        .as_ref()
        .is_some_and(|recorder| recorder.announced.iter().any(|said| said == words))
}

/// The person answers the newest question.
pub(crate) fn answer(rt: &mut Runtime<App>, yes: bool) {
    let now = crate::gate::now(&rt.state);
    let recorder = rt.state.screen_reader.recorded.as_mut().unwrap();
    let outcome = if yes {
        Outcome::Confirmed { window_ms: 0 }
    } else {
        Outcome::Declined {
            reason: "person".into(),
            retry_after_ms: None,
        }
    };
    let ask = recorder.asks.last_mut().expect("nothing was asked");
    assert!(ask.answer(outcome, now), "the window stopped waiting");
    settle(rt, 3);
}

/// Whether the window said to press again, last of all.
pub(crate) fn says_to_press_again(rt: &Runtime<App>) -> bool {
    let recorder = rt.state.screen_reader.recorded.as_ref().unwrap();
    recorder
        .spoken
        .last()
        .is_some_and(|(_, words)| *words == CONFIRMED)
}

/// An assistive press on some other control of the window.
pub(crate) fn activate_another(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        let other = Operation {
            kind: "notice.read",
            target: "another".into(),
            choice: String::new(),
        };
        assert_eq!(s.press_kind("another", tx), Press::Assistive);
        assert!(!s.allows("another", &other, tx));
    });
    settle(rt, 2);
}

/// What one control is, for [`asks_first`].
pub(crate) struct Control<'a> {
    /// Its key, in a window that has just opened.
    pub(crate) key: &'a dyn Fn(&Runtime<App>) -> String,
    /// It readies itself with the first of two presses.
    pub(crate) readies: bool,
    /// What the system says of it.
    pub(crate) question: &'a str,
    /// How much of it has gone out so far.
    pub(crate) sent: &'a dyn Fn(&Runtime<App>) -> usize,
}

/// Checks `control` in windows made by `window`: a screen reader's press
/// sends nothing and has the system ask; confirmed and pressed again it
/// goes once; declined, or with another control pressed in between, nothing
/// goes; and the person's own click goes at once, with no question.
pub(crate) fn asks_first(window: &mut dyn FnMut() -> Runtime<App>, control: &Control<'_>) {
    let mut opened = || {
        let mut rt = window();
        begin(&mut rt);
        let key = (control.key)(&rt);
        let before = (control.sent)(&rt);
        (rt, key, before)
    };
    let mut asked = || {
        let (mut rt, key, before) = opened();
        if control.readies {
            activate(&mut rt, &key);
            assert_eq!(questions(&rt), Vec::<String>::new(), "it only readied");
        }
        activate(&mut rt, &key);
        assert_eq!(questions(&rt), [control.question]);
        assert_eq!((control.sent)(&rt), before, "sent before the answer");
        assert_eq!(crate::gate::take_authorized(), []);
        (rt, key, before)
    };

    let (mut rt, key, before) = asked();
    answer(&mut rt, true);
    assert!(says_to_press_again(&rt));
    assert_eq!((control.sent)(&rt), before, "nothing is pressed for them");
    activate(&mut rt, &key);
    assert_eq!(
        (control.sent)(&rt),
        before + 1,
        "confirmed and pressed again"
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(questions(&rt).len(), 1);

    let (mut rt, key, before) = asked();
    answer(&mut rt, false);
    assert!(!says_to_press_again(&rt));
    if control.readies {
        activate(&mut rt, &key);
    }
    if rect_of(&rt, &key).is_some() {
        activate(&mut rt, &key);
    }
    assert_eq!((control.sent)(&rt), before, "declined");

    let (mut rt, key, before) = asked();
    answer(&mut rt, true);
    activate_another(&mut rt);
    assert_eq!(questions(&rt).len(), 2, "the other control asks for itself");
    activate(&mut rt, &key);
    assert_eq!((control.sent)(&rt), before, "another control came between");

    let (mut rt, key, before) = opened();
    for press in 0..1 + usize::from(control.readies) {
        assert_eq!((control.sent)(&rt), before, "press {press}");
        // Far enough apart that no click is the second of another.
        settle(&mut rt, 35);
        let rect = rect_of(&rt, &key).expect("the control shows");
        click(&mut rt, rect);
        settle(&mut rt, 3);
    }
    assert_eq!((control.sent)(&rt), before + 1, "the person's own click");
    assert_eq!(questions(&rt), Vec::<String>::new());
}

/// The key of the control a screen reader calls `label`, alone or with the
/// thing it acts on after it.
pub(crate) fn key_of(rt: &Runtime<App>, label: &str) -> String {
    let elements = rt.elements();
    crate::screen_tests::offering(&elements, label)
        .and_then(|at| elements[at].key.clone())
        .unwrap_or_else(|| panic!("no control called {label}"))
}
