//! Analytics pictures replayed from recorded replies, with no connection.

use crate::panes::analytics::runs_cases;
use crate::panes::analytics::runs_scenes::{self, framed};
use crate::state::App;
use crate::views::Component;
use crate::{Scene, pane_alone, panes};

pub(crate) mod held;

/// The Analytics pane's pictures, drawn from recorded replies.
pub(crate) const SCENES: &[Scene] = &[
    ("analytics-damaged", |s| damaged(s, false)),
    ("analytics-damaged-with-values", |s| damaged(s, true)),
    ("analytics-credit", |s| runs_scenes::credit(s, false)),
    ("analytics-credit-detail", |s| runs_scenes::credit(s, true)),
    ("analytics-live", |s| {
        live_analytics_readings(s, false);
        s.show_view_keyed("Analytics");
    }),
    ("pane-analytics-live", live_analytics_scene),
    ("pane-analytics-shared-credit", |s| {
        shared_credit_report(
            s,
            alfonso_core::analytics::Tab::Overview,
            SHARED_CREDIT_REPORT,
        );
    }),
    (
        "pane-analytics-runs-shared-credit",
        runs_scenes::shared_credit,
    ),
    ("pane-analytics-changes", analytics_changes_scene),
    ("pane-analytics-estimate", analytics_estimate_scene),
    ("pane-analytics-open-day", analytics_open_day_scene),
    (
        "pane-analytics-explore-open-day",
        analytics_explore_open_day_scene,
    ),
    ("pane-analytics-explore", analytics_explore_scene),
    (
        "pane-analytics-worker-folders",
        analytics_worker_folders_scene,
    ),
    (
        "pane-analytics-explore-notes",
        analytics_explore_notes_scene,
    ),
    ("analytics-explore-dec24", |s| held::picture(s, false, 0)),
    ("analytics-explore-dec23-waiting", |s| {
        held::picture(s, false, 1)
    }),
    ("analytics-explore-dec23", |s| held::picture(s, false, 2)),
    ("analytics-overview-dec23-waiting", |s| {
        held::picture(s, true, 1)
    }),
    (
        "pane-analytics-explore-picked",
        analytics_explore_picked_scene,
    ),
    ("pane-analytics-explore-rows", analytics_explore_rows_scene),
    ("pane-analytics-explore-long", analytics_explore_long_scene),
    (
        "pane-analytics-explore-long-picked",
        analytics_explore_long_picked_scene,
    ),
    (
        "pane-analytics-explore-columns",
        analytics_explore_columns_scene,
    ),
    ("pane-analytics-plans", analytics_plans_scene),
    ("analytics-range-closed", |s| {
        analytics_range_scene(s, "closed")
    }),
    ("analytics-range-open", |s| analytics_range_scene(s, "open")),
    ("analytics-range-picking", |s| {
        analytics_range_scene(s, "picking")
    }),
    ("analytics-range-custom", |s| {
        analytics_range_scene(s, "custom")
    }),
    ("analytics-range-earliest", |s| {
        analytics_range_scene(s, "earliest")
    }),
    ("analytics-range-limit", |s| {
        analytics_range_scene(s, "limit")
    }),
    ("analytics-range-rail", |s| analytics_range_scene(s, "rail")),
    ("analytics-range-today", |s| {
        analytics_range_scene(s, "today")
    }),
    ("analytics-range-yesterday", |s| {
        analytics_range_scene(s, "yesterday")
    }),
    ("analytics-range-today-narrow", |s| {
        analytics_range_scene(s, "today-narrow")
    }),
    ("analytics-range-yesterday-narrow", |s| {
        analytics_range_scene(s, "yesterday-narrow")
    }),
    ("analytics-range-custom-narrow", |s| {
        analytics_range_scene(s, "custom-narrow")
    }),
    ("pane-analytics-model", analytics_model_scene),
    ("pane-analytics-alfonso", analytics_alfonso_scene),
    ("pane-analytics-runs", panes::analytics::runs_scenes::day),
    (
        "pane-analytics-runs-busy",
        panes::analytics::runs_scenes::busy,
    ),
    (
        "pane-analytics-runs-long",
        panes::analytics::runs_scenes::long,
    ),
    (
        "pane-analytics-runs-reading",
        panes::analytics::runs_scenes::reading,
    ),
    (
        "pane-analytics-runs-failed",
        panes::analytics::runs_scenes::failed,
    ),
    (
        "pane-analytics-runs-update-failed",
        panes::analytics::runs_scenes::update_failed,
    ),
    (
        "pane-analytics-runs-too-long",
        panes::analytics::runs_scenes::too_long,
    ),
    (
        "pane-analytics-runs-filtered",
        panes::analytics::runs_scenes::filtered,
    ),
    (
        "pane-analytics-runs-filter-work",
        panes::analytics::runs_scenes::work_picker,
    ),
    (
        "pane-analytics-runs-filter-runner",
        panes::analytics::runs_scenes::runner_picker,
    ),
    (
        "pane-analytics-runs-filter-workspace",
        panes::analytics::runs_scenes::workspace_picker,
    ),
    (
        "pane-analytics-runs-filter-status",
        panes::analytics::runs_scenes::status_picker,
    ),
    (
        "pane-analytics-runs-blocked",
        panes::analytics::runs_scenes::blocked,
    ),
    (
        "pane-analytics-runs-from-explore",
        panes::analytics::runs_scenes::from_explore,
    ),
    ("pane-analytics-runs-amounts", runs_cases::amounts),
    ("pane-analytics-runs-coverage", runs_cases::coverage),
    ("pane-analytics-runs-cache", runs_cases::cache),
    ("runs-state-frame", |s| framed(s, runs_scenes::reading)),
    ("runs-state-all", |s| framed(s, runs_scenes::day)),
    ("runs-state-filtered", |s| framed(s, runs_scenes::filtered)),
    ("runs-state-carry", |s| {
        framed(s, runs_scenes::detail_continued)
    }),
    ("runs-state-running", |s| framed(s, runs_scenes::running)),
    ("runs-state-from", |s| framed(s, runs_scenes::from_explore)),
    ("runs-state-none", |s| framed(s, runs_scenes::none)),
    ("runs-state-explore", |s| framed(s, runs_scenes::explore)),
    ("runs-state-detail", |s| framed(s, runs_scenes::detail)),
    ("runs-state-date", |s| framed(s, runs_scenes::dates)),
    ("runs-state-info", |s| framed(s, runs_scenes::info)),
    ("runs-state-workspace", |s| {
        framed(s, runs_scenes::workspace_checked)
    }),
    ("runs-state-project", |s| {
        framed(s, runs_scenes::project_picker)
    }),
    ("runs-state-alfonso", |s| {
        framed(s, runs_scenes::alfonso_picker)
    }),
    ("runs-state-type", |s| framed(s, runs_scenes::work_picker)),
    ("runs-state-runner", |s| framed(s, runs_scenes::runner_both)),
    ("runs-state-status", |s| {
        framed(s, runs_scenes::status_picker)
    }),
];

const DAMAGED_REPLY: &[u8] =
    include_bytes!("../fixtures/store-damaged-astrocyte-v1.1/request-refused.json");

pub(crate) fn damaged(s: &mut App, keep_values: bool) {
    replay_damaged(s, keep_values);
}

pub(crate) fn replay_damaged(
    s: &mut App,
    keep_values: bool,
) -> alfonso_core::analytics::spend::ReportAsk {
    use alfonso_core::analytics::{Analytics, Span, call_failure, spend::RowUse};
    use chrono::{NaiveDate, TimeZone as _};
    use subc_client_rs::CallError;

    s.show_view_keyed("Analytics");
    *s.windows.scene_mut().rail_open = false;
    let at = s
        .zone()
        .with_ymd_and_hms(2025, 3, 2, 12, 0, 0)
        .single()
        .unwrap();
    s.panes.analytics.replay_at = Some(at);
    let held = &mut s.data.analytics;
    **held = Analytics::default();
    held.set_span(Span::Custom {
        first: NaiveDate::from_ymd_opt(2025, 1, 15).unwrap(),
        last: at.date_naive(),
    });
    let key = held.key(vec![held.split()], false, RowUse::Buckets);
    let ask = held
        .reports
        .begin(&key, at, "UTC")
        .expect("first overview read");
    if keep_values {
        held.reports.apply(&ask, Ok(damaged_scene_values()));
    }
    let refusal =
        CallError::Module(serde_json::from_slice(DAMAGED_REPLY).expect("recorded refusal"));
    held.reports.apply(&ask, Err(call_failure(&refusal)));
    ask
}

pub(crate) fn damaged_scene_values() -> alfonso_core::wire::analytics::report::Report {
    use chrono::TimeZone as _;
    let mut report = alfonso_core::wire::analytics::report::report(include_bytes!(
        "../fixtures/analytics-reads-v4/attribution-alfonso-model.json"
    ))
    .expect("recorded overview");
    // Put the demo buckets inside the pictured range without changing the amounts.
    let offset = chrono::Utc
        .with_ymd_and_hms(2025, 2, 17, 0, 0, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    for row in &mut report.rows {
        row.bucket_start_ms += offset;
        row.bucket_end_ms += offset;
    }
    report
}

/// Runs states and the scene that draws each, in the order they are checked.
#[cfg(test)]
pub(crate) const RUNS_STATES: [(&str, &str); 17] = [
    ("frame", "runs-state-frame"),
    ("all", "runs-state-all"),
    ("filtered", "runs-state-filtered"),
    ("carry", "runs-state-carry"),
    ("running", "runs-state-running"),
    ("from", "runs-state-from"),
    ("none", "runs-state-none"),
    ("explore", "runs-state-explore"),
    ("detail", "runs-state-detail"),
    ("date", "runs-state-date"),
    ("info", "runs-state-info"),
    ("workspace", "runs-state-workspace"),
    ("project", "runs-state-project"),
    ("alfonso", "runs-state-alfonso"),
    ("type", "runs-state-type"),
    ("runner", "runs-state-runner"),
    ("status", "runs-state-status"),
];

/// Draws the Overview from recorded Analytics replies with no connection.
pub(crate) fn live_analytics_scene(s: &mut App) {
    pane_alone(s, Component::Analytics);
    live_analytics_readings(s, false);
    // The recording names a Fonso the sample fleet doesn't list. Give that
    // id a model entry so its pictures cover both known and unnamed Fonsos.
    if !s
        .model
        .agents
        .iter()
        .any(|agent| agent.id == "agent_fixture")
    {
        let mut fixture = s.model.agents.first().cloned().expect("a sample Fonso");
        fixture.id = "agent_fixture".into();
        fixture.name = "agent_fixture".into();
        s.model.agents.push(fixture);
    }
}

pub(crate) const SHARED_CREDIT_REPORT: &[u8] =
    include_bytes!("../fixtures/shared-credit-history-v1/multi-month-report.json");

pub(crate) fn shared_credit_report(s: &mut App, tab: alfonso_core::analytics::Tab, reply: &[u8]) {
    use alfonso_core::analytics::Span;
    use alfonso_core::wire::analytics::{
        computers::Computers,
        report::{Grouping, report_scoped},
    };
    use chrono::{NaiveDate, TimeZone as _};

    pane_alone(s, Component::Analytics);
    let at = s
        .zone()
        .with_ymd_and_hms(2025, 3, 3, 12, 0, 0)
        .single()
        .unwrap();
    s.panes.analytics.replay_at = Some(at);
    let held = &mut s.data.analytics;
    held.set_computers(Computers::All);
    held.set_shared_credit_history(true);
    held.set_span(Span::Custom {
        first: NaiveDate::from_ymd_opt(2025, 1, 15).unwrap(),
        last: NaiveDate::from_ymd_opt(2025, 3, 2).unwrap(),
    });
    held.tab = tab;
    held.split = Some(Grouping::Model);
    let answer = report_scoped(reply, Computers::All).expect("recorded shared-credit report");
    let reads = held.begin_reads_with_picker(at, "UTC", std::time::Instant::now(), 1, false);
    for ask in &reads.reports {
        held.apply_report_at(ask, Ok(answer.clone()), 1, at, "UTC");
    }
}

/// Gives the Fonso split a preceding week so the biggest-changes rows are
/// visible beside the ranked Fonso list.
pub(crate) fn analytics_changes_scene(s: &mut App) {
    use alfonso_core::analytics::spend::RowUse;
    use alfonso_core::wire::analytics::report::Grouping;

    live_analytics_scene(s);
    s.data.analytics.split = Some(Grouping::Alfonso);
    let at = s
        .panes
        .analytics
        .replay_at
        .expect("recorded Analytics time");
    let held = &mut s.data.analytics;
    let current = held.key(vec![Grouping::Alfonso], false, RowUse::Buckets);
    let mut previous = held
        .reports
        .get(&current)
        .and_then(|read| read.as_ref().ok())
        .cloned()
        .expect("the current Fonso report");
    // An empty preceding week gives every current group a visible change.
    previous.rows.clear();
    previous.totals.clear();
    let past = held.key(vec![Grouping::Alfonso], true, RowUse::Buckets);
    let ask = held
        .reports
        .begin(&past, at, "UTC")
        .expect("the preceding Fonso report");
    held.reports.apply(&ask, Ok(previous));
}

/// Christmas Day, just after two, with plans that were used every day of both
/// weeks. Today's fees are only added once the day has ended, so the cost of
/// the week is a lower bound. One model has no plan: its provider charges an
/// API key for each call, so its cost of today is known. The replies above
/// are of a day long over, where nothing is missing.
pub(crate) fn analytics_open_day_scene(s: &mut App) {
    use alfonso_core::analytics::{Analytics, spend::RowUse};
    use alfonso_core::wire::analytics::report::{Grouping, Report, report};
    use chrono::TimeZone as _;

    pane_alone(s, Component::Analytics);
    let at = s
        .zone()
        .with_ymd_and_hms(2026, 12, 25, 14, 5, 0)
        .single()
        .expect("an afternoon");
    let sample = report(include_bytes!("../fixtures/analytics-reads-v7/plan.json"))
        .expect("pinned plan report");
    let fonsos: Vec<String> = s
        .model
        .agents
        .iter()
        .take(3)
        .map(|agent| agent.id.clone())
        .collect();
    // Each model's list price and cost of a day, in cents, the program it
    // ran in, and whether a plan pays for it.
    let models = [
        ("claude-opus-5", "claude-code", 2_840, 430, true),
        ("claude-sonnet-5", "broca", 910, 215, true),
        ("gpt-6", "broca", 160, 160, false),
    ];
    // The days `back` days before today, some busier than others.
    let served = |back: std::ops::Range<u64>| -> Report {
        let mut served = sample.clone();
        served.rows.clear();
        for ago in back {
            let day = at
                .date_naive()
                .checked_sub_days(chrono::Days::new(ago))
                .and_then(|day| day.and_hms_opt(0, 0, 0))
                .and_then(|day| s.zone().from_local_datetime(&day).earliest())
                .expect("a midnight")
                .timestamp_millis();
            for (place, (model, program, list, cost, plan)) in models.into_iter().enumerate() {
                let mut row = sample.rows[0].clone();
                row.bucket_start_ms = day;
                row.bucket_end_ms = day + 24 * 60 * 60 * 1000;
                for (grouping, name) in [
                    (Grouping::Model, model),
                    (Grouping::Harness, program),
                    (Grouping::Alfonso, fonsos[place].as_str()),
                    (
                        Grouping::Workload,
                        if place == 1 { "mason" } else { "chat" },
                    ),
                    (Grouping::ProjectId, "pj-bakery"),
                ] {
                    row.groups.insert(grouping, Some(name.to_owned()));
                }
                let busy = 60 + 20 * ((ago as i64 + place as i64) % 4);
                let missing = plan && ago == 0;
                let amounts = &mut row.amounts;
                amounts.list_value.as_mut().unwrap().nanos = list * busy * 100_000;
                let deduced = amounts.deduced.as_mut().unwrap();
                deduced.nanos = if missing { 0 } else { cost * busy * 100_000 };
                deduced.pending_days = u64::from(missing);
                if !plan {
                    amounts.total_nanos = cost * busy * 100_000;
                }
                served.rows.push(row);
            }
        }
        let total = &mut served.totals[0];
        let count = served.rows.len() as u64;
        total.events_total *= count;
        total.tokens.input = total.tokens.input.map(|tokens| tokens * count);
        total.tokens.output = total.tokens.output.map(|tokens| tokens * count);
        let amounts = || served.rows.iter().map(|row| &row.amounts);
        total.total_nanos = amounts().map(|part| part.total_nanos).sum();
        total.list_value.as_mut().unwrap().nanos = amounts()
            .filter_map(|part| part.list_value.as_ref())
            .map(|value| value.nanos)
            .sum();
        let deduced = total.deduced.as_mut().unwrap();
        deduced.nanos = amounts()
            .filter_map(|part| part.deduced.as_ref())
            .map(|value| value.nanos)
            .sum();
        deduced.pending_days = u64::from(amounts().any(|part| {
            part.deduced
                .as_ref()
                .is_some_and(|value| value.pending_days > 0)
        }));
        served
    };
    let (week, before) = (served(0..7), served(7..14));
    let held = &mut s.data.analytics;
    **held = Analytics::this_computer();
    held.compare = true;
    let mut keys = Vec::new();
    for grouping in [
        Grouping::Model,
        Grouping::Alfonso,
        Grouping::Workload,
        Grouping::ProjectId,
    ] {
        for row_use in [RowUse::Buckets, RowUse::Totals] {
            keys.push(held.key(vec![grouping], false, row_use));
        }
    }
    let table = vec![Grouping::Model, Grouping::Harness];
    keys.push(held.key(table, false, RowUse::Totals));
    keys.push(held.key(Vec::new(), true, RowUse::Buckets));
    keys.push(held.key(vec![Grouping::Model], true, RowUse::Buckets));
    for key in keys {
        let answer = if key.previous { &before } else { &week };
        let ask = held
            .reports
            .begin(&key, at, "UTC")
            .expect("a new Analytics report");
        held.reports.apply(&ask, Ok(answer.clone()));
    }
    s.panes.analytics.replay_at = Some(at);
    s.model.source = alfonso_core::model::Source::Live;
}

/// Explore over the same day alone: the plans' work isn't valued yet, and the
/// work charged to an API key is.
pub(crate) fn analytics_explore_open_day_scene(s: &mut App) {
    use alfonso_core::analytics::{Span, Tab, spend::RowUse};
    use alfonso_core::wire::analytics::report::Grouping;

    analytics_open_day_scene(s);
    let at = s.panes.analytics.replay_at.expect("the scene's time");
    let held = &mut s.data.analytics;
    let table = vec![Grouping::Model, Grouping::Harness];
    let week = held.key(table.clone(), false, RowUse::Totals);
    let mut today = held
        .reports
        .get(&week)
        .and_then(|read| read.as_ref().ok())
        .cloned()
        .expect("the week's table");
    let (start, _) = Span::Today.bounds(at);
    today.rows.retain(|row| row.bucket_start_ms == start);
    held.tab = Tab::Explore;
    held.set_span(Span::Today);
    let key = held.key(table, false, RowUse::Totals);
    let ask = held
        .reports
        .begin(&key, at, "UTC")
        .expect("today's Analytics report");
    held.reports.apply(&ask, Ok(today));
}

/// An estimate with enough digits to exercise the scale's narrow column.
pub(crate) fn analytics_estimate_scene(s: &mut App) {
    pane_alone(s, Component::Analytics);
    live_analytics_readings(s, true);
}

/// Shows the model and Alfonso dimensions covered by the recorded report.
pub(crate) fn analytics_explore_scene(s: &mut App) {
    use alfonso_core::{analytics::Tab, wire::analytics::report::Grouping};

    live_analytics_scene(s);
    s.data.analytics.tab = Tab::Explore;
    s.data.analytics.explore = Some((Grouping::Model, Grouping::Alfonso));
}

pub(crate) fn analytics_worker_folders_scene(s: &mut App) {
    use alfonso_core::analytics::{Span, Tab};
    use alfonso_core::appearance::Theme;
    use alfonso_core::wire::analytics::{
        computers::Computers,
        report::{Grouping, report},
    };
    use chrono::{NaiveDate, TimeZone as _};

    pane_alone(s, Component::Analytics);
    s.pick_theme(Theme::Light);
    let at = s
        .zone()
        .with_ymd_and_hms(2025, 2, 1, 12, 0, 0)
        .single()
        .unwrap();
    s.panes.analytics.replay_at = Some(at);
    s.model.source = alfonso_core::model::Source::Live;
    let held = &mut s.data.analytics;
    held.tab = Tab::Explore;
    held.set_computers(Computers::This);
    held.set_worker_folders(true);
    held.explore = Some((Grouping::Project, Grouping::Model));
    held.set_span(Span::Custom {
        first: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        last: NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
    });
    let mut counts = report(include_bytes!(
        "../fixtures/astrocyte-report-worker-folders-v1-pretag/month-range.json"
    ))
    .unwrap();
    let bakery = counts
        .rows
        .iter_mut()
        .find(|row| row.groups[&Grouping::Project].as_deref() == Some("/example/project"))
        .unwrap();
    bakery.groups.insert(
        Grouping::Project,
        Some("~/Work/Experimental-Recipes-and-Baking-Notes/Weekend-Projects/Bakehouse".into()),
    );
    bakery.worker_checkouts = Some(12);
    let mut garden = bakery.clone();
    garden.groups.insert(
        Grouping::Project,
        Some(
            "~/Garden/Temperature-Logging-and-Watering-Schedules/Weekend-Projects/Greenhouse"
                .into(),
        ),
    );
    garden.worker_checkouts = Some(1);
    counts.rows.push(garden);
    let mut table = counts.clone();
    for (i, row) in table.rows.iter_mut().enumerate() {
        row.worker_checkouts = None;
        let model = if i % 2 == 0 {
            "gpt-5.2"
        } else {
            "claude-sonnet-4-5"
        };
        row.groups.insert(Grouping::Model, Some(model.into()));
    }
    let key = held.wanted().pop().unwrap();
    let counts_key = key.worker_checkout_key().unwrap();
    for (key, reply) in [(key, table), (counts_key, counts)] {
        let ask = held.reports.begin(&key, at, "UTC").unwrap();
        held.reports.apply(&ask, Ok(reply));
    }
}

/// A report whose figures need the missing-computer and attribution notes.
pub(crate) fn analytics_explore_notes_scene(s: &mut App) {
    use alfonso_core::analytics::{Tab, spend::Metric};
    use serde_json::{Value, json};

    let mut reply: Value = serde_json::from_slice(SHARED_CREDIT_REPORT).unwrap();
    let result = &mut reply["result"];
    result["computers"].as_array_mut().unwrap().push(json!({
        "computer": "ffffffffffffffffffffffffffffffff", "name": "Workshop",
        "included": false, "reason": "offline"
    }));
    result["attribution_coverage"] = json!({"attributed_calls": 18, "unattributed_calls": 1});
    result["totals"][0]["paid_extras"] = json!({
        "calls": 1, "nanos": 10_000_000, "estimated_calls": 0,
        "estimated_nanos": 0, "unpriced_calls": 0
    });
    shared_credit_report(s, Tab::Explore, &serde_json::to_vec(&reply).unwrap());
    s.data.analytics.metric = Metric::Paid;
}

/// Picks a Fonso row and one of its model cells so Explore draws both the
/// row avatar and the selected figure's named path.
pub(crate) fn analytics_explore_picked_scene(s: &mut App) {
    use alfonso_core::analytics::{Place, spend::Key};
    use alfonso_core::wire::analytics::report::Grouping;

    analytics_explore_scene(s);
    s.data.analytics.explore = Some((Grouping::Alfonso, Grouping::Model));
    let at = s
        .panes
        .analytics
        .replay_at
        .expect("recorded Analytics time");
    let target = s
        .data
        .analytics
        .targets(at)
        .into_iter()
        .find(|target| {
            matches!(
                &target.place,
                Place::Cell { row: Key::Named(id), column: Some(Key::Named(model)) }
                    if id == "agent_fixture" && model == "alpha"
            )
        })
        .expect("a recorded Fonso and model cell");
    s.data.analytics.picked = Some(target);
}

fn analytics_explore_rows_scene(s: &mut App) {
    analytics_explore_scene(s);
    panes::analytics::scene_menu(s, true);
}

fn analytics_explore_columns_scene(s: &mut App) {
    analytics_explore_scene(s);
    panes::analytics::scene_menu(s, false);
}

/// Uses long sample names to exercise the narrow table behind the Columns menu.
fn analytics_explore_long_scene(s: &mut App) {
    analytics_explore_long_labels(s);
    panes::analytics::scene_menu(s, false);
}

fn analytics_explore_long_picked_scene(s: &mut App) {
    use alfonso_core::analytics::{Place, spend::Key};

    analytics_explore_long_labels(s);
    let at = s
        .panes
        .analytics
        .replay_at
        .expect("recorded Analytics time");
    let held = &mut s.data.analytics;
    held.picked = held.targets(at).into_iter().find(|target| {
        matches!(&target.place, Place::Cell { row: Key::Named(model), column: Some(Key::Named(_)) }
            if model.ends_with("-alpha"))
    });
    assert!(held.picked.is_some(), "a cell with two long names");
}

fn analytics_explore_long_labels(s: &mut App) {
    use alfonso_core::wire::analytics::report::Grouping;

    analytics_explore_scene(s);
    let at = s
        .panes
        .analytics
        .replay_at
        .expect("recorded Analytics time");
    let held = &mut s.data.analytics;
    let key = held.wanted().pop().expect("Explore's table read");
    let mut report = held.reports.get(&key).unwrap().as_ref().unwrap().clone();
    for row in &mut report.rows {
        for (grouping, name) in &mut row.groups {
            let label = match grouping {
                Grouping::Model => "ExtremelyLongModelNameForServerSideReasoning",
                Grouping::Alfonso => "ExtremelyLongAlfonsoNameForInfrastructureMaintenance",
                _ => continue,
            };
            if let Some(name) = name {
                *name = format!("{label}-{name}");
            }
        }
    }
    held.reports = Default::default();
    let ask = held.reports.begin(&key, at, "UTC").unwrap();
    held.reports.apply(&ask, Ok(report));
}

/// The date button and its calendar in the state `kind` names. A kind ending in
/// `-narrow` draws the pane 426 points wide.
fn analytics_range_scene(s: &mut App, kind: &str) {
    use alfonso_core::analytics::FirstRecorded;
    use chrono::TimeZone;

    let (kind, narrow) = kind
        .strip_suffix("-narrow")
        .map_or((kind, false), |kind| (kind, true));
    if kind == "rail" {
        live_analytics_readings(s, false);
        s.show_view_keyed("Analytics");
    } else {
        analytics_explore_scene(s);
    }
    s.panes.analytics.replay_at = s.zone().with_ymd_and_hms(2026, 11, 28, 12, 0, 0).single();
    s.data.analytics.first_recorded = FirstRecorded::Known(
        s.zone()
            .with_ymd_and_hms(if kind == "limit" { 2025 } else { 2026 }, 2, 6, 0, 0, 0)
            .single()
            .map(|date| date.timestamp_millis()),
    );
    panes::analytics::range::scene(s, kind);
    if narrow {
        panes::analytics::scores_scenes::constrain(s);
    }
}

/// Shows the recorded plan multiples and quota readings together.
pub(crate) fn analytics_plans_scene(s: &mut App) {
    live_analytics_scene(s);
    s.data.analytics.tab = alfonso_core::analytics::Tab::Plans;
}

/// Opens the model whose Alfonso breakdown is in the recording.
fn analytics_model_scene(s: &mut App) {
    live_analytics_scene(s);
    open_analytics_legend(s, "beta");
}

/// Opens the named Alfonso whose workload breakdown is in the recording.
fn analytics_alfonso_scene(s: &mut App) {
    live_analytics_scene(s);
    s.data.analytics.split = Some(alfonso_core::wire::analytics::report::Grouping::Alfonso);
    open_analytics_legend(s, "agent_fixture");
}

/// Goes through the same target as a press on the named entry in the Overview legend.
fn open_analytics_legend(s: &mut App, name: &str) {
    use alfonso_core::analytics::{Place, spend::Key};

    let at = s
        .panes
        .analytics
        .replay_at
        .expect("recorded Analytics time");
    let held = &mut s.data.analytics;
    let target = held
        .targets(at)
        .into_iter()
        .find(|target| {
            target.place == Place::Legend
                && target
                    .steps
                    .iter()
                    .any(|(_, key)| matches!(key, Key::Named(key) if key == name))
        })
        .expect("recorded Analytics legend entry");
    held.open(&target);
}

/// Seeds only the report keys the pinned replies answer, leaving other reads unread.
pub(crate) fn live_analytics_readings(s: &mut App, large_estimate: bool) {
    use alfonso_core::analytics::{
        Analytics,
        spend::{Key, ReportKey, RowUse},
    };
    use alfonso_core::wire::analytics::{
        history, multiplier,
        report::{Grouping, report},
    };
    use chrono::TimeZone as _;

    let mut model = report(include_bytes!(
        "../fixtures/analytics-reads-v4/attribution-alfonso-model.json"
    ))
    .expect("pinned Analytics model report");
    if large_estimate {
        for row in &mut model.rows {
            row.amounts.deduced.as_mut().unwrap().nanos = 62_700_000_000;
        }
        for total in &mut model.totals {
            total.deduced.as_mut().unwrap().nanos = 125_400_000_000;
        }
    }
    // The reports cover the first day of the test calendar. Advance past
    // that bucket so the chart includes it, without changing the replies.
    let after_first_day = model
        .rows
        .iter()
        .map(|row| row.bucket_end_ms)
        .max()
        .expect("pinned Analytics bucket")
        + 12 * 60 * 60 * 1000;
    let at = s
        .zone()
        .timestamp_millis_opt(after_first_day)
        .single()
        .expect("pinned Analytics time");
    let held = &mut s.data.analytics;
    // The recorded replies are one computer's.
    **held = Analytics::this_computer();
    let alfonso = report(include_bytes!(
        "../fixtures/analytics-reads-v4/attribution-alfonso.json"
    ))
    .expect("pinned Analytics Fonso report");
    let workload = report(include_bytes!(
        "../fixtures/analytics-reads-v4/attribution-workload.json"
    ))
    .expect("pinned Analytics workload report");
    let project = report(include_bytes!(
        "../fixtures/analytics-reads-v4/attribution-project-id.json"
    ))
    .expect("pinned Analytics project report");
    let mut add = |key: ReportKey, answer| {
        let ask = held
            .reports
            .begin(&key, at, "UTC")
            .expect("new Analytics report");
        held.reports.apply(&ask, Ok(answer));
    };
    // The report carries both dimensions, so it answers either split and the
    // table. Each filtered reply keeps its own totals.
    // A report is kept by how its rows are read as well: a chart reads them
    // bucket by bucket, a table or a ranked list only sums them. The scene
    // answers both, since which one a pane asks depends on the split shown.
    let fleet = Analytics::this_computer();
    let both = [RowUse::Buckets, RowUse::Totals];
    for row_use in both {
        add(
            fleet.key(vec![Grouping::Model, Grouping::Alfonso], false, row_use),
            model.clone(),
        );
    }
    // The recorded replies don't include the preceding week, so leave that
    // read unanswered rather than show a comparison the ledger didn't make.
    for (grouping, report) in [
        (Grouping::Model, model),
        (Grouping::Alfonso, alfonso),
        (Grouping::Workload, workload),
        (Grouping::ProjectId, project),
    ] {
        for row_use in both {
            add(fleet.key(vec![grouping], false, row_use), report.clone());
        }
    }
    for (filter, value, split, bytes) in [
        (
            Grouping::Model,
            "beta",
            Grouping::Alfonso,
            include_bytes!("../fixtures/analytics-reads-v4/attribution-null.json").as_slice(),
        ),
        (
            Grouping::Alfonso,
            "agent_fixture",
            Grouping::Workload,
            include_bytes!("../fixtures/analytics-reads-v4/attribution-filter.json").as_slice(),
        ),
    ] {
        let mut page = Analytics::this_computer();
        page.drill(filter, &Key::Named(value.into()));
        let answer = report(bytes).expect("pinned Analytics page report");
        for row_use in both {
            add(page.key(vec![split], false, row_use), answer.clone());
        }
    }
    let quota = held.begin_quota(at).expect("new Analytics quota history");
    held.apply_quota(
        quota,
        Ok(history(include_bytes!(
            "../fixtures/analytics-quota-history-v2/history-hour.json"
        ))
        .expect("pinned quota history")),
    );
    let plans = held.begin_plans(at).expect("new Analytics plan multiples");
    held.apply_plans(
        plans,
        // A plan with one limit and plans with several, so the pictures show
        // both kinds of line.
        Ok(multiplier::full_table(include_bytes!(
            "../fixtures/spend-multiplier-report-v3/pool-heads.json"
        ))
        .expect("pinned plan multiples")),
    );
    s.panes.analytics.replay_at = Some(at);
    s.model.source = alfonso_core::model::Source::Live;
}
