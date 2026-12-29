//! Recorded per-plan calibration, not a provider tariff or a routing decision.
//! Daily observations cover overlapping trailing seven-day UTC intervals;
//! neither their money nor their multiples should be added across days.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use subc_client_rs::SubcConsumer;

use super::Failure;
use crate::wire::{Op, full_read_options, request};

mod table;
pub use table::{Head, Point, Table, full_table, read_table, table};

/// Selects series interval ends in [from_ms, to_ms), without widening. Latest
/// heads are independent of this range. Astrocyte refuses negative starts and
/// ranges whose start is not before their end; there is no timezone member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    pub from_ms: i64,
    pub to_ms: i64,
}

impl Request {
    pub fn new(from_ms: i64, to_ms: i64) -> Self {
        Self { from_ms, to_ms }
    }

    pub fn params(&self) -> Value {
        json!(self)
    }

    pub fn table_params(&self) -> Value {
        json!({"from_ms": self.from_ms, "to_ms": self.to_ms, "view": "table"})
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Observation {
    pub quota_provider: String,
    /// Null identifies a pooled legacy or diagnostic row, not a named plan.
    #[serde(deserialize_with = "nullable")]
    pub plan: Option<String>,
    pub observation_id: i64,
    /// YYYY-MM-DD in UTC, ending the trailing interval at 00:00Z that day.
    pub observation_day: String,
    pub interval_start_ms: i64,
    pub interval_end_ms: i64,
    #[serde(deserialize_with = "nullable")]
    pub token_interval_start_ms: Option<i64>,
    #[serde(deserialize_with = "nullable")]
    pub token_interval_end_ms: Option<i64>,
    pub snapshot_at_ms: i64,
    /// Recurring fee over the whole observation interval, not clean exposure.
    pub fee_paid_nanos: i64,
    /// API list value retained in clean account-hours, not all scoped work.
    pub api_nanos: i64,
    /// Subscription cost of clean quota points, distinct from the whole fee.
    pub subscription_nanos: i64,
    /// Null means quota calibration is not established, never a zero price.
    /// Even a numeric value is not usable for routing unless eligible.
    #[serde(deserialize_with = "nullable")]
    pub multiplier: Option<f64>,
    /// Ancillary whole-fee ratio served by Astrocyte, not the routing divisor.
    /// Null means the ratio cannot be established; do not derive it from the
    /// clean-only api_nanos and the whole-interval fee_paid_nanos.
    #[serde(deserialize_with = "nullable")]
    pub fee_multiplier: Option<f64>,
    pub delta_percent: f64,
    pub low_resolution: bool,
    pub routing_eligible: bool,
    /// Preserve open-ended reason codes, including ones this app cannot name.
    pub eligibility_reasons: Vec<String>,
    pub error_deflating: String,
    pub error_inflating: String,
    /// Shares use all configured account-hours, including excluded hours.
    /// Exclusions overlap, so these fractions need not sum to one.
    pub clean_hours_share: f64,
    pub saturated_share: f64,
    pub gap_share: f64,
    pub unpriced_share: f64,
    pub unattributed_event_share: f64,
    pub zero_measurement_events: u64,
    pub missing_quantity_events: u64,
    pub unknown_quantity_measurements: u64,
    pub unconfigured_accounts: Vec<String>,
    pub source_backlog: Vec<String>,
    /// Which of the plan's limits this head measures. A plan can have
    /// several (all models each week, and one family of models each week),
    /// and Astrocyte keeps a head for each, so provider and plan alone don't
    /// name a head. One call can count against several limits, so heads of
    /// one plan are never added. Before Astrocyte kept a head per limit, a
    /// plan's one head named the counter it was measured against here.
    /// Defaults to none, for a reply that has no such member at all.
    #[serde(default)]
    pub window_pool_key: Option<String>,
    /// "all" when the limit counts every call on the plan, "subset" when
    /// it counts some models' calls only. Null on history from before scopes
    /// were stored; absent before limits had heads of their own, hence the
    /// default.
    #[serde(default)]
    pub pool_scope: Option<String>,
    /// The models a subset limit counts, as catalog ids. Null for an
    /// all-models limit and for a subset whose list isn't known; absent
    /// before limits had heads of their own, hence the default.
    #[serde(default)]
    pub pool_models: Option<Vec<String>>,
    /// How long the limit's period is. Absent before limits had heads of
    /// their own, hence the default.
    #[serde(default)]
    pub window_minutes: Option<u64>,
}

/// A recorded null is meaningful. Requiring the member keeps a missing or
/// renamed figure from silently becoming an unestablished calibration.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Report {
    /// Newest head per provider/plan, independent of the requested range.
    #[serde(deserialize_with = "observations")]
    pub latest: Vec<Observation>,
    /// Every head in range, including legacy pooled heads and plan heads.
    #[serde(deserialize_with = "observations")]
    pub series: Vec<Observation>,
}

pub fn report(body: &[u8]) -> Result<Report, Failure> {
    super::decode_reply(body)
}

/// Skip only unreadable entries, preserving the module's ordering. Logging no
/// field values keeps even malformed account or plan labels out of the log.
fn observations<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Observation>, D::Error> {
    let values = Vec::<Value>::deserialize(d)?;
    Ok(values
        .into_iter()
        .filter_map(|value| match serde_json::from_value::<Observation>(value) {
            Ok(row) => Some(row),
            Err(_) => {
                crate::log_line!("analytics: skipped unreadable multiplier observation");
                None
            }
        })
        .collect())
}

pub async fn read(consumer: &SubcConsumer, params: &Request) -> Result<Report, Failure> {
    let (target, identity, body) = request(Op::SpendMultiplierReport, &params.params());
    let bytes = crate::wire::call(consumer, target, identity, body, full_read_options())
        .await
        .map_err(|error| Failure::from_call(&error))?;
    report(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_with_two_limits_has_a_head_for_each_and_an_older_reply_has_none_named() {
        let reply = report(include_bytes!(
            "../../../../../fixtures/spend-multiplier-report-v3/pool-heads.json"
        ))
        .unwrap();
        assert_eq!(reply.latest.len(), 6, "no head is unreadable");
        assert_eq!(reply.series.len(), 8);
        let claude: Vec<_> = reply
            .latest
            .iter()
            .filter(|head| head.plan.as_deref() == Some("anthropic/max_20x"))
            .map(|head| {
                (
                    head.window_pool_key.as_deref(),
                    head.pool_scope.as_deref(),
                    head.pool_models.as_deref(),
                    head.window_minutes,
                    head.fee_multiplier,
                )
            })
            .collect();
        let fable = ["anthropic/fable".to_string()];
        assert_eq!(
            claude,
            [
                (
                    Some("extra:5:Fable"),
                    Some("subset"),
                    Some(&fable[..]),
                    Some(10080),
                    Some(1.0)
                ),
                (Some("primary"), Some("all"), None, Some(10080), Some(2.0)),
            ]
        );
        // A limit that has not been measured is a head with no figures.
        let preview = &reply.latest[2];
        assert_eq!(
            preview.window_pool_key.as_deref(),
            Some("extra:14:Gemini Preview")
        );
        assert_eq!((preview.fee_multiplier, preview.multiplier), (None, None));
        // History from before scopes were stored names its limit and no scope.
        let legacy = report(include_bytes!(
            "../../../../../fixtures/spend-multiplier-report-v3/legacy-only.json"
        ))
        .unwrap();
        assert!(legacy.latest.is_empty());
        assert_eq!(legacy.series[0].window_pool_key.as_deref(), Some("primary"));
        assert_eq!(legacy.series[0].pool_scope, None);
        // A reply from before limits had heads of their own names the one
        // counter its figure was measured against, and no scope or models.
        let older = report(include_bytes!(
            "../../../../../fixtures/spend-multiplier-report-v1/routing-eligible.json"
        ))
        .unwrap();
        assert_eq!(older.latest[0].window_pool_key.as_deref(), Some("primary"));
        assert_eq!(older.latest[0].pool_scope, None);
        assert_eq!(older.latest[0].pool_models, None);
    }

    macro_rules! sample {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../../../fixtures/spend-multiplier-report-v1/",
                $name,
                ".json"
            ))
        };
    }

    #[test]
    fn quota_unestablished_is_null_not_zero_or_absent_and_keeps_reasons() {
        let reply = report(sample!("quota-unestablished")).unwrap();
        assert_eq!(reply.latest.len(), 1);
        assert_eq!(reply.series.len(), 2);
        let row = &reply.latest[0];
        assert_eq!(row.quota_provider, "claude");
        assert_eq!(row.plan.as_deref(), Some("synthetic/quota-unknown"));
        assert_eq!(row.fee_paid_nanos, 7_000_000_000);
        assert_eq!(row.api_nanos, 0);
        assert_eq!(row.subscription_nanos, 0);
        assert_eq!(row.multiplier, None);
        assert_eq!(row.fee_multiplier, Some(1.0));
        assert!(row.low_resolution);
        assert!(!row.routing_eligible);
        assert_eq!(
            row.eligibility_reasons,
            [
                "insufficient_clean_hours",
                "insufficient_points",
                "insufficient_stability_days",
                "nonpositive_ratio"
            ]
        );
        assert!(reply.series.iter().all(|point| point.multiplier.is_none()));
        assert_eq!(reply.series[0].observation_day, "1970-01-09");
        assert_eq!(reply.series[1].observation_day, "1970-01-10");

        let mut frame: Value = serde_json::from_slice(sample!("quota-unestablished")).unwrap();
        frame["result"]["latest"][0]["multiplier"] = json!(0.0);
        assert_eq!(
            report(&serde_json::to_vec(&frame).unwrap()).unwrap().latest[0].multiplier,
            Some(0.0)
        );
        frame["result"]["latest"][0]
            .as_object_mut()
            .unwrap()
            .remove("multiplier");
        let changed = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert!(changed.latest.is_empty());
        assert_eq!(changed.series, reply.series);
    }

    #[test]
    fn low_resolution_keeps_the_descriptive_ratio_and_eligibility_reason() {
        let reply = report(sample!("low-resolution")).unwrap();
        assert_eq!(reply.latest.len(), 1);
        assert_eq!(reply.series.len(), 2);
        let row = &reply.latest[0];
        assert_eq!(row.plan.as_deref(), Some("synthetic/sparse"));
        assert_eq!(row.fee_paid_nanos, 7_000_000_000);
        assert_eq!(row.api_nanos, 7_000_000_000);
        assert_eq!(row.subscription_nanos, 367_500_000);
        assert_eq!(row.fee_multiplier, Some(1.0));
        assert_eq!(row.multiplier, Some(19.047619047619047));
        assert_eq!(row.delta_percent, 5.25);
        assert!(row.low_resolution);
        assert!(!row.routing_eligible);
        assert_eq!(row.eligibility_reasons, ["insufficient_points"]);
        assert!(row.error_deflating.starts_with("Reads low:"));
        assert!(
            row.error_inflating
                .starts_with("Estimate, not a marginal tariff.")
        );
        assert_eq!(reply.series[0].observation_day, "1970-01-09");
        assert_eq!(reply.series[0].multiplier, Some(19.047619047619047));
    }

    #[test]
    fn routing_eligible_keeps_exact_fees_worth_and_utc_daily_values() {
        let reply = report(sample!("routing-eligible")).unwrap();
        assert_eq!(reply.latest.len(), 1);
        assert_eq!(reply.series.len(), 2);
        let row = &reply.latest[0];
        assert_eq!(row.quota_provider, "codex");
        assert_eq!(row.plan.as_deref(), Some("synthetic/steady"));
        assert_eq!(row.observation_id, 2);
        assert_eq!(row.observation_day, "1970-01-10");
        assert_eq!(row.fee_paid_nanos, 7_000_000_000);
        assert_eq!(row.api_nanos, 7_000_000_000);
        assert_eq!(row.subscription_nanos, 2_940_000_000);
        assert_eq!(row.fee_multiplier, Some(1.0));
        assert_eq!(row.multiplier, Some(2.380952380952381));
        assert_eq!(row.delta_percent, 42.0);
        assert!(!row.low_resolution);
        assert!(row.routing_eligible);
        assert!(row.eligibility_reasons.is_empty());
        assert_eq!(row.clean_hours_share, 1.0);
        assert_eq!(row.gap_share, 0.0);
        assert_eq!(row.unknown_quantity_measurements, 0);
        assert_eq!(reply.series[0].observation_day, "1970-01-09");
        assert_eq!(reply.series[0].interval_end_ms, 691_200_000);
        assert_eq!(reply.series[0].fee_multiplier, Some(1.0));
        assert_eq!(reply.series[0].multiplier, Some(2.380952380952381));
        assert_eq!(reply.series[1], *row);
    }

    #[test]
    fn narrow_range_selects_interval_ends_without_changing_latest() {
        let reply = report(sample!("narrow-range")).unwrap();
        let broad = report(sample!("routing-eligible")).unwrap();
        assert_eq!(reply.latest, broad.latest);
        assert_eq!(reply.series.len(), 1);
        assert_eq!(reply.series[0], broad.series[0]);
        let point = &reply.series[0];
        assert_eq!(point.observation_day, "1970-01-09");
        assert_eq!(point.interval_start_ms, 86_400_000);
        assert_eq!(point.interval_end_ms, 691_200_000);
        assert_eq!(point.token_interval_start_ms, Some(86_400_000));
        assert_eq!(point.token_interval_end_ms, Some(691_200_000));
        let params = Request::new(691_200_000, 691_200_001);
        assert_eq!(point.interval_end_ms, params.from_ms);
        assert!(point.interval_end_ms < params.to_ms);
        assert!(reply.latest[0].interval_end_ms >= params.to_ms);
    }

    #[test]
    fn bare_and_double_wrapped_successes_are_unreadable() {
        let frame: Value = serde_json::from_slice(sample!("routing-eligible")).unwrap();
        for wrong in [&frame["result"], &json!({"result": frame})] {
            assert!(matches!(
                report(&serde_json::to_vec(wrong).unwrap()),
                Err(Failure::Unreadable(_))
            ));
        }
    }

    #[test]
    fn unreadable_plan_entries_and_series_points_keep_their_neighbours() {
        let mut frame: Value = serde_json::from_slice(sample!("routing-eligible")).unwrap();
        let good = frame["result"]["latest"][0].clone();
        for key in ["latest", "series"] {
            let mut bad = good.clone();
            bad["fee_paid_nanos"] = json!("unknown");
            let mut later = good.clone();
            later["observation_id"] = json!(3);
            frame["result"][key] = json!([good, bad, later]);
        }
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        for rows in [&reply.latest, &reply.series] {
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].observation_id, 2);
            assert_eq!(rows[1].observation_id, 3);
            assert_eq!(rows[0].api_nanos, 7_000_000_000);
        }
    }

    #[test]
    fn unknown_members_and_reason_codes_leave_both_arrays_readable() {
        let mut frame: Value = serde_json::from_slice(sample!("routing-eligible")).unwrap();
        for key in ["latest", "series"] {
            for row in frame["result"][key].as_array_mut().unwrap() {
                row["future_quality"] = json!({"nested": [null, 1, "unknown"]});
                row["eligibility_reasons"] = json!(["future_reason"]);
            }
        }
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert_eq!(reply.latest.len(), 1);
        assert_eq!(reply.series.len(), 2);
        for row in reply.latest.iter().chain(&reply.series) {
            assert_eq!(row.plan.as_deref(), Some("synthetic/steady"));
            assert_eq!(row.eligibility_reasons, ["future_reason"]);
            assert_eq!(row.fee_multiplier, Some(1.0));
        }
    }

    #[test]
    fn required_arrays_and_figures_never_become_empty_or_zero_by_default() {
        let frame: Value = serde_json::from_slice(sample!("routing-eligible")).unwrap();
        for key in ["latest", "series"] {
            for replacement in [None, Some(Value::Null), Some(json!({}))] {
                let mut changed = frame.clone();
                match replacement {
                    None => {
                        changed["result"].as_object_mut().unwrap().remove(key);
                    }
                    Some(value) => changed["result"][key] = value,
                }
                assert!(matches!(
                    report(&serde_json::to_vec(&changed).unwrap()),
                    Err(Failure::Unreadable(_))
                ));
            }
        }
        for key in [
            "plan",
            "fee_multiplier",
            "fee_paid_nanos",
            "api_nanos",
            "low_resolution",
            "eligibility_reasons",
        ] {
            let mut changed = frame.clone();
            changed["result"]["latest"][0]
                .as_object_mut()
                .unwrap()
                .remove(key);
            let reply = report(&serde_json::to_vec(&changed).unwrap()).unwrap();
            assert!(reply.latest.is_empty(), "missing {key}");
            assert_eq!(reply.series.len(), 2);
        }
        let empty = report(br#"{"result":{"latest":[],"series":[]}}"#).unwrap();
        assert!(empty.latest.is_empty() && empty.series.is_empty());
    }

    #[test]
    fn nullable_plan_and_fee_ratio_remain_distinct_from_empty_and_zero() {
        let mut frame: Value = serde_json::from_slice(sample!("routing-eligible")).unwrap();
        frame["result"]["latest"][0]["plan"] = Value::Null;
        frame["result"]["latest"][0]["fee_multiplier"] = Value::Null;
        frame["result"]["latest"][0]["token_interval_start_ms"] = Value::Null;
        frame["result"]["latest"][0]["token_interval_end_ms"] = Value::Null;
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert_eq!(reply.latest[0].plan, None);
        assert_eq!(reply.latest[0].fee_multiplier, None);
        assert_eq!(reply.latest[0].token_interval_start_ms, None);
        assert_eq!(reply.latest[0].token_interval_end_ms, None);
        frame["result"]["latest"][0]["plan"] = json!("");
        frame["result"]["latest"][0]["fee_multiplier"] = json!(0.0);
        frame["result"]["latest"][0]["api_nanos"] = json!(9_007_199_254_740_993_i64);
        let reply = report(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert_eq!(reply.latest[0].plan.as_deref(), Some(""));
        assert_eq!(reply.latest[0].fee_multiplier, Some(0.0));
        assert_eq!(reply.latest[0].api_nanos, 9_007_199_254_740_993);
    }

    #[test]
    fn refusal_keeps_its_code_and_message() {
        assert_eq!(
            report(br#"{"error":{"code":"invalid_range","message":"start must precede end"}}"#),
            Err(Failure::Refused {
                code: "invalid_range".into(),
                message: "start must precede end".into(),
                detail: None,
            })
        );
    }

    #[test]
    fn request_builder_names_only_the_contract_range_and_routes_to_astrocyte() {
        let params = Request::new(0, 777_600_001).params();
        assert_eq!(params, json!({"from_ms": 0, "to_ms": 777_600_001}));
        assert_eq!(
            Request::new(-1, 0).params(),
            json!({"from_ms": -1, "to_ms": 0})
        );
        let (_, _, body) = request(Op::SpendMultiplierReport, &params);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"method": "spend.multiplier.report", "params": params})
        );
        assert_eq!(Op::SpendMultiplierReport.module(), "astrocyte");
        assert_eq!(Op::SpendMultiplierReport.target(), Op::SpendReport.target());
    }
}
