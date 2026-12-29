//! A run can extend beyond the dates used for the list. In that case
//! show the two scopes in separate rows of the same table, not a breakdown
//! that suggests the full run's charge belongs to the selected period.

use super::cost::{self, Cost, DASH, DeducedCell, Pricing};
use super::{list, words};
use crate::clock::Zone;
use crate::wire::model_names::Names;
use crate::wire::runs::Item;
use crate::wire::runs::v2::{Detail, Execution, Figures, Range, Status};

pub use super::list::{COST, DEDUCED, MODEL};
pub const DURATION: &str = "Duration";
pub const PERIOD: &str = "Period";
pub const CALLS: &str = "Calls";
pub const CACHE: &str = "Cache";
pub const FULL_RUN: &str = "Full run";
pub const FULL_RUN_BY_MODEL: &str = "Full run by model";
pub const READ_FROM_CACHE: &str = "Read from cache";
pub const OUTPUT: &str = "Output";
pub const FEE_SHARE: &str = "Share of subscription fees";
pub const SHOW_CALLS: &str = "Show calls";
pub const HIDE_CALLS: &str = "Hide calls";
pub const NO_CALLS: &str = "No calls to show.";
pub const READING: &str = "Reading this run\u{2026}";
pub const READ_FAILED: &str = "Couldn\u{2019}t read this run.";
pub const CALLS_FAILED: &str = "Couldn\u{2019}t read more calls.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Normal,
    Continued,
}

/// Missing period figures need a separate, unavailable row: they don't
/// establish that the whole run fits inside the period.
pub fn layout(row: &Execution, range: Range, now_ms: i64) -> Layout {
    if row.started_at_ms.is_some_and(|start| start < range.from_ms)
        || row.ended_at_ms.is_some_and(|end| end > range.to_ms)
        || (row.status == Status::Running && now_ms >= range.to_ms)
        || row
            .range
            .as_ref()
            .is_none_or(|part| part.calls != row.whole.calls)
    {
        Layout::Continued
    } else {
        Layout::Normal
    }
}

pub fn title(row: &Execution) -> String {
    row.title
        .as_ref()
        .filter(|title| !title.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| list::work(row).0)
}

pub fn finished_heading(zone_name: &str) -> String {
    format!("Finished \u{b7} {zone_name}")
}

pub fn third_field(row: &Execution, layout: Layout, names: &Names) -> (String, Vec<String>) {
    let runners = words::Runners::of(row).all();
    if let (Layout::Continued, [model]) = (layout, row.models.as_slice()) {
        (
            format!("Model \u{b7} {}", runners.join(", ")),
            vec![words::model_name(model, names)],
        )
    } else {
        (list::HARNESS.into(), runners)
    }
}

pub struct FigureRow {
    pub label: String,
    pub credit: Option<String>,
    pub calls: String,
    pub cache: String,
    pub cost: Cost,
    pub deduced: DeducedCell,
    pub total: bool,
}

/// A price gap in one call must not mark every model or period as
/// unpriced. Only the full-run row can use the completed item counts.
pub fn whole_pricing(detail: &Detail) -> Option<Pricing> {
    cost::item_pricing(&detail.items, detail.all_items_read())
}

fn figure(
    label: String,
    row: &Execution,
    part: Option<&Figures>,
    total: bool,
    pricing: Option<Pricing>,
) -> FigureRow {
    let cost = if part.is_some() {
        cost::figure(row.no_calls, part, &row.whole, pricing)
    } else {
        Cost::Unavailable
    };
    FigureRow {
        label,
        credit: part
            .and_then(|scope| scope.paid_extras)
            .map(crate::analytics::credit::dollars),
        calls: part.map_or_else(
            || DASH.into(),
            |value| crate::model::number(value.calls as f64),
        ),
        cache: part.map_or_else(|| DASH.into(), |value| words::cache(&value.tokens)),
        deduced: cost::deduced(&cost, part.and_then(|value| value.deduced.as_ref())),
        cost,
        total,
    }
}

fn models(row: &Execution, names: &Names) -> Vec<FigureRow> {
    row.models
        .iter()
        .map(|model| {
            figure(
                words::model_name(model, names),
                row,
                Some(&model.whole),
                false,
                None,
            )
        })
        .collect()
}

fn full(row: &Execution, pricing: Option<Pricing>) -> FigureRow {
    figure(FULL_RUN.into(), row, Some(&row.whole), true, pricing)
}

pub fn model_table(row: &Execution, names: &Names, pricing: Option<Pricing>) -> Vec<FigureRow> {
    let mut rows = models(row, names);
    rows.push(full(row, pricing));
    rows
}

pub fn period_table(row: &Execution, period: &str, pricing: Option<Pricing>) -> Vec<FigureRow> {
    vec![
        figure(period.into(), row, row.range.as_ref(), false, None),
        full(row, pricing),
    ]
}

pub fn full_run_by_model(row: &Execution, names: &Names) -> Option<Vec<FigureRow>> {
    (row.models.len() > 1).then(|| models(row, names))
}

/// `value`, unless it is the dash of a figure nobody knows. A line or field
/// that stands by itself is left out then: its dash would say nothing. Only a
/// table's column keeps the dash, where the other rows need the place.
pub fn known(value: String) -> Option<String> {
    (value != DASH).then_some(value)
}

/// The whole run's figures that stand under the tables, each with its name:
/// only those the service gave.
pub fn lines(whole: &Figures) -> Vec<(&'static str, String)> {
    [
        (READ_FROM_CACHE, known(words::cache_read(&whole.tokens))),
        (OUTPUT, known(words::output(&whole.tokens))),
        (
            FEE_SHARE,
            whole
                .fee_share
                .as_ref()
                .map(|amount| cost::fee(amount).words),
        ),
    ]
    .into_iter()
    .filter_map(|(label, value)| Some((label, value?)))
    .collect()
}

pub fn explanation(row: &Execution, layout: Layout, range: Range, zone: Zone) -> Option<String> {
    if layout == Layout::Continued {
        let Some(part) = &row.range else {
            return Some("Figures for the selected dates are unavailable.".into());
        };
        let earlier = row.started_at_ms.is_some_and(|start| start < range.from_ms);
        let mut text = String::new();
        if earlier && let Some(start) = zone.at(range.from_ms) {
            text = format!("This run started before {}. ", start.format("%-d %B"));
        }
        if part.calls == 0 {
            text.push_str("No calls were made during the selected period.");
        } else {
            let calls = words::calls(part.calls);
            // The dialog can list calls from outside the period, unlike the Runs tab.
            text.push_str(&format!(
                "The Runs list counts {calls} in the selected period."
            ));
        }
        return Some(text);
    }
    let whole = &row.whole;
    let fee = whole.fee_share.as_ref()?;
    let estimate = whole.deduced.as_ref()?;
    if fee.nanos == 0 || estimate.pending_days != 0 || fee.currency != estimate.currency {
        return None;
    }
    let [charge] = whole.cost.as_slice() else {
        return None;
    };
    // Explain the sum only when the served figures actually support it.
    if charge.currency != estimate.currency
        || charge.nanos <= 0
        || charge.nanos.checked_add(fee.nanos) != Some(estimate.nanos)
    {
        return None;
    }
    Some(format!(
        "Deduced cost is the {} charge plus this run\u{2019}s share of subscription fees.",
        crate::model::money(&charge.currency, charge.nanos)
    ))
}

pub fn offers_calls(detail: &Detail) -> bool {
    !detail.items.is_empty() || detail.next.is_some()
}

pub struct CallLine {
    pub time: String,
    pub provider: String,
    pub model: String,
}

pub fn call_line(item: &Item, zone: Zone, names: &Names) -> CallLine {
    CallLine {
        time: item.occurred_at_ms.and_then(|at| zone.at(at)).map_or_else(
            || DASH.into(),
            |at| at.format("%-d %b, %H:%M:%S").to_string(),
        ),
        provider: item
            .provider
            .as_deref()
            .map_or_else(|| DASH.into(), crate::analytics::provider_name),
        model: words::named_model(item.model.as_deref(), item.provider.as_deref(), names),
    }
}
