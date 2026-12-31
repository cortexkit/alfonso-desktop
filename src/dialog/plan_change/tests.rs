//! The plan-change dialog in a window: opening it from the mark and from the
//! Alfonso pane, its keys, and Apply now, against recorded replies.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::{Gate, Press};
use alfonso_core::model::AgentState;
use alfonso_core::wire::plan_change::{Applies, Waiting};
use alfonso_core::wire::residence::Residence;
use alfonso_core::wire::{Link, Op};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use rune::accesskit::Action;
use rune::{ElementInfo, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;
use subc_client_rs::CallError;

use super::{APPLY, Apply, Read};
use crate::dialog::Dialog;
use crate::screen_tests::{click, physical_return, press_return, settle, window_of};
use crate::shown::ShownBy;
use crate::source::Data;
use crate::source::screen_reader::Recorder;
use crate::state::App;

const PENDING: &str =
    include_str!("../../../fixtures/runner-head-flush-v1/pending-tools-and-text.json");
const RUNNING: &str = include_str!("../../../fixtures/plan-change-view-v1/flush-running.json");
const IDLE: &str = include_str!("../../../fixtures/plan-change-view-v1/flush-idle.json");

#[test]
fn plan_mark_leaves_room_for_the_model_then_shows_only_its_dot() {
    const WORDS: &str = alfonso_core::panes::plan_change::MARK;
    for (pane_width, dot_only) in [(420., false), (202., true)] {
        let mut rt = window_of((840., 720.));
        rt.update(|s, _| super::scenes::plan_composer(s, pane_width));
        let element = |rt: &Runtime<App>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        };
        for _ in 0..60 {
            rt.frame(1. / 60.);
            if let Some(mark) = element(&rt, "plan-mark")
                && (mark.help.as_deref() == Some(WORDS))
                && element(&rt, "plan-mark-words").is_none() == dot_only
                && element(&rt, "model-mark").is_some()
            {
                break;
            }
        }
        let mark = element(&rt, "plan-mark").expect("plan mark");
        let model = element(&rt, "model").expect("model control");
        let send = element(&rt, "composer-buttons").expect("composer buttons");
        if let Some(name) = element(&rt, "model-words") {
            assert!(name.text_cut, "the long model’s name should give way");
            assert!(name.rect[0] + name.rect[2] <= mark.rect[0]);
        } else {
            assert!(
                dot_only,
                "the model name should appear beside the full mark"
            );
        }
        assert!(model.rect[0] + model.rect[2] <= mark.rect[0]);
        assert!(mark.rect[0] + mark.rect[2] <= send.rect[0]);
        assert_eq!(element(&rt, "plan-mark-words").is_none(), dot_only);
        if dot_only {
            let composer = rt
                .elements()
                .into_iter()
                .find(|e| {
                    !e.exiting
                        && e.key
                            .as_deref()
                            .and_then(|key| key.strip_prefix("prompt-"))
                            .is_some_and(|pane| pane.parse::<u64>().is_ok())
                })
                .expect("the composer");
            assert!(
                (145. ..=195.).contains(&composer.rect[2]),
                "{:?}",
                composer.rect
            );
            assert_eq!(mark.label.as_deref(), Some(WORDS));
            assert_eq!(mark.help.as_deref(), Some(WORDS));
            let glyph = element(&rt, "model-mark").expect("the model keeps the provider’s glyph");
            assert_eq!(glyph.visible, glyph.rect, "no clipped provider glyph");
            let full = model.label.as_deref().expect("model’s spoken name");
            assert!(
                full.contains("LongContextMultispectralObservatory"),
                "{full:?}"
            );
            assert_eq!(model.help.as_deref(), Some(full));
            let tree = rt.accessibility_tree();
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.author_id() == Some("plan-mark")
                        && node.label() == Some(WORDS))
            );
        }
    }
}

/// What the recorded Prefrontal answers to Apply now.
#[derive(Clone, Copy)]
enum Flush {
    /// No answer comes back.
    Lost,
    /// Taken while a turn runs.
    Running,
    /// Taken with no turn running.
    Idle,
    /// Refused because a newer plan replaced the one reviewed.
    Changed,
}

#[derive(Clone, Default)]
struct Calls(Rc<RefCell<Vec<(Op, Value)>>>);

impl Calls {
    fn of(&self, op: Op) -> Vec<Value> {
        self.0
            .borrow()
            .iter()
            .filter(|(sent, _)| *sent == op)
            .map(|(_, params)| params.clone())
            .collect()
    }
}

/// A recorded reply, wrapped as Prefrontal's route sends it live.
fn served(sample: &str) -> Vec<u8> {
    let sample: Value = serde_json::from_str(sample).unwrap();
    let reply = sample
        .get("reply")
        .or_else(|| sample["replies"].get(0))
        .unwrap()
        .clone();
    serde_json::to_vec(&json!({ "result": reply })).unwrap()
}

/// A window on the sample with one hosted Alfonso shown alone, for whom a
/// newer plan with three changes waits.
fn window(flush: Flush) -> (Runtime<App>, String, Calls) {
    let mut rt = window_of((1200., 820.));
    let calls = Calls::default();
    let record = calls.clone();
    rt.update(|s, _| {
        let id = crate::dialog::agent_scenes::agent(s, true);
        *s.windows.first_mut().focus = id.clone();
        super::scenes::pane_and_chat(s, &id);
        let since = s.model.now - 60_000;
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.state = AgentState::Idle;
            agent.plan = Some(Waiting {
                pending: 3,
                pending_generation: None,
                apply_mode: None,
                since_ms: Some(since),
                applies: Some(Applies::Rebuild),
                model_change: Some(false),
                internal_only: None,
            });
        }
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.0.borrow_mut().push((op, params.clone()));
            match (op, flush) {
                (Op::CoreRunnerHeadPendingChanges, _) => Ok(served(PENDING)),
                (Op::CoreRunnerHeadFlush, Flush::Lost) => Err(CallError::OutcomeUnknown(
                    std::io::Error::other("recorded lost answer").into(),
                )),
                (Op::CoreRunnerHeadFlush, Flush::Running) => Ok(served(RUNNING)),
                (Op::CoreRunnerHeadFlush, Flush::Idle) => Ok(served(IDLE)),
                (Op::CoreRunnerHeadFlush, Flush::Changed) => Err(CallError::Module(
                    subc_protocol::ErrorBody::new("pending_changed", "recorded refusal"),
                )),
                (other, _) => panic!("unexpected request: {}", other.name()),
            }
        }));
    });
    settle(&mut rt, 3);
    let id = rt.state.windows.first().focus.clone();
    (rt, id, calls)
}

fn find(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = find(rt, key).rect;
    click(rt, rect);
}

fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Draws frames until `done` holds, failing after a second's worth.
fn wait_for(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("waited in vain for {what}");
}

fn shows_changes(rt: &Runtime<App>) -> bool {
    drawn(rt, "new_tool") && drawn(rt, "old_tool")
}

fn open(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, tx| super::open(s, id, tx));
    wait_for(rt, "the changes read", shows_changes);
}

fn settled(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn opened(rt: &Runtime<App>) -> &super::Opened {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::PlanChange(opened)) => opened,
        _ => panic!("the plan-change dialog is open"),
    }
}

fn show_fleet_plan(rt: &mut Runtime<App>, id: &str, plan: Value) {
    rt.update(|s, _| {
        s.model.agents.iter_mut().find(|a| a.id == id).unwrap().plan =
            serde_json::from_value(plan).unwrap();
    });
    settle(rt, 3);
}

fn plan_buttons(rt: &Runtime<App>) -> (bool, bool) {
    let has = |prefix: &str| {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with(prefix)))
    };
    (has("plan-mark"), has("alfonso-plan-"))
}

/// What the computer check is told Apply now does, and the lines the
/// window says when a check ends without a write.
const SUMMARY: &str = "Apply the selected Fonso’s pending plan";
const UNAVAILABLE: &str = "This computer can’t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";
const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;

/// Has the window's computer checks go to a recorded connection, linked
/// and on epoch 8, and forgets what the gate saw until then.
fn record_checks(rt: &mut Runtime<App>) {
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

/// The window of [`window`] with what waits read and shown, its gate
/// settled, and its computer checks recorded.
fn checked(flush: Flush) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window(flush);
    open(&mut rt, &id);
    settled(&mut rt);
    record_checks(&mut rt);
    (rt, id, calls)
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

/// Each check asked, with whether its answer could stand for later actions.
fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    recorder(rt)
        .asks
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

fn spoken(rt: &mut Runtime<App>) -> Vec<&'static str> {
    recorder(rt)
        .spoken
        .iter()
        .map(|(_, words)| *words)
        .collect()
}

/// The kind of each press that passed the gate for a write since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    recorder(rt).asks[at].answer(outcome, now)
}

fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

/// The computer check takes the keyboard: the window stops being active,
/// and waits out the gate's dwell again once it is back.
fn away(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
}

fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
}

/// The person confirms check `at` in the system's own prompt, which had
/// the keyboard, and the window is active again. Whether the window still
/// waited for that answer.
fn confirm(rt: &mut Runtime<App>, at: usize) -> bool {
    away(rt);
    let waiting = answer(rt, at, confirmed());
    back(rt);
    waiting
}

fn flushes(calls: &Calls) -> usize {
    calls.of(Op::CoreRunnerHeadFlush).len()
}

/// After a confirmed answer: nothing is sent in the frame the window comes
/// back in, and one flush goes once the gate's dwell is over.
fn write_after_the_dwell(rt: &mut Runtime<App>, calls: &Calls, before: usize) {
    rt.frame(0.);
    assert_eq!(flushes(calls), before, "sent inside the dwell");
    wait_for(rt, "the flush after the dwell", |_| flushes(calls) > before);
    assert_eq!(flushes(calls), before + 1);
}

/// The operation the gate passes for this Alfonso's flush of the
/// generation the recorded read names.
fn flush_of(id: &str) -> alfonso_core::gate::Operation {
    alfonso_core::wire::plan_change::flush(id, Some(1)).1
}

/// A screen reader's press on Apply now, and the frame after it.
fn assistive(rt: &mut Runtime<App>) {
    assert!(rt.accessibility_action(APPLY, Action::Click, None));
    rt.frame(0.);
}

/// Cmd+Return from the keyboard itself: the physical key goes down, and
/// up again, each with its frame.
fn physical_shortcut(rt: &mut Runtime<App>) {
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Enter,
                mods: cmd,
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Enter,
                mods: cmd,
            },
            None,
        );
        rt.frame(0.);
    }
}

#[test]
fn idle_acceptance_has_next_message_timing_and_no_repeat_shortcut() {
    let (mut rt, id, calls) = window(Flush::Idle);
    open(&mut rt, &id);
    settled(&mut rt);
    press_on(&mut rt, APPLY);
    wait_for(&mut rt, "the receipt", |rt| {
        find(rt, APPLY).label.as_deref() == Some("Close")
    });
    let name = &rt.state.agent(&id).unwrap().name;
    assert!(drawn(&rt, &format!("Applies with {name}’s next message.")));
    assert!(drawn(&rt, "2 changes to tools, 1 to its instructions"));
    assert!(shows_changes(&rt));
    assert!(!drawn(&rt, "Apply now"));
    assert!(
        !rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Applied")))
    );
    press_return(&mut rt, true);
    assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
}

#[test]
fn closing_before_the_watch_catches_up_does_not_offer_the_same_plan_again() {
    let (mut rt, id, calls) = window(Flush::Idle);
    assert_eq!(plan_buttons(&rt), (true, true));
    open(&mut rt, &id);
    settled(&mut rt);
    press_on(&mut rt, APPLY);
    settle(&mut rt, 3);
    press_on(&mut rt, APPLY);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
    assert_eq!(plan_buttons(&rt), (false, false));
    crate::screen_tests::go_in_history(&mut rt, false);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(calls.of(Op::CoreRunnerHeadPendingChanges).len(), 1);
    show_fleet_plan(&mut rt, &id, json!({"pending":4,"applies":"next_run"}));
    assert_eq!(plan_buttons(&rt), (false, false));
    show_fleet_plan(&mut rt, &id, json!({"pending":5,"applies":"rebuild"}));
    assert_eq!(plan_buttons(&rt), (true, true));
}

#[test]
fn both_scheduled_modes_and_the_older_next_run_row_hide_both_buttons() {
    let (mut rt, id, _) = window(Flush::Idle);
    for (mode, timing) in [
        (Value::Null, "next_run"),
        (json!("now"), "next_run"),
        (json!("next_run"), "rebuild"),
    ] {
        show_fleet_plan(
            &mut rt,
            &id,
            json!({"pending":12,"pending_generation":188,"apply_mode":mode,"applies":timing}),
        );
        assert_eq!(plan_buttons(&rt), (false, false), "{mode} / {timing}");
        show_fleet_plan(
            &mut rt,
            &id,
            json!({"pending":13,"pending_generation":189,"apply_mode":"free_points","applies":"rebuild"}),
        );
        assert_eq!(plan_buttons(&rt), (true, true));
    }
}

#[test]
fn a_plan_already_queued_by_another_window_cannot_be_applied_by_shortcut() {
    let (mut rt, id, calls) = window(Flush::Idle);
    open(&mut rt, &id);
    settled(&mut rt);
    record_checks(&mut rt);
    show_fleet_plan(&mut rt, &id, json!({"pending":12,"applies":"next_run"}));
    press_return(&mut rt, true);
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    // The dialog refused the press itself, before any computer check.
    assert!(summaries(&mut rt).is_empty());
}

#[test]
fn a_scheduled_detail_blocks_the_shortcut_even_before_the_fleet_update() {
    let (mut rt, id, calls) = window(Flush::Idle);
    let record = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.0.borrow_mut().push((op, params.clone()));
            let mut answer: Value = serde_json::from_slice(&served(PENDING)).unwrap();
            answer["result"]["apply_mode"] = json!("next_run");
            Ok(serde_json::to_vec(&answer).unwrap())
        }));
    });
    open(&mut rt, &id);
    settled(&mut rt);
    record_checks(&mut rt);
    press_return(&mut rt, true);
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    assert!(summaries(&mut rt).is_empty());
    key(&mut rt, Key::Escape);
    assert_eq!(plan_buttons(&rt), (false, false));
}

#[test]
fn a_dialog_cannot_flush_before_the_review_or_after_the_generation_changes() {
    let (mut rt, id, calls) = window(Flush::Idle);
    let changed = |version| json!({"pending":3,"pending_generation":version,"apply_mode":"free_points","applies":"rebuild"});
    show_fleet_plan(&mut rt, &id, changed(1));
    settled(&mut rt);
    record_checks(&mut rt);
    let mut replies = Vec::new();
    rt.update(|s, tx| {
        super::open(s, &id, tx);
        replies = std::mem::take(&mut s.data.agent_dialogs.replies);
    });
    press_return(&mut rt, true);
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    rt.update(move |s, _| s.data.agent_dialogs.replies.extend(replies));
    wait_for(&mut rt, "the changes read", shows_changes);
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
    show_fleet_plan(&mut rt, &id, changed(2));
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Close"));
    press_return(&mut rt, true);
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    // Neither press reached a computer check: the dialog had nothing to
    // apply.
    assert!(summaries(&mut rt).is_empty());
    key(&mut rt, Key::Escape);
    assert_eq!(plan_buttons(&rt), (true, true));
}

#[test]
fn two_windows_share_the_receipt_even_if_the_sender_closes_before_it_arrives() {
    let (mut rt, id, calls) = window(Flush::Idle);
    show_fleet_plan(
        &mut rt,
        &id,
        json!({"pending":1,"pending_generation":1,"applies":"rebuild"}),
    );
    open(&mut rt, &id);
    settled(&mut rt);
    rt.update(|s, _| s.open_test_window("b"));
    rt.set_window_key(Some("b"));
    rt.update(|s, tx| {
        super::open(s, &id, tx);
        crate::dialog::poll_agent_dialogs(s, tx);
        assert!(
            super::opened_mut(s, tx.window_key())
                .is_some_and(|o| matches!(o.read, Read::Shown { .. }))
        );
    });
    rt.set_window_key(None);
    // Cmd+Return from the keyboard itself, which writes at once with no
    // computer check. The window's polls are held for the frames that take
    // the key, so the recorder's immediate answer stays queued, as an
    // answer still on its way does, until the sender has closed.
    rt.state.test_layout_only = true;
    physical_shortcut(&mut rt);
    rt.update(|s, tx| {
        assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
        assert_eq!(s.data.agent_dialogs.replies.len(), 1);
        s.close_dialog(tx.window_key());
    });
    rt.state.test_layout_only = false;
    rt.set_window_key(Some("b"));
    rt.update(|s, tx| {
        let state = |s: &App| match &*s.windows.get(Some("b")).dialog {
            Some(Dialog::PlanChange(o)) => o.action(s).unwrap(),
            _ => panic!("other review missing"),
        };
        assert_eq!(state(s), super::Apply::Sending);
        crate::dialog::poll_agent_dialogs(s, tx);
        assert_eq!(state(s), super::Apply::Queued { after_turn: false });
    });
    rt.set_window_key(None);
    assert_eq!(
        calls.of(Op::CoreRunnerHeadFlush),
        [json!({"agent_id":id,"pending_generation":1})]
    );
    // The accepted version is 2. A late observation of 1 or 2 cannot
    // revive the buttons, but 3 is a new choice even with the same count.
    for (version, visible) in [(1, false), (2, false), (3, true)] {
        show_fleet_plan(
            &mut rt,
            &id,
            json!({"pending":1,"pending_generation":version,"applies":"rebuild"}),
        );
        assert_eq!(plan_buttons(&rt), (visible, visible));
    }
}

/// Where the keyboard lands when the dialog opens: on its surface.
#[test]
fn plan_change_opening_focus() {
    let (mut rt, id, _) = window(Flush::Idle);
    open(&mut rt, &id);
    rt.update(|_, tx| assert_eq!(tx.focused(), Some(crate::dialog::SURFACE)));
}

/// Going back to the dialog reads what waits again. Once no newer plan
/// waits for the Alfonso, there is nothing to show, and going back to it
/// opens nothing.
#[test]
fn back_reopens_the_dialog_and_reads_again_only_while_a_plan_waits() {
    let (mut rt, id, calls) = window(Flush::Idle);
    open(&mut rt, &id);
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    crate::screen_tests::go_in_history(&mut rt, false);
    wait_for(&mut rt, "the changes read again", shows_changes);
    assert_eq!(calls.of(Op::CoreRunnerHeadPendingChanges).len(), 2);
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    rt.update(|s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.plan = None;
        }
    });
    settle(&mut rt, 2);
    crate::screen_tests::go_in_history(&mut rt, false);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "Back opened a plan that no longer waits"
    );
    assert_eq!(calls.of(Op::CoreRunnerHeadPendingChanges).len(), 2);
}

/// The mark opens the actual differences without showing a version count.
#[test]
fn the_mark_in_the_message_box_opens_what_changed_and_reads_it_once() {
    let (mut rt, id, calls) = window(Flush::Idle);
    let mark = find(&rt, "plan-mark");
    assert_eq!(mark.role, "button");
    assert_eq!(mark.label.as_deref(), Some("A newer plan waits. Open it."));
    assert!(drawn(&rt, "New plan") && !drawn(&rt, "\u{b7} 3 changes"));
    click(&mut rt, mark.rect);
    wait_for(&mut rt, "the changes read", shows_changes);
    assert_eq!(
        calls.of(Op::CoreRunnerHeadPendingChanges),
        [json!({ "agent_id": id })]
    );
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    assert!(matches!(opened(&rt).read, Read::Shown { .. }));
    // What it says changed in the instructions shows, opened.
    assert!(drawn(&rt, "New instruction."));
}

/// The line in the Alfonso pane opens the same dialog.
#[test]
fn the_line_in_the_alfonso_pane_opens_what_changed() {
    let (mut rt, _, calls) = window(Flush::Idle);
    let line = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("alfonso-plan-"))
        })
        .expect("the Fonso pane's line about the waiting plan");
    assert_eq!(line.role, "button");
    assert!(drawn(&rt, "A newer plan waits"));
    click(&mut rt, line.rect);
    wait_for(&mut rt, "the changes read", shows_changes);
    assert_eq!(calls.of(Op::CoreRunnerHeadPendingChanges).len(), 1);
}

/// Without the plan on its fleet row, there is no mark.
#[test]
fn no_mark_shows_while_no_plan_waits() {
    let (mut rt, id, _) = window(Flush::Idle);
    rt.update(|s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.plan = None;
        }
    });
    settle(&mut rt, 3);
    assert!(
        rt.elements()
            .into_iter()
            .all(|e| e.exiting || e.key.as_deref() != Some("plan-mark")),
        "a mark with no plan waiting"
    );
}

/// One press sends exactly this Alfonso's flush, once, as the gate let it
/// through. A lost answer says it may have applied and is never sent again
/// by the app; the person may press again.
#[test]
fn apply_now_sends_one_flush_and_never_resends_a_lost_one() {
    let (mut rt, id, calls) = window(Flush::Lost);
    open(&mut rt, &id);
    settled(&mut rt);
    let _ = crate::gate::take_authorized();
    press_on(&mut rt, APPLY);
    wait_for(&mut rt, "the lost answer", |rt| {
        rt.elements().into_iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.ends_with("press Apply now again to make sure."))
        })
    });
    settle(&mut rt, 30);
    assert_eq!(
        calls.of(Op::CoreRunnerHeadFlush),
        [json!({ "agent_id": id, "pending_generation": 1 })]
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(
        authorized,
        [alfonso_core::wire::plan_change::flush(&id, Some(1)).1],
        "the press authorised exactly this Fonso's flush"
    );
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
    press_on(&mut rt, APPLY);
    settle(&mut rt, 3);
    assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 2);
}

/// A window that hasn't settled lets no press through, so nothing is sent.
#[test]
fn apply_now_sends_nothing_without_the_gate_pass() {
    let (mut rt, id, calls) = window(Flush::Idle);
    open(&mut rt, &id);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    press_on(&mut rt, APPLY);
    press_return(&mut rt, true);
    settle(&mut rt, 3);
    assert!(
        calls.of(Op::CoreRunnerHeadFlush).is_empty(),
        "an unsettled window applied the plan"
    );
}

/// While the operating system is asking the person to confirm Apply now,
/// a second shortcut without a physical key must not open another prompt.
/// Confirming the first prompt sends just one request.
#[test]
fn a_second_shortcut_while_the_check_waits_asks_no_other_and_sends_once() {
    let (mut rt, id, calls) = window(Flush::Idle);
    open(&mut rt, &id);
    settled(&mut rt);
    record_checks(&mut rt);
    // Two presses before the window takes the first answer.
    for _ in 0..2 {
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        });
    }
    settle(&mut rt, 3);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert_eq!(spoken(&mut rt), [ALREADY_OPEN]);
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    assert!(confirm(&mut rt, 0));
    write_after_the_dwell(&mut rt, &calls, 0);
    settle(&mut rt, 3);
    assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
}

/// The arrows ring the rows, Return folds the ringed module's
/// instructions, Cmd+Return applies, and the answer says it applies after
/// the running turn; Close then closes.
#[test]
fn the_keys_move_fold_apply_and_close() {
    let (mut rt, id, calls) = window(Flush::Running);
    open(&mut rt, &id);
    settled(&mut rt);
    record_checks(&mut rt);
    key(&mut rt, Key::Down);
    assert_eq!(opened(&rt).rows.picked, Some(0));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_eq!(opened(&rt).rows.picked, Some(2));
    assert!(opened(&rt).rows.is_open(0));
    key(&mut rt, Key::Enter);
    assert!(!opened(&rt).rows.is_open(0));
    assert!(!drawn(&rt, "New instruction."));
    key(&mut rt, Key::Enter);
    assert!(opened(&rt).rows.is_open(0));
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    press_return(&mut rt, true);
    // The shortcut has no physical key behind it: it sends once the
    // computer check is confirmed and the window has waited out the dwell.
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    assert!(confirm(&mut rt, 0));
    let name = rt.state.agent(&id).unwrap().name.clone();
    let applied = format!("Applies with {name}’s next message, after this turn.");
    wait_for(&mut rt, "the applied line", |rt| drawn(rt, &applied));
    assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Close"));
    // A second Cmd+Return after it applied sends nothing more.
    press_return(&mut rt, true);
    settle(&mut rt, 3);
    assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
    assert_eq!(summaries(&mut rt).len(), 1, "asked again after it applied");
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
}

/// Every control has a role and a spoken label.
#[test]
fn every_control_says_what_it_is() {
    let (mut rt, id, _) = window(Flush::Idle);
    open(&mut rt, &id);
    for key in [APPLY, super::SEE_NOW, "plan-module-0"] {
        let control = find(&rt, key);
        assert_eq!(control.role, "button", "{key}");
        assert!(
            control
                .label
                .as_deref()
                .is_some_and(|label| !label.is_empty()),
            "{key}"
        );
    }
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
    assert_eq!(
        find(&rt, super::SEE_NOW).label.as_deref(),
        Some("What it sees now")
    );
}

// The person's own pointer or keyboard sends at once, through the gate as
// a direct press. A screen reader's press and a shortcut with no physical
// key behind it each ask one computer check, which shares nothing of the
// plan, and pass nothing at the gate and send nothing before its answer;
// the confirmed answer passes the gate once, as a screen reader's press,
// after the window has waited out the dwell. Either way exactly one flush
// goes, for the generation the read named, and later frames send no more.
#[test]
fn each_kind_of_press_on_apply_now_asks_one_check_or_writes_at_once() {
    for case in ["pointer", "physical key", "screen reader", "logical key"] {
        let (mut rt, id, calls) = checked(Flush::Idle);
        // The fleet row names no generation: the read alone supplies the
        // one the flush carries.
        let row = rt.state.agent(&id).and_then(|agent| agent.plan.clone());
        assert_eq!(row.and_then(|plan| plan.pending_generation), None);
        match case {
            "pointer" => press_on(&mut rt, APPLY),
            "physical key" => physical_shortcut(&mut rt),
            "screen reader" => assistive(&mut rt),
            _ => press_return(&mut rt, true),
        }
        if matches!(case, "pointer" | "physical key") {
            assert!(summaries(&mut rt).is_empty(), "{case} asked");
            assert_eq!(crate::gate::take_authorized(), [flush_of(&id)], "{case}");
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
            assert_eq!(flushes(&calls), 1, "{case}");
        } else {
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert_eq!(flushes(&calls), 0, "{case} sent before the answer");
            // Waiting for the check marks nothing as sent.
            assert_eq!(opened(&rt).apply, Apply::Ready, "{case}");
            assert!(rt.state.data.plan_submission(&id).is_none(), "{case}");
            assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
            assert!(confirm(&mut rt, 0), "{case}");
            write_after_the_dwell(&mut rt, &calls, 0);
            assert_eq!(crate::gate::take_authorized(), [flush_of(&id)], "{case}");
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
        }
        wait_for(&mut rt, "the receipt", |rt| {
            find(rt, APPLY).label.as_deref() == Some("Close")
        });
        let name = rt.state.agent(&id).unwrap().name.clone();
        assert!(drawn(&rt, &format!("Applies with {name}’s next message.")));
        settle(&mut rt, 30);
        assert_eq!(
            calls.of(Op::CoreRunnerHeadFlush),
            [json!({ "agent_id": id, "pending_generation": 1 })],
            "{case}"
        );
        assert_eq!(crate::gate::take_authorized(), [], "{case} passed again");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "{case}");
        assert!(summaries(&mut rt).len() <= 1, "{case} asked again");
    }
}

// A held key's repeat of the shortcut, and any press in a window a script
// drives, neither ask nor pass the gate nor send.
#[test]
fn a_repeat_or_a_scripted_window_asks_and_sends_nothing() {
    for case in ["repeat", "script: screen reader", "script: pointer"] {
        let (mut rt, _, calls) = checked(Flush::Idle);
        match case {
            "repeat" => {
                rt.repeat_key(KeyEvent {
                    key: Key::Enter,
                    mods: Mods {
                        cmd: true,
                        ..Mods::default()
                    },
                });
                rt.frame(0.);
            }
            _ => {
                rt.update(|s, _| s.windows.first_mut().gate.look_only());
                if case == "script: pointer" {
                    press_on(&mut rt, APPLY);
                } else {
                    assistive(&mut rt);
                }
            }
        }
        settle(&mut rt, 4);
        assert!(summaries(&mut rt).is_empty(), "{case} asked");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert_eq!(flushes(&calls), 0, "{case} sent");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "{case}");
        assert_eq!(opened(&rt).apply, Apply::Ready, "{case}");
    }
}

// A declined check, one whose answer never comes, and one that runs out of
// time each send nothing and pass nothing at the gate. The dialog stays
// open with Apply now ready and no answer of its own; the window says why.
#[test]
fn a_declined_lost_or_late_check_leaves_the_dialog_ready_and_sends_nothing() {
    for (case, words) in [
        ("declined", CANCELLED),
        ("lost", UNAVAILABLE),
        ("deadline", UNAVAILABLE),
    ] {
        let (mut rt, id, calls) = checked(Flush::Idle);
        press_return(&mut rt, true);
        assert_eq!(summaries(&mut rt).len(), 1, "{case}");
        match case {
            "declined" => {
                let declined = Outcome::Declined {
                    reason: "person".into(),
                    retry_after_ms: None,
                };
                assert!(answer(&mut rt, 0, declined), "{case}");
            }
            "lost" => recorder(&mut rt).asks[0].lose(),
            // The check waits 290 seconds for the system's answer.
            _ => {
                rt.frame(291.);
            }
        }
        settle(&mut rt, 10);
        assert_eq!(spoken(&mut rt), [words], "{case}");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(flushes(&calls), 0, "{case} sent");
        assert_eq!(opened(&rt).apply, Apply::Ready, "{case}");
        assert!(rt.state.data.plan_submission(&id).is_none(), "{case}");
        assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
        assert!(opened(&rt).apply.answer("").is_none(), "{case}");
    }
}

// While a check waits, the person's own press on Apply now ends it and
// sends once; the old check's answer does nothing when it comes.
#[test]
fn a_direct_press_while_the_check_waits_ends_it_and_sends_once() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    press_return(&mut rt, true);
    assert_eq!(summaries(&mut rt).len(), 1);
    press_on(&mut rt, APPLY);
    assert!(
        recorder(&mut rt).asks[0].cancelled(),
        "the check still waits"
    );
    assert_eq!(crate::gate::take_authorized(), [flush_of(&id)]);
    assert_eq!(admitted(&mut rt), [Press::Direct]);
    assert_eq!(flushes(&calls), 1);
    assert!(!confirm(&mut rt, 0), "the ended check still waited");
    settle(&mut rt, 60);
    assert_eq!(flushes(&calls), 1, "the old answer sent again");
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), Vec::<&str>::new());
}

// Closing the dialog before the answer ends the check: its answer, even
// confirmed, sends nothing, here or in the dialog opened again for the
// same plan. The new opening sends only for its own press and check.
#[test]
fn an_answer_after_the_dialog_closed_sends_nothing_even_once_it_reopens() {
    for reopen in [false, true] {
        let (mut rt, id, calls) = checked(Flush::Idle);
        let first = opened(&rt).opening.clone();
        press_return(&mut rt, true);
        assert_eq!(summaries(&mut rt).len(), 1);
        key(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().dialog.is_none());
        if reopen {
            open(&mut rt, &id);
            assert_ne!(opened(&rt).opening, first, "the same opening");
        }
        assert!(
            !confirm(&mut rt, 0),
            "reopen {reopen}: the check outlived its dialog"
        );
        settle(&mut rt, 60);
        assert_eq!(flushes(&calls), 0, "reopen {reopen}: sent");
        assert_eq!(crate::gate::take_attempted(), [], "reopen {reopen}");
        assert_eq!(admitted(&mut rt), [], "reopen {reopen}");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "reopen {reopen}");
        if reopen {
            assert_eq!(opened(&rt).apply, Apply::Ready);
            press_return(&mut rt, true);
            assert_eq!(summaries(&mut rt).len(), 2, "the new opening asked afresh");
            assert_eq!(flushes(&calls), 0);
            assert!(confirm(&mut rt, 1));
            write_after_the_dwell(&mut rt, &calls, 0);
            assert_eq!(admitted(&mut rt), [Press::Assistive]);
        }
    }
}

// A newer plan reaching the fleet row while the check waits ends it: the
// answer, confirmed after the change, sends nothing, and the dialog asks
// for a fresh review as it did before.
#[test]
fn a_new_generation_while_the_check_waits_sends_nothing() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    press_return(&mut rt, true);
    assert_eq!(summaries(&mut rt).len(), 1);
    show_fleet_plan(
        &mut rt,
        &id,
        json!({"pending":3,"pending_generation":2,"applies":"rebuild"}),
    );
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Close"));
    assert!(
        !confirm(&mut rt, 0),
        "the check outlived the plan it was for"
    );
    settle(&mut rt, 60);
    assert_eq!(flushes(&calls), 0);
    assert_eq!(crate::gate::take_attempted(), []);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), Vec::<&str>::new());
}

// Moving the ring through the rows, folding and opening a module's
// instructions, the list scrolling to the ringed row and the keyboard
// moving to another control in the dialog leave the check to finish: its
// answer sends once.
#[test]
fn moving_through_the_dialog_while_the_check_waits_leaves_it_to_finish() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    press_return(&mut rt, true);
    assert_eq!(summaries(&mut rt).len(), 1);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_eq!(opened(&rt).rows.picked, Some(2));
    key(&mut rt, Key::Enter);
    assert!(!opened(&rt).rows.is_open(0));
    key(&mut rt, Key::Up);
    rt.update(|_, tx| tx.focus(super::SEE_NOW, false));
    settle(&mut rt, 2);
    assert!(
        !recorder(&mut rt).asks[0].closed(),
        "moving around ended the check"
    );
    assert!(confirm(&mut rt, 0));
    write_after_the_dwell(&mut rt, &calls, 0);
    assert_eq!(crate::gate::take_authorized(), [flush_of(&id)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(spoken(&mut rt), Vec::<&str>::new());
}

/// The second window's key in the tests with two windows.
const B: &str = "b";

/// Opens a second window showing the same plan in its own dialog, with
/// what waits read and its gate settled.
fn second_window(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(|s, tx| {
        *s.windows.get_mut(Some(B)).gate = Gate::settled(crate::gate::now(s));
        super::open(s, id, tx);
        crate::dialog::poll_agent_dialogs(s, tx);
        assert!(
            super::opened_mut(s, tx.window_key())
                .is_some_and(|o| matches!(o.read, Read::Shown { .. }))
        );
    });
    rt.set_window_key(None);
}

// Another window applying the same plan while this window's check waits
// leaves one flush in all: this window's answer, confirmed after it, passes
// nothing and sends nothing. The other window's own press ends the check,
// and so does the flush it sends alone, without its press reaching this
// window's check, since every dialog reads which plan was sent.
#[test]
fn another_window_applying_the_plan_while_the_check_waits_leaves_one_flush() {
    for case in ["its press", "its flush alone"] {
        let (mut rt, id, calls) = checked(Flush::Idle);
        second_window(&mut rt, &id);
        press_return(&mut rt, true);
        assert_eq!(summaries(&mut rt).len(), 1, "{case}");
        rt.set_window_key(Some(B));
        if case == "its press" {
            // Opening the second dialog read the plan but did not yet
            // paint a button in that window for the shortcut to act on.
            settle(&mut rt, 2);
            assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
            physical_shortcut(&mut rt);
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        } else {
            // What the other window's press does once its gate let it through.
            rt.update(|s, tx| {
                let opened = super::opened_mut(s, tx.window_key()).unwrap();
                let (opening, plan) = (opened.opening.clone(), opened.original.clone());
                let (request, _) = alfonso_core::wire::plan_change::flush(&id, Some(1));
                let at = opened.at.clone();
                super::send_flush(
                    s,
                    tx,
                    request,
                    alfonso_core::wire::plan_change::When::Now,
                    plan,
                    opening,
                    at,
                );
            });
        }
        rt.set_window_key(None);
        assert_eq!(flushes(&calls), 1, "{case}");
        // Forget what the other window's press asked of its own gate.
        crate::gate::take_attempted();
        crate::gate::take_authorized();
        settle(&mut rt, 2);
        assert!(
            !confirm(&mut rt, 0),
            "{case}: the check outlived the plan it was for"
        );
        settle(&mut rt, 60);
        assert_eq!(flushes(&calls), 1, "{case}: sent twice");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(spoken(&mut rt), Vec::<&str>::new(), "{case}");
    }
}

/// A fleet update for one Alfonso, with or without a pending plan.
fn fleet_row(agent: &str, plan: Option<Value>) -> Residence {
    let mut row = json!({"agentId": agent,
        "residence": {"harness": "opencode2", "state": "active", "session": "head-session"},
        "activity": "busy"
    });
    if let Some(plan) = plan {
        row["plan"] = plan;
    }
    serde_json::from_value(row).unwrap()
}

type Change = Box<dyn FnOnce(&mut Data)>;

fn change(change: impl FnOnce(&mut Data) + 'static) -> Change {
    Box::new(change)
}

/// Changes reaching `Data` one after another with no poll between them,
/// each handed to the waiting check as the live window's poll hands every
/// arrival, before the model is built again. These windows show the app's
/// built-in design sample, which builds no model from what arrives, so the
/// window's model stays as it was.
fn arrivals(rt: &mut Runtime<App>, changes: Vec<Change>) {
    rt.update(move |s, _| {
        for change in changes {
            change(&mut s.data);
            s.screen_reader.arrived(&s.data, &s.model);
        }
    });
}

/// Ends the test of a check that a change ended: its answer finds nothing
/// waiting, and nothing passes the gate or is sent.
fn ended_without_a_write(rt: &mut Runtime<App>, calls: &Calls, case: &str) {
    settle(rt, 2);
    assert!(!confirm(rt, 0), "{case}: the check still waited");
    settle(rt, 60);
    assert_eq!(flushes(calls), 0, "{case}: sent");
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
    assert_eq!(spoken(rt), Vec::<&str>::new(), "{case}");
}

/// Ends the test of a check that should still hold: its answer sends once.
fn finished_with_one_write(rt: &mut Runtime<App>, calls: &Calls, id: &str, case: &str) {
    settle(rt, 2);
    assert!(confirm(rt, 0), "{case}: the check ended");
    write_after_the_dwell(rt, calls, 0);
    assert_eq!(crate::gate::take_authorized(), [flush_of(id)], "{case}");
    assert_eq!(admitted(rt), [Press::Assistive], "{case}");
}

// The Alfonso's fleet row as the press found it decides the check, beside
// everything the window's model shows: no row at all is not a row naming
// no plan. A row that stays absent, or comes again the same, leaves the
// check to finish. One that appears, goes, or names another plan ends it,
// even while the window's model still offers the same Apply now, and even
// when a later arrival in the same poll puts it back.
#[test]
fn the_fleet_row_as_the_press_found_it_decides_whether_the_check_holds() {
    for (case, absent, holds) in [
        ("absent and unchanged", true, true),
        ("absent, then a row appears", true, false),
        ("present, and the same row again", false, true),
        ("present, then removed", false, false),
        ("present, then naming a plan", false, false),
        ("present, removed and put back", false, false),
    ] {
        let (mut rt, id, calls) = checked(Flush::Idle);
        let row = rt.state.data.residences.rows.get(&id).cloned();
        let row = row.expect("the sample's fleet row");
        assert!(row.plan.is_none(), "the sample's row names no plan");
        if absent {
            rt.update(|s, _| {
                s.data.residences.rows.remove(&id);
            });
        }
        press_return(&mut rt, true);
        assert_eq!(summaries(&mut rt).len(), 1, "{case}");
        let put = |row: Residence| -> Change {
            change(move |data: &mut Data| {
                data.residences.rows.insert(row.agent_id.clone(), row);
            })
        };
        let remove = |id: &str| -> Change {
            let id = id.to_owned();
            change(move |data: &mut Data| {
                data.residences.rows.remove(&id);
            })
        };
        let plan = json!({"pending": 3, "pending_generation": 4, "applies": "rebuild"});
        let changes = match case {
            "absent and unchanged" => vec![put(fleet_row("agent_other", Some(plan)))],
            "absent, then a row appears" | "present, and the same row again" => vec![put(row)],
            "present, then removed" => vec![remove(&id)],
            "present, then naming a plan" => vec![put(fleet_row(&id, Some(plan)))],
            _ => vec![remove(&id), put(row)],
        };
        arrivals(&mut rt, changes);
        settle(&mut rt, 2);
        assert_eq!(
            find(&rt, APPLY).label.as_deref(),
            Some("Apply now"),
            "{case}: the window's model changed"
        );
        if holds {
            finished_with_one_write(&mut rt, &calls, &id, case);
        } else {
            ended_without_a_write(&mut rt, &calls, case);
        }
    }
}

/// Gives the fleet's identity list the names in `names`, by Alfonso id, as
/// the identity read lands them.
fn name_in_fleet(data: &mut Data, names: &[(&str, &str)]) {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let mut reply = fixture[0]["reply"]["result"].clone();
    let entry = reply["agents"][2].clone();
    reply["agents"] = names
        .iter()
        .map(|(id, name)| {
            let mut row = entry.clone();
            row["agentId"] = json!(id);
            row["displayName"] = json!(name);
            row
        })
        .collect();
    let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
    let Presence::Present(agents) = reply.agents else {
        panic!("expected the named identities")
    };
    data.fleet.replace(agents);
}

fn forget_binding(data: &mut Data, id: &str) {
    ShownBy::apply_key(&mut data.bindings, id, |held| {
        held.forget(id);
        true
    });
}

// The Alfonso renamed in the window, its fleet name changed even when put
// back within one poll, or the binding it is read through replaced while
// the check waits: the answer sends nothing.
#[test]
fn a_new_name_or_binding_while_the_check_waits_sends_nothing() {
    for case in [
        "renamed in the window",
        "fleet name changed and put back",
        "binding replaced",
        "binding given and taken back",
    ] {
        let (mut rt, id, calls) = checked(Flush::Idle);
        let name = rt.state.agent(&id).unwrap().name.clone();
        rt.update(|s, _| {
            name_in_fleet(
                &mut s.data,
                &[(id.as_str(), name.as_str()), ("agent_other", "Riley")],
            );
            if case == "binding replaced" {
                s.data.decide_for_test(&id);
            }
        });
        let bound = rt.state.data.binding_number(&id);
        press_return(&mut rt, true);
        assert_eq!(summaries(&mut rt).len(), 1, "{case}");
        let (here, before) = (id.clone(), name.clone());
        match case {
            "renamed in the window" => rt.update(|s, _| {
                let agent = s.model.agents.iter_mut().find(|a| a.id == id).unwrap();
                agent.name = "Renamed".into();
            }),
            "fleet name changed and put back" => {
                let there = here.clone();
                arrivals(
                    &mut rt,
                    vec![
                        change(move |data: &mut Data| {
                            data.fleet.agents.get_mut(&there).unwrap().display_name =
                                "Interim name".into();
                        }),
                        change(move |data: &mut Data| {
                            let agent = data.fleet.agents.get_mut(&here).unwrap();
                            assert_eq!(agent.display_name, "Interim name");
                            agent.display_name = before;
                        }),
                    ],
                );
                assert_eq!(rt.state.data.fleet.name(&id), Some(name.as_str()));
            }
            "binding replaced" => {
                rt.update(|s, _| {
                    forget_binding(&mut s.data, &id);
                    s.data.decide_for_test(&id);
                });
                assert_ne!(rt.state.data.binding_number(&id), bound);
                assert!(bound.is_some());
            }
            _ => {
                assert_eq!(bound, None, "the sample's Alfonso is bound already");
                let there = here.clone();
                arrivals(
                    &mut rt,
                    vec![
                        change(move |data: &mut Data| data.decide_for_test(&there)),
                        change(move |data: &mut Data| forget_binding(data, &here)),
                    ],
                );
                assert_eq!(rt.state.data.binding_number(&id), None);
            }
        }
        ended_without_a_write(&mut rt, &calls, case);
    }
}

// Arrivals that leave this Alfonso as it was leave the check to finish: its
// row and names again, unchanged, and another Alfonso's row, fleet name and
// binding changing.
#[test]
fn the_same_facts_again_or_another_alfonsos_changes_leave_the_check_to_finish() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    let name = rt.state.agent(&id).unwrap().name.clone();
    rt.update(|s, _| {
        name_in_fleet(
            &mut s.data,
            &[(id.as_str(), name.as_str()), ("agent_other", "Riley")],
        )
    });
    press_return(&mut rt, true);
    assert_eq!(summaries(&mut rt).len(), 1);
    let row = rt.state.data.residences.rows.get(&id).cloned().unwrap();
    let (mine, again) = (id.clone(), name.clone());
    arrivals(
        &mut rt,
        vec![
            change(move |data: &mut Data| {
                data.residences.rows.insert(row.agent_id.clone(), row);
            }),
            change(move |data: &mut Data| {
                name_in_fleet(
                    data,
                    &[(mine.as_str(), again.as_str()), ("agent_other", "Riley")],
                );
            }),
            change(|data: &mut Data| {
                let plan = json!({"pending": 2, "pending_generation": 9, "applies": "rebuild"});
                let row = fleet_row("agent_other", Some(plan));
                data.residences.rows.insert(row.agent_id.clone(), row);
            }),
            change(|data: &mut Data| {
                let other = data.fleet.agents.get_mut("agent_other").unwrap();
                other.display_name = "Interim name".into();
            }),
            change(|data: &mut Data| data.decide_for_test("agent_other")),
        ],
    );
    finished_with_one_write(&mut rt, &calls, &id, "unrelated");
    assert_eq!(spoken(&mut rt), Vec::<&str>::new());
}

// After the answer to a flush was lost, nothing is sent again by itself. A
// fresh press asks one new check, and the flush goes once more only after
// that check is confirmed.
#[test]
fn after_a_lost_flush_only_a_fresh_press_and_its_own_check_send_again() {
    let (mut rt, id, calls) = checked(Flush::Lost);
    press_return(&mut rt, true);
    assert!(confirm(&mut rt, 0));
    write_after_the_dwell(&mut rt, &calls, 0);
    wait_for(&mut rt, "the lost answer", |rt| {
        rt.elements().into_iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.ends_with("press Apply now again to make sure."))
        })
    });
    settle(&mut rt, 60);
    assert_eq!(flushes(&calls), 1, "a lost flush was sent again");
    assert_eq!(summaries(&mut rt).len(), 1, "a check was asked again");
    assert_eq!(crate::gate::take_authorized(), [flush_of(&id)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
    press_return(&mut rt, true);
    assert_eq!(summaries(&mut rt).len(), 2);
    settle(&mut rt, 10);
    assert_eq!(
        flushes(&calls),
        1,
        "sent before its own check was confirmed"
    );
    assert!(confirm(&mut rt, 1));
    write_after_the_dwell(&mut rt, &calls, 1);
    assert_eq!(crate::gate::take_authorized(), [flush_of(&id)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    settle(&mut rt, 30);
    assert_eq!(flushes(&calls), 2);
}

// A refusal because a newer plan replaced the one reviewed offers no
// retry: Apply now becomes Close, the shortcut asks and sends nothing, and
// Close, pressed by a screen reader, closes without asking.
#[test]
fn a_refusal_for_a_replaced_plan_offers_no_retry() {
    let (mut rt, _, calls) = checked(Flush::Changed);
    press_return(&mut rt, true);
    assert!(confirm(&mut rt, 0));
    write_after_the_dwell(&mut rt, &calls, 0);
    wait_for(&mut rt, "the refusal", |rt| {
        drawn(
            rt,
            "The plan changed. Reopen it to review the latest changes.",
        )
    });
    assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Close"));
    press_return(&mut rt, true);
    settle(&mut rt, 3);
    assert_eq!(summaries(&mut rt).len(), 1, "asked for a retry");
    assistive(&mut rt);
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(summaries(&mut rt).len(), 1, "Close asked a check");
    assert_eq!(flushes(&calls), 1);
}

// The same receipt reaches both windows when the shortcut has no physical
// key behind it: the flush goes once the sender's check is confirmed and
// the dwell is over, and the sender closes before the answer arrives.
#[test]
fn two_windows_share_the_receipt_of_a_confirmed_check_even_if_the_sender_closes_first() {
    let (mut rt, id, calls) = window(Flush::Idle);
    show_fleet_plan(
        &mut rt,
        &id,
        json!({"pending":1,"pending_generation":1,"applies":"rebuild"}),
    );
    open(&mut rt, &id);
    settled(&mut rt);
    record_checks(&mut rt);
    second_window(&mut rt, &id);
    press_return(&mut rt, true);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
    // The system's prompt has the keyboard, then gives it back; the window
    // waits out the dwell before the answer comes.
    away(&mut rt);
    back(&mut rt);
    settle(&mut rt, 40);
    assert!(answer(&mut rt, 0, confirmed()));
    rt.update(|s, tx| {
        // The window's own step for the check, without the rest of its poll,
        // which would also take the recorder's immediate answer.
        assert!(crate::source::screen_reader::poll(s, tx));
        assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
        assert_eq!(s.data.agent_dialogs.replies.len(), 1);
        s.close_dialog(tx.window_key());
    });
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    rt.set_window_key(Some(B));
    rt.update(|s, tx| {
        let state = |s: &App| match &*s.windows.get(Some(B)).dialog {
            Some(Dialog::PlanChange(o)) => o.action(s).unwrap(),
            _ => panic!("other review missing"),
        };
        assert_eq!(state(s), Apply::Sending);
        crate::dialog::poll_agent_dialogs(s, tx);
        assert_eq!(state(s), Apply::Queued { after_turn: false });
    });
    rt.set_window_key(None);
    assert_eq!(
        calls.of(Op::CoreRunnerHeadFlush),
        [json!({"agent_id":id,"pending_generation":1})]
    );
}

// Another window becoming active while the check waits ends it: the answer,
// confirmed in the first window afterwards, sends nothing.
#[test]
fn an_answer_after_another_window_became_active_sends_nothing() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    second_window(&mut rt, &id);
    press_return(&mut rt, true);
    assert_eq!(summaries(&mut rt).len(), 1);
    away(&mut rt);
    rt.set_window_key(Some(B));
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    rt.set_window_key(None);
    ended_without_a_write(&mut rt, &calls, "another window");
}

#[test]
fn a_plan_check_sees_a_removed_raw_row_even_before_the_model_catches_up() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    assistive(&mut rt);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    rt.update(|s, _| {
        assert!(s.data.residences.rows.remove(&id).is_some());
        assert!(s.agent(&id).unwrap().plan.is_some());
    });
    assert!(answer(&mut rt, 0, confirmed()));
    settle(&mut rt, 60);
    assert_eq!(flushes(&calls), 0, "a removed row still sent a flush");
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn a_plan_check_ends_when_the_agent_waits_for_a_paired_link_and_returns() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    assert_eq!(rt.state.data.binding_number(&id), None);
    assert!(!rt.state.data.elsewhere(&id));
    assistive(&mut rt);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    let away = id.clone();
    let restored = id.clone();
    arrivals(
        &mut rt,
        vec![
            change(move |data| {
                data.scene_away(&away, "Studio", false, &("broca".into(), "room".into()));
                assert!(data.elsewhere(&away));
                assert_eq!(data.binding_number(&away), None);
            }),
            change(move |data| {
                forget_binding(data, &restored);
                data.places.by_agent.remove(&restored);
            }),
        ],
    );
    assert!(!rt.state.data.elsewhere(&id));
    assert_eq!(rt.state.data.binding_number(&id), None);
    let _ = answer(&mut rt, 0, confirmed());
    settle(&mut rt, 60);
    assert_eq!(flushes(&calls), 0, "switching computers still sent a flush");
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn a_second_shortcut_while_the_flush_reply_is_queued_never_sends_twice() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    rt.state.test_layout_only = true;
    physical_shortcut(&mut rt);
    assert_eq!(opened(&rt).apply, Apply::Sending);
    assert_eq!(rt.state.data.agent_dialogs.replies.len(), 1);
    physical_shortcut(&mut rt);
    assert_eq!(opened(&rt).apply, Apply::Sending);
    assert_eq!(rt.state.data.agent_dialogs.replies.len(), 1);
    rt.state.test_layout_only = false;
    settle(&mut rt, 5);
    assert_eq!(flushes(&calls), 1);
    assert_eq!(crate::gate::take_authorized(), [flush_of(&id)]);
    assert!(summaries(&mut rt).is_empty());
}

/// A receipt for an earlier plan cannot confirm the next version. Each
/// opening needs a fresh press, even if the review lists the same changes.
#[test]
fn a_later_plan_after_a_success_needs_its_own_check_and_sends_its_own_version() {
    let (mut rt, id, calls) = checked(Flush::Idle);
    assistive(&mut rt);
    assert!(confirm(&mut rt, 0));
    write_after_the_dwell(&mut rt, &calls, 0);
    wait_for(&mut rt, "the first receipt", |rt| {
        find(rt, APPLY).label.as_deref() == Some("Close")
    });
    assert_eq!(crate::gate::take_authorized(), [flush_of(&id)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    let record = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.0.borrow_mut().push((op, params));
            let mut answer: Value = match op {
                Op::CoreRunnerHeadPendingChanges => {
                    let mut read: Value = serde_json::from_slice(&served(PENDING)).unwrap();
                    read["result"]["pending_generation"] = json!(3);
                    read
                }
                Op::CoreRunnerHeadFlush => serde_json::from_slice(&served(IDLE)).unwrap(),
                other => panic!("unexpected request: {}", other.name()),
            };
            answer["result"]["generation"] = if op == Op::CoreRunnerHeadFlush {
                json!(4)
            } else {
                json!(3)
            };
            Ok(serde_json::to_vec(&answer).unwrap())
        }));
    });
    show_fleet_plan(
        &mut rt,
        &id,
        json!({"pending":3,"pending_generation":3,
        "apply_mode":"free_points","applies":"rebuild"}),
    );
    open(&mut rt, &id);
    settled(&mut rt);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    assistive(&mut rt);
    assert_eq!(summaries(&mut rt), vec![(SUMMARY.to_owned(), false); 2]);
    assert_eq!(flushes(&calls), 1);
    assert!(confirm(&mut rt, 1));
    write_after_the_dwell(&mut rt, &calls, 1);
    settle(&mut rt, 30);
    assert_eq!(
        crate::gate::take_authorized(),
        [alfonso_core::wire::plan_change::flush(&id, Some(3)).1]
    );
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(
        calls.of(Op::CoreRunnerHeadFlush),
        [
            json!({"agent_id":id,"pending_generation":1}),
            json!({"agent_id":id,"pending_generation":3})
        ]
    );
}

/// Puts the keyboard on the foot button, as Tab would.
fn focus_apply(rt: &mut Runtime<App>) {
    rt.update(|_, tx| crate::ui::focus(tx, APPLY));
    settle(rt, 2);
    rt.update(|_, tx| assert_eq!(tx.focused(), Some(APPLY)));
}

/// Sets the Fonso's plan on this computer's fleet row without drawing a
/// frame, so the window still shows the foot button drawn for the last one.
fn plan_unpainted(rt: &mut Runtime<App>, id: &str, plan: Option<Waiting>) {
    let id = id.to_owned();
    rt.update(move |s, _| s.model.agents.iter_mut().find(|a| a.id == id).unwrap().plan = plan);
}

/// Return on the focused foot button, or the shortcut.
fn press_key(rt: &mut Runtime<App>, shortcut: bool) {
    if shortcut {
        physical_shortcut(rt);
    } else {
        physical_return(rt);
    }
}

/// Whether a plan-change dialog is still open in the first window, on top
/// or under one a key opened.
fn still_open(rt: &Runtime<App>) -> bool {
    !super::agents_open(&rt.state).is_empty()
}

fn changed_plan() -> Option<Waiting> {
    serde_json::from_value(json!({"pending":4,"applies":"rebuild"})).unwrap()
}

/// Return on the focused foot button, and the shortcut, act only for the
/// button as last painted. A plan that changes and changes back before the
/// window paints again leaves Close on screen, so neither key applies it.
#[test]
fn keys_on_a_painted_close_apply_nothing_when_the_plan_changes_back() {
    for shortcut in [false, true] {
        let (mut rt, id, calls) = window(Flush::Idle);
        open(&mut rt, &id);
        settled(&mut rt);
        let original = opened(&rt).original.clone();
        show_fleet_plan(&mut rt, &id, json!({"pending":4,"applies":"rebuild"}));
        assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Close"));
        focus_apply(&mut rt);
        plan_unpainted(&mut rt, &id, Some(original));
        press_key(&mut rt, shortcut);
        settle(&mut rt, 3);
        assert!(
            calls.of(Op::CoreRunnerHeadFlush).is_empty(),
            "a key applied the plan behind Close (shortcut: {shortcut})"
        );
        assert!(still_open(&rt));
    }
}

/// The other way round: Apply now painted, then the plan changes, so the
/// window would draw Close. Before it paints Close, neither Return on the
/// button nor the shortcut applies the plan or closes the dialog.
#[test]
fn keys_on_a_painted_apply_now_do_nothing_once_the_plan_changes() {
    for shortcut in [false, true] {
        let (mut rt, id, calls) = window(Flush::Idle);
        open(&mut rt, &id);
        settled(&mut rt);
        focus_apply(&mut rt);
        assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Apply now"));
        plan_unpainted(&mut rt, &id, changed_plan());
        press_key(&mut rt, shortcut);
        settle(&mut rt, 3);
        assert!(calls.of(Op::CoreRunnerHeadFlush).is_empty());
        assert!(
            still_open(&rt),
            "a key on Apply now closed the dialog (shortcut: {shortcut})"
        );
    }
}

/// A plan that changes and changes back before the window paints again: the
/// Apply now painted before is not the one the window would draw now, so
/// neither key applies it. Once the window paints again, a fresh Return on
/// the button applies the plan once, and a fresh Return on Close closes.
#[test]
fn keys_apply_only_once_apply_now_is_painted_again_after_a_reversal() {
    for shortcut in [false, true] {
        let (mut rt, id, calls) = window(Flush::Idle);
        open(&mut rt, &id);
        settled(&mut rt);
        let original = opened(&rt).original.clone();
        focus_apply(&mut rt);
        plan_unpainted(&mut rt, &id, changed_plan());
        rt.frame(0.);
        assert_eq!(find(&rt, APPLY).label.as_deref(), Some("Close"));
        focus_apply(&mut rt);
        plan_unpainted(&mut rt, &id, Some(original));
        press_key(&mut rt, shortcut);
        settle(&mut rt, 3);
        assert!(
            calls.of(Op::CoreRunnerHeadFlush).is_empty(),
            "a key on a button drawn before the reversal applied (shortcut: {shortcut})"
        );
    }
    let (mut rt, id, calls) = window(Flush::Idle);
    open(&mut rt, &id);
    settled(&mut rt);
    focus_apply(&mut rt);
    physical_return(&mut rt);
    wait_for(&mut rt, "the receipt", |rt| {
        find(rt, APPLY).label.as_deref() == Some("Close")
    });
    assert_eq!(
        calls.of(Op::CoreRunnerHeadFlush),
        [json!({ "agent_id": id, "pending_generation": 1 })]
    );
    focus_apply(&mut rt);
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(calls.of(Op::CoreRunnerHeadFlush).len(), 1);
}

mod next_view;
