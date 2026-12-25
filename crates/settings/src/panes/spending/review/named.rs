//! Review data for a named budget map switching between a local and a shared
//! list. Exact settings numbers are kept here, not rounded editor amounts.

use std::collections::HashMap;

use serde_json::Value;

use super::super::draft::Changes;
use super::super::named_maps::{Category, Intent, Kind, Refusal};
use super::{Span, settings};
use crate::panes::settings::state::SettingsState;
use crate::panes::settings::{
    editing::Draft,
    levels::{Reads, Status},
};
use crate::wire::settings::{DraftKey, EditAction, Schema, ShowPair};

pub mod page;
pub mod words;

#[derive(Clone, Debug, PartialEq)]
pub struct Period {
    pub span: Span,
    pub before: Option<Value>,
    pub after: Option<Value>,
    /// True if the person edited this period, even when the shared amount
    /// later changed to match it.
    pub edited: bool,
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub had_entry: bool,
    pub has_entry: bool,
    pub periods: Vec<Period>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comparison {
    /// A copy shows all the entries. A restore or stale review shows only
    /// changed entries, including added or removed entries with no limits.
    pub rows: Vec<Row>,
    pub unchanged_entries: usize,
    pub unchanged_periods: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    pub category: Category,
    /// The source change is meaningful even when all amounts match.
    pub kind: Kind,
    pub comparison: Result<Comparison, Refusal>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stale {
    pub category: Category,
    pub kind: Kind,
    pub kept: Vec<(String, Changes)>,
    /// The local map changed, so the kept intent cannot be reviewed again.
    pub discard_only: bool,
    pub shared: Result<Comparison, Refusal>,
}

pub fn count(draft: &Draft, has_current_pair: bool) -> usize {
    Category::ALL
        .into_iter()
        .filter_map(|category| draft.named_map_intent(category))
        .map(|intent| intent.count(has_current_pair))
        .sum()
}

/// A retained pair after a failed read isn't evidence for a new preview.
fn current_pair<'a>(
    state: &'a SettingsState,
    reads: &'a Reads,
    key: &DraftKey,
) -> Result<&'a ShowPair, Refusal> {
    reads
        .pair(state, key)
        .ok_or_else(|| match reads.status(key) {
            Status::GenerationMismatch => Refusal::ChangedRead,
            _ => Refusal::Unread,
        })
}

/// Data for a local budget edit, a copy of the shared list, or a switch back
/// to shared. Show amounts only once the current read supplies matching
/// evidence for both this computer's and the shared settings.
pub fn review(state: &SettingsState, reads: &Reads, category: Category) -> Option<Review> {
    let key = settings::key();
    let draft = state.drafts.get(&key)?;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    review_pair(draft, category, schema, current_pair(state, reads, &key))
}

/// This builds the affected list only when a review needs its details.
pub(in crate::panes::spending) fn review_pair(
    draft: &Draft,
    category: Category,
    schema: &Schema,
    pair: Result<&ShowPair, Refusal>,
) -> Option<Review> {
    let intent = draft.named_map_intent(category)?;
    let compare = || {
        if intent.is_stale() {
            return Err(Refusal::Stale);
        }
        let pair = pair?;
        let shared = category.shared_preview(schema, pair)?;
        let action = intent.action(schema, pair)?;
        Ok(match action {
            EditAction::Set(value) => {
                let before = if intent.kind() == Kind::SharedCopy {
                    shared
                } else {
                    intent.starting_user()
                };
                comparison(before, Some(&value), Some(intent), true)
            }
            EditAction::Remove => comparison(intent.starting_user(), shared, None, false),
        })
    };
    Some(Review {
        category,
        kind: intent.kind(),
        comparison: compare(),
    })
}

/// Compare shared budgets from the pair frozen by Review with the fresh
/// pair. The draft's old payload is not used as either side of the diff.
pub fn stale(
    state: &SettingsState,
    reads: &Reads,
    category: Category,
    frozen: &ShowPair,
) -> Option<Stale> {
    let key = settings::key();
    let draft = state.drafts.get(&key)?;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    stale_pair(
        draft,
        category,
        schema,
        frozen,
        current_pair(state, reads, &key),
    )
}

pub(in crate::panes::spending) fn stale_pair(
    draft: &Draft,
    category: Category,
    schema: &Schema,
    frozen: &ShowPair,
    fresh: Result<&ShowPair, Refusal>,
) -> Option<Stale> {
    let intent = draft.named_map_intent(category)?;
    let compare = || {
        let after = category.shared_preview(schema, fresh?)?;
        let before = category.shared_preview(schema, frozen)?;
        Ok(comparison(before, after, None, false))
    };
    Some(Stale {
        category,
        kind: intent.kind(),
        kept: intent.rows().to_vec(),
        discard_only: intent.is_stale(),
        shared: compare(),
    })
}

const PERIODS: [(Span, &str); 2] = [(Span::Day, settings::DAY), (Span::Month, settings::MONTH)];

fn rows(map: Option<&Value>) -> impl Iterator<Item = &str> {
    map.and_then(Value::as_object)
        .into_iter()
        .flat_map(|object| object.keys().map(String::as_str))
}

fn sides<'a>(
    before: Option<&'a Value>,
    after: Option<&'a Value>,
) -> impl Iterator<Item = (&'a str, Option<&'a Value>, Option<&'a Value>)> {
    rows(before)
        .chain(rows(after).filter(move |id| before.and_then(|map| map.get(*id)).is_none()))
        .map(move |id| {
            (
                id,
                before.and_then(|map| map.get(id)),
                after.and_then(|map| map.get(id)),
            )
        })
}

fn same_amount(before: Option<&Value>, after: Option<&Value>) -> bool {
    if before == after {
        return true;
    }
    let (Some(a), Some(b)) = (before, after) else {
        return false;
    };
    // An integer and a decimal spelling can be the same amount. Compare the
    // integer side without converting it to f64, which can lose large digits.
    let equals_integer = |integer, decimal: f64| {
        decimal >= 0.
            && decimal.fract() == 0.
            && decimal < u64::MAX as f64
            && integer == decimal as u64
    };
    match (a.as_u64(), b.as_u64()) {
        (Some(integer), None) => b
            .as_f64()
            .is_some_and(|decimal| equals_integer(integer, decimal)),
        (None, Some(integer)) => a
            .as_f64()
            .is_some_and(|decimal| equals_integer(integer, decimal)),
        _ => false,
    }
}

pub(in crate::panes::spending) fn changed_periods(
    before: Option<&Value>,
    after: Option<&Value>,
) -> usize {
    sides(before, after)
        .map(|(_, was, now)| {
            PERIODS
                .iter()
                .filter(|(_, key)| {
                    !same_amount(
                        was.and_then(|row| row.get(key)),
                        now.and_then(|row| row.get(key)),
                    )
                })
                .count()
        })
        .sum()
}

fn comparison(
    before: Option<&Value>,
    after: Option<&Value>,
    intent: Option<&Intent>,
    full: bool,
) -> Comparison {
    let mut comparison = Comparison::default();
    let touched: HashMap<_, _> = intent
        .into_iter()
        .flat_map(Intent::rows)
        .map(|(id, changes)| (id.as_str(), *changes))
        .collect();
    for (id, was, now) in sides(before, after) {
        let touched = touched.get(id).copied().unwrap_or_default();
        let mut row_changed = was.is_some() != now.is_some();
        let mut periods = Vec::new();
        for (span, key) in PERIODS {
            let before = was.and_then(|row| row.get(key));
            let after = now.and_then(|row| row.get(key));
            let edited = match span {
                Span::Day => touched.day.is_some(),
                Span::Month => touched.month.is_some(),
            };
            let changed = !same_amount(before, after);
            row_changed |= changed;
            comparison.unchanged_periods += usize::from(!changed && before.is_some());
            if changed || edited || full && (before.is_some() || after.is_some()) {
                periods.push(Period {
                    span,
                    before: before.cloned(),
                    after: after.cloned(),
                    edited,
                    changed,
                });
            }
        }
        comparison.unchanged_entries += usize::from(!row_changed);
        if full || row_changed {
            comparison.rows.push(Row {
                id: id.into(),
                had_entry: was.is_some(),
                has_entry: now.is_some(),
                periods,
            });
        }
    }
    comparison
}
