//! The Runs rules over Spending Tracker's recorded v2 replies and cases
//! built from them.

use std::collections::BTreeMap;

use crate::wire::analytics::report::{Deduced, ListValue, Tokens, Unvalued};
use crate::wire::runs::v2::{
    DeducedCoverage, Detail, Execution, Figures, Filter, ListPage, Money, Query, Range, Totals,
};

/// One of Spending Tracker's first v2 recordings, whose calls still wait for
/// prices.
macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

/// A v2.2 recording: unallocated fees are separate from the estimate.
macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2.2/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

mod cost;
mod detail_rows;
mod entry;
mod filters;
mod list;
mod live;
mod reconcile;
mod transfer;
mod words;

/// A list page read as the app reads it. The query only binds the page's
/// cursor, so any range serves.
fn list(body: &[u8]) -> ListPage {
    let query = Query {
        range: Range {
            from_ms: 0,
            to_ms: 172_800_000,
        },
        filter: Filter::default(),
        include_unmanaged: true,
    };
    ListPage::decode(body, &query).unwrap()
}

/// A detail read for its own row's key, with no range.
fn detail(body: &[u8], key_of: &Execution) -> Detail {
    Detail::decode(body, &key_of.key, None).unwrap()
}

fn amount(currency: &str, nanos: i64) -> Money {
    Money {
        currency: currency.into(),
        nanos,
    }
}

fn no_tokens() -> Tokens {
    Tokens {
        input: None,
        output: None,
        reasoning: None,
        cache_read: None,
        cache_write: None,
        cache_write_5m: None,
        cache_write_1h: None,
    }
}

fn list_value() -> ListValue {
    ListValue {
        currency: "USD".into(),
        nanos: 0,
        unvalued: Unvalued {
            measurements: 0,
            tokens: 0,
            by_reason: BTreeMap::new(),
        },
        not_yet_valued_hours: 0,
        base_rate_tier_untested_tokens: 0,
    }
}

fn usd_deduced(nanos: i64, pending_days: u64) -> Deduced {
    Deduced {
        currency: "USD".into(),
        nanos,
        pending_days,
    }
}

/// Figures of `calls` calls, `covered` of them covered by a plan, charged
/// `cost`.
fn figures(calls: u64, covered: u64, cost: Vec<Money>) -> Figures {
    Figures {
        paid_extras: None,
        calls,
        tokens: no_tokens(),
        cost,
        list_value: list_value(),
        deduced: None,
        fee_share: None,
        covered_by_plan_calls: covered,
    }
}

/// Totals with nothing in them; each case sets what it tests.
fn totals() -> Totals {
    Totals {
        paid_extras: None,
        executions: 0,
        running: 0,
        unknown: 0,
        pending_measurements: 0,
        unpriced_measurements: 0,
        covered_by_plan_calls: 0,
        cost: Vec::new(),
        deduced: None,
        deduced_coverage: Some(DeducedCoverage {
            calls: 0,
            valued_calls: 0,
        }),
        earlier_calls: None,
        unmanaged: None,
        unspread_fees: None,
        skipped: 0,
    }
}
