use super::*;
use chrono::{TimeDelta, Utc};

fn at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap()
}

fn day(delta: i64) -> Span {
    let day = (at() + TimeDelta::days(delta)).date_naive();
    Span::Custom {
        first: day,
        last: day,
    }
}

fn answer(held: &mut Analytics, ask: &spend::ReportAsk) {
    let data = crate::wire::analytics::report::report(include_bytes!(
        "../../../../../fixtures/analytics-reads-v5/range-attribution-where.json"
    ));
    held.reports.apply(ask, data);
}

#[test]
fn explore_keeps_its_drawn_day_until_the_latest_choice_answers() {
    let mut held = Analytics::this_computer();
    held.tab = Tab::Explore;
    held.set_span(day(0));
    let clock = Instant::now();
    let reads = held.begin_reads(at(), "UTC", clock);
    answer(&mut held, &reads.reports[0]);
    assert!(held.advance_display(at(), clock));
    let version = held.display_version();

    held.set_span(day(-1));
    let earlier = held.begin_reads(at(), "UTC", clock).reports.remove(0);
    assert!(held.advance_display(at(), clock));
    assert_eq!(held.waiting(), Waiting::Pending);
    assert_eq!(held.display_wake(clock), Some(FADE));
    assert!(!held.advance_display(at(), clock + FADE - Duration::from_millis(1)));
    assert!(held.advance_display(at(), clock + FADE));
    assert_eq!(held.waiting().opacity(), 0.55);
    assert!(!held.can_act_on_content());
    assert_eq!(held.display_version(), version);
    assert_eq!(held.drawn_selection().span, day(0));

    held.set_span(day(-2));
    let latest = held
        .begin_reads(at(), "UTC", clock + FADE)
        .reports
        .remove(0);
    answer(&mut held, &earlier);
    assert!(!held.advance_display(at(), clock + FADE));
    assert_eq!(held.drawn_selection().span, day(0));
    assert_eq!(held.display_version(), version);

    answer(&mut held, &latest);
    assert!(held.advance_display(at(), clock + FADE));
    assert_eq!(held.drawn_selection().span, day(-2));
    assert_eq!(held.display_version(), version + 1);
    assert_eq!(held.waiting(), Waiting::Ready);
    assert!(held.can_act_on_content());
    assert!(!held.advance_display(at(), clock + READING));

    held.set_span(day(-1));
    assert!(held.advance_display(at(), clock + READING));
    assert_eq!(held.drawn_selection().span, day(-1));
    assert_eq!(held.waiting(), Waiting::Ready);
    held.swap_dimensions();
    assert!(held.advance_display(at(), clock + READING));
    assert_eq!(held.waiting(), Waiting::Ready);
}

#[test]
fn overview_commits_every_answer_together_including_a_failed_component() {
    let mut held = Analytics::this_computer();
    held.set_span(day(0));
    let clock = Instant::now();
    for ask in held.begin_reads(at(), "UTC", clock).reports {
        answer(&mut held, &ask);
    }
    assert!(held.advance_display(at(), clock));
    let before = held.display_version();
    held.set_span(day(-1));
    let mut asks = held.begin_reads(at(), "UTC", clock).reports;
    let last = asks.pop().expect("at least one ranked list");
    for ask in asks {
        answer(&mut held, &ask);
    }
    assert!(held.advance_display(at(), clock));
    assert_eq!(held.display_version(), before);
    assert_eq!(held.drawn_selection().span, day(0));
    assert!(held.advance_display(at(), clock + READING));
    assert_eq!(held.waiting(), Waiting::Reading);
    assert_eq!(held.display_wake(clock + READING), None);

    held.reports
        .apply(&last, Err(Failure::Transport("Unavailable".into())));
    assert!(held.advance_display(at(), clock + READING));
    assert_eq!(held.display_version(), before + 1);
    assert_eq!(held.drawn_selection().span, day(-1));
    assert_eq!(held.waiting(), Waiting::Ready);
}

#[test]
fn neighbour_reads_wait_for_rest_and_never_delay_the_next_choice() {
    use crate::wire::analytics::report::report_scoped;

    let mut held = Analytics::this_computer();
    held.tab = Tab::Explore;
    held.set_span(day(-2));
    let epoch = 5;
    let clock = Instant::now();
    let answer = |held: &mut Analytics, ask: &spend::ReportAsk, time| {
        let report = report_scoped(
            include_bytes!(
                "../../../../../fixtures/analytics-reads-v5/range-attribution-where.json"
            ),
            Computers::This,
        );
        held.apply_report_received(ask, report, epoch, at(), "UTC", time)
    };
    let first = held
        .begin_reads_on(at(), "UTC", clock, epoch)
        .reports
        .remove(0);
    assert!(answer(&mut held, &first, clock));
    held.advance_display(at(), clock);
    let (ask, wake) = held.read_neighbour(at(), "UTC", clock, epoch);
    assert!(ask.is_none());
    assert_eq!(wake, Some(Duration::from_millis(400)));
    let (ask, _) = held.read_neighbour(at(), "UTC", clock + Duration::from_millis(399), epoch);
    assert!(ask.is_none());
    let rest = clock + Duration::from_millis(400);
    let earlier = held
        .read_neighbour(at(), "UTC", rest, epoch)
        .0
        .expect("earlier neighbour");
    assert_eq!(earlier.key.span, day(-3));
    assert!(
        held.read_neighbour(at(), "UTC", rest, epoch).0.is_none(),
        "only one neighbour at a time"
    );

    held.set_span(Span::Yesterday);
    let chosen = held
        .begin_reads_on(at(), "UTC", rest, epoch)
        .reports
        .remove(0);
    assert_eq!(chosen.key.span, Span::Yesterday);
    held.advance_display(at(), rest);
    assert!(!answer(&mut held, &earlier, rest));
    assert_eq!(held.drawn_selection().span, day(-2));
    let late = rest + Duration::from_millis(1501);
    assert!(answer(&mut held, &chosen, late));
    assert!(held.advance_display(at(), late));
    assert_eq!(held.drawn_selection().span, Span::Yesterday);
    let (ask, wake) = held.read_neighbour(at(), "UTC", late, epoch);
    assert!(
        ask.is_none() && wake.is_none(),
        "the slow foreground read suppresses reading ahead"
    );
    assert!(
        held.begin_reads_on(at(), "UTC", late + REREAD, epoch)
            .reports
            .is_empty(),
        "a finished day is only read once"
    );
}
