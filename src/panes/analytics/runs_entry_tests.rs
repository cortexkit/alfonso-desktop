//! Entering Runs in a window: the tab from Explore and from elsewhere,
//! Show runs, a blocked entry and its Clear filters, Back and Forward, two
//! windows sharing the tab, and the filter pickers' drafts.

use alfonso_core::analytics::runs::filters::{Group, Pick};
use alfonso_core::analytics::runs::transfer::{self, DIFFER_NOTE};
use alfonso_core::analytics::spend::Key as Value;
use alfonso_core::analytics::{Shortcut, Span, Tab};
use alfonso_core::wire::analytics::report::Grouping;
use alfonso_core::wire::runs::v2::{
    Filter, ListPage, Query, Read, RunnerChoice, RunnerKind, Status,
};
use rune::{Key, KeyEvent, Mods, Runtime, Tx};
use serde_json::json;

use super::super::runs_filters::{self as bar, APPLY_KEY, CANCEL_KEY};
use super::super::{explore::show_runs_key, runs, runs_scenes};
use crate::screen_tests::{click, go_in_history, rect_of, settle, window_of};
use crate::shown::{Change, ShownBy};
use crate::source::runs_tab;
use crate::state::{App, FIRST, WindowId};
use crate::views::Component;

const SIZE: (f32, f32) = (1400., 820.);

/// The second window's key.
const B: &str = "b";

fn pane_id(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0
}

/// The made-up Runs list held for the first window, with Explore showing
/// models by Alfonso from the recorded report, the keyboard on the pane.
/// The recorded table is kept to hold again under other dates and steps
/// down.
fn window(size: (f32, f32)) -> (Runtime<App>, u64) {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        runs_scenes::day(s);
        let held = &mut s.data.analytics;
        held.explore = Some((Grouping::Model, Grouping::Alfonso));
        let shown = held.tab;
        held.tab = Tab::Explore;
        let key = held.wanted().pop().expect("Explore's table");
        held.tab = shown;
        let report = held.reports.get(&key).unwrap().as_ref().unwrap().clone();
        RECORDED.with(|recorded| *recorded.borrow_mut() = Some(report));
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
    settle(&mut rt, 2);
    (rt, pane)
}

/// Explore over yesterday, a span over by the time of the replies, so
/// Explore's figure and Runs read the same dates.
fn explore_yesterday(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let held = &mut s.data.analytics;
        held.tab = Tab::Explore;
        held.set_separates_usage(true);
        held.set_span(Span::Yesterday);
        hold_table(s);
    });
    settle(rt, 3);
}

thread_local! {
    static RECORDED: std::cell::RefCell<Option<alfonso_core::wire::analytics::report::Report>> =
        const { std::cell::RefCell::new(None) };
}

/// Holds the recorded Explore table under the key shown now.
fn hold_table(s: &mut App) {
    let at = crate::panes::analytics::at(s);
    let held = &mut s.data.analytics;
    let key = held.wanted().pop().expect("Explore's table");
    if held.reports.get(&key).is_some() {
        return;
    }
    let report = RECORDED.with(|recorded| recorded.borrow().clone().expect("the recorded table"));
    let ask = held.reports.begin(&key, at, "UTC").expect("a new read");
    held.reports.apply(&ask, Ok(report));
}

/// Steps down into `value` of `grouping`, and holds the table there.
fn drill(rt: &mut Runtime<App>, grouping: Grouping, value: Option<&str>) {
    rt.update(move |s, _| {
        let key = value.map_or(Value::Unknown, |value| Value::Named(value.into()));
        assert!(s.data.analytics.drill(grouping, &key));
        s.data.analytics.tab = Tab::Explore;
        hold_table(s);
    });
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// What window `which` applied: its filters, whether it lists unmanaged
/// usage, and whether an entry was blocked.
fn applied(rt: &Runtime<App>, which: WindowId) -> (Filter, bool, bool) {
    let runs = runs_tab::window(&rt.state, which).expect("the window's Runs");
    (
        runs.filter().clone(),
        runs.include_unmanaged(),
        runs.blocked().is_some(),
    )
}

/// A page with one run and totals that count every call, valued in
/// dollars with nothing pending: the whole of a Deduced figure.
fn complete_page() -> Vec<u8> {
    let figures = json!({
        "calls": 2,
        "tokens": {"input": 10, "cache_read": 30, "cache_write": 0},
        "cost": [{"currency": "USD", "nanos": 400_000_000}],
        "list_value": {
            "currency": "USD", "nanos": 0, "not_yet_valued_hours": 0,
            "unvalued": {"by_reason": {}, "measurements": 0, "tokens": 0}
        },
        "deduced": {"currency": "USD", "nanos": 900_000_000, "pending_days": 0},
        "fee_share": null,
        "covered_by_plan_calls": 0
    });
    serde_json::to_vec(&json!({
        "result": {
            "v": 2, "revision": 1,
            "rows": [{
                "key": {"computer": "c1", "kind": "run", "id": {"runner": "broca", "run_id": "run-1"}},
                "sort_start_ms": 1, "started_at_ms": 1, "status": "succeeded",
                "runners": [{"runner": "broca", "harness": "broca"}],
                "models": [], "range": figures, "whole": figures
            }],
            "retired": [],
            "totals": {
                "executions": 1, "running": 0, "unknown": 0,
                "pending_measurements": 0, "unpriced_measurements": 0,
                "covered_by_plan_calls": 0,
                "cost": [{"currency": "USD", "nanos": 400_000_000}],
                "deduced": {"currency": "USD", "nanos": 900_000_000, "pending_days": 0},
                "deduced_coverage": {"calls": 2, "valued_calls": 2},
                "earlier_calls": []
            }
        }
    }))
    .unwrap()
}

/// Brings every window's Runs up to what it shows, as the live poll does,
/// and answers each first page due with `body`. Returns what each asked.
fn read(rt: &mut Runtime<App>, body: Vec<u8>) -> Vec<(WindowId, Query)> {
    let mut asked = Vec::new();
    rt.update(|s, _| {
        let sights: Vec<_> = s
            .windows
            .ids()
            .into_iter()
            .map(|id| (id, runs_tab::sight(s, id)))
            .collect();
        ShownBy::apply(&mut s.data.runs_tab, |held| {
            let mut changed = held.live.sync(sights, Some(0));
            for (window, read) in held.live.reads() {
                if let Read::Page(ticket, request) = read {
                    asked.push((window, request.query.clone()));
                    let page = ListPage::decode(&body, &request.query);
                    held.live.apply_page(&window, ticket, page);
                    changed.push(window);
                }
            }
            Change::Keys(changed)
        });
    });
    settle(rt, 3);
    asked
}

fn thalamus() -> RunnerChoice {
    RunnerChoice {
        runner: RunnerKind::Thalamus,
        harness: None,
    }
}

#[test]
fn the_tab_from_explore_takes_its_committed_steps_and_from_elsewhere_keeps_the_windows_own() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    let prior = Filter {
        alfonso: vec![Some("zed".into())],
        runner: vec![thalamus()],
        ..Filter::default()
    };
    let set = |rt: &mut Runtime<App>, filter: &Filter| {
        let filter = filter.clone();
        rt.update(move |s, _| runs_tab::edit(s, first, |runs| runs.apply(filter)));
    };
    set(&mut rt, &prior);

    // Explore with no step down, and a cell the arrows only highlighted:
    // the digit replaces the filters with nothing at all.
    press(&mut rt, Key::Text("2".into()));
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    let picked = rt.state.data.analytics.picked.clone();
    assert!(picked.is_some(), "the arrows picked a cell");
    press(&mut rt, Key::Text("3".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(applied(&rt, first), (Filter::default(), false, false));
    assert_eq!(rt.state.data.analytics.picked, picked, "the pick stays");

    // The button does the same, replacing a contradicting filter rather
    // than merging, with unnamed values as values.
    set(&mut rt, &prior);
    rt.update(|s, _| runs_tab::edit(s, first, |runs| runs.set_include_unmanaged(true)));
    press(&mut rt, Key::Text("2".into()));
    drill(&mut rt, Grouping::Alfonso, None);
    drill(&mut rt, Grouping::Workload, Some("mason"));
    press_on(&mut rt, &format!("analytics-{pane}-tab-2"));
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    let (filter, unmanaged, blocked) = applied(&rt, first);
    assert_eq!(filter.alfonso, [None]);
    assert_eq!(filter.work.len(), 1);
    assert_eq!(filter.work[0].workload, "mason");
    assert!(filter.runner.is_empty(), "the old runner is replaced");
    assert!(!unmanaged && !blocked);
    let trail = rt.state.data.analytics.filters();
    assert_eq!(trail.len(), 2, "Runs leaves Explore's steps down alone");

    // From the Overview, even with steps down held, the window keeps the
    // filters it applied last.
    let own = Filter {
        status: vec![Status::Running],
        ..Filter::default()
    };
    set(&mut rt, &own);
    press(&mut rt, Key::Text("1".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    press(&mut rt, Key::Text("3".into()));
    assert_eq!(applied(&rt, first), (own, false, false));
    assert_eq!(rt.state.data.analytics.filters(), trail);
}

#[test]
fn explore_swap_keeps_the_same_fonso_and_dates_in_show_runs() {
    use alfonso_core::analytics::spend;
    let (mut rt, pane) = window(SIZE);
    explore_yesterday(&mut rt);
    drill(&mut rt, Grouping::Runner, Some("broca"));
    let table = spend::explore(
        &rt.state.data.analytics,
        &spend::Names::default(),
        &rt.state.data.machines(),
        true,
    )
    .table
    .unwrap();
    let column = table
        .columns
        .iter()
        .find(|c| c.name == "agent_fixture")
        .unwrap();
    let pick = &column.pick.as_ref().unwrap().target;
    press_on(&mut rt, &super::super::target_key(pane, pick));
    assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(pick));
    press_on(&mut rt, &format!("analytics-{pane}-swap"));
    assert!(shows(&rt, "Fonso ↓ Model →"));
    press_on(&mut rt, &show_runs_key(pane));
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(rt.state.data.analytics.span, Span::Yesterday);
    let (filter, unmanaged, blocked) = applied(&rt, rt.state.windows.first_id());
    assert!(!blocked && !unmanaged);
    assert_eq!(filter.alfonso, [Some("agent_fixture".to_string())]);
    assert_eq!(
        filter.runner,
        [RunnerChoice {
            runner: RunnerKind::Broca,
            harness: None
        }]
    );
}

#[test]
fn show_runs_over_the_whole_table_never_opts_in_to_unmanaged_usage() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    explore_yesterday(&mut rt);
    let total = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.label.as_deref().is_some_and(|l| l.starts_with("Total: ")))
    };
    assert!(total(&rt), "nothing picked: the table's total");
    press_on(&mut rt, &show_runs_key(pane));
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(applied(&rt, first), (Filter::default(), false, false));
    let asked = read(&mut rt, complete_page());
    assert_eq!(asked.len(), 1);
    assert!(!asked[0].1.include_unmanaged);
    assert_eq!(asked[0].1.filter, Filter::default());
    assert!(!shows(&rt, DIFFER_NOTE), "the totals are Explore's figure");
    assert_eq!(rt.state.data.analytics.span, Span::Yesterday);
}

#[test]
fn show_runs_for_a_runner_keeps_unmanaged_usage_out_and_says_totals_can_differ() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    explore_yesterday(&mut rt);
    drill(&mut rt, Grouping::Runner, Some("broca"));
    press_on(&mut rt, &show_runs_key(pane));
    let (filter, unmanaged, blocked) = applied(&rt, first);
    assert_eq!(
        filter.runner,
        [RunnerChoice {
            runner: RunnerKind::Broca,
            harness: None
        }]
    );
    assert!(!unmanaged && !blocked);
    read(&mut rt, complete_page());
    let note = rect_of(&rt, &runs::table_key(pane)).and_then(|table| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(DIFFER_NOTE))
            .map(|note| (note.rect, table))
    });
    let (note, table) = note.expect("the note shows with the table");
    assert!(
        table[1] + table[3] <= note[1] + 0.5,
        "the note stands below the table"
    );

    // A filter the person applies ends the comparison.
    rt.update(move |s, _| runs_tab::edit(s, first, |runs| runs.apply(filter)));
    settle(&mut rt, 2);
    read(&mut rt, complete_page());
    assert!(!shows(&rt, DIFFER_NOTE));
}

#[test]
fn a_blocked_program_reads_nothing_and_clear_filters_then_back_returns_to_explore() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    explore_yesterday(&mut rt);
    drill(&mut rt, Grouping::Harness, Some("pi"));
    press(&mut rt, Key::Down);
    let picked = rt.state.data.analytics.picked.clone();
    let trail = rt.state.data.analytics.filters();
    press_on(&mut rt, &show_runs_key(pane));
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    let words = "Runs can\u{2019}t use this filter: Program.";
    assert!(shows(&rt, words));
    assert!(read(&mut rt, complete_page()).is_empty(), "nothing is read");
    assert!(shows(&rt, words));
    assert!(
        rect_of(&rt, &runs::table_key(pane)).is_none() && !shows(&rt, DIFFER_NOTE),
        "no list, totals or note"
    );
    assert_eq!(
        rt.state.data.analytics.span,
        Span::Yesterday,
        "the dates stay"
    );
    // Only the explanation and Clear filters stand under the tabs and
    // dates: no filter to open, by press or by f.
    for group in [Group::Workspace, Group::Status] {
        assert!(rect_of(&rt, &bar::button_key(pane, group)).is_none());
    }
    press(&mut rt, Key::Text("f".into()));
    assert!(!bar::is_open(&rt.state, first));
    assert!(
        read(&mut rt, complete_page()).is_empty(),
        "still nothing read"
    );
    assert!(rect_of(&rt, &format!("analytics-{pane}-tab-0")).is_some());

    // Clear filters opens the whole range on purpose.
    press_on(&mut rt, &runs::clear_filters_key(pane));
    assert_eq!(applied(&rt, first), (Filter::default(), false, false));
    let asked = read(&mut rt, complete_page());
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1.filter, Filter::default());
    assert!(!shows(&rt, words));

    // Back returns to Explore as it was; Forward to Runs as it was left.
    go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    assert_eq!(rt.state.data.analytics.picked, picked);
    assert_eq!(rt.state.data.analytics.filters(), trail);
    go_in_history(&mut rt, true);
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(applied(&rt, first), (Filter::default(), false, false));
}

fn a11y_at<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| a11y_at(child, key))
}

#[test]
fn back_from_runs_finds_explore_scrolled_where_it_was() {
    let (mut rt, pane) = window((1000., 380.));
    explore_yesterday(&mut rt);
    let viewport = format!("analytics-scroll-{pane}");
    let scrolled = |rt: &Runtime<App>| {
        a11y_at(&rt.accessibility_json(), &viewport).map(|node| node["scroll"][1].as_f64())
    };
    let key = viewport.clone();
    rt.update(move |_, tx| tx.scroll_to_y(key, 80.));
    settle(&mut rt, 3);
    let at = scrolled(&rt).flatten().expect("Explore scrolls");
    assert!(at > 0., "the test window is short enough to scroll");
    rt.update(move |s, tx| {
        let window = s.windows.id_of(tx.window_key());
        let figure = super::Figure::of(s, Vec::new());
        super::show_runs(s, window, pane, &figure, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    go_in_history(&mut rt, false);
    settle(&mut rt, 4);
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    assert_eq!(scrolled(&rt).flatten(), Some(at));
}

/// Runs `act` as a handler of window B.
fn in_b(rt: &mut Runtime<App>, act: impl FnOnce(&mut App, &mut Tx)) {
    rt.set_window_key(Some(B));
    rt.update(act);
    rt.set_window_key(None);
    settle(rt, 3);
}

/// Window B switches the shared tab, as its digit does.
fn b_shows(rt: &mut Runtime<App>, pane: u64, tab: Tab) {
    in_b(rt, move |s, tx| {
        super::super::shortcut(s, pane, tx, Shortcut::Tab(tab))
    });
}

fn begin_press(rt: &mut Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    at
}

#[test]
fn a_hidden_runs_picker_does_not_spend_its_queued_apply() {
    let (mut rt, pane) = window(SIZE);
    rt.update(|s, _| s.open_test_window(B));
    settle(&mut rt, 3);
    let first = rt.state.windows.first_id();
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Status(Status::Running)));
    let before = applied(&rt, first);
    let at = begin_press(&mut rt, APPLY_KEY);
    rt.set_window_key(Some(B));
    rt.update(|s, tx| super::super::shortcut(s, pane, tx, Shortcut::Tab(Tab::Overview)));
    rt.set_window_key(None);
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert_eq!(
        applied(&rt, first),
        before,
        "the first window left Runs before release"
    );
    assert!(!bar::is_open(&rt.state, first));
    b_shows(&mut rt, pane, Tab::Runs);
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Status(Status::Running)));
    press_on(&mut rt, APPLY_KEY);
    assert_eq!(applied(&rt, first).0.status, [Status::Running]);
}

#[test]
fn an_unpolled_window_drops_its_runs_draft_when_the_other_window_leaves_and_returns() {
    let (mut rt, pane) = window(SIZE);
    rt.update(|s, _| s.open_test_window(B));
    settle(&mut rt, 3);
    let first = rt.state.windows.first_id();
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Status(Status::Running)));
    assert!(bar::is_open(&rt.state, first));
    rt.set_window_key(Some(B));
    for tab in [Tab::Overview, Tab::Runs] {
        rt.update(|s, tx| super::super::shortcut(s, pane, tx, Shortcut::Tab(tab)));
        assert_eq!(rt.state.data.analytics.tab, tab);
        settle(&mut rt, 2);
    }
    rt.set_window_key(None);
    settle(&mut rt, 3);
    assert!(!bar::is_open(&rt.state, first), "a hidden draft came back");
    assert!(applied(&rt, first).0.status.is_empty());
}

#[test]
fn a_queued_show_runs_does_not_take_another_windows_tab_back() {
    let (mut rt, pane) = window(SIZE);
    rt.update(|s, _| s.open_test_window(B));
    explore_yesterday(&mut rt);
    let first = rt.state.windows.first_id();
    let before = applied(&rt, first);
    let at = begin_press(&mut rt, &show_runs_key(pane));
    rt.set_window_key(Some(B));
    rt.update(|s, tx| super::super::shortcut(s, pane, tx, Shortcut::Tab(Tab::Overview)));
    rt.set_window_key(None);
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.data.analytics.tab,
        Tab::Overview,
        "Show runs was no longer visible"
    );
    assert_eq!(applied(&rt, first), before);
    explore_yesterday(&mut rt);
    rt.update(|s, _| runs_tab::edit(s, first, |runs| runs.set_include_unmanaged(true)));
    assert!(applied(&rt, first).1);
    press_on(&mut rt, &show_runs_key(pane));
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert!(!applied(&rt, first).1, "carry over Explore's usage filter");
}

#[test]
fn a_queued_remove_does_not_toggle_a_missing_filter_back_on() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Status(Status::Running)));
    press_on(&mut rt, APPLY_KEY);
    assert_eq!(applied(&rt, first).0.status, [Status::Running]);
    let at = begin_press(
        &mut rt,
        &bar::chip_key(pane, &Pick::Status(Status::Running)),
    );
    rt.update(|s, _| runs_tab::edit(s, first, |runs| runs.clear_filters()));
    assert!(applied(&rt, first).0.status.is_empty());
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(
        applied(&rt, first).0.status.is_empty(),
        "Remove acted as Add"
    );
}

#[test]
fn another_windows_tab_switch_drops_this_windows_draft_and_reopens_nothing() {
    let (mut rt, pane) = window(SIZE);
    rt.update(|s, _| s.open_test_window(B));
    settle(&mut rt, 2);
    let (first, second) = (rt.state.windows.first_id(), rt.state.windows.id_of(Some(B)));
    // The first window's Status picker holds a draft not yet applied.
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Status(Status::Running)));
    assert_eq!(
        rt.state
            .windows
            .get(first)
            .runs_filter
            .draft()
            .map(|d| d.status.clone()),
        Some(vec![Status::Running])
    );
    let before = applied(&rt, first);
    b_shows(&mut rt, pane, Tab::Explore);
    assert!(
        !bar::is_open(&rt.state, first),
        "the picker closed unapplied"
    );
    assert_eq!(applied(&rt, first), before);
    // Entering Runs from Explore in the second window changes only its own.
    rt.update(move |s, _| {
        runs_tab::edit(s, second, |runs| {
            runs.apply(Filter {
                alfonso: vec![Some("zed".into())],
                ..Filter::default()
            })
        })
    });
    b_shows(&mut rt, pane, Tab::Runs);
    assert_eq!(applied(&rt, second), (Filter::default(), false, false));
    assert!(!bar::is_open(&rt.state, first), "nothing opens again");
    assert!(rect_of(&rt, &format!("analytics-runs-choice-{:?}", Pick::Completed)).is_none());
    assert_eq!(applied(&rt, first), before);
}

#[test]
fn back_and_forward_keep_to_this_windows_own_steps_and_filters() {
    let (mut rt, pane) = window(SIZE);
    rt.update(|s, _| s.open_test_window(B));
    let (first, second) = (rt.state.windows.first_id(), rt.state.windows.id_of(Some(B)));
    explore_yesterday(&mut rt);
    drill(&mut rt, Grouping::Workload, Some("mason"));
    press_on(&mut rt, &show_runs_key(pane));
    let shown = applied(&rt, first);
    assert_eq!(shown.0.work[0].workload, "mason");
    go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    assert!(!rt.state.can_go(first, false));

    // The second window applies its own filters and switches the shared
    // tab: no step here, and Forward still leads to this window's Runs.
    let zed = Filter {
        alfonso: vec![Some("zed".into())],
        ..Filter::default()
    };
    let theirs = zed.clone();
    rt.update(move |s, _| runs_tab::edit(s, second, |runs| runs.apply(theirs)));
    b_shows(&mut rt, pane, Tab::Plans);
    assert_eq!(rt.state.data.analytics.tab, Tab::Plans);
    assert!(
        !rt.state.can_go(first, false),
        "no step this window didn't take"
    );
    assert!(rt.state.can_go(first, true));
    go_in_history(&mut rt, true);
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(applied(&rt, first), shown);
    assert_eq!(applied(&rt, second).0, zed);
}

#[test]
fn a_picker_changes_only_its_draft_until_apply_and_typing_moves_nothing_else() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    let analytics = |rt: &Runtime<App>| {
        let held = &rt.state.data.analytics;
        (
            held.choices(),
            held.filters(),
            held.picked.clone(),
            held.span,
        )
    };
    let before = analytics(&rt);

    // f opens the first filter's picker, with the keyboard in its search.
    press(&mut rt, Key::Text("f".into()));
    assert_eq!(
        rt.state.windows.get(first).runs_filter.group(pane),
        Some(Group::Workspace)
    );
    for letter in ["u", "n", "a", "s"] {
        press(&mut rt, Key::Text(letter.into()));
    }
    assert_eq!(rt.state.windows.get(first).runs_filter.typed(), "unas");
    assert!(rect_of(&rt, &bar::choice_key(&Pick::Workspace(None))).is_some());
    assert_eq!(analytics(&rt), before, "typing changed nothing else");
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    press_on(&mut rt, &bar::choice_key(&Pick::Workspace(None)));
    assert_eq!(applied(&rt, first).0, Filter::default(), "only the draft");
    press(&mut rt, Key::Escape);
    assert!(!bar::is_open(&rt.state, first));
    assert_eq!(applied(&rt, first).0, Filter::default());
    assert_eq!(analytics(&rt), before);

    // Cancel leaves every filter as it was, too.
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Completed));
    press_on(&mut rt, CANCEL_KEY);
    assert!(!bar::is_open(&rt.state, first));
    assert_eq!(applied(&rt, first).0, Filter::default());

    // Apply makes the draft the window's filters, shown as chips.
    press_on(&mut rt, &bar::button_key(pane, Group::Work));
    let mason = Pick::Work(alfonso_core::wire::runs::v2::Work {
        workload: "mason".into(),
        task: None,
    });
    press_on(&mut rt, &bar::choice_key(&mason));
    press_on(&mut rt, APPLY_KEY);
    assert!(!bar::is_open(&rt.state, first));
    let filter = applied(&rt, first).0;
    assert_eq!(filter.work.len(), 1);
    assert!(rect_of(&rt, &bar::chip_key(pane, &mason)).is_some());
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(bar::button_key(pane, Group::Work).as_str()))
        .unwrap();
    assert_eq!(button.label.as_deref(), Some("Work type, 1 chosen"));
    assert_eq!(analytics(&rt), before);

    // Runner offers both runners with the programs they ran, and never
    // Unknown runner, which can't be filtered by.
    press_on(&mut rt, &bar::button_key(pane, Group::Runner));
    for runner in [RunnerKind::Broca, RunnerKind::Thalamus] {
        let pick = Pick::Runner(RunnerChoice {
            runner,
            harness: None,
        });
        assert!(rect_of(&rt, &bar::choice_key(&pick)).is_some());
    }
    assert!(!shows(&rt, "Unknown runner"));
    press(&mut rt, Key::Escape);

    // The chip's remove drops that choice alone.
    press_on(&mut rt, &bar::chip_key(pane, &mason));
    assert_eq!(applied(&rt, first).0, Filter::default());
}

#[test]
fn a_blocked_entry_takes_no_delayed_apply_and_reads_only_after_clear_filters() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Status(Status::Running)));
    let at = begin_press(&mut rt, APPLY_KEY);
    // The window's Runs become a blocked entry before the press ends.
    let blocked = transfer::show_runs(&[(Grouping::Harness, Some("pi".to_string()))], &[]);
    rt.update(move |s, _| runs_tab::edit(s, first, |runs| runs.enter(blocked, None)));
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert_eq!(applied(&rt, first), (Filter::default(), false, true));
    assert!(!bar::is_open(&rt.state, first));
    assert!(rect_of(&rt, &bar::button_key(pane, Group::Status)).is_none());
    assert!(
        read(&mut rt, complete_page()).is_empty(),
        "nothing before Clear"
    );
    // The tabs and dates still work.
    press(&mut rt, Key::Text(".".into()));
    assert!(read(&mut rt, complete_page()).is_empty());
    press_on(&mut rt, &runs::clear_filters_key(pane));
    let asked = read(&mut rt, complete_page());
    assert_eq!(asked.len(), 1, "one read of the whole range");
    assert_eq!(asked[0].1.filter, Filter::default());
    assert!(rect_of(&rt, &bar::button_key(pane, Group::Status)).is_some());
}

#[test]
fn presses_drawn_for_a_replaced_picker_change_nothing() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    let open = |rt: &Runtime<App>| rt.state.windows.get(first).runs_filter.group(pane);
    let draft = |rt: &Runtime<App>| {
        rt.state
            .windows
            .get(first)
            .runs_filter
            .draft()
            .cloned()
            .unwrap_or_default()
    };
    let replace = |rt: &mut Runtime<App>| {
        rt.update(move |s, tx| bar::open_picker(s, first, pane, Group::Workspace, tx));
    };

    // Apply of the Status picker, released after Workspace's replaced it.
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&Pick::Status(Status::Running)));
    let at = begin_press(&mut rt, APPLY_KEY);
    replace(&mut rt);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert_eq!(applied(&rt, first).0, Filter::default());
    assert_eq!(open(&rt), Some(Group::Workspace));
    assert_eq!(draft(&rt), Filter::default());

    // A choice and Cancel of the Status picker, likewise.
    press(&mut rt, Key::Escape);
    for key in [bar::choice_key(&Pick::Completed), CANCEL_KEY.to_string()] {
        press_on(&mut rt, &bar::button_key(pane, Group::Status));
        let at = begin_press(&mut rt, &key);
        replace(&mut rt);
        rt.pointer_up(at.0, at.1);
        settle(&mut rt, 3);
        assert_eq!(open(&rt), Some(Group::Workspace), "{key}");
        assert_eq!(draft(&rt), Filter::default(), "{key}");
        press(&mut rt, Key::Escape);
    }
    assert_eq!(applied(&rt, first).0, Filter::default());
}

#[test]
fn show_runs_drawn_for_other_dates_or_another_pick_does_nothing() {
    let (mut rt, pane) = window(SIZE);
    let first = rt.state.windows.first_id();
    explore_yesterday(&mut rt);
    let before = applied(&rt, first);
    let changes: [fn(&mut App); 2] = [
        |s| s.data.analytics.set_span(Span::Today),
        |s| {
            let now = crate::panes::analytics::at(s);
            s.data.analytics.step(now, 1, true);
        },
    ];
    for change in changes {
        explore_yesterday(&mut rt);
        rt.update(|s, _| s.data.analytics.picked = None);
        settle(&mut rt, 2);
        let at = begin_press(&mut rt, &show_runs_key(pane));
        rt.update(move |s, _| change(s));
        rt.pointer_up(at.0, at.1);
        settle(&mut rt, 3);
        assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
        assert_eq!(applied(&rt, first), before);
    }
}

#[test]
fn the_filtered_pictures_list_only_runs_their_filters_admit() {
    for scene in [runs_scenes::filtered, runs_scenes::from_explore] {
        let mut rt = window_of(SIZE);
        rt.update(|s, _| scene(s));
        settle(&mut rt, 3);
        let s = &rt.state;
        let runs = runs_tab::window(s, s.windows.first_id()).unwrap();
        let filter = runs.filter();
        let listing = runs.listing().unwrap();
        assert!(!listing.is_empty());
        for row in listing.rows() {
            let by = &row.attribution;
            assert!(filter.alfonso.is_empty() || filter.alfonso.contains(&by.alfonso));
            assert!(
                filter.work.is_empty()
                    || filter.work.iter().any(|work| {
                        Some(&work.workload) == by.workload.as_ref()
                            && (work.task.is_none() || work.task == by.task)
                    })
            );
            assert!(
                filter.runner.is_empty()
                    || filter.runner.iter().any(|choice| {
                        row.runners
                            .iter()
                            .any(|runner| runner.runner == Some(choice.runner))
                    })
            );
        }
        let totals = listing.totals().unwrap();
        assert_eq!(totals.executions as usize, listing.len());
        let calls: u64 = listing
            .rows()
            .filter_map(|row| row.range.as_ref())
            .map(|range| range.calls)
            .sum();
        assert_eq!(
            totals.deduced_coverage.map(|coverage| coverage.calls),
            Some(calls)
        );
        assert!(totals.earlier_calls.as_ref().is_none_or(Vec::is_empty));
    }
}

#[test]
fn leaving_runs_drops_every_windows_draft_before_any_frame_draws() {
    let (mut rt, pane) = window(SIZE);
    rt.update(|s, _| s.open_test_window(B));
    settle(&mut rt, 3);
    let first = rt.state.windows.first_id();
    let open_draft = |rt: &mut Runtime<App>| {
        press_on(rt, &bar::button_key(pane, Group::Status));
        press_on(rt, &bar::choice_key(&Pick::Status(Status::Running)));
        assert!(bar::is_open(&rt.state, first));
    };
    // The second window leaves Runs and comes back within one handler.
    open_draft(&mut rt);
    rt.set_window_key(Some(B));
    rt.update(move |s, tx| {
        super::super::shortcut(s, pane, tx, Shortcut::Tab(Tab::Overview));
        super::super::shortcut(s, pane, tx, Shortcut::Tab(Tab::Runs));
    });
    rt.set_window_key(None);
    assert!(
        !bar::is_open(&rt.state, first),
        "the draft outlived the tab"
    );
    // And by going back in its history to another tab.
    settle(&mut rt, 3);
    open_draft(&mut rt);
    let overview = alfonso_core::history::AnalyticsPlace {
        tab: Tab::Overview,
        switches: 0,
        runs: Default::default(),
    };
    rt.set_window_key(Some(B));
    rt.update(move |s, tx| super::arrive(s, Some(&overview), tx));
    rt.set_window_key(None);
    assert!(!bar::is_open(&rt.state, first), "history kept the draft");
    assert!(applied(&rt, first).0.status.is_empty());
}
