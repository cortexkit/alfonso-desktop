//! The vault's refusals of a second key for one connection, taken from its
//! recording of them. The pictures and the window tests take these answers
//! from here alone.

use serde_json::Value;

const RECORDED: &str = include_str!("../../../../fixtures/connect-ref-bound-v1/desktop.json");

fn steps() -> Vec<Value> {
    let mut recorded: Value = serde_json::from_str(RECORDED).expect("the pinned answers read");
    assert_eq!(recorded["v"], "ck-connect-ref-bound-samples/v1");
    serde_json::from_value(recorded["steps"].take()).expect("the recorded steps")
}

/// The refusal that answers `method`. The recorded vault refuses a start and
/// a create this way, and a save only through its session.
pub(super) fn reply(method: &str) -> Value {
    steps()
        .into_iter()
        .filter(|step| step["method"] == method)
        .map(|mut step| step["reply"]["body"].take())
        .find(|body| body["result"]["error"]["code"] == "connect_ref_bound")
        .expect("a recorded refusal")
}

/// The event that ends a session whose key came second.
#[cfg(test)]
pub(super) fn event() -> Value {
    steps()
        .into_iter()
        .filter_map(|mut step| step["replies"].as_array_mut().map(std::mem::take))
        .flatten()
        .map(|mut reply| reply["body"].take())
        .find(|body| body["event"] == "failed")
        .expect("a recorded ending")
}
