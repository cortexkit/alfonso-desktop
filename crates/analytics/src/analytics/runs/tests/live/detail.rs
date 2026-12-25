//! Exercise the handoff between a window's list and the detail it opened.

use super::*;
use crate::wire::runs::v2::{Detail, DetailRequest, DetailTicket, ExecutionKey, Failure, Refusal};

const PERIOD: Range = Range {
    from_ms: 0,
    to_ms: 172_800_000,
};

fn open_list(body: &[u8]) -> Live<u8> {
    let mut live = Live::default();
    live.sync(vec![(1, shown(PERIOD))], LINK);
    let [(id, page)]: [_; 1] = live.reads().try_into().unwrap();
    assert!(answer(&mut live, id, page, body));
    assert!(live.detail_reads().is_empty());
    live
}

fn keys(live: &Live<u8>) -> Vec<ExecutionKey> {
    live.window(&1)
        .unwrap()
        .listing()
        .unwrap()
        .rows()
        .map(|row| row.key.clone())
        .collect()
}

fn one(live: &mut Live<u8>) -> (DetailTicket, DetailRequest) {
    let [(id, ticket, request)]: [_; 1] = live.detail_reads().try_into().unwrap();
    assert_eq!(id, 1);
    assert_eq!(request.range, Some(PERIOD));
    assert!(live.detail_reads().is_empty());
    (ticket, request)
}

fn gone() -> Result<Detail, Failure> {
    Err(Failure::Refused {
        code: Refusal::NotFound,
        message: "no such execution".into(),
    })
}

#[test]
fn only_the_confirmed_job_takes_over_an_open_detail() {
    let mut live = open_list(sample!("list-first-page"));
    let key = keys(&live)[0].clone();
    let window = live.window_mut(1);
    assert!(window.open_detail(key.clone()));
    assert!(window.expand_calls(true));
    window.in_sight(0..2);
    let (old, request) = one(&mut live);
    assert_eq!(request.key, key);
    let [(id, tail)]: [_; 1] = live.reads().try_into().unwrap();
    assert!(answer(
        &mut live,
        id,
        tail,
        sample!("list-next-page-retired")
    ));
    let job = keys(&live)[1].clone();
    assert_ne!(job, key);
    let window = live.window(&1).unwrap();
    assert_eq!(window.listing().unwrap().selected(), Some(&job));
    assert_eq!(window.detail().unwrap().key(), &job);
    assert!(!window.detail().unwrap().expanded());
    assert!(!live.apply_detail(&1, old, gone()));
    let (_, fresh) = one(&mut live);
    assert_eq!(fresh.key, job);
    assert!(fresh.after.is_none());
}

#[test]
fn closing_reopening_and_changing_the_list_retire_pending_calls() {
    let mut live = open_list(recording!("list-money"));
    let key = keys(&live)[1].clone();
    assert!(live.window_mut(1).open_detail(key.clone()));
    let (first, request) = one(&mut live);
    let page = Detail::decode(recording!("detail-job-first"), &request.key, request.range).unwrap();
    assert!(page.next.is_some());
    assert!(live.apply_detail(&1, first, Ok(page.clone())));
    assert!(live.detail_reads().is_empty());
    assert!(live.window_mut(1).expand_calls(true));
    assert!(live.detail_reads().is_empty());
    assert!(live.window_mut(1).calls_end_in_sight(true));
    let (tail, next) = one(&mut live);
    assert_eq!(next.after, page.next);
    let continuation =
        Detail::decode(recording!("detail-job-next"), &next.key, next.range).unwrap();

    live.notice();
    let [(id, head)]: [_; 1] = live.reads().try_into().unwrap();
    let mut body: Value = serde_json::from_slice(recording!("list-money")).unwrap();
    body["result"]["rows"][1]["title"] = json!("Updated title");
    assert!(answer(
        &mut live,
        id,
        head,
        &serde_json::to_vec(&body).unwrap()
    ));
    assert!(!live.apply_detail(&1, tail, Ok(continuation)));
    let pages = live.window(&1).unwrap().detail().unwrap();
    assert!(pages.expanded());
    assert_eq!(pages.detail().unwrap().items, page.items);
    assert!(pages.detail().unwrap().next.is_none());
    let (refresh, request) = one(&mut live);
    assert!(request.after.is_none());
    assert!(live.window_mut(1).close_detail());
    assert!(live.window_mut(1).open_detail(key.clone()));
    let (reopened, request) = one(&mut live);
    assert_eq!(request.key, key);
    assert!(!live.apply_detail(&1, refresh, gone()));
    assert!(live.window_mut(1).apply(Default::default()));
    assert!(!live.apply_detail(&1, reopened, Ok(page)));
    assert!(live.window(&1).unwrap().detail().is_none());
    assert!(
        live.window(&1)
            .unwrap()
            .listing()
            .unwrap()
            .opened()
            .is_none()
    );
    assert!(live.detail_reads().is_empty());
}

#[test]
fn a_discarded_cursor_is_not_the_end_of_the_pricing_evidence() {
    use crate::analytics::runs::{cost::Pricing, detail::whole_pricing};
    let mut live = open_list(recording!("list-money"));
    let key = keys(&live)[1].clone();
    let window = live.window_mut(1);
    assert!(window.open_detail(key));
    assert!(window.expand_calls(true));
    let (ticket, request) = one(&mut live);
    let first =
        Detail::decode(recording!("detail-job-first"), &request.key, request.range).unwrap();
    let mut last =
        Detail::decode(recording!("detail-job-next"), &request.key, request.range).unwrap();
    let pricing = |live: &Live<u8>| {
        whole_pricing(live.window(&1).unwrap().detail().unwrap().detail().unwrap())
    };
    assert!(live.apply_detail(&1, ticket, Ok(first.clone())));
    assert_eq!(pricing(&live), None);

    // A changed row invalidates the first walk without finishing it.
    live.notice();
    let [(id, head)]: [_; 1] = live.reads().try_into().unwrap();
    let mut body: Value = serde_json::from_slice(recording!("list-money")).unwrap();
    body["result"]["rows"][1]["title"] = json!("Change during paging");
    assert!(answer(
        &mut live,
        id,
        head,
        &serde_json::to_vec(&body).unwrap()
    ));
    assert_eq!(pricing(&live), None, "refresh left only the first page");
    let (ticket, _) = one(&mut live);
    assert!(live.apply_detail(&1, ticket, Ok(first.clone())));
    assert!(live.window_mut(1).calls_end_in_sight(true));
    let (ticket, _) = one(&mut live);
    last.next = first.next.clone();
    assert!(live.apply_detail(&1, ticket, Ok(last.clone())));
    assert!(live.detail_reads().is_empty());
    assert_eq!(
        pricing(&live),
        None,
        "the service repeated a cursor rather than ending the list"
    );

    assert!(live.window_mut(1).close_detail());
    assert!(live.window_mut(1).open_detail(request.key));
    let (ticket, _) = one(&mut live);
    assert!(live.apply_detail(&1, ticket, Ok(first)));
    assert!(live.window_mut(1).expand_calls(true));
    assert!(live.window_mut(1).calls_end_in_sight(true));
    let (ticket, _) = one(&mut live);
    last.next = None;
    assert!(live.apply_detail(&1, ticket, Ok(last)));
    assert_eq!(pricing(&live), Some(Pricing::default()));
}

#[test]
fn missing_detail_survives_neither_a_late_page_nor_a_window_change() {
    let mut live = Live::default();
    live.sync(vec![(1, shown(PERIOD)), (2, shown(PERIOD))], LINK);
    first_pages(&mut live, 3);
    let original = keys(&live);
    live.notice();
    let late = live.reads();
    assert_eq!(windows(&late), [1, 2]);
    for (at, selected) in [(1, Some(&original[2])), (2, Some(&original[0])), (0, None)] {
        assert!(live.window_mut(1).open_detail(original[at].clone()));
        let (ticket, _) = one(&mut live);
        assert!(!live.apply_detail(&2, ticket.clone(), gone()));
        assert!(live.apply_detail(&1, ticket, gone()));
        let window = live.window(&1).unwrap();
        assert!(window.detail().is_none());
        let kept = window.listing().unwrap();
        assert_eq!(kept.selected(), selected);
        assert!(kept.row(&original[at]).is_none());
        assert_eq!(live.window(&2).unwrap().listing().unwrap().len(), 3);
        assert!(!live.window_mut(1).open_detail(original[at].clone()));
    }
    for (id, read) in late {
        answer(&mut live, id, read, &page(3));
    }
    assert!(keys(&live).is_empty());
    assert!(live.window_mut(2).open_detail(original[0].clone()));
    let [(id, ticket, _)]: [_; 1] = live.detail_reads().try_into().unwrap();
    assert_eq!(id, 2);
    live.sync(vec![(2, Sight::Hidden)], LINK);
    assert!(live.window(&2).unwrap().detail().is_none());
    assert!(!live.apply_detail(&2, ticket, gone()));
    assert_eq!(live.window(&2).unwrap().listing().unwrap().len(), 3);
    assert!(live.detail_reads().is_empty());
}

/// Refuses a read with a reason other than a missing execution.
fn refused() -> Result<Detail, Failure> {
    Err(Failure::Refused {
        code: Refusal::NotPermitted,
        message: "not now".into(),
    })
}

/// The list's second row changes, as a notice and its reread say, which
/// refreshes an open detail of that row.
fn change_row(live: &mut Live<u8>, title: &str) {
    live.notice();
    let [(id, head)]: [_; 1] = live.reads().try_into().unwrap();
    let mut body: Value = serde_json::from_slice(recording!("list-money")).unwrap();
    body["result"]["rows"][1]["title"] = json!(title);
    assert!(answer(live, id, head, &serde_json::to_vec(&body).unwrap()));
}

/// The number of the first-page answer the window's current calls start
/// from, and how many calls there are, while they are current.
fn current(live: &Live<u8>) -> Option<(u64, usize)> {
    let pages = live.window(&1)?.detail()?;
    pages
        .current()
        .map(|(answer, detail)| (answer, detail.items.len()))
}

#[test]
fn only_an_answered_first_page_and_its_continuations_are_current_calls() {
    let mut live = open_list(recording!("list-money"));
    let key = keys(&live)[1].clone();
    assert!(live.window_mut(1).open_detail(key));
    let (ticket, request) = one(&mut live);
    assert_eq!(current(&live), None, "the first page is on its way");
    let first =
        Detail::decode(recording!("detail-job-first"), &request.key, request.range).unwrap();
    assert!(live.apply_detail(&1, ticket, Ok(first.clone())));
    let (answered, count) = current(&live).expect("the first page answered");
    assert_eq!(count, first.items.len());

    // A further page adds to the same calls.
    assert!(live.window_mut(1).expand_calls(true));
    assert!(live.window_mut(1).calls_end_in_sight(true));
    let (ticket, next) = one(&mut live);
    let more = Detail::decode(recording!("detail-job-next"), &next.key, next.range).unwrap();
    assert!(live.apply_detail(&1, ticket, Ok(more.clone())));
    assert_eq!(
        current(&live),
        Some((answered, first.items.len() + more.items.len()))
    );

    // The row changes: the calls held are kept, but are no longer current
    // while the first page is read again, nor after that read fails.
    change_row(&mut live, "Changed once");
    assert_eq!(current(&live), None, "the first page is due again");
    let (ticket, _) = one(&mut live);
    assert_eq!(current(&live), None, "the first page is on its way again");
    assert!(live.apply_detail(&1, ticket, Err(Failure::Transport("cut".into()))));
    assert!(
        live.window(&1)
            .unwrap()
            .detail()
            .unwrap()
            .detail()
            .is_some()
    );
    assert_eq!(current(&live), None, "the refresh failed");
    assert!(live.window_mut(1).try_detail_again());
    let (ticket, _) = one(&mut live);
    assert!(live.apply_detail(&1, ticket, Ok(first.clone())));
    let (again, _) = current(&live).expect("the first page answered again");
    assert_ne!(again, answered, "a new answer is told apart from the old");

    // A refused read leaves a later change of the row unread: the calls
    // held stay, from before the change, and are not current until Try
    // again reads the first page.
    change_row(&mut live, "Changed twice");
    let (ticket, _) = one(&mut live);
    assert!(live.apply_detail(&1, ticket, refused()));
    change_row(&mut live, "Changed thrice");
    assert!(
        live.detail_reads().is_empty(),
        "nothing is read after a refusal"
    );
    assert!(
        live.window(&1)
            .unwrap()
            .detail()
            .unwrap()
            .detail()
            .is_some()
    );
    assert_eq!(current(&live), None);
    assert!(live.window_mut(1).try_detail_again());
    let (ticket, _) = one(&mut live);
    assert!(live.apply_detail(&1, ticket, Ok(first)));
    assert!(current(&live).is_some());

    // A continuation that fails takes nothing from the first page.
    assert!(live.window_mut(1).calls_end_in_sight(true));
    let (ticket, _) = one(&mut live);
    let held = current(&live);
    assert!(live.apply_detail(&1, ticket, Err(Failure::Transport("cut".into()))));
    assert_eq!(current(&live), held);
    assert!(live.window_mut(1).try_detail_again());
    let (ticket, _) = one(&mut live);
    assert!(live.apply_detail(&1, ticket, refused()));
    assert_eq!(current(&live), held, "a refused continuation either");

    // An execution the service no longer has has no current calls.
    assert!(live.window_mut(1).try_detail_again());
    let (ticket, _) = one(&mut live);
    assert_eq!(current(&live), None, "Try again reads the first page");
    assert!(live.apply_detail(&1, ticket, gone()));
    assert_eq!(current(&live), None);
}
