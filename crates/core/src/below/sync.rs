//! Tests of `crate::wire::sync` that need a page: its words, rows or controls.

use crate::wire::connectors;
use crate::wire::secrets;
use serde_json::Value;

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[test]
fn outdated_key_changes_explain_that_nothing_changed() {
    let updated: Value =
        serde_json::from_str(fixture!("sync-change-sets-v1.1/changes.json")).unwrap();
    let Err(connectors::RemoveError::Reply(connectors::ReplyError::Refused { code, .. })) =
        connectors::decode_remove(&bytes(&updated["missing"]["response"]))
    else {
        panic!("expected a refusal")
    };
    assert_eq!(
        crate::sign_ins::words::refusal(code, "Example", None),
        "Nothing changed. Update Alfonso, then review the saved versions again."
    );
    assert_ne!(
        crate::sign_ins::words::refusal(code, "Example", None),
        crate::sign_ins::words::refusal(connectors::RefusalCode::NotFound, "Example", None)
    );
}

#[test]
fn outdated_secret_changes_explain_that_nothing_changed() {
    let mixed: Value = serde_json::from_str(fixture!("sync-change-sets-v1.1/phone.json")).unwrap();
    let refusal =
        secrets::decode_revoke(&bytes(&mixed["presigned_v1_mixed_batch"]["response"])).unwrap_err();
    assert_eq!(
        crate::sign_ins::secrets::refusal(&refusal),
        "Nothing changed. Update Alfonso, then review the saved versions again."
    );
}
