//! The words around the Runs table: its column headings, the line over it,
//! the totals line under it, and the popover that says what its figures
//! mean.

use chrono::Datelike;

use super::cost::{self, DASH, KNOWN_COST};
use super::words;
use crate::analytics::range::Dates;
use crate::wire::runs::v2::{Execution, Filter, Listing, Totals};

/// The headings, in the table's order. The list is in the service's order,
/// newest start first.
pub const STARTED: &str = "Started \u{2193}";
pub const ALFONSO: &str = "Fonso";
pub const WORK: &str = "Work type";
pub const MODEL: &str = "Model";
/// The model and runner columns as one, where the table is narrow.
pub const MODEL_AND_HARNESS: &str = "Model / Harness";
pub const HARNESS: &str = "Harness";
pub const CACHE: &str = "Cache %";
pub const COST: &str = "Cost";
pub const DEDUCED: &str = "Deduced cost";

/// The control that opens the popover.
pub const ABOUT: &str = "Usage in selected dates";
pub const NO_MATCHES: &str = "No runs match these filters";

/// Even a period without a single run can have charges and unallocated
/// fees. Keep the table whenever it has any figures to report, even zero.
pub fn no_matches(listing: &Listing) -> bool {
    let Some(t) = listing.totals() else {
        return false;
    };
    listing.confirmed_empty()
        && !listing.scope().query.filter.is_empty()
        && t.running == 0
        && t.unknown == 0
        && t.pending_measurements == 0
        && t.unpriced_measurements == 0
        && t.covered_by_plan_calls == 0
        && t.cost.is_empty()
        && t.deduced.is_none()
        && t.unspread_fees.is_none()
        && t.deduced_coverage
            .is_some_and(|c| c.calls == 0 && c.valued_calls == 0)
        && t.earlier_calls.as_ref().is_none_or(Vec::is_empty)
        && t.unmanaged.as_ref().is_none_or(Vec::is_empty)
}

pub fn filter_hint(filter: &Filter) -> &'static str {
    if !filter.work.is_empty() && !filter.runner.is_empty() {
        "Try another work type or runner."
    } else {
        "Try a different filter."
    }
}
/// The popover's words after its title, in order.
pub const STARTS_EARLIER: &str = "A run can start earlier. Open it for its full cost.";
/// Each figure's name, set heavier, and what it means.
pub const TERMS: [(&str, &str); 3] = [
    ("Cache %", "is the share of prompt tokens read from cache."),
    (
        "Cost",
        "is the charge for the run. \u{201c}Plan\u{201d} means a subscription covered it.",
    ),
    (
        "Deduced cost",
        "adds the estimated share of subscription fees to any charges.",
    ),
];
pub const DASH_MEANS: &str = "A dash means the figure is unavailable.";
/// The popover's check that lists usage no runner held, by app.
pub const SHOW_UNMANAGED: &str = "Show unmanaged usage";

/// The popover's title over the dates shown: "Usage from 22 to 28
/// November", "Usage on 28 November".
pub fn title(dates: Dates) -> String {
    let (first, last) = (dates.first, dates.last);
    let day = |at: chrono::NaiveDate| at.format("%-d %B").to_string();
    if first == last {
        return format!("Usage on {}", day(first));
    }
    let from = if first.year() != last.year() {
        first.format("%-d %B %Y").to_string()
    } else if first.month() != last.month() {
        day(first)
    } else {
        first.format("%-d").to_string()
    };
    let to = if first.year() != last.year() {
        last.format("%-d %B %Y").to_string()
    } else {
        day(last)
    };
    format!("Usage from {from} to {to}")
}

/// "1 run", "17 runs": the executions the totals count.
pub fn count(executions: u64) -> String {
    match executions {
        1 => "1 run".into(),
        n => format!("{} runs", crate::model::number(n as f64)),
    }
}

/// "2 running", when any execution is running.
pub fn running(totals: &Totals) -> Option<String> {
    (totals.running > 0).then(|| format!("{} running", crate::model::number(totals.running as f64)))
}

/// The totals line's own label: "Total" only when the totals' cost is
/// whole. Money that is only what is known so far, a charge that
/// contradicts its counts, or a row or group left out because this app
/// couldn't read it all read "Known cost".
pub fn totals_label(totals: &Totals, rows_left_out: bool) -> &'static str {
    let cost = cost::totals(totals);
    if rows_left_out || cost.incomplete() || cost.beneath().is_some() {
        KNOWN_COST
    } else {
        "Total"
    }
}

/// What the totals line says after its label: how many runs it counts, and
/// that running costs can still change while any runs.
pub fn totals_words(totals: &Totals) -> Vec<String> {
    let mut parts = vec![count(totals.executions)];
    if totals.running > 0 {
        parts.push("Running costs can change".into());
    }
    parts
}

/// The work cell: the kind of work by name with its task beneath, or a
/// dash when the execution names none.
pub fn work(row: &Execution) -> (String, Option<String>) {
    let named = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());
    match named(&row.attribution.workload) {
        Some(workload) => (
            words::workload_name(&workload),
            named(&row.attribution.task).map(|task| words::task_name(&workload, &task)),
        ),
        None => (DASH.into(), None),
    }
}
