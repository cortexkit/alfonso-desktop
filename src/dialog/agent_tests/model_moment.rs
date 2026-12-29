use super::*;

const NOW: &str = "model-time-now";
const LATER: &str = "model-time-after_turn";
const CHANGE_COST: Op = Op::CoreRunnerHeadModelChangeCosts;
const SET: Op = Op::CoreRunnerHeadSetModel;

#[derive(Clone, Copy)]
enum ReplyKind {
    Costly,
    Free,
    UnknownMethod,
    UnsupportedRunner,
    Unavailable,
    Lost,
}

fn setup(kind: ReplyKind, facts: impl FnOnce(&mut Value)) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window(true, ChangeReply::Applied, StopReply::Partial);
    let log = calls.clone();
    rt.update(|s, _| {
        hold_facts(s, &id, facts);
        s.project_recorded_chat();
        let mut original = s.data.agent_dialogs.calls.take().unwrap();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op != CHANGE_COST {
                return original(op, params);
            }
            log.0.borrow_mut().push((op, params.clone()));
            let mut answer = json!({
                "agent_id": params["agent_id"], "model": params["model"],
                "current": {"provider":"openai", "model":"pinned"},
                "ask": true, "basis":"the cost answer’s basis", "run_id": "r1",
                "next_step":[{"code":"reasoning_lost"}], "next_run":[],
            });
            match kind {
                ReplyKind::Costly => {}
                ReplyKind::Free => {
                    answer["ask"] = false.into();
                    answer["next_step"] = json!([]);
                }
                ReplyKind::UnsupportedRunner => {
                    answer["ask"] = false.into();
                    answer["next_step"] = json!([]);
                    answer.as_object_mut().unwrap().remove("basis");
                }
                ReplyKind::UnknownMethod => {
                    return Err(costs_not_offered());
                }
                ReplyKind::Unavailable => answer["next_step"] = json!([{"code":"unavailable"}]),
                ReplyKind::Lost => {
                    return Err(CallError::OutcomeUnknown(
                        std::io::Error::other("recorded lost costs answer").into(),
                    ));
                }
            }
            Ok(serde_json::to_vec(&json!({"result":answer})).unwrap())
        }));
    });
    settle(&mut rt, 4);
    (rt, id, calls)
}

fn choose(rt: &mut Runtime<App>, id: &str) {
    open_model(rt, id);
    person(rt);
    press(rt, Key::Up);
    assert!(change_enabled(rt));
    press_on(rt, CHANGE);
    settle(rt, 5);
}

#[test]
fn model_moment_running_choice_binds_the_exact_basis_to_the_fresh_button() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, |_| {});
    choose(&mut rt, &id);
    assert!(rect_of(&rt, NOW).is_some());
    assert!(rect_of(&rt, LATER).is_some());
    assert!(calls.of(SET).is_empty());
    let read = calls.of(CHANGE_COST).pop().unwrap();
    press_on(&mut rt, NOW);
    settle(&mut rt, 5);
    assert_eq!(
        calls.of(SET),
        [
            json!({"agent_id":id,"model":read["model"],"model_from":"next_step","model_basis":"the cost answer’s basis"})
        ]
    );
}

#[test]
fn model_moment_now_check_names_the_request_not_a_fonso_id_in_the_chat_scope() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, |_| {});
    let (_, session) = rt.state.data.chat_of(&id).unwrap();
    rt.update(|s, _| {
        let mut other = s.agent(&id).unwrap().clone();
        assert_ne!(other.id, session);
        other.id = session;
        other.name = "Celia".into();
        s.model.agents.insert(0, other);
    });
    record_checks(&mut rt);
    choose(&mut rt, &id);
    let model =
        json!({"provider":"openai","model":"a-head","variant":"medium","service_tier":"fast"});
    assert_eq!(
        calls.of(CHANGE_COST),
        [json!({"agent_id":id,"model":model})]
    );
    assert!(calls.of(SET).is_empty());

    assert!(rt.accessibility_action(NOW, Action::Click, None));
    settle(&mut rt, 3);
    assert_eq!(
        summaries(&mut rt),
        [("Change Clio’s model to A Head now".into(), false)]
    );
    assert!(confirm(&mut rt, 0));
    assert!(calls.of(SET).is_empty());

    assert!(rt.accessibility_action(NOW, Action::Click, None));
    settle(&mut rt, 5);
    assert_eq!(recorder(&mut rt).asks.len(), 1);
    assert_eq!(
        calls.of(SET),
        [
            json!({"agent_id":id,"model":model,"model_from":"next_step","model_basis":"the cost answer’s basis"})
        ]
    );
}

#[test]
fn model_moment_after_turn_has_no_basis() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, |_| {});
    record_checks(&mut rt);
    choose(&mut rt, &id);
    assert!(rt.accessibility_action(LATER, Action::Click, None));
    settle(&mut rt, 3);
    assert_eq!(
        summaries(&mut rt),
        [(
            "Change Clio’s model to A Head at the end of the turn".into(),
            false
        )]
    );
    assert!(calls.of(SET).is_empty());
    press_on(&mut rt, LATER);
    settle(&mut rt, 5);
    assert_eq!(calls.of(SET)[0]["model_from"], "next_run");
    assert!(calls.of(SET)[0].get("model_basis").is_none());
}

#[test]
fn model_moment_a_cost_free_change_goes_without_a_decision_sheet() {
    let (mut rt, id, calls) = setup(ReplyKind::Free, |_| {});
    choose(&mut rt, &id);
    assert!(rect_of(&rt, NOW).is_none());
    assert_eq!(calls.of(CHANGE_COST).len(), 1);
    assert_eq!(calls.of(SET)[0]["model_from"], "next_step");
    assert_eq!(calls.of(SET)[0]["model_basis"], "the cost answer’s basis");
}

#[test]
fn model_moment_a_pick_at_rest_never_reads_costs() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, ended);
    choose(&mut rt, &id);
    assert!(calls.of(CHANGE_COST).is_empty());
    assert_eq!(calls.of(SET).len(), 1);
    assert!(calls.of(SET)[0].get("model_from").is_none());
}

#[test]
fn model_moment_an_older_service_and_an_unsupported_runner_need_no_choice() {
    for (reply, from) in [
        (ReplyKind::UnknownMethod, None),
        (ReplyKind::UnsupportedRunner, Some("next_run")),
    ] {
        let (mut rt, id, calls) = setup(reply, |_| {});
        choose(&mut rt, &id);
        assert!(rect_of(&rt, LATER).is_none());
        assert_eq!(calls.of(CHANGE_COST).len(), 1);
        assert_eq!(
            calls.of(SET)[0].get("model_from").and_then(Value::as_str),
            from
        );
    }
}

fn ended(page: &mut Value) {
    page["activity"] = "idle".into();
    page["lastRun"]["state"] = "completed".into();
}

fn hold_costs(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.data.agent_dialogs.held_model_costs = Some(Vec::new()));
}

fn release_costs(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        let replies = s.data.agent_dialogs.held_model_costs.take().unwrap();
        s.data.agent_dialogs.replies.extend(replies);
        tx.instant();
    });
    settle(rt, 5);
}

#[test]
fn model_moment_slow_read_opens_waiting_and_an_expired_pick_sends_nothing() {
    let (mut rt, id, calls) = setup(ReplyKind::Free, |_| {});
    hold_costs(&mut rt);
    choose(&mut rt, &id);
    assert!(rect_of(&rt, LATER).is_none());
    for _ in 0..18 {
        rt.frame(0.05);
    }
    assert!(rect_of(&rt, LATER).is_some());
    assert!(rect_of(&rt, NOW).is_none());
    for _ in 0..210 {
        rt.frame(0.05);
    }
    release_costs(&mut rt);
    assert!(calls.of(SET).is_empty());
    assert!(rect_of(&rt, CHANGE).is_some());
    assert!(
        line(
            &rt,
            "That press took too long. Press again to change the model."
        )
        .is_some()
    );
}

#[test]
fn model_moment_the_old_button_does_not_send_when_its_turn_ends() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, |_| {});
    choose(&mut rt, &id);
    let [x, y, w, h] = find(&rt, NOW).rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| {
        hold_facts(s, &id, ended);
        s.project_recorded_chat();
    });
    settle(&mut rt, 4);
    rt.pointer_up(x, y);
    settle(&mut rt, 4);
    assert!(calls.of(SET).is_empty());
    assert!(rect_of(&rt, "model-time-change").is_some());
}

#[test]
fn model_moment_a_turn_ending_before_the_sheet_uses_the_pick_only_once() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, |_| {});
    hold_costs(&mut rt);
    choose(&mut rt, &id);
    assert!(calls.of(SET).is_empty());
    rt.update(|s, _| {
        hold_facts(s, &id, ended);
        s.project_recorded_chat();
    });
    settle(&mut rt, 5);
    assert!(rect_of(&rt, NOW).is_none());
    assert_eq!(calls.of(SET).len(), 1);
    let sent = &calls.of(SET)[0];
    assert!(sent.get("model_basis").is_none());
    assert!(sent.get("model_from").is_none() || sent["model_from"] == "next_run");
    release_costs(&mut rt);
    assert_eq!(calls.of(SET).len(), 1);
}

#[test]
fn model_moment_a_second_assistive_press_never_spends_an_intent_from_old_facts() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, |_| {});
    choose(&mut rt, &id);
    rt.update(|s, _| s.screen_reader.agrees = true);
    assert!(rt.accessibility_action(NOW, Action::Click, None));
    settle(&mut rt, 3);
    assert!(calls.of(SET).is_empty());
    rt.update(|s, _| {
        hold_facts(s, &id, ended);
        s.project_recorded_chat();
    });
    settle(&mut rt, 5);
    assert!(!rt.accessibility_action(NOW, Action::Click, None));
    settle(&mut rt, 4);
    assert!(calls.of(SET).is_empty());
}

#[test]
fn model_moment_an_unavailable_model_has_no_apply_now() {
    let (mut rt, id, calls) = setup(ReplyKind::Unavailable, |_| {});
    choose(&mut rt, &id);
    assert!(rect_of(&rt, NOW).is_none());
    assert!(rect_of(&rt, LATER).is_some());
    assert!(calls.of(SET).is_empty());
}

#[test]
fn model_moment_a_failed_cost_read_can_be_read_again_without_writing() {
    let (mut rt, id, calls) = setup(ReplyKind::Lost, |_| {});
    choose(&mut rt, &id);
    assert!(rect_of(&rt, NOW).is_none());
    press_on(&mut rt, "model-time-try_again");
    settle(&mut rt, 4);
    assert_eq!(calls.of(CHANGE_COST).len(), 2);
    assert!(calls.of(SET).is_empty());
}

fn pending(page: &mut Value, recorded: &str) {
    let sample = agent_scenes::value(recorded);
    let chat = sample["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "chat")
        .unwrap();
    page["model"] = chat["content"]["model"].clone();
    page["modelChange"] = chat["content"]["modelChange"].clone();
}

#[test]
fn model_moment_the_pending_row_opens_the_library_choice_and_keeps_the_running_effort() {
    let (mut rt, _, calls) = setup(ReplyKind::Costly, |page| {
        pending(
            page,
            include_str!("../../../fixtures/chat-list-model-change-v1/effort.json"),
        )
    });
    person(&mut rt);
    press_on(&mut rt, "chat-model-moment");
    settle(&mut rt, 5);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::ModelMoment)
    ));
    assert!(calls.of(SET).is_empty());
    press_on(&mut rt, "model-time-keep");
    settle(&mut rt, 5);
    let sent = calls.of(SET);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["model"],
        json!({"provider":"sample","model":"green","variant":"low"})
    );
    assert_eq!(sent[0]["model_from"], "next_run");
    assert!(sent[0].get("model_basis").is_none());
}

#[test]
fn model_moment_a_recorded_failure_is_explained_beside_the_message_box() {
    let (rt, _, calls) = setup(ReplyKind::Costly, |page| {
        pending(
            page,
            include_str!("../../../fixtures/chat-list-model-change-v1/failed.json"),
        )
    });
    let row = find(&rt, "chat-model-moment");
    let label = row.label.as_deref().unwrap();
    assert_eq!(
        label,
        "Not changed to Green: sample has a problem. The next turn tries it again."
    );
    assert!(calls.of(SET).is_empty());
}

#[test]
fn model_moment_escape_keeps_the_model_and_return_uses_only_the_focused_button() {
    let (mut rt, id, calls) = setup(ReplyKind::Costly, |_| {});
    choose(&mut rt, &id);
    press(&mut rt, Key::Escape);
    assert!(calls.of(SET).is_empty());
    open_model(&mut rt, &id);
    person(&mut rt);
    press(&mut rt, Key::Up);
    rt.frame(1.);
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 5);
    for _ in 0..5 {
        if find(&rt, LATER).focused {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    assert!(find(&rt, LATER).focused);
    assert!(calls.of(SET).is_empty());
    physical_return(&mut rt, true, false);
    physical_return(&mut rt, false, false);
    settle(&mut rt, 5);
    assert_eq!(calls.of(SET)[0]["model_from"], "next_run");
}
