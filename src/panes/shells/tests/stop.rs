//! Window tests of Stop on a Shells row: where it shows, that only a whole
//! hold sends one stop through the input gate, the pane's key, a screen
//! reader's two activations, and what each answer leaves on the row.

use alfonso_core::gate::Gate;
use alfonso_core::panes::shells::{self as rules, stop_operation};
use rune::accesskit::Action;
use subc_client_rs::CallError;

use super::*;
use crate::source::shells::StopCalls;

const TASK: &str = "bash-0123456789abcdef";

fn card(task: &str) -> String {
    format!("shell-card-{PANE}-{task}")
}

fn stop_key(task: &str) -> String {
    format!("shell-stop-{PANE}-{task}")
}

/// A window listing the pinned rows, its gate settled, and the stops it
/// sends recorded and answered with `reply`: none leaves a stop unanswered.
fn listing(
    reply: impl FnMut(&str) -> Option<Result<Vec<u8>, CallError>> + 'static,
) -> (Runtime<App>, String) {
    let (mut rt, agent) = window();
    send(&mut rt, &agent, vec![frame(0), frame(1)], OWN_RUNNING);
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        // A hold runs only in the window the person has in front.
        *s.windows.first_mut().window_active = true;
        Shown::quiet(&mut s.data.shells).stop_calls = Some(StopCalls {
            sent: Vec::new(),
            reply: Box::new(reply),
        });
    });
    crate::gate::take_authorized();
    settle(&mut rt, 2);
    (rt, agent)
}

fn sent(rt: &Runtime<App>) -> Vec<Value> {
    Shown::peek(&rt.state.data.shells)
        .stop_calls
        .as_ref()
        .unwrap()
        .sent
        .clone()
}

fn centre(rect: [f32; 4]) -> (f32, f32) {
    (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.)
}

/// The pointer rests on `task`'s row, until its Stop shows.
fn point_at(rt: &mut Runtime<App>, task: &str) -> [f32; 4] {
    let (x, y) = centre(rect_of(rt, &card(task)).expect("the row is drawn"));
    rt.pointer_move(x, y);
    reached(
        rt,
        |rt| rect_of(rt, &stop_key(task)).is_some(),
        "Stop on the pointed row",
    );
    rect_of(rt, &stop_key(task)).unwrap()
}

/// `seconds` on the window's clock, a twentieth of a second a frame.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 20.).round() as usize {
        rt.frame(0.05);
    }
}

/// AFT's answer `result`, with `task`'s pinned row as `change` leaves it.
fn answer(result: &str, change: impl Fn(&mut Value)) -> Vec<u8> {
    let sample: Value = serde_json::from_str(WATCH).unwrap();
    let mut row = sample["reply"][0]["rows"][0].clone();
    assert_eq!(row["task_id"], TASK);
    row["revision"] = json!(2);
    change(&mut row);
    serde_json::to_vec(&json!({"result": {"result": result, "row": row}})).unwrap()
}

fn stopped_by_person(row: &mut Value, reason: &str, exit: Option<i64>) {
    row["state"] = json!("ended");
    row["ended_at_ms"] = json!(row["started_at_ms"].as_i64().unwrap() + 12_000);
    row["end_reason"] = json!(reason);
    row["stopped_by"] = json!("person");
    if let Some(code) = exit {
        row["exit"] = json!({"code": code});
    }
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

#[test]
fn stop_shows_only_on_the_running_row_pointed_at_or_picked() {
    let (mut rt, _) = listing(|_| None);
    assert!(rect_of(&rt, &stop_key(TASK)).is_none(), "Stop at rest");
    let stop = point_at(&mut rt, TASK);
    assert_eq!([stop[2], stop[3]], [24., 24.]);
    let row = rect_of(&rt, &card(TASK)).unwrap();
    // At the row's right end, centred on its height.
    assert!(row[0] + row[2] - (stop[0] + stop[2]) < 12.);
    assert!((centre(row).1 - centre(stop).1).abs() < 1.);
    assert_eq!(
        label_of(&rt, &stop_key(TASK)).as_deref(),
        Some("Hold to stop")
    );
    // The pointer leaves: Stop goes.
    rt.pointer_move(1., 1.);
    reached(
        &mut rt,
        |rt| rect_of(rt, &stop_key(TASK)).is_none(),
        "Stop gone with the pointer",
    );
    // Reached from the keyboard instead.
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(PANE)));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    let picked = rt.state.windows.first().panes.shells.selection(PANE).cursor;
    let task = super::super::listed(&rt.state, &agent(&rt), Tab::Own)[picked.unwrap()]
        .task_id
        .clone();
    reached(
        &mut rt,
        |rt| rect_of(rt, &stop_key(&task)).is_some(),
        "Stop on the picked row",
    );
    // An ended row offers none, pointed at or not.
    let (mut rt, agent) = listing(|_| None);
    send(&mut rt, &agent, vec![frame(3), frame(4)], OWN_RUNNING);
    let ended = "bash-3123456789abcdef";
    let (x, y) = centre(rect_of(&rt, &card(ended)).unwrap());
    rt.pointer_move(x, y);
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &stop_key(ended)).is_none());
}

/// The hold is Stop on a reply's: nothing before a second and a half, one
/// stop of exactly the pressed command after, through the input gate, and
/// holding Stop doesn't open the row's call.
#[test]
fn a_whole_hold_sends_one_stop_through_the_gate_and_an_early_release_none() {
    let (mut rt, _) = listing(|_| None);
    let stop = point_at(&mut rt, TASK);
    let (x, y) = centre(stop);
    // Let go early: nothing is sent.
    rt.pointer_down(x, y);
    rt.frame(0.);
    pass(&mut rt, 0.5);
    assert!(
        rt.state
            .windows
            .first()
            .holds
            .progress(&rules::stop_hold_key(TASK))
            .is_some(),
        "the hold shows its progress"
    );
    rt.pointer_up(x, y);
    rt.frame(0.);
    pass(&mut rt, 2.);
    assert!(sent(&rt).is_empty(), "an early release sent a stop");
    assert_eq!(crate::gate::take_authorized(), [stop_operation(TASK)]);

    rt.pointer_down(x, y);
    rt.frame(0.);
    pass(&mut rt, 1.45);
    assert!(sent(&rt).is_empty(), "stopped before a second and a half");
    pass(&mut rt, 0.25);
    assert_eq!(sent(&rt), [json!({"task_id": TASK})]);
    assert_eq!(crate::gate::take_authorized(), [stop_operation(TASK)]);
    rt.pointer_up(x, y);
    rt.frame(0.);
    pass(&mut rt, 2.);
    assert_eq!(sent(&rt).len(), 1, "the stop went again");
    assert!(
        !matches!(
            Shown::peek(&rt.state.windows.first().dialog),
            Some(Dialog::Call(_))
        ),
        "holding Stop opened the row's call"
    );
    // While it is unanswered the square dims, the row says so, and Stop
    // takes no press.
    assert_eq!(label_of(&rt, &stop_key(TASK)).as_deref(), Some("Stopping"));
    assert!(top_of(&rt, "Stopping\u{2026}").is_some());
    rt.pointer_down(x, y);
    rt.frame(0.);
    pass(&mut rt, 2.);
    rt.pointer_up(x, y);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn a_hold_starts_only_through_the_gate() {
    let (mut rt, _) = listing(|_| None);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    let (x, y) = centre(point_at(&mut rt, TASK));
    rt.pointer_down(x, y);
    rt.frame(0.);
    pass(&mut rt, 2.);
    rt.pointer_up(x, y);
    assert!(sent(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn holding_x_on_the_picked_row_stops_its_command() {
    let (mut rt, agent) = listing(|_| None);
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(PANE)));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    let at = rt
        .state
        .windows
        .first()
        .panes
        .shells
        .selection(PANE)
        .cursor
        .unwrap();
    let task = super::super::listed(&rt.state, &agent, Tab::Own)[at]
        .task_id
        .clone();
    let x = KeyEvent {
        key: Key::Text(rules::STOP_KEY.into()),
        mods: Mods::default(),
    };
    // Let go early: nothing.
    rt.key(x.clone());
    pass(&mut rt, 0.5);
    rt.key_up(x.clone());
    pass(&mut rt, 2.);
    assert!(sent(&rt).is_empty());
    rt.key(x.clone());
    pass(&mut rt, 1.7);
    assert_eq!(sent(&rt), [json!({"task_id": task})]);
    rt.key_up(x);
    pass(&mut rt, 1.);
    assert_eq!(sent(&rt).len(), 1);
}

/// A screen reader can't hold: its first activation readies Stop and says
/// so. At the second the computer asks the person, and the one after their
/// answer stops the command, once.
#[test]
fn a_screen_reader_stops_once_the_person_confirmed_it() {
    let (mut rt, _) = listing(|_| None);
    point_at(&mut rt, TASK);
    let key = stop_key(TASK);
    assert!(rt.accessibility_action(&key, Action::Click, None));
    settle(&mut rt, 2);
    assert!(sent(&rt).is_empty(), "one activation stopped the command");
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(label_of(&rt, &key).as_deref(), Some(rules::STOP_READY));
    crate::source::screen_reader::played::person_agrees(&mut rt);
    assert!(rt.accessibility_action(&key, Action::Click, None));
    settle(&mut rt, 2);
    assert!(sent(&rt).is_empty(), "stopped before it was confirmed");
    assert!(rt.accessibility_action(&key, Action::Click, None));
    settle(&mut rt, 2);
    assert_eq!(sent(&rt), [json!({"task_id": TASK})]);
    assert_eq!(crate::gate::take_authorized(), [stop_operation(TASK)]);
}

/// Each answer as the row then reads: the person's stop ended it, or AFT
/// couldn't confirm it, or it holds no such command, or refused.
#[test]
fn each_answer_shows_on_the_row() {
    let hold = |rt: &mut Runtime<App>| {
        let (x, y) = centre(point_at(rt, TASK));
        rt.pointer_down(x, y);
        rt.frame(0.);
        pass(rt, 1.7);
        rt.pointer_up(x, y);
        rt.pointer_move(1., 1.);
        settle(rt, 3);
    };
    let (mut rt, _) = listing(|_| {
        Some(Ok(answer("stopped", |row| {
            stopped_by_person(row, "killed", Some(137))
        })))
    });
    hold(&mut rt);
    assert!(top_of(&rt, "Stopped by you").is_some());
    assert!(rect_of(&rt, &stop_key(TASK)).is_none());

    let (mut rt, _) = listing(|_| {
        Some(Ok(answer("stop_unconfirmed", |row| {
            stopped_by_person(row, "lost", None)
        })))
    });
    hold(&mut rt);
    assert!(top_of(&rt, rules::UNCONFIRMED).is_some());
    let (x, y) = centre(rect_of(&rt, &card(TASK)).unwrap());
    rt.pointer_move(x, y);
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, &stop_key(TASK)).is_none(),
        "Stop offered again"
    );

    // `not_found` for a row the watch still shows running.
    let not_found =
        serde_json::to_vec(&json!({"result": {"result": "not_found", "task_id": TASK}})).unwrap();
    let (mut rt, _) = listing(move |_| Some(Ok(not_found.clone())));
    hold(&mut rt);
    assert!(top_of(&rt, rules::NOT_FOUND).is_some());
    point_at(&mut rt, TASK);
    assert_eq!(
        label_of(&rt, &stop_key(TASK)).as_deref(),
        Some("Hold to stop")
    );

    let (mut rt, _) = listing(|_| {
        Some(Err(CallError::Module(
            serde_json::from_value(json!({"code": "shells_read_only", "message": "read only"}))
                .unwrap(),
        )))
    });
    hold(&mut rt);
    assert!(
        top_of(
            &rt,
            "Couldn\u{2019}t stop it. This computer didn\u{2019}t let this app stop commands."
        )
        .is_some()
    );
}

/// A build server's job not confirmed within AFT's wait stays dimmed and
/// names its server until the watch shows its end.
#[test]
fn a_pending_stop_waits_for_the_watch() {
    let (mut rt, agent) = listing(|_| Some(Ok(answer("stop_pending", |_| {}))));
    let (x, y) = centre(point_at(&mut rt, TASK));
    rt.pointer_down(x, y);
    rt.frame(0.);
    pass(&mut rt, 1.7);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Stopping\u{2026}").is_some());
    let stops = |rt: &Runtime<App>| Shown::peek(&rt.state.data.shells).stops().of(TASK).cloned();
    assert_eq!(stops(&rt), Some(rules::Asked::Stopping));
    let mut row = serde_json::from_slice::<Value>(&answer("stopped", |row| {
        stopped_by_person(row, "killed", None)
    }))
    .unwrap()["result"]["row"]
        .clone();
    row["revision"] = json!(3);
    let ended = shells::watch_frame(
        &serde_json::to_vec(&json!({"type": "upsert", "row": row, "cursor": "ended"})).unwrap(),
    )
    .unwrap();
    send(&mut rt, &agent, vec![ended], "Stopped by you");
    assert_eq!(stops(&rt), None);
}
