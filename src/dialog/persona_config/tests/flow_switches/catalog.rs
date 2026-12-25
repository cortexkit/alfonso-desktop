use std::cell::Cell;

use super::*;

const PACKAGE: &str = "@example/flow-daily-review";
const COPY: &str = "example--flow-daily-review_e410d96c733dc361";
const PERSONA: &str = "example.persona-automations";

fn sample(answer: Option<bool>) -> Value {
    let vector: Value = serde_json::from_str(match answer {
        None => {
            include_str!("../../../../../fixtures/persona-flows-v1-1226-pretag/list-catalog.json")
        }
        Some(false) => include_str!(
            "../../../../../fixtures/persona-flows-v1-1226-pretag/list-catalog-after-disable.json"
        ),
        Some(true) => include_str!(
            "../../../../../fixtures/persona-flows-v1-1226-pretag/list-catalog-after-clear.json"
        ),
    })
    .unwrap();
    vector["reply"].clone()
}

fn list(agent: &str, answer: Option<bool>) -> Value {
    let mut reply = sample(answer);
    reply["result"]["agent_id"] = json!(agent);
    reply
}

fn configuration(answer: Option<bool>) -> Value {
    let mut config = flow_scenes::configuration_reply();
    let flow = &mut config["result"]["flows"][0];
    flow["checked"] = json!(answer != Some(false));
    flow["flow_ids"] = json!([COPY]);
    flow["package"] = json!(PACKAGE);
    flow["title"] = json!("Daily review");
    flow["locked"] = json!(false);
    flow["need"] = json!("optional");
    config["result"]["flows"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    config["result"]["persona"]["id"] = json!(PERSONA);
    config["result"]["revision"] = json!(match answer {
        None => 7,
        Some(false) => 8,
        Some(true) => 9,
    });
    config
}

fn overview(agent: &str) -> Vec<Value> {
    let mut flows = flow_scenes::copies_flows(agent, 0);
    flows.truncate(1);
    let copy = &mut flows[0];
    copy["flow_id"] = json!(COPY);
    copy["persona"]["id"] = json!(PERSONA);
    copy["persona"]["package"] = json!(PACKAGE);
    copy["managed_by"]["persona_id"] = json!(PERSONA);
    flows
}

fn install_replay(s: &mut App, agent: &str, calls: &Calls) {
    let last = Rc::new(Cell::new(None));
    let (seen, answered) = (calls.clone(), last.clone());
    let mut defaults = s.data.agent_dialogs.calls.take().unwrap();
    s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
        if op != Op::CoreAgentConfiguration {
            return defaults(op, params);
        }
        seen.borrow_mut().push((op, params));
        Ok(configuration(answered.get()).to_string().into_bytes())
    }));
    let seen = calls.clone();
    s.place_write_calls = Some(Box::new(move |op, params| {
        seen.borrow_mut().push((op, params.clone()));
        match op {
            Op::CorePersonaFlowsOverride => {
                let clear = params["clear"] == true;
                last.set(Some(clear));
                let vector: Value = serde_json::from_str(if clear {
                    include_str!("../../../../../fixtures/persona-flows-v1-1226-pretag/override-catalog-clear.json")
                } else {
                    include_str!("../../../../../fixtures/persona-flows-v1-1226-pretag/override-catalog-disable.json")
                }).unwrap();
                let mut reply = vector["reply"].clone();
                reply["result"]["agent"] = params["agent"].clone();
                Some(Ok(reply.to_string().into_bytes()))
            }
            Op::CorePersonaFlowsList => {
                Some(Ok(list(params["agent"].as_str().unwrap(), last.get())
                    .to_string()
                    .into_bytes()))
            }
            other => panic!("unexpected call {other:?} {params}"),
        }
    }));
    source::read_again(&mut s.data, agent);
    hold(s, agent, overview(agent), &list(agent, None));
}

fn ready(
    rt: &Runtime<App>,
    revision: u64,
    home: alfonso_core::panes::persona_config::copies::Home,
) -> bool {
    entries(rt).iter().any(
        |entry| matches!(&entry.part, Part::Copy(copy) if copy.id == COPY && copy.home == home),
    ) && toggle_at(rt, &Host::Copy(COPY.into())).is_some_and(|toggle| {
        toggle.switch.pressable && toggle.stamp.configured.1 == Some(revision)
    })
}

fn return_on_catalog_switch(rt: &mut Runtime<App>) {
    bring(rt, &tab::facts_key(COPY));
    let key = switch_key(&Host::Copy(COPY.into()));
    rt.update(move |_, tx| tx.focus(&key, true));
    settle(rt, 2);
    rt.key(KeyEvent::from(Key::Enter));
}

#[test]
fn return_on_a_catalog_switch_reads_the_new_configuration_before_the_next_change() {
    use alfonso_core::panes::persona_config::copies::Home;

    let (mut rt, agent) = flows_window(0);
    let calls = Calls::default();
    let (id, seen) = (agent.clone(), calls.clone());
    rt.update(move |s, _| {
        s.data.decide_for_test(&id);
        install_replay(s, &id, &seen);
    });
    open_copy(&mut rt, COPY);
    wait_for(&mut rt, "the Catalog switch on revision 7", |rt| {
        ready(rt, 7, Home::Active)
    });
    calls.borrow_mut().clear();
    crate::gate::take_attempted();
    crate::gate::take_authorized();

    let host = Host::Copy(COPY.into());
    let stale = toggle_at(&rt, &host).unwrap();
    let id = agent.clone();
    rt.update(move |s, _| {
        let mut newer = list(&id, None);
        newer["result"]["flows"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["package"] == PACKAGE)
            .unwrap()["package_version"] = json!("1.3.0");
        hold(s, &id, overview(&id), &newer);
    });
    deliver(&mut rt, stale);
    assert!(
        calls.borrow().is_empty(),
        "a press drawn for the previous package version sent"
    );
    assert!(crate::gate::take_attempted().is_empty());

    let before_edit = toggle_at(&rt, &host).unwrap();
    rt.update(|s, _| uncheck_a_tool(s));
    assert!(!toggle_at(&rt, &host).is_some_and(|toggle| toggle.switch.pressable));
    deliver(&mut rt, before_edit);
    assert!(
        crate::gate::take_attempted().is_empty(),
        "an unsaved edit let the old press reach the gate"
    );
    rt.update(|s, _| uncheck_a_tool(s));

    return_on_catalog_switch(&mut rt);
    wait_for(&mut rt, "the Catalog flow Off on revision 8", |rt| {
        ready(rt, 8, Home::Off)
    });
    assert!(toggle_at(&rt, &host).unwrap().switch.request.clear);
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (
                Op::CorePersonaFlowsOverride,
                json!({"agent": agent, "package": PACKAGE, "disabled": true})
            ),
            (Op::CorePersonaFlowsList, json!({"agent": agent})),
            (Op::CoreAgentConfiguration, json!({"agentId": agent})),
        ]
    );
    calls.borrow_mut().clear();

    return_on_catalog_switch(&mut rt);
    wait_for(&mut rt, "the Catalog flow Active on revision 9", |rt| {
        ready(rt, 9, Home::Active)
    });
    assert!(!toggle_at(&rt, &host).unwrap().switch.request.clear);
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (
                Op::CorePersonaFlowsOverride,
                json!({"agent": agent, "package": PACKAGE, "clear": true})
            ),
            (Op::CorePersonaFlowsList, json!({"agent": agent})),
            (Op::CoreAgentConfiguration, json!({"agentId": agent})),
        ]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [
            Operation::persona_flow(&agent, PACKAGE, false),
            Operation::persona_flow(&agent, PACKAGE, true),
        ]
    );
}
