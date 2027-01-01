use super::*;
use serde_json::json;

const SCOPE: &str = include_str!("../../../../../../fixtures/secret-edit-v1/desktop-scope.json");
const VALUE: &str = include_str!("../../../../../../fixtures/secret-edit-v1/desktop-value.json");
const LOGIN_VALUE: &str =
    include_str!("../../../../../../fixtures/secret-edit-v1/desktop-login-value.json");
const REFUSALS: &str = include_str!("../../../../../../fixtures/secret-edit-v1/refusals.json");

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn entry(row: &Value) -> Entry {
    serde_json::from_value(row.clone()).unwrap()
}

fn target(params: &Value) -> Target {
    Target {
        name: params["name"].as_str().unwrap().into(),
        incarnation: params["incarnation"].as_str().unwrap().into(),
        revision: params["revision"].as_u64().unwrap(),
        items: None,
    }
}

fn check_request(body: &super::super::PutBody, recorded: &Value) {
    let expected =
        serde_json::to_vec(&json!({"method": recorded["method"], "params": recorded["params"]}))
            .unwrap();
    assert!(
        body.as_ref() == expected.as_slice(),
        "the request must match the compact recording byte for byte"
    );
}

fn reply(body: &Value) -> Reply {
    Reply::decode(&serde_json::to_vec(&json!({"result": body})).unwrap())
}

#[test]
fn secrets_edit_scope_uses_the_recorded_operator_request_and_result() {
    let recorded = sample(SCOPE);
    let shown = entry(&recorded["before"]["row"]);
    let scope = Websites::Key {
        rules: entry(&recorded["after"]["row"]).key_rules(),
    };
    let id = recorded["params"]["edit_id"].as_str().unwrap();
    let (route, bind, body) = Target::from_entry(&shown)
        .unwrap()
        .edit_websites(id, &scope);
    assert_eq!((route, bind), crate::wire::request_route(Op::VaultOperator));
    check_request(&body, &recorded);
    assert_eq!(reply(&recorded["result"]), Reply::Edited);
    let unchanged = sample(include_str!(
        "../../../../../../fixtures/secret-edit-v1/no-change.json"
    ));
    assert_eq!(reply(&unchanged["result"]), Reply::Edited);
}

#[test]
fn secrets_edit_value_matches_the_recording_and_debug_does_not_expose_it() {
    let recorded = sample(VALUE);
    let params = &recorded["params"];
    let value = "replacement-fixture-key";
    let (_, _, body) = target(params).replace_key(params["edit_id"].as_str().unwrap(), value);
    check_request(&body, &recorded);
    let debug = format!("{body:?}");
    assert_eq!(debug, "PutBody([redacted])");
    assert!(!debug.contains(value));
    assert!(!debug.contains(params["material_b64url"].as_str().unwrap()));
    assert_eq!(reply(&recorded["result"]), Reply::Edited);
    assert_eq!(reply(&recorded["repeat"]["result"]), Reply::Edited);
    let Reply::Changed(Some(row)) = reply(&recorded["stale"]["result"]) else {
        panic!("a stale revision returns the new row")
    };
    assert_eq!(row.edit.revision, Some(2));
}

#[test]
fn secrets_edit_password_sends_empty_username_and_code_to_keep_them() {
    let recorded = sample(LOGIN_VALUE);
    let params = &recorded["params"];
    let (_, _, body) = target(params).replace_password(
        params["edit_id"].as_str().unwrap(),
        "second-fixture-password",
    );
    check_request(&body, &recorded);
    assert_eq!(reply(&recorded["result"]), Reply::Edited);
    assert_eq!(
        reply(&recorded["every_field_empty"]["result"]),
        Reply::Refused(Refusal::Rejected)
    );
}

#[test]
fn secrets_edit_refusals_do_not_trust_server_words_or_guess_that_a_write_failed() {
    use Refusal::*;
    let refusals = sample(REFUSALS);
    for (sample, expected) in [
        ("basic_sign_in_off", Rejected),
        ("cannot_show_every_added_rule", QuestionTooLong),
        ("confirmation_unavailable", ApprovalUnavailable),
        ("conflicting_live_values", Conflict),
        ("declined", ApprovalDeclined),
        ("deposit_id_in_use", Rejected),
        ("home_elsewhere", Rejected),
        ("home_setup_incomplete", Rejected),
        ("invalid_edit", Rejected),
        (
            "key_is_placeholder",
            KeyUnusable(Some(super::KeyUnusable::PlaceholderText)),
        ),
        (
            "key_too_short",
            KeyUnusable(Some(super::KeyUnusable::TooShort { min_length: 16 })),
        ),
        ("last_website", LastWebsite),
        ("missing_reviewed_items", StatementOutdated),
        ("multi_host_off", Rejected),
        ("pairing_lookup_unavailable", Rejected),
        ("phone_not_paired", Rejected),
        ("phone_not_production", Rejected),
        ("port_or_address_unsupported", Rejected),
        ("stale_admission", ApprovalStale),
        ("unknown_or_corrupt_row", Rejected),
        ("unreadable_sync_item", UpdateNeeded),
        (
            "unsendable_key",
            KeyUnusable(Some(super::KeyUnusable::UnsendableCharacter)),
        ),
        ("unsupported_op_version", Rejected),
    ] {
        assert_eq!(
            reply(&refusals[sample]),
            Reply::Refused(expected),
            "{sample}"
        );
    }
    for sample in ["route_lost", "store_failure"] {
        assert_eq!(reply(&refusals[sample]), Reply::Unanswered, "{sample}");
    }
    for sample in [
        "waiting_admin_set_this_computer_only",
        "waiting_edit",
        "waiting_manage_set_this_computer_only",
    ] {
        let Reply::Waiting(Some(computer)) = reply(&refusals[sample]) else {
            panic!("{sample} is waiting")
        };
        assert_eq!(computer.name.as_deref(), Some("Travel vault"));
    }
    let hostile =
        json!({"error": {"code": "not a public error code", "message": "do not repeat me"}});
    assert_eq!(reply(&hostile), Reply::Refused(Unknown));
}

#[test]
fn secrets_edit_row_change_and_coverage_keep_the_list_projections() {
    let lost = sample(include_str!(
        "../../../../../../fixtures/secret-edit-v1/desktop-row-lost.json"
    ));
    assert_eq!(reply(&lost["result"]), Reply::Changed(None));
    let changed = sample(include_str!(
        "../../../../../../fixtures/secret-edit-v1/desktop-mark-changed.json"
    ));
    let Reply::Changed(Some(row)) = reply(&changed["result"]) else {
        panic!("expected current row")
    };
    assert!(row.this_computer_only);
    assert_eq!(row.edit.revision, Some(1));
    let gate = sample(include_str!(
        "../../../../../../fixtures/secret-edit-v1/desktop-scope-gate-changed.json"
    ));
    assert_eq!(reply(&gate["result"]), Reply::Refused(Refusal::Rejected));

    let list = sample(include_str!(
        "../../../../../../fixtures/secret-edit-v1/flow-coverage.json"
    ));
    assert_eq!(
        entry(&list["list"]["after"]).fleet_grants.unwrap()[0]
            .covers
            .as_ref()
            .unwrap()
            .rules,
        Some(vec![])
    );
    let remote = sample(include_str!(
        "../../../../../../fixtures/secret-edit-v1/flow-remote-coverage.json"
    ));
    let grant: super::super::FleetGrant =
        serde_json::from_value(remote["legacy_agent_grant"].clone()).unwrap();
    let rules = grant.covers.unwrap().rules.unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].text(), "a.test/reports");
}

#[test]
fn secrets_edit_logs_only_recognized_refusal_codes() {
    let lines = crate::log::capture(|| {
        for code in [
            "approval_stale",
            "statement_outdated",
            "secret_port_unsupported",
            "private-code",
        ] {
            let body = json!({"error": {
                "code": code, "message": "private-key", "website": "private.example",
                "detail": {"name": "private-name", "value": "private-value"},
            }});
            assert!(matches!(reply(&body), Reply::Refused(_)));
            assert!(matches!(
                Reply::decode(&serde_json::to_vec(&body).unwrap()),
                Reply::Refused(_)
            ));
        }
    });
    let labels: Vec<_> = lines
        .iter()
        .map(|line| line.split_once("admin.secret_edit: ").unwrap().1.trim())
        .collect();
    assert_eq!(
        labels,
        [
            "approval_stale",
            "approval_stale",
            "statement_outdated",
            "statement_outdated",
            "secret_port_unsupported",
            "secret_port_unsupported",
            "unknown",
            "unknown"
        ]
    );
}

#[test]
fn secrets_edit_names_the_reviewed_items_in_item_id_order() {
    let recorded = sample(SCOPE);
    let mut row = recorded["before"]["row"].clone();
    row["sync"] = json!({"items": [
        {"item_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "version":19, "owner":"11111111111111111111111111111111", "created_at_ms":1_700_000_000_000_i64},
        {"item_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "version":3, "owner":"11111111111111111111111111111111", "created_at_ms":1_700_000_000_000_i64},
    ]});
    let scope = Websites::Key {
        rules: entry(&recorded["after"]["row"]).key_rules(),
    };
    let (_, _, body) = Target::from_entry(&entry(&row))
        .unwrap()
        .edit_websites(recorded["params"]["edit_id"].as_str().unwrap(), &scope);
    let request: Value = serde_json::from_slice(body.as_ref()).unwrap();
    assert_eq!(
        request["params"]["items"],
        json!([
            {"item_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "version":3},
            {"item_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "version":19},
        ])
    );
}
