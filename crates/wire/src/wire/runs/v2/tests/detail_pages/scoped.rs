use super::*;
use crate::wire::analytics::computers::Computers;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn scoped_read(pages: &mut DetailPages) -> (DetailTicket, ScopedDetailRequest) {
    pages.next_scoped_read().expect("a scoped detail read")
}

fn decode(frame: &Value, request: &ScopedDetailRequest) -> Result<ScopedDetail, Failure> {
    ScopedDetail::decode(&serde_json::to_vec(frame).unwrap(), request)
}

// The recorded items and cursor, with computer coverage added for All.
fn paging_reply(recorded: &[u8], computers: Computers) -> Value {
    let mut frame: Value = serde_json::from_slice(recorded).unwrap();
    if computers == Computers::All {
        frame["result"]["computers"] = json!([
            {"computer": COMPUTER, "included": true, "name": null}
        ]);
    }
    frame
}

fn first(computers: Computers) -> Value {
    paging_reply(recording!("detail-job-first"), computers)
}

fn second(computers: Computers) -> Value {
    paging_reply(recording!("detail-job-next"), computers)
}

fn scoped_listing(computers: Computers) -> Listing {
    Listing::new_scoped(listing().scope().clone(), computers)
}

#[test]
fn scoped_pages_follow_sight_and_keep_their_own_coverage() {
    for computers in [Computers::This, Computers::All] {
        let listing = scoped_listing(computers);
        let mut pages = DetailPages::new(&listing, paid());
        assert_eq!(pages.computers(), computers);
        if computers == Computers::All {
            assert_eq!(pages.next_read(), None, "no All request via the local API");
        }
        let (ticket, request) = scoped_read(&mut pages);
        let mut expected = json!({
            "v": 2, "key": paid(), "limit": PAGE, "from_ms": 0, "to_ms": 172_800_000
        });
        if computers == Computers::All {
            expected["computers"] = json!("fleet");
            let local = Detail::decode(
                recording!("detail-job-first"),
                &paid(),
                Some(listing.scope().query.range),
            );
            assert!(!pages.apply(ticket.clone(), local));
            assert!(pages.reading(), "a local answer must not clear an All read");
        }
        assert_eq!(request.params().unwrap(), expected);
        assert_eq!(pages.next_scoped_read(), None, "one read at a time");
        assert!(pages.apply_scoped(ticket, decode(&first(computers), &request)));
        assert_eq!(calls(&pages), ["sample-covered"]);
        assert_eq!(pages.coverage().is_some(), computers == Computers::All);

        pages.set_end_in_sight(true);
        assert_eq!(pages.next_scoped_read(), None, "the calls are hidden");
        pages.set_end_in_sight(false);
        pages.set_expanded(true);
        assert_eq!(pages.next_scoped_read(), None, "the end is off screen");
        pages.set_end_in_sight(true);
        let (ticket, request) = scoped_read(&mut pages);
        expected["after"] = recorded_cursor();
        assert_eq!(request.params().unwrap(), expected);
        assert_eq!(pages.next_scoped_read(), None, "one read at a time");

        let mut reply = second(computers);
        if computers == Computers::All {
            reply["result"]["computers"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "computer": B, "included": false, "name": "Studio", "reason": "busy"
                }));
        }
        let reply = decode(&reply, &request).unwrap();
        let coverage = reply.coverage().cloned();
        assert!(pages.apply_scoped(ticket, Ok(reply)));
        assert_eq!(calls(&pages), ["sample-covered", "sample-metered"]);
        assert!(pages.detail().unwrap().all_items_read());
        assert!(pages.expanded());
        assert_eq!(pages.coverage(), coverage.as_ref());
        assert_eq!(
            pages.coverage().is_some_and(|coverage| coverage.partial()),
            computers == Computers::All
        );
        assert_eq!(listing.coverage(), None);
        assert_eq!(pages.next_scoped_read(), None);
    }
}

#[test]
fn scoped_obsolete_opening_and_retired_visit_cannot_answer_a_new_detail() {
    let mut listing = scoped_listing(Computers::All);
    let row = paid();
    for retire_visit in [false, true] {
        let mut old = DetailPages::new(&listing, row.clone());
        let (old_ticket, old_request) = scoped_read(&mut old);
        let old_reply = decode(&first(Computers::All), &old_request).unwrap();
        if retire_visit {
            listing.leave();
            listing.visit_scoped(listing.scope().clone(), Computers::All);
        }
        let mut pages = DetailPages::new(&listing, row.clone());
        assert!(!pages.apply_scoped(old_ticket.clone(), Ok(old_reply.clone())));
        assert!(!pages.reading());
        assert!(pages.detail().is_none());

        let (ticket, request) = scoped_read(&mut pages);
        assert_eq!(request, old_request, "only the opening or visit changed");
        assert!(!pages.apply_scoped(old_ticket, Ok(old_reply)));
        assert!(pages.reading());
        assert!(pages.detail().is_none());
        assert!(pages.coverage().is_none());
        assert!(pages.apply_scoped(ticket, decode(&first(Computers::All), &request)));
        assert_eq!(calls(&pages), ["sample-covered"]);
    }
}

#[test]
fn scoped_old_cursor_cannot_append_to_a_refreshed_detail() {
    let listing = scoped_listing(Computers::All);
    let mut pages = DetailPages::new(&listing, paid());
    let (ticket, request) = scoped_read(&mut pages);
    assert!(pages.apply_scoped(ticket, decode(&first(Computers::All), &request)));
    pages.set_expanded(true);
    pages.set_end_in_sight(true);
    let (old_ticket, old_request) = scoped_read(&mut pages);
    let old_reply = decode(&second(Computers::All), &old_request).unwrap();
    let coverage = pages.coverage().cloned();

    assert!(pages.refresh());
    assert!(!pages.apply_scoped(old_ticket.clone(), Ok(old_reply.clone())));
    assert_eq!(calls(&pages), ["sample-covered"]);
    assert_eq!(pages.coverage(), coverage.as_ref());
    assert!(pages.current().is_none());

    let (ticket, request) = scoped_read(&mut pages);
    let mut reply = first(Computers::All);
    reply["result"]["next"] = json!("new-cursor");
    assert!(pages.apply_scoped(ticket, decode(&reply, &request)));
    let (ticket, request) = scoped_read(&mut pages);
    assert_eq!(request.params().unwrap()["after"], "new-cursor");
    assert!(!pages.apply_scoped(old_ticket, Ok(old_reply.clone())));
    assert!(
        !pages.apply_scoped(ticket.clone(), Ok(old_reply)),
        "even with the new ticket, a reply decoded for the old cursor cannot append"
    );
    assert!(pages.reading());
    assert_eq!(calls(&pages), ["sample-covered"]);
    assert_eq!(pages.coverage(), coverage.as_ref());

    assert!(pages.apply_scoped(ticket, decode(&second(Computers::All), &request)));
    assert_eq!(calls(&pages), ["sample-covered", "sample-metered"]);
    assert_eq!(pages.next_scoped_read(), None);
}

fn exchanges(name: &str) -> Vec<Value> {
    let recording: Value = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/analytics-fleet-v1/cases.json"
    )))
    .unwrap();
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

#[test]
fn scoped_recorded_detail_rejects_the_other_owner_and_keeps_the_held_selection() {
    let mut listing = Listing::new_scoped(
        Scope {
            connection: 7,
            query: Query {
                range: Range {
                    from_ms: 0,
                    to_ms: 3_600_000,
                },
                ..query()
            },
        },
        Computers::All,
    );
    for exchange in exchanges("runs-interleaved-two-page-walk-with-tie") {
        let Some(ScopedRead::Page(ticket, request)) = listing.next_scoped_read() else {
            panic!("a list read is due");
        };
        let body = serde_json::to_vec(&exchange["reply"]).unwrap();
        let page = ScopedListPage::decode(&body, &request).unwrap();
        assert!(
            listing
                .apply_scoped_page(ticket, Ok(page), &mut |_| {})
                .changed
        );
        listing.in_sight(0..listing.len());
    }
    let exchange = &exchanges("runs-forwarded-detail")[0];
    let mut peer = broca("same-start");
    peer.computer = B.into();
    let local = ExecutionKey {
        computer: A.into(),
        ..peer.clone()
    };
    assert!(listing.select(Some(local.clone())));
    assert!(listing.open(Some(local.clone())));
    let mut wrong = DetailPages::new(&listing, local.clone());
    let (ticket, request) = scoped_read(&mut wrong);
    let mut right = DetailPages::new(&listing, peer.clone());
    let (peer_ticket, peer_request) = scoped_read(&mut right);
    let reply = &exchange["reply"];
    let peer_reply = decode(reply, &peer_request).unwrap();
    assert!(!wrong.apply_scoped(ticket.clone(), Ok(peer_reply.clone())));
    assert!(wrong.reading());
    assert!(wrong.detail().is_none());
    let invalid = decode(reply, &request);
    assert!(matches!(&invalid, Err(Failure::Unreadable(why)) if why.contains("another execution")));
    assert!(wrong.apply_scoped(ticket, invalid));
    wrong.set_expanded(true);
    wrong.set_end_in_sight(true);
    assert_eq!(wrong.next_scoped_read(), None, "no page from another owner");
    assert!(wrong.detail().is_none());
    assert!(wrong.coverage().is_none());
    assert_eq!(listing.selected(), Some(&local));
    assert_eq!(listing.opened(), Some(&local));

    assert!(listing.select(Some(peer.clone())));
    assert!(listing.open(Some(peer.clone())));
    let mut expected = exchange["request"]["params"].clone();
    expected["from_ms"] = json!(0);
    expected["to_ms"] = json!(3_600_000);
    expected["limit"] = json!(PAGE);
    let (op, params) = prepare_detail_scoped(&peer_request).unwrap();
    assert_eq!(params, expected);
    let (target, _, _) = crate::wire::request(op, &params);
    assert_eq!(
        target,
        subc_protocol::RouteTarget::ManagementSurface {
            module_id: "astrocyte".into(),
        }
    );
    assert!(right.apply_scoped(peer_ticket, Ok(peer_reply)));
    assert_eq!(right.detail().unwrap().row.key, peer);
    assert_eq!(calls(&right), ["same-start"]);
    assert_eq!(listing.selected(), Some(&peer));
    assert_eq!(listing.opened(), Some(&peer));
    assert!(right.coverage().unwrap().includes(B));
    assert_ne!(
        right.coverage(),
        listing.coverage(),
        "list coverage has revisions"
    );
    assert_eq!(right.next_scoped_read(), None);
}

#[test]
fn a_late_continuation_cannot_cross_a_return_to_the_same_computer_and_cursor() {
    let listing = scoped_listing(Computers::All);
    let mut pages = DetailPages::new(&listing, paid());
    let start = |pages: &mut DetailPages| {
        let (ticket, request) = scoped_read(pages);
        assert!(request.params().unwrap().get("after").is_none());
        assert!(pages.apply_scoped(ticket, decode(&first(Computers::All), &request)));
        pages.set_expanded(true);
        pages.set_end_in_sight(true);
        scoped_read(pages)
    };
    let (old, request) = start(&mut pages);
    let mut other = paid();
    other.computer = B.to_owned();
    assert_ne!(other, paid());
    pages.follow(other);
    let (peer, _) = scoped_read(&mut pages);
    pages.follow(paid());
    let (fresh, same_request) = start(&mut pages);
    assert_eq!(request, same_request);
    assert_eq!(request.params().unwrap()["after"], recorded_cursor());
    assert!(!pages.apply_scoped(peer, Err(Failure::Transport("other computer".into()))));
    assert!(!pages.apply_scoped(old, decode(&second(Computers::All), &request)));
    assert!(pages.reading());
    assert!(pages.failure().is_none());
    assert_eq!(calls(&pages), ["sample-covered"]);
    assert!(pages.apply_scoped(fresh, decode(&second(Computers::All), &same_request)));
    assert_eq!(calls(&pages), ["sample-covered", "sample-metered"]);
    assert!(pages.next_scoped_read().is_none());
}

#[test]
fn scoped_transport_retry_keeps_earlier_calls_and_resends_only_on_request() {
    let listing = scoped_listing(Computers::All);
    let mut pages = DetailPages::new(&listing, paid());
    let (ticket, request) = scoped_read(&mut pages);
    assert!(pages.apply_scoped(ticket, decode(&first(Computers::All), &request)));
    let first_number = pages.current().unwrap().0;
    let coverage = pages.coverage().cloned();
    pages.set_expanded(true);
    pages.set_end_in_sight(true);
    let (ticket, request) = scoped_read(&mut pages);
    let failure = Failure::Transport("the route closed".into());
    assert!(pages.apply_scoped(ticket.clone(), Err(failure.clone())));
    assert_eq!(pages.failure(), Some(&failure));
    assert_eq!(calls(&pages), ["sample-covered"]);
    assert_eq!(pages.coverage(), coverage.as_ref());
    assert_eq!(pages.next_scoped_read(), None);

    assert!(pages.try_again());
    let (retry, resent) = scoped_read(&mut pages);
    assert_eq!(resent, request);
    let reply = decode(&second(Computers::All), &request).unwrap();
    assert!(!pages.apply_scoped(ticket, Ok(reply.clone())));
    assert!(pages.reading());
    assert!(pages.apply_scoped(retry, Ok(reply)));
    assert_eq!(pages.current().unwrap().0, first_number);
    assert_eq!(calls(&pages), ["sample-covered", "sample-metered"]);
    assert_eq!(pages.failure(), None);
    assert_eq!(pages.next_scoped_read(), None);
}

#[test]
fn scoped_invalid_continuation_does_not_authorize_another_page() {
    let listing = scoped_listing(Computers::All);
    let mut pages = DetailPages::new(&listing, paid());
    let (ticket, request) = scoped_read(&mut pages);
    assert!(pages.apply_scoped(ticket, decode(&first(Computers::All), &request)));
    let coverage = pages.coverage().cloned();
    pages.set_expanded(true);
    pages.set_end_in_sight(true);
    let (ticket, request) = scoped_read(&mut pages);
    let mut unreadable = second(Computers::All);
    unreadable["result"]["next"] = json!("");
    let reply = decode(&unreadable, &request);
    assert!(matches!(&reply, Err(Failure::Unreadable(_))));
    assert!(pages.apply_scoped(ticket, reply));
    assert_eq!(calls(&pages), ["sample-covered"]);
    assert_eq!(pages.coverage(), coverage.as_ref());
    assert_eq!(pages.next_scoped_read(), None);

    assert!(pages.try_again());
    let (ticket, request) = scoped_read(&mut pages);
    assert!(request.params().unwrap().get("after").is_none());
    let mut partial = second(Computers::All);
    partial["result"]["items"]
        .as_array_mut()
        .unwrap()
        .push(json!(false));
    assert!(pages.apply_scoped(ticket, decode(&partial, &request)));
    assert_eq!(calls(&pages), ["sample-metered"]);
    let detail = pages.detail().unwrap();
    assert_eq!(detail.skipped, 1);
    assert!(!detail.all_items_read());
    assert_eq!(pages.next_scoped_read(), None);
}
