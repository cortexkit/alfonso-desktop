//! Explore's choices carried into Runs, and when the totals can be called
//! Explore's.

use super::*;
use crate::analytics::runs::transfer::{self, Blocked, DIFFER_NOTE, Origin, Transfer};
use crate::analytics::spend::{Key, Metric};
use crate::wire::analytics::report::Grouping::{self, *};
use crate::wire::runs::v2::{RunnerChoice, RunnerKind, Status, Work};

fn named(value: &str) -> Key {
    Key::Named(value.into())
}

fn drill(grouping: Grouping, value: Option<&str>) -> (Grouping, Option<String>) {
    (grouping, value.map(Into::into))
}

fn blocked(result: Result<Transfer, Blocked>) -> String {
    result.unwrap_err().words()
}

#[test]
fn the_tab_carries_committed_steps_with_unmanaged_usage_off() {
    let entry = transfer::from_tab(&[
        drill(Workspace, Some("ck")),
        drill(Alfonso, None),
        drill(Workload, Some("mason")),
        drill(ProjectId, Some("desk")),
    ])
    .unwrap();
    assert_eq!(
        entry,
        Transfer {
            filter: Filter {
                workspace: vec![Some("ck".into())],
                alfonso: vec![None],
                project_id: vec![Some("desk".into())],
                work: vec![Work {
                    workload: "mason".into(),
                    task: None
                }],
                ..Filter::default()
            },
            include_unmanaged: false,
        }
    );
    // No steps replace earlier filters with none.
    assert_eq!(
        transfer::from_tab(&[]).unwrap(),
        Transfer {
            filter: Filter::default(),
            include_unmanaged: false
        }
    );
}

#[test]
fn show_runs_adds_the_targets_steps_and_includes_unmanaged_usage_unless_a_runner_is_chosen() {
    let all = transfer::show_runs(&[], &[]).unwrap();
    assert_eq!(
        (all.filter, all.include_unmanaged),
        (Filter::default(), true)
    );

    let cell = transfer::show_runs(
        &[drill(Alfonso, Some("clio"))],
        &[(Workload, named("mason")), (Workspace, Key::Unknown)],
    )
    .unwrap();
    assert_eq!(cell.filter.alfonso, [Some("clio".to_string())]);
    assert_eq!(cell.filter.workspace, [None]);
    assert!(cell.include_unmanaged);

    let runner = transfer::show_runs(&[], &[(Runner, named("broca"))]).unwrap();
    assert_eq!(
        runner.filter.runner,
        [RunnerChoice {
            runner: RunnerKind::Broca,
            harness: None
        }]
    );
    assert!(!runner.include_unmanaged);
}

#[test]
fn a_program_needs_its_runner_anywhere_in_the_choices() {
    let pi = RunnerChoice {
        runner: RunnerKind::Thalamus,
        harness: Some("pi".into()),
    };
    // The axis order doesn't matter.
    for steps in [
        [(Harness, named("pi")), (Runner, named("thalamus"))],
        [(Runner, named("thalamus")), (Harness, named("pi"))],
    ] {
        let entry = transfer::show_runs(&[], &steps).unwrap();
        assert_eq!(entry.filter.runner, std::slice::from_ref(&pi));
    }
    let drilled = transfer::show_runs(
        &[drill(Runner, Some("thalamus"))],
        &[(Harness, named("pi"))],
    );
    assert_eq!(drilled.unwrap().filter.runner, [pi]);

    assert_eq!(
        blocked(transfer::show_runs(&[], &[(Harness, named("pi"))])),
        "Runs can\u{2019}t use this filter: Program."
    );
    // With an unsupported runner the program comes first, so it is named.
    assert_eq!(
        blocked(transfer::show_runs(
            &[],
            &[(Harness, named("pi")), (Runner, named("colliculus"))]
        )),
        "Runs can\u{2019}t use this filter: Program."
    );
    assert_eq!(
        blocked(transfer::show_runs(
            &[],
            &[(Runner, named("colliculus")), (Harness, named("pi"))]
        )),
        "Runs can\u{2019}t use this filter: Runner."
    );
    assert_eq!(
        blocked(transfer::show_runs(
            &[],
            &[(Harness, Key::Unknown), (Runner, named("thalamus"))]
        )),
        "Runs can\u{2019}t use this filter: Program."
    );
}

#[test]
fn unsupported_or_unnamed_choices_block_the_transfer_by_name() {
    let one = |step: (Grouping, Key)| blocked(transfer::show_runs(&[], &[step]));
    assert_eq!(
        one((Runner, Key::Unknown)),
        "Runs can\u{2019}t use this filter: Runner."
    );
    assert_eq!(
        one((Workload, Key::Unknown)),
        "Runs can\u{2019}t use this filter: Workload."
    );
    assert_eq!(
        one((Workload, named(""))),
        "Runs can\u{2019}t use this filter: Workload."
    );
    assert_eq!(
        one((Project, named("/work/desk"))),
        "Runs can\u{2019}t use this filter: Project folder."
    );
    assert_eq!(
        one((Model, named("gpt-5"))),
        "Runs can\u{2019}t use this filter: Model."
    );
    assert_eq!(
        one((ParentAlfonso, named("head"))),
        "Runs can\u{2019}t use this filter: Delegating Fonso."
    );
    assert_eq!(
        one((WorkClass, named("flow"))),
        "Runs can\u{2019}t use this filter: Kind of work."
    );
    assert_eq!(
        one((Producer, named("broca"))),
        "Runs can\u{2019}t use this filter: Recorded by."
    );
    // Explore's Other stands for many values.
    assert_eq!(
        one((Alfonso, Key::Other)),
        "Runs can\u{2019}t use this filter: Fonso."
    );
    // The tab is checked the same way.
    assert_eq!(
        blocked(transfer::from_tab(&[drill(Workload, None)])),
        "Runs can\u{2019}t use this filter: Workload."
    );
}

#[test]
fn the_first_choice_in_order_names_the_block_drills_then_row_then_column() {
    assert_eq!(
        transfer::show_runs(&[drill(Model, Some("m"))], &[(Provider, named("p"))]),
        Err(Blocked { dimension: Model })
    );
    assert_eq!(
        transfer::show_runs(
            &[drill(Alfonso, Some("a"))],
            &[(Provider, named("p")), (Project, named("/f"))]
        ),
        Err(Blocked {
            dimension: Provider
        })
    );
    assert_eq!(
        transfer::show_runs(&[], &[(Alfonso, named("a")), (Project, named("/f"))]),
        Err(Blocked { dimension: Project })
    );
}

#[test]
fn a_dimension_chosen_twice_must_agree() {
    let agreed = transfer::show_runs(&[drill(Alfonso, Some("a"))], &[(Alfonso, named("a"))]);
    assert_eq!(agreed.unwrap().filter.alfonso, [Some("a".to_string())]);
    assert_eq!(
        transfer::show_runs(&[drill(Alfonso, Some("a"))], &[(Alfonso, named("b"))]),
        Err(Blocked { dimension: Alfonso })
    );
    assert_eq!(
        transfer::show_runs(&[drill(Alfonso, Some("a"))], &[(Alfonso, Key::Unknown)]),
        Err(Blocked { dimension: Alfonso })
    );
    assert_eq!(
        transfer::show_runs(
            &[drill(Runner, Some("broca"))],
            &[(Runner, named("thalamus"))]
        ),
        Err(Blocked { dimension: Runner })
    );
}

/// Totals that can match: dollars only, every call valued, nothing
/// pending, no fee left unspread, nothing skipped.
fn complete() -> Totals {
    Totals {
        cost: vec![amount("USD", 1_470_000_000)],
        deduced: Some(usd_deduced(1_990_000_000, 0)),
        deduced_coverage: Some(DeducedCoverage {
            calls: 8,
            valued_calls: 8,
        }),
        ..totals()
    }
}

fn origin(metric: Metric) -> Option<Origin> {
    Some(Origin {
        metric,
        same_bounds: true,
    })
}

fn unfiltered_note(origin: Option<Origin>, totals: &Totals) -> Option<&'static str> {
    transfer::note(origin, &Filter::default(), true, Some(totals), 0)
}

#[test]
fn a_contradictory_plan_total_is_not_a_complete_explore_match() {
    let served = Totals {
        covered_by_plan_calls: 8,
        ..complete()
    };
    assert!(crate::analytics::runs::cost::totals(&served).incomplete());
    assert_eq!(
        unfiltered_note(origin(Metric::Paid), &served),
        Some(DIFFER_NOTE)
    );
}

#[test]
fn a_matched_unfiltered_show_runs_has_no_note_and_ordinary_browsing_never_has_one() {
    let served = complete();
    for metric in [Metric::Deduced, Metric::Paid] {
        assert_eq!(unfiltered_note(origin(metric), &served), None, "{metric:?}");
    }
    assert_eq!(unfiltered_note(None, &totals()), None);
    // Before the totals arrive nothing is shown to match.
    assert_eq!(
        transfer::note(origin(Metric::Paid), &Filter::default(), true, None, 0),
        Some(DIFFER_NOTE)
    );
}

#[test]
fn any_filter_left_out_usage_other_dates_or_skipped_rows_keep_the_note() {
    let served = complete();
    let runner = transfer::show_runs(&[], &[(Runner, named("thalamus"))]).unwrap();
    assert_eq!(
        transfer::note(
            origin(Metric::Deduced),
            &runner.filter,
            runner.include_unmanaged,
            Some(&served),
            0
        ),
        Some(DIFFER_NOTE)
    );
    // A call's own attribution can differ from its execution's.
    let alfonso = transfer::show_runs(&[drill(Alfonso, Some("a"))], &[]).unwrap();
    assert!(alfonso.include_unmanaged);
    assert_eq!(
        transfer::note(
            origin(Metric::Paid),
            &alfonso.filter,
            true,
            Some(&served),
            0
        ),
        Some(DIFFER_NOTE)
    );
    let status = Filter {
        status: vec![Status::Running],
        ..Filter::default()
    };
    assert_eq!(
        transfer::note(origin(Metric::Paid), &status, true, Some(&served), 0),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        transfer::note(
            origin(Metric::Paid),
            &Filter::default(),
            false,
            Some(&served),
            0
        ),
        Some(DIFFER_NOTE)
    );
    let other_dates = Some(Origin {
        metric: Metric::Paid,
        same_bounds: false,
    });
    assert_eq!(unfiltered_note(other_dates, &served), Some(DIFFER_NOTE));
    assert_eq!(
        transfer::note(
            origin(Metric::Paid),
            &Filter::default(),
            true,
            Some(&served),
            1
        ),
        Some(DIFFER_NOTE)
    );
    let skipped_group = Totals {
        skipped: 1,
        ..complete()
    };
    assert_eq!(
        unfiltered_note(origin(Metric::Paid), &skipped_group),
        Some(DIFFER_NOTE)
    );
}

#[test]
fn only_a_complete_figure_runs_carries_can_match() {
    let note = |metric, edit: &dyn Fn(&mut Totals)| {
        let mut served = complete();
        edit(&mut served);
        unfiltered_note(origin(metric), &served)
    };
    for metric in [
        Metric::ListValue,
        Metric::Saved,
        Metric::Tokens,
        Metric::Calls,
    ] {
        assert_eq!(note(metric, &|_| {}), Some(DIFFER_NOTE), "{metric:?}");
    }
    // Deduced: the dollar amount, every call valued, no fee day open, no
    // charge in another currency, and no unspread fee in the served total.
    assert_eq!(
        note(Metric::Deduced, &|t| t.deduced = None),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        note(Metric::Deduced, &|t| t.deduced = Some(usd_deduced(1, 2))),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        note(Metric::Deduced, &|t| t.deduced_coverage = None),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        note(Metric::Deduced, &|t| {
            t.deduced_coverage = Some(DeducedCoverage {
                calls: 8,
                valued_calls: 7,
            })
        }),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        note(Metric::Deduced, &|t| t.cost.push(amount("EUR", 10))),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        note(Metric::Deduced, &|t| t.unspread_fees =
            Some(amount("USD", 0))),
        Some(DIFFER_NOTE)
    );
    // Paid: a recorded charge, zero included, with nothing awaiting a price.
    assert_eq!(
        note(Metric::Paid, &|t| t.cost = vec![amount("USD", 0)]),
        None
    );
    // A plan covering every call beside a charge contradicts itself; beside
    // a recorded zero it doesn't.
    assert_eq!(
        note(Metric::Deduced, &|t| t.covered_by_plan_calls = 8),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        note(Metric::Paid, &|t| {
            t.covered_by_plan_calls = 8;
            t.cost = vec![amount("USD", 0)];
        }),
        None
    );
    assert_eq!(note(Metric::Paid, &|t| t.cost.clear()), Some(DIFFER_NOTE));
    assert_eq!(
        note(Metric::Paid, &|t| t.pending_measurements = 1),
        Some(DIFFER_NOTE)
    );
    assert_eq!(
        note(Metric::Paid, &|t| t.unpriced_measurements = 1),
        Some(DIFFER_NOTE)
    );
}

#[test]
fn the_money_recording_is_never_called_explores_deduced_cost() {
    let page = list(recording!("list-money"));
    assert!(page.totals.unspread_fees.is_some());
    assert_eq!(
        unfiltered_note(origin(Metric::Deduced), &page.totals),
        Some(DIFFER_NOTE)
    );
}
