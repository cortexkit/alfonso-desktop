//! A monthly credit is a decision about the combined bill. A disputed
//! credit is already excluded from the discount; never adjust the total.

use super::computers::Computers;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::num::NonZeroU64;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Warning {
    pub month: String,
    pub keys: NonZeroU64,
}

/// Only all-computer reads on a service that offers the shared history
/// can request it. Reuse this choice on every page of a list.
pub fn request(scope: Computers, supported: bool, params: &mut Value) {
    if scope == Computers::All && supported {
        params["credit_history"] = "shared".into();
    }
}

/// Absence is an older reply, not confirmation that the list is empty.
pub(crate) fn read(value: Option<Value>) -> Result<Option<Vec<Warning>>, &'static str> {
    let Some(value) = value else { return Ok(None) };
    let rows: Vec<Warning> = serde_json::from_value(value).map_err(|_| "invalid credit warning")?;
    let mut months = BTreeSet::new();
    for row in &rows {
        let Some((year, month)) = row.month.split_once('-') else {
            return Err("invalid credit month");
        };
        if year.len() != 4
            || month.len() != 2
            || !year
                .bytes()
                .chain(month.bytes())
                .all(|b| b.is_ascii_digit())
            || !("01"..="12").contains(&month)
            || !months.insert(row.month.as_str())
        {
            return Err("invalid or repeated credit month");
        }
    }
    Ok(Some(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shared_credit_records_distinguish_disputes_and_incomplete_reports() {
        use super::super::report::{self, Grain, Grouping, Range};
        for (name, months, partial) in [
            ("empty-report", vec![], false),
            ("incomplete-computer", vec![], true),
            (
                "multi-month-report",
                vec![("2025-01", 1), ("2025-02", 2)],
                false,
            ),
        ] {
            let case: Value = serde_json::from_slice(
                &std::fs::read(format!(
                    "{}/../../fixtures/shared-credit-history-v1/{name}.json",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .unwrap(),
            )
            .unwrap();
            let ask = report::Request::new(Grain::Day, "UTC")
                .group_by(Grouping::Model, None)
                .computers(Computers::All)
                .range(Range {
                    from_ms: 1_736_942_400_000,
                    to_ms: case["params"]["to_ms"].as_i64().unwrap(),
                });
            let (op, params) =
                report::prepare_scoped(&ask.clone().with_shared_credit_history(true));
            assert_eq!(op.name(), case["method"].as_str().unwrap());
            assert_eq!(params, case["params"]);
            let mut legacy = case["params"].clone();
            legacy.as_object_mut().unwrap().remove("credit_history");
            assert_eq!(ask.params(), legacy);
            assert_eq!(ask.params().to_string(), json!(ask).to_string());
            legacy.as_object_mut().unwrap().remove("computers");
            let local = ask
                .computers(Computers::This)
                .with_shared_credit_history(true);
            assert_eq!(local.params(), legacy);
            assert_eq!(local.params().to_string(), json!(local).to_string());
            let answer =
                report::report_scoped(&serde_json::to_vec(&case).unwrap(), Computers::All).unwrap();
            let coverage = answer.coverage().unwrap();
            assert_eq!(coverage.partial(), partial);
            assert_eq!(
                coverage
                    .credit_warnings()
                    .unwrap()
                    .iter()
                    .map(|w| (w.month.as_str(), w.keys.get()))
                    .collect::<Vec<_>>(),
                months
            );
            if name == "multi-month-report" {
                assert_eq!(answer.report().totals[0].total_nanos, 70_000_000);
            }
        }
        // The separate compact Overview read has the same warning shape.
        let overview: Value = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/shared-credit-history-v1/disputed-overview.json"
        ))
        .unwrap();
        let warnings = read(Some(overview["result"]["credit_warnings"].clone()))
            .unwrap()
            .unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].keys.get(), 1);
        assert_eq!(warnings[0].month, "2025-01");
        assert_eq!(
            overview["result"]["current"]["totals"][0]["total_nanos"],
            12_000_000
        );
    }

    #[test]
    fn credit_history_is_an_explicit_fleet_read() {
        for (scope, supported) in [
            (Computers::This, true),
            (Computers::All, false),
            (Computers::This, false),
        ] {
            let mut params = json!({});
            request(scope, supported, &mut params);
            assert_eq!(params, json!({}));
        }
        let mut params = json!({"computers":"fleet"});
        request(Computers::All, true, &mut params);
        assert_eq!(params["credit_history"], "shared");
    }

    #[test]
    fn missing_empty_and_invalid_are_different() {
        assert_eq!(read(None), Ok(None));
        assert_eq!(read(Some(json!([]))), Ok(Some(vec![])));
        for invalid in [
            Value::Null,
            json!([{"month":"2025-01","keys":0}]),
            json!([{"month":"2025-13","keys":1}]),
            json!([{"month":"2025-01","keys":1},{"month":"2025-01","keys":1}]),
        ] {
            assert!(read(Some(invalid)).is_err());
        }
    }
}
