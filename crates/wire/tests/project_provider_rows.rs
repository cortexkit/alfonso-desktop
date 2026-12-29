//! The failure sentence remains useful to readers that predate structured
//! causes. Check both versions against the same recorded worker.

use alfonso_wire::wire::work_row::{Outcome, reply};
use serde_json::Value;

#[test]
fn a_project_provider_refusal_keeps_the_failed_worker_and_its_explanation() {
    for (name, code) in [
        ("not-allowed", "project_provider_not_allowed"),
        ("rule-unusable", "project_provider_rule_unusable"),
    ] {
        let file = format!(
            "{}/../../fixtures/work-row-v1.2/worker-failed-project-provider-{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let sample: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let mut body = sample["reply"].clone();
        let row = &body["result"];
        assert_eq!(row["causes"][0]["code"], "no_model_available");
        assert_eq!(row["causes"][1]["module"], "striatum");
        assert_eq!(row["causes"][1]["code"], code);
        let read = |b: &Value| {
            let Outcome::Found(found) = reply(Ok(serde_json::to_vec(b).unwrap())) else {
                panic!("missing work row")
            };
            found
        };
        let original = read(&body);
        assert_eq!(original.work.state, "error");
        assert_eq!(original.work.id, row["id"].as_str().unwrap());
        let message = row["failure"].as_str().unwrap().to_owned();
        body["result"]
            .as_object_mut()
            .unwrap()
            .remove("causes")
            .unwrap();
        assert_eq!(read(&body), original);
        body["result"]
            .as_object_mut()
            .unwrap()
            .remove("failure")
            .unwrap();
        assert_eq!(original.work.failure.as_deref(), Some(message.as_str()));
        assert_ne!(original, read(&body));
    }
}
