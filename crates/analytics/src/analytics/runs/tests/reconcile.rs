//! Runs' totals against a matched Explore example per currency, built
//! here, never from this computer's amounts.
//!
//! Each example names every part of its scope once: the executions' calls
//! in the range, earlier calls by reason and unmanaged usage by program.
//! Charges are proven per currency, and deduced costs apart from them.
//! Spending Tracker's served totals are what Runs shows; the sums here only
//! prove the example's parts are each counted once and that a part with no
//! price is never read as zero.

use serde_json::{Value, json};

use super::*;
use crate::analytics::runs::cost::{self, Cost};
use crate::analytics::runs::groups;
use crate::analytics::runs::transfer::{self, DIFFER_NOTE, Origin};
use crate::analytics::spend::{self, Metric};
use crate::wire::analytics::report::Amounts;

fn money_json(currency: &str, nanos: i64) -> Value {
    json!({"currency": currency, "nanos": nanos})
}

fn usd(nanos: i64) -> Value {
    json!({"currency": "USD", "nanos": nanos, "pending_days": 0})
}

/// A group's or a range's figures, in the shape the service sends.
fn figures_json(calls: u64, covered: u64, cost: Vec<Value>, deduced: Value, fee: Value) -> Value {
    json!({
        "calls": calls,
        "tokens": {"input": calls * 100},
        "cost": cost,
        "list_value": {
            "currency": "USD", "nanos": 0, "not_yet_valued_hours": 0,
            "unvalued": {"measurements": 0, "tokens": 0, "by_reason": {}}
        },
        "deduced": deduced,
        "fee_share": fee,
        "covered_by_plan_calls": covered,
    })
}

/// A Model Runner run whose calls all fall in the range.
fn run(id: &str, figures: Value) -> Value {
    json!({
        "key": {
            "computer": "00000000000000000000000000000001",
            "kind": "run",
            "id": {"runner": "broca", "run_id": id}
        },
        "sort_start_ms": 10,
        "started_at_ms": 10,
        "start_source": "runner",
        "status": "succeeded",
        "runners": [{"runner": "broca", "harness": "broca"}],
        "models": [],
        "range": figures.clone(),
        "whole": figures,
    })
}

fn group(member: (&str, &str), calls: u64, cost: Vec<Value>, deduced: Value) -> Value {
    let mut entry = figures_json(calls, 0, cost, deduced, Value::Null);
    entry[member.0] = member.1.into();
    entry
}

fn page(rows: Vec<Value>, totals: Value) -> ListPage {
    let body = json!({"result": {
        "v": 2, "revision": 1, "rows": rows, "retired": [], "totals": totals
    }});
    list(&serde_json::to_vec(&body).unwrap())
}

/// Every charge of `currency` in the example, each part once: the
/// executions' calls in the range, earlier calls and unmanaged usage.
fn charged(page: &ListPage, currency: &str) -> i64 {
    let of = |cost: &[Money]| -> i64 {
        cost.iter()
            .filter(|amount| amount.currency == currency)
            .map(|amount| amount.nanos)
            .sum()
    };
    let rows = page
        .rows
        .iter()
        .filter_map(|row| row.range.as_ref())
        .map(|range| of(&range.cost));
    let groups = page
        .totals
        .earlier_calls
        .iter()
        .flatten()
        .map(|group| &group.figures)
        .chain(
            page.totals
                .unmanaged
                .iter()
                .flatten()
                .map(|group| &group.figures),
        )
        .map(|figures| of(&figures.cost));
    rows.chain(groups).sum()
}

/// Every deduced dollar amount in the example, each part once. An
/// execution's deduced cost already holds its fee share.
fn deduced_parts(page: &ListPage) -> i64 {
    let rows = page
        .rows
        .iter()
        .filter_map(|row| row.range.as_ref()?.deduced.as_ref());
    let groups = page
        .totals
        .earlier_calls
        .iter()
        .flatten()
        .map(|group| &group.figures)
        .chain(
            page.totals
                .unmanaged
                .iter()
                .flatten()
                .map(|group| &group.figures),
        )
        .filter_map(|figures| figures.deduced.as_ref());
    rows.chain(groups).map(|deduced| deduced.nanos).sum()
}

/// Explore's served total for one currency.
fn explore(currency: &str, total_nanos: i64, calls: u64, deduced: Option<Deduced>) -> Amounts {
    Amounts {
        paid_extras: None,
        currency: Some(currency.into()),
        total_nanos,
        metered_nanos: total_nanos,
        cost_sample_n: calls,
        events_total: calls,
        events_priced: calls,
        events_unpriced: 0,
        zero_measurement_events: 0,
        tokens: no_tokens(),
        units: Vec::new(),
        unknown_quantities: None,
        list_value: Some(list_value()),
        deduced,
        deduced_unspread_nanos: None,
        deduced_non_usd_plans: None,
        deduced_conflict_plans: None,
    }
}

/// Explore's words for its figure.
fn explore_words(total: &Amounts, metric: Metric, currency: &str) -> String {
    let value = spend::figures(total).amount(metric, currency).unwrap();
    spend::figure(metric, value, currency)
}

fn exact(metric: Metric, page: &ListPage) -> bool {
    let origin = Origin {
        metric,
        same_bounds: true,
    };
    transfer::note(
        Some(origin),
        &Filter::default(),
        page.totals
            .unmanaged
            .as_ref()
            .is_some_and(|groups| !groups.is_empty()),
        Some(&page.totals),
        page.skipped,
    )
    .is_none()
}

/// Dollars: two runs, one with a plan's fee share, an earlier call of each
/// reason and one program's unmanaged usage.
fn dollars() -> ListPage {
    page(
        vec![
            run(
                "with-fee",
                figures_json(
                    3,
                    1,
                    vec![money_json("USD", 1_000_000_000)],
                    usd(1_500_000_000),
                    money_json("USD", 500_000_000),
                ),
            ),
            run(
                "metered",
                figures_json(
                    1,
                    0,
                    vec![money_json("USD", 300_000_000)],
                    usd(300_000_000),
                    Value::Null,
                ),
            ),
        ],
        json!({
            "executions": 2, "running": 0, "unknown": 0,
            "pending_measurements": 0, "unpriced_measurements": 0,
            "covered_by_plan_calls": 1,
            "cost": [money_json("USD", 1_470_000_000)],
            "deduced": usd(1_990_000_000),
            "deduced_coverage": {"calls": 8, "valued_calls": 8},
            "earlier_calls": [
                group(("reason", "not_a_run"), 1, vec![money_json("USD", 50_000_000)], usd(50_000_000)),
                group(("reason", "recorded_before_run_data"), 1, vec![money_json("USD", 20_000_000)], usd(20_000_000)),
            ],
            "unmanaged": [
                group(("harness", "codex"), 2, vec![money_json("USD", 100_000_000)], usd(120_000_000)),
            ],
            "unspread_fees": null,
        }),
    )
}

#[test]
fn mixed_dollar_charges_add_up_once_but_are_not_a_cortexkit_only_total() {
    let page = dollars();
    let explored = explore("USD", 1_470_000_000, 8, Some(usd_deduced(1_990_000_000, 0)));
    assert_eq!(charged(&page, "USD"), 1_470_000_000);
    assert_eq!(page.totals.cost, [amount("USD", 1_470_000_000)]);
    assert_eq!(explored.total_nanos, 1_470_000_000);
    // A part counted twice would not match.
    assert_ne!(charged(&page, "USD") + 50_000_000, explored.total_nanos);

    let total = cost::totals(&page.totals);
    let words: Vec<String> = total.lines().into_iter().map(|line| line.words).collect();
    assert_eq!(words, [explore_words(&explored, Metric::Paid, "USD")]);
    assert!(!exact(Metric::Paid, &page));
}

#[test]
fn dollar_deduced_costs_add_up_once_with_fee_shares_inside_them() {
    let page = dollars();
    let explored = explore("USD", 1_470_000_000, 8, Some(usd_deduced(1_990_000_000, 0)));
    assert_eq!(deduced_parts(&page), 1_990_000_000);
    assert_eq!(page.totals.deduced.as_ref().unwrap().nanos, 1_990_000_000);
    // The fee share is already inside its run's deduced cost.
    let fee = page.rows[0]
        .range
        .as_ref()
        .unwrap()
        .fee_share
        .as_ref()
        .unwrap();
    assert_ne!(deduced_parts(&page) + fee.nanos, 1_990_000_000);

    let total = cost::totals(&page.totals);
    assert_eq!(
        cost::deduced(&total, page.totals.deduced.as_ref()).words,
        explore_words(&explored, Metric::Deduced, "USD")
    );
    assert!(!exact(Metric::Deduced, &page));
    // The groups are shown beside the runs, not added to the totals again.
    let lines = groups::non_run(&page.totals, &Filter::default());
    assert_eq!(lines.earlier.unwrap().len(), 2);
    assert_eq!(lines.unmanaged.unwrap().len(), 1);
}

/// Euros: a run, an earlier call and unmanaged usage, all charged in euros,
/// with no dollar estimate.
fn euros() -> ListPage {
    page(
        vec![run(
            "euro",
            figures_json(
                2,
                0,
                vec![money_json("EUR", 200_000_000)],
                Value::Null,
                Value::Null,
            ),
        )],
        json!({
            "executions": 1, "running": 0, "unknown": 0,
            "pending_measurements": 0, "unpriced_measurements": 0,
            "covered_by_plan_calls": 0,
            "cost": [money_json("EUR", 240_000_000)],
            "deduced": null,
            "deduced_coverage": {"calls": 4, "valued_calls": 4},
            "earlier_calls": [
                group(("reason", "recorded_before_run_data"), 1, vec![money_json("EUR", 10_000_000)], Value::Null),
            ],
            "unmanaged": [
                group(("harness", "pi"), 1, vec![money_json("EUR", 30_000_000)], Value::Null),
            ],
            "unspread_fees": null,
        }),
    )
}

#[test]
fn euro_charges_add_up_once_in_euros_and_no_dollar_estimate_is_made() {
    let page = euros();
    let explored = explore("EUR", 240_000_000, 4, None);
    assert_eq!(charged(&page, "EUR"), 240_000_000);
    assert_eq!(charged(&page, "USD"), 0);
    assert_eq!(page.totals.cost, [amount("EUR", 240_000_000)]);
    assert_eq!(explored.total_nanos, 240_000_000);

    let total = cost::totals(&page.totals);
    let lines = total.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].words,
        explore_words(&explored, Metric::Paid, "EUR")
    );
    assert_eq!(lines[0].note, Some(cost::NOT_IN_USD_ESTIMATE));
    assert!(!exact(Metric::Paid, &page));

    // Neither side has a deduced cost: nothing stands in for one.
    assert_eq!(deduced_parts(&page), 0);
    assert_eq!(spend::figures(&explored).deduced_cost, None);
    assert_eq!(
        cost::deduced(&total, page.totals.deduced.as_ref()).words,
        cost::DASH
    );
    assert!(!exact(Metric::Deduced, &page));
}

#[test]
fn a_run_without_a_price_is_not_a_zero_in_the_total() {
    let page = page(
        vec![run(
            "waiting",
            figures_json(2, 0, vec![], Value::Null, Value::Null),
        )],
        json!({
            "executions": 1, "running": 0, "unknown": 0,
            "pending_measurements": 2, "unpriced_measurements": 0,
            "covered_by_plan_calls": 0,
            "cost": [money_json("USD", 70_000_000)],
            "deduced": usd(70_000_000),
            "deduced_coverage": {"calls": 3, "valued_calls": 1},
            "earlier_calls": [
                group(("reason", "not_a_run"), 1, vec![money_json("USD", 70_000_000)], usd(70_000_000)),
            ],
            "unspread_fees": null,
        }),
    );
    // The waiting run adds nothing known, and the total says so.
    assert_eq!(charged(&page, "USD"), 70_000_000);
    let row = &page.rows[0];
    assert_eq!(
        cost::figure(row.no_calls, row.range.as_ref(), &row.whole, None),
        Cost::Unavailable
    );
    let total = cost::totals(&page.totals);
    assert_eq!(total.beneath(), Some(cost::KNOWN_COST));
    assert_eq!(
        cost::totals_note(&page.totals),
        [
            "2 measurements awaiting prices",
            "Deduced cost covers 1 of 3 calls"
        ]
    );
    assert!(!exact(Metric::Paid, &page));
    assert!(!exact(Metric::Deduced, &page));
    assert_eq!(
        transfer::note(
            Some(Origin {
                metric: Metric::Paid,
                same_bounds: true
            }),
            &Filter::default(),
            false,
            Some(&page.totals),
            0
        ),
        Some(DIFFER_NOTE)
    );
}

#[test]
fn the_money_recordings_charges_add_up_once_per_currency_as_served() {
    let page = list(recording!("list-money"));
    assert_eq!(charged(&page, "EUR"), 75_000_000);
    assert_eq!(charged(&page, "USD"), 375_000_000);
    assert_eq!(
        page.totals.cost,
        [amount("EUR", 75_000_000), amount("USD", 375_000_000)]
    );
    // Charges in either currency are not converted into the other.
    assert!(exact(Metric::Paid, &page));
}
