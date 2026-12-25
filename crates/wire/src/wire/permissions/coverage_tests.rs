use serde_json::{Value, json};

use super::{InventoryRead, ListReply, list_outcome_with_coverage};

fn decode(value: Value) -> ListReply {
    list_outcome_with_coverage(Ok(json!({"result": value}).to_string().into_bytes())).unwrap()
}

fn full(modules: Value) -> ListReply {
    decode(json!({"version": "v", "modules": modules}))
}

#[test]
fn plexus_coverage_requires_a_grants_array_even_at_the_same_version() {
    let covered = full(json!([{"module": "plexus", "status": "ok", "grants": []}]));
    assert!(covered.plexus_covered, "an empty array proves coverage");
    let InventoryRead::Full(inventory) = &covered.read else {
        panic!("expected a whole inventory");
    };
    assert_eq!(inventory.version, "v");
    assert!(inventory.grants.is_empty());
    assert!(inventory.missing.is_empty());
    assert!(covered.diagnostics.is_empty());

    for (case, modules) in [
        ("omitted Plexus", json!([])),
        (
            "only another module",
            json!([{"module": "cerebellum", "status": "ok", "grants": []}]),
        ),
        (
            "missing grants",
            json!([{"module": "plexus", "status": "ok"}]),
        ),
        (
            "null grants",
            json!([{"module": "plexus", "status": "ok", "grants": null}]),
        ),
        (
            "object grants",
            json!([{"module": "plexus", "status": "ok", "grants": {}}]),
        ),
    ] {
        let uncovered = full(modules);
        assert_eq!(uncovered.read, covered.read, "same inventory: {case}");
        assert_eq!(uncovered.diagnostics, covered.diagnostics, "{case}");
        assert!(!uncovered.plexus_covered, "no coverage: {case}");
    }
}

#[test]
fn plexus_coverage_requires_one_successful_module_entry() {
    let ok = json!({"module": "plexus", "status": "ok", "grants": []});
    let unavailable = json!({"module": "plexus", "status": "unreachable", "grants": []});
    assert!(!full(json!([unavailable])).plexus_covered);
    assert!(!full(json!([ok, ok])).plexus_covered);
    assert!(!full(json!([ok, unavailable])).plexus_covered);
    assert!(!full(json!([unavailable, ok])).plexus_covered);
    assert!(full(json!([ok, {"module": "cerebellum", "status": "unreachable"}])).plexus_covered);
}

#[test]
fn unchanged_list_reply_never_proves_plexus_coverage() {
    let reply = decode(json!({
        "version": "v",
        "unchanged": true,
        "modules": [{"module": "plexus", "status": "ok", "grants": []}]
    }));
    assert_eq!(reply.read, InventoryRead::Unchanged("v".into()));
    assert!(!reply.plexus_covered);
}
