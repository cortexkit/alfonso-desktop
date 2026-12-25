//! The cost and deduced cost cells, the totals' note and the non-run lines.

use super::*;
use crate::analytics::runs::cost::{
    self, Contradiction, Cost, DeducedCell, KNOWN_COST, NOT_IN_USD_ESTIMATE, Pricing,
    SOME_UNAVAILABLE,
};
use crate::analytics::runs::groups::{self, RUNS_ONLY};
use crate::model::money;
use crate::wire::runs::v2::{RunnerChoice, RunnerKind, Status};

/// The words of a cell's lines.
fn words(cost: &Cost) -> Vec<String> {
    cost.lines().into_iter().map(|line| line.words).collect()
}

/// An execution's cost over `part` with nothing recorded outside it.
fn over(part: &Figures, pricing: Option<Pricing>) -> Cost {
    cost::figure(false, Some(part), part, pricing)
}

fn pricing(pending: u64, unpriced: u64) -> Option<Pricing> {
    Some(Pricing { pending, unpriced })
}

#[test]
fn an_execution_without_calls_reads_no_calls_yet_and_one_with_calls_elsewhere_no_calls_in_range() {
    let empty = figures(0, 0, vec![]);
    let charged_elsewhere = figures(3, 0, vec![amount("USD", 40_000_000)]);
    let fee = usd_deduced(70_000_000, 0);

    let none = cost::figure(true, Some(&empty), &empty, None);
    assert_eq!(none, Cost::NoCallsYet);
    assert_eq!(words(&none), ["No calls yet"]);
    assert_eq!(cost::deduced(&none, Some(&fee)).words, "\u{2014}");
    // The flag holds over the whole run as well as the range, and with no
    // range at all, when nothing was charged.
    let zero = figures(3, 0, vec![amount("USD", 0)]);
    assert_eq!(
        cost::figure(true, Some(&zero), &zero, None),
        Cost::NoCallsYet
    );
    assert_eq!(cost::figure(true, None, &empty, None), Cost::NoCallsYet);
    // A charge beside the flag is shown, as a known part of a figure that
    // contradicts itself, still with no deduced cost.
    let flagged = cost::figure(true, Some(&charged_elsewhere), &charged_elsewhere, None);
    assert_eq!(words(&flagged), ["$0.04"]);
    assert_eq!(flagged.beneath(), Some(KNOWN_COST));
    assert!(flagged.incomplete());
    assert_eq!(cost::deduced(&flagged, Some(&fee)).words, "\u{2014}");

    let outside = cost::figure(false, Some(&empty), &charged_elsewhere, None);
    assert_eq!(words(&outside), ["No calls in range"]);
    assert_eq!(cost::deduced(&outside, Some(&fee)).words, "\u{2014}");

    // No calls anywhere and no flag is nothing to say, not a zero.
    assert_eq!(
        words(&cost::figure(false, Some(&empty), &empty, None)),
        ["\u{2014}"]
    );
    // A range the service didn't give is not the whole run's figures.
    assert_eq!(
        cost::figure(false, None, &charged_elsewhere, None),
        Cost::Unavailable
    );
}

#[test]
fn a_charge_cannot_disappear_behind_a_contradictory_no_calls_label() {
    let part = figures(0, 0, vec![amount("USD", 40_000_000)]);
    let whole = figures(2, 0, vec![amount("USD", 200_000_000)]);
    for (no_calls, all) in [(true, &part), (false, &whole)] {
        let cost = cost::figure(no_calls, Some(&part), all, None);
        assert_eq!(words(&cost), ["$0.04"]);
        assert_eq!(cost.beneath(), Some(KNOWN_COST));
        assert!(cost.incomplete());
        assert_eq!(
            cost::deduced(&cost, Some(&usd_deduced(123, 0))).words,
            cost::DASH
        );
    }
    // Every amount of the cell's own part stays, in the service's order.
    let part = figures(0, 0, vec![amount("EUR", 0), amount("USD", 40_000_000)]);
    let whole = figures(2, 0, vec![amount("USD", 200_000_000)]);
    let cost = cost::figure(false, Some(&part), &whole, None);
    assert_eq!(
        cost,
        Cost::Charged {
            amounts: vec![amount("EUR", 0), amount("USD", 40_000_000)],
            known_only: true,
            contradiction: Some(Contradiction::NoCalls),
        }
    );
}

#[test]
fn a_plans_whole_cover_reads_plan_unless_money_or_pricing_gaps_say_otherwise() {
    assert_eq!(over(&figures(2, 2, vec![]), None), Cost::Plan);
    // A recorded zero doesn't contradict the cover.
    assert_eq!(
        over(&figures(2, 2, vec![amount("USD", 0)]), pricing(0, 0)),
        Cost::Plan
    );
    // A measurement still waiting for its price: the cover isn't known yet.
    let waiting = over(&figures(2, 2, vec![amount("USD", 0)]), pricing(1, 0));
    assert_eq!(words(&waiting), ["$0.00"]);
    assert_eq!(waiting.beneath(), Some(KNOWN_COST));
    assert!(!waiting.incomplete());
    assert_eq!(over(&figures(2, 2, vec![]), pricing(1, 0)), Cost::Pricing);
}

#[test]
fn a_charge_on_a_wholly_covered_execution_is_kept_and_marked_incomplete() {
    let contradicted = over(&figures(2, 2, vec![amount("USD", 250_000_000)]), None);
    assert_eq!(words(&contradicted), ["$0.25"]);
    assert_eq!(contradicted.beneath(), Some(KNOWN_COST));
    assert!(contradicted.incomplete());
    assert_eq!(contradicted.spoken(), "$0.25, Known cost");
}

#[test]
fn money_shows_every_amount_and_says_known_cost_only_with_supplied_gaps() {
    // A recorded zero with no plan cover is a cost of zero.
    let zero = over(&figures(2, 0, vec![amount("USD", 0)]), None);
    assert_eq!((words(&zero), zero.beneath()), (vec!["$0.00".into()], None));
    // A zero beside a plan's partial cover is still shown.
    let partly = over(&figures(3, 1, vec![amount("USD", 0)]), pricing(0, 0));
    assert_eq!(
        (words(&partly), partly.beneath()),
        (vec!["$0.00".into()], None)
    );
    // Pending or unpriced measurements leave the money a known part.
    for gaps in [pricing(2, 0), pricing(0, 1), pricing(4, 3)] {
        let known = over(&figures(3, 1, vec![amount("USD", 120_000_000)]), gaps);
        assert_eq!(words(&known), ["$0.12"]);
        assert_eq!(known.beneath(), Some(KNOWN_COST), "{gaps:?}");
        assert!(!known.incomplete());
    }
}

#[test]
fn without_money_unpriced_comes_before_pricing_before_partly_covered() {
    let none = || figures(3, 1, vec![]);
    // Mixed pending and unpriced measurements: some have no price at all.
    assert_eq!(words(&over(&none(), pricing(2, 1))), ["Unpriced"]);
    assert_eq!(words(&over(&none(), pricing(2, 0))), ["Pricing\u{2026}"]);
    assert_eq!(words(&over(&none(), pricing(0, 0))), ["Partly covered"]);
    assert_eq!(words(&over(&none(), None)), ["Partly covered"]);
    assert_eq!(words(&over(&figures(3, 0, vec![]), None)), ["\u{2014}"]);
}

#[test]
fn list_value_never_feeds_the_cost_words() {
    let mut unvalued = figures(3, 0, vec![]);
    unvalued.list_value.unvalued.measurements = 9;
    unvalued.list_value.not_yet_valued_hours = 4;
    unvalued.list_value.nanos = 5_000_000_000;
    assert_eq!(over(&unvalued, None), Cost::Unavailable);
    assert_eq!(cost::deduced(&Cost::Unavailable, None).words, "\u{2014}");
}

#[test]
fn each_currency_keeps_its_own_line_and_only_dollars_go_unnoted() {
    let mixed = over(
        &figures(
            2,
            0,
            vec![amount("EUR", 75_000_000), amount("USD", 125_000_000)],
        ),
        None,
    );
    let lines = mixed.lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].words, money("EUR", 75_000_000));
    assert_eq!(lines[0].note, Some(NOT_IN_USD_ESTIMATE));
    assert_eq!(lines[1].words, money("USD", 125_000_000));
    assert_eq!(lines[1].note, None);
    assert_eq!(
        mixed.spoken(),
        format!(
            "{}. {NOT_IN_USD_ESTIMATE}, {}",
            money("EUR", 75_000_000),
            money("USD", 125_000_000)
        )
    );
}

#[test]
fn a_deduced_cost_is_approximate_with_its_pending_days_beneath() {
    let charged = Cost::Plan;
    assert_eq!(
        cost::deduced(&charged, None),
        DeducedCell {
            words: "\u{2014}".into(),
            beneath: None
        }
    );
    assert_eq!(
        cost::deduced(&charged, Some(&usd_deduced(620_000_000, 0))),
        DeducedCell {
            words: "\u{2248} $0.62".into(),
            beneath: None
        }
    );
    let one = cost::deduced(&charged, Some(&usd_deduced(620_000_000, 1)));
    assert_eq!(one.beneath.as_deref(), Some("1 day pending"));
    assert_eq!(one.spoken(), "about $0.62, 1 day pending");
    let three = cost::deduced(&charged, Some(&usd_deduced(0, 3)));
    assert_eq!(
        (three.words.as_str(), three.beneath.as_deref()),
        ("\u{2248} $0.00", Some("3 days pending"))
    );
}

#[test]
fn the_recorded_two_call_worker_is_partly_covered_listed_and_pricing_in_full() {
    let page = list(sample!("list-with-unmanaged"));
    let mason = &page.rows[1];
    assert_eq!(mason.attribution.workload.as_deref(), Some("mason"));
    let listed = cost::figure(mason.no_calls, mason.range.as_ref(), &mason.whole, None);
    assert_eq!(words(&listed), ["Partly covered"]);

    let full = detail(sample!("detail-whole"), mason);
    assert!(full.next.is_none());
    let both = cost::item_pricing(&full.items, true);
    assert_eq!(
        both,
        Some(Pricing {
            pending: 1,
            unpriced: 0
        })
    );
    let whole = cost::figure(
        full.row.no_calls,
        Some(&full.row.whole),
        &full.row.whole,
        both,
    );
    assert_eq!(words(&whole), ["Pricing\u{2026}"]);
    // Until every item is loaded the items say nothing about the whole run.
    let first = cost::item_pricing(&full.items[..1], false);
    assert_eq!(first, None);
    let early = cost::figure(
        full.row.no_calls,
        Some(&full.row.whole),
        &full.row.whole,
        first,
    );
    assert_eq!(words(&early), ["Partly covered"]);

    // The period's one call has no counts of its own: the items never
    // speak for a range.
    let ranged = Detail::decode(
        sample!("detail-range"),
        &mason.key,
        Some(Range {
            from_ms: 0,
            to_ms: 110,
        }),
    )
    .unwrap();
    let range = ranged.row.range.as_ref().unwrap();
    assert_eq!((range.calls, range.covered_by_plan_calls), (1, 0));
    assert_eq!(
        words(&cost::figure(false, Some(range), &ranged.row.whole, None)),
        ["\u{2014}"]
    );
}

#[test]
fn recorded_rows_with_no_calls_say_so_with_no_deduced_cost() {
    let page = list(sample!("list-first-page"));
    for row in &page.rows {
        assert!(row.no_calls);
        let cell = cost::figure(row.no_calls, row.range.as_ref(), &row.whole, None);
        assert_eq!(words(&cell), ["No calls yet"]);
        assert_eq!(
            cost::deduced(&cell, row.whole.deduced.as_ref()).words,
            "\u{2014}"
        );
    }
}

#[test]
fn the_recorded_totals_with_partial_cover_and_pending_prices_read_pricing() {
    let page = list(sample!("list-runner-filter"));
    let served = &page.totals;
    assert_eq!(
        (served.covered_by_plan_calls, served.pending_measurements),
        (1, 2)
    );
    assert_eq!(words(&cost::totals(served)), ["Pricing\u{2026}"]);
    assert_eq!(
        cost::totals_note(served),
        [
            "2 measurements awaiting prices",
            "Deduced cost covers 0 of 3 calls"
        ]
    );
}

#[test]
fn totals_follow_the_same_rules_against_the_coverage_count() {
    let with = |edit: &dyn Fn(&mut Totals)| {
        let mut served = totals();
        served.deduced_coverage = Some(DeducedCoverage {
            calls: 4,
            valued_calls: 4,
        });
        edit(&mut served);
        served
    };
    // All covered, a recorded zero: Plan, and nothing left out.
    let covered = with(&|t| {
        t.covered_by_plan_calls = 4;
        t.cost = vec![amount("USD", 0)];
    });
    assert_eq!(cost::totals(&covered), Cost::Plan);
    assert!(cost::totals_note(&covered).is_empty());
    // Partly covered with a recorded zero: the zero shows.
    let partly = with(&|t| {
        t.covered_by_plan_calls = 2;
        t.cost = vec![amount("USD", 0)];
    });
    assert_eq!(words(&cost::totals(&partly)), ["$0.00"]);
    // A positive charge against the whole cover: kept, known only, incomplete.
    let contradicted = with(&|t| {
        t.covered_by_plan_calls = 4;
        t.cost = vec![amount("USD", 90_000_000)];
    });
    let cell = cost::totals(&contradicted);
    assert_eq!(
        (words(&cell), cell.beneath()),
        (vec!["$0.09".into()], Some(KNOWN_COST))
    );
    assert!(cell.incomplete());
    // An empty total implies no plan, cost or fee.
    assert_eq!(cost::totals(&totals()), Cost::Unavailable);
    assert!(cost::totals_note(&totals()).is_empty());
}

#[test]
fn the_totals_note_counts_what_is_missing_in_order_and_in_the_singular_for_one() {
    let mut served = totals();
    served.pending_measurements = 1;
    served.unpriced_measurements = 1;
    served.deduced_coverage = Some(DeducedCoverage {
        calls: 1,
        valued_calls: 0,
    });
    assert_eq!(
        cost::totals_note(&served),
        [
            "1 measurement awaiting prices",
            "1 unpriced measurement",
            "Deduced cost covers 0 of 1 call"
        ]
    );
    served.pending_measurements = 2_071;
    served.unpriced_measurements = 0;
    served.deduced_coverage = Some(DeducedCoverage {
        calls: 5_000,
        valued_calls: 4_999,
    });
    assert_eq!(
        cost::totals_note(&served),
        [
            "2,071 measurements awaiting prices",
            "Deduced cost covers 4,999 of 5,000 calls"
        ]
    );
    assert_eq!(cost::NOTE_SEPARATOR, " \u{b7} ");
}

#[test]
fn a_missing_coverage_is_never_complete_and_never_measures_a_plans_cover() {
    let mut served = totals();
    served.deduced_coverage = None;
    served.covered_by_plan_calls = 2;
    assert_eq!(cost::totals_note(&served), [SOME_UNAVAILABLE]);
    // Without a call count neither Plan nor Partly covered can be said.
    assert_eq!(cost::totals(&served), Cost::Unavailable);
    served.pending_measurements = 3;
    assert_eq!(
        cost::totals_note(&served),
        ["3 measurements awaiting prices", SOME_UNAVAILABLE]
    );
}

#[test]
fn calls_outside_runs_show_only_their_own_money_and_names() {
    let page = list(sample!("list-with-unmanaged"));
    let lines = groups::non_run(&page.totals, &Filter::default());
    let earlier = lines.earlier.unwrap();
    let [outside] = earlier.as_slice() else {
        panic!("one reason");
    };
    assert_eq!(outside.label, "Calls outside a run");
    assert_eq!(outside.calls.as_deref(), Some("1 call"));
    // Input alone is no cache share.
    assert_eq!(outside.cache, "\u{2014}");
    assert_eq!(outside.cost, Cost::Unavailable);
    assert_eq!(outside.deduced.words, "\u{2014}");
    let unmanaged = lines.unmanaged.unwrap();
    assert_eq!(unmanaged[0].label, "Codex");
    assert!(lines.unallocated.is_none());

    // Money on a group has no counts to call it a known part.
    let mut group = page.totals.earlier_calls.clone().unwrap().remove(0).figures;
    group.cost = vec![amount("USD", 30_000_000)];
    let cell = cost::group(&group);
    assert_eq!((words(&cell), cell.beneath()), (vec!["$0.03".into()], None));
}

#[test]
fn missing_and_empty_groups_differ_and_runner_or_status_filters_hide_them() {
    let mut served = totals();
    let lines = groups::non_run(&served, &Filter::default());
    assert_eq!((lines.earlier, lines.unmanaged), (None, None));
    served.earlier_calls = Some(Vec::new());
    served.unmanaged = Some(Vec::new());
    let lines = groups::non_run(&served, &Filter::default());
    assert_eq!(lines.earlier, Some(Vec::new()));
    assert_eq!(lines.unmanaged, Some(Vec::new()));

    let page = list(sample!("list-with-unmanaged"));
    for filter in [
        Filter {
            runner: vec![RunnerChoice {
                runner: RunnerKind::Broca,
                harness: None,
            }],
            ..Filter::default()
        },
        Filter {
            status: vec![Status::Running],
            ..Filter::default()
        },
    ] {
        assert!(groups::runs_only(&filter));
        let lines = groups::non_run(&page.totals, &filter);
        assert_eq!((lines.earlier, lines.unmanaged), (None, None));
    }
    assert!(!groups::runs_only(&Filter::default()));
    assert_eq!(RUNS_ONLY, "Runner and Status filters show runs only.");
}

#[test]
fn unallocated_plan_fees_have_a_line_for_any_served_amount_zero_included() {
    let mut served = totals();
    assert!(
        groups::non_run(&served, &Filter::default())
            .unallocated
            .is_none()
    );
    served.unspread_fees = Some(amount("USD", 0));
    let fee = groups::non_run(&served, &Filter::default())
        .unallocated
        .unwrap();
    assert_eq!(fee.label, "Unallocated plan fees");
    assert_eq!((fee.calls, fee.cache.as_str()), (None, "\u{2014}"));
    assert_eq!(words(&fee.cost), ["\u{2014}"]);
    assert_eq!(fee.deduced.words, "\u{2248} $0.00");
    // The fee line stays under a Runner filter: only the first two groups go.
    let runner = Filter {
        runner: vec![RunnerChoice {
            runner: RunnerKind::Thalamus,
            harness: None,
        }],
        ..Filter::default()
    };
    assert!(groups::non_run(&served, &runner).unallocated.is_some());
}

#[test]
fn the_money_recording_keeps_both_currencies_and_its_fees_as_served() {
    let page = list(recording!("list-money"));
    let served = &page.totals;
    let total = cost::totals(served);
    assert_eq!(
        total,
        Cost::Charged {
            amounts: vec![amount("EUR", 75_000_000), amount("USD", 375_000_000)],
            known_only: false,
            contradiction: None,
        }
    );
    let lines = total.lines();
    assert_eq!(
        (lines[0].words.clone(), lines[0].note),
        (money("EUR", 75_000_000), Some(NOT_IN_USD_ESTIMATE))
    );
    assert_eq!(
        (lines[1].words.clone(), lines[1].note),
        (money("USD", 375_000_000), None)
    );
    // The served deduced total and the fee no call carried are each shown
    // as served: neither is added to nor taken from the other.
    assert_eq!(served.deduced.as_ref().unwrap().nanos, 6_826_612_903);
    assert_eq!(
        cost::deduced(&total, served.deduced.as_ref()).words,
        format!("\u{2248} {}", money("USD", 6_826_612_903))
    );
    let fee = groups::non_run(served, &Filter::default())
        .unallocated
        .unwrap();
    assert_eq!(
        fee.deduced.words,
        format!("\u{2248} {}", money("USD", 6_451_612_903))
    );
    assert!(cost::totals_note(served).is_empty());

    let [run, job] = &page.rows[..] else {
        panic!("a run and a job");
    };
    let run_cost = cost::figure(run.no_calls, run.range.as_ref(), &run.whole, None);
    assert_eq!(
        words(&run_cost),
        [money("EUR", 75_000_000), money("USD", 125_000_000)]
    );
    // One of two calls covered and a dollar charge: the charge, no more.
    let job_cost = cost::figure(job.no_calls, job.range.as_ref(), &job.whole, None);
    assert_eq!(
        (words(&job_cost), job_cost.beneath()),
        (vec!["$0.25".into()], None)
    );
    let range = job.range.as_ref().unwrap();
    assert_eq!(
        cost::deduced(&job_cost, range.deduced.as_ref()).words,
        format!("\u{2248} {}", money("USD", 6_701_612_903))
    );
    // The fee share is part of that deduced cost and shown on its own.
    assert_eq!(
        cost::fee(range.fee_share.as_ref().unwrap()).words,
        format!("\u{2248} {}", money("USD", 6_451_612_903))
    );
}
