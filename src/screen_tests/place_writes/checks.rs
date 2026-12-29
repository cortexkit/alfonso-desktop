//! Uninstall in Flow details when the press needs the computer check: what
//! asks it, what passes the gate and when, and what a direct press does to a
//! check still waiting.

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::flows::uninstall_operation;
use alfonso_core::wire::{Link, Op};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::{
    FLOW, Folder, Recorded, button, change_under, click_uninstall_edge, flow_window, flows_read,
    pane_id, physical, settle, tap, wait, wrapped_uninstall,
};
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::{App, FIRST, WindowId};
use crate::views::Component;

/// What the check says for Uninstall on the pinned flow, “Synthetic flow”.
pub(super) const SUMMARY: &str = "Uninstall the automation Synthetic flow";
pub(super) const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
pub(super) const CANCELLED: &str = "Action cancelled.";
pub(super) const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;

/// Has the window's computer checks go to a recorded connection, linked
/// and on epoch 8, and forgets what the gate saw until then.
pub(super) fn record_checks(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
}

pub(super) fn checked_window(folder: &Folder, calls: &Recorded) -> Runtime<App> {
    let mut rt = flow_window(folder, calls.sender(wrapped_uninstall), false);
    record_checks(&mut rt);
    rt
}

pub(super) fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

pub(super) fn asks(rt: &mut Runtime<App>) -> &mut Vec<Asked> {
    &mut recorder(rt).asks
}

/// Each check's words and whether it let the answer stand for later
/// actions, as the connection was given them.
pub(super) fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    asks(rt)
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

pub(super) fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

pub(super) fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

pub(super) fn uninstall_key(rt: &Runtime<App>) -> String {
    format!(
        "flow-{}-uninstall",
        pane_id(&rt.state, Component::FlowDetails)
    )
}

/// A screen reader's press on the Uninstall button, and the frame after it.
pub(super) fn assistive(rt: &mut Runtime<App>) {
    let key = uninstall_key(rt);
    assert!(rt.accessibility_action(&key, Action::Click, None));
    rt.frame(0.);
}

/// Readies Uninstall and confirms it by screen reader, which asks one check.
pub(super) fn open_check(rt: &mut Runtime<App>) {
    let before = asks(rt).len();
    assistive(rt);
    assistive(rt);
    assert_eq!(
        asks(rt).len(),
        before + 1,
        "the confirming press asks one check"
    );
}

pub(super) fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

pub(super) fn declined() -> Outcome {
    Outcome::Declined {
        reason: "person".into(),
        retry_after_ms: None,
    }
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
pub(super) fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    asks(rt)[at].answer(outcome, now)
}

pub(super) fn uninstalled() -> Vec<(Op, Value)> {
    vec![(Op::BasalFlowUninstall, json!({"flow_id": FLOW}))]
}

/// The computer check takes the keyboard: the window stops being active,
/// and waits out the gate's dwell again once it is back.
pub(super) fn away(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
}

pub(super) fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
}

/// Queues a click on the Uninstall button, left or right of its middle.
/// Rune hands it to the button in the window's next frame, after that
/// frame's poll.
pub(super) fn queue_click(rt: &mut Runtime<App>, left: bool) {
    let [x, y, w, h] = button(rt);
    let (x, y) = (x + if left { 8. } else { w - 8. }, y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// The kind of each press that passed the gate for a write.
pub(super) fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

// The press that asks the check passes nothing at the gate and sends
// nothing; the confirmed answer passes the gate once, as a screen reader's
// press, and sends once.
#[test]
fn a_checked_uninstall_passes_the_gate_only_once_its_check_is_confirmed() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    assistive(&mut rt);
    assistive(&mut rt);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert_eq!(
        crate::gate::take_attempted(),
        [],
        "the gate was asked before the check was confirmed"
    );
    assert_eq!(crate::gate::take_authorized(), []);
    settle(&mut rt, 4);
    assert!(calls.requests().is_empty());
    assert_eq!(crate::gate::take_authorized(), []);
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(crate::gate::take_attempted(), [uninstall_operation(FLOW)]);
    assert_eq!(crate::gate::take_authorized(), [uninstall_operation(FLOW)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(calls.requests(), uninstalled());
    assert!(
        !asks(&mut rt)[0].cancelled(),
        "a check that answered was not cancelled"
    );
    settle(&mut rt, 10);
    wait(&mut rt, 1.);
    assert_eq!(calls.requests(), uninstalled(), "sent again");
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), []);
    assert!(rt.state.data.flows.armed.is_none());
}

// The person's own pointer or keyboard writes at once. A screen reader, a
// key with no physical key behind it and a key whose physical code the
// system doesn't know (Rune passes that one on as a key alone) each ask
// one check and pass nothing before its answer.
#[test]
fn each_kind_of_press_asks_one_check_or_writes_at_once() {
    for case in [
        "pointer",
        "physical key",
        "logical key",
        "key without a known physical code",
        "screen reader",
    ] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        for confirming in [false, true] {
            match case {
                "pointer" => click_uninstall_edge(&mut rt, confirming),
                "physical key" => {
                    physical(&mut rt, 'x', true, false);
                    physical(&mut rt, 'x', false, false);
                }
                "logical key" => tap(&mut rt, Key::Text("x".into())),
                "key without a known physical code" => tap(&mut rt, Key::Delete),
                _ => assistive(&mut rt),
            }
        }
        let operation = [uninstall_operation(FLOW)];
        if matches!(case, "pointer" | "physical key") {
            assert_eq!(asks(&mut rt).len(), 0, "{case} asked");
            assert_eq!(crate::gate::take_authorized(), operation, "{case}");
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
            assert_eq!(calls.requests(), uninstalled(), "{case}");
        } else {
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
            assert!(calls.requests().is_empty(), "{case} sent first");
            assert!(answer(&mut rt, 0, confirmed()));
            rt.frame(0.);
            assert_eq!(crate::gate::take_authorized(), operation, "{case}");
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
            assert_eq!(calls.requests(), uninstalled(), "{case}");
        }
        settle(&mut rt, 6);
        assert_eq!(calls.requests(), uninstalled(), "{case} sent again");
        assert!(asks(&mut rt).len() <= 1, "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A held key's repeat, the second click of a double click and anything in
// a window a script drives neither ask nor send.
#[test]
fn a_repeat_a_double_click_or_a_scripted_window_asks_and_sends_nothing() {
    for case in [
        "physical repeat",
        "logical repeat",
        "double click",
        "script",
    ] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = flow_window(&folder, calls.sender(wrapped_uninstall), case == "script");
        record_checks(&mut rt);
        match case {
            "physical repeat" => {
                physical(&mut rt, 'x', true, false);
                physical(&mut rt, 'x', true, true);
            }
            "logical repeat" => {
                tap(&mut rt, Key::Text("x".into()));
                rt.repeat_key(KeyEvent {
                    key: Key::Text("x".into()),
                    mods: Mods::default(),
                });
                rt.frame(0.);
            }
            "double click" => {
                let rect = button(&rt);
                super::click(&mut rt, rect);
                super::click(&mut rt, rect);
            }
            _ => {
                assistive(&mut rt);
                assistive(&mut rt);
                assert!(rt.state.data.flows.armed.is_none(), "a script readied it");
            }
        }
        settle(&mut rt, 4);
        assert_eq!(asks(&mut rt).len(), 0, "{case} asked");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert!(calls.requests().is_empty(), "{case} sent");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// Asking, refusing and ending a check never touch the gate's one held
// authorization: a decline leaves it there to use once. The gate's own
// rule still drops it when the window stops being active, and the check
// gives it no way back.
#[test]
fn a_check_leaves_a_held_authorization_as_it_was() {
    let held = Operation {
        kind: "test.held",
        target: "held".into(),
        choice: String::new(),
    };
    for lost_focus in [false, true] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        if lost_focus {
            // A gate that hears the window come and go, unlike a pinned one.
            rt.update(|s, tx| {
                s.windows.first_mut().gate.unsettle();
                crate::gate::focus(s, true, tx);
            });
            wait(&mut rt, 0.6);
        }
        let seed = held.clone();
        rt.update(move |s, tx| {
            let own = s.authorizes_press(tx.window_key(), "test-held", &seed, Press::Direct);
            assert!(own);
        });
        crate::gate::take_attempted();
        open_check(&mut rt);
        // A second checked press while the first waits is refused.
        assistive(&mut rt);
        assistive(&mut rt);
        assert_eq!(spoken(&mut rt), [(first(&rt), ALREADY_OPEN)]);
        assert_eq!(asks(&mut rt).len(), 1);
        if lost_focus {
            rt.update(|s, tx| crate::gate::focus(s, false, tx));
        }
        assert!(answer(&mut rt, 0, declined()));
        rt.frame(0.);
        assert_eq!(
            spoken(&mut rt),
            [(first(&rt), ALREADY_OPEN), (first(&rt), CANCELLED)]
        );
        let seed = held.clone();
        rt.update(move |s, _| {
            assert_eq!(s.consumes(FIRST, &seed), !lost_focus, "the held press");
            assert!(!s.consumes(FIRST, &seed), "used twice");
        });
        assert_eq!(crate::gate::take_attempted(), []);
        assert!(calls.requests().is_empty());
    }
}

// Only a press that uses the shared computer check can supersede it. A
// separate control in the same window can still use the ordinary gate.
#[test]
fn a_direct_action_outside_the_checked_group_leaves_the_flow_check_open() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    let action = Operation {
        kind: "test.unrelated",
        target: "other".into(),
        choice: String::new(),
    };
    let other = action.clone();
    rt.update(move |s, tx| {
        assert!(s.allows_press(tx.window_key(), "other", &other, Press::Direct));
    });
    rt.frame(0.);
    assert_eq!(crate::gate::take_authorized(), [action]);
    assert!(!asks(&mut rt)[0].closed());
    assert!(calls.requests().is_empty());
    assert!(answer(&mut rt, 0, confirmed()));
    settle(&mut rt, 4);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert_eq!(crate::gate::take_authorized(), [uninstall_operation(FLOW)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(calls.requests(), uninstalled());
}

// While a check waits, readying Uninstall again leaves it open; the
// person's own confirming press then ends it and writes once, and its
// answer does nothing when it comes.
#[test]
fn a_direct_press_during_the_wait_ends_the_check_and_writes_once() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    click_uninstall_edge(&mut rt, true);
    assert!(rt.state.data.flows.armed.is_some());
    assert!(!asks(&mut rt)[0].closed(), "readying again ended the check");
    assert_eq!(crate::gate::take_authorized(), []);
    click_uninstall_edge(&mut rt, false);
    assert!(asks(&mut rt)[0].cancelled());
    assert_eq!(crate::gate::take_authorized(), [uninstall_operation(FLOW)]);
    assert_eq!(admitted(&mut rt), [Press::Direct]);
    assert_eq!(calls.requests(), uninstalled());
    assert!(
        !answer(&mut rt, 0, confirmed()),
        "the old check still waited"
    );
    settle(&mut rt, 6);
    wait(&mut rt, 1.);
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), []);
    assert!(rt.state.data.flows.armed.is_none());
}

// The window has waited out the gate's dwell and the answer has come, but
// the window hasn't passed it through the gate: the person's own press
// queued in the same frame goes first, ends the check and is the only
// write.
#[test]
fn a_direct_press_after_the_dwell_ends_the_check_before_its_answer_is_used() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    away(&mut rt);
    rt.frame(3.);
    back(&mut rt);
    wait(&mut rt, 0.6);
    click_uninstall_edge(&mut rt, true);
    assert!(rt.state.data.flows.armed.is_some());
    assert!(answer(&mut rt, 0, confirmed()));
    queue_click(&mut rt, false);
    rt.frame(0.);
    assert_eq!(admitted(&mut rt), [Press::Direct], "the answer went first");
    assert_eq!(crate::gate::take_authorized(), [uninstall_operation(FLOW)]);
    assert_eq!(calls.requests(), uninstalled());
    settle(&mut rt, 6);
    wait(&mut rt, 1.);
    assert_eq!(calls.requests(), uninstalled(), "the answer sent again");
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), []);
}

// Inside the dwell after the window comes back, a direct press is refused
// before anything: it neither ends the check nor passes the gate, and the
// check finishes once the dwell is over.
#[test]
fn a_direct_press_inside_the_dwell_leaves_the_check_to_finish() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    click_uninstall_edge(&mut rt, true);
    away(&mut rt);
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(1.);
    back(&mut rt);
    rt.frame(0.2);
    click_uninstall_edge(&mut rt, false);
    assert_eq!(admitted(&mut rt), [], "the refused press passed the gate");
    assert_eq!(crate::gate::take_attempted(), []);
    assert!(calls.requests().is_empty());
    rt.frame(0.4);
    assert_eq!(crate::gate::take_authorized(), [uninstall_operation(FLOW)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(spoken(&mut rt), []);
    assert!(
        rt.state.data.flows.armed.is_none(),
        "the write left Uninstall readied"
    );
}

// Other input queued in the frame that could write makes the write wait for
// one later frame, once: a key held down in that frame doesn't keep it
// waiting, and it passes the gate once.
#[test]
fn other_input_delays_the_write_by_one_frame_only() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    let down = KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    };
    assert!(answer(&mut rt, 0, confirmed()));
    rt.key(down.clone());
    rt.frame(0.);
    assert!(calls.requests().is_empty(), "wrote in the input's frame");
    assert_eq!(admitted(&mut rt), []);
    rt.repeat_key(down.clone());
    rt.frame(1. / 60.);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(calls.requests(), uninstalled());
    rt.key_up(down);
    settle(&mut rt, 6);
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), []);
}

// Input can leave an answer waiting between frames. Neither the ten seconds
// from its arrival nor the original 290 seconds start over when that happens.
#[test]
fn waiting_for_input_does_not_extend_either_confirmation_deadline() {
    for (before, expired) in [(0., false), (0., true), (289., false), (289., true)] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        open_check(&mut rt);
        rt.frame(before);
        // A long headless frame also polls at intermediate timer deadlines.
        // Deliver the buffered answer two milliseconds before the limit, so
        // the next step cannot include a timer poll before the input frame.
        let answered_at = crate::gate::now(&rt.state);
        let left = if before == 0. { 10. } else { 1. };
        rt.frame(left - 0.002);
        let elapsed = |rt: &Runtime<App>| {
            crate::gate::now(&rt.state)
                .duration_since(answered_at)
                .as_secs_f64()
        };
        assert!((elapsed(&rt) - (left - 0.002)).abs() < 0.0001);
        let down = KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        };
        assert!(asks(&mut rt)[0].answer(confirmed(), answered_at));
        rt.key(down.clone());
        rt.frame(0.);
        assert!(calls.requests().is_empty());
        assert_eq!(admitted(&mut rt), []);
        assert_eq!(spoken(&mut rt), []);
        assert!(crate::screen_tests::next_frame_due(&rt));
        rt.key_up(down);
        rt.frame(if expired { 0.003 } else { 0.001 });
        assert_eq!(elapsed(&rt) > left, expired);
        assert_eq!(calls.requests().len(), usize::from(!expired));
        settle(&mut rt, 3);
        if expired {
            assert!(
                calls.requests().is_empty(),
                "late confirmation from {before}s sent"
            );
            assert_eq!(admitted(&mut rt), []);
            assert_eq!(crate::gate::take_authorized(), []);
            assert_eq!(spoken(&mut rt), [(first(&rt), UNAVAILABLE)]);
        } else {
            assert_eq!(
                calls.requests(),
                uninstalled(),
                "confirmation from {before}s"
            );
            assert_eq!(admitted(&mut rt), [Press::Assistive]);
            assert_eq!(spoken(&mut rt), []);
        }
    }
}

// What happens between the input's frame and the next still counts: the
// window leaving the page, or the connection being replaced, writes
// nothing.
#[test]
fn a_write_waiting_one_frame_is_checked_again_in_the_next() {
    for case in ["left the page", "connection replaced"] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        open_check(&mut rt);
        let down = KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        };
        assert!(answer(&mut rt, 0, confirmed()));
        rt.key(down.clone());
        rt.frame(0.);
        assert!(
            calls.requests().is_empty(),
            "{case}: wrote in the input's frame"
        );
        rt.key_up(down);
        rt.update(|s, _| {
            if case == "left the page" {
                s.show_view_keyed("Rooms");
            } else {
                s.data.sign_ins_transport_epoch = Some(9);
                s.screen_reader.recorded.as_mut().unwrap().epoch = 9;
            }
        });
        rt.frame(1. / 60.);
        settle(&mut rt, 4);
        assert!(calls.requests().is_empty(), "{case} sent");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

/// Lands the pinned flow list with the pinned flow changed by `edit`.
fn edit_flow(rt: &mut Runtime<App>, edit: impl Fn(&mut Value) + Copy) {
    rt.update(|s, _| {
        flows_read(s, |flows| {
            flows
                .iter_mut()
                .filter(|flow| flow["flow_id"] == FLOW)
                .for_each(edit)
        })
    });
}

#[test]
fn a_confirmation_click_held_as_the_flow_changes_does_not_uninstall_its_replacement() {
    for changed in [false, true] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        edit_flow(&mut rt, |flow| flow["title"] = "Before".into());
        settle(&mut rt, 4);
        click_uninstall_edge(&mut rt, true);
        wait(&mut rt, 0.6);
        assert!(rt.state.data.flows.armed.is_some());
        let [x, y, w, h] = button(&rt);
        let (x, y) = (x + w - 8., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        assert!(calls.requests().is_empty());
        let title = if changed { "After" } else { "Before" };
        edit_flow(&mut rt, |flow| flow["title"] = title.into());
        settle(&mut rt, 4);
        assert!(crate::screen_tests::top_of(&rt, title).is_some());
        let [a, b, width, height] = button(&rt);
        assert!((a..a + width).contains(&x) && (b..b + height).contains(&y));
        rt.pointer_up(x, y);
        rt.frame(0.);
        if changed {
            assert!(
                calls.requests().is_empty(),
                "the replacement was removed: {:?}",
                calls.requests()
            );
            assert!(crate::gate::take_authorized().is_empty());
            wait(&mut rt, 0.6);
            click_uninstall_edge(&mut rt, false);
        }
        assert_eq!(calls.requests(), uninstalled());
        assert_eq!(admitted(&mut rt), [Press::Direct]);
        assert!(asks(&mut rt).is_empty());
    }
}

// A button drawn for the flow before its copy changed under the same id
// (its first version, or a new title) does nothing when pressed before the
// window draws again; the button drawn after the change acts.
#[test]
fn a_button_drawn_for_an_older_copy_of_the_flow_asks_and_sends_nothing() {
    for (case, assistive_press) in [
        ("a first version", true),
        ("a new title", true),
        ("a first version", false),
    ] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        change_under(&mut rt, Component::FlowDetails, |s| {
            flows_read(s, |flows| {
                for flow in flows.iter_mut().filter(|flow| flow["flow_id"] == FLOW) {
                    flow.as_object_mut().unwrap().remove("version");
                }
            })
        });
        if assistive_press {
            assistive(&mut rt);
        } else {
            click_uninstall_edge(&mut rt, true);
        }
        assert!(rt.state.data.flows.armed.is_some());
        crate::gate::take_attempted();
        edit_flow(&mut rt, |flow| {
            flow.as_object_mut().unwrap().remove("version");
            if case == "a first version" {
                flow["version"] = 0.into();
            } else {
                flow["title"] = "Renamed flow".into();
            }
        });
        if assistive_press {
            let key = uninstall_key(&rt);
            assert!(rt.accessibility_action(&key, Action::Click, None));
            rt.frame(0.);
        } else {
            queue_click(&mut rt, false);
            rt.frame(0.);
        }
        assert_eq!(asks(&mut rt).len(), 0, "{case}: the old button asked");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert!(calls.requests().is_empty(), "{case}: the old button sent");
        settle(&mut rt, 4);
        if assistive_press {
            assistive(&mut rt);
            let summary = if case == "a new title" {
                "Uninstall the automation Renamed flow"
            } else {
                SUMMARY
            };
            assert_eq!(summaries(&mut rt), [(summary.to_owned(), false)], "{case}");
            assert!(answer(&mut rt, 0, confirmed()));
            rt.frame(0.);
        } else {
            click_uninstall_edge(&mut rt, false);
        }
        assert_eq!(calls.requests(), uninstalled(), "{case}");
    }
}

// The real button still works after a check ended: a fresh pair of
// presses asks a new check, which sends once confirmed.
#[test]
fn after_a_declined_check_a_fresh_press_asks_again_and_writes() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    assert!(answer(&mut rt, 0, declined()));
    rt.frame(0.);
    assert_eq!(spoken(&mut rt), [(first(&rt), CANCELLED)]);
    settle(&mut rt, 4);
    open_check(&mut rt);
    assert_eq!(
        summaries(&mut rt),
        [(SUMMARY.to_owned(), false), (SUMMARY.to_owned(), false)]
    );
    assert!(answer(&mut rt, 1, confirmed()));
    rt.frame(0.);
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(crate::gate::take_authorized(), [uninstall_operation(FLOW)]);
    assert_eq!(spoken(&mut rt), [(first(&rt), CANCELLED)]);
}
