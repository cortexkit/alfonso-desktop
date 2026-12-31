//! The list model over recorded and constructed replies: walks, rechecks,
//! retirements, departures, stale replies and the stop policy. Each reply
//! is handed to the model the way the live source will: decoded for the
//! request that asked it, then applied with its ticket.

use super::*;
use crate::wire::analytics::computers::{Computers, Reason, Status as ComputerStatus};
use crate::wire::runs::v2::listing::order;

fn scope() -> Scope {
    Scope {
        connection: 7,
        query: query(),
    }
}

#[test]
fn shared_credit_records_replace_the_billed_total_and_its_warnings_together() {
    let prior_params = |ask: &ScopedListRequest| {
        ListRequest {
            query: ask.query.clone(),
            limit: ask.limit,
            after: ask.after.as_ref().map(|after| after.cursor.clone()),
        }
        .params()
        .unwrap()
    };
    for (name, disputed) in [("disputed-runs", true), ("paged-runs", false)] {
        let body: Value = serde_json::from_slice(
            &std::fs::read(format!(
                "{}/../../fixtures/shared-credit-history-v1/{name}.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        )
        .unwrap();
        let pages = body["pages"].as_array().unwrap();
        assert_eq!(pages.len(), 2);
        let mut scope = scope();
        scope.query.range = Range {
            from_ms: 1_736_942_400_000,
            to_ms: 1_736_942_400_010,
        };
        let mut listing = Listing::new_with_credit_history(scope.clone(), Computers::All, true);
        let mut legacy = Listing::new_scoped(scope.clone(), Computers::All);
        let mut local = Listing::new_with_credit_history(scope, Computers::This, true);
        for (index, page) in pages.iter().enumerate() {
            let mut read = scoped_page_read(&mut listing);
            let mut legacy_read = scoped_page_read(&mut legacy);
            read.1.limit = 1;
            legacy_read.1.limit = 1;
            let mut expected = page["params"].clone();
            expected["include_unmanaged"] = json!(false);
            assert_eq!(read.1.params().unwrap(), expected);
            let reply = serde_json::to_vec(&json!({"result":page["result"]})).unwrap();
            scoped_answer(&mut listing, read, &reply);
            assert!(listing.failure().is_none());
            let warnings = listing.coverage().unwrap().credit_warnings().unwrap();
            assert_eq!(warnings.len(), usize::from(disputed));
            if disputed {
                assert_eq!(warnings[0].month, "2025-01");
                assert_eq!(warnings[0].keys.get(), 1);
                assert_eq!(listing.totals().unwrap().cost[0].nanos, 12_000_000);
            }
            listing.in_sight(0..index + 1);

            expected.as_object_mut().unwrap().remove("credit_history");
            assert_eq!(legacy_read.1.params().unwrap(), expected);
            let mut prior = prior_params(&legacy_read.1);
            prior["computers"] = "fleet".into();
            assert_eq!(
                legacy_read.1.params().unwrap().to_string(),
                prior.to_string()
            );
            let mut result = page["result"].clone();
            result.as_object_mut().unwrap().remove("credit_warnings");
            let legacy_reply = serde_json::to_vec(&json!({"result": result})).unwrap();
            scoped_answer(&mut legacy, legacy_read, &legacy_reply);
            assert!(legacy.coverage().unwrap().credit_warnings().is_none());
            legacy.in_sight(0..index + 1);

            if index == 0 {
                let (_, mut local_request) = scoped_page_read(&mut local);
                local_request.limit = 1;
                expected.as_object_mut().unwrap().remove("computers");
                assert_eq!(local_request.params().unwrap(), expected);
                assert_eq!(
                    local_request.params().unwrap().to_string(),
                    prior_params(&local_request).to_string()
                );
            }
        }
        assert!(listing.next_scoped_read().is_none());
    }
}

fn runs(prefix: &str, count: usize, top: i64) -> Vec<(ExecutionKey, i64)> {
    (0..count)
        .map(|index| (broca(&format!("{prefix}{index}")), top - 10 * index as i64))
        .collect()
}

/// A recorded row with another key and sort time: Model Runner's run that
/// ended before its start was known.
fn row(key: &ExecutionKey, sort: i64) -> Value {
    let frame: Value = serde_json::from_slice(sample!("list-first-page")).unwrap();
    let mut row = frame["result"]["rows"][1].clone();
    row["key"] = json!(key);
    row["sort_start_ms"] = json!(sort);
    row
}

fn rows_of(runs: &[(ExecutionKey, i64)]) -> Vec<Value> {
    runs.iter().map(|(key, sort)| row(key, *sort)).collect()
}

fn retirement(key: &ExecutionKey, to: &ExecutionKey) -> Value {
    json!({"key": key, "replaced_by": to})
}

/// A page as the service sends it, built on the recorded first page. The
/// count of executions marks which reply the totals came from.
fn page(rows: &[Value], retired: &[Value], next: Option<&str>, executions: u64) -> Vec<u8> {
    edited(sample!("list-first-page"), |frame| {
        let result = &mut frame["result"];
        result["rows"] = json!(rows);
        result["retired"] = json!(retired);
        result["next"] = json!(next);
        result["totals"]["executions"] = json!(executions);
    })
}

/// A rows reply, built on the recorded late-start refresh.
fn refresh(rows: &[Value], retired: &[Value], left: &[ExecutionKey], executions: u64) -> Vec<u8> {
    edited(sample!("rows-late-start"), |frame| {
        let result = &mut frame["result"];
        result["rows"] = json!(rows);
        result["retired"] = json!(retired);
        result["left"] = json!(left);
        result["totals"]["executions"] = json!(executions);
    })
}

fn page_read(listing: &mut Listing) -> (Ticket, ListRequest) {
    match listing.next_read() {
        Some(Read::Page(ticket, request)) => (ticket, request),
        other => panic!("expected a page read, not {other:?}"),
    }
}

fn rows_read(listing: &mut Listing) -> (Ticket, RowsRequest) {
    match listing.next_read() {
        Some(Read::Rows(ticket, request)) => (ticket, request),
        other => panic!("expected a rows read, not {other:?}"),
    }
}

fn give_page(listing: &mut Listing, read: (Ticket, ListRequest), body: &[u8]) -> Applied {
    let (ticket, request) = read;
    listing.apply_page(ticket, ListPage::decode(body, &request.query))
}

fn give_rows(listing: &mut Listing, read: (Ticket, RowsRequest), body: &[u8]) -> Applied {
    listing.apply_rows(read.0, RowsReply::decode(body))
}

fn after(request: &ListRequest) -> Option<Value> {
    request.params().unwrap().get("after").cloned()
}

fn shown(listing: &Listing) -> Vec<ExecutionKey> {
    listing.rows().map(|row| row.key.clone()).collect()
}

fn executions(listing: &Listing) -> u64 {
    listing.totals().unwrap().executions
}

/// A list that has read these rows as one last page.
fn holding(runs: &[(ExecutionKey, i64)]) -> Listing {
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(&mut listing, read, &page(&rows_of(runs), &[], None, 1));
    assert_eq!(listing.next_read(), None);
    listing
}

/// Reconnects, and the recheck finds none of the rows held, so every one
/// of them is stale; then the rows in sight are read.
fn stale_rows_read(listing: &mut Listing, sight: std::ops::Range<usize>) -> (Ticket, RowsRequest) {
    assert!(listing.reconnected());
    let read = page_read(listing);
    assert_eq!(after(&read.1), None);
    give_page(listing, read, &page(&[], &[], None, 1));
    listing.in_sight(sight);
    rows_read(listing)
}

fn refused(code: &str) -> Failure {
    Failure::Refused {
        code: Refusal::of(code),
        message: "refused".into(),
    }
}

fn scoped_page_read(listing: &mut Listing) -> (Ticket, ScopedListRequest) {
    match listing.next_scoped_read() {
        Some(ScopedRead::Page(ticket, request)) => (ticket, request),
        other => panic!("expected a scoped page read, not {other:?}"),
    }
}

/// Synthetic fleet pages use the local recording's row shape and totals.
fn synthetic_fleet_page(rows: &[Value], retired: &[Value], next: Option<&str>, n: u64) -> Vec<u8> {
    edited(&page(rows, retired, next, n), |frame| {
        frame["result"]["computers"] = json!([
            { "computer": COMPUTER, "included": true, "name": null, "revision": 9 },
            { "computer": PEER, "included": true, "name": "Peer", "revision": 7 },
        ]);
    })
}

const PEER: &str = "00000000000000000000000000000002";
const THIRD: &str = "00000000000000000000000000000003";

fn included(computer: &str, name: Option<&str>) -> Value {
    json!({"computer": computer, "included": true, "name": name, "revision": 9})
}

fn excluded_peer(reason: &str) -> Value {
    json!({"computer": PEER, "included": false, "name": "New peer name", "reason": reason})
}

/// A synthetic page with a test-specific fleet roster.
fn synthetic_roster_page(
    roster: &[Value],
    rows: &[Value],
    next: Option<&str>,
    executions: u64,
) -> Vec<u8> {
    edited(&page(rows, &[], next, executions), |frame| {
        frame["result"]["computers"] = json!(roster);
    })
}

fn peer_key(id: &str) -> ExecutionKey {
    let mut key = broca(id);
    key.computer = PEER.into();
    key
}

fn scoped_answer(listing: &mut Listing, read: (Ticket, ScopedListRequest), body: &[u8]) -> Applied {
    let reply = ScopedListPage::decode(body, &read.1).unwrap();
    listing.apply_scoped_page(read.0, Ok(reply), &mut |_| {})
}

fn assert_scoped_stale(listing: &mut Listing, read: (Ticket, ScopedListRequest), body: &[u8]) {
    let before = format!("{listing:?}");
    let reply = ScopedListPage::decode(body, &read.1).unwrap();
    assert_eq!(
        listing.apply_scoped_page(read.0, Ok(reply), &mut |_| panic!("stale choice")),
        Applied::default()
    );
    assert_eq!(format!("{listing:?}"), before);
}

#[test]
fn scoped_all_recheck_inserts_a_tied_lower_computer_before_the_tail() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let a = broca("synthetic-tied");
    let b = peer_key("synthetic-tied");
    let a_row = row(&a, 100);
    let b_row = row(&b, 100);
    let read = scoped_page_read(&mut listing);
    scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(std::slice::from_ref(&b_row), &[], None, 1),
    );

    assert!(listing.notice());
    let read = scoped_page_read(&mut listing);
    scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(&[a_row], &[], Some("synthetic-tied-cursor"), 2),
    );
    assert_eq!(
        shown(&listing),
        [a.clone(), b.clone()],
        "equal start, tag and name must sort by ascending computer ID"
    );
    assert!(order(listing.row(&a).unwrap()) > order(listing.row(&b).unwrap()));

    // A sorts before B, so the head hasn't passed B and doesn't wait for sight.
    let read = scoped_page_read(&mut listing);
    assert_eq!(read.1.params().unwrap()["after"], "synthetic-tied-cursor");
    scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(&[b_row], &[], None, 2),
    );
    assert_eq!(shown(&listing), [a, b]);
    assert!(listing.next_scoped_read().is_none());
}

fn pending_fleet_replacement() -> (Listing, ExecutionKey, ExecutionKey) {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let source = broca("synthetic-retired");
    let target = peer_key("synthetic-replacement");
    let read = scoped_page_read(&mut listing);
    scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(&[row(&source, 100)], &[], None, 1),
    );
    assert!(listing.open(Some(source.clone())));
    assert!(listing.notice());
    let read = scoped_page_read(&mut listing);
    let applied = scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(
            &[row(&broca("synthetic-handoff"), 95)],
            &[retirement(&source, &target)],
            Some("synthetic-after-handoff"),
            2,
        ),
    );
    assert_eq!(applied.open, None);
    assert!(listing.row(&source).is_some());
    assert_eq!(listing.opened(), Some(&source));
    assert!(listing.next_scoped_read().is_none(), "tail waits for sight");
    listing.in_sight(0..listing.len());
    (listing, source, target)
}

#[test]
fn scoped_all_replaces_a_retired_row_beyond_the_handoff() {
    let (mut listing, source, target) = pending_fleet_replacement();
    let read = scoped_page_read(&mut listing);
    assert_eq!(read.1.params().unwrap()["after"], "synthetic-after-handoff");
    let applied = scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(&[row(&target, 80)], &[], None, 2),
    );
    assert!(listing.row(&source).is_none());
    assert_eq!(
        shown(&listing),
        [broca("synthetic-handoff"), target.clone()]
    );
    assert_eq!(applied.open, Some(Subject::Replaced(target.clone())));
    assert_eq!(listing.opened(), Some(&target));
}

#[test]
fn scoped_all_repeated_cursor_does_not_finish_pending_replacements() {
    let (mut listing, source, target) = pending_fleet_replacement();
    let read = scoped_page_read(&mut listing);
    let applied = scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(
            &[row(&broca("synthetic-repeat-boundary"), 90)],
            &[],
            Some("synthetic-after-handoff"),
            2,
        ),
    );
    assert_eq!(applied.open, None);
    assert_eq!(listing.opened(), Some(&source));
    assert!(listing.row(&source).is_some());
    listing.in_sight(0..listing.len());
    assert!(listing.next_scoped_read().is_none());

    assert!(listing.notice());
    let read = scoped_page_read(&mut listing);
    let applied = scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(&[row(&target, 80)], &[], None, 1),
    );
    assert_eq!(applied.open, Some(Subject::Replaced(target)));
}

#[test]
fn scoped_all_refused_continuation_keeps_the_pointer_until_a_terminal_page() {
    let (mut listing, source, _) = pending_fleet_replacement();
    let read = scoped_page_read(&mut listing);
    assert_eq!(read.1.params().unwrap()["after"], "synthetic-after-handoff");
    let result = Err(ScopedFailure::Failure(refused("invalid_request")));
    assert_eq!(
        listing.apply_scoped_page(read.0, result, &mut |_| {}),
        Applied::default()
    );
    assert_eq!(listing.opened(), Some(&source));
    assert!(listing.row(&source).is_some());

    let read = scoped_page_read(&mut listing);
    assert!(read.1.params().unwrap().get("after").is_none());
    let applied = scoped_answer(
        &mut listing,
        read,
        &synthetic_fleet_page(
            &[row(&broca("synthetic-handoff"), 95)],
            &[],
            Some("synthetic-restart"),
            1,
        ),
    );
    assert_eq!(applied.open, None);
    assert!(listing.row(&source).is_some());

    let read = scoped_page_read(&mut listing);
    assert_eq!(read.1.params().unwrap()["after"], "synthetic-restart");
    let applied = scoped_answer(&mut listing, read, &synthetic_fleet_page(&[], &[], None, 1));
    assert_eq!(applied.open, Some(Subject::Lost));
    assert!(listing.row(&source).is_none());
}

#[test]
fn scoped_all_explicit_target_retirement_resolves_a_pointer_before_the_end() {
    for retires_target in [false, true] {
        let (mut listing, source, target) = pending_fleet_replacement();
        let retired: Vec<_> = retires_target
            .then(|| json!({"key": target, "replaced_by": null}))
            .into_iter()
            .collect();
        let read = scoped_page_read(&mut listing);
        let applied = scoped_answer(
            &mut listing,
            read,
            &synthetic_fleet_page(
                &[row(&broca("synthetic-next-boundary"), 90), Value::Null],
                &retired,
                Some("synthetic-still-more"),
                2,
            ),
        );
        assert!(listing.incomplete(), "the unreadable row is still counted");
        assert_eq!(applied.open, retires_target.then_some(Subject::Lost));
        assert_eq!(listing.row(&source).is_none(), retires_target);
        listing.in_sight(0..listing.len());
        let read = scoped_page_read(&mut listing);
        assert_eq!(read.1.params().unwrap()["after"], "synthetic-still-more");
    }
}

#[test]
fn scoped_this_keeps_visible_row_refreshes_during_a_recheck() {
    let mut listing = Listing::new(scope());
    assert_eq!(listing.computers(), Computers::This);
    let first = scoped_page_read(&mut listing);
    assert!(first.1.params().unwrap().get("computers").is_none());
    let held = broca("synthetic-local");
    scoped_answer(&mut listing, first, &page(&[row(&held, 100)], &[], None, 1));
    assert!(listing.coverage().is_none());
    listing.open(Some(held.clone()));
    listing.in_sight(0..1);
    assert!(listing.notice());
    let _head = scoped_page_read(&mut listing);
    let Some(ScopedRead::Rows(ticket, request)) = listing.next_scoped_read() else {
        panic!("This needs a visible-row refresh while a recheck is asking");
    };
    assert_eq!(request.query, scope().query);
    assert_eq!(request.keys, std::slice::from_ref(&held));
    let answer = RowsReply::decode(&refresh(&[], &[], &[held], 0));
    assert_eq!(
        listing.apply_scoped_rows(ticket, answer, &mut |_| panic!("no updated row")),
        Applied {
            changed: true,
            open: Some(Subject::Lost)
        }
    );
    assert!(listing.is_empty());
    assert_eq!(executions(&listing), 0);
    assert!(listing.coverage().is_none());
    assert_eq!(listing.next_scoped_read(), None);
}

#[test]
fn scoped_all_never_uses_local_pages_rows_or_detail_removal() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    assert_eq!(listing.next_read(), None);
    let first = scoped_page_read(&mut listing);
    let held = ExecutionKey {
        computer: PEER.into(),
        ..broca("synthetic-peer")
    };
    let body = synthetic_fleet_page(&[row(&held, 100)], &[], Some("synthetic-tail"), 4);
    assert_eq!(
        listing.apply_page_with(
            first.0.clone(),
            ListPage::decode(&body, &scope().query),
            &mut |_| panic!("legacy choice")
        ),
        Applied::default()
    );
    assert!(listing.reading());
    assert!(listing.totals().is_none());
    scoped_answer(&mut listing, first, &body);
    listing.open(Some(held.clone()));
    listing.set_anchor(Some(held.clone()));
    listing.select(Some(held.clone()));
    listing.detail_missing();
    assert_eq!(listing.opened(), Some(&held));
    assert_eq!(listing.selected(), Some(&held));
    assert_eq!(listing.anchor(), Some(&held));
    assert_eq!(shown(&listing), std::slice::from_ref(&held));

    listing.in_sight(0..1);
    assert!(listing.notice());
    let head = scoped_page_read(&mut listing);
    assert!(head.1.params().unwrap().get("after").is_none());
    assert_eq!(listing.next_scoped_read(), None);
    let replacement = broca("synthetic-unheld-replacement");
    scoped_answer(
        &mut listing,
        head,
        &synthetic_fleet_page(
            &[row(&held, 100)],
            &[retirement(&held, &replacement)],
            Some("synthetic-next"),
            3,
        ),
    );
    assert_eq!(listing.next_read(), None);
    // Hide the last row so the next page is not due. A local list would
    // still ask about the replacement it has not seen yet.
    listing.in_sight(0..0);
    assert_eq!(listing.next_scoped_read(), None);

    let mut local = holding(&[(held.clone(), 100)]);
    let (ticket, _) = stale_rows_read(&mut local, 0..1);
    let body = refresh(&[], &[], &[held], 0);
    let before = format!("{listing:?}");
    assert_eq!(
        listing.apply_rows_with(ticket.clone(), RowsReply::decode(&body), &mut |_| panic!(
            "legacy rows"
        )),
        Applied::default()
    );
    assert_eq!(
        listing.apply_scoped_rows(ticket, RowsReply::decode(&body), &mut |_| panic!(
            "scoped rows"
        )),
        Applied::default()
    );
    assert_eq!(format!("{listing:?}"), before);
}

#[test]
fn scoped_all_rejects_replies_across_all_this_all_visits() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let old_all = scoped_page_read(&mut listing);
    listing.visit_scoped(scope(), Computers::This);
    let old_this = scoped_page_read(&mut listing);
    let stale = row(&broca("synthetic-stale"), 100);
    let fleet = synthetic_fleet_page(std::slice::from_ref(&stale), &[], Some("synthetic-old"), 7);
    assert_scoped_stale(&mut listing, old_all.clone(), &fleet);
    listing.visit_scoped(scope(), Computers::All);
    let current = scoped_page_read(&mut listing);
    assert_scoped_stale(&mut listing, old_all, &fleet);
    assert_scoped_stale(
        &mut listing,
        old_this,
        &page(&[stale], &[], Some("synthetic-local"), 8),
    );
    assert!(
        scoped_answer(
            &mut listing,
            current,
            &synthetic_fleet_page(&[], &[], None, 0)
        )
        .changed
    );
    assert!(listing.confirmed_empty());
    assert_eq!(listing.next_scoped_read(), None);
}

#[test]
fn scoped_all_rejects_replies_for_a_changed_range_filter_or_connection() {
    let edits: [fn(&mut Scope); 3] = [
        |s| s.query.range.to_ms += 1,
        |s| s.query.filter.status.push(Status::Running),
        |s| s.connection += 1,
    ];
    for edit in edits {
        let mut listing = Listing::new_scoped(scope(), Computers::All);
        let old = scoped_page_read(&mut listing);
        let mut new_scope = scope();
        edit(&mut new_scope);
        listing.visit_scoped(new_scope.clone(), Computers::All);
        let current = scoped_page_read(&mut listing);
        assert_eq!(listing.scope(), &new_scope);
        assert_eq!(current.1.query, new_scope.query);
        let late = synthetic_fleet_page(
            &[row(&broca("synthetic-old-query"), 100)],
            &[],
            Some("synthetic-old"),
            4,
        );
        assert_scoped_stale(&mut listing, old, &late);
        let fresh = broca("synthetic-current-query");
        assert!(
            scoped_answer(
                &mut listing,
                current,
                &synthetic_fleet_page(&[row(&fresh, 100)], &[], None, 9)
            )
            .changed
        );
        assert_eq!(shown(&listing), [fresh]);
        assert_eq!(executions(&listing), 9);
        assert!(listing.coverage().is_some());
        assert_eq!(listing.next_scoped_read(), None);
    }
}

#[test]
fn scoped_all_double_reconnect_retires_both_the_tail_and_the_first_recheck() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let first = scoped_page_read(&mut listing);
    let held = broca("synthetic-held");
    scoped_answer(
        &mut listing,
        first,
        &synthetic_fleet_page(&[row(&held, 100)], &[], Some("synthetic-tail"), 5),
    );
    listing.in_sight(0..1);
    let tail = scoped_page_read(&mut listing);
    assert_eq!(tail.1.params().unwrap()["after"], "synthetic-tail");
    assert!(listing.reconnected());
    let h1 = scoped_page_read(&mut listing);
    assert!(h1.1.params().unwrap().get("after").is_none());
    assert!(listing.reconnected());
    let h2 = scoped_page_read(&mut listing);
    assert!(h2.1.params().unwrap().get("after").is_none());
    assert_eq!(listing.next_scoped_read(), None);

    let late = synthetic_fleet_page(
        &[row(&broca("synthetic-late"), 90)],
        &[],
        Some("synthetic-stale-cursor"),
        90,
    );
    for read in [&tail, &h1] {
        assert_scoped_stale(&mut listing, read.clone(), &late);
        assert!(listing.reading());
    }
    let current = synthetic_fleet_page(&[row(&held, 100)], &[], None, 4);
    assert!(scoped_answer(&mut listing, h2, &current).changed);
    for read in [tail, h1] {
        assert_scoped_stale(&mut listing, read, &late);
    }
    assert_eq!(shown(&listing), [held]);
    assert_eq!(executions(&listing), 4);
    assert_eq!(listing.next_scoped_read(), None);
}

#[test]
fn scoped_all_reconnect_does_not_issue_a_tail_that_was_due() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let first = scoped_page_read(&mut listing);
    let held = broca("synthetic-held");
    scoped_answer(
        &mut listing,
        first,
        &synthetic_fleet_page(&[row(&held, 100)], &[], Some("synthetic-tail"), 6),
    );
    listing.in_sight(0..1);
    assert!(listing.reconnected());
    let head = scoped_page_read(&mut listing);
    assert!(head.1.params().unwrap().get("after").is_none());
    assert_eq!(listing.next_scoped_read(), None);
    scoped_answer(
        &mut listing,
        head,
        &synthetic_fleet_page(&[row(&held, 100)], &[], None, 1),
    );
    assert_eq!(listing.next_scoped_read(), None);
}

#[test]
fn scoped_all_retry_and_same_scope_visit_retire_an_asking_head() {
    for another_visit in [false, true] {
        let mut listing = Listing::new_scoped(scope(), Computers::All);
        let old = scoped_page_read(&mut listing);
        listing.notice();
        if another_visit {
            listing.visit_scoped(scope(), Computers::All);
        } else {
            assert!(listing.try_again());
        }
        let head = scoped_page_read(&mut listing);
        assert!(head.1.params().unwrap().get("after").is_none());
        let late = synthetic_fleet_page(
            &[row(&broca("synthetic-old-head"), 100)],
            &[],
            Some("synthetic-old-cursor"),
            7,
        );
        assert_scoped_stale(&mut listing, old, &late);
        scoped_answer(&mut listing, head, &synthetic_fleet_page(&[], &[], None, 0));
        assert!(listing.confirmed_empty());
        assert_eq!(listing.next_scoped_read(), None);
    }
}

#[test]
fn scoped_all_ignores_a_cloned_first_ticket_with_a_continuation_outstanding() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let first = scoped_page_read(&mut listing);
    let initial = synthetic_fleet_page(
        &[row(&broca("synthetic-first"), 100)],
        &[],
        Some("synthetic-tail"),
        3,
    );
    scoped_answer(&mut listing, first.clone(), &initial);
    listing.in_sight(0..1);
    let next = scoped_page_read(&mut listing);
    assert_eq!(next.1.params().unwrap()["after"], "synthetic-tail");
    assert_scoped_stale(&mut listing, first, &initial);
    assert!(listing.reading());
    assert_eq!(listing.next_scoped_read(), None);
    let end = synthetic_fleet_page(&[row(&broca("synthetic-next"), 90)], &[], None, 2);
    assert!(scoped_answer(&mut listing, next.clone(), &end).changed);
    assert_scoped_stale(&mut listing, next, &end);
    assert_eq!(executions(&listing), 2);
    assert_eq!(listing.len(), 2);
    assert_eq!(listing.next_scoped_read(), None);
}

#[test]
fn scoped_all_coalesces_notices_during_a_multi_page_recheck() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let first = scoped_page_read(&mut listing);
    let held = broca("synthetic-held");
    scoped_answer(
        &mut listing,
        first,
        &synthetic_fleet_page(&[row(&held, 100)], &[], Some("synthetic-old-tail"), 4),
    );
    listing.in_sight(0..1);
    let tail = scoped_page_read(&mut listing);
    assert!(listing.notice());
    let head = scoped_page_read(&mut listing);
    assert!(head.1.params().unwrap().get("after").is_none());
    for _ in 0..3 {
        assert!(listing.notice());
    }
    let head_page = synthetic_fleet_page(
        &[row(&broca("synthetic-newer"), 200)],
        &[],
        Some("synthetic-recheck"),
        5,
    );
    assert!(scoped_answer(&mut listing, head, &head_page).changed);
    let continuation = scoped_page_read(&mut listing);
    assert_eq!(
        continuation.1.params().unwrap()["after"],
        "synthetic-recheck"
    );
    for _ in 0..3 {
        assert!(listing.notice());
        assert_eq!(listing.next_scoped_read(), None);
    }
    let head_end = synthetic_fleet_page(&[row(&held, 100)], &[], Some("synthetic-passed"), 6);
    assert!(scoped_answer(&mut listing, continuation, &head_end).changed);
    let queued = scoped_page_read(&mut listing);
    assert!(queued.1.params().unwrap().get("after").is_none());
    assert_scoped_stale(&mut listing, tail, &head_page);
    let last = synthetic_fleet_page(
        &[row(&broca("synthetic-newer"), 200), row(&held, 100)],
        &[],
        None,
        2,
    );
    assert!(scoped_answer(&mut listing, queued, &last).changed);
    assert_eq!(executions(&listing), 2);
    assert_eq!(listing.next_scoped_read(), None);
}

#[test]
fn scoped_all_replaces_the_whole_totals_and_coverage_without_ordering_by_revision() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let first = scoped_page_read(&mut listing);
    let first_page = synthetic_fleet_page(&[], &[], Some("synthetic-one"), 3);
    let first_page = edited(&first_page, |frame| {
        frame["result"]["totals"]["cost"] = json!([{"currency": "USD", "nanos": 23}]);
    });
    scoped_answer(&mut listing, first, &first_page);
    let totals = listing.totals().unwrap().clone();
    listing.in_sight(0..0);
    let second = scoped_page_read(&mut listing);
    assert_eq!(second.1.params().unwrap()["after"], "synthetic-one");
    let revision_only = edited(&first_page, |frame| {
        frame["result"]["revision"] = json!(1);
        frame["result"]["computers"][1]["revision"] = json!(2);
        frame["result"]["next"] = json!("synthetic-two");
    });
    assert!(scoped_answer(&mut listing, second, &revision_only).changed);
    assert_eq!(listing.totals(), Some(&totals));
    let coverage = listing.coverage().unwrap().clone();
    assert!(matches!(
        coverage.entries()[1].status,
        ComputerStatus::Included {
            revision: Some(2),
            ..
        }
    ));

    let third = scoped_page_read(&mut listing);
    assert_eq!(third.1.params().unwrap()["after"], "synthetic-two");
    let totals_only = edited(&revision_only, |frame| {
        frame["result"]["totals"]["cost"][0]["nanos"] = json!(7);
        frame["result"]["next"] = Value::Null;
    });
    assert!(scoped_answer(&mut listing, third, &totals_only).changed);
    assert_eq!(listing.coverage(), Some(&coverage));
    assert_eq!(executions(&listing), 3);
    assert_eq!(listing.totals().unwrap().cost[0].nanos, 7);
    assert_eq!(listing.next_scoped_read(), None);
    assert!(listing.failure().is_none());
}

#[test]
fn scoped_all_restarts_once_for_an_inconsistent_roster_without_refusing_its_token() {
    let a = included(COMPUTER, None);
    let b = included(PEER, Some("Peer"));
    let c = included(THIRD, Some("Third"));
    let ab = vec![a.clone(), b.clone()];
    let abc = vec![a.clone(), b.clone(), c.clone()];
    let held = broca("held");
    for (case, initial, inconsistent) in [
        ("removed", abc.clone(), vec![a.clone(), c.clone()]),
        ("added", ab.clone(), abc.clone()),
        (
            "reordered",
            abc.clone(),
            vec![a.clone(), c.clone(), b.clone()],
        ),
        ("responder changed", abc, vec![b.clone(), a.clone(), c]),
        ("excluded peer joined", vec![a, excluded_peer("busy")], ab),
    ] {
        let mut listing = Listing::new_scoped(scope(), Computers::All);
        let first =
            synthetic_roster_page(&initial, &[row(&held, 100)], Some("synthetic-reusable"), 1);
        let bad = synthetic_roster_page(
            &inconsistent,
            &[row(&broca("unaccepted"), 50), Value::Null],
            None,
            41,
        );
        let good = synthetic_roster_page(&initial, &[row(&held, 100)], None, 2);

        for restart in [false, true] {
            let read = scoped_page_read(&mut listing);
            assert!(read.1.params().unwrap().get("after").is_none(), "{case}");
            scoped_answer(&mut listing, read, &first);
            listing.in_sight(0..1);
            let read = scoped_page_read(&mut listing);
            assert_eq!(read.1.params().unwrap()["after"], "synthetic-reusable");
            let totals = listing.totals().cloned();
            let coverage = listing.coverage().cloned();
            let reply = ScopedListPage::decode(&bad, &read.1);
            let applied = listing.apply_scoped_page(read.0, reply, &mut |_| {
                panic!("a row from a rejected page was observed: {case}")
            });
            assert_eq!(
                shown(&listing).as_slice(),
                std::slice::from_ref(&held),
                "{case}"
            );
            assert_eq!(listing.totals(), totals.as_ref(), "{case}");
            assert_eq!(listing.coverage(), coverage.as_ref(), "{case}");
            assert_eq!(applied.changed, restart, "{case}");
            assert_eq!(listing.stopped(), restart, "{case}");
            assert_eq!(listing.incomplete(), restart, "{case}");
            if restart {
                assert!(
                    matches!(listing.failure(), Some(Failure::Unreadable(_))),
                    "{case}"
                );
                assert!(listing.next_scoped_read().is_none(), "{case}");
            }
        }

        // A manual retry gets a fresh walk, even with the same cursor bytes.
        assert!(listing.try_again());
        let read = scoped_page_read(&mut listing);
        scoped_answer(&mut listing, read, &first);
        let read = scoped_page_read(&mut listing);
        assert_eq!(read.1.params().unwrap()["after"], "synthetic-reusable");
        assert!(scoped_answer(&mut listing, read, &good).changed);
        assert_eq!(executions(&listing), 2);
        assert!(!listing.incomplete());
        assert!(listing.failure().is_none());
    }
}

#[test]
fn scoped_all_dropped_peer_keeps_page_one_name_and_may_not_rejoin_the_walk() {
    for name in [None, Some("Page one name")] {
        let mut listing = Listing::new_scoped(scope(), Computers::All);
        let a = included(COMPUTER, None);
        let first = synthetic_roster_page(
            &[a.clone(), included(PEER, name)],
            &[],
            Some("synthetic-first"),
            0,
        );
        let renamed = synthetic_roster_page(
            &[a.clone(), included(PEER, Some("Renamed while included"))],
            &[],
            Some("synthetic-renamed"),
            0,
        );
        for frame in [&first, &renamed] {
            let read = scoped_page_read(&mut listing);
            scoped_answer(&mut listing, read, frame);
            listing.in_sight(0..0);
        }

        for (reason, typed_reason, next) in [
            ("busy", Reason::Busy, "synthetic-busy"),
            ("offline", Reason::Offline, "synthetic-offline"),
        ] {
            let dropped =
                synthetic_roster_page(&[a.clone(), excluded_peer(reason)], &[], Some(next), 0);
            let read = scoped_page_read(&mut listing);
            assert!(scoped_answer(&mut listing, read.clone(), &dropped).changed);
            let peer = &listing.coverage().unwrap().entries()[1];
            assert_eq!(peer.name.as_deref(), name);
            assert_eq!(
                peer.status,
                ComputerStatus::Excluded {
                    reason: typed_reason,
                    away_since_ms: None
                }
            );
            assert!(!listing.incomplete());
            assert_scoped_stale(&mut listing, read, &dropped);
        }

        let read = scoped_page_read(&mut listing);
        let coverage = listing.coverage().cloned();
        assert_eq!(
            scoped_answer(&mut listing, read, &renamed),
            Applied::default()
        );
        assert_eq!(listing.coverage(), coverage.as_ref());
        let read = scoped_page_read(&mut listing);
        assert!(read.1.params().unwrap().get("after").is_none());
        scoped_answer(&mut listing, read, &first);
        let read = scoped_page_read(&mut listing);
        assert_eq!(read.1.params().unwrap()["after"], "synthetic-first");
        let recovered = synthetic_roster_page(
            &[a.clone(), included(PEER, name)],
            &[row(&peer_key("recovered"), 50)],
            None,
            1,
        );
        assert!(scoped_answer(&mut listing, read, &recovered).changed);
        assert_eq!(shown(&listing), [peer_key("recovered")]);
        assert!(listing.coverage().unwrap().includes(PEER));
        assert!(listing.failure().is_none());
    }
}

#[test]
fn scoped_all_fresh_head_can_replace_the_roster_and_continue_paging() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let local = broca("local");
    let peer = peer_key("peer");
    let mut third = broca("third");
    third.computer = THIRD.into();
    let first = synthetic_fleet_page(&[row(&local, 100), row(&peer, 90)], &[], None, 2);
    let read = scoped_page_read(&mut listing);
    scoped_answer(&mut listing, read, &first);
    assert!(listing.notice());

    let roster = [included(COMPUTER, None), included(THIRD, Some("Third"))];
    let fresh = synthetic_roster_page(
        &roster,
        &[row(&local, 100)],
        Some("synthetic-new-roster"),
        2,
    );
    let read = scoped_page_read(&mut listing);
    assert!(read.1.params().unwrap().get("after").is_none());
    assert!(scoped_answer(&mut listing, read, &fresh).changed);
    assert_eq!(shown(&listing).as_slice(), std::slice::from_ref(&local));
    let coverage = listing.coverage().unwrap();
    assert_eq!(
        coverage
            .entries()
            .iter()
            .map(|e| e.computer.as_str())
            .collect::<Vec<_>>(),
        [COMPUTER, THIRD]
    );
    assert!(!coverage.partial());

    listing.in_sight(0..listing.len());
    let read = scoped_page_read(&mut listing);
    assert_eq!(read.1.params().unwrap()["after"], "synthetic-new-roster");
    let last = synthetic_roster_page(&roster, &[row(&third, 80)], None, 2);
    scoped_answer(&mut listing, read, &last);
    assert_eq!(shown(&listing), [local, third]);
    assert!(listing.next_scoped_read().is_none());
    assert!(listing.failure().is_none());
}

#[test]
fn scoped_all_dropout_clears_cross_computer_pointers_without_replacement() {
    for source_dropped in [false, true] {
        let mut listing = Listing::new_scoped(scope(), Computers::All);
        let local = broca("local");
        let peer = peer_key("peer");
        let (source, target) = if source_dropped {
            (&peer, broca("replacement"))
        } else {
            (&local, peer_key("replacement"))
        };
        let rows = [row(&local, 100), row(&peer, 90)];
        let first = synthetic_fleet_page(&rows, &[], Some("synthetic-retire"), 2);
        let read = scoped_page_read(&mut listing);
        scoped_answer(&mut listing, read, &first);
        listing.in_sight(0..2);

        let pending = synthetic_fleet_page(
            &[],
            &[retirement(source, &target)],
            Some("synthetic-delayed"),
            2,
        );
        let read = scoped_page_read(&mut listing);
        scoped_answer(&mut listing, read, &pending);
        let delayed = scoped_page_read(&mut listing);
        assert_eq!(delayed.1.params().unwrap()["after"], "synthetic-delayed");

        assert!(listing.notice());
        let read = scoped_page_read(&mut listing);
        assert!(read.1.params().unwrap().get("after").is_none());
        let recheck = synthetic_fleet_page(&rows, &[], Some("synthetic-drop"), 2);
        scoped_answer(&mut listing, read, &recheck);
        let read = scoped_page_read(&mut listing);
        assert_eq!(read.1.params().unwrap()["after"], "synthetic-drop");
        // The reply must evict a dropped peer even if it was selected after issuance.
        assert!(listing.select(Some(source.clone())));
        assert!(listing.set_anchor(Some(source.clone())));
        assert!(listing.open(Some(source.clone())));

        let dropped = synthetic_roster_page(
            &[included(COMPUTER, None), excluded_peer("busy")],
            &[],
            None,
            1,
        );
        let applied = scoped_answer(&mut listing, read, &dropped);
        assert!(applied.changed);
        assert_eq!(applied.open, source_dropped.then_some(Subject::Lost));
        assert_eq!(shown(&listing).as_slice(), std::slice::from_ref(&local));
        assert_eq!(listing.selected(), Some(&local));
        assert_eq!(listing.anchor(), Some(&local));
        assert_eq!(listing.opened(), (!source_dropped).then_some(&local));

        let stale = synthetic_fleet_page(&[row(&target, 50)], &[], None, 3);
        assert_scoped_stale(&mut listing, delayed, &stale);
        assert!(listing.next_scoped_read().is_none());

        assert!(listing.notice());
        let read = scoped_page_read(&mut listing);
        assert!(read.1.params().unwrap().get("after").is_none());
        let returning_peer = peer_key("returned");
        let returning = synthetic_fleet_page(
            &[row(&local, 100), row(&returning_peer, 80), row(&target, 50)],
            &[],
            None,
            3,
        );
        let applied = scoped_answer(&mut listing, read, &returning);
        assert!(applied.changed);
        assert_eq!(applied.open, None);
        assert!(listing.coverage().unwrap().includes(PEER));
        assert_eq!(shown(&listing), [local.clone(), returning_peer, target]);
        assert_eq!(listing.selected(), Some(&local));
        assert_eq!(listing.anchor(), Some(&local));
        assert_eq!(listing.opened(), (!source_dropped).then_some(&local));
    }
}

#[test]
fn scoped_all_terminal_zero_totals_only_confirm_empty_with_full_coverage() {
    for partial in [true, false] {
        let mut listing = Listing::new_scoped(scope(), Computers::All);
        let peer = if partial {
            excluded_peer("busy")
        } else {
            included(PEER, None)
        };
        let terminal = synthetic_roster_page(&[included(COMPUTER, None), peer], &[], None, 0);
        let terminal = edited(&terminal, |frame| {
            frame["result"]["totals"] = json!({
                "executions": 0, "running": 0, "unknown": 0, "pending_measurements": 0,
                "unpriced_measurements": 0, "covered_by_plan_calls": 0, "cost": [],
            });
        });
        let read = scoped_page_read(&mut listing);
        assert!(scoped_answer(&mut listing, read, &terminal).changed);
        assert_eq!(listing.coverage().unwrap().partial(), partial);
        assert_eq!(listing.confirmed_empty(), !partial);
        assert!(!listing.incomplete());
        assert!(listing.failure().is_none());
        assert!(listing.next_scoped_read().is_none());
    }
}

#[test]
fn scoped_all_rejects_nonmatching_continuations_before_issuing_a_read() {
    for another_computer_scope in [false, true] {
        let mut listing = Listing::new_scoped(scope(), Computers::All);
        let (ticket, request) = scoped_page_read(&mut listing);
        let frame = synthetic_fleet_page(&[], &[], Some("synthetic-mismatch"), 3);
        let mut reply = ScopedListPage::decode(&frame, &request).unwrap();
        let cursor = reply.next.as_mut().unwrap();
        if another_computer_scope {
            cursor.computers = Computers::This;
        } else {
            cursor.cursor.query.include_unmanaged = true;
        }
        listing.apply_scoped_page(ticket, Ok(reply), &mut |_| {});
        listing.in_sight(0..0);
        assert_eq!(listing.next_scoped_read(), None);
        assert_eq!(
            listing.failure(),
            Some(&Failure::NotSent(RequestError::CursorMismatch))
        );
        assert!(!listing.reading());
    }
}

#[test]
fn scoped_all_stays_stopped_through_notices_and_reconnect() {
    let mut listing = Listing::new_scoped(scope(), Computers::All);
    let frame = synthetic_fleet_page(&[], &[], Some("synthetic-reusable"), 4);
    for _ in 0..2 {
        let first = scoped_page_read(&mut listing);
        assert!(first.1.params().unwrap().get("after").is_none());
        scoped_answer(&mut listing, first, &frame);
        listing.in_sight(0..0);
        let tail = scoped_page_read(&mut listing);
        assert_eq!(tail.1.params().unwrap()["after"], "synthetic-reusable");
        listing.apply_scoped_page(tail.0, Err(ScopedFailure::Inconsistent), &mut |_| {
            panic!("inconsistent choice")
        });
    }
    assert!(listing.stopped());
    assert!(listing.incomplete());
    assert!(matches!(listing.failure(), Some(Failure::Unreadable(_))));
    let stopped = format!("{listing:?}");
    assert!(!listing.reconnected());
    assert!(!listing.notice());
    assert_eq!(listing.next_scoped_read(), None);
    assert_eq!(format!("{listing:?}"), stopped);
    assert!(listing.try_again());
    let fresh = scoped_page_read(&mut listing);
    assert!(fresh.1.params().unwrap().get("after").is_none());
    assert!(!listing.stopped());
    assert!(!listing.incomplete());
    assert!(listing.failure().is_none());
}

#[test]
fn the_visible_slice_stops_at_the_new_end_after_rows_leave() {
    let rows = runs("b", 6, 1000);
    let mut listing = holding(&rows);
    assert_eq!(listing.visible_rows().count(), 0);
    let read = stale_rows_read(&mut listing, 4..6);
    let visible = |list: &Listing| {
        list.visible_rows()
            .map(|row| row.key.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(visible(&listing), [broca("b4"), broca("b5")]);
    let left = read.1.keys.clone();
    assert_eq!(left, visible(&listing));
    assert!(give_rows(&mut listing, read, &refresh(&[], &[], &left, 4)).changed);
    assert_eq!(listing.len(), 4);
    assert!(visible(&listing).is_empty());
    listing.in_sight(2..7);
    assert_eq!(visible(&listing), [broca("b2"), broca("b3")]);
}

#[test]
fn a_late_link_holds_one_row_per_job_across_the_cursor() {
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    assert_eq!(read.1.limit, PAGE);
    assert_eq!(after(&read.1), None);
    assert!(listing.reading());
    give_page(&mut listing, read, sample!("list-first-page"));
    assert!(!listing.reading());
    assert_eq!(shown(&listing), [broca("paging-newer"), broca("end-first")]);
    assert_eq!(executions(&listing), 4);
    assert!(listing.select(Some(broca("paging-newer"))));
    assert!(listing.open(Some(broca("paging-newer"))));
    assert!(listing.set_anchor(Some(broca("paging-newer"))));
    assert!(!listing.select(Some(broca("not-held"))));

    // The tail is read only once the last row is in sight.
    assert_eq!(listing.next_read(), None);
    listing.in_sight(0..1);
    assert_eq!(listing.next_read(), None);
    listing.in_sight(0..2);
    let read = page_read(&mut listing);
    let recorded: Value = serde_json::from_slice(sample!("list-first-page")).unwrap();
    assert_eq!(after(&read.1), Some(recorded["result"]["next"].clone()));
    // One continuation at a time.
    assert_eq!(listing.next_read(), None);

    let applied = give_page(&mut listing, read, sample!("list-next-page-retired"));
    let group = job(JobKind::Worker, "bg_late_group");
    assert_eq!(
        shown(&listing),
        [broca("end-first"), group.clone(), broca("paging-tail")]
    );
    assert_eq!(listing.selected(), Some(&group));
    assert_eq!(listing.opened(), Some(&group));
    assert_eq!(listing.anchor(), Some(&group));
    assert_eq!(applied.open, Some(Subject::Replaced(group)));
    assert!(applied.changed);
    assert_eq!(executions(&listing), 3);
    assert_eq!(listing.next_read(), None);
}

#[test]
fn an_open_detail_follows_only_the_list_to_a_confirmed_replacement() {
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(&mut listing, read, sample!("list-first-page"));
    listing.open(Some(broca("paging-newer")));
    let mut detail = DetailPages::new(&listing, broca("paging-newer"));
    let (old, request) = detail.next_read().unwrap();
    assert_eq!(request.range, Some(query().range));

    listing.in_sight(0..2);
    let read = page_read(&mut listing);
    let applied = give_page(&mut listing, read, sample!("list-next-page-retired"));
    let group = job(JobKind::Worker, "bg_late_group");
    assert_eq!(applied.open, Some(Subject::Replaced(group.clone())));
    detail.follow(group.clone());
    // The retired key's detail answers not_found, late: it is not used.
    let not_found = Failure::Refused {
        code: Refusal::NotFound,
        message: "no such execution".into(),
    };
    assert!(!detail.apply(old, Err(not_found)));
    assert!(!detail.lost());
    let (_, request) = detail.next_read().unwrap();
    assert_eq!((request.key, request.after), (group, None));
    assert_eq!(request.range, Some(query().range));
}

#[test]
fn a_late_refresh_confirms_its_replacement_with_one_more_rows_read() {
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    let last_page = edited(sample!("list-first-page"), |frame| {
        frame["result"]["next"] = Value::Null;
    });
    give_page(&mut listing, read, &last_page);
    listing.select(Some(broca("paging-newer")));
    listing.open(Some(broca("end-first")));

    // Both rows stay unread by the recheck, so the late-start refresh
    // names the first page's two keys, as recorded.
    let read = stale_rows_read(&mut listing, 0..2);
    assert_eq!(read.1.keys, [broca("paging-newer"), broca("end-first")]);
    assert_eq!(listing.next_read(), None);
    let applied = give_rows(&mut listing, read, sample!("rows-late-start"));
    assert_eq!(applied.open, Some(Subject::Changed));
    // The corrected start doesn't move the row, and the pointer alone adds
    // no row: the retired one stays until its replacement is confirmed.
    assert_eq!(shown(&listing), [broca("paging-newer"), broca("end-first")]);
    let corrected = listing.row(&broca("end-first")).unwrap();
    assert_eq!(corrected.started_at_ms, Some(145));
    assert_eq!(listing.selected(), Some(&broca("paging-newer")));

    let group = job(JobKind::Worker, "bg_late_group");
    let read = rows_read(&mut listing);
    assert_eq!(read.1.keys, std::slice::from_ref(&group));
    let recorded: Value = serde_json::from_slice(sample!("list-next-page-retired")).unwrap();
    let confirmed = refresh(&[recorded["result"]["rows"][0].clone()], &[], &[], 3);
    give_rows(&mut listing, read, &confirmed);
    // It sits at its own sort time, below the row that started later.
    assert_eq!(shown(&listing), [broca("end-first"), group.clone()]);
    assert_eq!(listing.selected(), Some(&group));
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_replacement_that_left_or_went_unnamed_removes_the_retired_row() {
    let held = runs("held", 3, 1000);
    let [first, middle, last] = [&held[0].0, &held[1].0, &held[2].0];
    let replacement = job(JobKind::Worker, "replacement");
    for answer in ["left", "unnamed"] {
        let mut listing = holding(&held);
        listing.select(Some(middle.clone()));
        let read = stale_rows_read(&mut listing, 1..2);
        give_rows(
            &mut listing,
            read,
            &refresh(&[], &[retirement(middle, &replacement)], &[], 1),
        );
        assert_eq!(
            shown(&listing),
            [first.clone(), middle.clone(), last.clone()]
        );
        let read = rows_read(&mut listing);
        assert_eq!(read.1.keys, std::slice::from_ref(&replacement));
        let reply = match answer {
            "left" => refresh(&[], &[], std::slice::from_ref(&replacement), 1),
            _ => refresh(&[], &[], &[], 1),
        };
        give_rows(&mut listing, read, &reply);
        assert_eq!(shown(&listing), [first.clone(), last.clone()], "{answer}");
        assert_eq!(listing.selected(), Some(last), "{answer}");
        assert_eq!(listing.next_read(), None);
    }
}

#[test]
fn a_selected_row_that_leaves_hands_selection_to_the_next_then_the_previous() {
    let held = runs("held", 3, 1000);
    let [a, b, c] = [&held[0].0, &held[1].0, &held[2].0];
    let mut listing = holding(&held);
    listing.select(Some(b.clone()));
    listing.open(Some(b.clone()));
    let read = stale_rows_read(&mut listing, 0..3);
    let applied = give_rows(
        &mut listing,
        read,
        &refresh(&[], &[], std::slice::from_ref(b), 1),
    );
    assert_eq!(applied.open, Some(Subject::Lost));
    assert_eq!(listing.opened(), None);
    assert_eq!(listing.selected(), Some(c));

    let read = stale_rows_read(&mut listing, 0..2);
    give_rows(
        &mut listing,
        read,
        &refresh(&[], &[], std::slice::from_ref(c), 1),
    );
    assert_eq!(listing.selected(), Some(a));

    let read = stale_rows_read(&mut listing, 0..1);
    give_rows(
        &mut listing,
        read,
        &refresh(&[], &[], std::slice::from_ref(a), 1),
    );
    assert_eq!(listing.selected(), None);
    assert!(listing.is_empty());
}

#[test]
fn a_recheck_with_pages_of_arrivals_reaches_the_last_row_and_keeps_the_tail() {
    let held = runs("held", 50, 10_000);
    let arrivals = runs("new", 60, 20_000);
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&held), &[], Some("tail-1"), 1),
    );

    assert!(listing.notice());
    let read = page_read(&mut listing);
    assert_eq!(after(&read.1), None);
    // A whole page of arrivals, all above the rows held: not yet past the
    // last row held, so the recheck goes on.
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&arrivals[..50]), &[], Some("head-1"), 2),
    );
    let read = page_read(&mut listing);
    assert_eq!(after(&read.1), Some(json!("head-1")));
    let mut second = rows_of(&arrivals[50..]);
    second.extend(rows_of(&held[..40]));
    give_page(&mut listing, read, &page(&second, &[], Some("head-2"), 3));
    // The last page meets the last row held, with a late arrival that
    // sorts between two held rows.
    let late = (broca("late"), 9_555);
    let mut third = rows_of(&held[40..45]);
    third.push(row(&late.0, late.1));
    third.extend(rows_of(&held[45..]));
    let read = page_read(&mut listing);
    assert_eq!(after(&read.1), Some(json!("head-2")));
    give_page(&mut listing, read, &page(&third, &[], Some("head-3"), 4));

    let mut expected: Vec<ExecutionKey> = arrivals.iter().map(|(key, _)| key.clone()).collect();
    expected.extend(held[..45].iter().map(|(key, _)| key.clone()));
    expected.push(late.0.clone());
    expected.extend(held[45..].iter().map(|(key, _)| key.clone()));
    assert_eq!(shown(&listing), expected);
    assert_eq!(executions(&listing), 4);
    // The recheck stops at the last row held; the original tail goes on.
    assert_eq!(listing.next_read(), None);
    let end = listing.len();
    listing.in_sight(end - 1..end);
    let read = page_read(&mut listing);
    assert_eq!(after(&read.1), Some(json!("tail-1")));
    let tail = runs("tail", 5, 9_500);
    give_page(&mut listing, read, &page(&rows_of(&tail), &[], None, 5));
    expected.extend(tail.iter().map(|(key, _)| key.clone()));
    assert_eq!(shown(&listing), expected);
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_recheck_that_meets_no_old_row_until_its_end_keeps_both_ends() {
    let old = runs("old", 10, 1_000);
    let mut listing = holding(&old);
    listing.select(Some(old[5].0.clone()));
    assert!(listing.notice());
    let above = runs("above", 50, 5_000);
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&above), &[], Some("head-1"), 2),
    );
    let below = runs("below", 5, 500);
    let read = page_read(&mut listing);
    give_page(&mut listing, read, &page(&rows_of(&below), &[], None, 3));

    let keys =
        |runs: &[(ExecutionKey, i64)]| runs.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
    let mut expected = keys(&above);
    expected.extend(keys(&old));
    expected.extend(keys(&below));
    assert_eq!(shown(&listing), expected);
    assert_eq!(listing.next_read(), None, "the old rows aren't in sight");

    // The old rows the recheck left out are read once they're in sight,
    // and leave.
    listing.in_sight(50..60);
    let read = rows_read(&mut listing);
    assert_eq!(read.1.keys, keys(&old));
    give_rows(&mut listing, read, &refresh(&[], &[], &keys(&old), 3));
    let mut expected = keys(&above);
    expected.extend(keys(&below));
    assert_eq!(shown(&listing), expected);
    assert_eq!(listing.selected(), Some(&below[0].0));
    assert_eq!(listing.next_read(), None);
}

#[test]
fn stale_rows_in_sight_are_read_in_batches_of_at_most_200_once_per_epoch() {
    let held = runs("held", 250, 100_000);
    let mut listing = holding(&held);
    let first = stale_rows_read(&mut listing, 0..250);
    assert_eq!(first.1.keys.len(), MAX_BATCH);
    first.1.params().unwrap();
    let second = rows_read(&mut listing);
    assert_eq!(second.1.keys.len(), 50);
    let mut asked: Vec<ExecutionKey> = first.1.keys.clone();
    asked.extend(second.1.keys.iter().cloned());
    assert_eq!(
        asked,
        held.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>()
    );
    assert_eq!(listing.next_read(), None);
    give_rows(
        &mut listing,
        second,
        &refresh(&rows_of(&held[200..]), &[], &[], 2),
    );
    give_rows(
        &mut listing,
        first,
        &refresh(&rows_of(&held[..200]), &[], &[], 3),
    );
    assert_eq!(listing.len(), 250);
    // Still in sight, read already: a stable frame reads nothing.
    assert!(!listing.in_sight(0..250));
    assert_eq!(listing.next_read(), None);
}

#[test]
fn stale_rows_scrolled_back_into_sight_are_read_once() {
    let first = runs("first", 50, 10_000);
    let second = runs("second", 50, 9_000);
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&first), &[], Some("tail-1"), 1),
    );
    listing.in_sight(49..50);
    let read = page_read(&mut listing);
    give_page(&mut listing, read, &page(&rows_of(&second), &[], None, 1));
    listing.in_sight(60..80);
    assert_eq!(listing.next_read(), None);

    // Scrolled away, a notice comes; the recheck reads every row again but
    // twenty that it leaves out.
    listing.in_sight(0..20);
    assert!(listing.notice());
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&first), &[], Some("head-1"), 2),
    );
    let mut rest = rows_of(&second[..10]);
    rest.extend(rows_of(&second[30..]));
    let read = page_read(&mut listing);
    give_page(&mut listing, read, &page(&rest, &[], None, 2));
    assert_eq!(listing.next_read(), None);

    listing.in_sight(60..80);
    let read = rows_read(&mut listing);
    let left_out: Vec<ExecutionKey> = second[10..30].iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(read.1.keys, left_out);
    give_rows(
        &mut listing,
        read,
        &refresh(&rows_of(&second[10..30]), &[], &[], 2),
    );
    assert_eq!(listing.next_read(), None);
    listing.in_sight(55..85);
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_tail_page_on_its_way_during_a_notice_brings_stale_rows() {
    let first = runs("first", 50, 10_000);
    let second = runs("second", 50, 9_000);
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&first), &[], Some("tail-1"), 1),
    );
    listing.in_sight(49..50);
    let tail = page_read(&mut listing);
    assert!(listing.notice());
    let head = page_read(&mut listing);
    give_page(
        &mut listing,
        head,
        &page(&rows_of(&first), &[], Some("head-1"), 2),
    );
    give_page(&mut listing, tail, &page(&rows_of(&second), &[], None, 1));
    // The totals are the later request's.
    assert_eq!(executions(&listing), 2);
    listing.in_sight(50..70);
    let read = rows_read(&mut listing);
    let delivered_late: Vec<ExecutionKey> =
        second[..20].iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(read.1.keys, delivered_late);
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_notice_rechecks_even_when_it_repeats_the_last_revision() {
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    let last_page = edited(sample!("list-first-page"), |frame| {
        frame["result"]["next"] = Value::Null;
    });
    give_page(&mut listing, read, &last_page);
    listing.in_sight(0..2);
    assert_eq!(listing.next_read(), None, "an idle watch reads nothing");
    for _ in 0..2 {
        assert!(listing.notice());
        let read = page_read(&mut listing);
        assert_eq!(after(&read.1), None);
        let applied = give_page(&mut listing, read, &last_page);
        assert!(!applied.changed);
        assert_eq!(listing.next_read(), None);
    }
}

#[test]
fn a_recheck_inserts_a_new_equal_time_row_before_the_old_page_boundary() {
    let first = broca("a");
    let new = broca("z");
    let mut listing = holding(&[(first.clone(), 500)]);
    listing.notice();
    let head = page_read(&mut listing);
    give_page(
        &mut listing,
        head,
        &page(&[row(&new, 500)], &[], Some("next"), 2),
    );
    let continuation = page_read(&mut listing);
    give_page(
        &mut listing,
        continuation,
        &page(&[row(&first, 500)], &[], None, 2),
    );
    assert_eq!(shown(&listing), [new, first]);
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_visible_stale_row_does_not_wait_for_a_quiet_watch() {
    let held = runs("held", 3, 1_000);
    let mut listing = holding(&held);
    listing.in_sight(1..2);
    assert!(listing.notice());
    let head = page_read(&mut listing);
    // More notices can keep the head busy indefinitely. A row outside
    // the first page still has to get its one refresh for this epoch.
    let refresh = rows_read(&mut listing);
    assert_eq!(refresh.1.keys, [held[1].0.clone()]);
    assert_eq!(listing.next_read(), None);
    give_page(
        &mut listing,
        head,
        &page(&rows_of(&held[..1]), &[], Some("head-2"), 3),
    );
    assert!(listing.notice());
    assert_eq!(after(&page_read(&mut listing).1), Some(json!("head-2")));
}

#[test]
fn an_old_rows_error_does_not_stop_a_newer_successful_refresh() {
    let held = runs("held", 2, 1_000);
    let mut listing = holding(&held);
    let late = stale_rows_read(&mut listing, 0..2);
    let recent = stale_rows_read(&mut listing, 0..2);
    give_rows(&mut listing, recent, &refresh(&rows_of(&held), &[], &[], 2));
    listing.apply_rows(late.0, Err(Failure::Transport("old link closed".into())));
    assert_eq!(
        listing.failure(),
        None,
        "a stale error replaced the new result"
    );
    assert_eq!(listing.next_read(), None);
    assert_eq!(executions(&listing), 2);
}

#[test]
fn a_replacement_outside_the_filter_and_its_retirement_can_arrive_together() {
    let held = runs("held", 2, 1_000);
    let [old, group] = [&held[0].0, &held[1].0];
    let mut listing = holding(&held);
    let read = stale_rows_read(&mut listing, 0..2);
    give_rows(
        &mut listing,
        read,
        &refresh(
            &[],
            &[retirement(old, group)],
            std::slice::from_ref(group),
            0,
        ),
    );
    assert!(listing.is_empty());
    assert_eq!(listing.next_read(), None);
}

#[test]
fn replies_out_of_order_never_take_rows_or_totals_back() {
    let held = runs("held", 1, 1_000);
    let key = &held[0].0;
    let mut listing = holding(&held);
    let older = stale_rows_read(&mut listing, 0..1);
    let newer = stale_rows_read(&mut listing, 0..1);
    let ended = |at: i64| {
        let mut row = row(key, 1_000);
        row["ended_at_ms"] = json!(at);
        row
    };
    give_rows(&mut listing, newer, &refresh(&[ended(999)], &[], &[], 3));
    let applied = give_rows(&mut listing, older, &refresh(&[ended(111)], &[], &[], 2));
    assert!(!applied.changed);
    assert_eq!(listing.row(key).unwrap().ended_at_ms, Some(999));
    assert_eq!(executions(&listing), 3);
}

#[test]
fn an_earlier_refresh_cannot_undo_a_newer_retirement_or_selection() {
    let held = runs("held", 3, 1_000);
    let [k, t, u] = [&held[0].0, &held[1].0, &held[2].0];
    let mut listing = holding(&held);
    listing.select(Some(k.clone()));
    let earlier = stale_rows_read(&mut listing, 0..3);

    // A newer recheck confirms the job that took K over.
    assert!(listing.reconnected());
    let group = job(JobKind::Worker, "group");
    let mut replacement = row(&group, 2_000);
    replacement["replaces"] = json!([k]);
    let read = page_read(&mut listing);
    give_page(&mut listing, read, &page(&[replacement], &[], None, 5));
    assert_eq!(shown(&listing), [group.clone(), t.clone(), u.clone()]);
    assert_eq!(listing.selected(), Some(&group));
    // Then the person picks T.
    assert!(listing.select(Some(t.clone())));

    // The earlier refresh still has K and says T left: neither K's return
    // nor T's departure is taken from it.
    let applied = give_rows(
        &mut listing,
        earlier,
        &refresh(&rows_of(&held[..1]), &[], std::slice::from_ref(t), 4),
    );
    assert_eq!(applied, Applied::default());
    assert_eq!(shown(&listing), [group.clone(), t.clone(), u.clone()]);
    assert_eq!(listing.selected(), Some(t));
    assert_eq!(executions(&listing), 5);

    // A refresh asked after that choice can take T away.
    let read = rows_read(&mut listing);
    assert_eq!(read.1.keys, [t.clone(), u.clone()]);
    give_rows(
        &mut listing,
        read,
        &refresh(&[], &[], std::slice::from_ref(t), 6),
    );
    assert_eq!(shown(&listing), [group, u.clone()]);
    assert_eq!(listing.selected(), Some(u));
}

#[test]
fn a_refused_cursor_restarts_its_walk_once_without_clearing_the_rows() {
    let first_page = sample!("list-first-page");
    let recorded: Value = serde_json::from_slice(first_page).unwrap();
    let cursor = recorded["result"]["next"].clone();
    let stale = || refused_body(sample!("list-mismatched-cursor"));
    for restart in ["gives the refused cursor again", "is refused again"] {
        let mut listing = Listing::new(scope());
        let read = page_read(&mut listing);
        give_page(&mut listing, read, first_page);
        listing.in_sight(0..2);
        let read = page_read(&mut listing);
        assert_eq!(after(&read.1), Some(cursor.clone()));
        let applied = listing.apply_page(read.0, Err(stale()));
        assert_eq!(applied, Applied::default());
        assert_eq!(shown(&listing), [broca("paging-newer"), broca("end-first")]);
        assert_eq!(listing.failure(), None);

        // A fresh first page, sent once.
        let read = page_read(&mut listing);
        assert_eq!(after(&read.1), None, "{restart}");
        assert_eq!(listing.next_read(), None);
        if restart == "gives the refused cursor again" {
            give_page(&mut listing, read, first_page);
        } else {
            let other = edited(first_page, |frame| frame["result"]["next"] = json!("fresh"));
            give_page(&mut listing, read, &other);
            let read = page_read(&mut listing);
            assert_eq!(after(&read.1), Some(json!("fresh")));
            listing.apply_page(read.0, Err(stale()));
        }
        assert!(listing.stopped(), "{restart}");
        assert_eq!(listing.failure(), Some(&stale()));
        assert_eq!(shown(&listing), [broca("paging-newer"), broca("end-first")]);
        // Nothing but Try again reads again.
        assert_eq!(listing.next_read(), None);
        assert!(!listing.notice());
        assert!(!listing.reconnected());
        assert_eq!(listing.next_read(), None, "{restart}");
        assert!(listing.try_again());
        let read = page_read(&mut listing);
        assert_eq!(after(&read.1), None);
        assert_eq!(listing.failure(), None);
    }
}

fn refused_body(body: &[u8]) -> Failure {
    super::refused(body)
}

#[test]
fn other_refusals_stop_every_read_and_keep_what_is_shown() {
    let failures = [
        refused_body(sample!("list-range-too-large")),
        refused("malformed"),
        refused("not_permitted"),
        refused("invalid_range"),
        // On a first page an invalid request can't be a stale cursor.
        refused("invalid_request"),
        Failure::Unreadable("a runs list this app can’t read".into()),
    ];
    for failure in failures {
        let mut listing = Listing::new(scope());
        let read = page_read(&mut listing);
        assert!(listing.apply_page(read.0, Err(failure.clone())).changed);
        assert!(listing.stopped());
        assert_eq!(listing.failure(), Some(&failure));
        assert_eq!(listing.totals(), None);
        assert!(!listing.notice());
        assert!(!listing.reconnected());
        assert_eq!(listing.next_read(), None, "{failure:?}");
    }

    // A refused refresh stops too, keeping the rows and totals.
    let held = runs("held", 2, 1_000);
    let mut listing = holding(&held);
    let read = stale_rows_read(&mut listing, 0..2);
    listing.apply_rows(read.0, Err(refused_body(sample!("rows-too-many-keys"))));
    assert!(listing.stopped());
    assert_eq!(listing.len(), 2);
    assert_eq!(executions(&listing), 1);
    assert!(!listing.notice());
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_damaged_runs_list_heals_on_the_next_watch_read() {
    let held = runs("held", 2, 1_000);
    let damage = crate::wire::DamagedRead::from_refusal(
        "astrocyte",
        "store_damaged",
        "The run ledger is damaged.",
    )
    .unwrap();
    for (mut listing, rows_before) in [(Listing::new(scope()), 0), (holding(&held), 2)] {
        assert!(listing.notice());
        let read = page_read(&mut listing);
        assert!(
            listing
                .apply_page(read.0, Err(Failure::Damaged(damage.clone())))
                .changed
        );
        assert_eq!(listing.next_read(), None);
        assert_eq!(listing.len(), rows_before);

        assert!(listing.reconnected());
        let read = page_read(&mut listing);
        assert_eq!(after(&read.1), None);
        assert_eq!(listing.failure(), Some(&Failure::Damaged(damage.clone())));
        assert_eq!(listing.next_read(), None);
        give_page(&mut listing, read, &page(&rows_of(&held), &[], None, 1));
        assert_eq!(listing.failure(), None);
        assert_eq!(listing.len(), 2);
    }
}

#[test]
fn a_range_the_service_would_refuse_is_never_sent() {
    let mut too_long = scope();
    too_long.query.range.to_ms = MAX_SPAN_MS + 1;
    let mut listing = Listing::new(too_long);
    assert_eq!(listing.next_read(), None);
    assert_eq!(
        listing.failure(),
        Some(&Failure::NotSent(RequestError::RangeTooLong))
    );
    assert!(listing.stopped());
    assert!(!listing.notice());
    assert_eq!(listing.next_read(), None);
}

#[test]
fn an_unanswered_page_is_shown_and_not_sent_again_by_itself() {
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(&mut listing, read, sample!("list-first-page"));
    listing.in_sight(0..2);
    let read = page_read(&mut listing);
    let lost = Failure::Transport("the route closed".into());
    assert!(listing.apply_page(read.0, Err(lost.clone())).changed);
    assert_eq!(listing.failure(), Some(&lost));
    assert!(!listing.stopped());
    assert_eq!(listing.next_read(), None);
    // A notice rechecks from the top; the tail waits for a reconnect.
    assert!(listing.notice());
    let read = page_read(&mut listing);
    assert_eq!(after(&read.1), None);
    give_page(&mut listing, read, sample!("list-first-page"));
    assert_eq!(listing.failure(), None);
    assert_eq!(listing.next_read(), None);
    assert!(listing.reconnected());
    let head = page_read(&mut listing);
    assert_eq!(after(&head.1), None);
    let tail = page_read(&mut listing);
    assert!(after(&tail.1).is_some());
}

#[test]
fn replies_for_another_visit_or_scope_are_ignored_with_their_totals() {
    let mut listing = Listing::new(scope());
    let old = page_read(&mut listing);
    listing.visit(scope());
    assert_eq!(
        give_page(&mut listing, old, sample!("list-first-page")),
        Applied::default()
    );
    assert!(listing.is_empty());
    assert_eq!(listing.totals(), None);
    let read = page_read(&mut listing);
    give_page(&mut listing, read, sample!("list-first-page"));
    assert_eq!(listing.len(), 2);

    // The same scope keeps its rows on a new visit; another one doesn't.
    listing.visit(scope());
    assert_eq!(listing.len(), 2);
    let mut unmanaged = scope();
    unmanaged.query.include_unmanaged = true;
    let stale = page_read(&mut listing);
    listing.visit(unmanaged);
    assert!(listing.is_empty());
    assert_eq!(listing.totals(), None);
    assert_eq!(
        give_page(&mut listing, stale, sample!("list-first-page")),
        Applied::default()
    );

    // Another daemon is another scope; a left window takes nothing.
    let read = page_read(&mut listing);
    listing.visit(Scope {
        connection: 8,
        ..listing.scope().clone()
    });
    assert_eq!(
        give_page(&mut listing, read, sample!("list-first-page")),
        Applied::default()
    );
    let read = page_read(&mut listing);
    listing.leave();
    assert_eq!(listing.next_read(), None);
    assert_eq!(
        give_page(&mut listing, read, sample!("list-first-page")),
        Applied::default()
    );
    assert!(listing.is_empty());
}

#[test]
fn a_page_without_execution_rows_keeps_earlier_and_unmanaged_groups() {
    let mut scope = scope();
    scope.query.include_unmanaged = true;
    let mut listing = Listing::new(scope);
    let read = page_read(&mut listing);
    let first = edited(sample!("list-with-unmanaged"), |frame| {
        frame["result"]["next"] = json!("tail-1");
    });
    give_page(&mut listing, read, &first);
    assert_eq!(listing.len(), 3);
    listing.in_sight(0..3);
    let read = page_read(&mut listing);
    let empty = edited(sample!("list-with-unmanaged"), |frame| {
        frame["result"]["rows"] = json!([]);
    });
    give_page(&mut listing, read, &empty);
    assert_eq!(listing.len(), 3);
    let totals = listing.totals().unwrap();
    assert_eq!(totals.earlier_calls.as_ref().map(Vec::len), Some(1));
    assert_eq!(totals.unmanaged.as_ref().map(Vec::len), Some(1));

    // A visit whose only page has no execution rows still has its groups.
    let mut listing = Listing::new(listing.scope().clone());
    let read = page_read(&mut listing);
    give_page(&mut listing, read, &empty);
    assert!(listing.is_empty());
    let totals = listing.totals().unwrap();
    assert_eq!(totals.earlier_calls.as_ref().map(Vec::len), Some(1));
    assert_eq!(totals.unmanaged.as_ref().map(Vec::len), Some(1));
}

#[test]
fn a_cursor_given_twice_in_one_walk_ends_it() {
    let first = runs("first", 2, 1_000);
    let second = runs("second", 2, 900);
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&first), &[], Some("again"), 1),
    );
    listing.in_sight(1..2);
    let read = page_read(&mut listing);
    assert_eq!(after(&read.1), Some(json!("again")));
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&second), &[], Some("again"), 1),
    );
    assert_eq!(listing.len(), 4);
    listing.in_sight(3..4);
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_row_this_app_cannot_read_leaves_the_list_incomplete() {
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    let mut unreadable = row(&broca("unknown-kind"), 100);
    unreadable["key"]["kind"] = json!("flow");
    let rows = [row(&broca("readable"), 200), unreadable];
    give_page(&mut listing, read, &page(&rows, &[], None, 2));
    assert_eq!(shown(&listing), [broca("readable")]);
    assert!(listing.incomplete());
}

#[test]
fn equal_start_times_take_the_services_order_of_tag_and_name() {
    // At one start time the service lists tags, then names, largest first,
    // byte by byte: worker, thalamus, sidekick, seat, broca.
    let worker = job(JobKind::Worker, "a");
    let turn = thalamus("b");
    let sidekick = job(JobKind::Sidekick, "s");
    let seat = job(JobKind::Seat, "q");
    let run = broca("c");
    let held = [
        (worker.clone(), 500),
        (turn.clone(), 500),
        (run.clone(), 500),
    ];
    let mut listing = holding(&held);
    listing.select(Some(run.clone()));
    assert!(listing.notice());
    let read = page_read(&mut listing);
    let mut rows = rows_of(&held[..2]);
    rows.push(row(&sidekick, 500));
    rows.push(row(&run, 500));
    give_page(&mut listing, read, &page(&rows, &[], None, 4));
    assert_eq!(
        shown(&listing),
        [worker.clone(), turn.clone(), sidekick.clone(), run.clone()]
    );

    // A rows reply comes in the order its keys were asked, not sorted: the
    // replacement it confirms still takes its place in the service's order.
    let read = stale_rows_read(&mut listing, 3..4);
    assert_eq!(read.1.keys, std::slice::from_ref(&run));
    give_rows(
        &mut listing,
        read,
        &refresh(&[], &[retirement(&run, &seat)], &[], 4),
    );
    let read = rows_read(&mut listing);
    assert_eq!(read.1.keys, std::slice::from_ref(&seat));
    give_rows(
        &mut listing,
        read,
        &refresh(&[row(&seat, 500)], &[], &[], 4),
    );
    assert_eq!(shown(&listing), [worker, turn, sidekick, seat.clone()]);
    assert_eq!(listing.selected(), Some(&seat));
    assert_eq!(listing.next_read(), None);
}

#[test]
fn a_retirement_and_its_replacements_departure_in_one_reply_remove_the_row() {
    let held = runs("held", 2, 1_000);
    let [retired, other] = [&held[0].0, &held[1].0];
    let replacement = job(JobKind::Worker, "filtered-out");
    let mut listing = holding(&held);
    listing.select(Some(retired.clone()));
    let read = stale_rows_read(&mut listing, 0..1);
    give_rows(
        &mut listing,
        read,
        &refresh(
            &[],
            &[retirement(retired, &replacement)],
            std::slice::from_ref(&replacement),
            1,
        ),
    );
    assert_eq!(shown(&listing), std::slice::from_ref(other));
    assert_eq!(listing.selected(), Some(other));
    assert_eq!(listing.next_read(), None, "nothing left to confirm");
}

#[test]
fn a_pending_retirement_outlasts_an_earlier_refresh() {
    let held = runs("held", 2, 1_000);
    let [retired, other] = [&held[0].0, &held[1].0];
    let replacement = job(JobKind::Worker, "replacement");
    let mut listing = holding(&held);
    listing.select(Some(retired.clone()));
    let earlier = stale_rows_read(&mut listing, 0..2);
    let newer = stale_rows_read(&mut listing, 0..2);
    give_rows(
        &mut listing,
        newer,
        &refresh(&[], &[retirement(retired, &replacement)], &[], 2),
    );
    let confirm = rows_read(&mut listing);
    assert_eq!(confirm.1.keys, std::slice::from_ref(&replacement));

    // The earlier refresh says the row left, retires it elsewhere and has
    // older figures for it: none of that unseats the newer retirement.
    let mut older = row(retired, 1_000);
    older["ended_at_ms"] = json!(1);
    let elsewhere = job(JobKind::Worker, "elsewhere");
    let applied = give_rows(
        &mut listing,
        earlier,
        &refresh(
            &[older],
            &[retirement(retired, &elsewhere)],
            std::slice::from_ref(retired),
            1,
        ),
    );
    assert_eq!(applied, Applied::default());
    assert_eq!(shown(&listing), [retired.clone(), other.clone()]);
    assert_eq!(
        listing.next_read(),
        None,
        "no read for the older replacement"
    );

    give_rows(
        &mut listing,
        confirm,
        &refresh(&[row(&replacement, 1_000)], &[], &[], 2),
    );
    assert_eq!(shown(&listing), [replacement.clone(), other.clone()]);
    assert_eq!(listing.selected(), Some(&replacement));
}

#[test]
fn an_earlier_page_that_brings_the_replacement_confirms_a_newer_retirement() {
    let held = runs("held", 2, 1_000);
    let [retired, other] = [&held[0].0, &held[1].0];
    let replacement = job(JobKind::Worker, "replacement");
    let mut listing = holding(&held);
    listing.select(Some(retired.clone()));
    listing.in_sight(0..2);
    assert!(listing.notice());
    let head = page_read(&mut listing);
    // The rows in sight are refreshed beside the recheck, and that newer
    // read is answered first.
    let newer = rows_read(&mut listing);
    give_rows(
        &mut listing,
        newer,
        &refresh(&[], &[retirement(retired, &replacement)], &[], 2),
    );
    let mut older = row(retired, 1_000);
    older["ended_at_ms"] = json!(1);
    let rows = [older, row(&replacement, 995), row(other, 990)];
    give_page(&mut listing, head, &page(&rows, &[], None, 1));
    assert_eq!(shown(&listing), [replacement.clone(), other.clone()]);
    assert_eq!(listing.selected(), Some(&replacement));
    assert_eq!(executions(&listing), 2);
    assert_eq!(listing.next_read(), None, "the pointer needs no rows read");
}

#[test]
fn only_failures_that_are_over_are_dropped() {
    let held = runs("held", 2, 1_000);
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&held), &[], Some("tail-1"), 1),
    );
    // Two refreshes on the same link: the later one answers every row the
    // earlier one asked for, so the earlier one's lost answer is over.
    listing.in_sight(0..1);
    assert!(listing.notice());
    let head = page_read(&mut listing);
    let earlier = rows_read(&mut listing);
    give_page(&mut listing, head, &page(&[], &[], None, 1));
    assert!(listing.notice());
    let head = page_read(&mut listing);
    let later = rows_read(&mut listing);
    assert_eq!(later.1.keys, earlier.1.keys);
    give_rows(
        &mut listing,
        later,
        &refresh(&rows_of(&held[..1]), &[], &[], 1),
    );
    let lost = Failure::Transport("the route closed".into());
    let applied = listing.apply_rows(earlier.0, Err(lost.clone()));
    assert_eq!(applied, Applied::default());
    assert_eq!(listing.failure(), None);

    // The tail's continuation is current: its lost answer shows.
    give_page(&mut listing, head, &page(&rows_of(&held), &[], None, 1));
    listing.in_sight(1..2);
    let tail = page_read(&mut listing);
    assert_eq!(after(&tail.1), Some(json!("tail-1")));
    assert!(listing.apply_page(tail.0, Err(lost.clone())).changed);
    assert_eq!(listing.failure(), Some(&lost));
}

#[test]
fn reads_asked_before_a_reconnect_or_try_again_neither_show_nor_stop() {
    let held = runs("held", 2, 1_000);
    let mut listing = Listing::new(scope());
    let read = page_read(&mut listing);
    give_page(
        &mut listing,
        read,
        &page(&rows_of(&held), &[], Some("tail-1"), 1),
    );
    listing.in_sight(0..2);
    let tail = page_read(&mut listing);
    assert!(listing.notice());
    let head = page_read(&mut listing);
    let rows = rows_read(&mut listing);

    // The link drops with all three on their way, and they fail on the old
    // link after the reconnect.
    assert!(listing.reconnected());
    let lost = || Failure::Transport("the link closed".into());
    assert_eq!(listing.apply_page(head.0, Err(lost())), Applied::default());
    assert_eq!(listing.apply_page(tail.0, Err(lost())), Applied::default());
    assert_eq!(listing.apply_rows(rows.0, Err(lost())), Applied::default());
    assert_eq!(listing.failure(), None);
    assert!(!listing.stopped());
    // The reconnect's recheck, the tail and the stale rows go out on the
    // new link.
    let head = page_read(&mut listing);
    assert_eq!(after(&head.1), None);
    let tail = page_read(&mut listing);
    assert_eq!(after(&tail.1), Some(json!("tail-1")));
    let earlier = rows_read(&mut listing);
    assert!(listing.notice());
    let current = rows_read(&mut listing);
    assert_eq!(current.1.keys, earlier.1.keys);

    // A refusal of current data still stops every read.
    listing.apply_rows(current.0, Err(refused("invalid_request")));
    assert!(listing.stopped());
    assert_eq!(listing.next_read(), None);

    // Try again starts over, and nothing asked before it can fail or stop
    // it any more.
    assert!(listing.try_again());
    let fresh = page_read(&mut listing);
    assert_eq!(after(&fresh.1), None);
    let late = listing.apply_rows(earlier.0, Err(refused("invalid_request")));
    assert_eq!(late, Applied::default());
    assert_eq!(listing.apply_page(head.0, Err(lost())), Applied::default());
    let late = listing.apply_page(tail.0, Err(refused("invalid_request")));
    assert_eq!(late, Applied::default());
    assert!(!listing.stopped());
    assert_eq!(listing.failure(), None);
    give_page(&mut listing, fresh, &page(&rows_of(&held), &[], None, 1));
    assert_eq!(listing.len(), 2);
}
