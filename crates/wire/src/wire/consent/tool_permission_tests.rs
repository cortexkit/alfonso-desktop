use serde_json::json;

use super::*;

#[test]
fn tool_permission_fields_are_retained_from_bare_and_wrapped_replies() {
    let raw = json!({
        "elicitationId": "access",
        "kind": "tool_permission",
        "state": "pending",
        "options": [],
        "command": "wc -l inventory.txt",
        "paths": ["/example/orchard"],
        "pattern": "wc *",
        "home": "/example"
    });
    let bare = card_from_bytes(&serde_json::to_vec(&raw).unwrap()).unwrap();
    let wrapped = card_from_bytes(&serde_json::to_vec(&json!({"result": raw})).unwrap()).unwrap();
    assert_eq!(bare, wrapped);
    let fields = bare.tool_permission.unwrap();
    assert_eq!(fields.command.as_deref(), Some("wc -l inventory.txt"));
    assert_eq!(fields.paths, Some(vec!["/example/orchard".into()]));
    assert_eq!(fields.pattern.as_deref(), Some("wc *"));
    assert_eq!(fields.home.as_deref(), Some("/example"));
}

#[test]
fn a_mistyped_tool_permission_field_does_not_read_as_absent() {
    let raw = json!({
        "elicitationId": "access",
        "kind": "tool_permission",
        "state": "pending",
        "options": []
    });
    let absent = card(&raw).unwrap();
    assert!(absent.tool_permission.as_ref().unwrap().paths.is_none());
    for (field, value) in [
        ("command", json!(3)),
        ("paths", json!(["/example/orchard", 3])),
        ("paths", json!("/example/orchard")),
        ("pattern", json!(false)),
        ("home", json!({})),
    ] {
        let mut bad = raw.clone();
        bad[field] = value;
        assert_eq!(
            card(&bad).unwrap_err(),
            format!("card access: invalid {field}")
        );
        bad[field] = Value::Null;
        assert_eq!(card(&bad).unwrap(), absent);
    }
}
