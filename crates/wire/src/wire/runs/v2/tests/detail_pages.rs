//! An open detail's pages of calls, over Spending Tracker's two recorded
//! pages of one job. A stand-in for the connection answers each request
//! with the recording made for it and keeps every request it was sent.

use super::*;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2.1/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

mod scoped;

fn paid() -> ExecutionKey {
    job(JobKind::Worker, "bg_sample_paid")
}

/// The list the recordings were read for: two days, no filter.
fn listing() -> Listing {
    Listing::new(Scope {
        connection: 7,
        query: Query {
            range: Range {
                from_ms: 0,
                to_ms: 172_800_000,
            },
            ..query()
        },
    })
}

fn recorded_cursor() -> Value {
    let first: Value = serde_json::from_slice(recording!("detail-job-first")).unwrap();
    first["result"]["next"].clone()
}

/// Stands in for the connection.
#[derive(Default)]
struct Fake {
    sent: Vec<DetailRequest>,
}

impl Fake {
    fn answer(&mut self, request: &DetailRequest) -> Result<Detail, Failure> {
        self.sent.push(request.clone());
        let body = match request.params().unwrap().get("after") {
            None => recording!("detail-job-first"),
            Some(after) => {
                assert_eq!(*after, recorded_cursor());
                recording!("detail-job-next")
            }
        };
        Detail::decode(body, &request.key, request.range)
    }
}

fn read(pages: &mut DetailPages) -> (DetailTicket, DetailRequest) {
    pages.next_read().expect("a detail read")
}

fn deliver(pages: &mut DetailPages, fake: &mut Fake, read: (DetailTicket, DetailRequest)) -> bool {
    let (ticket, request) = read;
    let reply = fake.answer(&request);
    pages.apply(ticket, reply)
}

fn calls(pages: &DetailPages) -> Vec<&str> {
    pages
        .detail()
        .unwrap()
        .items
        .iter()
        .map(|item| item.segment_ref.as_deref().unwrap())
        .collect()
}

/// The first page read, then the calls shown with their end in sight, and
/// the second page asked for and not answered yet.
fn continuing(pages: &mut DetailPages, fake: &mut Fake) -> (DetailTicket, DetailRequest) {
    let first = read(pages);
    assert_eq!(first.1.after, None);
    assert!(deliver(pages, fake, first));
    pages.set_expanded(true);
    pages.set_end_in_sight(true);
    let next = read(pages);
    assert_eq!(next.1.params().unwrap()["after"], recorded_cursor());
    next
}

#[test]
fn the_second_page_is_read_only_while_the_calls_are_shown_and_their_end_is_in_sight() {
    let listing = listing();
    let mut pages = DetailPages::new(&listing, paid());
    let mut fake = Fake::default();
    let first = read(&mut pages);
    assert_eq!(pages.next_read(), None, "one read at a time");
    assert!(deliver(&mut pages, &mut fake, first));
    assert_eq!(calls(&pages), ["sample-covered"]);
    assert!(pages.detail().unwrap().next.is_some());

    // The first page is drawn from what came with the detail; the second
    // waits until the calls are shown and the last one is in sight.
    assert_eq!(pages.next_read(), None);
    pages.set_end_in_sight(true);
    assert_eq!(pages.next_read(), None);
    pages.set_end_in_sight(false);
    pages.set_expanded(true);
    assert_eq!(pages.next_read(), None);
    pages.set_end_in_sight(true);
    let next = read(&mut pages);
    assert_eq!(next.1.params().unwrap()["after"], recorded_cursor());
    assert_eq!(pages.next_read(), None, "one read at a time");
    assert!(deliver(&mut pages, &mut fake, next));
    assert_eq!(calls(&pages), ["sample-covered", "sample-metered"]);
    assert_eq!(pages.detail().unwrap().next, None);
    assert!(pages.expanded());
    assert_eq!(pages.next_read(), None);

    assert_eq!(fake.sent.len(), 2);
    for request in &fake.sent {
        assert_eq!(request.key, paid());
        assert_eq!(request.range, Some(listing.scope().query.range));
        assert_eq!(request.limit, PAGE);
        let params = request.params().unwrap();
        assert_eq!(
            (params["from_ms"].clone(), params["to_ms"].clone()),
            (json!(0), json!(172_800_000))
        );
    }
}

#[test]
fn a_changed_row_reads_the_first_page_again_and_drops_the_old_cursor() {
    let listing = listing();
    let mut pages = DetailPages::new(&listing, paid());
    let mut fake = Fake::default();
    let late = continuing(&mut pages, &mut fake);

    assert!(pages.refresh());
    let again = read(&mut pages);
    assert_eq!(again.1.after, None, "the first page comes before any other");
    assert_eq!(pages.detail().unwrap().next, None);
    // The continuation asked before the change answers late, and is not
    // used, though its key, visit and range are the same.
    let (ticket, request) = late;
    assert!(!pages.apply(ticket, fake.answer(&request)));
    assert_eq!(calls(&pages), ["sample-covered"]);

    assert!(deliver(&mut pages, &mut fake, again));
    assert!(
        pages.expanded(),
        "a refresh of the same row keeps the calls shown"
    );
    let next = read(&mut pages);
    assert_eq!(next.1.params().unwrap()["after"], recorded_cursor());
    assert!(deliver(&mut pages, &mut fake, next));
    assert_eq!(calls(&pages), ["sample-covered", "sample-metered"]);
    assert_eq!(pages.next_read(), None);
}

#[test]
fn try_again_sends_an_unanswered_continuation_once_more() {
    let listing = listing();
    let mut pages = DetailPages::new(&listing, paid());
    let mut fake = Fake::default();
    let (ticket, request) = continuing(&mut pages, &mut fake);
    let lost = Failure::Transport("the route closed".into());
    assert!(pages.apply(ticket, Err(lost.clone())));
    assert_eq!(pages.failure(), Some(&lost));
    assert_eq!(calls(&pages), ["sample-covered"]);
    assert_eq!(pages.next_read(), None, "never sent again by itself");

    assert!(pages.try_again());
    let resent = read(&mut pages);
    assert_eq!(resent.1, request);
    assert_eq!(pages.next_read(), None);
    assert!(deliver(&mut pages, &mut fake, resent));
    assert_eq!(pages.failure(), None);
    assert_eq!(calls(&pages), ["sample-covered", "sample-metered"]);
    assert_eq!(pages.next_read(), None);
}

#[test]
fn after_a_refused_continuation_try_again_reads_the_first_page_and_never_resends_it() {
    let listing = listing();
    let mut pages = DetailPages::new(&listing, paid());
    let mut fake = Fake::default();
    let (ticket, request) = continuing(&mut pages, &mut fake);
    fake.sent.push(request);
    let refusal = refused(sample!("list-mismatched-cursor"));
    assert!(pages.apply(ticket, Err(refusal.clone())));
    assert_eq!(pages.failure(), Some(&refusal));
    assert_eq!(pages.next_read(), None);
    // A row change doesn't ask again after a refusal; only Try again does.
    assert!(!pages.refresh());
    assert_eq!(pages.next_read(), None);

    assert!(pages.try_again());
    let first = read(&mut pages);
    assert_eq!(first.1.after, None);
    assert_eq!(calls(&pages), ["sample-covered"], "kept until it answers");
    // The first page gives the refused cursor again: it isn't sent.
    assert!(deliver(&mut pages, &mut fake, first));
    assert_eq!(pages.failure(), Some(&refusal));
    assert_eq!(pages.next_read(), None);
    let continuations = fake.sent.iter().filter(|request| request.after.is_some());
    assert_eq!(continuations.count(), 1);
}

#[test]
fn a_late_answer_cannot_change_a_closed_or_different_detail() {
    let mut listing = listing();
    let mut pages = DetailPages::new(&listing, paid());
    let mut fake = Fake::default();
    let late = continuing(&mut pages, &mut fake);

    let other = job(JobKind::Worker, "bg_sample_other");
    pages.follow(other.clone());
    assert!(!pages.expanded());
    assert!(pages.detail().is_none());
    let (ticket, request) = late;
    assert!(!pages.apply(ticket, fake.answer(&request)));
    assert!(pages.detail().is_none());
    let first = read(&mut pages);
    assert_eq!((first.1.key.clone(), first.1.after.clone()), (other, None));
    assert_eq!(first.1.range, Some(listing.scope().query.range));

    // A detail closed with its visit: one opened again on the next visit
    // takes nothing the closed one asked for.
    let mut closed = DetailPages::new(&listing, paid());
    let (ticket, request) = read(&mut closed);
    let scope = listing.scope().clone();
    listing.visit(scope);
    let mut reopened = DetailPages::new(&listing, paid());
    let reread = read(&mut reopened);
    assert!(!reopened.apply(ticket, fake.answer(&request)));
    assert!(reopened.detail().is_none());
    assert!(deliver(&mut reopened, &mut fake, reread));
    assert_eq!(calls(&reopened), ["sample-covered"]);
}

#[test]
fn a_retired_execution_answers_not_found_and_the_detail_loses_its_subject() {
    let listing = listing();
    let mut pages = DetailPages::new(&listing, paid());
    let (ticket, _) = read(&mut pages);
    let not_found = Failure::Refused {
        code: Refusal::NotFound,
        message: "no such execution".into(),
    };
    assert!(pages.apply(ticket, Err(not_found)));
    assert!(pages.lost());
    assert!(pages.detail().is_none());
    assert_eq!(pages.key(), &paid());
    assert!(!pages.refresh());
    assert_eq!(pages.next_read(), None);
}
