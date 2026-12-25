//! A removal everywhere that the service ended as failed (`revoke.failed`):
//! read only on a kept row's removal on every computer, with a code the app
//! checks and never keeps; any other shape is damaged, never a success.

use serde_json::{Value, json};

use super::super::recorded::LISTS;
use super::super::{InventoryRead, inventory};
use super::tests::{listed, row_of};
use super::*;

/// The recorded failure's code, which nothing the app keeps may carry.
const CODE: &str = "signer_removed";

/// The recorded row whose removal everywhere ended as failed.
fn failed_row() -> Value {
    row_of("kept-failed-local-desktop")
}

/// The one row of a list of `row`, read.
fn one(row: Value) -> Grant {
    let (mut rows, _) = listed(vec![row]);
    rows.remove(0)
}

/// The recorded failed row with its `revoke` changed by `change`.
fn failed_with(change: impl FnOnce(&mut serde_json::Map<String, Value>)) -> Grant {
    let mut row = failed_row();
    change(row["revoke"].as_object_mut().unwrap());
    one(row)
}

fn flaw(grant: &Grant) -> Option<Flaw> {
    grant.shared.as_ref().expect("a shared row").flaw
}

#[test]
fn each_recorded_failure_reads_as_failed_and_every_other_kept_removal_as_before() {
    let mut failures = 0;
    for (name, text) in LISTS {
        let case: Value = serde_json::from_str(text).unwrap();
        let (InventoryRead::Full(held), lines) = inventory(&case["reply"]).unwrap() else {
            panic!("{name}: not a whole inventory")
        };
        assert!(lines.is_empty(), "{name}: {lines:?}");
        let rows = case["reply"]["modules"][0]["grants"].as_array().unwrap();
        for (grant, row) in held.grants.iter().zip(rows) {
            assert_eq!(flaw(grant), None, "{name}");
            let sent = row["revoke"].get("failed").is_some();
            let removing = grant.removing();
            if sent {
                failures += 1;
                assert_eq!(removing, Some(Removing::Failed), "{name}");
                let removal = grant.shared.as_ref().unwrap().removal.as_ref().unwrap();
                assert!(removal.failed && removal.record.is_none() && !removal.complete);
            } else {
                assert_ne!(removing, Some(Removing::Failed), "{name}");
                if let Some(removal) = &grant.shared.as_ref().unwrap().removal {
                    assert!(!removal.failed, "{name}");
                }
            }
        }
    }
    assert_eq!(failures, 12, "four failures for each of three routes");
    assert!(matches!(
        one(row_of("kept-pending-local-desktop")).removing(),
        Some(Removing::AllComputers(_))
    ));
    assert_eq!(
        one(row_of("kept-malformed-confirmation-local-desktop")).removing(),
        Some(Removing::Failed),
        "an invalid confirmation left no removal record"
    );
}

#[test]
fn a_code_of_one_to_64_lower_case_letters_digits_or_underscores_reads_as_failed() {
    for code in ["a", "x9", "signer_removed", &"z".repeat(64), "_", "0"] {
        let grant = failed_with(|revoke| {
            revoke.insert("failed".into(), json!({ "code": code }));
        });
        assert_eq!(flaw(&grant), None, "{code}");
        assert_eq!(grant.removing(), Some(Removing::Failed), "{code}");
    }
}

#[test]
fn a_malformed_failure_is_damaged_and_never_read_as_a_success() {
    let long = "z".repeat(65);
    let cases: Vec<(&str, Value)> = vec![
        ("an upper-case code", json!({"code": "Signer_removed"})),
        ("a hyphen", json!({"code": "signer-removed"})),
        ("a space", json!({"code": "signer removed"})),
        ("an empty code", json!({"code": ""})),
        ("65 characters", json!({"code": long})),
        ("a letter beyond ASCII", json!({"code": "sign\u{e9}r"})),
        ("a number", json!({"code": 7})),
        ("a null code", json!({"code": null})),
        ("no code", json!({})),
        ("a bare string", json!(CODE)),
        ("a list", json!([CODE])),
        ("true", json!(true)),
    ];
    for (what, failed) in cases {
        let grant = failed_with(|revoke| {
            revoke.insert("failed".into(), failed);
        });
        assert_eq!(flaw(&grant), Some(Flaw::Damaged), "{what}");
        assert!(grant.flagged(), "{what}: nothing may act on it");
        assert!(
            !matches!(
                grant.removing(),
                Some(Removing::Failed | Removing::AllComputers(_))
            ),
            "{what}: neither a failure nor a removal is believed"
        );
    }
}

#[test]
fn a_failure_beside_a_record_or_complete_contradicts_it_and_is_damaged() {
    let record = json!({"id": "0000000000000000000000000000000c", "digest": "ab"});
    let cases: Vec<(&str, Vec<(&str, Value)>)> = vec![
        ("a record", vec![("record", record.clone())]),
        ("complete", vec![("complete", json!(true))]),
        ("complete: false", vec![("complete", json!(false))]),
        ("both", vec![("record", record), ("complete", json!(true))]),
    ];
    for (what, members) in cases {
        let grant = failed_with(|revoke| {
            for (key, value) in members {
                revoke.insert(key.into(), value);
            }
        });
        assert_eq!(flaw(&grant), Some(Flaw::Damaged), "{what}");
        assert!(grant.flagged(), "{what}");
    }
}

#[test]
fn a_failure_outside_a_removal_everywhere_is_damaged() {
    for scope in ["this_computer", "some_computers", ""] {
        let grant = failed_with(|revoke| {
            revoke.insert("scope".into(), scope.into());
        });
        assert_eq!(flaw(&grant), Some(Flaw::Damaged), "{scope:?}");
        assert!(grant.flagged(), "{scope:?}");
    }
    // Without `fleet` the removal has no target: nothing may act on it.
    let mut row = failed_row();
    row.as_object_mut().unwrap().remove("fleet");
    assert!(one(row).flagged());
}

#[test]
fn a_null_failure_is_no_failure_and_the_removal_stays_pending() {
    let grant = failed_with(|revoke| {
        revoke.insert("failed".into(), Value::Null);
    });
    assert_eq!(flaw(&grant), None);
    let Some(Removing::AllComputers(removal)) = grant.removing() else {
        panic!("not a removal everywhere: {:?}", grant.removing())
    };
    assert!(!removal.failed);
}

#[test]
fn a_provider_field_named_like_a_failure_never_reads_as_one() {
    // On a row of its own, outside `revoke`, beside a pending removal.
    let mut pending = row_of("kept-pending-local-desktop");
    pending["failed"] = json!({ "code": CODE });
    pending["code"] = CODE.into();
    pending["fleet"]["failed"] = json!({ "code": CODE });
    let grant = one(pending);
    assert_eq!(flaw(&grant), None);
    assert!(matches!(grant.removing(), Some(Removing::AllComputers(_))));
    // On an ordinary row, which stays ordinary.
    let ordinary = json!({
        "id": "notes", "module": "plexus",
        "holder": {"kind": "agent", "agent_id": "agent-alf"},
        "subject_label": "Notes", "scope_label": "read your notes",
        "failed": {"code": CODE},
    });
    let grant = one(ordinary);
    assert!(grant.ordinary() && grant.shared.is_none());
    assert_eq!(grant.removing(), None);
}

#[test]
fn the_failure_code_is_never_kept_nor_written_to_a_diagnostic_line() {
    let grant = one(failed_row());
    assert!(!format!("{grant:?}").contains(CODE));
    let mut malformed = failed_row();
    malformed["revoke"]["failed"] = json!({"code": "Leaky_Code"});
    let (rows, lines) = listed(vec![malformed]);
    assert_eq!(lines.len(), 1, "the damaged row is named once");
    assert!(!lines[0].contains("Leaky_Code"), "{lines:?}");
    assert!(!format!("{rows:?}").contains("Leaky_Code"));
}
