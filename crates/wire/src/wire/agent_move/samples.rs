//! The recorded moves, by the name of each case.

use serde_json::Value;
use subc_client_rs::CallError;

use super::{Move, abort_reply, moves_reply, status_reply};

pub const SETS: [&str; 7] = [
    fixture!("agent-move-v1/admission.json"),
    fixture!("agent-move-v1/progress.json"),
    fixture!("agent-move-v1/outcomes.json"),
    fixture!("agent-move-v1/participant-refused.json"),
    fixture!("agent-move-v1/moves-list.json"),
    fixture!("agent-move-v1/folder-missing.json"),
    fixture!("agent-move-v1/receiver-hold.json"),
];

/// Every recorded case, in the files' order.
pub fn cases() -> Vec<Value> {
    SETS.iter()
        .flat_map(|set| serde_json::from_str::<Vec<Value>>(set).expect("a sample set"))
        .collect()
}

/// The recorded case called `name`.
pub fn case(name: &str) -> Value {
    cases()
        .into_iter()
        .find(|case| case["case"] == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

/// The recorded answer called `name` of which computers can take a Fonso.
pub fn recorded_targets(name: &str) -> Value {
    let set: Vec<Value> =
        serde_json::from_str(fixture!("agent-move-v1/targets.json")).expect("a sample set");
    set.into_iter()
        .find(|case| case["case"] == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

/// The request a case recorded.
pub fn request(case: &Value) -> Value {
    serde_json::from_str(case["request_bytes"].as_str().expect("request bytes"))
        .expect("request JSON")
}

/// What the app's call returns for a recorded reply: its bytes, or the
/// refusal a module's error body becomes.
pub fn answer(case: &Value) -> Result<Vec<u8>, CallError> {
    let bytes = case["reply_bytes"]
        .as_str()
        .expect("reply bytes")
        .as_bytes()
        .to_vec();
    match case["outcome"].as_str() {
        Some("response") => Ok(bytes),
        Some("error") => Err(CallError::Module(
            serde_json::from_slice(&bytes).expect("a recorded refusal"),
        )),
        other => panic!("{}: no single reply for {other:?}", case["case"]),
    }
}

/// The record a recorded status, move list or stop reply carries.
pub fn record(name: &str) -> Move {
    let case = case(name);
    match request(&case)["method"].as_str() {
        Some("agent.moves") => moves_reply(answer(&case)).unwrap().remove(0),
        Some("agent.move_abort") => abort_reply(answer(&case)).unwrap(),
        _ => status_reply(answer(&case)).unwrap(),
    }
}
