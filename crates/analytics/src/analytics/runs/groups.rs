//! The lines after the executions for calls that belong to none: earlier
//! calls without run data by reason, unmanaged usage by program, and plan
//! fees no call carried. They are shown as served and never added to the
//! totals, which already count them.

use super::cost::{self, Cost, DASH, DeducedCell};
use super::words;
use crate::wire::runs::v2::{Filter, GroupFigures, Totals};

/// Explains why the earlier and unmanaged lines are hidden.
pub const RUNS_ONLY: &str = "Runner and Status filters show runs only.";

/// Whether a filter keeps to runs alone: the service leaves earlier and
/// unmanaged calls out of a Runner or Status filter.
pub fn runs_only(filter: &Filter) -> bool {
    !filter.runner.is_empty() || !filter.status.is_empty()
}

/// One line for calls outside any execution, in the table's columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupLine {
    pub label: String,
    /// "1 call", "N calls"; none on the plan fees' line.
    pub calls: Option<String>,
    pub cache: String,
    pub cost: Cost,
    pub deduced: DeducedCell,
}

fn line(label: String, figures: &GroupFigures) -> GroupLine {
    let cost = cost::group(figures);
    GroupLine {
        label,
        calls: Some(words::calls(figures.calls)),
        cache: words::cache(&figures.tokens),
        deduced: cost::deduced(&cost, figures.deduced.as_ref()),
        cost,
    }
}

/// The lines after the executions, each in the service's order. A group
/// the service didn't send is `None`, apart from an empty one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonRun {
    pub earlier: Option<Vec<GroupLine>>,
    pub unmanaged: Option<Vec<GroupLine>>,
    /// Present for every amount served, zero included.
    pub unallocated: Option<GroupLine>,
}

/// The non-run lines of `totals` under `filter`. A Runner or Status filter
/// hides the earlier and unmanaged lines.
pub fn non_run(totals: &Totals, filter: &Filter) -> NonRun {
    let shown = !runs_only(filter);
    NonRun {
        earlier: totals
            .earlier_calls
            .as_ref()
            .filter(|_| shown)
            .map(|groups| {
                groups
                    .iter()
                    .map(|group| line(words::earlier_reason(group.reason).into(), &group.figures))
                    .collect()
            }),
        unmanaged: totals.unmanaged.as_ref().filter(|_| shown).map(|groups| {
            groups
                .iter()
                .map(|group| line(words::program(group.harness.as_deref()), &group.figures))
                .collect()
        }),
        unallocated: totals.unspread_fees.as_ref().map(|amount| GroupLine {
            label: words::UNALLOCATED.into(),
            calls: None,
            cache: DASH.into(),
            cost: Cost::Unavailable,
            deduced: cost::fee(amount),
        }),
    }
}
