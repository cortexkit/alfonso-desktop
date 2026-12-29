use super::*;
use crate::screen_tests::{click, rect_of, settle};
use alfonso_core::{gate::Gate, model::Work, wire::Op};

const READ: &str = "worker.control_state";
const WRITE: &str = "worker.control";
const OPS: &[Op] = &[Op::CoreWorkerControlState, Op::CoreWorkerControl];

fn worker() -> Work {
    serde_json::from_value(json!({
        "type":"Mason", "title":"Check the plan and run the tests", "state":"running", "id":"wi_example",
        "session":{"runner":"broca","harness":"broca","session":"shared"},
        "executions":[
            {"session":"before","rawSession":"shared","executionId":"bg_before","run_ids":[]},
            {"session":"shared","executionId":"bg_checkout","run_ids":[]}
        ]
    })).unwrap()
}

fn setup() -> (Paired, Arc<Recorder>) {
    let remote = computer(&[&focus_agent()]);
    let status = json_of(include_str!(
        "../../../fixtures/worker-control-v1/running-with-loss.json"
    ));
    remote.offer(OPS);
    remote.reply(READ, bytes(&status["reply"])).reply(
        WRITE,
        bytes(&json!({"result":{"worker":"bg_checkout","state":"cancelled"}})),
    );
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&remote))],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    let agent = w.agent.clone();
    w.until("the holder's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    w.rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        assert!(crate::dialog::work::open(
            s,
            tx.window_key(),
            &agent,
            &worker()
        ));
    });
    w.until("the reviewed attempt", |rt| {
        rect_of(rt, "worker-cancel").is_some()
    });
    assert_eq!(calls(&remote, READ), [json!({"worker":"bg_checkout"})]);
    assert!(calls(&w.here, READ).is_empty());
    (w, remote)
}

fn calls(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter(|a| a.method == method)
        .map(|a| a.params)
        .collect()
}

fn press(w: &mut Paired, key: &str) {
    let rect = rect_of(&w.rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(&mut w.rt, rect);
    settle(&mut w.rt, 2);
}

#[test]
fn cancel_reviews_the_current_attempt_and_back_never_sends() {
    let (mut w, remote) = setup();
    press(&mut w, "worker-cancel");
    assert!(drawn(
        &w.rt,
        "This worker has 1 commit on its own branch and uncommitted changes."
    ));
    press(&mut w, "worker-back");
    assert!(calls(&remote, WRITE).is_empty());
    // Returning to the very same button within the double-click interval
    // must not open another review. The later click is a new decision.
    press(&mut w, "worker-cancel");
    assert!(rect_of(&w.rt, "worker-confirm").is_none());
    w.rt.frame(1.);
    press(&mut w, "worker-cancel");
    assert!(calls(&remote, WRITE).is_empty());
    press(&mut w, "worker-confirm");
    w.until("the cancellation answer", |rt| drawn(rt, "Cancelled"));
    assert_eq!(
        calls(&remote, WRITE),
        [json!({"worker":"bg_checkout","action":"cancel"})]
    );
    assert!(calls(&w.here, WRITE).is_empty());
    assert!(rect_of(&w.rt, "worker-pause").is_none());
}

#[test]
fn losing_the_change_offer_closes_the_review_without_cancelling() {
    let (mut w, remote) = setup();
    press(&mut w, "worker-cancel");
    assert!(rect_of(&w.rt, "worker-confirm").is_some());
    remote.offer(&OPS[..1]);
    w.until("only the state is shared", |rt| {
        drawn(rt, "Running")
            && rect_of(rt, "worker-confirm").is_none()
            && rect_of(rt, "worker-pause").is_none()
    });
    remote.offer(OPS);
    w.until("a new review is required", |rt| {
        rect_of(rt, "worker-cancel").is_some()
    });
    assert!(rect_of(&w.rt, "worker-confirm").is_none());
    assert!(calls(&remote, WRITE).is_empty());
    assert!(calls(&w.here, WRITE).is_empty());
}

#[test]
fn a_pause_and_resume_use_only_the_actions_read_after_each_change() {
    let (mut w, remote) = setup();
    let paused = json!({"result":{"worker":"bg_checkout","state":"paused"}});
    remote.replace_reply_when(WRITE, json!({}), &bytes(&paused));
    let mut list = paused;
    list["result"]["actions"] = json!(["resume", "cancel"]);
    list["result"]["paused_by"] = json!("person");
    remote.replace_reply_when(READ, json!({}), &bytes(&list));
    remote.hold_replies(READ);
    press(&mut w, "worker-pause");
    w.until("the fresh choices requested", |_| {
        calls(&remote, READ).len() == 2
    });
    assert!(rect_of(&w.rt, "worker-pause").is_none());
    assert!(rect_of(&w.rt, "worker-resume").is_none());
    remote.release_replies(READ);
    w.until("the offer to resume", |rt| {
        rect_of(rt, "worker-resume").is_some()
    });
    let resuming = json!({"result":{"worker":"bg_checkout","state":"resuming"}});
    remote.replace_reply_when(WRITE, json!({}), &bytes(&resuming));
    let mut list = resuming;
    list["result"]["actions"] = json!(["cancel"]);
    remote.replace_reply_when(READ, json!({}), &bytes(&list));
    w.rt.update(|_, tx| tx.focus("worker-resume", true));
    settle(&mut w.rt, 2);
    crate::screen_tests::physical_return(&mut w.rt);
    w.until("the Resume request", |_| calls(&remote, WRITE).len() == 2);
    w.until("the continuation is not running yet", |rt| {
        drawn(rt, "Resuming…") && rect_of(rt, "worker-cancel").is_some()
    });
    assert_eq!(
        calls(&remote, WRITE),
        [
            json!({"worker":"bg_checkout", "action":"pause"}),
            json!({"worker":"bg_checkout", "action":"resume"})
        ]
    );
    assert!(calls(&w.here, WRITE).is_empty());
    assert!(rect_of(&w.rt, "worker-pause").is_none());
    assert!(rect_of(&w.rt, "worker-resume").is_none());
}

#[test]
fn a_press_held_across_loss_and_return_of_the_same_offer_is_not_a_new_press() {
    let (mut w, remote) = setup();
    let rect = rect_of(&w.rt, "worker-pause").unwrap();
    crate::screen_tests::press_and_hold(&mut w.rt, rect);
    remote.offer(&OPS[..1]);
    w.until("the button gone", |rt| {
        rect_of(rt, "worker-pause").is_none()
    });
    remote.offer(OPS);
    w.until("the button back", |rt| {
        rect_of(rt, "worker-pause").is_some()
    });
    crate::screen_tests::let_go(&mut w.rt, rect);
    settle(&mut w.rt, 3);
    assert!(calls(&remote, WRITE).is_empty());
    assert!(calls(&w.here, WRITE).is_empty());
}

#[test]
fn a_local_review_cannot_survive_the_service_withdrawing_its_controls() {
    use alfonso_core::wire::health::ModuleNames;
    let catalog = || {
        ModuleNames::from_catalog(&serde_json::from_value(json!({
        "generation": 1,
        "modules": [{"module_id":Op::CoreWorkerControl.module(), "ready":true,
            "roles":[],"nonce_verified":true,"control_ops":[],
            "capabilities":{"provides":["worker-control/v1"],"requires":[],"must_never_reach":[]}}]
    })).unwrap())
    };
    let (mut w, _daemon) = connected_window(
        1400.,
        1000.,
        |_, _, _| {},
        |live, here| here.serve_all_here(live),
    );
    let status = json_of(include_str!(
        "../../../fixtures/worker-control-v1/running-with-loss.json"
    ));
    w.here.reply(READ, bytes(&status["reply"]));
    let agent = w.agent.clone();
    w.rt.update(|s, tx| {
        *s.data.module_names = catalog();
        assert!(s.data.module_names.worker_control());
        assert!(
            s.live
                .as_ref()
                .unwrap()
                .here_conn()
                .unwrap()
                .paired_fingerprint()
                .is_none()
        );
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        assert!(crate::dialog::work::open(
            s,
            tx.window_key(),
            &agent,
            &worker()
        ));
    });
    w.until("local worker controls", |rt| {
        rect_of(rt, "worker-cancel").is_some()
    });
    press(&mut w, "worker-cancel");
    assert!(rect_of(&w.rt, "worker-confirm").is_some());
    w.rt.update(|s, _| *s.data.module_names = ModuleNames::default());
    w.until("no local worker controls", |rt| {
        rect_of(rt, "worker-confirm").is_none() && rect_of(rt, "worker-cancel").is_none()
    });
    w.rt.update(|s, _| *s.data.module_names = catalog());
    w.until("a new list of actions", |rt| {
        rect_of(rt, "worker-cancel").is_some()
    });
    assert!(rect_of(&w.rt, "worker-confirm").is_none());
    assert_eq!(calls(&w.here, READ).len(), 2);
    assert!(calls(&w.here, WRITE).is_empty());
}

#[test]
fn a_missing_or_ambiguous_attempt_never_targets_another_execution() {
    use alfonso_core::panes::work_side::current_execution;
    let mut work = worker();
    assert_eq!(current_execution(&work), Some("bg_checkout"));
    work.executions[0].session = "shared".into();
    assert_eq!(current_execution(&work), None);
    work.executions[0].session = "before".into();
    work.executions[1].execution_id = None;
    assert_eq!(current_execution(&work), None);
    work.executions[1].execution_id = Some(work.id.clone());
    assert_eq!(current_execution(&work), None);
    work.executions[1].execution_id = Some("bg_new".into());
    work.ended_at = Some(42);
    assert_eq!(current_execution(&work), None);
}
