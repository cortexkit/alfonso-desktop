//! Create in New room when the room hub turns a creation away for a wait
//! (`invalid_state` with a `retry_after_ms` hint): the form keeps its
//! fields and its send id, says why, and Create is off and takes no press
//! of any kind until the wait's end. The end sends nothing; only a fresh
//! press after it sends the same request again. A hint of any other shape
//! is an ordinary refusal, and neither a wait nor its answer reaches a form
//! opened again.

use super::*;

/// What the form says while the room hub's wait lasts, as the person reads
/// it: written out here, not taken from the code that says it.
const NOT_READY: &str = "Shared rooms aren’t ready on this computer yet. Try again in a moment.";

/// Every way to press Create: a click, Return with or without the physical
/// key behind it, and a screen reader's press.
const KINDS: [&str; 4] = ["pointer", "physical key", "logical key", "screen reader"];

/// The words of an ordinary refusal with no reason the app names.
const REFUSED: &str = "This computer refused it.";

/// The room hub turning a creation away as `invalid_state`, with `detail`.
fn turned_away(detail: Option<Value>) -> Result<Vec<u8>, CallError> {
    let mut error = subc_protocol::ErrorBody::new("invalid_state", "rooms are not ready");
    error.detail = detail;
    Err(CallError::Module(error))
}

/// The room hub asking for `millis` before another try.
fn not_ready(millis: u64) -> Result<Vec<u8>, CallError> {
    turned_away(Some(json!({"retry_after_ms": millis})))
}

/// Whether Create is drawn off. Off, it is out of the keyboard's way too.
fn create_off(rt: &Runtime<App>) -> bool {
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(super::super::CREATE) && !e.exiting)
        .expect("Create is drawn");
    assert_eq!(button.disabled, !button.focusable, "Create's focus");
    button.disabled
}

/// A press of the kind `how` while Create is off. A screen reader's press
/// on a control drawn off may not reach it at all, so its outcome isn't
/// asserted here.
fn press_while_off(rt: &mut Runtime<App>, how: &str) {
    if how == "screen reader" {
        rt.accessibility_action(super::super::CREATE, Action::Click, None);
        rt.frame(0.);
    } else {
        create(rt, how);
    }
}

/// A fresh press on Create of the kind `how`, its computer check confirmed
/// when it asks one. The gate's clock just before and just after the
/// request could have gone.
fn press_to_send(rt: &mut Runtime<App>, how: &str) -> (f64, f64) {
    let asked = asks(rt).len();
    let before = rt.state.gate_clock;
    create(rt, how);
    if asks(rt).len() == asked {
        return (before, rt.state.gate_clock);
    }
    let before = rt.state.gate_clock;
    assert!(answer(rt, asked, confirmed()), "{how}: the check ended");
    rt.frame(0.);
    (before, rt.state.gate_clock)
}

/// Draws only the frames the window asks for, as a window at rest does,
/// until the form's wait is over. The clock of the frame that ended it.
fn rest_until_the_wait_ends(rt: &mut Runtime<App>) -> f64 {
    for _ in 0..100 {
        if !form(rt).draft.held() {
            return rt.state.gate_clock;
        }
        let due = rt
            .wake_deadline()
            .expect("Create is off and the window asked for no wake");
        rt.frame((due - rt.state.gate_clock).max(0.));
    }
    panic!("the wait never ended");
}

// Turned away for a wait twice, the form keeps its title, choices and send
// id and says why each time. While Create is off no press of any kind
// sends, asks or passes anything, none is kept for the wait's end, and the
// end, reached by the window's own wake, sends nothing. Each fresh press
// after a wait sends the same request once; the third makes the room.
#[test]
fn a_creation_turned_away_for_a_wait_twice_goes_again_only_on_a_fresh_press_with_its_id() {
    for how in KINDS {
        let mut rt = window(replies(vec![not_ready(1_500), not_ready(2_000)]));
        let invitees = filled_form(&mut rt, 2);
        let id = send_id(&rt);
        let request = creation(TITLE, true, &invitees, &id);
        let kind = if matches!(how, "pointer" | "physical key") {
            Press::Direct
        } else {
            Press::Assistive
        };
        crate::gate::take_authorized();
        for (attempt, millis) in [(1, 1_500), (2, 2_000)] {
            let case = format!("{how}, attempt {attempt}");
            let (before, after) = press_to_send(&mut rt, how);
            assert_eq!(
                crate::gate::take_authorized(),
                [operation(&id, TITLE)],
                "{case}"
            );
            assert_eq!(admitted(&mut rt), [kind], "{case}");
            assert_eq!(sent(&rt), vec![request.clone(); attempt], "{case}");
            crate::gate::take_attempted();
            settle(&mut rt, 2);
            assert_eq!(
                fields(&rt),
                (
                    TITLE.to_owned(),
                    true,
                    "2 Fonsos".to_owned(),
                    id.clone(),
                    Some(NOT_READY.to_owned()),
                    false
                ),
                "{case}: the form after the wait was asked for"
            );
            assert!(top_of(&rt, NOT_READY).is_some(), "{case}: not said");
            assert!(create_off(&rt), "{case}: Create is on during the wait");
            let wait = millis as f64 / 1_000.;
            let checks = asks(&mut rt).len();
            for during in KINDS {
                press_while_off(&mut rt, during);
            }
            assert!(
                rt.state.gate_clock < before + wait,
                "{case}: the presses outlasted the wait"
            );
            assert!(create_off(&rt), "{case}");
            assert_eq!(sent(&rt).len(), attempt, "{case}: sent during the wait");
            assert_eq!(asks(&mut rt).len(), checks, "{case}: asked during the wait");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
            assert_eq!(spoken(&mut rt), [], "{case}");
            let ended = rest_until_the_wait_ends(&mut rt);
            let end = before + wait - 1e-6..=after + wait + 1e-3;
            assert!(
                end.contains(&ended),
                "{case}: the wait ended at {ended}, not within {end:?}"
            );
            assert!(!create_off(&rt), "{case}: Create is off after the wait");
            settle(&mut rt, 6);
            assert_eq!(sent(&rt).len(), attempt, "{case}: sent at the wait's end");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert_eq!(admitted(&mut rt), [], "{case}");
            assert_eq!(fields(&rt).3, id, "{case}: the send id");
        }
        press_to_send(&mut rt, how);
        assert_eq!(sent(&rt), vec![request.clone(); 3], "{how}");
        assert_eq!(admitted(&mut rt), [kind], "{how}");
        assert!(
            rt.state.windows.get(FIRST).dialog.is_none(),
            "{how}: the made room left its form open"
        );
        settle(&mut rt, 6);
        assert_eq!(sent(&rt).len(), 3, "{how}: sent again");
    }
}

// The window at rest asks for one frame, at the wait's end, and none after
// it: the end turns Create on, and the one click after it sends once.
#[test]
fn the_window_wakes_once_at_the_end_of_the_wait_and_rests_after_it() {
    let mut rt = window(replies(vec![not_ready(1_500)]));
    let invitees = filled_form(&mut rt, 1);
    let id = send_id(&rt);
    settle(&mut rt, 4);
    assert_eq!(
        rt.wake_deadline(),
        None,
        "the form at rest asks for a frame"
    );
    let before = rt.state.gate_clock;
    press(&mut rt, super::super::CREATE);
    let after = rt.state.gate_clock;
    assert_eq!(sent(&rt).len(), 1);
    let left = form(&rt)
        .draft
        .wait_left(crate::gate::now(&rt.state))
        .expect("a wait");
    let end = after + left.as_secs_f64();
    let pressed = end - 1.5;
    assert!(
        (before..=after).contains(&pressed),
        "the wait ends {left:?} after {after}, and the press was between {before} and then"
    );
    let due = rt.wake_deadline().expect("no wake for the wait's end");
    assert!(
        (due - end).abs() < 1e-6,
        "the window wakes at {due}, not at {end}"
    );
    let mut frames = 0;
    while form(&rt).draft.held() {
        frames += 1;
        assert!(frames <= 3, "the window drew {frames} frames for one wait");
        let due = rt.wake_deadline().expect("no wake while Create is off");
        rt.frame((due - rt.state.gate_clock).max(0.));
    }
    assert!(!create_off(&rt));
    settle(&mut rt, 2);
    assert_eq!(rt.wake_deadline(), None, "a wake was left behind");
    assert_eq!(sent(&rt).len(), 1, "sent at the wait's end");
    press(&mut rt, super::super::CREATE);
    assert_eq!(
        sent(&rt),
        [
            creation(TITLE, true, &invitees, &id),
            creation(TITLE, true, &invitees, &id)
        ]
    );
    settle(&mut rt, 6);
    assert_eq!(sent(&rt).len(), 2, "sent again");
}

// `invalid_state` with no hint, or with one that is not a whole number of
// milliseconds above zero, is an ordinary refusal: the next press sends a
// new id at once, and nothing waits.
#[test]
fn invalid_state_without_a_usable_wait_hint_is_an_ordinary_refusal() {
    for detail in [
        None,
        Some(json!({})),
        Some(json!({"retry_after_ms": 0})),
        Some(json!({"retry_after_ms": -1_500})),
        Some(json!({"retry_after_ms": 1_500.5})),
        Some(json!({"retry_after_ms": "1500"})),
        Some(json!({"retryAfterMs": 1_500})),
    ] {
        let case = format!("{detail:?}");
        let mut rt = window(replies(vec![turned_away(detail)]));
        let invitees = filled_form(&mut rt, 1);
        let id = send_id(&rt);
        press(&mut rt, super::super::CREATE);
        settle(&mut rt, 2);
        assert_eq!(fields(&rt).4.as_deref(), Some(REFUSED), "{case}");
        assert!(!form(&rt).draft.held(), "{case}");
        assert!(!create_off(&rt), "{case}");
        assert_eq!(rt.wake_deadline(), None, "{case}");
        let next = send_id(&rt);
        assert_ne!(next, id, "{case}: a refusal needs a new id");
        // Past the run of clicks the first press began, so this one is a
        // press of its own.
        rt.frame(0.6);
        press(&mut rt, super::super::CREATE);
        assert_eq!(
            sent(&rt),
            [
                creation(TITLE, true, &invitees, &id),
                creation(TITLE, true, &invitees, &next)
            ],
            "{case}"
        );
    }
}

// A form closed during its wait, or while its request is out, and opened
// again is a new form: no wait, no words, a new id, and Create on at once.
// The closed form's answer, landing later, changes nothing in it.
#[test]
fn neither_the_wait_nor_its_answer_reaches_a_form_opened_again() {
    for case in ["closed during the wait", "closed while sending"] {
        let waits = case == "closed during the wait";
        let mut rt = window(if waits {
            replies(vec![not_ready(60_000)])
        } else {
            made()
        });
        filled_form(&mut rt, 1);
        let id = send_id(&rt);
        if waits {
            press(&mut rt, super::super::CREATE);
            assert!(form(&rt).draft.held(), "{case}");
        } else {
            // The request is on its way; its answer comes after the form
            // closed.
            let pending = id.clone();
            rt.update(move |s, _| {
                let form = super::super::opened(s, FIRST).unwrap();
                form.draft.sent();
                form.sending = Some(pending);
            });
        }
        rt.update(|s, _| s.close_dialog(FIRST));
        settle(&mut rt, 2);
        let invitees = filled_form(&mut rt, 1);
        let fresh = send_id(&rt);
        assert_ne!(fresh, id, "{case}");
        if !waits {
            let answered = id.clone();
            rt.update(move |s, _| {
                let refusal = wire::creation_outcome(not_ready(60_000));
                super::super::finished(s, &answered, TITLE, refusal);
            });
            settle(&mut rt, 2);
        }
        assert!(!form(&rt).draft.held(), "{case}: the wait moved over");
        assert_eq!(fields(&rt).4, None, "{case}: the words moved over");
        assert!(!create_off(&rt), "{case}");
        assert_eq!(fields(&rt).3, fresh, "{case}");
        let before = sent(&rt).len();
        // Past any run of clicks a press on the closed form's Create began
        // at the same place, so this click is a press of its own.
        rt.frame(0.6);
        press(&mut rt, super::super::CREATE);
        assert_eq!(sent(&rt).len(), before + 1, "{case}");
        assert_eq!(
            sent(&rt)[before],
            creation(TITLE, true, &invitees, &fresh),
            "{case}"
        );
        assert!(
            rt.state.windows.get(FIRST).dialog.is_none(),
            "{case}: the made room left its form open"
        );
    }
}

// A wait that ends while another window is active still turns Create on
// and sends nothing; back in the form's window, one press sends the same
// request once.
#[test]
fn a_wait_ending_while_another_window_is_active_sends_nothing() {
    let mut rt = window(replies(vec![not_ready(1_500)]));
    let invitees = filled_form(&mut rt, 1);
    let id = send_id(&rt);
    press(&mut rt, super::super::CREATE);
    assert!(form(&rt).draft.held());
    another_window(&mut rt);
    rest_until_the_wait_ends(&mut rt);
    settle(&mut rt, 6);
    assert_eq!(sent(&rt).len(), 1, "sent at the wait's end");
    assert!(!create_off(&rt));
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    settle(&mut rt, 40);
    press(&mut rt, super::super::CREATE);
    assert_eq!(
        sent(&rt),
        [
            creation(TITLE, true, &invitees, &id),
            creation(TITLE, true, &invitees, &id)
        ]
    );
}
