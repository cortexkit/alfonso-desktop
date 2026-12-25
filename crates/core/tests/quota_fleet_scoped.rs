//! Replay the recorded quota exchange and exercise scoped decoding offline.

use alfonso_core::wire::analytics::computers::{Computers, Reason, Status};
use alfonso_core::wire::analytics::{
    Failure, Grain, Reset, ScopedHistory, Window, history, history_scoped, params_scoped,
};
use alfonso_core::wire::{Op, request};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::{ErrorBody, RouteTarget};

const V1: &str = include_str!("../../../fixtures/analytics-fleet-v1/cases.json");
const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";

fn recorded_exchange() -> Value {
    let recording: Value = serde_json::from_str(V1).unwrap();
    let case = recording["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "quota-freshest-computer-per-series")
        .unwrap();
    let [exchange] = case["exchanges"].as_array().unwrap().as_slice() else {
        panic!("expected one recorded quota exchange");
    };
    exchange.clone()
}

#[test]
fn quota_fleet_scoped_replays_the_recorded_request_and_window_identities() {
    let exchange = recorded_exchange();
    let providers = ["claude".into()];
    let params = params_scoped(0, 3_600_000, Grain::Hour, Some(&providers), Computers::All);
    let (target, _, bytes) = request(Op::SpendQuotaHistory, &params);
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "astrocyte".into(),
        }
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        exchange["request"]
    );

    let recorded = &exchange["reply"];
    let reply = decode(recorded, Computers::All).unwrap();
    assert_eq!(reply.computers(), Computers::All);
    assert_eq!(reply.earliest_sample_ms(), Some(10));
    let coverage = reply.coverage().unwrap();
    let [a, b] = coverage.entries() else {
        panic!("expected the responder and one included peer");
    };
    assert_eq!(coverage.responder(), a);
    assert!(!coverage.partial());
    for (entry, id, name, data_through_ms) in [(a, A, None, 40), (b, B, Some("Desktop"), 30)] {
        assert_eq!(entry.computer, id);
        assert_eq!(entry.name.as_deref(), name);
        assert_eq!(
            entry.status,
            Status::Included {
                data_through_ms: Some(data_through_ms),
                revision: None,
                detail: (),
            }
        );
    }

    let [local, shared] = reply.windows() else {
        panic!("expected the two recorded windows");
    };
    assert_eq!(local.window.account.as_deref(), Some("local-login"));
    assert_eq!(local.computer.as_deref(), Some(A));
    assert_eq!(shared.window.account.as_deref(), Some("shared-login"));
    assert_eq!(shared.computer.as_deref(), Some(B));
    assert_eq!(
        shared.window.resets,
        [Reset {
            at_ms: 30,
            from_percent: 45.0,
            to_percent: 15.0,
        }]
    );
    let recorded_windows = recorded["result"]["windows"].as_array().unwrap();
    assert_eq!(reply.windows().len(), recorded_windows.len());
    for (series, sent) in reply.windows().iter().zip(recorded_windows) {
        let computer = series.computer.as_deref().unwrap();
        assert!(coverage.includes(computer));
        assert_eq!(Some(computer), sent["computer"].as_str());
        assert_eq!(
            series.window,
            serde_json::from_value::<Window>(sent.clone()).unwrap()
        );
    }
}

fn decode(body: &Value, scope: Computers) -> Result<ScopedHistory, Failure> {
    history_scoped(&serde_json::to_vec(body).unwrap(), scope)
}

#[test]
fn quota_fleet_scoped_only_accepts_the_recorded_fleet_reply_in_all() {
    let bytes = serde_json::to_vec(&recorded_exchange()["reply"]).unwrap();
    assert_eq!(history(&bytes).unwrap().windows.len(), 2);
    assert!(history_scoped(&bytes, Computers::All).is_ok());
    assert!(matches!(
        history_scoped(&bytes, Computers::This),
        Err(Failure::Unreadable(_))
    ));
}

// The remaining tests use synthetic replies, not the tagged exchange.
fn synthetic_window(account: &str, computer: Option<Value>) -> Value {
    let mut window = json!({
        "quota_provider": "claude", "account": account, "pool": "primary",
        "buckets": [], "resets": []
    });
    if let Some(computer) = computer {
        window["computer"] = computer;
    }
    window
}

fn synthetic_fleet(windows: Vec<Value>) -> Value {
    json!({"result": {
        "computers": [
            {"computer": A, "name": null, "included": true},
            {"computer": B, "name": "Peer", "included": true}
        ],
        "windows": windows
    }})
}

#[test]
fn quota_fleet_scoped_skips_unreadable_first_or_middle_windows_without_shifting_ids() {
    let a = synthetic_window("responder-account", Some(json!(A)));
    let b = synthetic_window("peer-account", Some(json!(B)));
    let mut broken = synthetic_window("broken-account", Some(json!(C)));
    broken["buckets"] = json!("unreadable buckets");
    for leading in [vec![], vec![a.clone()]] {
        let windows = leading.iter().cloned().chain([broken.clone(), b.clone()]);
        let reply = decode(&synthetic_fleet(windows.collect()), Computers::All).unwrap();
        assert_eq!(reply.windows().len(), leading.len() + 1);
        if !leading.is_empty() {
            assert_eq!(reply.windows()[0].computer.as_deref(), Some(A));
        }
        let surviving = reply.windows().last().unwrap();
        assert_eq!(surviving.window.account.as_deref(), Some("peer-account"));
        assert_eq!(surviving.computer.as_deref(), Some(B));
    }
}

#[test]
fn quota_fleet_scoped_readable_windows_require_a_valid_included_id() {
    for computer in [
        None,
        Some(Value::Null),
        Some(json!(0)),
        Some(json!("0")),
        Some(json!("BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB")),
        Some(json!(C)),
    ] {
        let frame = synthetic_fleet(vec![synthetic_window(
            "synthetic-account",
            computer.clone(),
        )]);
        assert_eq!(
            history(&serde_json::to_vec(&frame).unwrap())
                .unwrap()
                .windows
                .len(),
            1
        );
        assert!(
            matches!(decode(&frame, Computers::All), Err(Failure::Unreadable(_))),
            "accepted window with computer {computer:?}"
        );
    }
}

#[test]
fn quota_fleet_scoped_preserves_exclusion_but_rejects_a_window_from_that_peer() {
    let mut frame = synthetic_fleet(vec![synthetic_window("synthetic-account", Some(json!(A)))]);
    frame["result"]["computers"][1] = json!({
        "computer": B, "name": "Peer", "included": false, "reason": "future_reason",
        "future_member": true
    });
    let reply = decode(&frame, Computers::All).unwrap();
    let coverage = reply.coverage().unwrap();
    assert!(coverage.partial());
    assert_eq!(
        coverage.entries()[1].status,
        Status::Excluded {
            reason: Reason::Other("future_reason".into()),
            away_since_ms: None,
        }
    );
    assert_eq!(reply.windows()[0].computer.as_deref(), Some(A));

    frame["result"]["windows"]
        .as_array_mut()
        .unwrap()
        .push(synthetic_window("excluded-account", Some(json!(B))));
    assert!(matches!(
        decode(&frame, Computers::All),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn quota_fleet_scoped_this_uses_local_salvage_but_does_not_invent_identity() {
    let valid = synthetic_window("synthetic-account", None);
    let mut frame = json!({"result": {
        "earliest_sample_ms": -1, "windows": [{"buckets": "unreadable"}, valid]
    }});
    let legacy = history(&serde_json::to_vec(&frame).unwrap()).unwrap();
    let reply = decode(&frame, Computers::This).unwrap();
    assert_eq!(reply.computers(), Computers::This);
    assert_eq!(reply.coverage(), None);
    assert_eq!(reply.earliest_sample_ms(), Some(-1));
    assert_eq!(reply.earliest_sample_ms(), legacy.earliest_sample_ms);
    let [local] = reply.windows() else {
        panic!("expected one readable window");
    };
    assert_eq!(local.computer, None);
    assert_eq!(
        legacy.windows.as_slice(),
        std::slice::from_ref(&local.window)
    );

    assert!(matches!(
        decode(&frame, Computers::All),
        Err(Failure::Unreadable(_))
    ));
    frame["result"]["computers"] = Value::Null;
    assert!(matches!(
        decode(&frame, Computers::This),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn quota_fleet_scoped_all_rejects_unusable_coverage() {
    for computers in [Value::Null, json!({}), json!([])] {
        let frame = json!({"result": {"windows": [], "computers": computers}});
        assert!(matches!(
            decode(&frame, Computers::All),
            Err(Failure::Unreadable(_))
        ));
    }
}

#[test]
fn quota_fleet_scoped_all_requires_a_windows_array_but_accepts_empty() {
    let mut frame = synthetic_fleet(vec![]);
    let reply = decode(&frame, Computers::All).unwrap();
    assert!(reply.windows().is_empty());
    assert_eq!(reply.earliest_sample_ms(), None);

    for windows in [Value::Null, json!({})] {
        frame["result"]["windows"] = windows;
        assert!(matches!(
            decode(&frame, Computers::All),
            Err(Failure::Unreadable(_))
        ));
    }
    frame["result"].as_object_mut().unwrap().remove("windows");
    assert!(matches!(
        decode(&frame, Computers::All),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn quota_fleet_scoped_refusals_precede_success_checks() {
    for code in ["fleet_unavailable", "not_permitted", "reply_too_large"] {
        let refusal = json!({"code": code, "message": "Synthetic refusal", "detail": {"limit": 1}});
        let call = CallError::Module(serde_json::from_value::<ErrorBody>(refusal.clone()).unwrap());
        let expected = Failure::Refused {
            code: code.into(),
            message: "Synthetic refusal".into(),
            detail: Some(json!({"limit": 1})),
        };
        assert_eq!(Failure::from_call(&call), expected);
        let wrapped = json!({"error": refusal, "result": {"computers": null}});
        for scope in [Computers::This, Computers::All] {
            assert_eq!(decode(&wrapped, scope), Err(expected.clone()));
            assert!(matches!(
                decode(&refusal, scope),
                Err(Failure::Unreadable(_))
            ));
        }
    }
}

#[test]
fn quota_fleet_scoped_requires_exactly_one_result_wrapper() {
    let fleet = synthetic_fleet(vec![]);
    for wrong in [&fleet["result"], &json!({"result": fleet})] {
        assert!(matches!(
            decode(wrong, Computers::All),
            Err(Failure::Unreadable(_))
        ));
    }

    let duplicate = br#"{"result":{"windows":[]},"result":{"computers":[{"computer":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":null,"included":true}],"windows":[]}}"#;
    assert!(matches!(history(duplicate), Err(Failure::Unreadable(_))));
    assert!(matches!(
        history_scoped(duplicate, Computers::All),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn quota_fleet_scoped_rejects_duplicate_members_inside_the_result() {
    let duplicate = br#"{"result":{"computers":[{"computer":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":null,"included":true}],"windows":null,"windows":[]}}"#;
    assert!(matches!(
        history_scoped(duplicate, Computers::All),
        Err(Failure::Unreadable(_))
    ));
}
