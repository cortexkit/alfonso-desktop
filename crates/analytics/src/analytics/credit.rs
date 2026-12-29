//! Credit used beyond a subscription is already in the cost. The breakdown
//! is before refunds and allowances, so it can exceed the net charge. Never
//! subtract it to infer a balance or add it to the cost again.

use crate::model::money;
use crate::wire::analytics::report::Report;
use crate::wire::paid_extras::PaidExtras;

const LABEL: &str = "Paid credit before adjustments";

fn amount(extra: PaidExtras, currency: Option<&str>) -> String {
    let mut parts = Vec::new();
    // Zero known charges do not mean a call was free. A report without
    // a currency cannot be labelled in dollars either.
    if let Some(unit) = currency.filter(|s| !s.is_empty())
        && (extra.nanos != 0 || extra.unpriced_calls == 0)
    {
        let total = money(unit, extra.nanos);
        parts.push(if extra.estimated_calls == 0 {
            total
        } else if extra.estimated_nanos == extra.nanos {
            format!("{total} estimated")
        } else if extra.estimated_nanos > 0 {
            format!("{total} ({} estimated)", money(unit, extra.estimated_nanos))
        } else {
            total
        });
    }
    if extra.estimated_calls > 0
        && (parts.is_empty() || extra.estimated_nanos == 0 && extra.nanos > 0)
    {
        parts.push(match extra.estimated_calls {
            1 => "1 estimated call".into(),
            n => format!("{n} estimated calls"),
        });
    }
    if extra.unpriced_calls > 0 {
        parts.push(match extra.unpriced_calls {
            1 => "1 call not fully priced".into(),
            n => format!("{n} calls not fully priced"),
        });
    }
    if parts.is_empty() {
        return "amount unavailable".into();
    }
    parts.join(", ")
}

/// Each total has its own currency. Summing the chart rows instead would
/// lose calls from days the chart doesn't show.
pub(super) fn report_note(report: &Report) -> Option<String> {
    let parts: Vec<_> = report
        .totals
        .iter()
        .filter_map(|total| Some(amount(total.paid_extras?, total.currency.as_deref())))
        .collect();
    (!parts.is_empty()).then(|| format!("{LABEL}: {}", parts.join(" · ")))
}

/// Runs and budgets report only the US dollar breakdown.
pub fn dollars(extra: PaidExtras) -> String {
    format!("{LABEL}: {}", amount(extra, Some("USD")))
}

pub fn periods(day: Option<PaidExtras>, month: Option<PaidExtras>) -> Option<String> {
    let value = |extra| amount(extra, Some("USD"));
    Some(match (day, month) {
        (None, None) => return None,
        (Some(d), Some(m)) if d == m => format!("{LABEL} today and this month: {}", value(d)),
        (Some(d), Some(m)) => format!("{LABEL}: today {} · this month {}", value(d), value(m)),
        (Some(d), None) => format!("{LABEL} today: {}", value(d)),
        (None, Some(m)) => format!("{LABEL} this month: {}", value(m)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> PaidExtras {
        PaidExtras {
            calls: 8,
            nanos: 166_000_000,
            estimated_calls: 5,
            estimated_nanos: 102_000_000,
            unpriced_calls: 2,
        }
    }

    #[test]
    fn paid_credit_marks_only_the_estimated_part_of_the_known_amount() {
        assert_eq!(
            dollars(example()),
            "Paid credit before adjustments: $0.17 ($0.10 estimated), 2 calls not fully priced"
        );
        let zero = PaidExtras {
            nanos: 0,
            estimated_nanos: 0,
            ..example()
        };
        assert!(!dollars(zero).contains("$0.00"));
        assert!(dollars(zero).contains("5 estimated calls"));
        assert_eq!(
            amount(
                PaidExtras {
                    unpriced_calls: 0,
                    estimated_calls: 0,
                    ..zero
                },
                Some("EUR")
            ),
            "EUR 0.00"
        );
        assert!(periods(None, None).is_none());
        assert!(!periods(None, Some(example())).unwrap().contains("today"));
    }

    #[test]
    fn paid_credit_keeps_the_original_currencies_and_net_cost() {
        let sample: serde_json::Value =
            serde_json::from_slice(fixture_bytes!("paid-extras-v1-pretag/spend-report.json"))
                .unwrap();
        let report =
            crate::wire::analytics::report::report(&serde_json::to_vec(&sample["reply"]).unwrap())
                .unwrap();
        let note = report_note(&report).unwrap();
        assert!(note.contains("EUR 0.04 estimated"));
        assert!(note.contains("$0.18 ($0.10 estimated)"));
        let totals = super::super::spend::totals(&report);
        assert_eq!(totals.paid["USD"], 165_000_000);
        assert_eq!(totals.paid["EUR"], 43_000_000);
    }
}
