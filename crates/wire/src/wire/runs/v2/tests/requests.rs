//! Requests are checked before they go: each guard here stands for a
//! refusal the contract names. The bad inputs are built only in tests.

use super::super::request::ScopedCursor;
use super::*;
use crate::wire::analytics::computers::Computers;
use subc_protocol::RouteTarget;

/// The work filter the recordings use: Mason, or Sidekick's gather task.
fn work_filter() -> Filter {
    Filter {
        work: vec![
            Work {
                workload: "mason".into(),
                task: None,
            },
            Work {
                workload: "sidekick".into(),
                task: Some("prefrontal.sidekick.gather".into()),
            },
        ],
        ..Filter::default()
    }
}

/// The runner filter the recordings use: Model Runner, or Pi under Thalamus.
fn runner_filter() -> Filter {
    Filter {
        runner: vec![
            RunnerChoice {
                runner: RunnerKind::Broca,
                harness: None,
            },
            RunnerChoice {
                runner: RunnerKind::Thalamus,
                harness: Some("pi".into()),
            },
        ],
        ..Filter::default()
    }
}

fn first_page(query: Query) -> ListRequest {
    ListRequest {
        query,
        limit: PAGE,
        after: None,
    }
}

fn detail(key: ExecutionKey) -> DetailRequest {
    DetailRequest {
        key,
        range: None,
        limit: PAGE,
        after: None,
    }
}

#[test]
fn the_recorded_requests_are_the_ones_sent() {
    // The list with neither filter nor unmanaged usage, and with both.
    assert_eq!(
        first_page(query()).params().unwrap(),
        json!({"v": 2, "from_ms": 0, "to_ms": 250, "limit": 50, "include_unmanaged": false})
    );
    let mut work = query();
    work.filter = work_filter();
    work.include_unmanaged = true;
    assert_eq!(
        first_page(work).params().unwrap(),
        json!({
            "v": 2, "from_ms": 0, "to_ms": 250, "limit": 50, "include_unmanaged": true,
            "where": {"work": [
                {"workload": "mason"},
                {"workload": "sidekick", "task": "prefrontal.sidekick.gather"},
            ]},
        })
    );

    // The two refreshes that found rows leaving their queries.
    let mut running = query();
    running.filter = work_filter();
    running.filter.status = vec![Status::Running];
    let rows = RowsRequest {
        query: running,
        keys: vec![gather(), mason()],
    }
    .params()
    .unwrap();
    assert_eq!(rows["where"]["status"], json!(["running"]));
    assert_eq!(
        rows["where"]["work"][1]["task"],
        "prefrontal.sidekick.gather"
    );
    assert_eq!(rows.get("limit"), None);
    let mut owned = query();
    owned.filter = runner_filter();
    owned.filter.alfonso = vec![None, Some("sample-head".into())];
    let rows = RowsRequest {
        query: owned,
        keys: vec![mason(), pi_turn()],
    }
    .params()
    .unwrap();
    assert_eq!(
        rows["where"],
        json!({
            "runner": [{"runner": "broca"}, {"runner": "thalamus", "harness": "pi"}],
            "alfonso": [null, "sample-head"],
        })
    );

    // Both detail reads of Mason's job.
    assert_eq!(
        detail(mason()).params().unwrap(),
        json!({
            "v": 2, "limit": 50,
            "key": {"computer": COMPUTER, "kind": "job", "id": {"job_kind": "worker", "id": "bg_mason_sample"}},
        })
    );
    let mut ranged = detail(mason());
    ranged.range = Some(Range {
        from_ms: 112,
        to_ms: 125,
    });
    let params = ranged.params().unwrap();
    assert_eq!(
        (params["from_ms"].clone(), params["to_ms"].clone()),
        (json!(112), json!(125))
    );
}

#[test]
fn every_status_choice_is_one_the_service_takes() {
    let mut query = query();
    query.filter.status = vec![
        Status::Running,
        Status::Unknown,
        Status::Succeeded,
        Status::Failed,
        Status::Stopped,
        Status::CompletedUnclassified,
    ];
    assert_eq!(
        first_page(query).params().unwrap()["where"]["status"],
        json!([
            "running",
            "unknown",
            "succeeded",
            "failed",
            "stopped",
            "completed_unclassified"
        ])
    );
}

#[test]
fn a_key_goes_back_exactly_as_it_came() {
    let raw: Value = serde_json::from_slice(sample!("list-first-page")).unwrap();
    let page = list(sample!("list-first-page"));
    // The late-start refresh sends the first page's two keys.
    let rows = RowsRequest {
        query: query(),
        keys: keys(&page.rows),
    }
    .params()
    .unwrap();
    let sent: Vec<&Value> = raw["result"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["key"])
        .collect();
    assert_eq!(rows["keys"], json!(sent));
    let raw: Value = serde_json::from_slice(sample!("list-with-unmanaged")).unwrap();
    for (row, key) in raw["result"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .zip(keys(&list(sample!("list-with-unmanaged")).rows))
    {
        assert_eq!(json!(key), row["key"]);
    }
}

#[test]
fn a_rows_read_names_one_to_two_hundred_keys() {
    let request = |count: usize| RowsRequest {
        query: query(),
        keys: vec![mason(); count],
    };
    assert_eq!(request(0).params(), Err(RequestError::NoKeys));
    assert!(request(1).params().is_ok());
    assert_eq!(
        request(MAX_BATCH).params().unwrap()["keys"]
            .as_array()
            .unwrap()
            .len(),
        200
    );
    // The recorded refusal repeated one key 201 times.
    assert_eq!(
        request(MAX_BATCH + 1).params(),
        Err(RequestError::TooManyKeys(201))
    );
}

#[test]
fn a_key_with_an_empty_member_is_never_sent() {
    let empty = [
        broca(""),
        thalamus(""),
        job(JobKind::Seat, ""),
        ExecutionKey {
            computer: String::new(),
            ..mason()
        },
    ];
    for key in empty {
        let rows = RowsRequest {
            query: query(),
            keys: vec![mason(), key.clone()],
        };
        assert_eq!(rows.params(), Err(RequestError::EmptyKeyMember), "{key:?}");
        assert_eq!(
            detail(key.clone()).params(),
            Err(RequestError::EmptyKeyMember),
            "{key:?}"
        );
    }
}

#[test]
fn a_page_asks_for_one_to_two_hundred_and_fifty_by_default() {
    assert_eq!(PAGE, 50);
    for limit in [1, PAGE, 200] {
        let mut list = first_page(query());
        list.limit = limit;
        assert_eq!(list.params().unwrap()["limit"], limit);
        let mut detail = detail(mason());
        detail.limit = limit;
        assert_eq!(detail.params().unwrap()["limit"], limit);
    }
    for limit in [0, 201, u32::MAX] {
        let mut list = first_page(query());
        list.limit = limit;
        assert_eq!(list.params(), Err(RequestError::Limit(limit)));
        let mut detail = detail(mason());
        detail.limit = limit;
        assert_eq!(detail.params(), Err(RequestError::Limit(limit)));
    }
}

#[test]
fn a_range_is_never_longer_than_thirty_one_days_of_twenty_four_hours() {
    assert_eq!(MAX_SPAN_MS, 2_678_400_000);
    let with_range = |from_ms: i64, to_ms: i64| {
        let mut query = query();
        query.range = Range { from_ms, to_ms };
        query
    };
    let longest = with_range(1_000, 1_000 + MAX_SPAN_MS);
    assert!(first_page(longest.clone()).params().is_ok());
    // The recorded refusal spanned 31 days and one millisecond.
    let cases = [
        (with_range(0, MAX_SPAN_MS + 1), RequestError::RangeTooLong),
        (with_range(i64::MIN, i64::MAX), RequestError::RangeTooLong),
        (with_range(250, 250), RequestError::EmptyRange),
        (with_range(250, 0), RequestError::EmptyRange),
    ];
    for (query, expected) in cases {
        assert_eq!(first_page(query.clone()).params(), Err(expected.clone()));
        let rows = RowsRequest {
            query: query.clone(),
            keys: vec![mason()],
        };
        assert_eq!(rows.params(), Err(expected.clone()));
        let mut ranged = detail(mason());
        ranged.range = Some(query.range);
        assert_eq!(ranged.params(), Err(expected));
    }
}

#[test]
fn a_list_cursor_only_continues_its_own_query() {
    let page = list(sample!("list-first-page"));
    let cursor = page.next.clone().unwrap();
    let continued = |query: Query| ListRequest {
        query,
        limit: PAGE,
        after: Some(cursor.clone()),
    };
    assert!(continued(query()).params().is_ok());

    // The recorded refusal reused a cursor after unmanaged usage was turned on.
    let mut unmanaged = query();
    unmanaged.include_unmanaged = true;
    let mut later = query();
    later.range.to_ms = 251;
    let mut filtered = query();
    filtered.filter.status = vec![Status::Running];
    for changed in [unmanaged, later, filtered] {
        assert_eq!(
            continued(changed).params(),
            Err(RequestError::CursorMismatch)
        );
    }
}

#[test]
fn a_detail_reply_must_name_the_requested_execution_before_its_cursor_can_be_used() {
    let body = edited(sample!("detail-whole"), |frame| {
        frame["result"]["next"] = json!("page-two");
    });
    assert!(
        Detail::decode(&body, &mason(), None)
            .unwrap()
            .next
            .is_some()
    );
    let other_computer = ExecutionKey {
        computer: "00000000000000000000000000000002".into(),
        ..mason()
    };
    for wrong in [other_computer, gather()] {
        assert!(
            matches!(
                Detail::decode(&body, &wrong, None),
                Err(Failure::Unreadable(_))
            ),
            "accepted a different execution's row and continuation"
        );
    }
}

#[test]
fn a_detail_cursor_only_continues_its_own_key_and_range() {
    let range = Range {
        from_ms: 112,
        to_ms: 125,
    };
    let body = edited(sample!("detail-range"), |frame| {
        frame["result"]["next"] = json!("opaque-items-cursor");
    });
    let cursor = Detail::decode(&body, &mason(), Some(range))
        .unwrap()
        .next
        .unwrap();
    let continued = |key: ExecutionKey, range: Option<Range>| DetailRequest {
        key,
        range,
        limit: PAGE,
        after: Some(cursor.clone()),
    };
    let params = continued(mason(), Some(range)).params().unwrap();
    assert_eq!(params["after"], "opaque-items-cursor");
    for (key, range) in [
        (gather(), Some(range)),
        (mason(), None),
        (
            mason(),
            Some(Range {
                from_ms: 112,
                to_ms: 126,
            }),
        ),
    ] {
        assert_eq!(
            continued(key, range).params(),
            Err(RequestError::CursorMismatch)
        );
    }
}

#[test]
fn an_empty_page_cursor_is_not_read() {
    let body = edited(sample!("list-first-page"), |frame| {
        frame["result"]["next"] = json!("");
    });
    assert!(matches!(
        ListPage::decode(&body, &query()),
        Err(Failure::Unreadable(_))
    ));
    let body = edited(sample!("detail-whole"), |frame| {
        frame["result"]["next"] = json!("");
    });
    assert!(matches!(
        Detail::decode(&body, &mason(), None),
        Err(Failure::Unreadable(_))
    ));
}

fn scoped_wire_request((op, params): (Op, Value)) -> Value {
    let (target, _, body) = crate::wire::request(op, &params);
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "astrocyte".into()
        }
    );
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn scoped_senders_keep_the_local_target_and_each_methods_params() {
    // Synthetic requests exercise both scopes with non-default filters and range.
    let mut query = query();
    query.filter.status = vec![Status::Failed];
    query.include_unmanaged = true;
    let key = broca("synthetic-run");
    for computers in [Computers::This, Computers::All] {
        let list = ScopedListRequest::new(query.clone(), 20, computers);
        let detail = ScopedDetailRequest::new(key.clone(), Some(query.range), 20, computers);
        let mut expected_list = json!({
            "v": 2, "from_ms": 0, "to_ms": 250, "limit": 20,
            "where": {"status": ["failed"]}, "include_unmanaged": true
        });
        let mut expected_detail = json!({
            "v": 2, "from_ms": 0, "to_ms": 250, "limit": 20,
            "key": {"computer": COMPUTER, "kind": "run", "id": {"runner": "broca", "run_id": "synthetic-run"}}
        });
        if computers == Computers::All {
            expected_list["computers"] = json!("fleet");
            expected_detail["computers"] = json!("fleet");
        }
        assert_eq!(
            scoped_wire_request(prepare_list_scoped(&list).unwrap()),
            json!({"method": "usage.runs.list", "params": expected_list}),
        );
        assert_eq!(
            scoped_wire_request(prepare_detail_scoped(&detail).unwrap()),
            json!({"method": "usage.runs.detail", "params": expected_detail}),
        );
    }
}

#[test]
fn scoped_all_detail_requires_a_computer_id_but_accepts_all_zeroes() {
    // Synthetic keys check that only All imposes the fixed-width ID format.
    let request = |computer: &str, scope| {
        ScopedDetailRequest::new(
            ExecutionKey {
                computer: computer.into(),
                ..broca("synthetic-run")
            },
            None,
            PAGE,
            scope,
        )
    };
    for id in ["0", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"] {
        assert!(matches!(
            prepare_detail_scoped(&request(id, Computers::All)),
            Err(RequestError::InvalidComputer)
        ));
        assert!(prepare_detail_scoped(&request(id, Computers::This)).is_ok());
    }
    let zero = "00000000000000000000000000000000";
    let wire = scoped_wire_request(prepare_detail_scoped(&request(zero, Computers::All)).unwrap());
    assert_eq!(wire["params"]["key"]["computer"], zero);
    assert_eq!(wire["params"]["computers"], "fleet");
}

#[test]
fn scoped_list_continuations_keep_their_scope_and_whole_query() {
    // Synthetic continuation to exercise each mismatch independently.
    let mut next = ScopedListRequest::new(query(), PAGE, Computers::All);
    next.after = Some(ScopedCursor {
        cursor: ListCursor {
            token: "synthetic-cursor".into(),
            query: query(),
        },
        computers: Computers::All,
    });
    assert_eq!(next.params().unwrap()["after"], "synthetic-cursor");
    assert_eq!(next.params().unwrap()["computers"], "fleet");
    let edits: [fn(&mut ScopedListRequest); 4] = [
        |r| r.computers = Computers::This,
        |r| r.query.range.to_ms += 1,
        |r| r.query.filter.status.push(Status::Running),
        |r| r.query.include_unmanaged = true,
    ];
    for edit in edits {
        let mut changed = next.clone();
        edit(&mut changed);
        assert_eq!(changed.params(), Err(RequestError::CursorMismatch));
    }
}

#[test]
fn scoped_detail_continuations_keep_their_scope_key_and_range() {
    // Synthetic continuation of a run with a range.
    let key = broca("synthetic-run");
    let range = Some(query().range);
    let mut next = ScopedDetailRequest::new(key.clone(), range, PAGE, Computers::All);
    next.after = Some(ScopedCursor {
        cursor: DetailCursor {
            token: "synthetic-cursor".into(),
            key,
            range,
        },
        computers: Computers::All,
    });
    assert_eq!(next.params().unwrap()["after"], "synthetic-cursor");
    let edits: [fn(&mut ScopedDetailRequest); 4] = [
        |r| r.computers = Computers::This,
        |r| r.key.computer = "00000000000000000000000000000000".into(),
        |r| r.key.id = broca("other-run").id,
        |r| r.range = None,
    ];
    for edit in edits {
        let mut changed = next.clone();
        edit(&mut changed);
        assert_eq!(changed.params(), Err(RequestError::CursorMismatch));
    }
}

#[test]
fn scoped_recorded_list_requests_reuse_the_exact_cursor() {
    for (recording, name, limit) in [
        (
            include_str!("../../../../../../../fixtures/analytics-fleet-v1/cases.json"),
            "runs-interleaved-two-page-walk-with-tie",
            3,
        ),
        (
            include_str!("../../../../../../../fixtures/analytics-fleet-v1.1/cases.json"),
            "runs-peer-fails-second-page",
            2,
        ),
    ] {
        let recording: Value = serde_json::from_str(recording).unwrap();
        let case = recording["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap();
        let exchanges = case["exchanges"].as_array().unwrap();
        assert_eq!(exchanges.len(), 2);
        let mut query = query();
        query.range.to_ms = 3_600_000;
        let mut request = ScopedListRequest::new(query, limit, Computers::All);
        for exchange in exchanges {
            let mut expected = exchange["request"].clone();
            expected["params"]["include_unmanaged"] = json!(false);
            assert_eq!(
                scoped_wire_request(prepare_list_scoped(&request).unwrap()),
                expected
            );
            let page =
                ScopedListPage::decode(&serde_json::to_vec(&exchange["reply"]).unwrap(), &request)
                    .unwrap();
            request.after = page.next;
        }
        assert!(request.after.is_none());
    }
}

#[test]
fn scoped_unsorted_peers_are_inconsistent_only_on_a_list_continuation() {
    // Synthetic fleet with valid peers deliberately listed in reverse ID order.
    let list_member = |computer, revision| {
        json!({
            "computer": computer, "name": null, "included": true, "revision": revision
        })
    };
    let computers = json!([
        list_member(COMPUTER, 1),
        list_member("cccccccccccccccccccccccccccccccc", 1),
        list_member("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 1),
    ]);
    let body = edited(sample!("list-first-page"), |frame| {
        frame["result"]["computers"] = computers
    });
    let mut request = ScopedListRequest::new(query(), PAGE, Computers::All);
    assert!(matches!(
        ScopedListPage::decode(&body, &request),
        Err(ScopedFailure::Failure(Failure::Unreadable(_)))
    ));
    request.after = Some(ScopedCursor {
        cursor: ListCursor {
            token: "synthetic-cursor".into(),
            query: query(),
        },
        computers: Computers::All,
    });
    assert_eq!(
        ScopedListPage::decode(&body, &request),
        Err(ScopedFailure::Inconsistent)
    );
}
