//! Pictures of the Runs tab's figures over made-up executions, one kind of
//! case each: amounts in several currencies and at the edges of what a
//! cent can show, costs a plan covered only in part or that still wait for
//! prices, and cache shares the service gave too few counts for. Nothing
//! in them comes from a person's fleet, and nothing is sent.

use serde_json::{Value, json};

use super::runs_scenes::{self, Sample};
use crate::state::App;

fn amount(currency: &str, nanos: i64) -> Value {
    json!({"currency": currency, "nanos": nanos})
}

fn dollars(nanos: i64) -> Value {
    json!([amount("USD", nanos)])
}

fn deduced(nanos: i64, pending_days: u64) -> Value {
    json!({"currency": "USD", "nanos": nanos, "pending_days": pending_days})
}

/// Every role counted, a share of them read from cache.
fn tokens() -> Value {
    json!({"input": 40, "cache_read": 50, "cache_write": 10, "output": 30})
}

/// Figures of `calls` calls, `covered` of them by a plan, with `cost` and
/// `deduced` as the service gives them.
fn figures(calls: u64, covered: u64, cost: Value, deduced: Value, tokens: Value) -> Value {
    json!({
        "calls": calls,
        "tokens": tokens,
        "cost": cost,
        "list_value": runs_scenes::list_value(),
        "deduced": deduced,
        "fee_share": null,
        "covered_by_plan_calls": covered
    })
}

/// No calls, so no tokens and no figures either.
fn nothing() -> Value {
    figures(
        0,
        0,
        json!([]),
        Value::Null,
        json!({"input": 0, "cache_read": 0, "cache_write": 0, "output": 0}),
    )
}

/// The day's made-up execution `n` with `range` as its figures over the
/// dates shown, and `whole` over all its time (the same when `None`).
fn row(s: &App, n: usize, range: Value, whole: Option<Value>) -> Value {
    let latest = crate::panes::analytics::at(s).timestamp_millis();
    let alfonsos: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    let mut row = runs_scenes::execution(n, latest, &alfonsos, Sample::Day);
    let whole = whole.unwrap_or_else(|| range.clone());
    row["models"][0]["range"] = range.clone();
    row["models"][0]["whole"] = whole.clone();
    row["range"] = range;
    row["whole"] = whole;
    row["no_calls"] = json!(false);
    row
}

/// The charges of `rows` over the dates shown, summed per currency in the
/// order the rows first name each, as the service's totals give them.
fn charged(rows: &[Value]) -> Value {
    let mut sums: Vec<(String, i64)> = Vec::new();
    for money in rows
        .iter()
        .flat_map(|row| row["range"]["cost"].as_array().cloned().unwrap_or_default())
    {
        let currency = money["currency"].as_str().unwrap_or_default().to_owned();
        let nanos = money["nanos"].as_i64().unwrap_or_default();
        match sums.iter_mut().find(|(held, _)| *held == currency) {
            Some((_, sum)) => *sum += nanos,
            None => sums.push((currency, nanos)),
        }
    }
    sums.iter()
        .map(|(currency, nanos)| amount(currency, *nanos))
        .collect()
}

/// Holds one page of `rows` for the first window, with the totals the
/// service would give them and `more` over those.
fn hold(s: &mut App, rows: Vec<Value>, more: Value) {
    let running = rows.iter().filter(|row| row["status"] == "running").count();
    let unknown = rows.iter().filter(|row| row["status"] == "unknown").count();
    let calls: u64 = rows
        .iter()
        .filter_map(|row| row["range"]["calls"].as_u64())
        .sum();
    let mut totals = json!({
        "executions": rows.len(),
        "running": running,
        "unknown": unknown,
        "pending_measurements": 0,
        "unpriced_measurements": 0,
        "covered_by_plan_calls": 0,
        "cost": charged(&rows),
        "deduced": null,
        "deduced_coverage": {"calls": calls, "valued_calls": calls},
        "earlier_calls": []
    });
    for (name, value) in more.as_object().into_iter().flatten() {
        if value.is_null() {
            // Left out, as a service that gives no such figure leaves it.
            totals.as_object_mut().map(|totals| totals.remove(name));
        } else {
            totals[name] = value.clone();
        }
    }
    let body = serde_json::to_vec(&json!({
        "result": {"v": 2, "revision": 1, "rows": rows, "retired": [], "totals": totals}
    }))
    .expect("a made-up page");
    runs_scenes::hold_page(s, body, false);
}

/// Charges in dollars, euros and yen, each on its own line in the order
/// the service gives them, with no conversion: less than a cent, a single
/// nano, thousands of dollars, a recorded zero and a credit. The plan fee
/// no call carried is zero, which still has its line.
pub(crate) fn amounts(s: &mut App) {
    runs_scenes::runs_tab(s);
    let charge =
        |n, cost: Value, deduced: Value| row(s, n, figures(2, 0, cost, deduced, tokens()), None);
    let rows = vec![
        charge(1, dollars(4_000_000), deduced(4_500_000, 0)),
        charge(
            3,
            dollars(12_345_678_900_000),
            deduced(12_350_000_000_000, 0),
        ),
        charge(
            5,
            json!([amount("USD", 250_000_000), amount("EUR", 1_200_000_000)]),
            deduced(250_000_000, 0),
        ),
        charge(
            7,
            json!([amount("EUR", 80_000_000), amount("USD", 10_000_000)]),
            deduced(10_000_000, 0),
        ),
        charge(9, json!([amount("JPY", 1_234_000_000_000)]), Value::Null),
        charge(11, dollars(0), deduced(0, 0)),
        charge(13, dollars(1), deduced(1, 0)),
        charge(15, dollars(-250_000_000), deduced(-250_000_000, 0)),
    ];
    let estimated: i64 = rows
        .iter()
        .filter_map(|row| row["range"]["deduced"]["nanos"].as_i64())
        .sum();
    let more = json!({
        "deduced": deduced(estimated, 0),
        // The yen run has no deduced cost.
        "deduced_coverage": {"calls": 16, "valued_calls": 14},
        "unspread_fees": amount("USD", 0)
    });
    hold(s, rows, more);
}

/// Each way a cost cell reads: a plan covering some calls, all of them,
/// all of them with a recorded zero, a recorded zero with no plan, a
/// charge a whole plan contradicts, no calls yet, no calls in the dates,
/// nothing to go on, and deduced costs with days still pending. The totals
/// count measurements awaiting prices and unpriced ones, and calls the
/// deduced cost leaves out.
pub(crate) fn coverage(s: &mut App) {
    runs_scenes::runs_tab(s);
    let none = || json!([]);
    let mut no_calls = row(s, 11, nothing(), None);
    no_calls["no_calls"] = json!(true);
    let rows = vec![
        row(
            s,
            1,
            figures(4, 1, none(), deduced(180_000_000, 0), tokens()),
            None,
        ),
        row(
            s,
            3,
            figures(3, 3, none(), deduced(420_000_000, 0), tokens()),
            None,
        ),
        row(
            s,
            5,
            figures(2, 2, dollars(0), deduced(60_000_000, 0), tokens()),
            None,
        ),
        row(
            s,
            7,
            figures(2, 0, dollars(0), deduced(0, 0), tokens()),
            None,
        ),
        row(
            s,
            9,
            figures(
                3,
                3,
                dollars(300_000_000),
                deduced(300_000_000, 0),
                tokens(),
            ),
            None,
        ),
        no_calls,
        row(
            s,
            13,
            nothing(),
            Some(figures(
                5,
                0,
                dollars(90_000_000),
                deduced(90_000_000, 0),
                tokens(),
            )),
        ),
        row(s, 15, figures(2, 0, none(), Value::Null, tokens()), None),
        row(
            s,
            17,
            figures(2, 0, dollars(50_000_000), deduced(90_000_000, 2), tokens()),
            None,
        ),
        row(
            s,
            19,
            figures(1, 0, dollars(20_000_000), deduced(25_000_000, 1), tokens()),
            None,
        ),
    ];
    let more = json!({
        "pending_measurements": 3,
        "unpriced_measurements": 1,
        "covered_by_plan_calls": 9,
        "deduced": deduced(1_075_000_000, 2),
        "deduced_coverage": {"calls": 21, "valued_calls": 15}
    });
    hold(s, rows, more);
}

/// Cache shares with every role counted, and with one role missing, which
/// leaves no share to show rather than one worked out from a zero. The
/// totals carry no count of the calls the deduced cost covers.
pub(crate) fn cache(s: &mut App) {
    runs_scenes::runs_tab(s);
    let counts = [
        json!({"input": 1, "cache_read": 0, "cache_write": 0, "output": 5}),
        json!({"input": 0, "cache_read": 1, "cache_write": 0, "output": 5}),
        json!({"input": 0, "cache_read": 0, "cache_write": 0, "output": 5}),
        json!({"cache_read": 50, "cache_write": 10, "output": 5}),
        json!({"input": 40, "cache_write": 10, "output": 5}),
        json!({"input": 40, "cache_read": 50, "output": 5}),
        json!({"input": 60, "cache_read": 30, "cache_write": 10, "output": 5}),
        // The writes kept five minutes and an hour are part of all writes.
        json!({
            "input": 50, "cache_read": 40, "cache_write": 10,
            "cache_write_5m": 6, "cache_write_1h": 4, "output": 5
        }),
    ];
    let rows = counts
        .into_iter()
        .enumerate()
        .map(|(at, tokens)| {
            let figures = figures(2, 0, dollars(10_000_000), deduced(10_000_000, 0), tokens);
            row(s, 2 * at + 1, figures, None)
        })
        .collect();
    let more = json!({
        "deduced": deduced(80_000_000, 0),
        "deduced_coverage": null
    });
    hold(s, rows, more);
}
