use alfonso_wire::wire::work_row::{Outcome, reply};
use serde_json::Value;

/// A worker whose program no longer has the effort it was started with: the row
/// keeps the plain sentence it always had, whatever causes come beside it.
#[test]
fn a_worker_without_its_effort_keeps_the_plain_sentence() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../fixtures/work-row-v1.2/worker-failed-effort-unavailable.json"
    ))
    .unwrap();
    let read = |body: &Value| {
        let Outcome::Found(found) = reply(Ok(serde_json::to_vec(body).unwrap())) else {
            panic!("a failed worker's row couldn't be read")
        };
        found.work
    };
    let mut body = sample["reply"].clone();
    let causes = body["result"]["causes"].as_array().unwrap();
    assert!(causes.iter().any(|it| it["code"] == "effort_unavailable"));
    let row = read(&body);
    assert_eq!(row.state, "error");
    assert_eq!(row.failure.as_deref(), body["result"]["failure"].as_str());
    assert!(row.failure.is_some());
    body["result"].as_object_mut().unwrap().remove("causes");
    assert_eq!(read(&body), row);
}
