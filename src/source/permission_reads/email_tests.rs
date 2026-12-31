//! This computer's schedule: every read asks for the email scope.

use alfonso_core::wire::Link;
use serde_json::{Value, json};

use super::*;

/// The pinned `permissions.list_all` case `name` of the email scope
/// samples: its request and its bare reply.
fn recorded(name: &str) -> Value {
    let text = match name {
        "served-list-new-reader" => {
            include_str!("../../../fixtures/permissions-email-scope-v1/served-list-new-reader.json")
        }
        "served-list-after-revoke" => include_str!(
            "../../../fixtures/permissions-email-scope-v1/served-list-after-revoke.json"
        ),
        other => panic!("no pinned case {other}"),
    };
    serde_json::from_str(text).unwrap()
}

/// `reply` as the connection brings it, in the management surface's
/// success body.
fn answer(reply: &Value) -> Result<(InventoryRead, Vec<String>), String> {
    let body = serde_json::to_vec(&json!({ "result": reply })).unwrap();
    permissions::list_outcome(Ok(body))
}

fn unchanged(version: &str) -> Result<(InventoryRead, Vec<String>), String> {
    answer(&json!({"version": version, "unchanged": true}))
}

/// What the read goes out as: its method and parameters.
fn wire(call: &ListCall) -> Value {
    let (_, _, body) = request(Op::PermissionsList, &call.params());
    serde_json::from_slice(&body).unwrap()
}

/// The first read, a pane's, asks for the email scope with no version, as
/// the pinned request does. A revoke's read and a pane's read later ask what
/// changed since the version an email read gave, and the read owed after a
/// removal that is saved for later asks for the whole list again, still with
/// the email scope.
#[test]
fn every_read_asks_for_the_email_scope_from_the_first() {
    let recorded = recorded("served-list-new-reader");
    let version = recorded["reply"]["version"].as_str().unwrap().to_owned();
    let since = json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"], "since_version": version});
    let mut data = Data::new(Link::Connecting);
    let (first, call) = data
        .begin_permission_read(true)
        .expect("a pane in sight reads");
    assert_eq!(call.since, None);
    // The recording is older than the other things that every read asks for.
    let mut first_asks = recorded["request"].clone();
    first_asks["clientFeatures"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!("email-scope-replies"),
            json!("last-read-permissions"),
            json!("incomplete-permissions"),
            json!("permissions-catalog-state"),
            json!("permissions-went-back"),
            json!("permissions-sign"),
        ]);
    assert_eq!(
        wire(&call),
        json!({"method": "permissions.list_all", "params": &first_asks}),
        "the first read is the pinned email read"
    );
    data.permission_read_landed(first, answer(&recorded["reply"]));
    assert!(data.permissions.has_gmail());

    data.force_permission_read(false);
    let (follow, call) = data.begin_permission_read(false).unwrap();
    assert_eq!(wire(&call)["params"], since, "a revoke's read");
    data.permission_read_landed(follow, unchanged(&version));
    assert!(data.permissions.failed.is_none(), "the email version held");

    data.force_permission_read(true);
    let (owed, call) = data.begin_permission_read(false).unwrap();
    assert_eq!(wire(&call)["params"], first_asks, "the whole list");
    data.permission_read_landed(owed, answer(&recorded["reply"]));

    // A read of what changed that goes down with the connection goes again
    // on the next one, still asking what changed since the email version.
    data.force_permission_read(false);
    let (lost, _) = data.begin_permission_read(false).unwrap();
    connection_changed(&mut data, &ConnectionState::Dropped);
    connection_changed(&mut data, &ConnectionState::Restored { epoch: 2 });
    let (again, call) = data
        .begin_permission_read(true)
        .expect("the read goes again on the new connection");
    assert_ne!(lost, again);
    assert_eq!(wire(&call)["params"], since);
}
