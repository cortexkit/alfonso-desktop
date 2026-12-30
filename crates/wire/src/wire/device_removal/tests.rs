use super::*;

const ID: &str = "00000000000000000000000000000001";
const TARGET: &str = "8a83665f3798727f14f92ad0e6c99fda";
const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/desktop-device-removal-v1/desktop-device-removal-v1.json"
));

fn vectors() -> Vec<Value> {
    let suite: Value = serde_json::from_str(CASES).unwrap();
    assert_eq!(suite["version"], CAPABILITY);
    let cases = suite["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 69);
    cases.clone()
}

fn decode_value(body: Value) -> Result<Reply, Failure> {
    decode(&serde_json::to_vec(&body).unwrap())
}

#[test]
fn each_connected_devices_reply_has_its_documented_meaning() {
    for case in vectors() {
        let name = case["name"].as_str().unwrap();
        if let Some(error) = case.get("error") {
            let err = decode_value(json!({"error": error})).unwrap_err();
            let reason = match name {
                "not_authorized" => {
                    assert_eq!(err, Failure::NotAuthorized);
                    continue;
                }
                "missing_method" | "method_not_string" => {
                    assert_eq!(err, Failure::BadRequest);
                    continue;
                }
                "unsupported_method" | "service_method_unsupported" => Reason::UnsupportedMethod,
                "stale_list" => Reason::AccountListUnavailable,
                "paired_phone_outside_complete_current_list" | "service_target_gone" => {
                    Reason::NotInAccount
                }
                "self_target" | "service_self_target" => Reason::TargetIsSelf,
                "incomplete_target" => Reason::TargetUncertain,
                "id_conflict" | "another_accounts_start_id" => Reason::IdConflict,
                "removal_in_progress" => Reason::RemovalInProgress,
                "no_current_review" | "review_changed" => Reason::ReviewChanged,
                "account_deleted" => Reason::NotEnrolled,
                "unknown_state"
                | "unknown_confirm"
                | "unknown_cancel"
                | "another_account_state"
                | "another_account_confirm"
                | "another_account_cancel"
                | "purged_state"
                | "purged_confirm"
                | "purged_cancel"
                | "signed_out_state"
                | "signed_out_confirm"
                | "signed_out_cancel" => Reason::NotFound,
                "unavailable_start"
                | "unavailable_state"
                | "unavailable_confirm"
                | "unavailable_cancel"
                | "build_off"
                | "feature_missing"
                | "start_wait"
                | "service_unavailable"
                | "invalid_start_success"
                | "proof_unavailable"
                | "confirm_build_off"
                | "start_update_required"
                | "later_start_route_closed" => Reason::Unavailable,
                other => panic!("unclassified error case: {other}"),
            };
            assert_eq!(
                err,
                Failure::Refused(Refusal {
                    reason,
                    id: (reason == Reason::RemovalInProgress).then(|| ID.into()),
                    update_required: matches!(
                        name,
                        "start_update_required" | "later_start_route_closed"
                    ),
                    retry_after_ms: (name == "start_wait").then_some(3_600_000),
                }),
                "{name}"
            );
            continue;
        }
        let body = &case["reply"];
        let reply = decode_value(body.clone()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let wrapped = decode_value(json!({"result": body})).unwrap();
        assert_eq!(reply.state, wrapped.state, "{name}");
        assert_eq!(reply.approval_url, wrapped.approval_url, "{name}");
        assert_eq!(reply.state.id, body["id"], "{name}");
        assert_eq!(
            reply.state.target_fingerprint, body["target_fingerprint"],
            "{name}"
        );
        assert_eq!(
            reply.state.kind,
            if body["kind"] == "phone" {
                Kind::Phone
            } else {
                Kind::Computer
            },
            "{name}"
        );
        assert_eq!(
            reply.state.update_required,
            name == "removing_update_required",
            "{name}"
        );
        assert_eq!(
            reply.approval_url.is_some(),
            name == "browser_waiting_with_url",
            "{name}"
        );
        check_phase(name, &reply.state.phase, body);
    }
}

fn check_phase(name: &str, phase: &Phase, body: &Value) {
    let (reviewed, deadline) = match (name, phase) {
        ("starting", Phase::Starting) => (None, None),
        (
            "browser_waiting_with_url" | "browser_waiting_without_url",
            Phase::Browser {
                expires_at_ms,
                browser: Browser::Waiting { comparison_phrase },
                preview,
            },
        ) => {
            assert_eq!(comparison_phrase.expose(), "blue tree");
            (Some(preview), Some(*expires_at_ms))
        }
        (
            "browser_code_saved" | "browser_completion_may_have_been_sent" | "browser_proof_saved",
            Phase::Browser {
                expires_at_ms,
                browser: Browser::Checking,
                preview,
            },
        ) => (Some(preview), Some(*expires_at_ms)),
        (
            "review_without_challenge",
            Phase::Review {
                expires_at_ms,
                review: None,
            },
        ) => (None, Some(*expires_at_ms)),
        (
            "review_single_entry" | "review_unnamed_links" | "review_paired_with_links",
            Phase::Review {
                expires_at_ms,
                review: Some(review),
            },
        ) => {
            assert_eq!(review.value, body["review"]);
            (Some(&review.reviewed), Some(*expires_at_ms))
        }
        (
            "confirming",
            Phase::Confirming {
                expires_at_ms,
                reviewed,
            },
        ) => (Some(reviewed), Some(*expires_at_ms)),
        (
            "removing" | "removing_update_required" | "cancel_too_late",
            Phase::Removing(reviewed),
        ) => (Some(reviewed), None),
        (
            "retiring" | "retiring_target_absent",
            Phase::Retiring {
                reviewed,
                removal_id,
                target_absent,
            },
        ) => {
            assert_eq!(removal_id.as_str(), body["removal_id"]);
            assert_eq!(*target_absent, name == "retiring_target_absent");
            (Some(reviewed), None)
        }
        (
            "removed",
            Phase::Removed {
                reviewed,
                removal_id,
            },
        ) => {
            assert_eq!(removal_id.as_str(), body["removal_id"]);
            (Some(reviewed), None)
        }
        (
            "unconfirmed" | "unconfirmed_target_absent",
            Phase::Unconfirmed {
                reviewed,
                target_absent,
            },
        ) => {
            assert_eq!(*target_absent, name == "unconfirmed_target_absent");
            (Some(reviewed), None)
        }
        ("expired", Phase::Expired) | ("cancelled", Phase::Cancelled) => (None, None),
        (
            name,
            Phase::Refused {
                reason,
                retry_after_ms,
            },
        ) => {
            let expected = match name {
                "refused_restart_required" => RefusedReason::RestartRequired,
                "refused_target_changed" => RefusedReason::TargetChanged,
                "refused_account_changed" => RefusedReason::AccountChanged,
                "refused_rate_limited" | "refused_rate_limited_wait_over" => {
                    RefusedReason::RateLimited
                }
                "refused_service_refused" => RefusedReason::ServiceRefused,
                _ => panic!("unclassified end: {name}"),
            };
            assert_eq!(*reason, expected, "{name}");
            assert_eq!(*retry_after_ms, body["retry_after_ms"].as_u64(), "{name}");
            (None, None)
        }
        _ => panic!("{name}: unexpected {phase:?}"),
    };
    if let Some(deadline) = deadline {
        assert_eq!(deadline, body["expires_at_ms"].as_i64().unwrap(), "{name}");
    }
    if let Some(reviewed) = reviewed {
        assert_eq!(
            reviewed.scope,
            if body["scope"] == "entry" {
                Scope::Entry
            } else {
                Scope::Account
            },
            "{name}"
        );
        assert_eq!(
            reviewed.last_approver_warning,
            body["last_approver_warning"] == true,
            "{name}"
        );
        let entries = body["entries"].as_array().unwrap();
        assert_eq!(reviewed.entries.len(), entries.len(), "{name}");
        for (entry, raw) in reviewed.entries.iter().zip(entries) {
            assert_eq!(entry.device_id, raw["device_id"], "{name}");
            assert_eq!(entry.name.as_deref(), raw["name"].as_str(), "{name}");
            assert_eq!(
                entry.roster,
                if raw["roster"] == "machine" {
                    Roster::Machine
                } else {
                    Roster::Rendezvous
                },
                "{name}"
            );
            assert_eq!(
                entry.kind,
                match raw["kind"].as_str() {
                    Some("computer") => EntryKind::Computer,
                    Some("phone") => EntryKind::Phone,
                    Some("connection") => EntryKind::Connection,
                    _ => panic!("unknown entry kind"),
                },
                "{name}"
            );
        }
    }
}

#[test]
fn missing_or_mistyped_fields_do_not_make_a_review() {
    let vectors = vectors();
    let body = &vectors
        .iter()
        .find(|c| c["name"] == "review_single_entry")
        .unwrap()["reply"];
    for (field, invalid) in [
        ("expires_at_ms", json!("4070908860000")),
        ("id", json!("1")),
        ("kind", json!("connection")),
        ("review", Value::Null),
        ("scope", Value::Null),
        ("entries", json!(false)),
    ] {
        let mut malformed = body.clone();
        malformed[field] = invalid;
        assert_eq!(
            decode_value(malformed).unwrap_err(),
            Failure::Unreadable,
            "{field}"
        );
    }
    let mut missing = body.clone();
    missing.as_object_mut().unwrap().remove("entries");
    assert_eq!(decode_value(missing).unwrap_err(), Failure::Unreadable);
    assert_eq!(decode_value(json!({"error":{"code":"fed_operation_failed", "detail":{"reason":"removal_in_progress"}}})).unwrap_err(), Failure::Unreadable);
}

#[test]
fn browser_address_is_never_formatted_and_unknown_reasons_have_one_arm() {
    let vectors = vectors();
    let browser = &vectors
        .iter()
        .find(|c| c["name"] == "browser_waiting_with_url")
        .unwrap()["reply"];
    let reply = decode_value(browser.clone()).unwrap();
    assert!(reply.approval_url.is_some());
    assert!(!format!("{reply:?}").contains("open_token"));
    let unknown = json!({"id": ID, "target_fingerprint": TARGET, "kind": "computer", "state": "refused", "reason": "new_reason"});
    assert!(matches!(
        decode_value(unknown).unwrap().state.phase,
        Phase::Refused {
            reason: RefusedReason::Other,
            ..
        }
    ));
    assert_eq!(
        decode_value(
            json!({"error":{"code":"fed_operation_failed", "detail":{"reason":"new_reason"}}})
        )
        .unwrap_err(),
        Failure::Refused(Refusal {
            reason: Reason::Other,
            id: None,
            update_required: false,
            retry_after_ms: None
        })
    );
}

fn catalog(module: &str, capability: &[&str], ops: &[Op]) -> CatalogList {
    let operations: Vec<_> = ops
        .iter()
        .map(|op| json!({"kind":"query", "name":op.name()}))
        .collect();
    serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": module, "ready": true, "nonce_verified": true,
        "capabilities": {"provides": capability, "requires": [], "must_never_reach": []},
        "roles": [{"role":"management_surface", "concurrency":"module_managed", "config_schema":{"type":"object"},
            "identity_scope":[], "observability":[], "operations":operations}], "control_ops": []
    }]})).unwrap()
}

#[test]
fn both_catalogs_need_the_capability_and_every_operation() {
    assert!(offered(&catalog("callosum", &[CAPABILITY], &OPS)));
    assert!(!offered(&catalog("callosum", &[], &OPS)));
    assert!(!offered(&catalog("callosum", &[CAPABILITY], &OPS[..3])));
    assert!(!offered(&catalog("claustrum", &[CAPABILITY], &OPS)));
    let ops = [Op::VaultSecretCopiesCheck, Op::VaultSecretCopies];
    assert!(copies::offered(&catalog(
        "claustrum",
        &[copies::CAPABILITY],
        &ops
    )));
    assert!(!copies::offered(&catalog("claustrum", &[], &ops)));
    assert!(!copies::offered(&catalog(
        "claustrum",
        &[copies::CAPABILITY],
        &ops[..1]
    )));
}

#[test]
fn all_six_requests_are_local_and_name_only_the_contract_fields() {
    use crate::wire::Reach;
    for op in OPS
        .into_iter()
        .chain([Op::VaultSecretCopiesCheck, Op::VaultSecretCopies])
    {
        assert!(matches!(op.reach(), Reach::ThisComputer));
    }
    for ((_, _, bytes), expected) in [
        (
            Call::Start(Start {
                id: ID.into(),
                target_fingerprint: TARGET.into(),
                kind: Kind::Phone,
                method: Method::GitHub,
            })
            .request(),
            json!({"method":"callosum.device_removal_other_start", "params":{"id":ID, "target_fingerprint":TARGET, "kind":"phone", "method":"github"}}),
        ),
        (
            Call::State { id: ID.into() }.request(),
            json!({"method":"callosum.device_removal_other_state", "params":{"id":ID}}),
        ),
        (
            Call::Confirm {
                id: ID.into(),
                review: "To echo exactly/with spaces".into(),
            }
            .request(),
            json!({"method":"callosum.device_removal_other_confirm", "params":{"id":ID, "review":"To echo exactly/with spaces"}}),
        ),
        (
            Call::Cancel { id: ID.into() }.request(),
            json!({"method":"callosum.device_removal_other_cancel", "params":{"id":ID}}),
        ),
        (
            copies::check_request(TARGET),
            json!({"method":"secret.copies_check", "params":{"fingerprint":TARGET}}),
        ),
        (
            copies::list_request(ID),
            json!({"method":"secret.copies", "params":{"check_id":ID}}),
        ),
    ] {
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
    }
}

#[test]
fn each_vault_reply_uses_the_result_envelope() {
    use copies::{Check, CheckReason, Domain, Failure, decode_check, decode_list};
    let cases = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/secret-copies-v1-pretag/cases.jsonl"
    ));
    assert_eq!(cases.lines().count(), 8);
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let bytes = serde_json::to_vec(&json!({"result":case["reply"]})).unwrap();
        match case["case"].as_str().unwrap() {
            "taken" => assert_eq!(
                decode_check(&bytes).unwrap(),
                Check::Taken {
                    check_id: "0123456789abcdef0123456789abcdef".into(),
                    expires_at_ms: 1798600000000,
                }
            ),
            "not_paired" => assert_eq!(
                decode_check(&bytes).unwrap(),
                Check::Unavailable(CheckReason::NotPaired)
            ),
            "no_list" => assert_eq!(
                decode_check(&bytes).unwrap(),
                Check::Unavailable(CheckReason::NoList)
            ),
            "unknown" => assert_eq!(
                decode_check(&bytes).unwrap(),
                Check::Unavailable(CheckReason::Unknown)
            ),
            "empty" => assert_eq!(
                decode_list(&bytes).unwrap(),
                copies::List {
                    items: Vec::new(),
                    more: false
                }
            ),
            "names" => {
                let list = decode_list(&bytes).unwrap();
                assert!(!list.more);
                assert_eq!(
                    list.items
                        .iter()
                        .map(|i| (
                            i.domain,
                            i.name.as_str(),
                            i.kind.as_str(),
                            i.id.as_deref(),
                            i.provider.as_deref(),
                            i.computer.as_deref()
                        ))
                        .collect::<Vec<_>>(),
                    [
                        (
                            Domain::Credential,
                            "Claude",
                            "account",
                            Some("oauth:anthropic"),
                            Some("anthropic"),
                            None
                        ),
                        (
                            Domain::Credential,
                            "OpenAI",
                            "api_key",
                            Some("apikey:openai:build"),
                            Some("openai"),
                            None
                        ),
                        (
                            Domain::Secret,
                            "build-key",
                            "agent_api_key",
                            None,
                            None,
                            None
                        ),
                        (
                            Domain::Secret,
                            "sudo",
                            "local_program",
                            None,
                            None,
                            Some("Studio")
                        ),
                    ]
                );
            }
            "more" => {
                let list = decode_list(&bytes).unwrap();
                assert!(list.more);
                assert_eq!(list.items.len(), 200);
                for (n, item) in list.items.iter().enumerate() {
                    assert_eq!(item.name, format!("key-{n:03}"));
                }
            }
            "check_unknown" => assert_eq!(decode_list(&bytes), Err(Failure::CheckUnknown)),
            other => panic!("unclassified case: {other}"),
        }
    }
    assert_eq!(
        decode_check(br#"{"result":{"reason":"not_paired"}}"#),
        Err(Failure::Unreadable)
    );
    assert_eq!(
        decode_list(br#"{"result":{"items":[]}}"#),
        Err(Failure::Unreadable)
    );
}
