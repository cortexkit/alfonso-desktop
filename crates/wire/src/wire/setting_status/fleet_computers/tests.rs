use super::*;
use crate::wire::{Reach, health::ModuleNames, target_module};
use serde_json::Value;

fn catalog(approvals: bool, connected_devices: bool) -> ModuleNames {
    let module = |id, cap, supplies| {
        let provides = if supplies { vec![cap] } else { vec![] };
        json!({
            "module_id": id, "ready": true, "roles": [], "control_ops": [],
            "nonce_verified": true,
            "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
        })
    };
    ModuleNames::from_catalog(
        &serde_json::from_value(json!({
            "generation": 1,
            "modules": [
                module("cingulate", LIST_CAPABILITY, approvals),
                module("callosum", READ_CAPABILITY, connected_devices),
            ],
        }))
        .unwrap(),
    )
}

#[test]
fn both_local_declarations_are_required_and_neither_survives_a_relist() {
    assert!(!catalog(false, true).can_check_setting_list_readers());
    assert!(!catalog(true, false).can_check_setting_list_readers());
    let mut both = catalog(true, true);
    assert!(both.can_check_setting_list_readers());
    assert!(both.forget_providers());
    assert!(!both.can_check_setting_list_readers());
}

#[test]
fn fleet_computers_recordings_require_every_reader_and_a_complete_account() {
    let cases: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/fleet-computers-v1-pretag/cases.json"
    )))
    .unwrap();
    let (target, _, bytes) = read_request();
    assert_eq!(target_module(&target), "callosum");
    assert_eq!(Op::CallosumFleetComputersRead.reach(), Reach::ThisComputer);
    let request: Value = serde_json::from_slice(&bytes).unwrap();
    let cases = cases["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 9);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let expected = match name {
            "only_computer" | "both_read_lists" | "other_with_an_unknown_word" => true,
            "other_never_said"
            | "other_reads_no_list"
            | "a_computer_not_paired_here"
            | "signed_out"
            | "params_not_empty"
            | "wrong_caller" => false,
            _ => panic!("unrecognized case: {name}"),
        };
        if case["caller"] == "direct" && case.get("reply").is_some() {
            assert_eq!(request, case["request"], "{name}");
        }
        let replies = if let Some(reply) = case.get("reply") {
            [reply.clone(), json!({"result": reply})]
        } else {
            [case["error"].clone(), json!({"error": case["error"]})]
        };
        for reply in replies {
            assert_eq!(
                all_read_lists(&serde_json::to_vec(&reply).unwrap()),
                expected,
                "{name}"
            );
        }
    }
}

#[test]
fn unreadable_or_missing_rows_cannot_approve_a_list() {
    for bytes in [
        &b"not json"[..],
        br#"{"complete":true,"computers":[]}"#,
        br#"{"complete":true,"computers":[{"reads":["fleet-setting-list/v1"]}]}"#,
        br#"{"complete":true,"computers":[{"machine_id":"a","reads":["fleet-setting-list/v1",17]}]}"#,
        br#"{"complete":false,"complete":true,"computers":[{"machine_id":"a","reads":["fleet-setting-list/v1"]}]}"#,
    ] {
        assert!(!all_read_lists(bytes), "{}", String::from_utf8_lossy(bytes));
    }
}
