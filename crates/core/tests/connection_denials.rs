use alfonso_core::panes::connection_rules::{RowWrite, State};
use alfonso_core::wire::{Op, connection_rules as rules, permissions};
use serde_json::{Value, json};

fn cases() -> Value {
    let mut records: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/permissions-deny-revoke-plexus-v1.1/cases.json"
    ))
    .unwrap();
    assert_eq!(records["cases"].as_object().unwrap().len(), 12);
    records["cases"].take()
}

#[test]
fn direct_removal_uses_the_rule_id_and_waits_for_the_service_check() {
    let cases = cases();
    let op = Op::ConnectionRuleRevoke;
    assert_eq!(op.module(), "plexus");
    assert_eq!(op.name(), "permissions.revoke");
    assert_eq!(rules::options(op).timeout.as_secs(), 300);
    for (name, id) in [
        ("deny-checked", "plxr_deny"),
        ("allow", "plxr_allow"),
        ("email-block", "plxe_block"),
        ("federated-deny", "plxf_deny"),
        ("deny-declined", "plxr_deny"),
        ("deny-check-unavailable", "plxr_deny"),
    ] {
        let c = &cases[format!("direct-revoke-{name}")];
        assert_eq!(c["route"]["principal"], "direct");
        assert_eq!(c["reply_frame_type"], "Response");
        assert_eq!(
            serde_json::from_slice::<Value>(&rules::revoke(id).2).unwrap(),
            c["request"]
        );
        assert_eq!(
            c["operator_confirm"]["operation"],
            if name == "allow" {
                "permissions.revoke"
            } else {
                "permissions.unblock"
            }
        );
        let answer = rules::revoke_reply(Ok(c["reply_body"].as_str().unwrap().as_bytes().to_vec()));
        let refused = matches!(name, "deny-declined" | "deny-check-unavailable");
        assert_eq!(c["row_still_listed"], refused);
        assert_eq!(answer.is_err(), refused, "{name}");
    }
    let via = &cases["approvals-revoke-deny"];
    assert_eq!(via["route"]["principal"], "reserved:cingulate");
    assert!(via["operator_confirm"].is_null());
    assert_eq!(
        via["reply_body"],
        cases["direct-revoke-deny-checked"]["reply_body"]
    );
    assert!(
        rules::revoke_reply(Ok(via["reply_body"].as_str().unwrap().as_bytes().to_vec())).is_ok()
    );
}

#[test]
fn a_failed_check_keeps_the_block_and_explains_the_failure() {
    let cases = cases();
    let samples: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/person-action-rules-v1.10/app-ops.json"
    ))
    .unwrap();
    let mut listing = samples["policies_list"]["reply"]["body"].clone();
    let id = "plxr_deny";
    let row = listing["rules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["effect"] == "deny")
        .unwrap();
    row["id"] = json!(id);
    let listed = rules::decode_policies(&serde_json::to_vec(&listing).unwrap()).unwrap();
    let mut state = State::new("example");
    state.take_reads();
    state.listed_answered(Ok(listed.clone()));
    let mut messages = vec![];
    for (sequence, name) in [
        (1, "direct-revoke-deny-declined"),
        (2, "direct-revoke-deny-check-unavailable"),
    ] {
        assert!(state.revoke_sending(id, sequence));
        let answer = rules::revoke_reply(Ok(cases[name]["reply_body"]
            .as_str()
            .unwrap()
            .as_bytes()
            .to_vec()));
        assert!(state.revoke_answered(id, sequence, &answer));
        assert_eq!(state.listed.as_ref(), Some(&listed));
        assert!(!state.wants_read());
        let RowWrite::Refused(line) = &state.revokes[id] else {
            panic!("a refusal is not a removal")
        };
        messages.push(line.clone());
    }
    assert_eq!(
        messages,
        ["Not removed. Verifying it’s you didn’t complete."; 2]
    );
}

#[test]
fn the_list_after_a_guard_decision_keeps_unchecked_denials() {
    let cases = cases();
    for (name, id, kept) in [
        ("allow-unchecked", "plxr_allow", false),
        ("deny-checked", "plxr_deny", false),
        ("deny-unchecked", "plxr_deny", true),
        ("email-block-unchecked", "plxe_block", true),
        ("federated-deny-unchecked", "plxf_deny", true),
    ] {
        let event = &cases[format!("event-{name}")];
        assert_eq!(event["confirmation"]["grant_id"], id);
        assert_eq!(
            event["confirmation"]["outcome"],
            if kept { "check_required" } else { "revoked" }
        );
        if id == "plxf_deny" {
            // Listing this rule requires the other computer to be connected.
            // A missing list doesn't show whether the rule was removed.
            assert!(event["inventory_before"].is_null());
            assert!(event["inventory_after"].is_null());
            continue;
        }
        let mut state = permissions::Permissions::default();
        for stage in ["inventory_before", "inventory_after"] {
            state.begin_read();
            let reply = json!({"version":stage,"modules":[{"module":"plexus","status":"ok","grants":event[stage]}]});
            let outcome = permissions::inventory(&reply).unwrap();
            assert!(outcome.1.is_empty());
            state.apply_read(Ok(outcome));
            let grant = state
                .inventory
                .as_ref()
                .unwrap()
                .grants
                .iter()
                .find(|g| g.id == id);
            assert_eq!(grant.is_some(), stage == "inventory_before" || kept);
            if let Some(g) = grant {
                assert_eq!(
                    g.effect,
                    if id == "plxr_allow" {
                        permissions::Effect::Allow
                    } else {
                        permissions::Effect::Deny
                    }
                );
                assert_eq!(
                    permissions::revoke_params(g),
                    json!({"module":"plexus","id":id})
                );
            }
        }
    }
}
