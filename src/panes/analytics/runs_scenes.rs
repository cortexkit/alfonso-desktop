//! Pictures of the Runs tab, over made-up executions: nothing in them comes
//! from a person's fleet, and nothing is sent.

use alfonso_core::analytics::Tab;
use alfonso_core::analytics::runs::filters::{Group, Pick};
use alfonso_core::analytics::runs::{live, transfer};
use alfonso_core::wire::analytics::report::Grouping;
use alfonso_core::wire::runs::v2::{Failure, Filter, RunnerChoice, RunnerKind, Status, Work};
use chrono::TimeZone as _;
use serde_json::{Value, json};

use crate::source::runs_tab;
use crate::state::{App, WindowId};
use crate::views::Component;

/// How busy a picture's list is, and with which names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sample {
    /// A day's dozen runs, with every kind of line after them.
    Day,
    /// Hundreds of runs, as a busy month holds.
    Busy,
    /// Names, kinds of work and models long enough to need cutting short.
    Long,
}

fn money(nanos: i64) -> Value {
    json!([{"currency": "USD", "nanos": nanos}])
}

pub(super) fn list_value() -> Value {
    json!({
        "currency": "USD", "nanos": 0, "not_yet_valued_hours": 0,
        "unvalued": {"by_reason": {}, "measurements": 0, "tokens": 0}
    })
}

/// Figures of `calls` calls: `covered` of them by a plan, charged `cost`
/// nanos (none recorded when `None`), with `deduced` nanos.
fn figures(
    calls: u64,
    covered: u64,
    cost: Option<i64>,
    deduced: Option<i64>,
    cached: u64,
) -> Value {
    // A part without calls counted no tokens either.
    let tokens = if calls == 0 {
        json!({"input": 0, "cache_read": 0, "cache_write": 0, "output": 0})
    } else {
        json!({"input": 100 - cached, "cache_read": cached, "cache_write": 0, "output": 40})
    };
    json!({
        "calls": calls,
        "tokens": tokens,
        "cost": cost.map_or_else(|| json!([]), money),
        "list_value": list_value(),
        "deduced": deduced.map(|nanos| json!({"currency": "USD", "nanos": nanos, "pending_days": 0})),
        "fee_share": null,
        "covered_by_plan_calls": covered
    })
}

/// Made-up execution `n`, started `n` quarter hours before `latest_ms`.
pub(super) fn execution(n: usize, latest_ms: i64, alfonsos: &[String], sample: Sample) -> Value {
    const WORK: [(&str, Option<&str>); 4] = [
        ("mason", Some("settings-editor")),
        ("sidekick", Some("prefrontal.sidekick.gather")),
        ("interactive", None),
        ("athena", Some("review")),
    ];
    const RUNNERS: [(&str, &str); 4] = [
        ("broca", "broca"),
        ("thalamus", "pi"),
        ("thalamus", "claude-code"),
        ("broca", "opencode"),
    ];
    const MODELS: [(&str, &str); 3] = [
        ("anthropic", "claude-opus-4-5"),
        ("openai", "gpt-5.5"),
        ("anthropic", "claude-sonnet-4-5"),
    ];
    const STATUS: [&str; 6] = [
        "running",
        "succeeded",
        "completed_unclassified",
        "failed",
        "stopped",
        "unknown",
    ];
    let started = latest_ms - n as i64 * 15 * 60 * 1000;
    let (workload, task) = WORK[n % WORK.len()];
    let (runner, harness) = RUNNERS[n % RUNNERS.len()];
    let (provider, model) = MODELS[n % MODELS.len()];
    let long = sample == Sample::Long;
    let workload = if long {
        "infrastructure-maintenance-and-long-running-migrations"
    } else {
        workload
    };
    let task = if long {
        Some("rebuild-every-index-of-the-archive-after-the-schema-change")
    } else {
        task
    };
    let model = if long {
        "extremely-long-model-name-for-server-side-reasoning-preview"
    } else {
        model
    };
    // Each kind of cost cell in turn: a plan's cover, a charge, a run with
    // no calls yet, and part of the calls covered.
    let range = match n % 4 {
        0 => figures(3, 3, None, Some(420_000_000 + n as i64), 92),
        1 => figures(2, 0, Some(40_000_000), Some(40_000_000), 83),
        2 if n % 8 == 2 => figures(0, 0, None, None, 0),
        _ => figures(4, 1, None, Some(180_000_000), 71),
    };
    let no_calls = n % 8 == 2;
    let alfonso = alfonsos.get(n % alfonsos.len().max(1)).cloned();
    let alfonso = if long {
        Some("an-alfonso-this-computer-has-never-heard-of-with-a-long-id".to_owned())
    } else {
        alfonso
    };
    let mut row = json!({
        "key": {"computer": "sample", "kind": "run", "id": {"runner": "broca", "run_id": format!("run-{n}")}},
        "replaces": [],
        "sort_start_ms": started,
        "started_at_ms": started,
        "start_source": if n % 5 == 4 { "first_call" } else { "runner" },
        "status": STATUS[n % STATUS.len()],
        "workload": workload,
        "no_calls": no_calls,
        "runners": [{"runner": runner, "harness": harness}],
        "models": [{"provider": provider, "model": model, "range": range.clone(), "whole": range.clone()}],
        "range": range.clone(),
        "whole": range
    });
    if let Some(task) = task {
        row["task"] = json!(task);
    }
    if let Some(alfonso) = alfonso {
        row["alfonso"] = json!(alfonso);
    }
    // Every other run names a workspace and a project, by made-up ids.
    if n.is_multiple_of(2) {
        row["workspace"] = json!(["ws-bakehouse", "ws-research"][n / 2 % 2]);
        row["project_id"] = json!(["desk", "phone", "runner"][n / 2 % 3]);
    }
    row
}

/// One page holding the whole made-up list, with the calls outside any
/// execution and a plan fee no call carried.
fn page(count: usize, latest_ms: i64, alfonsos: &[String], sample: Sample) -> Vec<u8> {
    let rows: Vec<Value> = (0..count)
        .map(|n| execution(n, latest_ms, alfonsos, sample))
        .collect();
    let running = (0..count).filter(|n| n % 6 == 0).count();
    let group = |calls, cost: i64| {
        json!({
            "calls": calls,
            "tokens": {"input": 60, "cache_read": 40, "cache_write": 0},
            "cost": money(cost),
            "list_value": list_value(),
            "deduced": {"currency": "USD", "nanos": cost, "pending_days": 1}
        })
    };
    let mut earlier = vec![
        json!({"reason": "not_a_run"}),
        json!({"reason": "recorded_before_run_data"}),
    ];
    for (at, entry) in earlier.iter_mut().enumerate() {
        let figures = group(3 + at as u64, 20_000_000);
        for (name, value) in figures.as_object().unwrap() {
            entry[name] = value.clone();
        }
    }
    let mut unmanaged = vec![json!({"harness": "codex"}), json!({"harness": null})];
    for entry in &mut unmanaged {
        for (name, value) in group(1, 10_000_000).as_object().unwrap() {
            entry[name] = value.clone();
        }
    }
    serde_json::to_vec(&json!({
        "result": {
            "v": 2,
            "revision": 1,
            "rows": rows,
            "retired": [],
            "totals": {
                "executions": count,
                "running": running,
                "unknown": count / 6,
                "pending_measurements": 2,
                "unpriced_measurements": 0,
                "covered_by_plan_calls": 3,
                "cost": money(770_000_000),
                "deduced": {"currency": "USD", "nanos": 3_870_000_000_i64, "pending_days": 0},
                "deduced_coverage": {"calls": 40, "valued_calls": 38},
                "earlier_calls": earlier,
                "unmanaged": unmanaged,
                "unspread_fees": {"currency": "USD", "nanos": 500_000_000}
            }
        }
    }))
    .expect("a made-up page")
}

/// One page of the made-up `rows` that `keep` admits, as the service
/// answers a filtered read: the totals count only those runs, and no calls
/// outside a run, unmanaged usage or plan fee left over match a filter on
/// runs.
fn subset(rows: Vec<Value>, keep: &dyn Fn(&Value) -> bool) -> Vec<u8> {
    let rows: Vec<Value> = rows.into_iter().filter(|row| keep(row)).collect();
    let count = |status: &str| rows.iter().filter(|row| row["status"] == status).count();
    let sum = |of: &dyn Fn(&Value) -> Option<i64>| -> Option<i64> {
        rows.iter()
            .filter_map(|row| of(&row["range"]))
            .reduce(|a, b| a + b)
    };
    let calls = |range: &Value| range["calls"].as_i64();
    let cost = sum(&|range: &Value| {
        range["cost"]
            .as_array()
            .filter(|cost| !cost.is_empty())
            .map(|cost| {
                cost.iter()
                    .filter_map(|money| money["nanos"].as_i64())
                    .sum()
            })
    });
    let deduced = sum(&|range: &Value| range["deduced"]["nanos"].as_i64());
    let valued = sum(&|range: &Value| {
        range["deduced"]["nanos"]
            .as_i64()
            .and_then(|_| calls(range))
    });
    serde_json::to_vec(&json!({
        "result": {
            "v": 2,
            "revision": 1,
            "totals": {
                "executions": rows.len(),
                "running": count("running"),
                "unknown": count("unknown"),
                "pending_measurements": 0,
                "unpriced_measurements": 0,
                "covered_by_plan_calls": sum(&|range: &Value| range["covered_by_plan_calls"].as_i64()).unwrap_or(0),
                "cost": cost.map_or_else(|| json!([]), money),
                "deduced": deduced.map(|nanos| json!({"currency": "USD", "nanos": nanos, "pending_days": 0})),
                "deduced_coverage": {"calls": sum(&calls).unwrap_or(0), "valued_calls": valued.unwrap_or(0)},
                "earlier_calls": []
            },
            "rows": rows,
            "retired": []
        }
    }))
    .expect("a made-up page")
}

/// Whether the first window shows the Analytics place beside the open
/// rail, as [`framed`] sets it up before the state it pictures.
fn in_place(s: &App) -> bool {
    s.view_of(s.windows.first_id()).id == crate::views::place_key("Analytics")
}

/// Analytics alone on the Runs tab, with the pinned readings behind its
/// other tabs. In the Analytics place it stays there.
pub(super) fn runs_tab(s: &mut App) {
    if !in_place(s) {
        crate::pane_alone(s, Component::Analytics);
    }
    crate::analytics_scenes::live_analytics_readings(s, false);
    // A late afternoon on the sample day, which the made-up runs end at.
    s.panes.analytics.replay_at = s.zone().with_ymd_and_hms(2026, 11, 28, 16, 48, 0).single();
    s.data.analytics.tab = Tab::Runs;
}

pub(crate) fn shared_credit(s: &mut App) {
    use crate::shown::{Change, ShownBy};
    use alfonso_core::wire::{
        analytics::computers::Computers,
        runs::v2::{self, ScopedRead},
    };

    runs_tab(s);
    let fixture: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/shared-credit-history-v1/disputed-runs.json"
    ))
    .unwrap();
    let pages = fixture["pages"].as_array().unwrap();
    let range = v2::Range {
        from_ms: pages[0]["params"]["from_ms"].as_i64().unwrap(),
        to_ms: pages[0]["params"]["to_ms"].as_i64().unwrap(),
    };
    s.panes.analytics.replay_at = s.zone().timestamp_millis_opt(range.to_ms).single();
    s.data.analytics.set_computers(Computers::All);
    s.data.analytics.set_shared_credit_history(true);
    let window = s.windows.first_id();
    let link = live::Link {
        connection: 0,
        epoch: 1,
    };
    let sight = live::Sight::Shown(Ok(range));
    let analytics = &s.data.analytics;
    let receipt = live::Receipt {
        analytics,
        sight,
        link: Some(link),
        sent: link,
    };
    let clock = std::time::Instant::now();
    ShownBy::apply(&mut s.data.runs_tab, |held| {
        held.live
            .sync_scoped(vec![(window, sight)], Some(link), analytics);
        for (index, page) in pages.iter().enumerate() {
            if index != 0 {
                held.live.window_mut(window).in_sight(0..index);
            }
            let [(owner, ScopedRead::Page(ticket, request))]: [_; 1] =
                held.live.scoped_reads(clock).try_into().unwrap()
            else {
                panic!("expected a recorded runs page");
            };
            let body = serde_json::to_vec(&json!({"result": page["result"]})).unwrap();
            let page =
                v2::ScopedListPage::decode(&body, &request).expect("recorded shared-credit runs");
            held.live
                .apply_scoped_page(&owner, &receipt, ticket, Ok(page), clock);
        }
        Change::Keys(vec![window])
    });
}

/// The Runs tab with `sample`'s list, as read after `pages` answered.
pub(crate) fn listed(s: &mut App, sample: Sample, pages: &[Result<(), Failure>]) {
    runs_tab(s);
    hold(s, sample, pages, true);
}

/// Holds `sample`'s list for the first window, as read after `pages`
/// answered, with unmanaged usage listed where `include_unmanaged` says.
fn hold(s: &mut App, sample: Sample, pages: &[Result<(), Failure>], include_unmanaged: bool) {
    hold_only(s, sample, pages, include_unmanaged, None);
}

/// Holds `sample`'s list as [`hold`] does, or with `keep`, only the runs
/// it admits, as a read under filters answers.
fn hold_only(
    s: &mut App,
    sample: Sample,
    pages: &[Result<(), Failure>],
    include_unmanaged: bool,
    keep: Option<&dyn Fn(&Value) -> bool>,
) {
    let at = crate::panes::analytics::at(s);
    let range = live::range(s.data.analytics.span, at).expect("a week the reads take");
    let alfonsos: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    let count = match sample {
        Sample::Day => 12,
        Sample::Busy => 600,
        Sample::Long => 4,
    };
    let latest = at.timestamp_millis();
    let body = match keep {
        None => page(count, latest, &alfonsos, sample),
        Some(keep) => subset(
            (0..count)
                .map(|n| execution(n, latest, &alfonsos, sample))
                .collect(),
            keep,
        ),
    };
    let window = s.windows.first_id();
    let pages = pages
        .iter()
        .map(|page| page.clone().map(|()| body.clone()))
        .collect();
    runs_tab::hold_for_scene(s, window, range, include_unmanaged, pages);
}

/// Holds `body`, one page of the list, for the first window over the
/// dates shown, as read after it answered, with unmanaged usage listed
/// where `include_unmanaged` says.
pub(super) fn hold_page(s: &mut App, body: Vec<u8>, include_unmanaged: bool) {
    let at = crate::panes::analytics::at(s);
    let range = live::range(s.data.analytics.span, at).expect("a week the reads take");
    let window = s.windows.first_id();
    runs_tab::hold_for_scene(s, window, range, include_unmanaged, vec![Ok(body)]);
}

/// The first window's Runs, changed as a press in it would.
fn edit(s: &mut App, edit: impl FnOnce(&mut live::Window) -> bool) {
    let window = s.windows.first_id();
    runs_tab::edit(s, window, edit);
}

/// Two kinds of work, one of them a task, and two Alfonsos applied: chips
/// under the filters.
pub(crate) fn filtered(s: &mut App) {
    runs_tab(s);
    let alfonsos: Vec<String> = s
        .model
        .agents
        .iter()
        .take(2)
        .map(|agent| agent.id.clone())
        .collect();
    let filter = Filter {
        alfonso: alfonsos.iter().cloned().map(Some).collect(),
        work: vec![work("mason", None), work("sidekick", Some(GATHER))],
        ..Filter::default()
    };
    edit(s, |runs| runs.apply(filter));
    // Only the runs the filters admit come back, as the service answers.
    let keep = move |row: &Value| {
        let by = row["alfonso"].as_str();
        let work = (row["workload"].as_str(), row["task"].as_str());
        alfonsos.iter().any(|id| Some(id.as_str()) == by)
            && matches!(work, (Some("mason"), _) | (Some("sidekick"), Some(GATHER)))
    };
    hold_only(s, Sample::Day, &[Ok(())], false, Some(&keep));
}

fn work(workload: &str, task: Option<&str>) -> Work {
    Work {
        workload: workload.into(),
        task: task.map(Into::into),
    }
}

const GATHER: &str = "prefrontal.sidekick.gather";

/// The Work type picker open, with Mason and Sidekick's Gather checked.
pub(crate) fn work_picker(s: &mut App) {
    day(s);
    let checked = [
        Pick::Work(work("mason", None)),
        Pick::Work(work("sidekick", Some(GATHER))),
    ];
    super::runs_filters::scene(s, Group::Work, "", &checked);
}

/// The Runner picker open, with Pi under Thalamus checked.
pub(crate) fn runner_picker(s: &mut App) {
    day(s);
    let pi = Pick::Runner(RunnerChoice {
        runner: RunnerKind::Thalamus,
        harness: Some("pi".into()),
    });
    super::runs_filters::scene(s, Group::Runner, "", &[pi]);
}

/// The Workspace picker open, with words typed in its search.
pub(crate) fn workspace_picker(s: &mut App) {
    day(s);
    super::runs_filters::scene(s, Group::Workspace, "r", &[]);
}

/// The Status picker open, with Completed and its four kinds.
pub(crate) fn status_picker(s: &mut App) {
    day(s);
    super::runs_filters::scene(s, Group::Status, "", &[Pick::Status(Status::Running)]);
}

/// Show runs from Explore with a program and no runner, which Runs can't
/// filter by: the dates stay and nothing is read.
pub(crate) fn blocked(s: &mut App) {
    day(s);
    let entry = transfer::show_runs(&[(Grouping::Harness, Some("pi".into()))], &[]);
    edit(s, |runs| runs.enter(entry, None));
}

/// Show runs from Explore for Model Runner: unmanaged usage stays out, and
/// the totals can't be shown to be Explore's figure.
pub(crate) fn from_explore(s: &mut App) {
    runs_tab(s);
    let at = crate::panes::analytics::at(s);
    let span = s.data.analytics.span;
    let range = live::range(span, at).ok();
    let entry = transfer::show_runs(&[(Grouping::Runner, Some("broca".into()))], &[]);
    let compared = live::Compared {
        origin: transfer::Origin::of(s.data.analytics.metric, span, at, range),
        range,
    };
    edit(s, |runs| runs.enter(entry, Some(compared)));
    let broca = |row: &Value| row["runners"][0]["runner"] == "broca";
    hold_only(s, Sample::Day, &[Ok(())], false, Some(&broca));
}

pub(crate) fn day(s: &mut App) {
    listed(s, Sample::Day, &[Ok(())]);
}

/// The page the day's made-up list is read from, as the service would
/// answer the first window's Runs again.
#[cfg(test)]
pub(crate) fn day_page(s: &App) -> Vec<u8> {
    let latest = crate::panes::analytics::at(s).timestamp_millis();
    let alfonsos: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    page(12, latest, &alfonsos, Sample::Day)
}

pub(crate) fn busy(s: &mut App) {
    listed(s, Sample::Busy, &[Ok(())]);
}

pub(crate) fn long(s: &mut App) {
    listed(s, Sample::Long, &[Ok(())]);
}

/// The first read still on its way.
pub(crate) fn reading(s: &mut App) {
    listed(s, Sample::Day, &[]);
}

/// The first read failed.
pub(crate) fn failed(s: &mut App) {
    listed(s, Sample::Day, &[Err(unanswered())]);
}

/// A refresh failed: the list read before stays.
pub(crate) fn update_failed(s: &mut App) {
    listed(s, Sample::Day, &[Ok(()), Err(unanswered())]);
}

fn unanswered() -> Failure {
    Failure::Transport("the picture's daemon is out of reach".into())
}

/// Dates longer than the reads take.
pub(crate) fn too_long(s: &mut App) {
    runs_tab(s);
    s.data
        .analytics
        .set_span(alfonso_core::analytics::Span::Quarter);
}

/// The range Spending Tracker's recorded detail replies were read over:
/// the first two days of the clock.
pub(crate) const RECORDED: alfonso_core::wire::runs::v2::Range =
    alfonso_core::wire::runs::v2::Range {
        from_ms: 0,
        to_ms: 172_800_000,
    };

/// One of Spending Tracker's recorded replies, by its folder and name
/// under `fixtures`.
macro_rules! recorded {
    ($set:literal, $name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/",
            $set,
            "/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

/// A worker's detail with one call and the cursor to its second.
pub(crate) const PAID_FIRST: &[u8] = recorded!("usage-runs-v2.1", "detail-job-first");
/// The second, last page of that worker's calls.
pub(crate) const PAID_NEXT: &[u8] = recorded!("usage-runs-v2.1", "detail-job-next");
/// A Mason job with both its calls on one page, only the second of them
/// in the range.
pub(crate) const MASON_RANGE: &[u8] = recorded!("usage-runs-v2", "detail-range");

/// The execution a recorded detail reply is about.
pub(crate) fn detail_key(body: &[u8]) -> alfonso_core::wire::runs::v2::ExecutionKey {
    let reply: Value = serde_json::from_slice(body).expect("a recorded detail");
    serde_json::from_value(reply["result"]["row"]["key"].clone()).expect("its key")
}

/// A list page holding the rows of recorded detail replies, as a list read
/// over the same range holds them, with totals counting only them.
pub(crate) fn recorded_list(details: &[&[u8]]) -> Vec<u8> {
    let rows: Vec<Value> = details
        .iter()
        .map(|body| {
            let reply: Value = serde_json::from_slice(body).expect("a recorded detail");
            reply["result"]["row"].clone()
        })
        .collect();
    serde_json::to_vec(&json!({
        "result": {
            "v": 2,
            "revision": 1,
            "rows": rows,
            "retired": [],
            "totals": {
                "executions": rows.len(),
                "running": 0,
                "unknown": 0,
                "pending_measurements": 0,
                "unpriced_measurements": 0,
                "covered_by_plan_calls": 0,
                "cost": [],
                "deduced": null,
                "deduced_coverage": {"calls": 0, "valued_calls": 0},
                "earlier_calls": []
            }
        }
    }))
    .expect("a list page")
}

/// The Runs tab listing the recorded executions `listed`, as read over the
/// range their replies were read over. The dates shown are that range's
/// two days, so the dates the detail names are the ones the list read.
/// Nothing is sent.
pub(crate) fn recorded_runs(s: &mut App, listed: &[&[u8]]) {
    runs_tab(s);
    let day = |d| chrono::NaiveDate::from_ymd_opt(1970, 1, d).expect("a day of 1970");
    s.data
        .analytics
        .set_span(alfonso_core::analytics::Span::Custom {
            first: day(1),
            last: day(2),
        });
    let window = s.windows.first_id();
    runs_tab::hold_for_scene(s, window, RECORDED, false, vec![Ok(recorded_list(listed))]);
}

/// The Runs tab listing the recorded executions `listed`, with the detail
/// of `open` opened over it as Return opens it, and `pages` of its calls
/// answered in turn. Nothing is sent.
pub(crate) fn recorded_detail(s: &mut App, listed: &[&[u8]], open: &[u8], pages: &[&[u8]]) {
    recorded_runs(s, listed);
    let pages = pages.iter().map(|body| Ok(body.to_vec())).collect();
    open_detail(s, detail_key(open), pages);
    recorded_steps(s);
}

/// Opens the first window's detail of `key` over its list, as Return opens
/// it, with `pages` of its calls answered in turn.
fn open_detail(
    s: &mut App,
    key: alfonso_core::wire::runs::v2::ExecutionKey,
    pages: Vec<Result<Vec<u8>, Failure>>,
) {
    let window = s.windows.first_id();
    edit(s, |runs| runs.select(key));
    let Some((pane, _)) = s
        .view_of(window)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
    else {
        return;
    };
    crate::dialog::run_detail::open_in(s, window, pane);
    runs_tab::hold_detail_for_scene(s, window, pages);
}

/// How many calls the busy example's open detail holds, all on one page:
/// as many as the busy example of the Runs place this tab replaced held.
pub(crate) const BUSY_CALLS: usize = 226;

/// A busy month's list with its newest execution's detail open over it and
/// all of that execution's calls shown, one a minute up to the newest.
/// Nothing is sent.
pub(crate) fn busy_detail(s: &mut App) {
    busy(s);
    let latest = crate::panes::analytics::at(s).timestamp_millis();
    let alfonsos: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    let row = execution(0, latest, &alfonsos, Sample::Busy);
    let recorded: Value = serde_json::from_slice(PAID_FIRST).expect("a recorded detail");
    let call = &recorded["result"]["items"][0];
    let items: Vec<Value> = (0..BUSY_CALLS)
        .map(|n| {
            let mut item = call.clone();
            item["segment_ref"] = json!(format!("busy-call-{n:03}"));
            item["occurred_at_ms"] = json!(latest - 60_000 * (BUSY_CALLS - n) as i64);
            item
        })
        .collect();
    let key = serde_json::from_value(row["key"].clone()).expect("a made-up execution's key");
    let body = serde_json::to_vec(&json!({"result": {"v": 2, "row": row, "items": items}}))
        .expect("a made-up detail");
    open_detail(s, key, vec![Ok(body)]);
    edit(s, |runs| runs.expand_calls(true));
}

/// The recorded worker's Model Runner session, which both its runs use.
const WORKER_SESSION: &str = "sample-job-session";

/// What this computer's step feed records of the recorded jobs' runs, so a
/// detail finds where each run begins: each run's first message, and a
/// later reply of the worker's second run.
pub(crate) fn recorded_steps(s: &mut App) {
    let step = |step_ref: &str, session: &str, run_id: &str, message: &str, at: u64| {
        json!({
            "cursor": step_ref, "harness": "broca", "source": "file", "step_ref": step_ref,
            "session": session, "run_id": run_id, "message_id": message,
            "occurred_at_ms": at, "prompt": 10, "verdict": "unknown", "prompt_dropped": false,
        })
    };
    let mason = "alfonso:bg_mason_sample";
    let rows = [
        step("w-1", WORKER_SESSION, "sample-covered-run", "m2", 1_000),
        step("w-2", WORKER_SESSION, "sample-metered-run", "m14", 2_000),
        step("w-3", WORKER_SESSION, "sample-metered-run", "m20", 3_000),
        step("j-1", mason, "run_mason_initial", "i1", 1_000),
        step("j-2", mason, "run_mason_follow_up", "f1", 2_000),
    ];
    let reply = json!({"result": {"rows": rows, "through": "j-2"}});
    if let Ok(read) = alfonso_core::wire::decode(reply.to_string().as_bytes()) {
        s.data
            .steps
            .apply(alfonso_core::wire::steps::Event::Reply(read));
    }
}

/// The recorded worker's session as its reader holds it: twelve requests,
/// each with its reply, from the session's start. The worker's first run
/// begins at the first reply (`m2`), its second at the seventh (`m14`).
pub(crate) fn hold_worker_session(s: &mut App) {
    let mut rows = Vec::new();
    for n in 1..=12_u64 {
        for (id, role, words) in [
            (
                2 * n - 1,
                "user",
                format!("Check part {n} of the calendar layout."),
            ),
            (
                2 * n,
                "assistant",
                format!("Part {n} of the calendar layout is checked: it fits at every width."),
            ),
        ] {
            rows.push(json!({
                "messageId": format!("m{id}"), "ordinal": id, "role": role,
                "parts": [{"type": "text", "text": words}],
            }));
        }
    }
    let key = ("broca".to_owned(), WORKER_SESSION.to_owned());
    let page = json!({"messages": rows});
    crate::panes::step_log::scene::hold(s, &key, &page);
}

/// The worker's detail with the menu of its two runs open from Open
/// transcript.
pub(crate) fn transcript_runs(s: &mut App) {
    detail(s);
    let window = s.windows.first_id();
    crate::dialog::run_transcript::menu_for_scene(s, window);
}

/// The worker's second run's transcript over its detail, brought to the
/// run's first message although a newer reply of the run follows.
pub(crate) fn transcript(s: &mut App) {
    detail(s);
    hold_worker_session(s);
    let window = s.windows.first_id();
    crate::dialog::run_transcript::open_for_scene(s, window, 1);
}

/// The same reader while its chat is still being read.
pub(crate) fn transcript_finding(s: &mut App) {
    detail(s);
    let window = s.windows.first_id();
    crate::dialog::run_transcript::open_for_scene(s, window, 1);
}

/// The reader of a module's run with the Details and the Steps tab
/// beside the chat.
pub(crate) const READER_SCENES: &[crate::Scene] = &[
    ("pane-analytics-runs-reader-details", reader_details),
    ("pane-analytics-runs-reader-steps", reader_steps),
];

/// The session a module ran in two turns, each its own run of Model
/// Runner, that the reader scenes read.
const MODULE_SESSION: &str = "sample-summary-session";
/// The second of those runs, which the reader scenes open.
const MODULE_RUN: &str = "sample-summary-second-run";
/// When the module's session began: 14 Dec 2026, 18:22:01 UTC.
pub(crate) const MODULE_AT: i64 = 1_797_272_521_000;

/// The reader of the second run of a module's two-turn session over the
/// run's detail, with the Details tab beside the chat, in the Analytics
/// place beside the open rail, on the run's own day. The run is one of its
/// own; every id, time, word and figure is made up.
pub(crate) fn reader_details(s: &mut App) {
    s.pin_sample_time(MODULE_AT + 20_000);
    s.work_side.tab = alfonso_core::panes::work_side::SideTab::Details;
    framed(s, module_reader);
}

/// The same reader with the Steps tab beside the chat.
pub(crate) fn reader_steps(s: &mut App) {
    s.pin_sample_time(MODULE_AT + 20_000);
    s.work_side.tab = alfonso_core::panes::work_side::SideTab::Steps;
    framed(s, module_reader);
}

/// The day's made-up list of runs that the `runs-state-all` scene shows
/// (the state the Runs pictures are compared in), with the module's run
/// newest in it, its detail open and its reader over the detail. Nothing
/// is sent.
fn module_reader(s: &mut App) {
    runs_tab(s);
    let run = ModuleRun {
        job: false,
        started: Some(MODULE_AT + 10_000),
        anchor: "summary-m5",
        messages: module_session(),
        earlier: false,
    };
    module_names(s);
    feed_module_step(s, run.anchor, 15_000);
    hold_module_page(s, &run.messages, run.earlier);
    let at = crate::panes::analytics::at(s);
    let range = live::range(s.data.analytics.span, at).expect("a week the reads take");
    let alfonsos: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    let (key, body, row) = module_detail(&run);
    let mut list: Value =
        serde_json::from_slice(&page(12, at.timestamp_millis(), &alfonsos, Sample::Day))
            .expect("the day's list");
    if let Some(rows) = list["result"]["rows"].as_array_mut() {
        rows.insert(0, row);
    }
    let list = serde_json::to_vec(&list).expect("a list page");
    let window = s.windows.first_id();
    runs_tab::hold_for_scene(s, window, range, true, vec![Ok(list)]);
    open_detail_and_reader(s, window, key, body);
}

/// The catalog's name for the model the module's run used.
fn module_names(s: &mut App) {
    s.data.model_names.insert(
        alfonso_core::wire::model_names::id("claude-sonnet-5-5", Some("anthropic")),
        Some(alfonso_core::wire::model_names::ModelName {
            name: "Claude Sonnet 5.5".into(),
            provider: Some("anthropic".into()),
            variant: None,
        }),
    );
}

/// A made-up run of Model Runner that a module ran in session
/// [`MODULE_SESSION`], as a reader test or scene opens it.
pub(crate) struct ModuleRun {
    /// Whether the execution is a job the run belongs to, rather than a run
    /// of its own.
    pub job: bool,
    /// When the execution started, as the service says.
    pub started: Option<i64>,
    /// The message the step feed names for the run.
    pub anchor: &'static str,
    /// The session's newest page as the reader holds it, oldest first.
    pub messages: Vec<Value>,
    /// Whether the session goes on before that page.
    pub earlier: bool,
}

/// The chat a [`ModuleRun`] is read from.
pub(crate) fn module_chat() -> (String, String) {
    ("broca".to_owned(), MODULE_SESSION.to_owned())
}

/// The Runs tab listing the execution of `run` alone, with its detail open
/// over the list and its reader over the detail, the step feed naming
/// the run's message and the reader holding its session. Nothing is sent.
#[cfg(test)]
pub(crate) fn open_module_run(s: &mut App, run: &ModuleRun) {
    runs_tab(s);
    // The dates shown are those the made-up list was read over.
    let day = |d| chrono::NaiveDate::from_ymd_opt(1970, 1, d).expect("a day of 1970");
    s.data
        .analytics
        .set_span(alfonso_core::analytics::Span::Custom {
            first: day(1),
            last: day(2),
        });
    module_names(s);
    feed_module_step(s, run.anchor, 15_000);
    hold_module_page(s, &run.messages, run.earlier);
    let window = s.windows.first_id();
    open_module_run_in(s, window, run);
}

/// The detail of `run`'s execution over window `window`'s Runs list, which
/// lists it alone, and its reader over the detail, from what the app
/// holds already. Nothing is sent.
#[cfg(test)]
pub(crate) fn open_module_run_in(s: &mut App, window: WindowId, run: &ModuleRun) {
    let (key, body, _) = module_detail(run);
    hold_module_list(s, &recorded_list(&[&body]));
    open_detail_and_reader(s, window, key, body);
}

/// The execution of `run`, its detail's reply and its row.
fn module_detail(run: &ModuleRun) -> (alfonso_core::wire::runs::v2::ExecutionKey, Vec<u8>, Value) {
    let recorded: Value = serde_json::from_slice(PAID_FIRST).expect("a recorded detail");
    let mut row = recorded["result"]["row"].clone();
    let computer = row["key"]["computer"].clone();
    let figures = json!({
        "calls": 1, "cost": [], "covered_by_plan_calls": 0, "deduced": null, "fee_share": null,
        "list_value": recorded["result"]["row"]["whole"]["list_value"].clone(),
        "tokens": {"input": 4, "cache_read": 41_453, "cache_write": 5_243, "output": 209},
    });
    row["key"] = if run.job {
        json!({"computer": computer, "kind": "job", "id": {"job_kind": "worker", "id": "sample-summary-job"}})
    } else {
        json!({"computer": computer, "kind": "run", "id": {"runner": "broca", "run_id": MODULE_RUN}})
    };
    row["title"] = json!("Summary \u{b7} Theodore");
    row["sort_start_ms"] = json!(MODULE_AT);
    row["started_at_ms"] = json!(run.started);
    row["ended_at_ms"] = json!(MODULE_AT + 15_000);
    row["status"] = json!("succeeded");
    row["models"] = json!([{"provider": "anthropic", "model": "claude-sonnet-5-5", "range": figures, "whole": figures}]);
    row["range"] = figures.clone();
    row["whole"] = figures;
    row["transcript"] = json!({"runs": [{"runner": "broca", "run_id": MODULE_RUN, "session": MODULE_SESSION, "session_ref": MODULE_SESSION}]});
    let mut item = recorded["result"]["items"][0].clone();
    item["occurred_at_ms"] = json!(MODULE_AT + 15_000);
    let key = serde_json::from_value(row["key"].clone()).expect("a made-up execution's key");
    let body = serde_json::to_vec(&json!({"result": {"v": 2, "row": row, "items": [item]}}))
        .expect("a made-up detail");
    (key, body, row)
}

/// Window `window`'s detail of `key`, answered with `body`, over its Runs
/// list, which lists the execution, and the reader of its run over the
/// detail.
fn open_detail_and_reader(
    s: &mut App,
    window: WindowId,
    key: alfonso_core::wire::runs::v2::ExecutionKey,
    body: Vec<u8>,
) {
    runs_tab::edit(s, window, |runs| runs.select(key));
    let Some((pane, _)) = s
        .view_of(window)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
    else {
        return;
    };
    crate::dialog::run_detail::open_in(s, window, pane);
    runs_tab::hold_detail_for_scene(s, window, vec![Ok(body)]);
    crate::dialog::run_transcript::open_for_scene(s, window, 0);
}

/// Every window's Runs listing the module's execution alone, `list`, as
/// read over [`RECORDED`]: a window opened beside the first keeps the
/// first one's list. Nothing is sent.
#[cfg(test)]
fn hold_module_list(s: &mut App, list: &[u8]) {
    use alfonso_core::analytics::runs::live::Sight;
    use alfonso_core::wire::runs::v2::{ListPage, Read};
    let windows = s.windows.ids();
    crate::shown::ShownBy::apply(&mut s.data.runs_tab, |held| {
        let sights = windows
            .iter()
            .map(|window| (*window, Sight::Shown(Ok(RECORDED))))
            .collect();
        held.live.sync(sights, Some(0));
        for (window, read) in held.live.reads() {
            if let Read::Page(ticket, request) = read {
                let page = ListPage::decode(list, &request.query);
                held.live.apply_page(&window, ticket, page);
            }
        }
        crate::shown::Change::Keys(windows.clone())
    });
}

/// A step of the module's run in this computer's step feed, naming its
/// message `message`, recorded `at` milliseconds after the session began.
/// Model Runner's run starts at the earliest such step.
pub(crate) fn feed_module_step(s: &mut App, message: &str, at: i64) {
    let cursor = format!("summary-step-{message}");
    let step = json!({
        "cursor": cursor, "harness": "broca", "source": "file", "step_ref": cursor,
        "session": MODULE_SESSION, "run_id": MODULE_RUN, "message_id": message,
        "occurred_at_ms": MODULE_AT + at, "prompt": 10, "verdict": "unknown",
        "prompt_dropped": false,
    });
    let reply = json!({"result": {"rows": [step], "through": cursor}});
    if let Ok(read) = alfonso_core::wire::decode(reply.to_string().as_bytes()) {
        s.data
            .steps
            .apply(alfonso_core::wire::steps::Event::Reply(read));
    }
}

/// One message of a module's session as the reader reads it: `parts` its
/// text parts, at `at` milliseconds after the session began.
pub(crate) fn module_message(id: &str, ordinal: u64, role: &str, at: i64, parts: &[&str]) -> Value {
    let parts: Vec<Value> = parts
        .iter()
        .map(|text| json!({"type": "text", "text": text}))
        .collect();
    json!({"messageId": id, "ordinal": ordinal, "role": role,
           "createdAtMs": MODULE_AT + at, "parts": parts})
}

/// A module's prompt in its session, as [`module_message`].
pub(crate) fn module_prompt(id: &str, ordinal: u64, at: i64, words: &str) -> Value {
    let mut message = module_message(id, ordinal, "user", at, &[words]);
    message["sentBy"] = json!({"module": "magic-context"});
    message
}

/// The module's session from its start: the system's instructions, then
/// two turns, each the module's prompt and the model's answer.
pub(crate) fn module_session() -> Vec<Value> {
    vec![
        module_message(
            "summary-m1",
            1,
            "system",
            0,
            &[
                "Keep only confirmed facts.\nNever guess a fact.\nCite each fact's id.\nAnswer in JSON alone.",
            ],
        ),
        module_prompt(
            "summary-m2",
            2,
            0,
            "Summarize the conversation.\n\n\nList each decision, who made it and when.",
        ),
        module_message(
            "summary-m3",
            3,
            "assistant",
            8_000,
            &[
                r#"{"result":{"step":"turn_one","decisions":[{"fact_id":42,"fact":"Project Oak"}]}}"#,
            ],
        ),
        module_prompt(
            "summary-m4",
            4,
            10_000,
            "Check each candidate fact.\n\n\nSay which are new, which are recorded, and abstain when unsure.",
        ),
        module_message(
            "summary-m5",
            5,
            "assistant",
            15_000,
            &[
                r#"{"result":{"step":"turn_two","decisions":[{"fact_id":42,"check":"Already recorded.","action":"abstain"}]}}"#,
            ],
        ),
    ]
}

/// The module's session's newest page, `messages`, as its reader holds
/// it, with more of the session before it when `earlier`.
fn hold_module_page(s: &mut App, messages: &[Value], earlier: bool) {
    let first = messages.first().and_then(|first| first["ordinal"].as_u64());
    let before = first.filter(|_| earlier);
    let page = json!({"messages": messages, "nextBeforeOrdinal": before});
    crate::panes::step_log::scene::hold(s, &module_chat(), &page);
}

/// The two-day list and the second day's detail have different scopes.
/// Keep the request dates with each recording so the period table distinguishes them.
pub(crate) fn credit(s: &mut App, detail: bool) {
    use alfonso_core::wire::runs::v2::Range;
    let reply = |bytes: &[u8]| {
        let record: Value = serde_json::from_slice(bytes).unwrap();
        let params = &record["request"]["params"];
        (
            Range {
                from_ms: params["from_ms"].as_i64().unwrap(),
                to_ms: params["to_ms"].as_i64().unwrap(),
            },
            serde_json::to_vec(&record["reply"]).unwrap(),
        )
    };
    runs_tab(s);
    let (period, listed) = reply(recorded!("paid-extras-v1-pretag", "runs-list"));
    let (narrow, opened) = reply(recorded!("paid-extras-v1-pretag", "runs-detail"));
    let (range, body) = if detail {
        (narrow, recorded_list(&[&opened]))
    } else {
        (period, listed)
    };
    let date = |ms| {
        chrono::DateTime::from_timestamp_millis(ms)
            .unwrap()
            .date_naive()
    };
    s.data
        .analytics
        .set_span(alfonso_core::analytics::Span::Custom {
            first: date(range.from_ms),
            last: date(range.to_ms - 1),
        });
    let window = s.windows.first_id();
    runs_tab::hold_for_scene(s, window, range, false, vec![Ok(body)]);
    if detail {
        open_detail(s, detail_key(&opened), vec![Ok(opened)]);
        recorded_steps(s);
    }
}

/// A run's detail inside the dates shown: its duration and its models,
/// with its calls not shown yet.
pub(crate) fn detail(s: &mut App) {
    recorded_detail(s, &[PAID_FIRST, MASON_RANGE], PAID_FIRST, &[PAID_FIRST]);
}

/// The same detail with its calls shown, both pages of them read.
pub(crate) fn detail_calls(s: &mut App) {
    recorded_detail(
        s,
        &[PAID_FIRST, MASON_RANGE],
        PAID_FIRST,
        &[PAID_FIRST, PAID_NEXT],
    );
}

/// A job with calls outside the dates shown: when it started and
/// finished, and the dates shown beside its whole run.
pub(crate) fn detail_continued(s: &mut App) {
    recorded_detail(s, &[PAID_FIRST, MASON_RANGE], MASON_RANGE, &[MASON_RANGE]);
}

/// A job's detail with a title, names, a kind of work and a model long
/// enough to need cutting short.
pub(crate) fn detail_long(s: &mut App) {
    let long = lengthened(MASON_RANGE);
    recorded_detail(s, &[PAID_FIRST, &long], &long, &[&long]);
    // With its calls shown, so their models show too.
    edit(s, |runs| runs.expand_calls(true));
}

/// A recorded detail reply with every name in it made long.
fn lengthened(body: &[u8]) -> Vec<u8> {
    const MODEL: &str = "extremely-long-model-name-for-server-side-reasoning-preview";
    let mut reply: Value = serde_json::from_slice(body).expect("a recorded detail");
    let row = &mut reply["result"]["row"];
    row["title"] = json!(
        "Rebuild every index of the archive after the schema change and check each one against its source"
    );
    row["workload"] = json!("infrastructure-maintenance-and-long-running-migrations");
    row["task"] = json!("rebuild-every-index-of-the-archive-after-the-schema-change");
    row["alfonso"] = json!("an-alfonso-this-computer-has-never-heard-of-with-a-long-id");
    row["project_id"] = json!("a-project-this-computer-has-no-name-for-with-a-long-id");
    row["workspace"] = json!("a-workspace-this-computer-has-no-name-for-with-a-long-id");
    for model in row["models"].as_array_mut().into_iter().flatten() {
        model["model"] = json!(MODEL);
    }
    for item in reply["result"]["items"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        item["model"] = json!(MODEL);
    }
    serde_json::to_vec(&reply).expect("a detail reply")
}

// The states of the Runs reference pictures, which aren't in the
// repository, each in the window frame those pictures stand in.

/// Shows `scene` in the Analytics place beside the open rail, the window
/// frame of the Runs reference pictures, rather than the pane alone.
pub(crate) fn framed(s: &mut App, scene: fn(&mut App)) {
    s.show_view_keyed("Analytics");
    *s.windows.scene_mut().rail_open = true;
    scene(s);
}

fn pi() -> RunnerChoice {
    RunnerChoice {
        runner: RunnerKind::Thalamus,
        harness: Some("pi".into()),
    }
}

/// Only the running runs, as the Status filter's Running lists them.
pub(crate) fn running(s: &mut App) {
    runs_tab(s);
    let filter = Filter {
        status: vec![Status::Running],
        ..Filter::default()
    };
    edit(s, |runs| runs.apply(filter));
    let running = |row: &Value| row["status"] == "running";
    hold_only(s, Sample::Day, &[Ok(())], false, Some(&running));
}

/// Filters no run matches: Mason's work run by Pi.
pub(crate) fn none(s: &mut App) {
    runs_tab(s);
    let filter = Filter {
        work: vec![work("mason", None)],
        runner: vec![pi()],
        ..Filter::default()
    };
    edit(s, |runs| runs.apply(filter));
    hold_only(s, Sample::Day, &[Ok(())], false, Some(&|_: &Value| false));
}

/// The day's list with the popover that explains its figures open.
pub(crate) fn info(s: &mut App) {
    day(s);
    super::runs::about_scene(s);
}

/// The day's list with the date button's calendar open over it.
pub(crate) fn dates(s: &mut App) {
    day(s);
    super::range::scene(s, "open");
}

/// The Workspace picker open with one workspace checked.
pub(crate) fn workspace_checked(s: &mut App) {
    day(s);
    let bakehouse = Pick::Workspace(Some("ws-bakehouse".into()));
    super::runs_filters::scene(s, Group::Workspace, "", &[bakehouse]);
}

/// The Project picker open with two projects checked.
pub(crate) fn project_picker(s: &mut App) {
    day(s);
    let checked = ["desk", "runner"].map(|id| Pick::Project(Some(id.into())));
    super::runs_filters::scene(s, Group::Project, "", &checked);
}

/// The Alfonso picker open with the fleet's first two checked.
pub(crate) fn alfonso_picker(s: &mut App) {
    day(s);
    let checked: Vec<Pick> = s
        .model
        .agents
        .iter()
        .take(2)
        .map(|agent| Pick::Alfonso(Some(agent.id.clone())))
        .collect();
    super::runs_filters::scene(s, Group::Alfonso, "", &checked);
}

/// The Runner picker open with Model Runner and Pi under Thalamus checked.
pub(crate) fn runner_both(s: &mut App) {
    day(s);
    let broca = Pick::Runner(RunnerChoice {
        runner: RunnerKind::Broca,
        harness: None,
    });
    super::runs_filters::scene(s, Group::Runner, "", &[broca, Pick::Runner(pi())]);
}

/// Explore's table of models by Alfonso from the recorded report, with the
/// arrows on its first cell and Show runs beside that cell's figure.
pub(crate) fn explore(s: &mut App) {
    use alfonso_core::analytics::Place;

    if !in_place(s) {
        crate::pane_alone(s, Component::Analytics);
    }
    crate::analytics_scenes::live_analytics_readings(s, false);
    let at = crate::panes::analytics::at(s);
    let held = &mut s.data.analytics;
    held.tab = Tab::Explore;
    held.explore = Some((Grouping::Model, Grouping::Alfonso));
    let cell = held.targets(at).into_iter().find(|target| {
        matches!(
            target.place,
            Place::Cell {
                column: Some(_),
                ..
            }
        )
    });
    if let Some(cell) = cell {
        held.pick(cell);
    }
}
