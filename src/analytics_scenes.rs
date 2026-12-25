//! Analytics pictures replayed from recorded replies, with no connection.

use crate::panes::analytics::runs_cases;
use crate::panes::analytics::runs_scenes::{self, framed};
use crate::state::App;
use crate::views::Component;
use crate::{Scene, pane_alone, panes};

/// The Analytics pane's pictures, drawn from recorded replies.
pub(crate) const SCENES: &[Scene] = &[
    ("analytics-live", |s| {
        live_analytics_readings(s, false);
        s.show_view_keyed("Analytics");
    }),
    ("pane-analytics-live", live_analytics_scene),
    ("pane-analytics-changes", analytics_changes_scene),
    ("pane-analytics-estimate", analytics_estimate_scene),
    ("pane-analytics-explore", analytics_explore_scene),
    (
        "pane-analytics-explore-picked",
        analytics_explore_picked_scene,
    ),
    ("pane-analytics-explore-rows", analytics_explore_rows_scene),
    ("pane-analytics-explore-long", analytics_explore_long_scene),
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
    panes::analytics::scene_menu(s, false);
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
    **held = Analytics::default();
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
    let fleet = Analytics::default();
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
        let mut page = Analytics::default();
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
        Ok(multiplier::report(include_bytes!(
            "../fixtures/spend-multiplier-report-v3/pool-heads.json"
        ))
        .expect("pinned plan multiples")),
    );
    s.panes.analytics.replay_at = Some(at);
    s.model.source = alfonso_core::model::Source::Live;
}
