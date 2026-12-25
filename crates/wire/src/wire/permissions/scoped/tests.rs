use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::shared::tests::row_of;
use super::super::tests::inventory_of_reply;
use super::super::{CHECK_NOT_COMPLETED, Revoke, outcome};
use super::*;

fn vector(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// The identity of the recorded shared row every removal recording names.
fn recorded_identity() -> Identity {
    let reply = json!({
        "modules": [{"module": "plexus", "status": "ok", "grants": [row_of("applied")]}],
        "version": "v",
    });
    inventory_of_reply(&reply).grants[0].identity().unwrap()
}

/// A reply as it arrives on the wire, wrapped in `{"result": …}`.
fn wrapped(reply: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({ "result": reply })).unwrap())
}

/// One keyed result for the recorded row, with `members` added.
fn result(members: Value) -> Value {
    let mut result = json!({
        "module": "plexus",
        "id": "provider-row",
        "row_key": "computer|connection:example|*",
    });
    for (key, value) in members.as_object().unwrap() {
        result[key] = value.clone();
    }
    json!({ "results": [result] })
}

#[test]
fn a_scoped_removal_names_the_reviewed_row_and_its_approved_grant() {
    let identity = recorded_identity();
    for (scope, text) in [
        (
            RemovalScope::AllComputers,
            fixture!("permissions-fleet-v1.6/served-revoke-all-computers.json"),
        ),
        (
            RemovalScope::ThisComputer,
            fixture!("permissions-fleet-v1.6/served-revoke-this-computer.json"),
        ),
    ] {
        let case = vector(text);
        let sent = scoped_revoke_params(&identity, scope);
        assert_eq!(sent, case["request"], "{scope:?}");
        assert_eq!(
            scoped_revoke_outcome(wrapped(&case["reply"]), &sent),
            Scoped::Accepted(None),
            "{scope:?}"
        );
        assert_eq!(scoped_result(&case["reply"], &sent), Scoped::Accepted(None));
    }
}

#[test]
fn a_success_with_an_unreadable_refusal_code_is_not_a_receipt() {
    let sent = scoped_revoke_params(&recorded_identity(), RemovalScope::AllComputers);
    let malformed = result(json!({"outcome":"revoked", "code":["scope_unsupported"]}));
    assert_eq!(
        scoped_revoke_outcome(wrapped(&malformed), &sent),
        Scoped::Unknown
    );
}

#[test]
fn each_recorded_refusal_reads_as_its_own() {
    for (text, refusal) in [
        (
            fixture!("permissions-fleet-v1.6/served-revoke-row-changed.json"),
            ScopedRefusal::RowChanged,
        ),
        (
            fixture!("permissions-fleet-v1.6/served-revoke-scope-unsupported.json"),
            ScopedRefusal::ScopeUnsupported,
        ),
    ] {
        let case = vector(text);
        assert_eq!(
            scoped_revoke_outcome(wrapped(&case["reply"]), &case["request"]),
            Scoped::Refused(refusal)
        );
    }
}

/// The recorded `grant_id_required` reply answers two keyed targets, so
/// read against one shared send it is unknown. One matching keyed refusal
/// reads as that refusal.
#[test]
fn a_grant_id_refusal_counts_only_as_the_one_result_of_one_target() {
    let case = vector(fixture!(
        "permissions-fleet-v1.6/served-revoke-grant-id-required.json"
    ));
    let results = case["reply"]["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|result| result.get("row_key").is_some()));
    assert!(case["request"]["targets"][1].get("grant_id").is_none());
    let sent = scoped_revoke_params(&recorded_identity(), RemovalScope::ThisComputer);
    assert_eq!(scoped_result(&case["reply"], &sent), Scoped::Unknown);

    let one = result(json!({"outcome": "refused", "code": "grant_id_required"}));
    assert_eq!(
        scoped_revoke_outcome(wrapped(&one), &sent),
        Scoped::Refused(ScopedRefusal::GrantIdRequired)
    );
}

/// The recorded `targets` decline answers an unkeyed request, and reads as
/// the computer check only for one; a keyed decline that echoes the row
/// key reads the same.
#[test]
fn a_declined_check_reads_the_same_keyed_or_for_an_unkeyed_request() {
    let case = vector(fixture!(
        "permissions-fleet-v1.6/served-revoke-targets-confirmation-declined.json"
    ));
    assert!(case["request"]["targets"][0].get("row_key").is_none());
    let declined = Scoped::Refused(ScopedRefusal::CheckNotCompleted);
    assert_eq!(
        scoped_revoke_outcome(wrapped(&case["reply"]), &case["request"]),
        declined
    );
    let sent = scoped_revoke_params(&recorded_identity(), RemovalScope::ThisComputer);
    assert_eq!(
        scoped_result(&case["reply"], &sent),
        Scoped::Unknown,
        "an unkeyed result never answers a keyed request"
    );
    let keyed = result(json!({"outcome": "refused", "code": "operator_confirmation_declined"}));
    assert_eq!(scoped_result(&keyed, &sent), declined);
    assert_eq!(
        scoped_result(&keyed, &case["request"]),
        Scoped::Unknown,
        "a keyed result never answers an unkeyed request"
    );
}

/// The single-target form's decline takes the same words, never putting
/// the refusal on the person.
#[test]
fn the_single_target_decline_reads_as_the_computer_check() {
    let case = vector(fixture!(
        "permissions-fleet-v1.6/served-revoke-single-target-confirmation-declined.json"
    ));
    let declined = outcome(&case["reply"]);
    assert_eq!(declined, Revoke::CheckNotCompleted);
    assert_eq!(declined.words(), CHECK_NOT_COMPLETED);
    assert_eq!(
        CHECK_NOT_COMPLETED,
        "Nothing was changed. Verifying it\u{2019}s you didn\u{2019}t complete."
    );
    let confirmed = vector(fixture!(
        "permissions-fleet-v1.6/served-revoke-legacy-single-target.json"
    ));
    assert_eq!(outcome(&confirmed["reply"]), Revoke::Revoked);
}

#[test]
fn a_result_must_echo_the_module_id_and_row_key_sent() {
    let sent = scoped_revoke_params(&recorded_identity(), RemovalScope::AllComputers);
    let accepted = result(json!({"outcome": "pending"}));
    assert_eq!(scoped_result(&accepted, &sent), Scoped::Accepted(None));
    assert!(
        accepted["results"][0].get("grant_id").is_none(),
        "the grant id is never echoed"
    );

    let unkeyed = |mut reply: Value| {
        reply["results"][0]
            .as_object_mut()
            .unwrap()
            .remove("row_key");
        reply
    };
    let mismatched = |key: &str, value: &str| {
        let mut reply = result(json!({"outcome": "pending"}));
        reply["results"][0][key] = value.into();
        reply
    };
    let mut extra = result(json!({"outcome": "pending"}));
    let copy = extra["results"][0].clone();
    extra["results"].as_array_mut().unwrap().push(copy);
    for (case, reply) in [
        ("no row key", unkeyed(result(json!({"outcome": "pending"})))),
        ("another row key", mismatched("row_key", "computer|other|*")),
        ("another module", mismatched("module", "claustrum")),
        ("another id", mismatched("id", "other-row")),
        ("an extra result", extra),
        ("no results", json!({"results": []})),
        ("the single-target shape", json!({"outcome": "revoked"})),
        (
            "a success with a refusal code",
            result(json!({"outcome": "revoked", "code": "row_changed"})),
        ),
        ("no outcome", result(json!({}))),
        (
            "an unreachable module",
            result(json!({"outcome": "module_unreachable"})),
        ),
        (
            "an unknown outcome",
            result(json!({"outcome": "postponed"})),
        ),
    ] {
        assert_eq!(scoped_result(&reply, &sent), Scoped::Unknown, "{case}");
    }

    let mut two_targets = sent.clone();
    let target = two_targets["targets"][0].clone();
    two_targets["targets"].as_array_mut().unwrap().push(target);
    assert_eq!(scoped_result(&accepted, &two_targets), Scoped::Unknown);
}

#[test]
fn each_refusal_code_and_success_reads_by_its_meaning() {
    let sent = scoped_revoke_params(&recorded_identity(), RemovalScope::AllComputers);
    for outcome in ["pending", "revoked", "stopping", "already_gone"] {
        assert_eq!(
            scoped_result(&result(json!({ "outcome": outcome })), &sent),
            Scoped::Accepted(None),
            "{outcome}"
        );
    }
    for (code, refusal) in [
        ("row_changed", ScopedRefusal::RowChanged),
        ("scope_unsupported", ScopedRefusal::ScopeUnsupported),
        (
            "permissions_unavailable",
            ScopedRefusal::PermissionsUnavailable,
        ),
        ("grant_id_required", ScopedRefusal::GrantIdRequired),
        ("not_a_provider", ScopedRefusal::NotAProvider),
        (
            "operator_confirmation_declined",
            ScopedRefusal::CheckNotCompleted,
        ),
        ("policy_says_no", ScopedRefusal::Other),
    ] {
        let reply = result(json!({"outcome": "refused", "code": code}));
        assert_eq!(
            scoped_result(&reply, &sent),
            Scoped::Refused(refusal),
            "{code}"
        );
    }
    let mut unnamed = result(json!({"outcome": "refused"}));
    assert_eq!(scoped_result(&unnamed, &sent), Scoped::Unknown, "no code");
    for code in [
        json!(null),
        json!(""),
        json!("  "),
        json!(7),
        json!(["row_changed"]),
    ] {
        unnamed["results"][0]["code"] = code.clone();
        assert_eq!(
            scoped_result(&unnamed, &sent),
            Scoped::Unknown,
            "a refusal with the code {code} is malformed"
        );
    }
}

/// A success names no refusal code: a null or empty one counts as none,
/// and any other, whether it can be read or not, leaves it unknown.
#[test]
fn a_success_is_a_receipt_only_without_a_refusal_code() {
    let sent = scoped_revoke_params(&recorded_identity(), RemovalScope::AllComputers);
    let mut reply = result(json!({"outcome": "revoked"}));
    for (code, read) in [
        (json!(null), Scoped::Accepted(None)),
        (json!(""), Scoped::Accepted(None)),
        (json!(" "), Scoped::Unknown),
        (json!("row_changed"), Scoped::Unknown),
        (json!({"code": "row_changed"}), Scoped::Unknown),
        (json!(false), Scoped::Unknown),
    ] {
        reply["results"][0]["code"] = code.clone();
        assert_eq!(scoped_result(&reply, &sent), read, "{code}");
    }
}

/// Of the failed replies, only `permissions_unavailable` is a refusal;
/// every other failure, and a reply this app can't read, is unknown.
#[test]
fn a_failed_reply_is_unknown_unless_permissions_are_unavailable() {
    let sent = scoped_revoke_params(&recorded_identity(), RemovalScope::AllComputers);
    let refused = |code: &str| {
        scoped_revoke_outcome(
            Err(CallError::Module(subc_protocol::ErrorBody::new(
                code, "refused",
            ))),
            &sent,
        )
    };
    assert_eq!(
        refused("permissions_unavailable"),
        Scoped::Refused(ScopedRefusal::PermissionsUnavailable)
    );
    assert_eq!(refused("permissions_operator_required"), Scoped::Unknown);
    assert_eq!(refused("row_changed"), Scoped::Unknown);
    assert_eq!(
        scoped_revoke_outcome(
            Err(CallError::OutcomeUnknown("read timed out".into())),
            &sent
        ),
        Scoped::Unknown
    );
    assert_eq!(
        scoped_revoke_outcome(Ok(b"not json".to_vec()), &sent),
        Scoped::Unknown
    );
    // A bare reply, not wrapped as the wire wraps it, can't be read.
    let bare = serde_json::to_vec(&result(json!({"outcome": "pending"}))).unwrap();
    assert_eq!(scoped_revoke_outcome(Ok(bare), &sent), Scoped::Unknown);
}
