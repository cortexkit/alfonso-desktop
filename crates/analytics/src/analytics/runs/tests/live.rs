//! Every window's Runs reads together: one watch, a list per window, and
//! replies kept to the window, dates and query they were asked for.

use chrono::{FixedOffset, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde_json::{Value, json};

use crate::analytics::Span;
use crate::analytics::runs::live::{Group, Live, RangeError, RangeError::TooLong, Sight, range};
use crate::wire::runs::v2::{ListPage, MAX_SPAN_MS, Range, Read, RowsReply};

mod detail;

const DAY: Range = Range {
    from_ms: 1_000_000_000_000,
    to_ms: 1_000_086_400_000,
};

const NEXT_DAY: Range = Range {
    from_ms: 1_000_086_400_000,
    to_ms: 1_000_172_800_000,
};

const LINK: Option<u64> = Some(7);

fn shown(range: Range) -> Sight {
    Sight::Shown(Ok(range))
}

fn figures() -> Value {
    json!({
        "calls": 1,
        "tokens": {"input": 10, "cache_read": 30, "cache_write": 0},
        "cost": [],
        "list_value": {
            "currency": "USD", "nanos": 0, "not_yet_valued_hours": 0,
            "unvalued": {"by_reason": {}, "measurements": 0, "tokens": 0}
        },
        "deduced": null,
        "fee_share": null,
        "covered_by_plan_calls": 0
    })
}

/// Run `n` of a list where a larger `n` started earlier.
fn row(n: usize) -> Value {
    json!({
        "key": {"computer": "c1", "kind": "run", "id": {"runner": "broca", "run_id": format!("run-{n}")}},
        "sort_start_ms": 2_000_000 - n as i64,
        "started_at_ms": 2_000_000 - n as i64,
        "status": "succeeded",
        "runners": [{"runner": "broca", "harness": "broca"}],
        "models": [],
        "range": figures(),
        "whole": figures()
    })
}

fn totals(executions: usize) -> Value {
    json!({
        "executions": executions, "running": 0, "unknown": 0,
        "pending_measurements": 0, "unpriced_measurements": 0, "covered_by_plan_calls": 0,
        "cost": [], "deduced": null, "deduced_coverage": {"calls": 0, "valued_calls": 0},
        "earlier_calls": []
    })
}

/// A whole list on one page: runs `0..count`.
fn page(count: usize) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "result": {
            "v": 2, "revision": 1,
            "rows": (0..count).map(row).collect::<Vec<_>>(),
            "retired": [],
            "totals": totals(count)
        }
    }))
    .unwrap()
}

/// A rows reply giving back every key asked.
fn rows_reply(read: &Read) -> Vec<u8> {
    let Read::Rows(_, request) = read else {
        panic!("a rows read")
    };
    let rows: Vec<Value> = request
        .keys
        .iter()
        .map(|key| {
            let mut row = row(0);
            row["key"] = serde_json::to_value(key).unwrap();
            let n: usize = row["key"]["id"]["run_id"].as_str().unwrap()[4..]
                .parse()
                .unwrap();
            row["sort_start_ms"] = json!(2_000_000 - n as i64);
            row
        })
        .collect();
    serde_json::to_vec(&json!({
        "result": {"v": 2, "revision": 2, "rows": rows, "retired": [], "left": [], "totals": totals(50)}
    }))
    .unwrap()
}

/// Answers `read` for `window` with `body`, and says whether the window's
/// Runs changed.
fn answer(live: &mut Live<u8>, window: u8, read: Read, body: &[u8]) -> bool {
    match read {
        Read::Page(ticket, request) => {
            let page = ListPage::decode(body, &request.query);
            live.apply_page(&window, ticket, page)
        }
        Read::Rows(ticket, _) => live.apply_rows(&window, ticket, RowsReply::decode(body)),
    }
}

fn windows(reads: &[(u8, Read)]) -> Vec<u8> {
    let mut windows: Vec<u8> = reads.iter().map(|(window, _)| *window).collect();
    windows.sort();
    windows
}

fn first_pages(live: &mut Live<u8>, count: usize) {
    for (window, read) in live.reads() {
        assert!(matches!(&read, Read::Page(_, request) if request.after.is_none()));
        assert!(answer(live, window, read, &page(count)));
    }
}

#[test]
fn a_filtered_list_is_not_empty_while_a_charge_or_a_page_remains() {
    use crate::analytics::runs::list::no_matches;
    use crate::wire::runs::v2::Filter;

    let no_matches_after = |edit: fn(&mut Value)| {
        let mut live = Live::default();
        live.window_mut(1).apply(Filter {
            project_id: vec![Some("example".into())],
            ..Filter::default()
        });
        live.sync(vec![(1, shown(DAY))], LINK);
        let (_, read) = live.reads().pop().unwrap();
        let mut reply: Value = serde_json::from_slice(&page(0)).unwrap();
        edit(&mut reply["result"]);
        assert!(answer(
            &mut live,
            1,
            read,
            &serde_json::to_vec(&reply).unwrap()
        ));
        let listing = live.window(&1).unwrap().listing().unwrap();
        assert!(listing.failure().is_none());
        no_matches(listing)
    };
    assert!(no_matches_after(|_| {}));
    assert!(!no_matches_after(|r| r["next"] = json!("more")));
    assert!(!no_matches_after(|r| r["rows"] = json!([{}])));
    assert!(!no_matches_after(
        |r| r["totals"]["pending_measurements"] = json!(1)
    ));
    assert!(!no_matches_after(
        |r| r["totals"]["cost"] = json!([{"currency":"USD", "nanos":40_000_000}])
    ));
    assert!(!no_matches_after(
        |r| r["totals"]["unspread_fees"] = json!({"currency":"USD", "nanos":0})
    ));
}

#[test]
fn two_windows_with_their_own_queries_share_one_watch_until_the_last_hides() {
    let mut live = Live::<u8>::default();
    // The second window lists unmanaged usage; the first doesn't.
    live.window_mut(2).set_include_unmanaged(true);
    assert!(!live.watch_wanted());
    let mut changed = live.sync(vec![(1, shown(DAY)), (2, shown(DAY))], LINK);
    changed.sort();
    assert_eq!(changed, [1, 2]);
    assert!(live.watch_wanted());
    let reads = live.reads();
    assert_eq!(windows(&reads), [1, 2], "a first page for each window");
    for (window, read) in &reads {
        let Read::Page(_, request) = read else {
            panic!("a first page")
        };
        assert_eq!(request.query.range, DAY);
        assert_eq!(request.query.include_unmanaged, *window == 2);
    }
    for (window, read) in reads {
        assert!(answer(&mut live, window, read, &page(5)));
    }
    assert!(live.reads().is_empty(), "a stable list reads nothing");

    // One notice: each window checks its own query again.
    live.notice();
    let reads = live.reads();
    assert_eq!(windows(&reads), [1, 2]);
    let scopes: Vec<bool> = reads
        .iter()
        .map(|(_, read)| matches!(read, Read::Page(_, r) if r.query.include_unmanaged))
        .collect();
    assert!(scopes.contains(&true) && scopes.contains(&false));

    // The first window hides: the watch stays for the second, and the
    // first's reply still on its way changes nothing.
    assert_eq!(
        live.sync(vec![(1, Sight::Hidden), (2, shown(DAY))], LINK),
        [1]
    );
    assert!(live.watch_wanted());
    for (window, read) in reads {
        let changed = answer(&mut live, window, read, &page(6));
        assert_eq!(changed, window == 2, "window {window}");
    }
    assert_eq!(live.window(&1).unwrap().listing().unwrap().len(), 5);
    assert_eq!(live.window(&2).unwrap().listing().unwrap().len(), 6);
    live.notice();
    assert_eq!(windows(&live.reads()), [2]);

    // The last one hides too: no watch, and a notice reads nothing.
    live.sync(vec![(1, Sight::Hidden), (2, Sight::Hidden)], LINK);
    assert!(!live.watch_wanted());
    live.notice();
    live.attached();
    assert!(live.reads().is_empty());

    // Showing Runs again reads that window's list again.
    live.sync(vec![(1, shown(DAY)), (2, Sight::Hidden)], LINK);
    assert!(live.watch_wanted());
    assert_eq!(windows(&live.reads()), [1]);
}

#[test]
fn a_closed_windows_late_replies_change_nothing_and_the_other_keeps_its_own() {
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, shown(DAY)), (2, shown(DAY))], LINK);
    let reads = live.reads();
    // The first window closes before its first page comes back.
    live.sync(vec![(2, shown(DAY))], LINK);
    assert!(live.window(&1).is_none());
    for (window, read) in reads {
        assert_eq!(answer(&mut live, window, read, &page(3)), window == 2);
    }
    assert!(live.window(&1).is_none(), "a late reply opens nothing");
    // The same window number opening again starts with nothing held.
    live.sync(vec![(1, shown(DAY)), (2, shown(DAY))], LINK);
    assert!(live.window(&1).unwrap().listing().unwrap().is_empty());
    assert_eq!(live.window(&2).unwrap().listing().unwrap().len(), 3);
}

#[test]
fn each_windows_selection_and_open_groups_are_its_own() {
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, shown(DAY)), (2, shown(DAY))], LINK);
    first_pages(&mut live, 4);
    assert!(live.window_mut(1).step(1), "Down selects the first run");
    assert!(live.window_mut(1).step(1));
    live.window_mut(1).toggle(Group::Earlier);
    let selected = |live: &Live<u8>, window| {
        live.window(&window)
            .unwrap()
            .listing()
            .unwrap()
            .selected()
            .cloned()
    };
    let second = live
        .window(&1)
        .unwrap()
        .listing()
        .unwrap()
        .rows()
        .nth(1)
        .unwrap()
        .key
        .clone();
    assert_eq!(selected(&live, 1), Some(second));
    assert_eq!(selected(&live, 2), None);
    assert!(live.window(&1).unwrap().is_open(Group::Earlier));
    assert!(!live.window(&2).unwrap().is_open(Group::Earlier));
    // Up and Down stop at the ends.
    assert!(
        live.window_mut(2).step(-1),
        "Up from no selection takes the last"
    );
    assert!(!live.window_mut(2).step(1));
    assert!(live.window_mut(2).step(-10));
    let first = live
        .window(&2)
        .unwrap()
        .listing()
        .unwrap()
        .rows()
        .next()
        .unwrap()
        .key
        .clone();
    assert_eq!(selected(&live, 2), Some(first));
}

#[test]
fn a_date_change_starts_every_windows_list_over_and_drops_replies_for_the_old_dates() {
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, shown(DAY)), (2, shown(DAY))], LINK);
    let mut reads = live.reads();
    reads.sort_by_key(|(window, _)| *window);
    let (_, second) = reads.pop().unwrap();
    let (_, first) = reads.pop().unwrap();
    assert!(answer(&mut live, 1, first, &page(3)));

    live.sync(vec![(1, shown(NEXT_DAY)), (2, shown(NEXT_DAY))], LINK);
    // The second window's answer for the old dates comes late.
    assert!(!answer(&mut live, 2, second, &page(3)));
    for window in [1, 2] {
        let listing = live.window(&window).unwrap().listing().unwrap();
        assert!(listing.is_empty() && listing.totals().is_none(), "{window}");
        assert_eq!(listing.scope().query.range, NEXT_DAY);
    }
    let reads = live.reads();
    assert_eq!(windows(&reads), [1, 2]);
    assert!(
        reads
            .iter()
            .all(|(_, read)| matches!(read, Read::Page(_, r) if r.query.range == NEXT_DAY))
    );
}

#[test]
fn dates_the_reads_dont_take_send_nothing_not_even_the_watch() {
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, Sight::Shown(Err(TooLong)))], LINK);
    assert!(!live.watch_wanted());
    assert!(live.reads().is_empty());
    assert!(
        live.window(&1)
            .is_none_or(|window| window.listing().is_none())
    );

    // A window reading a day moves to dates too long: it stops, and the
    // reply on its way is not taken.
    live.sync(vec![(1, shown(DAY))], LINK);
    let reads = live.reads();
    live.sync(vec![(1, Sight::Shown(Err(TooLong)))], LINK);
    assert!(!live.watch_wanted());
    for (window, read) in reads {
        assert!(!answer(&mut live, window, read, &page(2)));
    }
    live.notice();
    assert!(live.reads().is_empty());

    // Without a daemon to read from, nothing is read either.
    live.sync(vec![(1, shown(DAY))], None);
    assert!(!live.watch_wanted() && live.reads().is_empty());
}

#[test]
fn the_unmanaged_choice_starts_the_list_over_under_the_new_query() {
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, shown(DAY))], LINK);
    let old = live.reads();
    assert!(live.window_mut(1).set_include_unmanaged(true));
    assert!(!live.window_mut(1).set_include_unmanaged(true));
    for (window, read) in old {
        assert!(
            !answer(&mut live, window, read, &page(2)),
            "the old query's page"
        );
    }
    let reads = live.reads();
    assert_eq!(reads.len(), 1);
    assert!(matches!(&reads[0].1, Read::Page(_, r) if r.query.include_unmanaged));
    // The choice stays with the window while it hides and shows again.
    live.sync(vec![(1, Sight::Hidden)], LINK);
    live.sync(vec![(1, shown(DAY))], LINK);
    assert!(live.window(&1).unwrap().include_unmanaged());
}

#[test]
fn rows_scrolled_back_into_sight_after_a_notice_are_read_once() {
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, shown(DAY))], LINK);
    first_pages(&mut live, 50);
    let window = live.window_mut(1);
    window.in_sight(0..10);
    assert!(live.reads().is_empty(), "rows just read need no refresh");

    // Scrolled away to the end, then a notice: the first page is read
    // again, and the rows in sight are refreshed beside it.
    live.window_mut(1).in_sight(40..50);
    live.notice();
    let reads = live.reads();
    assert_eq!(reads.len(), 2, "{reads:?}");
    let (recheck, refresh): (Vec<_>, Vec<_>) = reads
        .into_iter()
        .partition(|(_, read)| matches!(read, Read::Page(..)));
    let Read::Rows(_, asked) = &refresh[0].1 else {
        panic!("a rows read")
    };
    assert_eq!(asked.keys.len(), 10);

    // Back to the top before the first page answers: those rows are stale
    // too, and are refreshed once.
    live.window_mut(1).in_sight(0..10);
    let back = live.reads();
    assert_eq!(back.len(), 1);
    let Read::Rows(_, asked) = &back[0].1 else {
        panic!("a rows read")
    };
    assert_eq!(asked.keys.len(), 10);
    live.window_mut(1).in_sight(40..50);
    live.window_mut(1).in_sight(0..10);
    assert!(live.reads().is_empty(), "each stale row is read once");

    for (window, read) in back.into_iter().chain(refresh) {
        let body = rows_reply(&read);
        answer(&mut live, window, read, &body);
    }
    for (window, read) in recheck {
        answer(&mut live, window, read, &page(50));
    }
    live.window_mut(1).in_sight(20..30);
    assert!(live.reads().is_empty(), "a stable frame reads nothing");
}

#[test]
fn a_changed_run_contributes_its_own_choices_without_rescanning_loaded_pages() {
    use crate::analytics::runs::filters::Seen;
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, shown(DAY))], LINK);
    first_pages(&mut live, 50);
    let inspected = |live: &Live<u8>| live.window(&1).unwrap().seen().inspected;
    assert_eq!(inspected(&live), 50);
    live.window_mut(1).in_sight(49..50);
    live.notice();
    let mut reads = live.reads();
    assert_eq!(reads.len(), 2);
    let index = reads
        .iter()
        .position(|(_, r)| matches!(r, Read::Rows(..)))
        .unwrap();
    let (id, refresh) = reads.remove(index);
    let mut reply: Value = serde_json::from_slice(&rows_reply(&refresh)).unwrap();
    assert_eq!(reply["result"]["rows"].as_array().unwrap().len(), 1);
    reply["result"]["rows"][0]["workspace"] = json!("new-workspace");
    assert!(answer(
        &mut live,
        id,
        refresh,
        &serde_json::to_vec(&reply).unwrap()
    ));
    let held = live.window(&1).unwrap();
    let rows = held.listing().unwrap();
    assert_eq!(
        rows.rows().last().unwrap().attribution.workspace.as_deref(),
        Some("new-workspace")
    );
    assert_eq!(inspected(&live), 51, "one changed row");
    let (id, old) = reads.pop().unwrap();
    let mut older: Value = serde_json::from_slice(&page(50)).unwrap();
    older["result"]["rows"][49]["workspace"] = json!("obsolete");
    answer(&mut live, id, old, &serde_json::to_vec(&older).unwrap());
    assert_eq!(
        inspected(&live),
        51,
        "a late page of unchanged or superseded rows"
    );
    let held = live.window(&1).unwrap();
    let mut expected = Seen::of(held.listing().unwrap().rows());
    expected.inspected = inspected(&live);
    assert_eq!(
        held.seen(),
        &expected,
        "only the accepted workspace is offered"
    );
}

/// A one-hour fall-back at 06:00 UTC on 1 November 2026.
#[derive(Clone)]
struct FallBack;

impl TimeZone for FallBack {
    type Offset = FixedOffset;

    fn from_offset(_: &Self::Offset) -> Self {
        Self
    }

    fn offset_from_local_date(&self, date: &NaiveDate) -> LocalResult<Self::Offset> {
        self.offset_from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
    }

    fn offset_from_local_datetime(&self, at: &NaiveDateTime) -> LocalResult<Self::Offset> {
        let transition = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let earlier = FixedOffset::west_opt(4 * 3600).unwrap();
        let later = FixedOffset::west_opt(5 * 3600).unwrap();
        if *at < transition.and_hms_opt(1, 0, 0).unwrap() {
            LocalResult::Single(earlier)
        } else if *at < transition.and_hms_opt(2, 0, 0).unwrap() {
            LocalResult::Ambiguous(earlier, later)
        } else {
            LocalResult::Single(later)
        }
    }

    fn offset_from_utc_date(&self, date: &NaiveDate) -> Self::Offset {
        self.offset_from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
    }

    fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> Self::Offset {
        let cutoff = NaiveDate::from_ymd_opt(2026, 11, 1)
            .unwrap()
            .and_hms_opt(6, 0, 0)
            .unwrap();
        FixedOffset::west_opt(if *at < cutoff { 4 } else { 5 } * 3600).unwrap()
    }
}

fn days(first: (i32, u32, u32), last: (i32, u32, u32)) -> Span {
    let day = |(y, m, d)| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    Span::Custom {
        first: day(first),
        last: day(last),
    }
}

#[test]
fn the_last_calendar_day_with_no_end_never_opens_a_watch_or_a_list() {
    let now = Utc.with_ymd_and_hms(2026, 11, 28, 12, 30, 0).unwrap();
    let impossible = range(
        Span::Custom {
            first: NaiveDate::MAX,
            last: NaiveDate::MAX,
        },
        now,
    );
    let mut live = Live::default();
    live.sync(vec![(1u8, Sight::Shown(impossible))], LINK);
    assert!(
        !live.watch_wanted(),
        "invalid dates opened a watch: {impossible:?}"
    );
    assert!(live.reads().is_empty());
    assert_eq!(impossible, Err(RangeError::Unavailable));
    live.sync(vec![(1u8, Sight::Shown(range(Span::Today, now)))], LINK);
    assert!(live.watch_wanted());
    assert_eq!(live.reads().len(), 1);
}

#[test]
fn the_dates_are_whole_local_days_and_more_than_744_hours_is_refused() {
    let now = Utc.with_ymd_and_hms(2026, 11, 28, 12, 30, 0).unwrap();
    // Today runs to tonight's midnight, not to the minute now, so the
    // query stays put through the day.
    let today = range(Span::Today, now).unwrap();
    assert_eq!(today.to_ms - today.from_ms, 24 * 3_600_000);
    assert_eq!(
        today.from_ms,
        Utc.with_ymd_and_hms(2026, 11, 28, 0, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    let month = range(days((2026, 10, 1), (2026, 10, 31)), now).unwrap();
    assert_eq!(month.to_ms - month.from_ms, MAX_SPAN_MS);
    assert_eq!(range(days((2026, 10, 1), (2026, 11, 1)), now), Err(TooLong));
    assert_eq!(range(Span::Quarter, now), Err(TooLong));

    // Thirty-one local days that cross the clock going back are 745 hours.
    let now = FallBack.with_ymd_and_hms(2026, 11, 28, 12, 0, 0).unwrap();
    assert_eq!(
        range(days((2026, 10, 15), (2026, 11, 14)), now),
        Err(TooLong)
    );
    let short = range(days((2026, 10, 16), (2026, 11, 14)), now).unwrap();
    assert_eq!(short.to_ms - short.from_ms, 30 * 24 * 3_600_000 + 3_600_000);
}
