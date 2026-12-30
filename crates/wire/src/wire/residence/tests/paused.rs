use super::*;

const SAMPLE: &[u8] = fixture_bytes!("fleet-paused-0115-pretag/response.paused.json");

#[test]
fn paused_fleet_status_row_and_watch_patches() {
    let reply: Value = serde_json::from_slice(SAMPLE).unwrap();
    let mut row = reply["agents"][0].clone();
    let expected = TurnPause {
        reason: "account_limit".into(),
        since_ms: 1_700_000_000_000,
        next_ms: Some(1_700_000_060_000),
    };
    assert_eq!(
        Residence::deserialize(&row).unwrap().paused,
        Some(expected.clone())
    );

    let mut held = resync_release_row(row.clone());
    assert_eq!(held.rows["agent-a"].paused.as_ref(), Some(&expected));
    let patch = |held: &mut Residences, cursor, fields| {
        let notice =
            json!({"kind": "changes", "cursor": cursor, "final": true, "agents": [fields]});
        apply(held, &serde_json::to_vec(&notice).unwrap());
    };
    patch(
        &mut held,
        "e:2",
        json!({"agentId": "agent-a", "activity": "busy"}),
    );
    assert_eq!(held.rows["agent-a"].paused.as_ref(), Some(&expected));
    patch(
        &mut held,
        "e:3",
        json!({"agentId": "agent-a", "paused": null}),
    );
    assert_eq!(held.rows["agent-a"].paused, None);

    patch(
        &mut held,
        "e:4",
        json!({"agentId": "agent-a", "paused": {"since_ms": 1_700_000_120_000_i64, "reason": "new_reason"}}),
    );
    assert_eq!(
        held.rows["agent-a"].paused,
        Some(TurnPause {
            reason: "new_reason".into(),
            since_ms: 1_700_000_120_000,
            next_ms: None,
        })
    );
    row.as_object_mut().unwrap().remove("paused");
    let resync = json!({"kind": "resync", "cursor": "e:5", "final": true, "agents": [row]});
    apply(&mut held, &serde_json::to_vec(&resync).unwrap());
    assert_eq!(held.rows["agent-a"].paused, None);
}
