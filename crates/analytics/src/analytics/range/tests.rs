use super::*;
use crate::analytics::{Analytics, Choices, Tab};
use crate::wire::analytics::{Failure, params};
use chrono::{FixedOffset, Utc};
use serde::Deserialize;
use serde_json::json;
use std::time::Instant;

fn day(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn now() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-28T11:30:00+01:00").unwrap()
}

fn ms(text: &str) -> i64 {
    DateTime::parse_from_rfc3339(text)
        .unwrap()
        .timestamp_millis()
}

#[test]
fn yesterday_ends_at_this_morning_not_now() {
    assert_eq!(
        Span::Yesterday.bounds(now()),
        (
            ms("2026-11-27T00:00:00+01:00"),
            ms("2026-11-28T00:00:00+01:00")
        )
    );
    assert_eq!(
        Span::Yesterday.previous_bounds(now()),
        (
            ms("2026-11-26T00:00:00+01:00"),
            ms("2026-11-27T00:00:00+01:00")
        )
    );
}

#[test]
fn calendar_months_and_custom_comparison_keep_local_days() {
    assert_eq!(
        Span::LastMonth.bounds(now()),
        (
            ms("2026-10-01T00:00:00+01:00"),
            ms("2026-11-01T00:00:00+01:00")
        )
    );
    assert_eq!(
        Span::ThisMonth.bounds(now()),
        (ms("2026-11-01T00:00:00+01:00"), now().timestamp_millis())
    );
    let closed = Dates::ordered(day(2026, 11, 3), day(2026, 11, 14)).span();
    assert_eq!(
        closed.previous_bounds(now()),
        (
            ms("2026-10-22T00:00:00+01:00"),
            ms("2026-11-03T00:00:00+01:00")
        )
    );
    let open = Dates::ordered(day(2026, 11, 17), day(2026, 11, 28)).span();
    assert_eq!(
        open.previous_bounds(now()),
        (
            ms("2026-11-05T00:00:00+01:00"),
            ms("2026-11-16T11:30:00+01:00")
        )
    );
}

#[test]
fn quota_grain_changes_at_thirty_one_calendar_days() {
    let today = now().date_naive();
    assert_eq!(
        Dates::ordered(day(2026, 10, 30), today).span().grain(today),
        Grain::Hour
    );
    assert_eq!(
        Dates::ordered(day(2026, 10, 29), today).span().grain(today),
        Grain::Day
    );
}

/// A one-hour fall-back at 06:00 UTC, kept independent of the host clock.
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
        let transition = day(2026, 11, 1);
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
        let cutoff = day(2026, 11, 1).and_hms_opt(6, 0, 0).unwrap();
        FixedOffset::west_opt(if *at < cutoff { 4 } else { 5 } * 3600).unwrap()
    }
}

/// Midnight on 6 September 2026 doesn't exist: the clock goes on from 23:59
/// to 01:00, as in Chile.
#[derive(Clone)]
struct SkippedMidnight;

impl TimeZone for SkippedMidnight {
    type Offset = FixedOffset;

    fn from_offset(_: &Self::Offset) -> Self {
        Self
    }

    fn offset_from_local_date(&self, date: &NaiveDate) -> LocalResult<Self::Offset> {
        self.offset_from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
    }

    fn offset_from_local_datetime(&self, at: &NaiveDateTime) -> LocalResult<Self::Offset> {
        let transition = day(2026, 9, 6);
        if *at < transition.and_hms_opt(0, 0, 0).unwrap() {
            LocalResult::Single(FixedOffset::west_opt(4 * 3600).unwrap())
        } else if *at < transition.and_hms_opt(1, 0, 0).unwrap() {
            LocalResult::None
        } else {
            LocalResult::Single(FixedOffset::west_opt(3 * 3600).unwrap())
        }
    }

    fn offset_from_utc_date(&self, date: &NaiveDate) -> Self::Offset {
        self.offset_from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
    }

    fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> Self::Offset {
        let cutoff = day(2026, 9, 6).and_hms_opt(4, 0, 0).unwrap();
        FixedOffset::west_opt(if *at < cutoff { 4 } else { 3 } * 3600).unwrap()
    }
}

/// The period before is laid over the span by the time of day, so an hour or
/// a day must not be lost on a day whose clock changes.
#[test]
fn a_time_of_day_is_found_again_on_a_day_whose_clock_changes() {
    use crate::analytics::spend::later;
    let twice = FallBack.with_ymd_and_hms(2026, 10, 31, 1, 30, 0).unwrap();
    assert_eq!(
        later(&FallBack, twice.timestamp_millis(), 1),
        Some(ms("2026-11-01T01:30:00-04:00"))
    );
    let skipped = SkippedMidnight
        .with_ymd_and_hms(2026, 9, 5, 0, 0, 0)
        .unwrap();
    assert_eq!(
        later(&SkippedMidnight, skipped.timestamp_millis(), 1),
        Some(ms("2026-09-06T01:00:00-03:00"))
    );
}

#[test]
fn thirty_local_days_with_a_clock_change_fit_the_widened_hour_limit() {
    let now = FallBack.with_ymd_and_hms(2026, 11, 28, 23, 59, 0).unwrap();
    let span = Dates::ordered(day(2026, 10, 30), now.date_naive()).span();
    let (from, to) = span.bounds(now);
    let hour = 3_600_000;
    let count = (to + hour - 1).div_euclid(hour) - from.div_euclid(hour);
    assert_eq!(count, 721);
    assert!(count <= 744);
}

#[test]
fn quota_waits_for_the_end_of_a_long_day_and_rejects_the_wrong_scope_or_zone() {
    use crate::wire::analytics::{computers::Computers, history_scoped};
    use std::time::Duration;

    let zone = "America/New_York";
    let start = FallBack.with_ymd_and_hms(2026, 11, 1, 0, 0, 1).unwrap();
    let late = FallBack.with_ymd_and_hms(2026, 11, 1, 23, 0, 1).unwrap();
    let tomorrow = FallBack.with_ymd_and_hms(2026, 11, 2, 0, 0, 1).unwrap();
    let clock = Instant::now();
    let hour = Duration::from_secs(3600);
    let mut held = Analytics {
        tab: Tab::Plans,
        ..Analytics::default()
    };
    held.set_span(Span::Today);
    held.set_computers(Computers::All);
    let first = held
        .begin_reads_on(start, zone, clock, 7)
        .quota_scoped
        .unwrap();
    assert_eq!(
        held.read_wait_at(clock, start),
        Some(hour * 25 - Duration::from_secs(1))
    );
    assert!(
        held.begin_reads_on(late, zone, clock + hour * 24, 7)
            .quota_scoped
            .is_none()
    );
    assert_eq!(
        held.read_wait_at(clock + hour * 24, late),
        Some(hour - Duration::from_secs(1))
    );

    let local = history_scoped(br#"{"result":{"windows":[]}}"#, Computers::This).unwrap();
    let next = clock + hour * 25;
    let current = held
        .begin_reads_on(tomorrow, zone, next, 7)
        .quota_scoped
        .unwrap();
    assert_eq!(
        current.bounds.from_ms - first.bounds.from_ms,
        25 * 3_600_000
    );
    assert!(!held.apply_quota_at(current, Ok(local), 7, tomorrow, zone));
    assert!(held.quota.result.is_none());
    assert!(
        held.begin_reads_on(tomorrow, zone, next, 7)
            .quota_scoped
            .is_none()
    );
    let failure = Failure::Transport("offline".into());
    assert!(!held.apply_quota_at(current, Err(failure.clone()), 7, tomorrow, "UTC"));
    assert!(held.quota_latest_error().is_none());
    assert!(!held.apply_quota_at(current, Err(failure.clone()), 7, tomorrow, zone));
    assert!(held.quota_latest_error().is_none());
    let replacement = held
        .begin_reads_on(tomorrow, zone, next, 7)
        .quota_scoped
        .unwrap();
    assert_ne!(replacement, current);
    assert_eq!(replacement.bounds, current.bounds);
    let current = replacement;
    assert!(held.apply_quota_at(current, Err(failure.clone()), 7, tomorrow, zone));
    assert_eq!(held.quota_latest_error(), Some(&failure));
    assert_eq!(held.read_wait(next), Some(Duration::from_secs(30)));
}

#[test]
fn old_quarter_opens_as_last_ninety_days() {
    let saved: Choices = serde_json::from_str(r#"{"span":"quarter"}"#).unwrap();
    assert_eq!(saved.span.quick_name(), Some("Last 90 days"));
    assert_eq!(saved.span.days(now().date_naive()), 90);
}

#[test]
fn newer_choices_open_in_the_old_reader_without_losing_other_settings() {
    // The original settings reader ignored unknown fields and defaulted each
    // missing member; an unknown variant in `span` was an error.
    #[derive(Debug, Default, PartialEq, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum OldSpan {
        Today,
        #[default]
        Week,
        Month,
        Quarter,
    }
    #[derive(Deserialize)]
    struct OldChoices {
        #[serde(default)]
        span: OldSpan,
        #[serde(default)]
        tab: Tab,
    }
    let today = now().date_naive();
    for span in [
        Span::Yesterday,
        Span::ThisMonth,
        Span::LastMonth,
        Dates::ordered(day(2026, 11, 3), today).span(),
    ] {
        let choices = Choices {
            span,
            tab: Tab::Explore,
            ..Choices::default()
        };
        let saved = serde_json::to_value(choices).unwrap();
        let old: OldChoices = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!((old.span, old.tab), (OldSpan::Week, Tab::Explore));
        assert_eq!(serde_json::from_value::<Choices>(saved).unwrap(), choices);
    }
}

#[test]
fn second_day_and_keyboard_reach_stop_at_three_hundred_sixty_six_days() {
    let limits = Limits {
        today: day(2026, 11, 28),
        earliest: None,
    };
    let mut pick = Calendar::open(Span::Week, limits);
    let anchor = day(2025, 11, 1);
    assert_eq!(pick.pick(anchor, limits), None);
    pick.hover(Some(limits.today));
    assert_eq!(
        pick.footer(Span::Week, limits, false).0,
        "A span is at most 366 days."
    );
    let picked = pick.pick(limits.today, limits).unwrap().dates(limits.today);
    assert_eq!(picked, Dates::ordered(anchor, day(2026, 11, 1)));
    assert_eq!(picked.day_count(), 366);

    let mut pick = Calendar::open(Span::Today, limits);
    for _ in 0..60 {
        pick.move_cursor(Motion::Up, true, limits, false);
    }
    assert_eq!(pick.band(Span::Today, limits).day_count(), 366);
    assert_eq!(
        pick.footer(Span::Today, limits, false).0,
        "A span is at most 366 days."
    );
}

#[test]
fn dates_and_spoken_labels_are_in_calendar_order() {
    let limits = Limits {
        today: now().date_naive(),
        earliest: Some(day(2026, 2, 6)),
    };
    let mut pick = Calendar::open(Span::Week, limits);
    assert_eq!(Span::Week.button_dates(limits.today), "22 – 28 Nov");
    let year_crossing = Dates::ordered(day(2025, 12, 31), day(2026, 1, 2));
    assert_eq!(
        year_crossing.span().button_dates(limits.today),
        "31 Dec 2025 – 2 Jan 2026"
    );
    assert_eq!(
        pick.months(false).collect::<Vec<_>>(),
        [day(2026, 10, 1), day(2026, 11, 1)]
    );
    assert_eq!(
        month_cells(day(2026, 11, 1))[0],
        [None, None, None, None, None, None, Some(day(2026, 11, 1))]
    );
    assert!(!pick.can_turn(true, limits, false));
    let first = day(2026, 11, 3);
    let last = day(2026, 11, 14);
    assert_eq!(pick.pick(last, limits), None);
    pick.hover(Some(first));
    assert_eq!(
        pick.footer(Span::Week, limits, false).0,
        "3 – 14 Nov 2026 · 12 days"
    );
    let span = pick.pick(first, limits).unwrap();
    assert_eq!(span.button_dates(limits.today), "3 – 14 Nov 2026");
    let band = span.dates(limits.today);
    assert_eq!(
        DayMark::of(band, first).spoken(first),
        "Tuesday, 3 November 2026, first day"
    );
    assert_eq!(
        DayMark::of(band, day(2026, 11, 4)).spoken(day(2026, 11, 4)),
        "Wednesday, 4 November 2026, in the span"
    );
    assert_eq!(
        DayMark::of(band, last).spoken(last),
        "Saturday, 14 November 2026, last day"
    );
    assert_eq!(
        limits.unavailable(day(2026, 2, 5)).unwrap().words(),
        "Nothing is recorded before 6 Feb 2026."
    );
    assert_eq!(limits.unavailable(day(2026, 11, 29)), Some(Limit::Future));
    assert_eq!(pick.pick(day(2026, 11, 29), limits), None);
}

#[test]
fn first_recorded_day_is_only_read_on_open_and_after_failure() {
    let mut state = Analytics {
        tab: Tab::Plans,
        ..Analytics::this_computer()
    };
    let clock = Instant::now();
    let read = |state: &mut Analytics| {
        state
            .begin_reads_on(now(), "Europe/Paris", clock, 1)
            .first_recorded
    };
    assert_eq!(read(&mut state), None);
    state.request_first_recorded();
    let first = read(&mut state).unwrap();
    assert_eq!(first.params(), json!({}));
    state.request_first_recorded();
    assert_eq!(read(&mut state), None);
    assert!(state.apply_first_recorded_on(
        &first,
        Err(Failure::Transport("unavailable".into())),
        1,
        "Europe/Paris"
    ));
    assert_eq!(read(&mut state), None);
    state.request_first_recorded();
    let retry = read(&mut state).unwrap();
    let bytes = serde_json::to_vec(
        &json!({"result":{"first_recorded_ms": ms("2026-02-06T00:00:00+01:00")}}),
    )
    .unwrap();
    let date = retry.request.decode(&bytes).unwrap();
    assert!(state.apply_first_recorded_on(&retry, Ok(date), 1, "Europe/Paris"));
    assert_eq!(
        state.first_recorded_day(&now().timezone()),
        Some(day(2026, 2, 6))
    );
    state.request_first_recorded();
    assert_eq!(read(&mut state), None);
}

#[test]
fn a_large_plan_reply_does_not_rule_out_this_month_on_a_new_day_or_connection() {
    let at = DateTime::parse_from_rfc3339("2026-12-26T15:46:00+01:00").unwrap();
    for (later, epoch) in [(at + chrono::Duration::days(6), 1), (at, 2)] {
        let mut state = Analytics {
            span: Span::ThisMonth,
            tab: Tab::Plans,
            ..Analytics::this_computer()
        };
        let clock = Instant::now();
        let ask = state
            .begin_reads_on(at, "Europe/Madrid", clock, 1)
            .plans
            .unwrap();
        assert_eq!(ask.from_ms, ms("2026-12-01T00:00:00+01:00"));
        state.apply_plan_response(
            ask,
            Err(Failure::Refused {
                code: "reply_too_large".into(),
                message: "oversized".into(),
                detail: None,
            }),
        );
        assert!(matches!(
            crate::analytics::plan_table(&state, false, &Default::default()),
            Err(crate::analytics::Notice::Failed(
                crate::analytics::PLAN_TOO_LARGE
            ))
        ));
        assert!(!state.can_show_newest(at.date_naive()));
        assert!(
            state
                .begin_reads_on(at, "Europe/Madrid", clock + crate::analytics::REREAD, 1)
                .plans
                .is_none()
        );
        let next = state
            .begin_reads_on(
                later,
                "Europe/Madrid",
                clock + crate::analytics::REREAD,
                epoch,
            )
            .plans
            .unwrap();
        assert_eq!((next.from_ms, next.to_ms), Span::ThisMonth.bounds(later));
        assert!(!next.newest);
    }
}

#[test]
fn narrowing_plans_never_changes_quota_and_going_back_does_not_reread() {
    let mut state = Analytics {
        span: Span::Quarter,
        tab: Tab::Plans,
        ..Analytics::this_computer()
    };
    let at = Utc.with_ymd_and_hms(2026, 11, 28, 11, 30, 0).unwrap();
    let clock = Instant::now();
    let first = state.begin_reads(at, "UTC", clock);
    let quota = first.quota.unwrap();
    state.apply_quota(
        quota,
        Ok(crate::wire::analytics::History {
            windows: vec![],
            earliest_sample_ms: None,
        }),
    );
    state.apply_plan_response(
        first.plans.unwrap(),
        Err(Failure::Refused {
            code: "reply_too_large".into(),
            message: "oversized".into(),
            detail: None,
        }),
    );
    assert!(state.can_show_newest(at.date_naive()));
    state.show_newest(at.date_naive());
    let narrower = state.begin_reads(at, "UTC", clock + crate::analytics::REREAD);
    let plan = narrower.plans.unwrap();
    assert!(plan.newest);
    assert_eq!(plan.from_ms, ms("2026-10-30T00:00:00Z"));
    assert_eq!(plan.to_ms, at.timestamp_millis());
    let still_quota = narrower.quota.unwrap();
    let body = |ask: crate::analytics::SpanAsk| {
        serde_json::to_vec(&params(ask.from_ms, ask.to_ms, ask.grain, None)).unwrap()
    };
    assert_eq!(body(quota), body(still_quota));
    assert_eq!(
        state.plan_range_note(at.date_naive()).as_deref(),
        Some("30 Oct – 28 Nov 2026 · the newest 30 days of the span")
    );
    state.show_whole();
    assert!(state.begin_reads(at, "UTC", clock).plans.is_none());
    assert!(state.can_show_newest(at.date_naive()));
}

fn on(today: NaiveDate) -> Limits {
    Limits {
        today,
        earliest: None,
    }
}

fn picked(first: NaiveDate, last: NaiveDate) -> Span {
    Dates::ordered(first, last).span()
}

/// A day moves a day at a time, and dates that are today's or yesterday's
/// take those names, as the picker gives them.
#[test]
fn a_day_steps_by_one_day_and_lands_on_today_and_yesterday_by_name() {
    let limits = on(day(2026, 12, 10));
    let eighth = picked(day(2026, 12, 8), day(2026, 12, 8));
    assert_eq!(
        Span::Today.stepped(Step::Earlier, limits),
        Some(Span::Yesterday)
    );
    assert_eq!(Span::Yesterday.stepped(Step::Earlier, limits), Some(eighth));
    assert_eq!(
        eighth.stepped(Step::Earlier, limits),
        Some(picked(day(2026, 12, 7), day(2026, 12, 7)))
    );
    assert_eq!(eighth.stepped(Step::Later, limits), Some(Span::Yesterday));
    assert_eq!(
        Span::Yesterday.stepped(Step::Later, limits),
        Some(Span::Today)
    );
    assert_eq!(Span::Today.stepped(Step::Later, limits), None);
}

#[test]
fn the_last_days_and_picked_days_step_by_their_own_length() {
    let today = day(2026, 12, 10);
    let limits = on(today);
    let week_before = picked(day(2026, 11, 27), day(2026, 12, 3));
    assert_eq!(Span::Week.stepped(Step::Earlier, limits), Some(week_before));
    assert_eq!(week_before.stepped(Step::Later, limits), Some(Span::Week));
    for span in [Span::Month, Span::Quarter] {
        let dates = span.dates(today);
        let back = Days::new(dates.day_count());
        assert_eq!(
            span.stepped(Step::Earlier, limits),
            Some(picked(dates.first - back, dates.last - back)),
            "{span:?}"
        );
    }
    let three = picked(day(2026, 12, 1), day(2026, 12, 3));
    assert_eq!(
        three.stepped(Step::Earlier, limits),
        Some(picked(day(2026, 11, 28), day(2026, 11, 30)))
    );
    assert_eq!(
        three.stepped(Step::Later, limits),
        Some(picked(day(2026, 12, 4), day(2026, 12, 6)))
    );
}

/// A step later that would pass today ends today instead, as long as
/// before; once a span ends today it has nowhere later to go.
#[test]
fn a_step_later_never_passes_today_and_keeps_the_length() {
    let today = day(2026, 12, 10);
    let limits = on(today);
    assert_eq!(
        picked(day(2026, 12, 6), day(2026, 12, 8)).stepped(Step::Later, limits),
        Some(picked(day(2026, 12, 8), today))
    );
    assert_eq!(
        picked(day(2026, 12, 1), day(2026, 12, 7)).stepped(Step::Later, limits),
        Some(Span::Week)
    );
    for span in [
        Span::Week,
        Span::Month,
        Span::Quarter,
        Span::ThisMonth,
        picked(day(2026, 12, 8), today),
    ] {
        assert_eq!(span.stepped(Step::Later, limits), None, "{span:?}");
    }
}

#[test]
fn months_step_by_whole_calendar_months() {
    let today = day(2026, 12, 10);
    let limits = on(today);
    let october = picked(day(2026, 10, 1), day(2026, 10, 31));
    assert_eq!(
        Span::ThisMonth.stepped(Step::Earlier, limits),
        Some(Span::LastMonth)
    );
    assert_eq!(
        Span::LastMonth.stepped(Step::Earlier, limits),
        Some(october)
    );
    assert_eq!(october.stepped(Step::Later, limits), Some(Span::LastMonth));
    assert_eq!(
        Span::LastMonth.stepped(Step::Later, limits),
        Some(Span::ThisMonth)
    );
    let january = picked(day(2026, 1, 1), day(2026, 1, 31));
    let february = picked(day(2026, 2, 1), day(2026, 2, 28));
    let march = picked(day(2026, 3, 1), day(2026, 3, 31));
    assert_eq!(january.stepped(Step::Later, limits), Some(february));
    assert_eq!(february.stepped(Step::Later, limits), Some(march));
    assert_eq!(march.stepped(Step::Earlier, limits), Some(february));
    assert_eq!(february.stepped(Step::Earlier, limits), Some(january));
    assert_eq!(
        picked(day(2025, 12, 1), day(2025, 12, 31)).stepped(Step::Later, limits),
        Some(january)
    );
    // The last day of January alone is a day, not a month.
    assert_eq!(
        picked(day(2026, 1, 31), day(2026, 1, 31)).stepped(Step::Later, limits),
        Some(picked(day(2026, 2, 1), day(2026, 2, 1)))
    );
}

/// On the last day of a 30-day month the last 30 days are that whole
/// month, but they are still the last 30 days and move by 30.
#[test]
fn the_last_thirty_days_step_by_days_on_a_day_they_are_a_whole_month() {
    let limits = on(day(2026, 11, 30));
    assert_eq!(
        Span::Month.stepped(Step::Earlier, limits),
        Some(picked(day(2026, 10, 2), day(2026, 10, 31)))
    );
}

/// On the 7th this month's dates are the last 7 days' too: a month's step
/// lands on This month, and a step of days on the name the picker lists
/// first.
#[test]
fn a_month_step_keeps_a_months_name_and_a_day_step_the_pickers_first() {
    let limits = on(day(2026, 12, 7));
    assert_eq!(
        Span::LastMonth.stepped(Step::Later, limits),
        Some(Span::ThisMonth)
    );
    assert_eq!(
        picked(day(2026, 11, 24), day(2026, 11, 30)).stepped(Step::Later, limits),
        Some(Span::Week)
    );
}

#[test]
fn a_step_earlier_stops_at_the_first_recorded_day() {
    let today = day(2026, 12, 10);
    let limits = Limits {
        today,
        earliest: Some(day(2026, 12, 5)),
    };
    let fifth = picked(day(2026, 12, 5), day(2026, 12, 7));
    assert_eq!(
        picked(day(2026, 12, 6), day(2026, 12, 8)).stepped(Step::Earlier, limits),
        Some(fifth)
    );
    assert_eq!(fifth.stepped(Step::Earlier, limits), None);
    assert_eq!(Span::Week.stepped(Step::Earlier, limits), None);
    assert_eq!(
        Span::Today.stepped(Step::Earlier, limits),
        Some(Span::Yesterday)
    );
    assert_eq!(
        fifth.stepped(Step::Earlier, on(today)),
        Some(picked(day(2026, 12, 2), day(2026, 12, 4)))
    );
    // A month stays whole though it starts before the first recorded day,
    // and goes no further back.
    let limits = Limits {
        today,
        earliest: Some(day(2026, 11, 15)),
    };
    assert_eq!(
        Span::ThisMonth.stepped(Step::Earlier, limits),
        Some(Span::LastMonth)
    );
    assert_eq!(Span::LastMonth.stepped(Step::Earlier, limits), None);
}

#[test]
fn the_button_words_put_a_quick_name_before_the_dates() {
    let today = day(2026, 12, 10);
    assert_eq!(Span::Today.button_words(today), "Today 10 Dec");
    assert_eq!(Span::Yesterday.button_words(today), "Yesterday 9 Dec");
    assert_eq!(
        picked(day(2026, 12, 1), day(2026, 12, 3)).button_words(today),
        "1 – 3 Dec 2026"
    );
}
