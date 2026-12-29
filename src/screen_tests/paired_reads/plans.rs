//! The newer plan waiting for an Alfonso a paired computer holds. The New
//! plan mark and the Alfonso pane's line show it as that computer's fleet
//! watch reports it, one watch for each computer, and the dialog reads it
//! and applies it there, once. Both computers are recorders: nothing about
//! a paired Alfonso's plan is asked of this one.

use alfonso_core::gate::Gate;
use alfonso_core::views::{Component, Node};
use alfonso_core::wire::plan_change::Waiting;
use tokio::sync::mpsc::UnboundedSender;

use super::super::{click, let_go, press_and_hold, rect_of, settle};
use super::*;
use crate::dialog::Dialog;
use crate::dialog::plan_change::{APPLY, Drawn, NEXT_VIEW};

const WATCH: &str = "fleet.status_watch";
const PENDING: &str = "runner_head.pending_changes";
const FLUSH: &str = "runner_head.flush";
/// The waiting plan on the paired test computer: Apply now was never
/// asked, and the next view it waits for was due long ago.
const GENERATION: u64 = 319;

fn plan(generation: u64) -> Value {
    json!({
        "pending": 2, "pending_generation": generation, "apply_mode": "next_view",
        "next_view_at_ms": 1_000, "applies": "rebuild", "since_ms": 500,
        "internal_only": false, "model_change": false,
    })
}

fn row(agent: &str, plan: Option<Value>) -> Value {
    let mut row = json!({"agentId": agent, "activity": "idle", "residence": null});
    if let Some(plan) = plan {
        row["plan"] = plan;
    }
    row
}

/// One notice of the holder's fleet watch.
fn notice(kind: &str, cursor: &str, last: bool, agents: Vec<Value>) -> Vec<u8> {
    bytes(&json!({"kind": kind, "cursor": cursor, "final": last, "agents": agents}))
}

/// A whole resync in which `generation` waits for each of `agents`.
fn resync(agents: &[&str], generation: u64) -> Vec<u8> {
    let rows = agents
        .iter()
        .map(|agent| row(agent, Some(plan(generation))))
        .collect();
    notice("resync", "holder:1", true, rows)
}

/// The holder's recorded answer from `file`, for `agent` and `generation`,
/// wrapped as its route sends it.
fn answer(file: &str, agent: &str, generation: u64) -> Vec<u8> {
    let mut reply = json_of(file)["replies"][0].clone();
    reply["agent_id"] = json!(agent);
    reply["generation"] = json!(generation);
    if reply.get("pending_generation").is_some() {
        reply["pending_generation"] = json!(generation);
    }
    bytes(&json!({"result": reply}))
}

/// A paired computer that reports `generation` waiting for each Fonso in
/// `agents`. It answers requests to read the plan and apply it. Its fleet
/// watches send only what a test feeds them.
fn holder(agents: &[&str], generation: u64) -> Arc<Recorder> {
    let recorder = computer(agents);
    recorder.events(WATCH, Vec::new());
    for agent in agents {
        let only = json!({"agent_id": agent});
        recorder
            .reply_when(
                PENDING,
                only.clone(),
                answer(
                    include_str!("../../../fixtures/plan-change-view-v1/pending-next-view.json"),
                    agent,
                    generation,
                ),
            )
            .reply_when(
                FLUSH,
                only,
                answer(
                    include_str!("../../../fixtures/plan-change-view-v1/flush-next-view.json"),
                    agent,
                    generation,
                ),
            );
    }
    recorder
}

/// The design sample with its focused Alfonso on `workshop`, its Alfonso
/// pane over its chat, settled for presses once it is read from there.
fn on_workshop(workshop: &Arc<Recorder>) -> Paired {
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
        crate::dialog::plan_change::scenes::pane_and_chat(s, agent);
    });
    let agent = w.agent.clone();
    w.until("the Fonso read from the workshop", |rt| {
        rt.state.data.away(&agent) == Some(Away::Paired)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w
}

fn mark(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rect_of(rt, "plan-mark")
}

fn line(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("alfonso-plan-"))
        })
        .map(|e| e.rect)
}

/// Both places the plan is offered from.
fn offered(rt: &Runtime<App>) -> bool {
    mark(rt).is_some() && line(rt).is_some()
}

fn apply(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rect_of(rt, APPLY)
}

/// A click on what `find` finds drawn.
fn press(w: &mut Paired, find: fn(&Runtime<App>) -> Option<[f32; 4]>) {
    let rect = find(&w.rt).expect("the control is drawn");
    click(&mut w.rt, rect);
}

fn hidden(rt: &Runtime<App>) -> bool {
    mark(rt).is_none() && line(rt).is_none()
}

/// The words on the dialog's foot button, when it is drawn.
fn button(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(APPLY))
        .and_then(|e| e.label)
}

fn dialog_open(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::PlanChange(_))
    )
}

fn writes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

/// The parameters of each fleet watch `recorder` was asked to open.
fn watches(recorder: &Recorder) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (asked.watch && asked.method == WATCH).then_some(asked.params))
        .collect()
}

/// Whether this computer was asked anything of a plan.
fn asked_here_of_plans(w: &Paired) -> bool {
    w.here
        .asked()
        .iter()
        .any(|asked| [WATCH, PENDING, FLUSH].contains(&asked.method.as_str()))
}

fn plan_of(rt: &Runtime<App>, agent: &str) -> Option<Waiting> {
    rt.state.data.row_plan(agent).cloned()
}

#[test]
fn a_paired_fonsos_plan_is_offered_from_its_holder_and_applied_there_once() {
    let agent = focus_agent();
    let workshop = holder(&[&agent], GENERATION);
    let feed = workshop.next_live_events(WATCH);
    let mut w = on_workshop(&workshop);
    assert!(hidden(&w.rt), "a plan shown before the holder reported one");
    feed.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("the holder's plan in both places", offered);
    // This computer's fleet row for the Alfonso has no plan: only the
    // holder's report offers it.
    assert!(
        w.rt.state
            .data
            .residence(&agent)
            .is_some_and(|row| row.plan.is_none())
    );
    assert_eq!(watches(&workshop), [json!({})]);
    // The pane's line opens the dialog, which reads what waits there.
    press(&mut w, line);
    w.until("the holder's account of what waits", |rt| {
        button(rt).as_deref() == Some("Apply now")
    });
    assert_eq!(workshop.answered(PENDING), 1);
    crate::gate::take_authorized();
    press(&mut w, apply);
    w.until("the holder's acceptance", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    assert_eq!(
        writes(&workshop, FLUSH),
        [json!({"agent_id": agent, "pending_generation": GENERATION})]
    );
    // The press the gate let through named the holder and its binding.
    let authorized = crate::gate::take_authorized();
    let [operation] = authorized.as_slice() else {
        panic!("one press let through: {authorized:?}");
    };
    assert_eq!(operation.kind, FLUSH);
    assert!(operation.target.contains(WORKSHOP), "{}", operation.target);
    assert!(!asked_here_of_plans(&w));
    // The receipt keeps the plan from being offered again until the holder
    // reports it scheduled, and then gone.
    press(&mut w, apply);
    w.until("the dialog closed", |rt| !dialog_open(rt));
    assert!(hidden(&w.rt));
    let mut scheduled = plan(GENERATION);
    scheduled["apply_mode"] = json!("now");
    scheduled["applies"] = json!("next_run");
    feed.send(notice(
        "changes",
        "holder:2",
        true,
        vec![json!({"agentId": agent, "plan": scheduled})],
    ))
    .unwrap();
    w.until("the holder's scheduled plan", |rt| {
        plan_of(rt, &agent).is_some_and(|plan| plan.scheduled())
    });
    w.idle();
    assert!(hidden(&w.rt));
    assert_eq!(writes(&workshop, FLUSH).len(), 1);
}

#[test]
fn the_mark_opens_it_too_and_a_held_apply_now_sends_nothing_once_the_plan_changes() {
    let agent = focus_agent();
    let workshop = holder(&[&agent], GENERATION);
    let feed = workshop.next_live_events(WATCH);
    let mut w = on_workshop(&workshop);
    feed.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("the holder's plan", offered);
    press(&mut w, mark);
    w.until("Apply now", |rt| button(rt).as_deref() == Some("Apply now"));
    crate::gate::take_authorized();
    let held = apply(&w.rt).unwrap();
    press_and_hold(&mut w.rt, held);
    feed.send(notice(
        "changes",
        "holder:2",
        true,
        vec![json!({"agentId": agent, "plan": plan(GENERATION + 1)})],
    ))
    .unwrap();
    w.until("the holder's newer plan", |rt| {
        plan_of(rt, &agent).and_then(|plan| plan.pending_generation) == Some(GENERATION + 1)
    });
    let_go(&mut w.rt, held);
    w.idle();
    assert!(writes(&workshop, FLUSH).is_empty());
    assert!(
        crate::gate::take_authorized()
            .iter()
            .all(|operation| operation.kind != FLUSH)
    );
    assert!(!asked_here_of_plans(&w));
}

#[test]
fn last_turn_paired_fonsos_share_one_watch_until_no_window_lists_them() {
    let sample = super::super::window_of((1400., 1000.));
    let agents: Vec<String> = sample
        .state
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    drop(sample);
    let focus = focus_agent();
    let mut others = agents.iter().filter(|agent| **agent != focus);
    let (other, local) = (
        others.next().unwrap().clone(),
        others.next().unwrap().clone(),
    );
    let workshop = holder(&[&focus, &other], GENERATION);
    let feed = workshop.next_live_events(WATCH);
    let second = other.clone();
    let mut w = window_with(|s, agent| {
        for held in [agent, second.as_str()] {
            place_elsewhere(
                s,
                held,
                &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
                (WORKSHOP_BOX, "Workshop"),
            );
        }
        crate::dialog::plan_change::scenes::pane_and_chat(s, agent);
        // The second window turns to the other Alfonso. Windows share their
        // pages, so it is that window's focus that names it.
        s.open_test_window("b");
        focus_in(s, Some("b"), &second);
    });
    let mut failed = row(&focus, Some(plan(GENERATION)));
    failed["last_turn_failed"] = json!({
        "at_ms": 1_700_000_000_000_i64, "code": "provider_error", "message": "Fixture error", "in_a_row": 1,
    });
    feed.send(notice(
        "resync",
        "holder:1",
        true,
        vec![failed, row(&other, Some(plan(GENERATION)))],
    ))
    .unwrap();
    w.until("both Fonsos' plans and the holder's failure", |rt| {
        plan_of(rt, &focus).is_some()
            && plan_of(rt, &other).is_some()
            && rt.state.stopped_by_error(&focus).is_some()
    });
    w.until("the first window's plan offered", offered);
    assert_eq!(watches(&workshop), [json!({})]);
    assert_eq!(w.rt.state.data.paired_plan_watches(), 1);
    // Both windows turn to an Alfonso this computer holds.
    w.rt.update(|s, _| {
        show_in(s, None, &local);
        focus_in(s, Some("b"), &local);
    });
    w.idle();
    assert_eq!(
        w.rt.state.data.paired_plan_watches(),
        1,
        "the paired Fonsos still have rail rows"
    );
    assert!(w.rt.state.stopped_by_error(&focus).is_some());
    feed.send(notice(
        "changes",
        "holder:2",
        true,
        vec![json!({"agentId": focus, "activity": "busy"})],
    ))
    .unwrap();
    w.until("a new turn on the holder hides the failure", |rt| {
        rt.state.stopped_by_error(&focus).is_none()
    });
    feed.send(notice(
        "changes",
        "holder:3",
        true,
        vec![json!({"agentId": focus, "activity": "idle"})],
    ))
    .unwrap();
    w.until("the holder reports it is no longer working", |rt| {
        rt.state.stopped_by_error(&focus).is_some()
    });
    w.rt.update(|s, _| {
        use alfonso_core::panes::rail::Choice;
        for id in s.windows.ids() {
            s.windows.get_mut(id).rail_list.choices =
                vec![Choice::Workspace("another-workspace".into())];
        }
    });
    w.until("the watch let go", |rt| {
        rt.state.data.paired_plan_watches() == 0 && feed.is_closed()
    });
    assert_eq!(plan_of(&w.rt, &focus), None);
    assert_eq!(watches(&workshop).len(), 1);
    assert!(!asked_here_of_plans(&w));
}

/// Shows `agent`'s Alfonso pane alone in the window `key`, focused on it.
fn show_in(s: &mut App, key: Option<&str>, agent: &str) {
    let window = s.windows.id_of(key);
    focus_in(s, key, agent);
    let page = s.view_of(window).id.clone();
    s.edit_page(window, &page, false, |page| {
        page.edit_root(|root| {
            *root = Node::Group {
                id: 1,
                agent: agent.to_owned(),
                root: Box::new(Node::pane(2, Component::Alfonso)),
            };
        });
        Some(())
    });
}

/// Gives the window `key` the keyboard's Alfonso `agent`.
fn focus_in(s: &mut App, key: Option<&str>, agent: &str) {
    let window = s.windows.id_of(key);
    *s.windows.get_mut(window).focus = agent.to_owned();
}

#[test]
fn closing_a_plan_after_watch_loss_cannot_apply_it_when_the_holder_returns() {
    let agent = focus_agent();
    let workshop = holder(&[&agent], GENERATION);
    let first = workshop.next_live_events(WATCH);
    let second = workshop.next_live_events(WATCH);
    let mut w = on_workshop(&workshop);
    first.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("the holder's plan", offered);
    press(&mut w, mark);
    w.until("Apply now", |rt| button(rt).as_deref() == Some("Apply now"));
    drop(first);
    w.until("Close after loss", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    crate::gate::take_authorized();
    let close = apply(&w.rt).unwrap();
    press_and_hold(&mut w.rt, close);
    second.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("Apply now after a fresh report", |rt| {
        button(rt).as_deref() == Some("Apply now")
    });
    let_go(&mut w.rt, close);
    w.idle();
    assert!(
        writes(&workshop, FLUSH).is_empty(),
        "a press on Close applied the plan"
    );
    assert!(
        !crate::gate::take_authorized()
            .iter()
            .any(|op| op.kind == FLUSH)
    );
    assert_eq!(button(&w.rt).as_deref(), Some("Apply now"));
    press(&mut w, apply);
    w.until("one accepted press", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    assert_eq!(
        writes(&workshop, FLUSH),
        [json!({"agent_id":agent,"pending_generation":GENERATION})]
    );
    assert!(!asked_here_of_plans(&w));
}

/// The dialog for a paired Fonso, open on Apply now as the holder's first
/// report offers it, with the watch that reopens after the first ends.
fn reviewing(agent: &str) -> (Paired, Arc<Recorder>, [UnboundedSender<Vec<u8>>; 2]) {
    let workshop = holder(&[agent], GENERATION);
    let first = workshop.next_live_events(WATCH);
    let second = workshop.next_live_events(WATCH);
    let mut w = on_workshop(&workshop);
    first.send(resync(&[agent], GENERATION)).unwrap();
    w.until("the holder's plan", offered);
    press(&mut w, mark);
    w.until("Apply now", |rt| button(rt).as_deref() == Some("Apply now"));
    crate::gate::take_authorized();
    (w, workshop, [first, second])
}

/// The paired watch can drop and resync within the same poll. The plan in
/// the next frame looks identical but the old confirmation is no longer valid.
#[test]
fn a_plan_check_needs_the_holders_report_to_stay_current_through_every_arrival() {
    for (interrupted, answer_before_poll) in [(false, false), (true, false), (true, true)] {
        let agent = focus_agent();
        let (mut w, workshop, _feeds) = reviewing(&agent);
        w.rt.update(|s, _| {
            s.data.sign_ins_transport_epoch = Some(8);
            s.screen_reader.recorded = Some(crate::source::screen_reader::Recorder::new(8));
        });
        assert!(w.rt.accessibility_action(APPLY, rune::accesskit::Action::Click, None));
        w.rt.frame(0.);
        let checks = &w.rt.state.screen_reader.recorded.as_ref().unwrap().asks;
        assert_eq!(checks.len(), 1);
        assert!(!checks[0].reuse);
        assert!(writes(&workshop, FLUSH).is_empty());
        w.rt.update(|s, _| {
            assert!(s.data.row_plan(&agent).is_some());
            if interrupted {
                let report = std::mem::take(&mut s.data.paired_plans);
                assert!(s.data.row_plan(&agent).is_none());
                s.screen_reader.arrived(&s.data, &s.model);
                s.data.paired_plans = report;
            }
            s.screen_reader.arrived(&s.data, &s.model);
            assert!(s.data.row_plan(&agent).is_some());
        });
        // An answer already queued before the next poll can reach the
        // receiver, but must be discarded just like one arriving later.
        if !answer_before_poll {
            w.rt.frame(0.);
        }
        assert_eq!(
            super::writes::confirm_check(&mut w),
            !interrupted || answer_before_poll
        );
        if interrupted {
            w.idle();
            assert_eq!(button(&w.rt).as_deref(), Some("Apply now"));
            assert!(writes(&workshop, FLUSH).is_empty());
            assert!(crate::gate::take_authorized().is_empty());
        } else {
            w.until("the holder's acceptance", |rt| {
                button(rt).as_deref() == Some("Close")
            });
            assert_eq!(
                writes(&workshop, FLUSH),
                [json!({"agent_id":agent,"pending_generation":GENERATION})]
            );
            let authorized = crate::gate::take_authorized();
            assert_eq!(authorized.len(), 1);
            assert_eq!(authorized[0].kind, FLUSH);
            assert!(authorized[0].target.contains(WORKSHOP));
        }
        assert!(!asked_here_of_plans(&w));
    }
}

/// The other way round: Apply now held down while the holder's report is
/// lost turns into Close under the pointer, and letting go neither applies
/// the plan nor closes the dialog. A fresh press on Close then closes it.
#[test]
fn apply_now_held_through_watch_loss_neither_applies_nor_closes() {
    let agent = focus_agent();
    let (mut w, workshop, [first, _second]) = reviewing(&agent);
    let held = apply(&w.rt).unwrap();
    press_and_hold(&mut w.rt, held);
    drop(first);
    w.until("Close after loss", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    let_go(&mut w.rt, held);
    w.idle();
    assert!(dialog_open(&w.rt), "a press on Apply now closed the dialog");
    assert!(writes(&workshop, FLUSH).is_empty());
    assert!(
        !crate::gate::take_authorized()
            .iter()
            .any(|op| op.kind == FLUSH)
    );
    press(&mut w, apply);
    w.until("the dialog closed", |rt| !dialog_open(rt));
    assert!(writes(&workshop, FLUSH).is_empty());
    assert!(!asked_here_of_plans(&w));
}

/// Apply now held down while the report is lost and comes back is Apply
/// now again by the time the pointer lets go, but not the button pressed:
/// nothing is sent. A fresh press applies the plan once.
#[test]
fn apply_now_held_through_loss_and_return_sends_nothing_until_pressed_again() {
    let agent = focus_agent();
    let (mut w, workshop, [first, second]) = reviewing(&agent);
    let held = apply(&w.rt).unwrap();
    press_and_hold(&mut w.rt, held);
    drop(first);
    w.until("Close after loss", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    second.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("Apply now after a fresh report", |rt| {
        button(rt).as_deref() == Some("Apply now")
    });
    let_go(&mut w.rt, held);
    w.idle();
    assert!(writes(&workshop, FLUSH).is_empty(), "a stale press applied");
    assert!(
        !crate::gate::take_authorized()
            .iter()
            .any(|op| op.kind == FLUSH)
    );
    assert!(dialog_open(&w.rt));
    press(&mut w, apply);
    w.until("the holder's acceptance", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    assert_eq!(
        writes(&workshop, FLUSH),
        [json!({"agent_id": agent, "pending_generation": GENERATION})]
    );
    assert!(!asked_here_of_plans(&w));
}

#[test]
fn a_failed_watch_holds_the_plan_off_until_a_fresh_whole_resync() {
    let agent = focus_agent();
    let workshop = holder(&[&agent], GENERATION);
    let first = workshop.next_live_events(WATCH);
    let second = workshop.next_live_events(WATCH);
    let mut w = on_workshop(&workshop);
    first.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("the holder's plan", offered);
    press(&mut w, mark);
    w.until("Apply now", |rt| button(rt).as_deref() == Some("Apply now"));
    // The holder's stream ends: nothing it said counts any more.
    drop(first);
    w.until("the plan and Apply now held off", |rt| {
        hidden(rt) && button(rt).is_some_and(|words| words != "Apply now")
    });
    w.until("the watch opened again", |_| watches(&workshop).len() == 2);
    // Opened again from nothing, so the holder must resync whole.
    assert_eq!(watches(&workshop), [json!({}), json!({})]);
    // A patch, and the first part of a split resync, say nothing yet.
    second
        .send(notice(
            "changes",
            "holder:2",
            true,
            vec![json!({"agentId": agent, "plan": plan(GENERATION)})],
        ))
        .unwrap();
    second
        .send(notice(
            "resync",
            "holder:3",
            false,
            vec![row(&agent, Some(plan(GENERATION)))],
        ))
        .unwrap();
    w.idle();
    assert!(hidden(&w.rt));
    assert_ne!(button(&w.rt).as_deref(), Some("Apply now"));
    // The quiet holder, its plan unchanged, finishes its resync: the plan
    // and Apply now come back.
    second
        .send(notice("changes", "holder:3", true, vec![]))
        .unwrap();
    w.until("the plan offered again", |rt| {
        offered(rt) && button(rt).as_deref() == Some("Apply now")
    });
    assert!(writes(&workshop, FLUSH).is_empty());
}

#[test]
fn a_fonso_that_leaves_its_holder_loses_that_holders_plan_and_receipt() {
    let agent = focus_agent();
    let workshop = holder(&[&agent], GENERATION);
    let shed = holder(&[&agent], GENERATION);
    let at_workshop = workshop.next_live_events(WATCH);
    let at_shed = shed.next_live_events(WATCH);
    at_shed.send(resync(&[&agent], GENERATION)).unwrap();
    let mut w = on_workshop(&workshop);
    at_workshop.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("the workshop's plan", offered);
    // The Alfonso leaves the workshop's fleet, then comes back.
    at_workshop
        .send(notice(
            "changes",
            "holder:2",
            true,
            vec![json!({"agentId": agent, "removed": true})],
        ))
        .unwrap();
    w.until("the plan gone with the row", hidden);
    at_workshop
        .send(notice(
            "changes",
            "holder:3",
            true,
            vec![row(&agent, Some(plan(GENERATION)))],
        ))
        .unwrap();
    w.until("the plan back with the row", offered);
    let drawn = Drawn::of(&w.rt.state, &agent, &plan_of(&w.rt, &agent).unwrap());
    // Applied on the workshop: its receipt hides the plan there.
    press(&mut w, mark);
    w.until("Apply now", |rt| button(rt).as_deref() == Some("Apply now"));
    press(&mut w, apply);
    w.until("the workshop's acceptance", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    assert!(hidden(&w.rt));
    // The Alfonso moves to the shed, where the same generation waits: the
    // workshop's receipt doesn't hide the shed's plan, the dialog for the
    // workshop closes, and the workshop's watch stops.
    let moved = agent.clone();
    w.rt.update(|s, _| {
        place_elsewhere(
            s,
            &moved,
            &[(SHED, SHED_BOX, Some(&shed))],
            (SHED_BOX, "Shed"),
        );
    });
    w.until("the shed's plan", |rt| {
        offered(rt) && !dialog_open(rt) && at_workshop.is_closed()
    });
    assert_eq!(w.rt.state.data.paired_plan_watches(), 1);
    assert_eq!(watches(&shed), [json!({})]);
    // A press drawn while it was on the workshop opens nothing.
    let id = agent.clone();
    w.rt.update(|s, tx| crate::dialog::plan_change::open_drawn(s, &id, &drawn, tx));
    settle(&mut w.rt, 2);
    assert!(!dialog_open(&w.rt));
    assert_eq!(writes(&workshop, FLUSH).len(), 1);
    assert!(writes(&shed, FLUSH).is_empty());
    assert!(!asked_here_of_plans(&w));
}

#[test]
fn a_read_from_the_last_holder_never_reaches_the_new_holders_dialog() {
    let agent = focus_agent();
    let workshop = holder(&[&agent], GENERATION);
    let shed = holder(&[&agent], 7);
    let at_workshop = workshop.next_live_events(WATCH);
    let at_shed = shed.next_live_events(WATCH);
    at_shed.send(resync(&[&agent], 7)).unwrap();
    let mut w = on_workshop(&workshop);
    at_workshop.send(resync(&[&agent], GENERATION)).unwrap();
    w.until("the workshop's plan", offered);
    let resume = workshop.pause_reply(PENDING);
    press(&mut w, mark);
    w.until("the read asked of the workshop", |_| {
        workshop.asked().iter().any(|asked| asked.method == PENDING)
    });
    let moved = agent.clone();
    w.rt.update(|s, _| {
        place_elsewhere(
            s,
            &moved,
            &[(SHED, SHED_BOX, Some(&shed))],
            (SHED_BOX, "Shed"),
        );
    });
    w.until("the shed's plan, the workshop's dialog closed", |rt| {
        !dialog_open(rt) && plan_of(rt, &agent).and_then(|plan| plan.pending_generation) == Some(7)
    });
    press(&mut w, mark);
    w.until("the shed's account", |rt| {
        button(rt).as_deref() == Some("Apply now")
    });
    let _ = resume.send(());
    w.idle();
    press(&mut w, apply);
    w.until("the shed's acceptance", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    assert_eq!(
        writes(&shed, FLUSH),
        [json!({"agent_id": agent, "pending_generation": 7})]
    );
    assert!(writes(&workshop, FLUSH).is_empty());
}

#[test]
fn a_fonso_this_computer_holds_still_reads_and_applies_here() {
    let calls: Arc<std::sync::Mutex<Vec<(String, Value)>>> = Arc::default();
    let record = calls.clone();
    let mut w = window_with(|s, agent| {
        crate::dialog::plan_change::scenes::pane_and_chat(s, agent);
        let patch = notice(
            "changes",
            "test:2",
            true,
            vec![json!({"agentId": agent, "plan": plan(GENERATION)})],
        );
        s.data
            .apply_residences(residence::Update::Notice(residence::notice_for_tests(
                &patch,
            )));
        let id = agent.to_owned();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record
                .lock()
                .unwrap()
                .push((op.name().to_owned(), params.clone()));
            let file = match op.name() {
                PENDING => {
                    include_str!("../../../fixtures/plan-change-view-v1/pending-next-view.json")
                }
                FLUSH => include_str!("../../../fixtures/plan-change-view-v1/flush-next-view.json"),
                other => panic!("unexpected request: {other}"),
            };
            Ok(answer(file, &id, GENERATION))
        }));
    });
    let agent = w.agent.clone();
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.until("this computer's plan in both places", offered);
    crate::gate::take_authorized();
    press(&mut w, mark);
    w.until("Apply now", |rt| button(rt).as_deref() == Some("Apply now"));
    press(&mut w, apply);
    w.until("the acceptance", |rt| {
        button(rt).as_deref() == Some("Close")
    });
    assert_eq!(
        calls.lock().unwrap().clone(),
        [
            (PENDING.to_owned(), json!({"agent_id": agent})),
            (
                FLUSH.to_owned(),
                json!({"agent_id": agent, "pending_generation": GENERATION})
            ),
        ]
    );
    // The local press names the Alfonso alone, as it always has.
    let authorized = crate::gate::take_authorized();
    assert_eq!(
        authorized
            .iter()
            .map(|operation| (operation.kind, operation.target.as_str()))
            .collect::<Vec<_>>(),
        [(FLUSH, agent.as_str())]
    );
    assert_eq!(w.rt.state.data.paired_plan_watches(), 0);
    assert!(!asked_here_of_plans(&w));
}

/// The button beside Apply now goes to the holder too: a press hands the
/// holder's Prefrontal exactly the next-view request, once, as a change
/// through the binding the dialog was read on, and nothing about the plan
/// is asked of this computer.
#[test]
fn a_paired_fonsos_plan_is_set_for_the_next_context_reduction_on_its_holder_once() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    workshop.events(WATCH, Vec::new());
    // The holder's reply as it read before the request: the runner can
    // take it, and it isn't set yet.
    let mut offering = json_of(include_str!(
        "../../../fixtures/plan-change-view-v1/pending-next-view.json"
    ))["replies"][0]
        .clone();
    offering["agent_id"] = json!(agent);
    offering["apply_mode"] = json!("free_points");
    offering["pending_generation"] = json!(GENERATION);
    let only = json!({"agent_id": agent});
    workshop
        .reply_when(PENDING, only.clone(), bytes(&json!({"result": offering})))
        .reply_when(
            FLUSH,
            only,
            answer(
                include_str!("../../../fixtures/plan-change-view-v1/flush-next-view.json"),
                &agent,
                GENERATION,
            ),
        );
    let feed = workshop.next_live_events(WATCH);
    let mut w = on_workshop(&workshop);
    let mut waiting = plan(GENERATION);
    waiting["apply_mode"] = json!("free_points");
    feed.send(notice(
        "resync",
        "holder:1",
        true,
        vec![row(&agent, Some(waiting))],
    ))
    .unwrap();
    w.until("the holder's plan", offered);
    press(&mut w, line);
    w.until("the next-view button", |rt| {
        rect_of(rt, NEXT_VIEW).is_some()
    });
    crate::gate::take_authorized();
    press(&mut w, |rt| rect_of(rt, NEXT_VIEW));
    w.until("the holder's acceptance", |rt| {
        rt.elements().into_iter().any(|e| {
            !e.exiting
                && e.text.as_deref().is_some_and(|text| {
                    text.starts_with("Applies at ") && text.ends_with("next context reduction.")
                })
        })
    });
    w.idle();
    assert_eq!(
        writes(&workshop, FLUSH),
        [json!({"agent_id": agent, "pending_generation": GENERATION, "when": "next_view"})]
    );
    let authorized = crate::gate::take_authorized();
    let [operation] = authorized.as_slice() else {
        panic!("one press let through: {authorized:?}");
    };
    assert_eq!(operation.kind, FLUSH);
    assert!(operation.target.contains(WORKSHOP), "{}", operation.target);
    assert!(
        operation.choice.contains("next_view"),
        "{}",
        operation.choice
    );
    assert_eq!(button(&w.rt).as_deref(), Some("Apply now"));
    assert!(rect_of(&w.rt, NEXT_VIEW).is_none());
    assert!(!asked_here_of_plans(&w));
}
