use super::*;
use serde_json::json;

#[test]
fn reads_recorded_catalog_states_on_every_route() {
    let vectors: Value =
        serde_json::from_str(fixture!("permissions-catalog-state-v1/cases.json")).unwrap();
    let cases = vectors["cases"].as_object().unwrap();
    assert_eq!(cases.len(), 6);
    for (name, steps) in cases {
        let mut held = Permissions::default();
        for (at, step) in steps.as_array().unwrap().iter().enumerate() {
            let reply = json!({"result": step["reply"]});
            let since = held.begin_read();
            if at == 1 {
                assert_eq!(since.as_deref(), step["params"]["since_version"].as_str());
            }
            let read = list_outcome(Ok(reply.to_string().into_bytes())).unwrap();
            assert!(read.1.is_empty(), "{name}: {step}");
            let changed = held.apply_read(Ok(read));
            assert!(held.failed.is_none(), "{name}: {step}");
            assert_eq!(held.inventory.as_ref().unwrap().catalog_incomplete, at < 2);
            if at == 1 {
                assert!(!changed, "same inventory and catalog state");
            } else {
                assert!(changed, "{name}: {step}");
            }
        }
    }
}

#[test]
fn unchanged_can_change_only_the_catalog_state_and_odd_values_are_incomplete() {
    let mut held = Permissions::default();
    held.apply_read(inventory(&json!({"version": "v", "modules": []})));
    for (flag, expected) in [
        (Some(json!(true)), true),
        (None, false),
        (Some(json!(false)), true),
    ] {
        assert_eq!(held.begin_read().as_deref(), Some("v"));
        let mut value = json!({"version": "v", "unchanged": true});
        if let Some(flag) = &flag {
            value["catalog_incomplete"] = flag.clone();
        }
        let read = inventory(&value).unwrap();
        assert_eq!(read.1.len(), usize::from(flag == Some(json!(false))));
        assert!(held.apply_read(Ok(read)));
        assert_eq!(
            held.inventory.as_ref().unwrap().catalog_incomplete,
            expected
        );
        assert!(held.failed.is_none());
    }
    let (InventoryRead::Full(full), diagnostics) = inventory(&json!({
        "version": "x", "modules": [], "catalog_incomplete": null
    }))
    .unwrap() else {
        panic!("a list")
    };
    assert!(full.catalog_incomplete);
    assert_eq!(diagnostics, ["catalog_incomplete must be true or absent"]);
}
