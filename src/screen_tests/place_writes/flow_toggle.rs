use super::*;
use alfonso_core::gate::Operation;
use alfonso_core::wire::flows::Toggle;

// Add allowed_actions to the rows from fixtures/flows-phone-v1, which were
// recorded before Automations listed the actions it allows.
fn actions(rt: &mut Runtime<App>, state: &str, allowed: Value) {
    change_under(rt, Component::FlowDetails, |s| {
        flows_read(s, |rows| {
            let row = rows.iter_mut().find(|row| row["flow_id"] == FLOW).unwrap();
            row["state"] = state.into();
            row["allowed_actions"] = allowed;
        });
    });
}

fn toggle_key(rt: &Runtime<App>) -> String {
    format!("flow-{}-toggle", pane_id(&rt.state, Component::FlowDetails))
}

fn click_toggle(rt: &mut Runtime<App>) {
    let rect = rect_of(rt, &toggle_key(rt)).expect("Pause or Resume button is drawn");
    click(rt, rect);
}

#[test]
fn flow_toggle_keyboard_and_pointer_each_spend_one_press_until_the_overview_changes() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(
        &folder,
        calls.sender(|_, _| Some(Ok(br#"{"result":{"changed":false}}"#.to_vec()))),
        false,
    );

    assert!(rect_of(&rt, &toggle_key(&rt)).is_none(), "older reply");
    actions(&mut rt, "enabled", json!(["pause", "uninstall"]));
    assert!(top_of(&rt, "Pause").is_some());
    tap(&mut rt, Key::Text("p".into()));
    assert_eq!(
        calls.requests(),
        [(Op::BasalFlowDisable, json!({"flow_id": FLOW}))]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation {
            kind: "flow.disable",
            target: FLOW.into(),
            choice: "pause".into(),
        }]
    );
    assert!(top_of(&rt, "Pausing…").is_some());
    assert_eq!(rt.state.data.flows.toggling(FLOW), Some(Toggle::Pause));
    tap(&mut rt, Key::Text("p".into()));
    tap(&mut rt, Key::Text("x".into()));
    assert!(rt.state.data.flows.armed.is_none());
    assert_eq!(calls.requests().len(), 1);
    assert!(crate::gate::take_authorized().is_empty());

    actions(&mut rt, "disabled", json!(["resume", "uninstall"]));
    assert!(top_of(&rt, "Resume").is_some());
    click_toggle(&mut rt);
    assert_eq!(
        calls.requests(),
        [
            (Op::BasalFlowDisable, json!({"flow_id": FLOW})),
            (Op::BasalFlowEnable, json!({"flow_id": FLOW})),
        ]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation {
            kind: "flow.enable",
            target: FLOW.into(),
            choice: "resume".into(),
        }]
    );
    assert!(top_of(&rt, "Resuming…").is_some());
    actions(&mut rt, "enabled", json!([]));
    assert!(rect_of(&rt, &toggle_key(&rt)).is_none());
    assert!(top_of(&rt, "Uninstall").is_none());
}

#[test]
fn flow_toggle_refusal_uses_uninstalls_place_and_a_lost_answer_reads_once() {
    let folder = Folder::new();
    for lost in [false, true] {
        let calls = Recorded::default();
        let mut rt = flow_window(&folder, calls.sender(move |op, _| {
            Some(match op {
                Op::BasalFlowDisable if lost => Err(CallError::OutcomeUnknown("link closed".into())),
                Op::BasalFlowDisable => Err(CallError::Module(subc_protocol::ErrorBody::new(
                    "test_refusal", "Not shown in the pane",
                ))),
                Op::BasalFlowOverview => Ok(json!({"result":{"flows":[{
                    "flow_id": FLOW, "title": "Synthetic flow", "state": "disabled", "allowed_actions":["resume"]
                }]}}).to_string().into_bytes()),
                _ => panic!("a press must not send {op:?}"),
            })
        }), false);
        actions(&mut rt, "enabled", json!(["pause", "uninstall"]));
        click_toggle(&mut rt);
        let mut expected = vec![(Op::BasalFlowDisable, json!({"flow_id": FLOW}))];
        if lost {
            expected.push((Op::BasalFlowOverview, json!({})));
            assert!(top_of(&rt, "Resume").is_some());
        } else {
            assert!(top_of(&rt, "This computer refused to pause the automation.").is_some());
        }
        assert_eq!(calls.requests(), expected);
        assert!(rt.state.data.flows.toggling(FLOW).is_none());
    }
}

#[test]
fn flow_toggle_does_not_send_from_a_script_window() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = flow_window(&folder, calls.sender(|_, _| None), true);
    actions(&mut rt, "enabled", json!(["pause", "uninstall"]));
    tap(&mut rt, Key::Text("p".into()));
    click_toggle(&mut rt);
    assert_eq!(calls.requests(), []);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(rt.state.data.flows.toggling(FLOW).is_none());
}
