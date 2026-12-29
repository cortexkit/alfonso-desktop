use alfonso_wire::wire::agent_move::{Divergence, moves_reply, status_reply};
use serde_json::Value;

#[test]
fn a_missing_plugin_is_terminal_even_when_the_hub_omits_the_explanation() {
    for (name, count) in [("causes", 1), ("truncated", 20)] {
        let file = format!("../../fixtures/agent-move-v1/import-participant-failed-{name}.json");
        let records: Vec<Value> = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        for side in ["source", "receiver"] {
            let reply = |kind: &str| {
                let key = format!("{side}-{kind}-participant-failed-{name}");
                records.iter().find(|r| r["case"] == key).unwrap()["reply_bytes"]
                    .as_str()
                    .unwrap()
                    .as_bytes()
                    .to_vec()
            };
            let status = status_reply(Ok(reply("status"))).unwrap();
            assert_eq!(
                moves_reply(Ok(reply("moves"))).unwrap(),
                std::slice::from_ref(&status)
            );
            assert_eq!(status.side, side);
            assert_eq!(status.step, "aborted");
            assert!(!status.open() && status.hold.is_none());
            let refusal = status.refusal().unwrap();
            assert_eq!(refusal.module, Some("prefrontal"));
            assert_eq!(refusal.code, Some("participant_failed"));
            let raw: Value = serde_json::from_slice(&reply("status")).unwrap();
            let detail = &raw["result"]["detail"];
            if count == 20 && side == "source" {
                assert_eq!(detail["truncated"], true);
                assert!(detail.get("detail").is_none());
                assert!(detail.get("message").is_none());
                assert!(refusal.message.is_none());
            } else {
                let causes = detail["detail"]["causes"].as_array().unwrap();
                assert_eq!(causes.len(), count);
                assert!(causes.iter().all(|c| c["code"] == "move_part_missing"));
                assert_eq!(refusal.message, detail["message"].as_str());
                if count == 1 {
                    assert!(refusal.message.unwrap().contains("Word Guard"));
                }
            }
        }
    }
}

#[test]
fn both_ends_report_the_same_refusal_in_status_and_the_list() {
    for (name, reason, code, has_ref) in [
        (
            "diverged-import-local-advanced",
            "diverged",
            "local_advanced",
            true,
        ),
        (
            "diverged-import-local-advanced-no-ref",
            "diverged",
            "local_advanced",
            false,
        ),
        (
            "import-participant-failed",
            "participant_refused",
            "participant_failed",
            false,
        ),
    ] {
        let bytes = std::fs::read(format!("../../fixtures/agent-move-v1/{name}.json")).unwrap();
        let rows: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        for (computer, side) in [("A", "source"), ("B", "receiver")] {
            let reply = |method: &str| {
                let mut matching = rows.iter().filter(|row| {
                    let request: Value =
                        serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
                    request["method"] == method && row["computer"] == computer
                });
                let one = matching.next().unwrap();
                assert!(matching.next().is_none());
                one["reply_bytes"].as_str().unwrap().as_bytes().to_vec()
            };
            let status = status_reply(Ok(reply("agent.move_status"))).unwrap();
            assert_eq!(
                moves_reply(Ok(reply("agent.moves"))).unwrap(),
                std::slice::from_ref(&status)
            );
            assert_eq!(status.side, side);
            assert_eq!(status.step, "aborted");
            assert!(!status.open() && status.hold.is_none());
            assert_eq!(status.reason.as_deref(), Some(reason));
            let raw: Value = serde_json::from_slice(&reply("agent.move_status")).unwrap();
            let detail = &raw["result"]["detail"];
            assert_eq!(detail["code"], code);
            assert_eq!(detail.get("ref").is_some(), has_ref);
            let refused = status.refusal().unwrap();
            assert_eq!(refused.message, detail["message"].as_str());
            if code == "participant_failed" {
                assert_eq!(refused.code, Some(code));
                assert!(refused.message.unwrap().contains("Word Guard"));
                assert_eq!(
                    detail["detail"]["reason"],
                    "move_provider_missing:word-guard"
                );
            } else {
                assert!(matches!(refused.divergence, Some(Divergence::Advanced)));
                assert!(refused.message.unwrap().contains("destination"));
            }
        }
    }
}
