//! Replay the recorded Runs exchanges through the scoped decoders and listing.

use alfonso_core::wire::analytics::computers::{Computers, Reason, Status as ComputerStatus};
use alfonso_core::wire::runs::v2::{
    Detail, ExecutionId, ExecutionKey, Failure, Filter, ListPage, Listing, PAGE, Query, Range,
    RunHandle, Scope, ScopedDetail, ScopedDetailRequest, ScopedFailure, ScopedListPage,
    ScopedListRequest, ScopedRead,
};
use alfonso_core::wire::{Op, request};
use serde_json::{Value, json};
use subc_protocol::RouteTarget;

const V1: &str = include_str!("../../../fixtures/analytics-fleet-v1/cases.json");
const V1_1: &str = include_str!("../../../fixtures/analytics-fleet-v1.1/cases.json");
const LOCAL_DETAIL: &[u8] = include_bytes!("../../../fixtures/usage-runs-v2/detail-whole.json");
const WALK: &str = "runs-interleaved-two-page-walk-with-tie";
const DROPOUT: &str = "runs-peer-fails-second-page";
const FORWARDED: &str = "runs-forwarded-detail";
const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";

fn exchanges(recording: &str, name: &str) -> Vec<Value> {
    let recording: Value = serde_json::from_str(recording).unwrap();
    recording["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()["exchanges"]
        .as_array()
        .unwrap()
        .clone()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn query() -> Query {
    Query {
        range: Range {
            from_ms: 0,
            to_ms: 3_600_000,
        },
        filter: Filter::default(),
        include_unmanaged: false,
    }
}

fn key(computer: &str, run_id: &str) -> ExecutionKey {
    ExecutionKey {
        computer: computer.into(),
        id: ExecutionId::Run(RunHandle::Broca {
            run_id: run_id.into(),
        }),
    }
}

#[test]
fn scoped_recorded_pages_keep_all_six_keys_in_service_order() {
    let pages = exchanges(V1, WALK);
    assert_eq!(pages.len(), 2);
    let request = ScopedListRequest::new(query(), 3, Computers::All);
    let mut keys = Vec::new();
    for (i, exchange) in pages.iter().enumerate() {
        // Inspect the decoder results independently; the continuation bytes
        // and outbound request match are checked in the request unit tests.
        let page = ScopedListPage::decode(&bytes(&exchange["reply"]), &request).unwrap();
        assert_eq!(page.computers(), Computers::All);
        assert_eq!(page.skipped(), 0);
        assert!(page.retirements().is_empty());
        assert_eq!(page.has_next(), i == 0);
        assert_eq!(page.totals().executions, 6);
        assert_eq!(page.totals().cost[0].nanos, 144);
        let coverage = page.coverage().unwrap();
        assert_eq!(coverage.responder().computer, A);
        assert!(!coverage.partial());
        assert_eq!(coverage.entries()[1].computer, B);
        assert_eq!(coverage.entries()[1].name.as_deref(), Some("Desktop"));
        assert!(matches!(
            coverage.entries()[1].status,
            ComputerStatus::Included {
                revision: Some(6),
                ..
            }
        ));
        keys.extend(page.rows().iter().map(|row| row.key.clone()));
    }
    assert_eq!(
        keys,
        [
            key(A, "local-first"),
            key(B, "peer-first"),
            key(A, "same-start"),
            key(B, "same-start"),
            key(A, "local-last"),
            key(B, "peer-last"),
        ]
    );
}

#[test]
fn scoped_recorded_listing_follows_the_two_fleet_pages_then_starts_this_fresh() {
    let pages = exchanges(V1, WALK);
    let scope = Scope {
        connection: 1,
        query: query(),
    };
    let mut listing = Listing::new_scoped(scope.clone(), Computers::All);
    let mut noted = Vec::new();
    for (i, exchange) in pages.iter().enumerate() {
        let Some(ScopedRead::Page(ticket, page_request)) = listing.next_scoped_read() else {
            panic!("expected recorded page {}", i + 1);
        };
        let params = page_request.params().unwrap();
        let (target, _, body) = request(Op::UsageRunsList, &params);
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "astrocyte".into(),
            }
        );
        let mut expected = exchange["request"].clone();
        expected["params"]["limit"] = json!(PAGE);
        expected["params"]["include_unmanaged"] = json!(false);
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
        if i == 1 {
            assert_eq!(params["after"], pages[0]["reply"]["result"]["next"]);
        }
        let page = ScopedListPage::decode(&bytes(&exchange["reply"]), &page_request).unwrap();
        let totals = page.totals().clone();
        let coverage = page.coverage().cloned();
        assert!(
            listing
                .apply_scoped_page(ticket, Ok(page), &mut |row| noted.push(row.key.clone()))
                .changed
        );
        assert_eq!(listing.totals(), Some(&totals));
        assert_eq!((totals.executions, totals.cost[0].nanos), (6, 144));
        assert_eq!(listing.coverage(), coverage.as_ref());
        assert_eq!(listing.scope(), &scope);
        if i == 0 {
            assert_eq!(listing.next_scoped_read(), None);
            listing.in_sight(0..listing.len());
        }
    }
    let expected = [
        key(A, "local-first"),
        key(B, "peer-first"),
        key(A, "same-start"),
        key(B, "same-start"),
        key(A, "local-last"),
        key(B, "peer-last"),
    ];
    assert_eq!(noted, expected);
    assert_eq!(
        listing
            .rows()
            .map(|row| row.key.clone())
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(listing.next_scoped_read(), None);

    listing.visit(scope.clone());
    assert_eq!(listing.scope(), &scope);
    assert_eq!(listing.computers(), Computers::This);
    assert!(listing.is_empty());
    assert!(listing.totals().is_none());
    assert!(listing.coverage().is_none());
    let Some(ScopedRead::Page(_, local)) = listing.next_scoped_read() else {
        panic!("a new This visit must start at the first page");
    };
    let params = local.params().unwrap();
    assert!(params.get("computers").is_none());
    assert!(params.get("after").is_none());
    assert_eq!(listing.next_scoped_read(), None);
}

#[test]
fn scoped_recorded_dropout_page_keeps_the_survivors_totals_and_busy_peer() {
    let exchanges = exchanges(V1_1, DROPOUT);
    assert_eq!(exchanges.len(), 2);
    let request = ScopedListRequest::new(query(), 2, Computers::All);
    let first = ScopedListPage::decode(&bytes(&exchanges[0]["reply"]), &request).unwrap();
    let last = ScopedListPage::decode(&bytes(&exchanges[1]["reply"]), &request).unwrap();
    assert_eq!(
        first
            .rows()
            .iter()
            .map(|row| row.key.clone())
            .collect::<Vec<_>>(),
        [key(A, "local-first"), key(B, "peer-first")]
    );
    assert!(first.has_next());
    assert_eq!(first.skipped(), 0);
    assert_eq!(
        (first.totals().executions, first.totals().cost[0].nanos),
        (4, 96)
    );
    assert!(!first.coverage().unwrap().partial());
    assert_eq!(last.rows().len(), 1);
    assert_eq!(last.rows()[0].key, key(A, "local-last"));
    assert!(!last.has_next());
    assert_eq!(last.skipped(), 0);
    assert_eq!(
        (last.totals().executions, last.totals().cost[0].nanos),
        (2, 38)
    );
    let coverage = last.coverage().unwrap();
    assert!(coverage.partial());
    assert_eq!(coverage.responder().computer, A);
    let peer = &coverage.entries()[1];
    assert_eq!(peer.computer, B);
    assert_eq!(peer.name.as_deref(), Some("Desktop"));
    assert_eq!(
        peer.status,
        ComputerStatus::Excluded {
            reason: Reason::Busy,
            away_since_ms: None
        }
    );
}

#[test]
fn scoped_recorded_dropout_walk_evicts_the_peer_and_keeps_the_survivors() {
    let pages = exchanges(V1_1, DROPOUT);
    let mut listing = Listing::new_scoped(
        Scope {
            connection: 1,
            query: query(),
        },
        Computers::All,
    );
    let mut peer_name = None;
    for (i, exchange) in pages.iter().enumerate() {
        let Some(ScopedRead::Page(ticket, page_request)) = listing.next_scoped_read() else {
            panic!("expected recorded dropout page {}", i + 1);
        };
        let params = page_request.params().unwrap();
        let (target, _, body) = request(Op::UsageRunsList, &params);
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "astrocyte".into(),
            }
        );
        let mut expected = exchange["request"].clone();
        expected["params"]["limit"] = json!(PAGE);
        expected["params"]["include_unmanaged"] = json!(false);
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
        if i == 1 {
            assert_eq!(params["after"], pages[0]["reply"]["result"]["next"]);
        }

        let page = ScopedListPage::decode(&bytes(&exchange["reply"]), &page_request).unwrap();
        let totals = page.totals().clone();
        let coverage = page.coverage().unwrap().clone();
        assert!(
            listing
                .apply_scoped_page(ticket, Ok(page), &mut |_| {})
                .changed
        );
        assert_eq!(listing.totals(), Some(&totals));
        assert_eq!(listing.coverage(), Some(&coverage));
        if i == 0 {
            assert!(listing.row(&key(B, "peer-first")).is_some());
            peer_name.clone_from(&coverage.entries()[1].name);
            listing.in_sight(0..listing.len());
        }
    }
    assert_eq!(
        listing
            .rows()
            .map(|row| row.key.clone())
            .collect::<Vec<_>>(),
        [key(A, "local-first"), key(A, "local-last")]
    );
    let totals = listing.totals().unwrap();
    assert_eq!((totals.executions, totals.cost[0].nanos), (2, 38));
    let coverage = listing.coverage().unwrap();
    assert!(coverage.partial());
    let peer = &coverage.entries()[1];
    assert_eq!(
        (&*peer.computer, peer.name.as_deref()),
        (B, Some("Desktop"))
    );
    assert_eq!(peer.name, peer_name);
    assert_eq!(
        peer.status,
        ComputerStatus::Excluded {
            reason: Reason::Busy,
            away_since_ms: None
        }
    );
    assert!(listing.next_scoped_read().is_none());
    assert!(listing.failure().is_none());
    assert!(!listing.incomplete());
}

#[test]
fn scoped_recorded_detail_is_for_exactly_the_key_requested() {
    let exchanges = exchanges(V1, FORWARDED);
    assert_eq!(exchanges.len(), 1);
    let body = bytes(&exchanges[0]["reply"]);
    let request = ScopedDetailRequest::new(key(B, "same-start"), None, PAGE, Computers::All);
    let mut expected = exchanges[0]["request"]["params"].clone();
    expected["limit"] = json!(PAGE);
    assert_eq!(request.params().unwrap(), expected);
    let detail = ScopedDetail::decode(&body, &request).unwrap();
    assert_eq!(detail.row().key, key(B, "same-start"));
    assert_eq!(detail.items().len(), 1);
    assert_eq!(detail.skipped(), 0);
    assert!(detail.all_items_read());
    assert!(detail.next_request(PAGE).is_none());
    assert!(detail.coverage().unwrap().includes(B));

    let other = ScopedDetailRequest::new(key(A, "same-start"), None, PAGE, Computers::All);
    assert!(
        matches!(ScopedDetail::decode(&body, &other), Err(Failure::Unreadable(message)) if message.contains("another execution"))
    );
}

#[test]
fn scoped_recorded_this_detail_has_no_coverage() {
    let frame: Value = serde_json::from_slice(LOCAL_DETAIL).unwrap();
    let key: ExecutionKey = serde_json::from_value(frame["result"]["row"]["key"].clone()).unwrap();
    let request = ScopedDetailRequest::new(key.clone(), None, PAGE, Computers::This);
    let detail = ScopedDetail::decode(LOCAL_DETAIL, &request).unwrap();
    assert_eq!(detail.row().key, key);
    assert_eq!(detail.items().len(), 2);
    assert_eq!(detail.skipped(), 0);
    assert!(detail.all_items_read());
    assert_eq!(detail.coverage(), None);
}

#[test]
fn scoped_synthetic_all_detail_continues_with_the_same_key_range_and_scope() {
    let key = key(A, "synthetic-detail");
    let mut frame = exchanges(V1, FORWARDED)[0]["reply"].clone();
    frame["result"]["row"]["key"] = json!(key);
    frame["result"]["next"] = json!("synthetic-opaque-token");
    let request = ScopedDetailRequest::new(key.clone(), Some(query().range), PAGE, Computers::All);
    let detail = ScopedDetail::decode(&bytes(&frame), &request).unwrap();
    assert_eq!(detail.row().key, key);
    assert!(detail.coverage().unwrap().includes(A));
    assert!(!detail.all_items_read());
    let next = detail.next_request(5).unwrap().params().unwrap();
    assert_eq!(
        next,
        json!({
            "v": 2, "key": key, "limit": 5, "from_ms": 0, "to_ms": 3_600_000,
            "computers": "fleet", "after": "synthetic-opaque-token"
        })
    );
}

fn assert_unreadable_list(frame: &Value, scope: Computers) {
    let request = ScopedListRequest::new(query(), PAGE, scope);
    assert!(matches!(
        ScopedListPage::decode(&bytes(frame), &request),
        Err(ScopedFailure::Failure(Failure::Unreadable(_)))
    ));
}

#[test]
fn scoped_fleet_bytes_are_accepted_by_all_and_legacy_but_not_this() {
    let frame = &exchanges(V1, WALK)[0]["reply"];
    let body = bytes(frame);
    assert!(ListPage::decode(&body, &query()).is_ok());
    let all = ScopedListRequest::new(query(), PAGE, Computers::All);
    assert!(ScopedListPage::decode(&body, &all).is_ok());
    assert_unreadable_list(frame, Computers::This);

    let frame = &exchanges(V1, FORWARDED)[0]["reply"];
    let body = bytes(frame);
    let key = key(B, "same-start");
    assert!(Detail::decode(&body, &key, None).is_ok());
    let all = ScopedDetailRequest::new(key.clone(), None, PAGE, Computers::All);
    assert!(ScopedDetail::decode(&body, &all).is_ok());
    let local = ScopedDetailRequest::new(key, None, PAGE, Computers::This);
    assert!(matches!(
        ScopedDetail::decode(&body, &local),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn scoped_synthetic_list_and_detail_reject_unusable_coverage() {
    let mut list = exchanges(V1, WALK)[0]["reply"].clone();
    let mut detail = exchanges(V1, FORWARDED)[0]["reply"].clone();
    let this = ScopedDetailRequest::new(key(B, "same-start"), None, PAGE, Computers::This);
    let all = ScopedDetailRequest::new(key(B, "same-start"), None, PAGE, Computers::All);
    for member in [None, Some(Value::Null), Some(json!({})), Some(json!([]))] {
        for frame in [&mut list, &mut detail] {
            let result = frame["result"].as_object_mut().unwrap();
            if let Some(value) = &member {
                result.insert("computers".into(), value.clone());
            } else {
                result.remove("computers");
            }
        }
        assert_unreadable_list(&list, Computers::All);
        assert!(matches!(
            ScopedDetail::decode(&bytes(&detail), &all),
            Err(Failure::Unreadable(_))
        ));
        if member.is_some() {
            assert_unreadable_list(&list, Computers::This);
            assert!(matches!(
                ScopedDetail::decode(&bytes(&detail), &this),
                Err(Failure::Unreadable(_))
            ));
        } else {
            let local = ScopedListRequest::new(query(), PAGE, Computers::This);
            assert!(
                ScopedListPage::decode(&bytes(&list), &local)
                    .unwrap()
                    .coverage()
                    .is_none()
            );
        }
    }
}

fn synthetic_single_row() -> Value {
    let mut frame = exchanges(V1, WALK)[0]["reply"].clone();
    let result = &mut frame["result"];
    result["rows"].as_array_mut().unwrap().truncate(1);
    result["computers"][1] =
        json!({"computer": B, "name": null, "included": false, "reason": "busy"});
    frame
}

#[test]
fn scoped_synthetic_list_checks_every_readable_row_and_retirement_key() {
    for outsider in [B, C] {
        let frame = synthetic_single_row();
        let mut row = frame.clone();
        row["result"]["rows"][0]["key"]["computer"] = json!(outsider);
        assert_unreadable_list(&row, Computers::All);

        let mut replaces = frame.clone();
        replaces["result"]["rows"][0]["replaces"] = json!([key(outsider, "prior")]);
        assert_unreadable_list(&replaces, Computers::All);

        for (from, to) in [(outsider, A), (A, outsider)] {
            let mut retirement = frame.clone();
            retirement["result"]["retired"] = json!([{
                "key": key(from, "prior"), "replaced_by": key(to, "replacement")
            }]);
            assert_unreadable_list(&retirement, Computers::All);
        }
    }
}

#[test]
fn scoped_synthetic_list_salvages_unreadable_rows_and_retirements() {
    let mut frame = synthetic_single_row();
    frame["result"]["rows"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"key": key(B, "unreadable")}));
    frame["result"]["retired"] =
        json!([null, {"key": key(A, "prior"), "replaced_by": key(A, "local-first")}]);
    let request = ScopedListRequest::new(query(), PAGE, Computers::All);
    let page = ScopedListPage::decode(&bytes(&frame), &request).unwrap();
    assert_eq!(page.skipped(), 2);
    assert_eq!(page.rows().len(), 1);
    assert_eq!(page.rows()[0].key, key(A, "local-first"));
    assert_eq!(page.retirements().len(), 1);
    assert_eq!(page.retirements()[0].key, key(A, "prior"));
}

#[test]
fn scoped_synthetic_detail_requires_an_included_target_even_when_the_key_matches() {
    let mut frame = exchanges(V1, FORWARDED)[0]["reply"].clone();
    let request = ScopedDetailRequest::new(key(B, "same-start"), None, PAGE, Computers::All);
    frame["result"]["computers"][1] =
        json!({"computer": B, "name": null, "included": false, "reason": "busy"});
    assert!(matches!(
        ScopedDetail::decode(&bytes(&frame), &request),
        Err(Failure::Unreadable(_))
    ));
    frame["result"]["computers"].as_array_mut().unwrap().pop();
    assert!(matches!(
        ScopedDetail::decode(&bytes(&frame), &request),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn scoped_synthetic_bodies_keep_the_version_and_result_map_rules() {
    let mut frame = synthetic_single_row();
    frame["result"]["v"] = json!(1);
    assert_unreadable_list(&frame, Computers::All);
    assert_unreadable_list(
        &json!({"code": "fleet_unavailable", "message": "refused"}),
        Computers::All,
    );
    assert_unreadable_list(
        &json!({"error": {"code": "fleet_unavailable", "message": "refused"}}),
        Computers::All,
    );

    let result = serde_json::to_string(&synthetic_single_row()["result"]).unwrap();
    let duplicate = format!(
        r#"{{"result":{{"v":1,"computers":null,"unknown":3,{}}}}}"#,
        &result[1..result.len() - 1]
    );
    // The original reader keeps the last value in a map. That behavior
    // must not decide which computer supplied a scoped result.
    let legacy = ListPage::decode(duplicate.as_bytes(), &query()).unwrap();
    assert_eq!(legacy.revision, 6);
    let request = ScopedListRequest::new(query(), PAGE, Computers::All);
    assert!(matches!(
        ScopedListPage::decode(duplicate.as_bytes(), &request),
        Err(ScopedFailure::Failure(Failure::Unreadable(_)))
    ));
}

#[test]
fn scoped_runs_reject_contradictory_members_even_when_the_last_value_looks_valid() {
    let list = ScopedListRequest::new(query(), PAGE, Computers::All);
    let detail = ScopedDetailRequest::new(key(B, "same-start"), None, PAGE, Computers::All);
    let mut accepted = Vec::new();
    for (name, frame) in [
        ("list", synthetic_single_row()),
        ("detail", exchanges(V1, FORWARDED)[0]["reply"].clone()),
    ] {
        let body = serde_json::to_string(&frame).unwrap();
        for (member, wrong) in [
            ("result", "null"),
            ("computers", "[]"),
            ("included", "false"),
            ("computer", "null"),
        ] {
            let key = format!("\"{member}\":");
            let repeated = body.replacen(&key, &format!("{key}{wrong},{key}"), 1);
            assert_ne!(body, repeated);
            assert_eq!(serde_json::from_str::<Value>(&repeated).unwrap(), frame);
            let unreadable = if name == "list" {
                matches!(
                    ScopedListPage::decode(repeated.as_bytes(), &list),
                    Err(ScopedFailure::Failure(Failure::Unreadable(_)))
                )
            } else {
                matches!(
                    ScopedDetail::decode(repeated.as_bytes(), &detail),
                    Err(Failure::Unreadable(_))
                )
            };
            if !unreadable {
                accepted.push((name, member));
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "conflicting records not rejected: {accepted:?}"
    );
}
