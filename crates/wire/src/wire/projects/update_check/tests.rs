use super::*;
use crate::wire::conn::Reach;
use crate::wire::projects::{installed_watch, kinds};
use subc_protocol::{ErrorBody, RouteTarget};

const AVAILABLE: &str =
    include_str!("../../../../../../fixtures/catalog-installed-v1/update-available.json");
const CHECK: &str =
    include_str!("../../../../../../fixtures/catalog-installed-v1/update-check.json");

fn records(recording: &str) -> Vec<Value> {
    serde_json::from_str(recording).unwrap()
}

fn recorded_snapshot(record: &Value) -> Snapshot {
    let request = kinds::installed();
    assert_eq!(request.op().name(), record["op"]);
    assert_eq!(request.params(), &record["request"]);

    let bytes = serde_json::to_vec(&record["reply"]).unwrap();
    let snapshot = installed_reply(&bytes).unwrap();
    let ordinary = kinds::installed_reply(&bytes).unwrap();
    assert_eq!(snapshot.rows.len(), ordinary.len());
    for (row, installed) in snapshot.rows.iter().zip(&ordinary) {
        assert_eq!(row.installed.as_ref(), Some(installed));
        assert_eq!(row.name.as_deref(), Some(installed.name.as_str()));
        assert_eq!(row.kind.as_deref(), Some(installed.kind.as_str()));
        assert_eq!(row.selected, installed.selection.selected);
        assert_eq!(row.approval_here, installed.selection.approval_here);
        assert_eq!(row.title, installed.title);
        assert_eq!(row.pinned, Some(true));
        assert_eq!(row.version.as_deref(), Some("1.0.0"));
        assert!(!row.offer_invalid);
    }
    snapshot
}

type Offered<'a> = (&'a str, &'a str, Option<ApprovalHere>);

fn offers(snapshot: &Snapshot) -> Vec<Offered<'_>> {
    snapshot
        .rows
        .iter()
        .filter_map(|row| {
            let offer = row.offer.as_ref()?;
            Some((
                row.name.as_deref().unwrap(),
                &*offer.version,
                offer.approval_here,
            ))
        })
        .collect()
}

#[test]
fn recorded_offers_change_without_changing_the_installed_versions() {
    use ApprovalHere::Needed;

    let common = [
        ("@cortexkit/maintained", "2.0.0", None),
        ("@example/approved-update", "2.0.0", None),
        ("@example/available-fallback", "2.0.0", Some(Needed)),
        ("@example/brings-dependency", "2.0.0", Some(Needed)),
    ];
    let mut cases = Vec::new();
    for record in records(AVAILABLE)
        .iter()
        .filter(|record| record["op"] == "catalog.installed")
    {
        let case = record["case"].as_str().unwrap();
        let snapshot = recorded_snapshot(record);
        let expected = match case {
            "before-poll" => vec![],
            "verified-updates" => [
                common.as_slice(),
                &[("@example/maintained", "2.0.0", Some(Needed))],
            ]
            .concat(),
            "newer-release" => [
                common.as_slice(),
                &[("@example/maintained", "3.0.0", Some(Needed))],
            ]
            .concat(),
            "registry-unreadable" => common.to_vec(),
            _ => panic!("unexpected case {case}"),
        };
        assert_eq!(offers(&snapshot), expected, "{case}");
        assert_eq!(snapshot.status, Status::NotReported, "{case}");
        assert!(snapshot.failed.is_empty(), "{case}");
        for unavailable in [
            "@example/locked-conflict",
            "@example/shared-dependency",
            "@example/keeps-dependency",
        ] {
            let row = snapshot
                .rows
                .iter()
                .find(|row| row.name.as_deref() == Some(unavailable))
                .unwrap();
            assert!(row.offer.is_none(), "{unavailable} in {case}");
        }
        cases.push(case.to_owned());
    }
    assert_eq!(
        cases,
        [
            "before-poll",
            "verified-updates",
            "newer-release",
            "registry-unreadable"
        ]
    );
}

fn reported(checked_at_ms: u64, complete: bool) -> Status {
    Status::Reported {
        checked_at_ms,
        complete,
    }
}

#[test]
fn recorded_check_coverage_changes_even_at_the_same_timestamp() {
    let mut cases = Vec::new();
    for record in records(CHECK)
        .iter()
        .filter(|record| record["op"] == "catalog.installed")
    {
        let case = record["case"].as_str().unwrap();
        let snapshot = recorded_snapshot(record);
        let (expected, with_offer, row_count) = match case {
            "never-checked" => (Status::NotReported, false, 1),
            "complete-with-offer" => (reported(700, true), true, 1),
            "root-added-after-check" => (reported(700, false), true, 2),
            "complete-no-offer" => (reported(600700, true), false, 2),
            "incomplete-with-offer" => (reported(1200700, false), true, 5),
            _ => panic!("unexpected case {case}"),
        };
        assert_eq!(snapshot.rows.len(), row_count, "{case}");
        assert_eq!(snapshot.status, expected, "{case}");
        let expected = if with_offer {
            vec![("@cortexkit/maintained", "2.0.0", None)]
        } else {
            vec![]
        };
        assert_eq!(offers(&snapshot), expected, "{case}");
        if case == "incomplete-with-offer" {
            let failures: Vec<_> = snapshot
                .failed
                .iter()
                .map(|entry| {
                    (
                        entry.scope.as_deref(),
                        entry.registry.as_deref(),
                        entry.reason.as_deref().unwrap(),
                    )
                })
                .collect();
            assert_eq!(
                failures,
                [
                    (None, Some("https://partner.example.invalid"), "unreachable"),
                    (None, Some("https://registry.example.invalid"), "invalid"),
                    (None, Some("https://registry.example.invalid"), "bounded"),
                    (Some("@retired"), None, "not_mapped"),
                ]
            );
        } else {
            assert!(snapshot.failed.is_empty(), "{case}");
        }
        cases.push(case.to_owned());
    }
    assert_eq!(
        cases,
        [
            "never-checked",
            "complete-with-offer",
            "root-added-after-check",
            "complete-no-offer",
            "incomplete-with-offer"
        ]
    );
}

#[test]
fn recorded_check_receipts_are_not_inventory() {
    let request = check_updates();
    let ((target, _, body), options) = request.route_parts();
    assert_eq!(request.op().reach(), Reach::ThisComputer);
    assert_eq!(request.op().far_module(), None);
    assert!(
        matches!(target, RouteTarget::ManagementSurface { module_id } if module_id == "entorhinal")
    );
    assert_eq!(options.timeout, crate::wire::call_options().timeout);
    let body: Value = serde_json::from_slice(&body).unwrap();

    let mut cases = Vec::new();
    for record in records(CHECK)
        .iter()
        .filter(|record| record["op"] == "catalog.check_updates")
    {
        assert_eq!(
            body,
            json!({"method": record["op"], "params": record["request"]})
        );
        let case = record["case"].as_str().unwrap();
        let result = if case == "agent-refused" {
            let refusal = serde_json::from_value(record["reply"].clone()).unwrap();
            Err(CallError::Module(refusal))
        } else {
            Ok(serde_json::to_vec(&record["reply"]).unwrap())
        };
        assert_eq!(
            answer(result),
            match case {
                "agent-refused" => CheckReply::Denied,
                "started" => CheckReply::Started,
                "running" => CheckReply::Running { started_at_ms: 700 },
                "recent" => CheckReply::Recent { checked_at_ms: 700 },
                _ => panic!("unexpected case {case}"),
            }
        );
        cases.push(case.to_owned());
    }
    assert_eq!(cases, ["agent-refused", "started", "running", "recent"]);
}

#[test]
fn the_six_recorded_watch_frames_are_cursor_only_resyncs() {
    let request = installed_watch::installed_watch();
    let recordings = [records(AVAILABLE), records(CHECK)];
    let counts: Vec<_> = recordings
        .iter()
        .flatten()
        .filter(|record| record["op"] == "catalog.installed_watch")
        .map(|record| {
            assert_eq!(request.op().name(), record["op"]);
            assert_eq!(request.params(), &record["request"]);
            let frames = record["frames"].as_array().unwrap();
            for (seq, frame) in frames.iter().enumerate() {
                assert_eq!(frame["type"], "StreamData");
                let bytes = serde_json::to_vec(&frame["body"]).unwrap();
                assert_eq!(
                    installed_watch::notice(&bytes).unwrap(),
                    installed_watch::Notice::Resync {
                        cursor: installed_watch::Cursor {
                            incarnation: "0123456789abcdef".into(),
                            seq: seq as u64
                        },
                    }
                );
            }
            frames.len()
        })
        .collect();
    assert_eq!(counts, [4, 2]);
}

#[test]
fn check_failures_distinguish_missing_operation_denial_and_malformed_replies() {
    for (codes, expected) in [
        (
            &[
                "unknown_method",
                "unknown_operation",
                "unknown_op",
                "method_not_found",
                "unsupported_method",
            ][..],
            CheckReply::NotOffered,
        ),
        (
            &[
                "forbidden",
                "not_admitted",
                "permission_denied",
                "unauthorized",
                "op_not_allowed",
                "capability_forbidden",
                "caller_forbidden",
                "operator_required",
                "caller_not_admitted",
            ][..],
            CheckReply::Denied,
        ),
        (&["busy", "internal_error"][..], CheckReply::Failed),
    ] {
        for code in codes {
            assert_eq!(
                answer(Err(CallError::Module(ErrorBody::new(*code, "")))),
                expected,
                "{code}"
            );
        }
    }
    let lost = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
    assert_eq!(
        answer(Err(CallError::NotSent(lost.into()))),
        CheckReply::Failed
    );
    for body in [
        json!({"result":{"state":"finished"}}),
        json!({"result":{"state":"denied"}}),
        json!({"result":{"state":"running"}}),
        json!({"result":{"state":"recent","checked_at_ms":"700"}}),
        json!({"result":{"state":"recent","checked_at_ms":-1}}),
        json!({"state":"started"}),
    ] {
        assert_eq!(
            answer(Ok(serde_json::to_vec(&body).unwrap())),
            CheckReply::Malformed,
            "{body}"
        );
    }
}

fn snapshot(result: &Value) -> Snapshot {
    installed_reply(&serde_json::to_vec(&json!({"result":result})).unwrap()).unwrap()
}

#[test]
fn unreadable_check_status_is_not_a_never_checked_inventory() {
    let record = &records(CHECK)[0];
    assert_eq!(record["case"], "never-checked");
    let mut result = record["reply"]["result"].clone();
    let before = snapshot(&result);
    assert_eq!(before.status, Status::NotReported);
    for updates in [
        Value::Null,
        json!({}),
        json!({"checked_at_ms":700}),
        json!({"complete":true}),
        json!({"checked_at_ms":"700","complete":true}),
        json!({"checked_at_ms":700,"complete":"true"}),
        json!({"checked_at_ms":700,"complete":true,"failed":null}),
    ] {
        result["updates"] = updates;
        let after = snapshot(&result);
        assert_eq!(
            after.status,
            Status::Invalid,
            "present updates never mean not reported: {}",
            result["updates"]
        );
        assert_eq!(after.rows, before.rows);
    }
    assert!(installed_reply(br#"{"result":{"packages":null}}"#).is_err());
}

fn row(name: &str, version: &str) -> Value {
    json!({
        "name": name, "version": version, "kind": "skill", "title": "Installed title",
        "pinned": true, "selected": true, "here": "active",
        "publisher": { "scope": "@example" }, "used_by": { "agents": [], "projects": [] },
        "update": { "version": "2.0.0", "approval_here": "needed" },
    })
}

#[test]
fn a_rejected_duplicate_keeps_its_identity_and_offer_without_becoming_installed() {
    let valid = row("@example/root", "1.0.0");
    let mut rejected = row("@example/root", "0.9.0");
    rejected["approval_here"] = Value::Null;
    let mut both = row("@example/other", "1.0.0");
    both["approval_here"] = json!("needed");
    let result = json!({ "packages": [valid, rejected, both] });
    let snapshot = snapshot(&result);
    let [valid, rejected, both] = snapshot.rows.as_slice() else {
        panic!("expected three rows including the rejected duplicate");
    };
    assert_eq!(snapshot.status, Status::NotReported);
    let installed = valid.installed.as_ref().unwrap();
    let offer = valid.offer.as_ref().unwrap();
    assert_eq!(installed.version, "1.0.0");
    assert_eq!(valid.title.as_deref(), Some("Installed title"));
    assert_eq!(installed.selection.approval_here, None);
    assert_eq!(offer.version, "2.0.0");
    assert_eq!(offer.approval_here, Some(ApprovalHere::Needed));
    assert_eq!(rejected.name, valid.name);
    assert_eq!(rejected.kind.as_deref(), Some("skill"));
    assert_eq!(rejected.version.as_deref(), Some("0.9.0"));
    assert_eq!(
        (rejected.pinned, rejected.selected),
        (Some(true), Some(true))
    );
    assert!(rejected.installed.is_none());
    assert_eq!(rejected.offer.as_ref(), Some(offer));
    assert!(!rejected.offer_invalid);
    assert_eq!(both.name.as_deref(), Some("@example/other"));
    assert_eq!(
        both.installed.as_ref().unwrap().selection.approval_here,
        Some(ApprovalHere::Needed)
    );
    assert_eq!(both.offer.as_ref(), Some(offer));

    let bytes = serde_json::to_vec(&json!({"result":result})).unwrap();
    assert_eq!(
        kinds::installed_reply(&bytes).unwrap(),
        [installed.clone(), both.installed.clone().unwrap()]
    );
}

#[test]
fn malformed_or_self_equal_offers_do_not_hide_an_unaffected_offer() {
    for update in [
        Value::Null,
        json!({}),
        json!({"version":2}),
        json!({"version":""}),
        json!({"version":"2.0.0","approval_here":null}),
        json!({"version":"2.0.0","approval_here":"approved"}),
        json!({"version":"1.0.0"}),
    ] {
        let unaffected = row("@example/good", "1.0.0");
        let mut malformed = row("@example/bad", "1.0.0");
        malformed["update"] = update;
        let mut result = json!({ "packages": [unaffected, malformed] });
        for expected in [Status::NotReported, reported(700, false)] {
            let snapshot = snapshot(&result);
            assert_eq!(snapshot.status, expected);
            assert_eq!(
                offers(&snapshot),
                [("@example/good", "2.0.0", Some(ApprovalHere::Needed))]
            );
            assert!(snapshot.rows[1].installed.is_some());
            assert!(snapshot.rows[1].offer_invalid);
            result["updates"] = json!({"checked_at_ms":700,"complete":true});
        }
    }
}

#[test]
fn a_complete_claim_with_any_failure_keeps_the_reason_but_not_coverage() {
    for (fields, scope, registry) in [
        (json!({"scope":"@example"}), Some("@example"), None),
        (
            json!({"registry":"https://registry.example.invalid"}),
            None,
            Some("https://registry.example.invalid"),
        ),
        (
            json!({"scope":"@example","registry":"https://registry.example.invalid"}),
            Some("@example"),
            Some("https://registry.example.invalid"),
        ),
        (json!({}), None, None),
    ] {
        let mut fields = fields;
        fields["reason"] = json!("  verbatim reason\n");
        let snapshot = snapshot(&json!({
            "packages": [row("@example/root", "1.0.0")],
            "updates": { "checked_at_ms": 700, "complete": true, "failed": [fields] },
        }));
        assert_eq!(snapshot.status, reported(700, false));
        assert_eq!(
            snapshot.failed,
            [Failure {
                scope: scope.map(str::to_owned),
                registry: registry.map(str::to_owned),
                reason: Some("  verbatim reason\n".into()),
            }]
        );
        assert_eq!(
            offers(&snapshot),
            [("@example/root", "2.0.0", Some(ApprovalHere::Needed))]
        );
    }
}
