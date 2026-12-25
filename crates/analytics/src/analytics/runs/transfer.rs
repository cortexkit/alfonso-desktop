//! Entering the Runs tab from Explore: which of Explore's choices carry
//! over as Runs filters, and when Runs' totals can be set beside the
//! Explore figure they came from.
//!
//! Only dimensions the Runs read filters by in exactly the same terms carry
//! over: workspace, project and Alfonso (an unnamed one included), a named
//! kind of work, Model Runner or Thalamus, and the program that hosted a
//! run when the same choices also name its runner. Nothing is inferred from
//! another dimension or a name. Any other choice blocks the transfer: Runs
//! then says which one it can't use and reads nothing, rather than showing
//! more than was asked for.

use super::cost;
use crate::analytics::Span;
use crate::analytics::spend::{self, Key, Metric};
use crate::wire::analytics::report::Grouping;
use crate::wire::runs::v2::{Filter, Range, RunnerChoice, RunnerKind, Totals, Work};
use chrono::{DateTime, TimeZone};

/// Said above the table when Runs' totals can't be shown to be the
/// Explore figure they were opened from.
pub const DIFFER_NOTE: &str = "Runs groups calls by execution. Totals can differ from Explore.";

/// The link beside Explore's figure that opens Runs on it.
pub const SHOW_RUNS: &str = "Show runs";

/// What an entry from Explore asks Runs to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub filter: Filter,
    pub include_unmanaged: bool,
}

/// An Explore choice the Runs read can't filter by: the first one, in the
/// order the choices were made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub dimension: Grouping,
}

impl Blocked {
    pub fn words(&self) -> String {
        format!(
            "Runs can\u{2019}t use this filter: {}.",
            spend::split_label(self.dimension)
        )
    }
}

/// One Explore choice's value: a name, none named, or Explore's Other,
/// which stands for many.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Named(String),
    Null,
    Many,
}

impl Value {
    fn of_key(key: &Key) -> Self {
        match key {
            Key::Named(name) => Value::Named(name.clone()),
            Key::Unknown => Value::Null,
            Key::Other => Value::Many,
        }
    }

    fn of_drill(value: &Option<String>) -> Self {
        value.clone().map_or(Value::Null, Value::Named)
    }

    /// A name, which may be "none named" but not empty.
    fn nullable(&self) -> Option<Option<String>> {
        match self {
            Value::Named(name) if !name.is_empty() => Some(Some(name.clone())),
            Value::Null => Some(None),
            _ => None,
        }
    }

    /// A name that must be given.
    fn named(&self) -> Option<String> {
        self.nullable().flatten()
    }

    fn runner(&self) -> Option<RunnerKind> {
        match self.named()?.as_str() {
            "broca" => Some(RunnerKind::Broca),
            "thalamus" => Some(RunnerKind::Thalamus),
            _ => None,
        }
    }
}

/// The filter the choices make, checked in their order.
fn scope(conditions: &[(Grouping, Value)]) -> Result<Filter, Blocked> {
    // A program filters only with its own runner. The runner is looked for
    // in every choice first, so whether it came before the program or after
    // doesn't matter.
    let runner = conditions
        .iter()
        .find(|(grouping, _)| *grouping == Grouping::Runner)
        .and_then(|(_, value)| value.runner());
    let mut filter = Filter::default();
    let mut harness = None;
    let mut seen: Vec<&(Grouping, Value)> = Vec::new();
    for condition in conditions {
        let (grouping, value) = condition;
        let blocked = Blocked {
            dimension: *grouping,
        };
        // The same dimension twice adds nothing when it agrees and can't be
        // read when it doesn't.
        if let Some((_, held)) = seen.iter().find(|(seen, _)| seen == grouping) {
            if held == value {
                continue;
            }
            return Err(blocked);
        }
        seen.push(condition);
        match grouping {
            Grouping::Alfonso => filter.alfonso.push(value.nullable().ok_or(blocked)?),
            Grouping::ProjectId => filter.project_id.push(value.nullable().ok_or(blocked)?),
            Grouping::Workspace => filter.workspace.push(value.nullable().ok_or(blocked)?),
            Grouping::Workload => filter.work.push(Work {
                workload: value.named().ok_or(blocked)?,
                task: None,
            }),
            Grouping::Runner => {
                value.runner().ok_or(blocked)?;
            }
            Grouping::Harness => {
                runner.ok_or(blocked)?;
                harness = Some(value.named().ok_or(blocked)?);
            }
            _ => return Err(blocked),
        }
    }
    if let Some(runner) = runner {
        filter.runner.push(RunnerChoice { runner, harness });
    }
    Ok(filter)
}

/// Entering Runs by its tab or its key while Explore shows: Explore's
/// committed steps down become the filters, and unmanaged usage starts
/// hidden.
pub fn from_tab(drills: &[(Grouping, Option<String>)]) -> Result<Transfer, Blocked> {
    let conditions: Vec<(Grouping, Value)> = drills
        .iter()
        .map(|(grouping, value)| (*grouping, Value::of_drill(value)))
        .collect();
    Ok(Transfer {
        filter: scope(&conditions)?,
        include_unmanaged: false,
    })
}

/// Show runs from Explore: the committed steps down, oldest first, then the
/// target's own steps, its row's before its column's. A total's target has
/// no step for the axis it totals. Unmanaged usage is included unless a
/// runner is chosen, which leaves it out.
pub fn show_runs(
    drills: &[(Grouping, Option<String>)],
    steps: &[(Grouping, Key)],
) -> Result<Transfer, Blocked> {
    let conditions: Vec<(Grouping, Value)> = drills
        .iter()
        .map(|(grouping, value)| (*grouping, Value::of_drill(value)))
        .chain(
            steps
                .iter()
                .map(|(grouping, key)| (*grouping, Value::of_key(key))),
        )
        .collect();
    let filter = scope(&conditions)?;
    Ok(Transfer {
        include_unmanaged: filter.runner.is_empty() && filter.status.is_empty(),
        filter,
    })
}

/// The Explore figure a Show runs was opened from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub metric: Metric,
    /// Whether Runs reads exactly the dates Explore's figure covers.
    pub same_bounds: bool,
}

impl Origin {
    /// Explore's `metric` over `span` at `now`, against Runs reading
    /// `range`. The dates are the same only where Explore's read ends where
    /// Runs' does: Explore reads a span that ends today until now, and Runs
    /// until tonight's midnight, so such a span is not shown to match.
    pub fn of<Tz: TimeZone>(
        metric: Metric,
        span: Span,
        now: DateTime<Tz>,
        range: Option<Range>,
    ) -> Self {
        let bounds = span.bounds(now);
        Origin {
            metric,
            same_bounds: range.is_some_and(|range| (range.from_ms, range.to_ms) == bounds),
        }
    }
}

/// Whether the served totals cover all of what `metric` counts.
fn complete(metric: Metric, totals: &Totals) -> bool {
    match metric {
        // A recorded charge, zero included, with every measurement priced.
        Metric::Paid => {
            !totals.cost.is_empty()
                && totals.pending_measurements == 0
                && totals.unpriced_measurements == 0
        }
        // The dollar estimate with every call valued and no fee day still
        // open. A charge in another currency is not in it. Earlier v2
        // replies counted unallocated fees in the total; newer ones don't.
        // The wire doesn't distinguish them, so don't promise a match here.
        Metric::Deduced => {
            totals
                .deduced
                .as_ref()
                .is_some_and(|deduced| deduced.currency == "USD" && deduced.pending_days == 0)
                && totals
                    .deduced_coverage
                    .is_some_and(|coverage| coverage.valued_calls == coverage.calls)
                && totals.cost.iter().all(|amount| amount.currency == "USD")
                && totals.unspread_fees.is_none()
        }
        // The totals hold no list value, saving or token count, and their
        // call count belongs to the deduced cost's coverage.
        Metric::ListValue | Metric::Saved | Metric::Tokens | Metric::Calls => false,
    }
}

/// Whether Runs' totals are shown to be what Explore counted: the same
/// dates and figure, no filter at all (an execution's attribution need not
/// be each of its calls'), unmanaged usage included, no row or group left
/// unread, a total that doesn't contradict itself, and the figure
/// complete. `skipped` counts what was left out of every page and refresh
/// held.
pub fn exact(
    origin: Origin,
    filter: &Filter,
    include_unmanaged: bool,
    totals: &Totals,
    skipped: usize,
) -> bool {
    origin.same_bounds
        && *filter == Filter::default()
        && include_unmanaged
        && skipped == 0
        && totals.skipped == 0
        && !cost::totals(totals).incomplete()
        && complete(origin.metric, totals)
}

/// The note above the table: only after Show runs, and only while the
/// totals can't be shown to match. With no totals yet nothing is shown to
/// match. A filter or date the person changes afterwards drops the origin.
pub fn note(
    origin: Option<Origin>,
    filter: &Filter,
    include_unmanaged: bool,
    totals: Option<&Totals>,
    skipped: usize,
) -> Option<&'static str> {
    let origin = origin?;
    let exact =
        totals.is_some_and(|totals| exact(origin, filter, include_unmanaged, totals, skipped));
    (!exact).then_some(DIFFER_NOTE)
}
