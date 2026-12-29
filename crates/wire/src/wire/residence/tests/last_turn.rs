use super::*;

const FAILED: &str = fixture!("fleet-status-v1-0.1.1/response.last-turn-failed.json");
const RECOVERED: &str = fixture!("fleet-status-v1-0.1.1/response.last-turn-recovered.json");

#[test]
fn last_turn_failure_replays_the_fleet_status_recordings() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/fleet-status-v1-0.1.1");
    let manifest = fixture!("fleet-status-v1-0.1.1/SHA256SUMS");
    for line in manifest.lines() {
        let (_, name) = line.split_once("  ").unwrap();
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        if name.starts_with("request.") {
            assert_eq!(value["method"], "fleet.status", "{name}");
            let params = match name {
                "request.fleet-status-full.json" => json!({}),
                "request.fleet-status-unchanged.json" => json!({"token": "0123456789abcdef:7"}),
                "request.fleet-status-invalid.json" => json!({"unexpected": true}),
                _ => panic!("unrecognized request: {name}"),
            };
            assert_eq!(value["params"], params, "{name}");
        } else if name.starts_with("expect.") {
            assert_eq!(value, json!({"frame": "error", "code": "invalid_request"}));
        } else {
            let agents = value["agents"]
                .as_array()
                .unwrap_or_else(|| panic!("{name}"));
            assert!(!agents.is_empty(), "{name}");
            let mut held = Residences::default();
            let resync =
                json!({"kind": "resync", "cursor": "e:1", "final": true, "agents": agents});
            apply(&mut held, &serde_json::to_vec(&resync).unwrap());
            assert_eq!(held.rows.len(), agents.len(), "{name}");
            for entry in agents {
                let id = entry["agentId"].as_str().unwrap();
                assert_eq!(
                    held.rows[id].last_turn_failed.is_some(),
                    name == "response.last-turn-failed.json",
                    "{name}: {id}"
                );
            }
        }
    }
}

#[test]
fn last_turn_failure_is_optional_on_full_rows_and_patches() {
    let row = |sample: &str| serde_json::from_str::<Value>(sample).unwrap()["agents"][0].clone();
    let failed = row(FAILED);
    let recovered = row(RECOVERED);
    let mut held = resync_release_row(failed.clone());
    let failure = LastTurnFailed {
        at_ms: 1700000000000,
        code: "model_error".into(),
        message: "Fixture error".into(),
        in_a_row: 1,
    };
    assert_eq!(
        held.rows["agent-a"].last_turn_failed.as_ref(),
        Some(&failure)
    );

    let patch = |held: &mut Residences, entry| {
        let notice = json!({"kind": "changes", "cursor": "e:2", "final": true, "agents": [entry]});
        apply(held, &serde_json::to_vec(&notice).unwrap());
    };
    patch(&mut held, json!({"agentId": "agent-a", "activity": "idle"}));
    assert_eq!(
        held.rows["agent-a"].last_turn_failed.as_ref(),
        Some(&failure)
    );
    patch(
        &mut held,
        json!({"agentId": "agent-a", "last_turn_failed": null}),
    );
    assert_eq!(held.rows["agent-a"].last_turn_failed, None);
    patch(
        &mut held,
        json!({"agentId": "agent-a", "last_turn_failed": failed["last_turn_failed"]}),
    );
    assert_eq!(
        held.rows["agent-a"].last_turn_failed.as_ref(),
        Some(&failure)
    );
    patch(
        &mut held,
        json!({"agentId": "agent-a", "last_turn_failed": {"at_ms": "unreadable"}}),
    );
    assert_eq!(held.rows["agent-a"].last_turn_failed, None);

    let mut unreadable = failed;
    unreadable["last_turn_failed"]["in_a_row"] = json!([]);
    assert_eq!(
        resync_release_row(unreadable).rows["agent-a"].last_turn_failed,
        None
    );
    assert_eq!(
        resync_release_row(recovered).rows["agent-a"].last_turn_failed,
        None
    );
}
