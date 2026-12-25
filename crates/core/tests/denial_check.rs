use alfonso_core::panes::permissions::revocable;
use alfonso_core::wire::permissions::*;
use serde_json::{Value, json};

fn cases() -> Value {
    let mut suite: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/permissions-deny-revoke-v1/cases.json"
    ))
    .unwrap();
    suite["cases"].take()
}

fn body(result: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result":result})).unwrap()
}

#[test]
fn a_refused_device_check_is_not_a_removal() {
    let data = cases();
    for name in ["revoke-deny-check-declined", "revoke-deny-check-failed"] {
        let c = &data[name];
        assert_eq!(c["published"], json!([]));
        let response = revoke_outcome(Ok(body(&c["reply"])));
        assert_eq!(response, Revoke::CheckNotCompleted);
        assert_eq!(response.words(), CHECK_NOT_COMPLETED);
    }
    for route in ["local-desktop", "paired-desktop"] {
        for rule in ["allow", "deny", "unknown-effect"] {
            let row = &data[format!("revoke-{rule}-{route}")];
            assert_eq!(
                row["operator_confirm"]["operation"],
                if rule == "allow" {
                    "permissions.revoke"
                } else {
                    "permissions.unblock"
                }
            );
            assert_eq!(revoke_outcome(Ok(body(&row["reply"]))), Revoke::Revoked);
        }
    }
    for name in [
        "all-computers-after-check-required",
        "all-computers-unchecked-revoke-pending",
    ] {
        let row = &data[name];
        assert_eq!(
            scoped_revoke_outcome(Ok(body(&row["reply"])), &row["request"]),
            Scoped::Accepted(None)
        );
    }
}

#[test]
fn the_same_denial_is_available_after_an_unchecked_removal_is_refused() {
    let data = cases();
    let case = &data["guard-confirms-check-required"];
    assert_eq!(case["confirmation"]["outcome"], "check_required");
    let before = &case["inventory_before_request"];
    let after = &case["inventory_after_confirmation"];
    assert_eq!(before["version"], after["version"]);
    let mut held = Permissions::default();
    held.begin_read();
    held.apply_read(list_outcome(Ok(body(before))));
    let row = |p: &Permissions| {
        p.inventory
            .as_ref()
            .unwrap()
            .grants
            .iter()
            .find(|row| row.id == "plxr_deny")
            .unwrap()
            .clone()
    };
    let grant = row(&held);
    assert_eq!(grant.effect, Effect::Deny);
    assert!(revocable(&held, &grant));
    let refused_read = &data["revoke-inventory-read-failed"];
    assert_eq!(revoke_params(&grant), refused_read["request"]);
    let reply = revoke_outcome(Ok(body(&refused_read["reply"])));
    assert_eq!(reply, Revoke::Pending(None));
    held.revoked(&grant, reply, None);
    assert_eq!(held.revoke_of(&grant), Some(&Revoke::Pending(None)));
    assert!(!revocable(&held, &grant));
    held.read_whole_next();
    assert_eq!(held.begin_read(), None);
    held.apply_read(list_outcome(Ok(body(&case["inventory_revoke_pending"]))));
    assert!(row(&held).revoke_pending);
    // The full list now owns the pending mark, not the earlier receipt.
    assert!(!revocable(&held, &row(&held)));
    assert_eq!(held.saved.len(), 1);
    held.begin_read();
    held.apply_read(list_outcome(Ok(body(after))));
    assert_eq!(row(&held), grant);
    assert!(revocable(&held, &row(&held)));
    assert_eq!(held.revoke_of(&grant), None);
    assert!(held.saved.is_empty());
}
