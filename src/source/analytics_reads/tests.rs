use super::*;
use crate::screen_tests::{settle, window_of};
use alfonso_core::analytics::Tab;
use chrono::Local;

#[test]
fn overview_asks_once_until_due_and_never_while_hidden() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        s.model.source = Source::Live;
        s.show_view_keyed("Analytics");
    });
    settle(&mut rt, 2);
    let shown = Demand::visible(&rt.state, crate::state::FIRST);
    let mut held = Analytics::default();
    let at = Local::now();
    let clock = Instant::now();
    let first = shown.begin(&mut held, at, "UTC", clock);
    assert_eq!(
        first.reports.len(),
        5,
        "the Overview's lists, chart and past split"
    );
    assert!(first.quota.is_none() && first.plans.is_none());
    assert!(shown.begin(&mut held, at, "UTC", clock).reports.is_empty());
    assert_eq!(
        held.read_wait(clock),
        None,
        "each pending read wakes on its own answer"
    );

    for ask in &first.reports {
        held.reports.apply(
            ask,
            Err(ledger::Failure::Transport(
                "Spending Tracker can't split by that yet.".into(),
            )),
        );
    }
    assert_eq!(held.read_wait(clock), Some(analytics::RETRY_AFTER));
    assert!(shown.begin(&mut held, at, "UTC", clock).reports.is_empty());

    let due = clock + analytics::RETRY_AFTER;
    rt.update(|s, _| s.show_view_keyed("Rooms"));
    settle(&mut rt, 2);
    let hidden = Demand::visible(&rt.state, crate::state::FIRST);
    assert!(
        hidden.begin(&mut held, at, "UTC", due).reports.is_empty(),
        "leaving Analytics stops new reads"
    );
    assert_eq!(
        shown.begin(&mut held, at, "UTC", due).reports.len(),
        5,
        "returning can start each overdue read"
    );
}

/// Explore only asks for the visible table, then waits for its next retry.
#[test]
fn explore_asks_for_one_crossed_report_until_due_and_never_while_hidden() {
    let (shown, hidden) = visibility();
    let mut held = Analytics::default();
    held.tab = Tab::Explore;
    let at = Local::now();
    let clock = Instant::now();
    assert_nothing(hidden.begin(&mut held, at, "UTC", clock));
    let mut first = shown.begin(&mut held, at, "UTC", clock);
    assert_eq!(first.reports.len(), 1);
    assert!(first.plans.is_none() && first.quota.is_none());
    assert_nothing(shown.begin(&mut held, at, "UTC", clock));
    held.reports.apply(
        &first.reports.pop().unwrap(),
        Err(ledger::Failure::Transport("Table read refused.".into())),
    );
    assert_eq!(held.read_wait(clock), Some(analytics::RETRY_AFTER));
    assert_nothing(shown.begin(&mut held, at, "UTC", clock));
    let due = clock + analytics::RETRY_AFTER;
    assert_nothing(hidden.begin(&mut held, at, "UTC", due));
    assert_eq!(shown.begin(&mut held, at, "UTC", due).reports.len(), 1);
}

#[test]
fn explore_swap_reuses_the_pending_report_with_its_filters_and_metric() {
    use ledger::report::Grouping;
    let (shown, _) = visibility();
    let mut held = Analytics::default();
    held.tab = Tab::Explore;
    held.metric = analytics::spend::Metric::Tokens;
    held.explore = Some((Grouping::Alfonso, Grouping::Model));
    assert!(held.drill(
        Grouping::Project,
        &analytics::spend::Key::Named("project-a".into())
    ));
    let at = chrono::Utc
        .with_ymd_and_hms(2026, 11, 20, 12, 0, 0)
        .unwrap();
    let clock = Instant::now();
    let first = shown.begin(&mut held, at, "UTC", clock);
    let [ask] = first.reports.as_slice() else {
        panic!("expected one crossed report")
    };
    assert_eq!(ask.key.groups, [Grouping::Alfonso, Grouping::Model]);
    assert_eq!(
        ask.key.filters,
        [(Grouping::Project, Some("project-a".into()))]
    );
    held.swap_dimensions();
    assert_eq!(held.explore(), (Grouping::Model, Grouping::Alfonso));
    assert_eq!(held.metric, analytics::spend::Metric::Tokens);
    assert_eq!(held.wanted(), std::slice::from_ref(&ask.key));
    assert_nothing(shown.begin(&mut held, at, "UTC", clock));
    held.reports
        .apply(ask, Err(ledger::Failure::Transport("Unavailable".into())));
    assert_eq!(held.read_wait(clock), Some(analytics::RETRY_AFTER));
}

#[test]
fn a_dimension_pick_closes_the_menu_and_asks_once_for_the_new_pair() {
    use crate::screen_tests::{click, rect_of, top_of};
    use ledger::report::Grouping;
    use rune::{Key, KeyEvent, Mods};

    let mut rt = window_of((1000., 760.));
    rt.update(|s, _| {
        crate::analytics_scenes::analytics_explore_scene(s);
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut rt, 3);
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find_map(|(id, component)| (component == Component::Analytics).then_some(id))
        .unwrap();
    let at = rt.state.panes.analytics.replay_at.unwrap();
    let clock = Instant::now();
    let begin = |rt: &mut rune::Runtime<App>| {
        let shown = Demand::visible(&rt.state, crate::state::FIRST);
        shown.begin(&mut rt.state.data.analytics, at, "UTC", clock)
    };
    let tap = |rt: &mut rune::Runtime<App>, key: &str| {
        let rect = rect_of(rt, key).unwrap();
        click(rt, rect);
        settle(rt, 2);
    };
    assert_nothing(begin(&mut rt));
    tap(&mut rt, &format!("analytics-{pane}-rows"));
    assert_nothing(begin(&mut rt));
    let project = rt
        .elements()
        .into_iter()
        .find(|el| el.role == "menuitemradio" && el.label.as_deref() == Some("Project folder"))
        .unwrap();
    click(&mut rt, project.rect);
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.data.analytics.explore(),
        (Grouping::Project, Grouping::Alfonso)
    );
    assert!(rect_of(&rt, crate::menu::SURFACE).is_none());
    let first = begin(&mut rt);
    let [ask] = first.reports.as_slice() else {
        panic!("expected one table read");
    };
    assert_eq!(ask.key.groups, [Grouping::Project, Grouping::Alfonso]);
    assert!(first.plans.is_none() && first.quota.is_none());
    assert_nothing(begin(&mut rt));

    // The ledger, not the menu, decides whether it can combine the pair.
    rt.update(|s, _| {
        let refused = ledger::report::report(include_bytes!(
            "../../../fixtures/analytics-reads-v4/attribution-combination-legacy-project.json"
        ));
        s.data.analytics.reports.apply(ask, refused);
    });
    settle(&mut rt, 2);
    assert!(
        top_of(
            &rt,
            "Spending Tracker can't split by Fonso and project folder together."
        )
        .is_some()
    );
    assert!(top_of(&rt, "Total").is_none());

    tap(&mut rt, &format!("analytics-{pane}-columns"));
    assert_nothing(begin(&mut rt));
    for key in [Key::Down, Key::Up, Key::Enter] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut rt, 2);
    }
    assert_eq!(
        rt.state.data.analytics.explore(),
        (Grouping::Project, Grouping::Model)
    );
    assert!(rect_of(&rt, crate::menu::SURFACE).is_none());
    let next = begin(&mut rt);
    let [ask] = next.reports.as_slice() else {
        panic!("expected one table read");
    };
    assert_eq!(ask.key.groups, [Grouping::Project, Grouping::Model]);
    assert!(next.plans.is_none() && next.quota.is_none());
    assert_nothing(begin(&mut rt));
}

/// The plans and quota reads are each asked once and only when in sight and due.
#[test]
fn plans_asks_for_both_reads_until_due_and_never_while_hidden() {
    let (shown, hidden) = visibility();
    let mut held = Analytics::this_computer();
    held.tab = Tab::Plans;
    let at = Local::now();
    let clock = Instant::now();
    assert_nothing(hidden.begin(&mut held, at, "UTC", clock));
    let first = shown.begin(&mut held, at, "UTC", clock);
    assert!(first.reports.is_empty());
    assert_nothing(shown.begin(&mut held, at, "UTC", clock));
    assert_eq!(held.read_wait(clock), None);
    held.apply_plans(first.plans.unwrap(), Err("Plans read refused.".into()));
    held.apply_quota(first.quota.unwrap(), Err("Quota read refused.".into()));
    assert_eq!(held.read_wait(clock), Some(analytics::RETRY_AFTER));
    assert_nothing(shown.begin(&mut held, at, "UTC", clock));
    let due = clock + analytics::RETRY_AFTER;
    assert_nothing(hidden.begin(&mut held, at, "UTC", due));
    let next = shown.begin(&mut held, at, "UTC", due);
    assert!(next.reports.is_empty() && next.plans.is_some() && next.quota.is_some());
    assert_nothing(shown.begin(&mut held, at, "UTC", due));
}

/// Measures demand with Analytics in sight, then with a different live place open.
fn visibility() -> (Demand, Demand) {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        s.model.source = Source::Live;
        s.show_view_keyed("Analytics");
    });
    settle(&mut rt, 2);
    let shown = Demand::visible(&rt.state, crate::state::FIRST);
    rt.update(|s, _| s.show_view_keyed("Rooms"));
    settle(&mut rt, 2);
    (shown, Demand::visible(&rt.state, crate::state::FIRST))
}

/// No Analytics operation should be sent for this read batch.
fn assert_nothing(asks: Reads) {
    assert!(
        asks.reports.is_empty()
            && asks.quota.is_none()
            && asks.plans.is_none()
            && asks.first_recorded.is_none()
    );
}

fn date_window() -> (rune::Runtime<App>, DateTime<Local>, Instant, u64) {
    use chrono::TimeZone;
    let at = Local
        .with_ymd_and_hms(2026, 11, 28, 12, 0, 0)
        .single()
        .unwrap();
    let mut rt = window_of((1400., 850.));
    rt.update(|s, _| {
        crate::analytics_scenes::analytics_explore_scene(s);
        s.panes.analytics.replay_at = Some(at.with_timezone(&s.zone()));
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut rt, 3);
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find_map(|(id, component)| (component == Component::Analytics).then_some(id))
        .unwrap();
    (rt, at, Instant::now(), pane)
}

fn range_reads(rt: &mut rune::Runtime<App>, at: DateTime<Local>, clock: Instant) -> Reads {
    Demand::visible(&rt.state, crate::state::FIRST).begin(
        &mut rt.state.data.analytics,
        at,
        "UTC",
        clock,
    )
}

fn range_click(rt: &mut rune::Runtime<App>, key: &str) {
    let rect = crate::screen_tests::rect_of(rt, key).unwrap_or_else(|| panic!("no control {key}"));
    crate::screen_tests::click(rt, rect);
    settle(rt, 2);
}

fn range_key(rt: &mut rune::Runtime<App>, key: rune::Key) {
    rt.key(rune::KeyEvent {
        key,
        mods: rune::Mods::default(),
    });
    settle(rt, 2);
}

fn assert_custom_read(rt: &mut rune::Runtime<App>, at: DateTime<Local>, clock: Instant) {
    use chrono::TimeZone;
    let reads = range_reads(rt, at, clock);
    let [ask] = reads.reports.as_slice() else {
        panic!("expected one table read")
    };
    let millis = |day| {
        Local
            .with_ymd_and_hms(2026, 11, day, 0, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    };
    let actual = ask.request.params();
    assert_eq!(actual["from_ms"], millis(3));
    assert_eq!(actual["to_ms"], millis(15));
    assert_eq!(actual["grain"], "range");
    assert_nothing(range_reads(rt, at, clock));
}

#[test]
fn the_date_picker_pointer_reads_only_after_the_last_day() {
    use crate::screen_tests::rect_of;
    let (mut rt, at, clock, pane) = date_window();
    let trigger = format!("analytics-{pane}-range");
    range_click(&mut rt, &trigger);
    let panel = rect_of(&rt, "analytics-range-panel").unwrap();
    let button = rect_of(&rt, &trigger).unwrap();
    assert!((panel[0] + panel[2] - button[0] - button[2]).abs() < 1.0);
    assert!(panel[1] >= button[1] + button[3]);
    let opened = range_reads(&mut rt, at, clock);
    assert!(opened.first_recorded.is_some());
    assert!(opened.reports.is_empty());
    range_click(&mut rt, "analytics-range-day-2026-11-14");
    assert_nothing(range_reads(&mut rt, at, clock));
    range_click(&mut rt, "analytics-range-day-2026-11-03");
    assert!(rect_of(&rt, "analytics-range-panel").is_none());
    assert_custom_read(&mut rt, at, clock);
}

#[test]
fn the_date_picker_keyboard_reads_the_same_bounds() {
    use rune::Key;
    let (mut rt, at, clock, _) = date_window();
    for key in [
        Key::Tab,
        Key::Text("t".into()),
        Key::Tab,
        Key::Up,
        Key::Up,
        Key::Enter,
    ] {
        range_key(&mut rt, key);
    }
    assert!(range_reads(&mut rt, at, clock).reports.is_empty());
    for key in [
        Key::Up,
        Key::Left,
        Key::Left,
        Key::Left,
        Key::Left,
        Key::Text(" ".into()),
    ] {
        range_key(&mut rt, key);
    }
    assert_custom_read(&mut rt, at, clock);
}

#[test]
fn escape_discards_the_first_day_without_a_span_read() {
    use rune::Key;
    let (mut rt, at, clock, pane) = date_window();
    range_click(&mut rt, &format!("analytics-{pane}-range"));
    assert!(range_reads(&mut rt, at, clock).first_recorded.is_some());
    range_click(&mut rt, "analytics-range-day-2026-11-14");
    range_key(&mut rt, Key::Escape);
    assert!(crate::screen_tests::rect_of(&rt, "analytics-range-panel").is_none());
    assert_eq!(rt.state.data.analytics.span, analytics::Span::Week);
    assert_nothing(range_reads(&mut rt, at, clock));
}
