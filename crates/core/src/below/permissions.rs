//! Tests of `crate::wire::permissions` that need a page: its words, rows or controls.

use crate::wire::permissions::*;
use serde_json::Value;

#[cfg(test)]
fn vector(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// The whole inventory a read answered.
fn full_of(read: InventoryRead) -> Inventory {
    match read {
        InventoryRead::Full(inventory) => inventory,
        InventoryRead::Unchanged { version, .. } => panic!("nothing changed since {version}"),
    }
}

#[test]
fn rule_for_every_action_is_not_the_fallback_setting() {
    use crate::wire::connection_rules::decode_policies;
    let sample = vector(fixture!(
        "person-action-rules-v1.10/wildcard-action-rule.json"
    ));
    let body = |key: &str| serde_json::to_vec(&sample[key]["reply"]["body"]).unwrap();
    let listed = decode_policies(&body("policies_list")).unwrap();
    assert_eq!(listed.rules.len(), 1);
    let rule = &listed.rules[0];
    assert_eq!(rule.title.as_deref(), Some("All actions"));
    let shown = crate::panes::connection_rules::rule_row(rule, &|_| None);
    assert_eq!(shown.title, "Every action");
    let ops = vector(fixture!("person-action-rules-v1.10/app-ops.json"));
    let normal =
        decode_policies(&serde_json::to_vec(&ops["policies_list"]["reply"]["body"]).unwrap())
            .unwrap();
    let star = normal.policies.iter().find(|p| p.action == "*").unwrap();
    assert_eq!(
        star.title.as_deref(),
        Some("Actions without their own setting")
    );
    let grants = &sample["permissions_list"]["reply"]["body"]["result"]["grants"];
    let reply = serde_json::json!({"result": {
        "version": "v",
        "modules": [{"module": "plexus", "status": "ok", "grants": grants}],
    }});
    let (held, bad) = list_outcome(Ok(serde_json::to_vec(&reply).unwrap())).unwrap();
    assert!(bad.is_empty());
    let held = full_of(held);
    assert_eq!(held.grants.len(), 1);
    let grant = &held.grants[0];
    assert_eq!(grant.id, rule.id);
    assert_eq!(grant.subject, "Test Mail (work): All actions");
    assert_eq!(
        sample["rules_add_wildcard"]["reply"]["body"]["rule_id"],
        grant.id
    );
}
