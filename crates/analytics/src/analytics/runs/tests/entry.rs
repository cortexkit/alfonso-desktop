//! A window entering Runs from Explore, applying and clearing filters, and
//! what each window keeps of its own through date changes and closing.

use serde_json::{Value, json};

use crate::analytics::runs::filters::{self, Group, Sources};
use crate::analytics::runs::live::{Compared, Live, Sight};
use crate::analytics::runs::transfer::{self, DIFFER_NOTE, Origin};
use crate::analytics::runs::words::{Labels, Registry};
use crate::analytics::spend::{Key, Metric, Names};
use crate::wire::analytics::report::Grouping;
use crate::wire::runs::v2::{Filter, ListPage, Range, Read, RunnerChoice, RunnerKind};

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

/// Run `n`, by Alfonso `alfonso` in workspace `workspace`.
fn row(n: usize, alfonso: &str, workspace: &str) -> Value {
    json!({
        "key": {"computer": "c1", "kind": "run", "id": {"runner": "broca", "run_id": format!("run-{n}")}},
        "sort_start_ms": 2_000_000 - n as i64,
        "started_at_ms": 2_000_000 - n as i64,
        "status": "succeeded",
        "runners": [{"runner": "broca", "harness": "pi"}],
        "models": [],
        "alfonso": alfonso,
        "workspace": workspace,
        "range": figures(),
        "whole": figures()
    })
}

/// Totals whose deduced cost covers every call in dollars, with no price
/// or fee day still open and no plan fee left out: complete for Deduced.
fn complete_totals(executions: usize) -> Value {
    json!({
        "executions": executions, "running": 0, "unknown": 0,
        "pending_measurements": 0, "unpriced_measurements": 0, "covered_by_plan_calls": 0,
        "cost": [{"currency": "USD", "nanos": 500_000_000}],
        "deduced": {"currency": "USD", "nanos": 900_000_000, "pending_days": 0},
        "deduced_coverage": {"calls": executions, "valued_calls": executions},
        "earlier_calls": []
    })
}

/// A whole list on one page, of `rows`, with complete totals.
fn page(rows: Vec<Value>) -> Vec<u8> {
    let count = rows.len();
    serde_json::to_vec(&json!({
        "result": {
            "v": 2, "revision": 1, "rows": rows, "retired": [],
            "totals": complete_totals(count)
        }
    }))
    .unwrap()
}

/// Answers every read due with `body`, and returns the queries they asked.
fn answer_all(live: &mut Live<u8>, body: &[u8]) -> Vec<(u8, Filter, bool, Range)> {
    let mut asked = Vec::new();
    for (window, read) in live.reads() {
        let Read::Page(ticket, request) = read else {
            panic!("only first pages are due")
        };
        asked.push((
            window,
            request.query.filter.clone(),
            request.query.include_unmanaged,
            request.query.range,
        ));
        let reply = ListPage::decode(body, &request.query);
        assert!(live.apply_page(&window, ticket, reply));
    }
    asked
}

fn alfonso(id: &str) -> Filter {
    Filter {
        alfonso: vec![Some(id.into())],
        ..Filter::default()
    }
}

fn runner(runner: RunnerKind) -> RunnerChoice {
    RunnerChoice {
        runner,
        harness: None,
    }
}

#[test]
fn two_windows_keep_their_own_filters_through_a_date_change_and_take_nothing_from_the_old_dates() {
    // Once with both windows open, then with each closing first.
    for closes in [None, Some(1), Some(2)] {
        let mut live = Live::<u8>::default();
        live.window_mut(1).apply(alfonso("ada"));
        live.window_mut(2).apply(alfonso("bea"));
        live.sync(vec![(1, shown(DAY)), (2, shown(DAY))], LINK);
        let old = live.reads();
        assert_eq!(old.len(), 2);
        // The dates every window shares move, as one window's calendar
        // moves them.
        let sights: Vec<(u8, Sight)> = [1, 2]
            .into_iter()
            .filter(|window| Some(*window) != closes)
            .map(|window| (window, shown(NEXT_DAY)))
            .collect();
        live.sync(sights, LINK);
        for (window, read) in old {
            let Read::Page(ticket, request) = read else {
                panic!("a first page")
            };
            let late = ListPage::decode(&page(vec![row(0, "ada", "w1")]), &request.query);
            assert!(
                !live.apply_page(&window, ticket, late),
                "window {window} took a reply for the old dates ({closes:?} closed)"
            );
        }
        for (window, filter) in [(1, alfonso("ada")), (2, alfonso("bea"))] {
            let Some(held) = live.window(&window) else {
                assert_eq!(closes, Some(window), "only the closed window is gone");
                continue;
            };
            assert_eq!(held.filter(), &filter);
            let listing = held.listing().unwrap();
            assert!(listing.is_empty() && listing.totals().is_none());
            assert_eq!(listing.scope().query.range, NEXT_DAY);
        }
        let asked = answer_all(&mut live, &page(vec![row(1, "ada", "w1")]));
        assert_eq!(asked.len(), if closes.is_some() { 1 } else { 2 });
        for (window, filter, _, range) in asked {
            assert_eq!(range, NEXT_DAY);
            assert_eq!(&filter, live.window(&window).unwrap().filter());
        }
    }
}

#[test]
fn an_entry_replaces_the_filters_and_a_blocked_one_reads_nothing_until_cleared() {
    let mut live = Live::<u8>::default();
    let held = Filter {
        runner: vec![runner(RunnerKind::Thalamus)],
        ..alfonso("ada")
    };
    live.window_mut(1).apply(held);
    live.window_mut(1).set_include_unmanaged(true);
    live.sync(vec![(1, shown(DAY))], LINK);
    answer_all(&mut live, &page(vec![row(0, "ada", "w1")]));

    // Explore's committed steps replace the window's own filters; a
    // contradicting runner is not merged with the old one.
    let drills = [(Grouping::Runner, Some("broca".to_string()))];
    assert!(live.window_mut(1).enter(transfer::from_tab(&drills), None));
    let asked = answer_all(&mut live, &page(Vec::new()));
    let expected = Filter {
        runner: vec![runner(RunnerKind::Broca)],
        ..Filter::default()
    };
    assert_eq!(asked, [(1, expected, false, DAY)]);

    // Unnamed values are values: none named is a filter of its own.
    let drills = [
        (Grouping::Alfonso, None),
        (Grouping::Workspace, None),
        (Grouping::Workload, Some("mason".to_string())),
    ];
    live.window_mut(1).enter(transfer::from_tab(&drills), None);
    let asked = answer_all(&mut live, &page(Vec::new()));
    let filter = &asked[0].1;
    assert_eq!(filter.alfonso, [None]);
    assert_eq!(filter.workspace, [None]);
    assert_eq!(filter.work[0].workload, "mason");

    // A program with no runner can't be filtered: nothing is read, not even
    // the watch, and a reply on its way is not taken.
    live.notice();
    let pending = live.reads();
    assert!(!pending.is_empty());
    let blocked = transfer::show_runs(&[(Grouping::Harness, Some("pi".to_string()))], &[]);
    assert!(live.window_mut(1).enter(blocked, None));
    for (window, read) in pending {
        let Read::Page(ticket, request) = read else {
            panic!("a first page")
        };
        let reply = ListPage::decode(&page(vec![row(4, "ada", "w1")]), &request.query);
        assert!(!live.apply_page(&window, ticket, reply));
    }
    live.sync(vec![(1, shown(DAY))], LINK);
    assert!(live.reads().is_empty());
    assert!(!live.watch_wanted());
    let window = live.window(&1).unwrap();
    assert_eq!(
        window.blocked().map(|blocked| blocked.words()),
        Some("Runs can\u{2019}t use this filter: Program.".to_string())
    );
    assert_eq!(window.filter(), &Filter::default());
    assert!(!window.include_unmanaged());
    assert_eq!(window.note(), None, "a blocked entry shows only why");

    // Clear filters opens the whole range on purpose.
    assert!(live.window_mut(1).clear_filters());
    assert_eq!(live.window(&1).unwrap().blocked(), None);
    live.sync(vec![(1, shown(DAY))], LINK);
    let asked = answer_all(&mut live, &page(Vec::new()));
    assert_eq!(asked, [(1, Filter::default(), false, DAY)]);
}

#[test]
fn show_runs_compares_with_explore_until_the_dates_or_filters_change() {
    let origin = Origin {
        metric: Metric::Deduced,
        same_bounds: true,
    };
    let compared = Some(Compared {
        origin,
        range: Some(DAY),
    });
    let mut live = Live::<u8>::default();
    // Start with the checkbox selected. Entering from the CortexKit table
    // changes scope, so a kept mixed total cannot answer the new visit.
    live.window_mut(1).set_include_unmanaged(true);
    live.sync(vec![(1, shown(DAY))], LINK);
    answer_all(&mut live, &page(Vec::new()));

    // The whole fleet, only CortexKit usage and every call valued: the
    // totals are Explore's figure, so nothing is said.
    let whole = transfer::show_runs(&[], &[]);
    live.window_mut(1).enter(whole, compared);
    assert!(!live.window(&1).unwrap().include_unmanaged());
    assert_eq!(
        live.window(&1).unwrap().note(),
        Some(DIFFER_NOTE),
        "no totals yet: nothing shown to match"
    );
    answer_all(&mut live, &page(vec![row(0, "ada", "w1")]));
    assert_eq!(live.window(&1).unwrap().note(), None);

    // A runner keeps unmanaged usage out and narrows by execution.
    let runner = transfer::show_runs(&[], &[(Grouping::Runner, Key::Named("broca".to_string()))]);
    live.window_mut(1).enter(runner, compared);
    answer_all(&mut live, &page(vec![row(0, "ada", "w1")]));
    let window = live.window(&1).unwrap();
    assert!(!window.include_unmanaged());
    assert_eq!(window.note(), Some(DIFFER_NOTE));

    // Other dates end the comparison.
    let changed = live.sync(vec![(1, shown(NEXT_DAY))], LINK);
    assert_eq!(changed, [1]);
    assert_eq!(live.window(&1).unwrap().note(), None);
    live.sync(vec![(1, shown(DAY))], LINK);
    answer_all(&mut live, &page(vec![row(0, "ada", "w1")]));
    assert_eq!(live.window(&1).unwrap().note(), None);

    // So does a filter the person applies, even the same one.
    let runner = transfer::show_runs(&[], &[(Grouping::Runner, Key::Named("broca".to_string()))]);
    live.window_mut(1).enter(runner, compared);
    answer_all(&mut live, &page(Vec::new()));
    assert_eq!(live.window(&1).unwrap().note(), Some(DIFFER_NOTE));
    let same = live.window(&1).unwrap().filter().clone();
    assert!(live.window_mut(1).apply(same));
    assert_eq!(live.window(&1).unwrap().note(), None);
}

#[test]
fn values_the_rows_named_stay_offered_while_a_filter_hides_them_until_the_dates_change() {
    let mut live = Live::<u8>::default();
    live.sync(vec![(1, shown(DAY))], LINK);
    answer_all(
        &mut live,
        &page(vec![row(0, "ada", "w1"), row(1, "bea", "w2")]),
    );
    live.window_mut(1).apply(alfonso("ada"));
    let asked = answer_all(&mut live, &page(vec![row(0, "ada", "w1")]));
    assert_eq!(asked[0].1, alfonso("ada"));
    let names = Names::default();
    let registry = Registry::default();
    let offered = |live: &Live<u8>, group| {
        let window = live.window(&1).unwrap();
        filters::choices(
            group,
            &Sources {
                labels: Labels {
                    names: &names,
                    registry: &registry,
                },
                declared: &[],
                observed: window.seen(),
                applied: window.filter(),
            },
        )
        .into_iter()
        .map(|choice| choice.label)
        .collect::<Vec<_>>()
    };
    assert_eq!(offered(&live, Group::Alfonso), ["ada", "bea", "Unassigned"]);
    assert_eq!(offered(&live, Group::Workspace), ["w1", "w2", "Unassigned"]);
    // Another range starts over from what its own rows name.
    live.sync(vec![(1, shown(NEXT_DAY))], LINK);
    assert_eq!(offered(&live, Group::Workspace), ["Unassigned"]);
    assert_eq!(offered(&live, Group::Alfonso), ["ada", "Unassigned"]);
}

#[test]
fn explore_reads_a_span_ending_today_until_now_so_only_past_dates_can_match() {
    use chrono::{TimeZone, Utc};
    let now = Utc.with_ymd_and_hms(2026, 11, 28, 16, 48, 0).unwrap();
    let yesterday = crate::analytics::Span::Yesterday;
    let range = crate::analytics::runs::live::range(yesterday, now).ok();
    assert!(Origin::of(Metric::Deduced, yesterday, now, range).same_bounds);
    let today = crate::analytics::Span::Today;
    let range = crate::analytics::runs::live::range(today, now).ok();
    assert!(range.is_some());
    assert!(!Origin::of(Metric::Deduced, today, now, range).same_bounds);
    assert!(!Origin::of(Metric::Deduced, yesterday, now, None).same_bounds);
}

#[test]
fn applying_or_entering_with_the_same_filters_drops_a_first_page_asked_before() {
    let mut live = Live::<u8>::default();
    live.window_mut(1).apply(alfonso("ada"));
    live.sync(vec![(1, shown(DAY))], LINK);
    let late = live.reads();
    assert_eq!(late.len(), 1);
    let visit = |live: &Live<u8>| live.window(&1).unwrap().listing().unwrap().visit_number();
    let before = visit(&live);
    // The same filters applied again are a new visit of their own.
    assert!(live.window_mut(1).apply(alfonso("ada")));
    assert_ne!(visit(&live), before);
    for (window, read) in late {
        let Read::Page(ticket, request) = read else {
            panic!("a first page")
        };
        let reply = ListPage::decode(&page(vec![row(0, "ada", "w1")]), &request.query);
        assert!(!live.apply_page(&window, ticket, reply), "an older page");
    }
    let listing = live.window(&1).unwrap().listing().unwrap();
    assert!(listing.is_empty() && listing.totals().is_none());
    let asked = answer_all(&mut live, &page(vec![row(1, "ada", "w1")]));
    assert_eq!(asked, [(1, alfonso("ada"), false, DAY)]);

    // So is an entry with the filters the window already has: a recheck on
    // its way when it came is not taken.
    live.notice();
    let late = live.reads();
    assert_eq!(late.len(), 1);
    let same = transfer::from_tab(&[(Grouping::Alfonso, Some("ada".to_string()))]);
    assert!(live.window_mut(1).enter(same, None));
    for (window, read) in late {
        let Read::Page(ticket, request) = read else {
            panic!("a recheck of the first page")
        };
        let reply = ListPage::decode(&page(vec![row(2, "ada", "w1")]), &request.query);
        assert!(!live.apply_page(&window, ticket, reply), "an older recheck");
    }
    assert_eq!(
        live.reads().len(),
        1,
        "the new visit reads its own first page"
    );
}

#[test]
fn removing_a_chip_drops_only_a_choice_still_applied() {
    use crate::analytics::runs::filters::Pick;
    use crate::wire::runs::v2::Status;
    let mut filter = Filter::default();
    filters::toggle(&mut filter, &Pick::Status(Status::Running));
    assert!(filters::remove(&mut filter, &Pick::Status(Status::Running)));
    assert!(filter.status.is_empty());
    // Pressed again after the choice went, it never chooses it again.
    assert!(!filters::remove(
        &mut filter,
        &Pick::Status(Status::Running)
    ));
    assert!(filter.status.is_empty());
    // Completed's chip drops its four; one of the four isn't a chip of its
    // own while all four show as Completed.
    filters::toggle(&mut filter, &Pick::Completed);
    assert!(!filters::remove(&mut filter, &Pick::Status(Status::Failed)));
    assert_eq!(filter.status.len(), 4);
    assert!(filters::remove(&mut filter, &Pick::Completed));
    assert!(filter.status.is_empty());
}

#[test]
fn the_registry_already_read_names_projects_and_workspaces_by_exact_id() {
    let listing: crate::wire::projects::Listing = serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": "w1", "name": "Bakehouse"},
            {"workspaceId": null, "name": "Unsaved"}
        ],
        "projects": [{"projectId": "p1", "name": "Alfonso Desktop", "workspaceId": "w1"}]
    }))
    .unwrap();
    let registry = Registry::of(Some(&listing));
    assert_eq!(
        registry.workspaces.into_iter().collect::<Vec<_>>(),
        [("w1".to_string(), "Bakehouse".to_string())]
    );
    assert_eq!(
        registry.projects.into_iter().collect::<Vec<_>>(),
        [("p1".to_string(), "Alfonso Desktop".to_string())]
    );
    assert_eq!(Registry::of(None), Registry::default(), "nothing is read");
}

#[test]
fn the_buttons_count_and_the_chips_show_completed_as_one_choice() {
    let mut filter = Filter::default();
    filters::toggle(&mut filter, &filters::Pick::Completed);
    filters::toggle(
        &mut filter,
        &filters::Pick::Status(crate::wire::runs::v2::Status::Unknown),
    );
    filters::toggle(&mut filter, &filters::Pick::Alfonso(None));
    assert_eq!(
        filters::applied(&filter),
        [
            filters::Pick::Alfonso(None),
            filters::Pick::Completed,
            filters::Pick::Status(crate::wire::runs::v2::Status::Unknown),
        ]
    );
    assert_eq!(filters::count(&filter, Group::Status), 2);
    assert_eq!(filters::count(&filter, Group::Alfonso), 1);
    assert_eq!(filters::count(&filter, Group::Runner), 0);
    // Three of the four ended statuses are three choices.
    filters::toggle(
        &mut filter,
        &filters::Pick::Status(crate::wire::runs::v2::Status::Stopped),
    );
    assert_eq!(filters::count(&filter, Group::Status), 4);
}
