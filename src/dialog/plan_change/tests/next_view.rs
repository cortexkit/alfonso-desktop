//! The button beside Apply now that applies the plan at the runner's next
//! context reduction, in a window, against Prefrontal's recorded replies:
//! when it is drawn, the one request a press sends, what each answer
//! shows, and that a press drawn for something else sends nothing.

use std::rc::{Rc, Weak};

use alfonso_core::model::AgentState;
use alfonso_core::wire::Op;
use alfonso_core::wire::plan_change::{Applies, ApplyMode, Waiting, flush, flush_next_view};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::draw::{ANSWER, BY_ITSELF};
use super::super::{APPLY, NEXT_VIEW, NextViewPressed, Read, apply_next_view};
use super::{
    Calls, admitted, confirm, drawn, find, flushes, opened, press_on, record_checks, settle,
    settled, show_fleet_plan, summaries, wait_for, write_after_the_dwell,
};
use crate::state::App;
use crate::ui::action::Painted;

const OFFERED: &str = "Apply on next context reduction";
/// What the computer check is told the next-view button does.
const SUMMARY: &str =
    "Apply the selected Fonso\u{2019}s pending plan at its next context reduction";

/// What the recorded Prefrontal reads as waiting.
#[derive(Clone, Copy)]
enum Reads {
    /// `pending-next-view.json` as it read before the request was made:
    /// the runner can take it, and it isn't set yet.
    Offered,
    /// `pending-next-view.json` as recorded: already set.
    Set,
    /// `pending-tool-schema.json`: the runner can't take it.
    Unsupported,
}

/// What the recorded Prefrontal answers to the next-view request.
#[derive(Clone, Copy)]
enum Answers {
    Accepted,
    AlreadySet,
    Unsupported,
    Changed,
}

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn reply_of(sample: &Value) -> Value {
    sample
        .get("reply")
        .or_else(|| sample["replies"].get(0))
        .unwrap()
        .clone()
}

fn wrapped(reply: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": reply })).unwrap()
}

fn refusal(text: &str) -> CallError {
    CallError::Module(serde_json::from_value(reply_of(&sample(text))).unwrap())
}

/// The reply read for `reads`, with its deadline six hours after `now`:
/// the samples' own deadline lies in 1970.
fn read_reply(reads: Reads, now: i64) -> Value {
    let mut reply = reply_of(&sample(match reads {
        Reads::Offered | Reads::Set => {
            include_str!("../../../../fixtures/plan-change-view-v1/pending-next-view.json")
        }
        Reads::Unsupported => {
            include_str!("../../../../fixtures/plan-change-view-v1/pending-tool-schema.json")
        }
    }));
    if let Reads::Offered = reads {
        reply["apply_mode"] = json!("free_points");
    }
    reply["pending_generation"] = json!(1);
    reply["next_view_at_ms"] = json!(now + 6 * 3_600_000);
    reply
}

fn answer(answers: Answers, params: &Value) -> Result<Vec<u8>, CallError> {
    if params.get("when").is_none() {
        // Apply now, unchanged beside the new button.
        return Ok(wrapped(reply_of(&sample(include_str!(
            "../../../../fixtures/plan-change-view-v1/flush-idle.json"
        )))));
    }
    match answers {
        Answers::Accepted => Ok(wrapped(reply_of(&sample(include_str!(
            "../../../../fixtures/plan-change-view-v1/flush-next-view.json"
        ))))),
        Answers::AlreadySet => Ok(wrapped(reply_of(&sample(include_str!(
            "../../../../fixtures/runner-head-flush-v1/already_pending_next_view.json"
        ))))),
        Answers::Unsupported => Err(refusal(include_str!(
            "../../../../fixtures/plan-change-view-v1/flush-next-view-unsupported.json"
        ))),
        Answers::Changed => Err(refusal(include_str!(
            "../../../../fixtures/plan-change-view-v1/flush-pending-changed.json"
        ))),
    }
}

/// The fleet row's plan of generation 1, waiting for free points, or set
/// for the next context reduction.
fn row_plan(set: bool, since: i64) -> Waiting {
    Waiting {
        pending: 1,
        pending_generation: Some(1),
        apply_mode: Some(if set {
            ApplyMode::NextView
        } else {
            ApplyMode::FreePoints
        }),
        since_ms: Some(since),
        applies: Some(Applies::Rebuild),
        model_change: Some(false),
        internal_only: Some(false),
    }
}

/// A window on the sample with one hosted, idle Alfonso shown alone, for
/// whom generation 1 of a newer plan waits, with its dialog open on what
/// `reads` says and its gate settled.
fn window(reads: Reads, answers: Answers) -> (Runtime<App>, String, Calls) {
    let mut rt = crate::screen_tests::window_of((1200., 820.));
    let calls = Calls::default();
    let record = calls.clone();
    rt.update(|s, _| {
        let id = crate::dialog::agent_scenes::agent(s, true);
        *s.windows.first_mut().focus = id.clone();
        super::super::scenes::pane_and_chat(s, &id);
        let now = s.model.now;
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.state = AgentState::Idle;
            agent.plan = Some(row_plan(matches!(reads, Reads::Set), now - 60_000));
        }
        let read = wrapped(read_reply(reads, now));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.0.borrow_mut().push((op, params.clone()));
            match op {
                Op::CoreRunnerHeadPendingChanges => Ok(read.clone()),
                Op::CoreRunnerHeadFlush => answer(answers, &params),
                other => panic!("unexpected request: {}", other.name()),
            }
        }));
    });
    settle(&mut rt, 3);
    let id = rt.state.windows.first().focus.clone();
    open(&mut rt, &id);
    settled(&mut rt);
    (rt, id, calls)
}

fn open(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, tx| super::super::open(s, id, tx));
    wait_for(rt, "what waits read", |rt| {
        matches!(opened(rt).read, Read::Shown { .. }) && shown(rt, APPLY)
    });
}

fn shown(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn label(rt: &Runtime<App>, key: &str) -> Option<String> {
    find(rt, key).label
}

/// Every flush sent so far, by its params.
fn sent(calls: &Calls) -> Vec<Value> {
    calls.of(Op::CoreRunnerHeadFlush)
}

fn name(rt: &Runtime<App>, id: &str) -> String {
    rt.state.agent(id).unwrap().name.clone()
}

/// Presses the next-view button and waits for its answer's line.
fn press_and_wait(rt: &mut Runtime<App>, line: &str) {
    press_on(rt, NEXT_VIEW);
    wait_for(rt, line, |rt| drawn(rt, line));
}

/// The one request a press may send.
fn next_view_request(id: &str) -> Value {
    json!({ "agent_id": id, "pending_generation": 1, "when": "next_view" })
}

#[test]
fn the_button_shows_beside_apply_now_only_while_the_runner_can_take_it() {
    let (rt, _, calls) = window(Reads::Offered, Answers::Accepted);
    assert_eq!(label(&rt, NEXT_VIEW).as_deref(), Some(OFFERED));
    assert_eq!(label(&rt, APPLY).as_deref(), Some("Apply now"));
    assert!(sent(&calls).is_empty(), "drawing it sent something");

    let (rt, _, _) = window(Reads::Unsupported, Answers::Accepted);
    assert!(!shown(&rt, NEXT_VIEW), "offered where the runner can't");
    assert_eq!(label(&rt, APPLY).as_deref(), Some("Apply now"));

    // Already set: the dialog says so, and only Apply now is offered.
    let (rt, id, calls) = window(Reads::Set, Answers::Accepted);
    assert!(!shown(&rt, NEXT_VIEW), "offered again once set");
    let set = format!(
        "Applies at {}\u{2019}s next context reduction.",
        name(&rt, &id)
    );
    assert!(drawn(&rt, &set));
    assert!(shown(&rt, BY_ITSELF));
    assert_eq!(label(&rt, APPLY).as_deref(), Some("Apply now"));
    assert!(sent(&calls).is_empty());
}

/// One press sends exactly `runner_head.flush {agent_id, when: "next_view",
/// pending_generation}`, once, as the gate let that operation through; the
/// dialog then says it waits, and so do the mark and the pane's line once
/// the fleet row says so. Apply now stays as it was.
#[test]
fn one_press_sends_one_next_view_request_and_the_plan_then_says_it_waits() {
    let (mut rt, id, calls) = window(Reads::Offered, Answers::Accepted);
    crate::gate::take_authorized();
    let set = format!(
        "Applies at {}\u{2019}s next context reduction.",
        name(&rt, &id)
    );
    press_and_wait(&mut rt, &set);
    settle(&mut rt, 30);
    assert_eq!(sent(&calls), [next_view_request(&id)]);
    assert_eq!(
        crate::gate::take_authorized(),
        [flush_next_view(&id, 1).1],
        "the press let through exactly this request"
    );
    assert!(!shown(&rt, NEXT_VIEW), "offered again once accepted");
    assert!(
        find(&rt, BY_ITSELF)
            .text
            .is_some_and(|line| line.starts_with("If none comes by "))
    );
    assert_eq!(label(&rt, APPLY).as_deref(), Some("Apply now"));

    // The fleet row catches up: the same plan, now set. The dialog keeps
    // saying it waits, and the mark and the pane's line say so too.
    let since = rt.state.model.now - 60_000;
    show_fleet_plan(
        &mut rt,
        &id,
        json!({
            "pending": 1, "pending_generation": 1, "apply_mode": "next_view",
            "since_ms": since, "applies": "rebuild", "model_change": false,
            "internal_only": false,
        }),
    );
    assert!(drawn(&rt, &set), "the set plan read as a changed one");
    assert!(drawn(
        &rt,
        "A newer plan waits for the next context reduction"
    ));
    assert!(drawn(&rt, "\u{b7} at next context reduction"));
    assert_eq!(
        label(&rt, "plan-mark").as_deref(),
        Some("A newer plan waits for the next context reduction. Open it.")
    );

    // Apply now still applies it sooner, with its own unchanged request.
    press_on(&mut rt, APPLY);
    wait_for(&mut rt, "Apply now's answer", |rt| {
        label(rt, APPLY).as_deref() == Some("Close")
    });
    assert_eq!(
        sent(&calls),
        [
            next_view_request(&id),
            json!({ "agent_id": id, "pending_generation": 1 })
        ]
    );
    assert_eq!(crate::gate::take_authorized(), [flush(&id, Some(1)).1]);
}

/// A second request while one is set is answered `already_pending`: the
/// dialog shows that state, and nothing more is sent.
#[test]
fn a_second_request_while_one_is_set_shows_it_and_sends_nothing_more() {
    let (mut rt, id, calls) = window(Reads::Offered, Answers::AlreadySet);
    let set = format!(
        "Applies at {}\u{2019}s next context reduction.",
        name(&rt, &id)
    );
    press_and_wait(&mut rt, &set);
    settle(&mut rt, 30);
    assert_eq!(sent(&calls), [next_view_request(&id)]);
    assert!(!shown(&rt, NEXT_VIEW));
}

/// A runner that can't take it, or a plan replaced since it was read, keeps
/// the dialog open with a plain line; nothing is sent again by itself.
#[test]
fn refusals_keep_the_dialog_open_with_a_plain_line_and_send_nothing_again() {
    let (mut rt, id, calls) = window(Reads::Offered, Answers::Unsupported);
    let line = format!(
        "{}\u{2019}s runner can\u{2019}t apply it at the next context reduction right now, so the plan still waits.",
        name(&rt, &id)
    );
    press_and_wait(&mut rt, &line);
    settle(&mut rt, 30);
    assert_eq!(sent(&calls), [next_view_request(&id)]);
    assert!(
        !shown(&rt, NEXT_VIEW),
        "offered again after the runner said no"
    );
    assert_eq!(label(&rt, APPLY).as_deref(), Some("Apply now"));
    assert!(rt.state.windows.first().dialog.is_some());

    let (mut rt, id, calls) = window(Reads::Offered, Answers::Changed);
    press_and_wait(
        &mut rt,
        "The plan changed. Reopen it to review the latest changes.",
    );
    settle(&mut rt, 30);
    assert_eq!(sent(&calls), [next_view_request(&id)]);
    assert!(!shown(&rt, NEXT_VIEW));
    assert_eq!(label(&rt, APPLY).as_deref(), Some("Close"));
    assert!(rt.state.windows.first().dialog.is_some());
    assert!(shown(&rt, ANSWER));
}

/// The next-view button as drawn now.
fn drawn_button(rt: &Runtime<App>) -> Rc<Painted<NextViewPressed>> {
    opened(rt)
        .next_button
        .borrow()
        .last
        .upgrade()
        .expect("the next-view button is drawn")
}

/// Hands a press on `button` to the button's own handler, as Rune would
/// deliver one released on it. A press from no pointer or key goes through
/// the computer check, which the window records.
fn press_with(rt: &mut Runtime<App>, button: &Painted<NextViewPressed>) {
    rt.update(|s, tx| apply_next_view(s, tx, button));
    settle(rt, 3);
}

/// A press drawn for an earlier generation of the plan, or in an earlier
/// opening of the dialog, sends nothing and asks no check; the button as
/// drawn now asks one check and, once confirmed, sends its request once.
#[test]
fn a_press_drawn_for_another_generation_or_opening_sends_nothing() {
    let (mut rt, id, calls) = window(Reads::Offered, Answers::Accepted);
    record_checks(&mut rt);
    let now = drawn_button(&rt);
    let earlier = Painted::bind(
        &mut Weak::new(),
        &mut 0,
        NextViewPressed {
            opening: now.action.opening.clone(),
            action: now.action.action.clone(),
            generation: 0,
        },
        NEXT_VIEW,
    );
    earlier.rect.set(now.rect.get());
    assert!(earlier.painted());
    press_with(&mut rt, &earlier);
    assert!(summaries(&mut rt).is_empty(), "a stale press asked a check");
    assert!(sent(&calls).is_empty(), "a press for generation 0 sent");

    // The dialog opened again: the button drawn in the first opening is
    // not this one's.
    rt.update(|s, tx| super::super::open(s, &id, tx));
    wait_for(&mut rt, "the second opening", |rt| {
        matches!(opened(rt).read, Read::Shown { .. })
            && drawn_button(rt).action.opening != now.action.opening
    });
    press_with(&mut rt, &now);
    assert!(summaries(&mut rt).is_empty(), "a stale press asked a check");
    assert!(
        sent(&calls).is_empty(),
        "a press from the first opening sent"
    );

    let current = drawn_button(&rt);
    press_with(&mut rt, &current);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert!(confirm(&mut rt, 0));
    write_after_the_dwell(&mut rt, &calls, 0);
    assert_eq!(sent(&calls), [next_view_request(&id)]);
    assert_eq!(flushes(&calls), 1);
    assert_eq!(admitted(&mut rt), [alfonso_core::gate::Press::Assistive]);
}
