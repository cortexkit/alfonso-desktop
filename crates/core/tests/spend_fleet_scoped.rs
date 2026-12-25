//! Replay the pinned Spending Tracker exchanges through the scoped spend reader.

use alfonso_core::wire::analytics::Failure;
use alfonso_core::wire::analytics::computers::{Computers, Entry, Reason, Status};
use alfonso_core::wire::analytics::report::{
    Amounts, ComputerReport, Grain, Grouping, IngestFreshness, Range, Request, ScopedReport,
    report, report_scoped,
};
use alfonso_core::wire::{Op, request};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::{ErrorBody, RouteTarget};

const V1: &str = include_str!("../../../fixtures/analytics-fleet-v1/cases.json");
const V1_1: &str = include_str!("../../../fixtures/analytics-fleet-v1.1/cases.json");

fn report_exchanges(recording: &str) -> Vec<(String, Vec<Value>)> {
    let records: Value = serde_json::from_str(recording).unwrap();
    records["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|case| {
            let exchanges = case["exchanges"].as_array().unwrap();
            (exchanges[0]["request"]["method"] == "spend.report")
                .then(|| (case["name"].as_str().unwrap().to_owned(), exchanges.clone()))
        })
        .collect()
}

fn match_request(exchange: &Value) -> (Computers, Grain) {
    let mut expected = exchange["request"].clone();
    let params = expected["params"].as_object_mut().unwrap();
    let computers = match params.get("computers").and_then(Value::as_str) {
        Some("fleet") => Computers::All,
        Some("this") => {
            // Both recorded local requests represent the scope emitted without a field.
            params.remove("computers");
            Computers::This
        }
        None => Computers::This,
        other => panic!("unexpected recorded scope: {other:?}"),
    };
    let grain = match params["grain"].as_str().unwrap() {
        "day" => Grain::Day,
        "range" => Grain::Range,
        other => panic!("unexpected recorded grain: {other}"),
    };
    let mut grouping = params["grouping"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| serde_json::from_value::<Grouping>(group.clone()).unwrap());
    let query = Request::new(grain, params["timezone"].as_str().unwrap())
        .range(Range {
            from_ms: params["from_ms"].as_i64().unwrap(),
            to_ms: params["to_ms"].as_i64().unwrap(),
        })
        .group_by(grouping.next().unwrap(), grouping.next())
        .computers(computers);
    let (target, _, bytes) = request(Op::SpendReport, &query.params());
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "astrocyte".into(),
        }
    );
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
    (computers, grain)
}

fn included_detail<'a>(entry: &'a Entry<ComputerReport>, sent: &Value) -> &'a ComputerReport {
    let Status::Included {
        data_through_ms,
        revision,
        detail,
    } = &entry.status
    else {
        panic!("expected included computer {}", entry.computer);
    };
    assert_eq!(*data_through_ms, sent["data_through_ms"].as_i64());
    assert_eq!(*revision, None);
    assert_eq!(
        detail.totals,
        serde_json::from_value::<Vec<Amounts>>(sent["totals"].clone()).unwrap()
    );
    assert_eq!(
        detail.ingest_freshness,
        serde_json::from_value::<IngestFreshness>(sent["ingest_freshness"].clone()).unwrap()
    );
    detail
}

fn check_coverage(read: &ScopedReport, sent: &Value, excluded: Option<(Reason, Option<i64>)>) {
    let coverage = read.coverage().unwrap();
    let [responder, peer] = coverage.entries() else {
        panic!("expected two recorded computers");
    };
    assert_eq!(coverage.responder(), responder);
    for (entry, sent) in coverage.entries().iter().zip(sent.as_array().unwrap()) {
        assert_eq!(entry.computer, sent["computer"].as_str().unwrap());
        assert_eq!(entry.name.as_deref(), sent["name"].as_str());
    }
    assert_eq!(coverage.partial(), excluded.is_some());
    included_detail(responder, &sent[0]);
    if let Some((reason, away_since_ms)) = excluded {
        assert_eq!(
            peer.status,
            Status::Excluded {
                reason,
                away_since_ms
            }
        );
        assert!(!coverage.includes(&peer.computer));
    } else {
        included_detail(peer, &sent[1]);
    }
}

#[test]
fn spend_fleet_scoped_v1_preserves_recorded_amounts_and_coverage() {
    let cases = report_exchanges(V1);
    assert_eq!(cases.len(), 10); // Nine reports and one whole-request refusal.
    let mut local = Vec::new();
    let mut successes = 0;
    let mut refusals = 0;
    for (name, exchanges) in cases {
        for exchange in exchanges {
            let (scope, grain) = match_request(&exchange);
            let reply = &exchange["reply"];
            let bytes = serde_json::to_vec(reply).unwrap();
            if name == "discovery-refused" {
                assert_eq!(scope, Computers::All);
                let error =
                    CallError::Module(serde_json::from_value::<ErrorBody>(reply.clone()).unwrap());
                assert_eq!(
                    Failure::from_call(&error),
                    Failure::Refused {
                        code: "fleet_unavailable".into(),
                        message: "Fleet reads are unavailable".into(),
                        detail: None,
                    }
                );
                assert!(matches!(
                    report_scoped(&bytes, scope),
                    Err(Failure::Unreadable(_))
                ));
                refusals += 1;
                continue;
            }
            let read = report_scoped(&bytes, scope).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            assert_eq!(read.computers(), scope);
            let sent = &reply["result"];
            if name == "this-is-the-local-reply" {
                assert_eq!(scope, Computers::This);
                assert_eq!(read.coverage(), None);
                local.push(read.clone());
            } else {
                assert_eq!(scope, Computers::All);
                let excluded = match name.as_str() {
                    "peer-offline" => Some((Reason::Offline, Some(172_800_000))),
                    "peer-older-build" => Some((Reason::OlderBuild, None)),
                    _ => None,
                };
                check_coverage(&read, &sent["computers"], excluded);
            }
            let read = read.report();
            assert_eq!(read.rows.len(), sent["rows"].as_array().unwrap().len());
            assert_eq!(read.totals.len(), 1);
            let total = &read.totals[0];
            let usd = total.deduced.as_ref().unwrap();
            let mut shares: Vec<_> = read
                .rows
                .iter()
                .map(|row| row.amounts.deduced.as_ref().unwrap().nanos)
                .collect();
            shares.sort_unstable();
            let expected =
                match name.as_str() {
                    "shared-vault-different-start-times" => {
                        assert_eq!(shares, [187_500_000, 562_500_000]);
                        750_000_000
                    }
                    "fractional-fee-two-days-two-computers" => {
                        if grain == Grain::Range {
                            assert_eq!(shares, [322_581, 322_581]);
                        }
                        645_161
                    }
                    "hand-plan-conflict" => {
                        assert_eq!(total.deduced_conflict_plans, Some(1));
                        assert_eq!(total.deduced_unspread_nanos, Some(1_000_000_000));
                        assert_eq!(shares, [0, 0]);
                        0
                    }
                    "peer-hour-pending" => {
                        assert_eq!(shares, [0, 0]);
                        assert!(read.rows.iter().all(|row| {
                            row.amounts.deduced.as_ref().unwrap().pending_days == 1
                        }));
                        assert_eq!(total.list_value.as_ref().unwrap().not_yet_valued_hours, 1);
                        0
                    }
                    "hand-plan-shadows-vault" => 2_000_000_000,
                    "shared-vault-starts-on-different-days" => 1_750_000_000,
                    "this-is-the-local-reply" | "peer-offline" | "peer-older-build" => 750_000_000,
                    other => panic!("unexpected recorded report case: {other}"),
                };
            assert_eq!(usd.currency, "USD");
            assert_eq!(usd.nanos, expected, "{name}");
            assert_eq!(usd.pending_days, u64::from(name == "peer-hour-pending"));
            successes += 1;
        }
    }
    assert_eq!((successes, refusals), (11, 1));
    assert_eq!(local.len(), 2);
    assert_eq!(local[0], local[1]);
}

#[test]
fn spend_fleet_scoped_v1_1_empty_figures_still_have_partial_coverage() {
    let cases = report_exchanges(V1_1);
    assert_eq!(cases.len(), 5);
    for (name, exchanges) in cases {
        let [exchange] = exchanges.as_slice() else {
            panic!("expected one recorded spend exchange: {name}");
        };
        let (scope, _) = match_request(exchange);
        assert_eq!(scope, Computers::All);
        let reply = &exchange["reply"];
        let read = report_scoped(&serde_json::to_vec(reply).unwrap(), scope).unwrap();
        let reason = match name.as_str() {
            "peer-not-shared" => Reason::NotShared,
            "peer-busy" | "peer-unknown-name" => Reason::Busy,
            "peer-timeout" => Reason::Timeout,
            "peer-undecodable" => Reason::Error,
            other => panic!("unexpected recorded report case: {other}"),
        };
        let sent = &reply["result"]["computers"];
        check_coverage(&read, sent, Some((reason, None)));
        assert!(read.report().totals.is_empty());
        assert!(read.report().rows.is_empty());
        let coverage = read.coverage().unwrap();
        assert!(coverage.partial());
        assert!(
            included_detail(coverage.responder(), &sent[0])
                .totals
                .is_empty()
        );
        assert_eq!(
            coverage.entries()[1].name.is_none(),
            name == "peer-unknown-name"
        );
    }
}

#[test]
fn spend_fleet_scoped_one_recorded_reply_under_legacy_all_and_this() {
    let cases = report_exchanges(V1);
    let bytes = serde_json::to_vec(&cases[0].1[0]["reply"]).unwrap();
    let legacy = report(&bytes).unwrap();
    let all = report_scoped(&bytes, Computers::All).unwrap();
    assert_eq!(all.report(), &legacy);
    assert!(!all.coverage().unwrap().partial());
    assert!(matches!(
        report_scoped(&bytes, Computers::This),
        Err(Failure::Unreadable(_))
    ));
}

// Synthetic report and responder for individual malformed-body checks.
fn empty_result() -> Value {
    json!({
        "rows": [], "totals": [],
        "undated": {"events_report_total": 0, "events_undated": 0, "reasons": {}},
        "ingest_freshness": {"status": "unavailable", "producers": []},
        "rate_staleness": {"as_of_ms": 0, "measurements_total": 0, "priced_measurements": 0}
    })
}

fn responder() -> Value {
    json!({
        "computer": "00000000000000000000000000000000", "name": null, "included": true,
        "totals": [], "ingest_freshness": {"status": "unavailable", "producers": []}
    })
}

fn decode_result(result: Value, computers: Computers) -> Result<ScopedReport, Failure> {
    report_scoped(
        &serde_json::to_vec(&json!({"result": result})).unwrap(),
        computers,
    )
}

#[test]
fn spend_fleet_scoped_all_rejects_missing_or_unusable_coverage() {
    let mut result = empty_result();
    assert!(matches!(
        decode_result(result.clone(), Computers::All),
        Err(Failure::Unreadable(_))
    ));
    for member in [Value::Null, json!({}), json!([])] {
        result["computers"] = member;
        assert!(matches!(
            decode_result(result.clone(), Computers::All),
            Err(Failure::Unreadable(_))
        ));
    }
}

#[test]
fn spend_fleet_scoped_this_distinguishes_absent_coverage_from_null() {
    let mut result = empty_result();
    let read = decode_result(result.clone(), Computers::This).unwrap();
    assert_eq!(read.computers(), Computers::This);
    assert_eq!(read.coverage(), None);
    result["computers"] = Value::Null;
    assert!(matches!(
        decode_result(result, Computers::This),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn spend_fleet_scoped_rejects_malformed_per_computer_figures() {
    let mut result = empty_result();
    for (field, invalid) in [("totals", json!([{}])), ("ingest_freshness", json!({}))] {
        let mut entry = responder();
        entry[field] = invalid;
        result["computers"] = json!([entry]);
        assert!(
            matches!(
                decode_result(result.clone(), Computers::All),
                Err(Failure::Unreadable(_))
            ),
            "{field}"
        );
    }
}

#[test]
fn spend_fleet_scoped_salvages_rows_and_passes_over_new_members() {
    let mut result = empty_result();
    let mut entry = responder();
    entry["future_member"] = json!(17);
    result["computers"] = json!([entry]);
    result["future_member"] = json!("ignored");
    result["rows"] = json!([null, {
        "bucket_start_ms": 0, "bucket_end_ms": 86_400_000, "measurements_total": 1,
        "unpriced_events_by_reason": {}, "unpriced_measurements_by_reason": {},
        "currency": "USD", "total_nanos": 34, "metered_nanos": 34, "cost_sample_n": 1,
        "events_total": 1, "events_priced": 1, "events_unpriced": 0, "zero_measurement_events": 0,
        "tokens": {"input": 7}, "units": []
    }]);
    let read = decode_result(result, Computers::All).unwrap();
    assert_eq!(
        read.coverage().unwrap().responder().computer,
        "00000000000000000000000000000000"
    );
    let [row] = read.report().rows.as_slice() else {
        panic!("expected one readable row")
    };
    assert_eq!(row.amounts.total_nanos, 34);
    assert!(read.report().totals.is_empty());
}

#[test]
fn spend_fleet_scoped_preserves_refusals_before_success_checks() {
    // Synthetic refusals as call errors and as wrapped reply bodies.
    for code in ["fleet_unavailable", "not_permitted", "reply_too_large"] {
        let refusal = json!({"code": code, "message": "refused", "detail": {"limit": 17}});
        let error =
            CallError::Module(serde_json::from_value::<ErrorBody>(refusal.clone()).unwrap());
        let expected = Failure::Refused {
            code: code.into(),
            message: "refused".into(),
            detail: Some(json!({"limit": 17})),
        };
        assert_eq!(Failure::from_call(&error), expected);
        let wrapped = serde_json::to_vec(&json!({"error": refusal})).unwrap();
        assert_eq!(report(&wrapped), Err(expected.clone()));
        assert_eq!(
            report_scoped(&wrapped, Computers::All),
            Err(expected.clone())
        );
        let with_result =
            serde_json::to_vec(&json!({"error": refusal, "result": {"computers": null}})).unwrap();
        assert_eq!(
            report_scoped(&with_result, Computers::This),
            Err(expected.clone())
        );
        assert_eq!(report_scoped(&with_result, Computers::All), Err(expected));
    }
}

#[test]
fn spend_fleet_scoped_requires_exactly_one_success_wrapper() {
    for body in [
        empty_result(),
        json!({"result": {"result": empty_result()}}),
    ] {
        let bytes = serde_json::to_vec(&body).unwrap();
        assert!(matches!(
            report_scoped(&bytes, Computers::This),
            Err(Failure::Unreadable(_))
        ));
    }
}

#[test]
fn spend_fleet_scoped_rejects_repeated_top_level_result_members() {
    // Synthetic literal bytes: a map would discard the first result before decoding.
    let bytes = br#"{"result":null,"result":{
        "computers":[{
            "computer":"00000000000000000000000000000000","name":null,"included":true,
            "totals":[],"ingest_freshness":{"status":"unavailable","producers":[]}
        }],
        "rows":[],"totals":[],
        "undated":{"events_report_total":0,"events_undated":0,"reasons":{}},
        "ingest_freshness":{"status":"unavailable","producers":[]},
        "rate_staleness":{"as_of_ms":0,"measurements_total":0,"priced_measurements":0}
    }}"#;
    let last: Value = serde_json::from_slice(bytes).unwrap();
    assert!(decode_result(last["result"].clone(), Computers::All).is_ok());
    assert!(matches!(
        report_scoped(bytes, Computers::All),
        Err(Failure::Unreadable(_))
    ));
    assert!(matches!(report(bytes), Err(Failure::Unreadable(_))));
}

// Synthetic raw success used to place conflicting members before valid ones.
const RAW_ALL: &str = r#"{"result":{
    "computers":[{
        "computer":"00000000000000000000000000000000","name":null,"included":true,
        "totals":[],"ingest_freshness":{"status":"unavailable","producers":[]}
    }],
    "rows":[],"totals":[],
    "undated":{"events_report_total":0,"events_undated":0,"reasons":{}},
    "ingest_freshness":{"status":"unavailable","producers":[]},
    "rate_staleness":{"as_of_ms":0,"measurements_total":0,"priced_measurements":0}
}}"#;

fn assert_unreadable_raw(body: &str) {
    assert_ne!(body, RAW_ALL);
    let read = report_scoped(body.as_bytes(), Computers::All);
    assert!(matches!(read, Err(Failure::Unreadable(_))), "{read:?}");
}

#[test]
fn spend_fleet_scoped_rejects_raw_duplicate_result_totals_like_legacy() {
    assert!(report(RAW_ALL.as_bytes()).is_ok());
    assert!(report_scoped(RAW_ALL.as_bytes(), Computers::All).is_ok());
    let body = RAW_ALL.replace(
        r#""rows":[],"totals":[]"#,
        r#""rows":[],"totals":[],"totals":[]"#,
    );
    assert!(matches!(
        report(body.as_bytes()),
        Err(Failure::Unreadable(message)) if message.contains("duplicate field `totals`")
    ));
    assert_unreadable_raw(&body);
}

#[test]
fn spend_fleet_scoped_rejects_raw_duplicate_computers_member() {
    assert_unreadable_raw(&RAW_ALL.replace(r#""computers":["#, r#""computers":[],"computers":["#));
}

#[test]
fn spend_fleet_scoped_rejects_raw_duplicate_computer_identity() {
    assert_unreadable_raw(&RAW_ALL.replace(
        r#""computer":"#,
        r#""computer":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","computer":"#,
    ));
}

#[test]
fn spend_fleet_scoped_rejects_raw_conflicting_included_flags() {
    assert_unreadable_raw(
        &RAW_ALL.replace(r#""included":true"#, r#""included":false,"included":true"#),
    );
}

#[test]
fn spend_fleet_scoped_rejects_raw_malformed_error_with_a_valid_result() {
    assert_unreadable_raw(&RAW_ALL.replace(
        r#"{"result":"#,
        r#"{"error":{"code":7,"message":"refused"},"result":"#,
    ));
}

#[test]
fn spend_fleet_scoped_keeps_a_refusal_even_when_result_has_duplicates() {
    let body = RAW_ALL
        .replace(
            r#"{"result":"#,
            r#"{"error":{"code":"not_permitted","message":"refused"},"result":"#,
        )
        .replace(r#""included":true"#, r#""included":false,"included":true"#);
    assert_eq!(
        report_scoped(body.as_bytes(), Computers::All),
        Err(Failure::Refused {
            code: "not_permitted".into(),
            message: "refused".into(),
            detail: None,
        })
    );
    let null_error = RAW_ALL.replace(r#"{"result":"#, r#"{"error":null,"result":"#);
    assert!(report_scoped(null_error.as_bytes(), Computers::All).is_ok());
}
