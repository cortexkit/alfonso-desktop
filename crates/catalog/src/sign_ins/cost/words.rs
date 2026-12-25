//! Cost and remaining monthly allowance on an expanded API key. The amount
//! left comes from Spending Tracker, never from subtracting usage here.

use super::{BalanceState, Coordinator};
use crate::panes::spending::money::group_digits;
use crate::wire::connectors::{
    Connector, Kind, State,
    cost::{Basis, Metadata, Source, Unit},
};

/// Beside a key whose way of paying nobody has said: Spending Tracker counts
/// only calls it knows are paid per use.
const UNCOUNTED: &str =
    "Calls through this key don’t count toward your spending limits until you say how it is paid.";

pub struct Row {
    pub basis: &'static str,
    /// Empty when there is nothing beside the basis.
    pub detail: String,
    pub warning: Option<String>,
}

impl Coordinator {
    pub fn cost_row(&self, row: &Connector, name: impl Fn(&str) -> Option<String>) -> Option<Row> {
        if row.kind != Kind::ApiKey
            || row.home_computer.is_some()
            || row.sync_conflict.is_some()
            || row.status.state == State::Damaged
        {
            return None;
        }
        Some(describe(&row.cost, self.balances.state_for(row), name))
    }
}

fn describe(cost: &Metadata, balance: &BalanceState, name: impl Fn(&str) -> Option<String>) -> Row {
    let Metadata::Known {
        basis,
        source,
        allowance,
    } = cost
    else {
        return Row {
            basis: "Unknown",
            detail: String::new(),
            // One this app can't read may well be counted.
            warning: matches!(cost, Metadata::Unknown).then(|| UNCOUNTED.into()),
        };
    };
    let basis = match basis {
        Basis::MeteredApi => "Pay per use",
        Basis::SubscriptionIncluded => "Covered by a plan",
    };
    let Some(allowance) = allowance else {
        let detail = match source {
            Source::Override => "Set by you",
            Source::Method | Source::Plan => "Default",
        };
        return Row {
            basis,
            detail: detail.into(),
            warning: None,
        };
    };
    let unit = allowance.unit();
    let total = amount(allowance.amount(), unit);
    let mut detail = format!("Free each month: {total}");
    let warning = match balance {
        BalanceState::Pending => None,
        BalanceState::Unavailable => {
            Some("Spending Tracker couldn’t check how much is left.".into())
        }
        BalanceState::UnitNotBilled => Some(format!(
            "This provider has no price per {}. Change the unit to count the allowance.",
            unit_name(unit)
        )),
        BalanceState::Active {
            left,
            computers_missing,
            ..
        } => {
            detail = format!("Free this month: {} of {total} left", amount(left, unit));
            match computers_missing.as_slice() {
                [] => None,
                ids => {
                    let mut labels: Vec<_> = ids
                        .iter()
                        .filter_map(|id| name(id).filter(|s| !s.trim().is_empty()))
                        .collect();
                    match ids.len() - labels.len() {
                        0 => (),
                        1 => labels.push("another computer".into()),
                        n => labels.push(format!("{n} other computers")),
                    }
                    Some(format!(
                        "Usage from {} is missing. The amount left may be lower.",
                        labels.join(", ")
                    ))
                }
            }
        }
    };
    Row {
        basis,
        detail,
        warning,
    }
}

fn unit_name(unit: Unit) -> &'static str {
    match unit {
        Unit::Usd => "US dollar",
        Unit::Token => "token",
        Unit::Second => "second",
        Unit::Character => "character",
        Unit::Image => "image",
        Unit::Request => "request",
        Unit::Result => "result",
        Unit::Video => "video",
        Unit::Utf8Byte => "UTF-8 byte",
        Unit::Utf16Unit => "UTF-16 unit",
    }
}

pub fn amount(value: &str, unit: Unit) -> String {
    let (whole, part) = value.split_once('.').unwrap_or((value, ""));
    let digits = whole.trim_start_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let grouped = group_digits(digits);
    if unit == Unit::Usd {
        // Show whole cents only. Rounding up could promise
        // more free usage than the service reports.
        return format!("${grouped}.{part:0<2.2}");
    }
    let plural = if digits == "1" { "" } else { "s" };
    format!("{grouped} {}{plural}", unit_name(unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::connectors::cost::Allowance;

    #[test]
    fn a_partial_balance_reports_missing_usage_and_does_not_round_up() {
        let cost = Metadata::Known {
            basis: Basis::MeteredApi,
            source: Source::Override,
            allowance: Some(Allowance::new("5", Unit::Usd).unwrap()),
        };
        let balance = BalanceState::Active {
            used: "1.20".into(),
            left: "3.809999999".into(),
            computers_missing: vec!["studio".into()],
        };
        let row = describe(&cost, &balance, |id| {
            assert_eq!(id, "studio");
            Some("Studio".into())
        });
        assert_eq!(row.basis, "Pay per use");
        assert_eq!(row.detail, "Free this month: $3.80 of $5.00 left");
        assert_eq!(
            row.warning.as_deref(),
            Some("Usage from Studio is missing. The amount left may be lower.")
        );
        for state in [BalanceState::Pending, BalanceState::Unavailable] {
            let row = describe(&cost, &state, |_| None);
            assert_eq!(row.detail, "Free each month: $5.00");
            assert_eq!(row.warning.is_some(), state == BalanceState::Unavailable);
        }
    }

    #[test]
    fn a_key_nobody_said_how_it_is_paid_says_that_limits_do_not_count_it() {
        let row = describe(&Metadata::Unknown, &BalanceState::Pending, |_| None);
        assert_eq!((row.basis, row.detail.as_str()), ("Unknown", ""));
        assert_eq!(row.warning.as_deref(), Some(UNCOUNTED));
    }

    #[test]
    fn whole_units_do_not_pass_through_floating_point_or_machine_size() {
        assert_eq!(amount("1000", Unit::Request), "1,000 requests");
        assert_eq!(amount("01", Unit::Image), "1 image");
        assert_eq!(
            amount("999999999999999999999", Unit::Token),
            "999,999,999,999,999,999,999 tokens"
        );
        assert_eq!(amount("000001.2", Unit::Usd), "$1.20");
    }
}
