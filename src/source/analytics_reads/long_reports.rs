use super::report_ticket_tests::{refusal, scoped_case};
use super::*;
use alfonso_core::analytics::{Shortcut, Span};
use chrono::{Days, NaiveDate, TimeDelta, Utc};
use ledger::computers::Computers;

const EPOCH: u64 = 12;
const ZONE: &str = "UTC";

fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap()
}

fn span(days: u64, last: NaiveDate) -> Span {
    Span::Custom {
        first: last.checked_sub_days(Days::new(days - 1)).unwrap(),
        last,
    }
}

fn explore(days: u64, last: NaiveDate) -> Shown<Analytics> {
    let mut held = Shown::new(Analytics::this_computer());
    held.apply_shortcut(Shortcut::Tab(Tab::Explore));
    held.set_span(span(days, last));
    held
}

fn answer(held: &mut Shown<Analytics>, reads: &Reads, at: DateTime<Utc>, received: Instant) {
    for ask in &reads.reports {
        take_report_received(
            held,
            ask,
            Ok(scoped_case("this-is-the-local-reply", Computers::This)),
            EPOCH,
            (at, received),
            ZONE,
        );
    }
}

fn poll(
    held: &mut Shown<Analytics>,
    at: DateTime<Utc>,
    clock: Instant,
) -> (Reads, Option<Duration>) {
    Demand::shown().poll_on(held, at, ZONE, clock, EPOCH)
}

#[test]
fn ninety_calendar_days_refresh_but_ninety_one_do_not() {
    let at = noon();
    let clock = Instant::now();
    for days in [90, 91] {
        // The last day is still in progress, but it counts as a calendar day.
        let mut held = explore(days, at.date_naive());
        let reads = poll(&mut held, at, clock).0;
        assert_eq!(reads.reports.len(), 1);
        answer(&mut held, &reads, at, clock);
        let (_, wait) = poll(&mut held, at, clock);
        let (later, _) = poll(
            &mut held,
            at + TimeDelta::minutes(5),
            clock + analytics::REREAD,
        );
        if days == 90 {
            assert_eq!(wait, Some(analytics::REREAD));
            assert_eq!(later.reports.len(), 1);
        } else {
            assert_eq!(wait, Some(Duration::from_secs(12 * 60 * 60)));
            assert!(
                later.reports.is_empty(),
                "91 calendar days must not refresh"
            );
        }
    }
}

#[test]
fn a_completed_year_in_sight_has_no_reread_or_wake_even_with_compare() {
    let at = noon();
    let clock = Instant::now();
    let mut held = Shown::<Analytics>::default();
    held.set_span(span(365, at.date_naive().pred_opt().unwrap()));
    held.apply_shortcut(Shortcut::Compare);
    let initial = poll(&mut held, at, clock).0;
    assert!(
        initial
            .reports
            .iter()
            .any(|ask| ask.key.previous && ask.key.groups.is_empty())
    );
    assert!(initial.reports.iter().any(|ask| !ask.key.previous));
    answer(&mut held, &initial, at, clock);

    let (reads, wait) = poll(&mut held, at, clock);
    assert!(reads.reports.is_empty());
    assert_eq!(
        wait, None,
        "no spending timer should wake the app for a completed year"
    );
    let (reads, wait) = poll(
        &mut held,
        at + TimeDelta::hours(1),
        clock + Duration::from_secs(3600),
    );
    assert!(reads.reports.is_empty());
    assert_eq!(wait, None);
}

#[test]
fn a_long_failed_read_retries_but_an_oversized_one_does_not() {
    let at = noon();
    let clock = Instant::now();
    let mut held = explore(365, at.date_naive().pred_opt().unwrap());
    let first = poll(&mut held, at, clock).0.reports.pop().unwrap();
    take_report(&mut held, &first, Err(refusal("busy")), EPOCH, at, ZONE);
    let (reads, wait) = poll(&mut held, at, clock);
    assert!(reads.reports.is_empty());
    assert_eq!(wait, Some(analytics::RETRY_AFTER));

    let retry = poll(&mut held, at, clock + analytics::RETRY_AFTER)
        .0
        .reports
        .pop()
        .expect("retry a long transient failure");
    assert_eq!(retry.request, first.request);
    take_report(
        &mut held,
        &retry,
        Err(refusal("reply_too_large")),
        EPOCH,
        at,
        ZONE,
    );
    let later = clock + Duration::from_secs(3600);
    Demand::default().poll_on(&mut held, at, ZONE, later, EPOCH);
    let (reads, wait) = poll(&mut held, at, later);
    assert!(reads.reports.is_empty());
    assert_eq!(wait, None);
}

#[test]
fn returning_to_a_held_tab_checks_the_age_only_once() {
    let at = noon();
    let clock = Instant::now();
    let received = clock + Duration::from_secs(120);
    for minutes in [4, 6] {
        let mut held = explore(365, at.date_naive().pred_opt().unwrap());
        let first = poll(&mut held, at, clock).0;
        answer(&mut held, &first, at, received);
        held.apply_shortcut(Shortcut::Tab(Tab::Runs));
        assert!(poll(&mut held, at, received).0.reports.is_empty());
        held.apply_shortcut(Shortcut::Tab(Tab::Explore));

        let (reads, wait) = poll(&mut held, at, received + Duration::from_secs(minutes * 60));
        assert_eq!(reads.reports.len(), usize::from(minutes == 6));
        assert_eq!(wait, None);
        if minutes == 4 {
            let (reads, wait) = poll(&mut held, at, received + Duration::from_secs(3600));
            assert!(
                reads.reports.is_empty(),
                "the answer was still fresh at the return"
            );
            assert_eq!(wait, None);
        }
    }
}

#[test]
fn only_leaving_in_every_window_counts_as_a_page_return() {
    use crate::screen_tests::window_draws::{in_window, two_windows};

    let at = noon();
    let clock = Instant::now();
    let (mut rt, second) = two_windows();
    rt.update(|s, tx| {
        s.model.source = Source::Live;
        *s.data.analytics = Analytics::this_computer();
        s.data.analytics.apply_shortcut(Shortcut::Tab(Tab::Explore));
        s.data
            .analytics
            .set_span(span(365, at.date_naive().pred_opt().unwrap()));
        s.open_view_keyed("Analytics", tx);
    });
    in_window(&mut rt, &second, |s, tx| s.open_view_keyed("Analytics", tx));
    let poll_app = |s: &mut App, minutes: u64| {
        Demand::in_sight(s).poll_on(
            &mut s.data.analytics,
            at,
            ZONE,
            clock + Duration::from_secs(minutes * 60),
            EPOCH,
        )
    };
    let (first, _) = poll_app(&mut rt.state, 0);
    assert_eq!(first.reports.len(), 1);
    answer(&mut rt.state.data.analytics, &first, at, clock);
    rt.update(|s, tx| s.open_view_keyed("Rooms", tx));
    assert!(poll_app(&mut rt.state, 6).0.reports.is_empty());
    rt.update(|s, tx| s.open_view_keyed("Analytics", tx));
    assert!(poll_app(&mut rt.state, 6).0.reports.is_empty());

    rt.update(|s, tx| s.open_view_keyed("Rooms", tx));
    in_window(&mut rt, &second, |s, tx| s.open_view_keyed("Rooms", tx));
    let (reads, wait) = poll_app(&mut rt.state, 6);
    assert!(reads.reports.is_empty());
    assert_eq!(wait, None);
    in_window(&mut rt, &second, |s, tx| s.open_view_keyed("Analytics", tx));
    assert_eq!(poll_app(&mut rt.state, 6).0.reports.len(), 1);
}

#[test]
fn midnight_completes_the_long_range_and_its_previous_period_once() {
    let at = Utc.with_ymd_and_hms(2026, 11, 20, 23, 59, 0).unwrap();
    let after = at + TimeDelta::minutes(1);
    let clock = Instant::now();
    let midnight = clock + Duration::from_secs(60);
    for tab in [Tab::Overview, Tab::Explore] {
        let mut held = explore(365, at.date_naive());
        held.apply_shortcut(Shortcut::Tab(tab));
        if tab == Tab::Overview {
            held.apply_shortcut(Shortcut::Compare);
        }
        let (initial, wake) = poll(&mut held, at, clock);
        assert_eq!(wake, Some(Duration::from_secs(60)));
        assert!(!initial.reports.is_empty());
        // The part-day reply can land after midnight, before the next poll.
        answer(&mut held, &initial, after, midnight);
        let (completed, wake) = poll(&mut held, after, midnight);
        assert_eq!(completed.reports.len(), initial.reports.len());
        assert_eq!(wake, None);
        for ask in &completed.reports {
            let part = initial
                .reports
                .iter()
                .find(|old| old.key == ask.key)
                .unwrap();
            assert!(held.reports.get(&ask.key).unwrap().is_ok());
            assert_ne!(
                ask.request, part.request,
                "read the full last day of {:?}",
                ask.key
            );
        }
        answer(&mut held, &completed, after, midnight);
        let (reads, wake) = poll(
            &mut held,
            after + TimeDelta::hours(1),
            midnight + Duration::from_secs(3600),
        );
        assert!(reads.reports.is_empty());
        assert_eq!(wake, None);
    }
}
