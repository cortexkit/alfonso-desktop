use super::*;
use crate::source::quick_sessions::tests::Rig;
use alfonso_core::wire::Op;
use alfonso_core::wire::context::SessionRef;
use subc_client_rs::ConnectionState;

const OLD: KeyWords = ("thalamus-harness", "google", "gemini-4-neon", Some("xhigh"));
const NEW: KeyWords = ("broca", "anthropic", "claude-opus-5-6", None);
type KeyWords = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);

fn detail((runner, provider, model, effort): KeyWords) -> Value {
    let mut reply =
        json!({"runnerModule": runner, "runnerHeadModel": {"provider": provider, "model": model}});
    if let Some(effort) = effort {
        reply["runnerHarness"] = json!("antigravity");
        reply["runnerHeadModel"]["variant"] = json!(effort);
    }
    json!({"result": reply})
}

fn fleet(data: &mut Data, agent: &str, chat: Option<(&str, &str)>) {
    let home =
        chat.map(|(harness, id)| json!({"harness": harness, "session": id, "state": "active"}));
    let notice = json!({"kind": "changes", "cursor": "move:1", "final": true, "agents": [
        {"agentId": agent, "activity": "busy", "residence": home}
    ]});
    data.apply_residences(residence::Update::Notice(residence::notice_for_tests(
        notice.to_string().as_bytes(),
    )));
}

fn decoded(words: KeyWords) -> Result<details::Read, (String, bool)> {
    Ok(details::details(detail(words).to_string().as_bytes()).unwrap())
}

#[test]
fn moved_model_details_read_before_between_and_after_home_updates() {
    for gap in [false, true] {
        for reply_before_departure in [false, true] {
            let mut data = pinned_fleet();
            fleet(&mut data, SAM, Some(("antigravity", "old")));
            let change = alfonso_core::live::details_change(data.residence(SAM));
            let (before, _) = data.details.ask(SAM, change).unwrap();
            if reply_before_departure {
                data.finish_details(SAM.into(), before, decoded(OLD));
                assert_eq!(data.chat_model_inputs(SAM).0.unwrap().model, OLD.2);
            }
            let between = if gap {
                fleet(&mut data, SAM, None);
                assert!(data.chat_of(SAM).is_none());
                // Deliver a read competing with the new home notice. The
                // second transition must invalidate it even with no change
                // to the board or latest activity.
                let (read, _) = data.details.ask(SAM, change).unwrap();
                if reply_before_departure {
                    data.finish_details(SAM.into(), read, decoded(OLD));
                }
                Some(read)
            } else {
                None
            };
            fleet(&mut data, SAM, Some(("broca", "new")));
            assert!(data.model_waiting_after_move(SAM));
            assert!(data.details.wants(SAM, change));
            if let Some(between) = between {
                data.finish_details(SAM.into(), between, decoded(OLD));
            }
            let (after, _) = data.details.ask(SAM, change).unwrap();
            data.finish_details(SAM.into(), after, decoded(NEW));
            data.finish_details(SAM.into(), before, decoded(OLD));
            let displayed = data.chat_model_inputs(SAM).0.unwrap();
            assert_eq!(displayed.model, NEW.2);
            assert!(displayed.variant.is_none());
            assert!(data.details_of(SAM).unwrap().runner_harness.is_none());
        }
    }
}

#[test]
fn moved_model_refreshes_over_a_restored_link_before_the_fleet_catches_up() {
    let mut rig = Rig::with_service();
    let method = Op::CoreAgentDetails.name();
    rig.service().script.always(method, detail(OLD));
    let id = pinned_fleet().fleet.agents[SAM].clone();
    rig.rt
        .state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(move |data| {
            data.apply_fleet_identity(alfonso_core::wire::fleet::IdentityUpdate::Listed(vec![id]));
            fleet(data, SAM, Some(("antigravity", "old")));
        });
    rig.until("the fleet names the Fonso", |rig| {
        rig.rt.state.agent(SAM).is_some()
    });
    let agent = SAM.to_owned();
    rig.rt.update(|s, _| {
        s.show_alone(agent.clone());
    });
    let model_is = |rig: &Rig, model: &str| {
        rig.rt
            .state
            .data
            .chat_model_inputs(&agent)
            .0
            .is_some_and(|head| head.model == model)
    };
    rig.until("the first model read", |rig| model_is(rig, OLD.2));
    let epoch = rig.service().consumer.current_epoch();
    rig.service().disconnect();
    rig.rt.update(|s, _| {
        connection::connection_changed(&mut s.data, ConnectionState::Dropped);
    });
    rig.service().script.always(method, detail(NEW));
    rig.service().reconnect();
    rig.until("the next connection", |rig| {
        rig.service().consumer.current_epoch() != epoch
    });
    let epoch = rig.service().consumer.current_epoch();
    let from = SessionRef {
        harness: "antigravity".into(),
        runner: "thalamus-harness".into(),
        session: "old".into(),
    };
    let to = SessionRef {
        harness: "broca".into(),
        runner: "broca".into(),
        session: "new".into(),
    };
    let op = Op::McSessionData;
    let meta = format!("{} meta", op.name());
    rig.service().script.queue_refused(&meta, json!({
        "code":"session_moved", "message":"the chat moved", "detail":{"session":from,"moved_to":to}
    }));
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/mc-app-read-samples-v18/meta.json"
    ))
    .unwrap();
    rig.service()
        .script
        .serve(&meta, move |_| recorded["response"].clone());
    let conn = alfonso_core::wire::conn::Conn::Here(rig.service().consumer.clone());
    rig.rt.update(|s, _| {
        let moves = s.data.context_moves.on(&conn);
        let result = s.live.as_ref().unwrap().runtime.block_on(moves.read(
            &conn,
            op,
            json!({"session":from,"section":"meta"}),
        ));
        assert_eq!(result.unwrap().1.as_ref(), Some(&to));
    });
    rig.until("the quiet model line before details can be read", |rig| {
        rig.rt.state.data.model_waiting_after_move(&agent)
    });
    rig.rt.update(|s, _| {
        connection::connection_changed(&mut s.data, ConnectionState::Restored { epoch });
    });
    rig.until("the destination details before the fleet notice", |rig| {
        model_is(rig, NEW.2)
    });
    assert_eq!(rig.rt.state.data.chat_of(&agent).unwrap().1, "old");

    let read_count = |rig: &Rig| {
        rig.service()
            .received()
            .iter()
            .filter(|request| request.op == method && request.body["params"]["agentId"] == agent)
            .count()
    };
    let before = read_count(&rig);
    rig.rt
        .update(|s, _| fleet(&mut s.data, &agent, Some(("broca", "new"))));
    rig.until("the destination home and its new read", |rig| {
        read_count(rig) > before && model_is(rig, NEW.2)
    });
}
