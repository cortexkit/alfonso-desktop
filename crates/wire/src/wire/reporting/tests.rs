use serde_json::Value;
use subc_client_rs::CallError;

use super::*;
use crate::wire::agent_details::Failure;

fn case(name: &str) -> Value {
    let samples: Value =
        serde_json::from_str(fixture!("agent-supervisor-app-v1/samples.json")).unwrap();
    samples[name].clone()
}

fn served(case: &Value) -> Result<Vec<u8>, CallError> {
    let reply = &case["reply"];
    if reply.get("code").is_some() {
        return Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ));
    }
    Ok(serde_json::to_vec(reply).unwrap())
}

/// The app sends exactly the requests Prefrontal's samples record: a head
/// under a workspace head, and back under the person with an explicit null,
/// which is not the same as leaving the member out.
#[test]
fn a_supervisor_change_sends_the_sampled_request_and_reads_what_was_set() {
    for (name, supervisor) in [("set", Some("agent_1010101010101010")), ("clear", None)] {
        let case = case(name);
        let params = &case["request"]["params"];
        let request = set_supervisor(
            params["agent_id"].as_str().unwrap(),
            supervisor,
            params["request_key"].as_str().unwrap(),
        );
        let sent: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(sent, case["request"], "{name}");
        assert_eq!(
            set_supervisor_reply(served(&case)),
            Ok(SupervisorSet {
                supervisor_agent_id: supervisor.map(str::to_owned)
            }),
            "{name}"
        );
        let operation = request.operation();
        assert_eq!(operation.kind, "agent.set_supervisor");
        assert_eq!(operation.target, params["agent_id"].as_str().unwrap());
    }
    assert!(
        case("supervisor-field-required")["request"]["params"]
            .get("supervisor_agent_id")
            .is_none(),
        "the sample that leaves the member out is refused"
    );
}

#[test]
fn each_sampled_refusal_reads_as_its_code() {
    for (name, code) in [
        ("invalid-supervisor", "invalid_supervisor"),
        ("cycle", "supervisor_cycle"),
        ("set-declined", "operator_declined"),
        ("supervisor-field-required", "invalid_params"),
        ("spoof-refused", "caller_not_admitted"),
    ] {
        assert_eq!(
            set_supervisor_reply(served(&case(name))),
            Err(Failure::Refused(code.into())),
            "{name}"
        );
    }
    // The person couldn't be asked at all.
    assert_eq!(
        set_supervisor_reply(served(&case("confirmation-unavailable"))),
        Err(Failure::CannotAsk)
    );
    let lost = CallError::OutcomeUnknown(std::io::Error::other("no answer came").into());
    assert_eq!(set_supervisor_reply(Err(lost)), Err(Failure::Unanswered));
}
