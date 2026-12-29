//! Spending Tracker's Runs reads, `usage.runs.*`: one row per job or
//! standalone run on this computer, its figures over a time range and in
//! whole, and the calls it made, in [`v2`].
//!
//! A run's calls keep the ledger's own item shape: each one's measured
//! roles and how each was charged. The costs are the ledger's own; the app
//! never prices a call itself. A cost holds money only for priced charges,
//! in signed nanos per currency, and counts apart, never as money, what a
//! plan covered, what has no price (with the ledger's reason) and what is
//! not priced yet. A measurement the ledger has no quantity for is absent,
//! which is not zero.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Version 2 of these reads, with one row per job or standalone run.
pub mod v2;

mod references;

pub use references::{Reference, StoredChat};

/// What a set of charges comes to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    /// Money by currency, in signed nanos: only current priced charges.
    pub priced: BTreeMap<String, i64>,
    /// Measurements a subscription plan covered.
    pub covered_measurements: u64,
    /// Measurements with no price, counted by the ledger's reason.
    pub unpriced_measurements: u64,
    pub unpriced_by_reason: BTreeMap<String, u64>,
    /// Measurements not priced yet.
    pub pending_measurements: u64,
}

/// A measured quantity as the ledger keeps it: `units` × 10^`exponent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Quantity {
    pub units: i64,
    pub exponent: i32,
}

/// One measured role of one step or run segment, and its charge.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Measurement {
    /// "input", "output", "reasoning", "cache_read" or "cache_write"; open.
    pub role: String,
    pub unit: String,
    /// Absent when the producer did not report it.
    pub quantity: Option<Quantity>,
    /// "priced", "covered", "unpriced" or "pending"; open.
    pub state: String,
    /// Only on a priced measurement.
    pub amount_nanos: Option<i64>,
    pub currency: Option<String>,
    /// Only on an unpriced one: the ledger's reason, such as "no_rate".
    pub reason: Option<String>,
}

/// One step of a session, or one segment of a Broca run.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Item {
    /// The payer and price may each be estimated. Older replies mark neither.
    #[serde(default, deserialize_with = "crate::wire::paid_extras::item")]
    pub paid_extra: Option<crate::wire::paid_extras::PaidExtra>,
    /// A harness step's producer reference.
    pub step_ref: Option<String>,
    /// A Broca run segment's fact id, which is not a feed step.
    pub segment_ref: Option<String>,
    /// Absent when the fact has no time.
    pub occurred_at_ms: Option<i64>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub measurements: Vec<Measurement>,
    /// The id of the reply the call stored in its chat, which older replies
    /// leave out.
    #[serde(default, deserialize_with = "references::reply_mid")]
    pub reply_mid: Reference<String>,
}

impl Item {
    /// What the item's measurements come to, counted as a list's cost is.
    pub fn cost(&self) -> Cost {
        let mut cost = Cost::default();
        for measurement in &self.measurements {
            match measurement.state.as_str() {
                "priced" => {
                    if let (Some(amount), Some(currency)) =
                        (measurement.amount_nanos, &measurement.currency)
                    {
                        *cost.priced.entry(currency.clone()).or_default() += amount;
                    }
                }
                "covered" => cost.covered_measurements += 1,
                "unpriced" => {
                    cost.unpriced_measurements += 1;
                    let reason = measurement
                        .reason
                        .clone()
                        .unwrap_or_else(|| "unknown".into());
                    *cost.unpriced_by_reason.entry(reason).or_default() += 1;
                }
                _ => cost.pending_measurements += 1,
            }
        }
        cost
    }
}

#[cfg(test)]
mod tests {
    use super::Item;

    /// A call's measurements in each state the ledger gives them come to
    /// money only where priced, and counts of what a plan covered, what has
    /// no price, by reason, and what is not priced yet.
    #[test]
    fn a_calls_measurements_come_to_money_and_counts_by_state() {
        let reply: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/usage-runs-v1/detail-states.json"
        ))
        .unwrap();
        let items: Vec<Item> = serde_json::from_value(reply["result"]["items"].clone()).unwrap();
        let costs: Vec<_> = items.iter().map(Item::cost).collect();
        assert_eq!(costs[0].priced.get("USD"), Some(&55));
        assert_eq!(costs[1].covered_measurements, 2);
        assert!(costs[1].priced.is_empty());
        assert_eq!(costs[2].unpriced_measurements, 1);
        assert_eq!(costs[2].unpriced_by_reason.get("no_rate"), Some(&1));
        assert_eq!(costs[3].pending_measurements, 1);
        assert_eq!(items[3].measurements[0].quantity, None);
    }
}
