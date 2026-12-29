//! Bought credit used after a plan runs out. The amount is already included
//! in spend. A refund or an allowance can put net spend below this amount.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A report uses its row's currency. Runs and budgets give the USD part only.
/// An estimated call can also lack a price for some or all of its measurements.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct PaidExtras {
    pub calls: u64,
    pub nanos: i64,
    pub estimated_calls: u64,
    pub estimated_nanos: i64,
    pub unpriced_calls: u64,
}

/// On a single call, even when it did not contribute to the USD amount.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct PaidExtra {
    pub payer_is_estimated: bool,
    pub price_is_estimated: bool,
}

// An incomplete breakdown is not evidence that the whole charge was confirmed.
// Leave only the breakdown unknown, never drop the row or change its cost.
fn read(value: &Value) -> Option<PaidExtras> {
    value.as_object()?;
    let extra = PaidExtras::deserialize(value).ok()?;
    (extra.calls > 0
        && extra.estimated_calls <= extra.calls
        && extra.unpriced_calls <= extra.calls
        && (0..=extra.nanos).contains(&extra.estimated_nanos)
        && (extra.estimated_calls != 0 || extra.estimated_nanos == 0))
        .then_some(extra)
}

pub(super) fn from_period(value: &Value) -> Option<PaidExtras> {
    read(value.get("paid_extras")?)
}

pub(super) fn subset<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PaidExtras>, D::Error> {
    Ok(read(&Value::deserialize(d)?))
}

pub(super) fn item<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PaidExtra>, D::Error> {
    let value = Value::deserialize(d)?;
    Ok(value
        .as_object()
        .and_then(|_| PaidExtra::deserialize(&value).ok()))
}

#[cfg(test)]
mod tests;
