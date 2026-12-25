use std::{fs, path::PathBuf};

use sha2::{Digest as _, Sha256};
use subc_protocol::RouteTarget;

use super::*;
use crate::wire::{Op, Reach, request};

const COMPUTER: &str = "0123456789abcdef0123456789abcdef";
const DONE: &str = "11111111111111111111111111111111";
const KEPT: &str = "22222222222222222222222222222222";
const MISMATCH: &str = "33333333333333333333333333333333";
const NOT_SENT: &str = "44444444444444444444444444444444";
const RECEIVED: &str = "55555555555555555555555555555555";
const NO_RECEIPT: &str = "sample-no-receipt";
const PENDING: &str = "sample-pending";
const NOT_REVIEWED: &str = "sample-not-reviewed-here";

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mc-project-removal-v2")
}

fn recording(name: &str) -> Vec<u8> {
    fs::read(fixtures().join(format!("status-{name}.json"))).unwrap()
}

fn group(group: &str, scope: Scope, outcome: Outcome) -> Group {
    Group {
        group: group.into(),
        scope,
        outcome,
    }
}

#[test]
fn every_published_reply_matches_the_manifest() {
    let dir = fixtures();
    let manifest = fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "610c21f0883549cb36ce19b5ce74a13de54b8bde55aab33dc9a1a677b348469b"
    );
    assert_eq!(manifest.lines().count(), 14);
    for line in manifest.lines() {
        let (expected, name) = line.split_once("  ").unwrap();
        let bytes = fs::read(dir.join(name)).unwrap();
        assert_eq!(hex::encode(Sha256::digest(bytes)), expected, "{name}");
    }
}

#[test]
fn request_uses_the_magic_context_app_read_service_and_only_the_removal_id() {
    let op = Op::McProjectRemovalStatus;
    let (target, _, body) = request(op, &params(DONE));
    assert!(
        matches!(target, RouteTarget::InternalService { module_id, service_id }
        if module_id == "magic-context" && service_id == "mc-app-read")
    );
    assert_eq!(op.reach(), Reach::Holder);
    assert_eq!(op.far_module(), Some("magic-context"));
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": "project.removal_status", "params": {"removal_id": DONE}})
    );
}

#[test]
fn recorded_absent_unfinished_and_refused_outcomes() {
    use Outcome::{Expired, Mismatch, NotReviewed, Pending};
    use Scope::Local;

    assert_eq!(
        decode(&recording("no-receipt"), COMPUTER, NO_RECEIPT),
        Ok(Status::NoReceipt)
    );
    for (name, id, groups) in [
        (
            "pending",
            PENDING,
            vec![group("memories_local", Local, Pending)],
        ),
        (
            "review-expired",
            PENDING,
            vec![group("memories_local", Local, Expired)],
        ),
        (
            "not-reviewed-here",
            NOT_REVIEWED,
            vec![group("memories_local", Local, NotReviewed)],
        ),
        (
            "mismatch",
            MISMATCH,
            vec![
                group("answers_local", Local, Mismatch),
                group("invalid", Local, Mismatch),
            ],
        ),
    ] {
        assert_eq!(
            decode(&recording(name), COMPUTER, id),
            Ok(Status::Known(groups)),
            "{name}"
        );
    }
}

#[test]
fn recorded_done_and_received_outcomes_preserve_counts() {
    for (name, id, expected) in [
        ("done", DONE, local_done("answers_local", 1, 0)),
        ("partly-kept", KEPT, local_done("memories_local", 8, 1)),
        (
            "not-sent",
            NOT_SENT,
            group(
                "memories_shared",
                Scope::Shared,
                Outcome::Done {
                    deleted: 2,
                    kept_changed: 1,
                    not_sent: Some(1),
                    tombstones_sent: Some(1),
                },
            ),
        ),
        (
            "received",
            RECEIVED,
            group(
                "memories_shared",
                Scope::Shared,
                Outcome::Received {
                    deleted: 2,
                    kept_changed: 1,
                },
            ),
        ),
    ] {
        assert_eq!(
            decode(&recording(name), COMPUTER, id),
            Ok(Status::Known(vec![expected])),
            "{name}"
        );
    }
}

fn local_done(id: &str, deleted: u64, kept_changed: u64) -> Group {
    group(
        id,
        Scope::Local,
        Outcome::Done {
            deleted,
            kept_changed,
            not_sent: None,
            tombstones_sent: None,
        },
    )
}

fn wrapped(groups: Value) -> Value {
    json!({"result": {
        "computer": COMPUTER, "removal_id": DONE, "receipt": "known", "groups": groups
    }})
}

fn read_value(reply: &Value) -> Result<Status, String> {
    decode(&serde_json::to_vec(reply).unwrap(), COMPUTER, DONE)
}

fn read_groups(groups: Value) -> Result<Status, String> {
    read_value(&wrapped(groups))
}

#[test]
fn known_can_be_empty_or_report_distinct_outcomes_even_for_the_same_group_id_in_two_scopes() {
    assert_eq!(read_groups(json!([])), Ok(Status::Known(vec![])));
    assert_eq!(
        read_groups(json!([
            {"group": "data", "scope": "this_computer", "status": "done", "deleted": 3, "kept_changed": 1},
            {"group": "data", "scope": "all_computers", "status": "received", "deleted": 0, "kept_changed": 4},
            {"group": "another", "scope": "all_computers", "status": "pending"}
        ])),
        Ok(Status::Known(vec![
            local_done("data", 3, 1),
            group(
                "data",
                Scope::Shared,
                Outcome::Received {
                    deleted: 0,
                    kept_changed: 4
                }
            ),
            group("another", Scope::Shared, Outcome::Pending),
        ]))
    );
}

fn shared_dispatch(status: &str) -> Value {
    json!({
        "group": "data", "scope": "all_computers", "status": status,
        "deleted": 9, "kept_changed": 2, "tombstones_sent": 0, "not_sent": 1
    })
}

#[test]
fn sending_and_done_preserve_dispatch_counts_without_balancing_against_local_counts() {
    for (status, outcome) in [
        (
            "pending",
            Outcome::Sending {
                deleted: 9,
                kept_changed: 2,
                tombstones_sent: 0,
                not_sent: 1,
            },
        ),
        (
            "done",
            Outcome::Done {
                deleted: 9,
                kept_changed: 2,
                tombstones_sent: Some(0),
                not_sent: Some(1),
            },
        ),
    ] {
        assert_eq!(
            read_groups(json!([shared_dispatch(status)])),
            Ok(Status::Known(vec![group("data", Scope::Shared, outcome)]))
        );
    }
}

#[test]
fn done_and_sending_refuse_each_missing_shared_counter() {
    for status in ["done", "pending"] {
        for field in ["deleted", "kept_changed", "tombstones_sent", "not_sent"] {
            let mut row = shared_dispatch(status);
            row.as_object_mut().unwrap().remove(field).unwrap();
            assert!(
                read_groups(json!([row])).is_err(),
                "{status} without {field}"
            );
        }
    }
}

#[test]
fn local_done_and_shared_received_refuse_missing_or_invalid_counts() {
    for (name, id) in [("done", DONE), ("received", RECEIVED)] {
        let reply: Value = serde_json::from_slice(&recording(name)).unwrap();
        for field in ["deleted", "kept_changed"] {
            let mut missing = reply.clone();
            missing["result"]["groups"][0]
                .as_object_mut()
                .unwrap()
                .remove(field)
                .unwrap();
            assert!(decode(&serde_json::to_vec(&missing).unwrap(), COMPUTER, id).is_err());
            for value in [Value::Null, json!("0"), json!(-1), json!(1.5)] {
                let mut invalid = reply.clone();
                invalid["result"]["groups"][0][field] = value;
                assert!(decode(&serde_json::to_vec(&invalid).unwrap(), COMPUTER, id).is_err());
            }
        }
    }
}

#[test]
fn refuses_group_states_with_inconsistent_fields() {
    let local_done = json!({
        "group": "data", "scope": "this_computer", "status": "done", "deleted": 3, "kept_changed": 1
    });
    for (field, invalid) in [
        ("group", json!("")),
        ("scope", json!("fleet")),
        ("status", json!("removed")),
        ("status", json!("received")),
        ("status", json!("pending")),
        ("status", json!("review_expired")),
        ("status", json!("not_reviewed_here")),
        ("status", json!("review_mismatch")),
        ("tombstones_sent", json!(0)),
        ("not_sent", Value::Null),
        ("outcome", json!("pending")),
    ] {
        let mut row = local_done.clone();
        row[field] = invalid;
        assert!(read_groups(json!([row])).is_err(), "{field}");
    }
    for field in ["group", "scope", "status"] {
        let mut row = local_done.clone();
        row.as_object_mut().unwrap().remove(field).unwrap();
        assert!(read_groups(json!([row])).is_err(), "missing {field}");
    }
    let mut invalid_sending = shared_dispatch("pending");
    invalid_sending["scope"] = json!("this_computer");
    assert!(read_groups(json!([invalid_sending])).is_err());
    assert!(read_groups(json!([shared_dispatch("received")])).is_err());
}

#[test]
fn refuses_repeated_group_keys_and_repeated_status_fields() {
    let pending = json!({"group": "data", "scope": "all_computers", "status": "pending"});
    for other in [pending.clone(), shared_dispatch("done")] {
        assert!(read_groups(json!([pending, other])).is_err());
    }
    let done = String::from_utf8(recording("done")).unwrap();
    for other in ["done", "pending"] {
        let repeated = done.replace(
            "\"status\": \"done\"",
            &format!("\"status\": \"{other}\", \"status\": \"done\""),
        );
        assert!(decode(repeated.as_bytes(), COMPUTER, DONE).is_err());
    }
}

#[test]
fn only_a_wrapped_result_with_a_consistent_receipt_is_readable() {
    let reply = wrapped(json!([]));
    for malformed in [
        reply["result"].clone(),
        json!([reply["result"]]),
        json!({"result": [COMPUTER, DONE, "known", []]}),
        json!({"result": null}),
        json!({"error": {"code": "not_allowed"}}),
    ] {
        assert!(read_value(&malformed).is_err());
    }
    assert!(read_groups(json!([["data", "this_computer", "pending"]])).is_err());
    for field in ["receipt", "groups", "computer", "removal_id"] {
        let mut missing = reply.clone();
        missing["result"]
            .as_object_mut()
            .unwrap()
            .remove(field)
            .unwrap();
        assert!(read_value(&missing).is_err(), "missing {field}");
    }
    for receipt in ["none", "unknown"] {
        let mut contradicted = wrapped(json!([shared_dispatch("done")]));
        contradicted["result"]["receipt"] = json!(receipt);
        assert!(read_value(&contradicted).is_err(), "{receipt}");
    }
}

#[test]
fn refuses_swapped_or_inexact_query_ids_even_for_no_receipt() {
    for (name, id) in [("done", DONE), ("no-receipt", NO_RECEIPT)] {
        let bytes = recording(name);
        for (computer, removal_id) in [
            (id, COMPUTER),
            (COMPUTER, "other-removal"),
            ("other-computer", id),
            (&COMPUTER.to_ascii_uppercase(), id),
            (COMPUTER, &format!("{id} ")),
        ] {
            assert!(decode(&bytes, computer, removal_id).is_err(), "{name}");
        }
    }
}

#[test]
fn errors_do_not_echo_reply_data() {
    let private = "sample-private-reply-data";
    let mut reply = wrapped(json!([]));
    reply["result"][private] = json!(true);
    assert!(!read_value(&reply).unwrap_err().contains(private));
    assert!(
        !decode(private.as_bytes(), COMPUTER, DONE)
            .unwrap_err()
            .contains(private)
    );

    let mut reply = wrapped(json!([shared_dispatch(private)]));
    assert!(!read_value(&reply).unwrap_err().contains(private));
    reply["result"]["computer"] = json!(private);
    assert!(!read_value(&reply).unwrap_err().contains(private));
}
