//! Astrocyte's recorded spend and quota history, without making a provider request.
//! Percentages are readings, not spend: they may exceed 100, and missing
//! buckets must stay gaps rather than being drawn as zero use.

pub mod computers;
pub mod credit_history;
pub mod first_recorded;
pub mod multiplier;
pub mod report;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, full_read_options, request};
use computers::{Computers, Coverage, scoped_result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Grain {
    Hour,
    Day,
}

/// Astrocyte widens this half-open range outward to whole UTC buckets before
/// enforcing its caps: 31 days for hours, 400 days for days. In particular,
/// an unaligned 31-day hourly range is too large after widening. No timezone
/// is sent because this read only supports UTC. An omitted filter means all
/// providers; an empty one is sent as empty so Astrocyte can refuse it.
pub fn params(from_ms: i64, to_ms: i64, grain: Grain, quota_providers: Option<&[String]>) -> Value {
    let mut params = json!({"from_ms": from_ms, "to_ms": to_ms, "grain": grain});
    if let Some(providers) = quota_providers {
        params["quota_providers"] = json!(providers);
    }
    params
}

pub fn params_scoped(
    from_ms: i64,
    to_ms: i64,
    grain: Grain,
    quota_providers: Option<&[String]>,
    computers: Computers,
) -> Value {
    let mut params = params(from_ms, to_ms, grain, quota_providers);
    if computers == Computers::All {
        params["computers"] = json!("fleet");
    }
    params
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct History {
    #[serde(deserialize_with = "windows")]
    pub windows: Vec<Window>,
    /// Earliest reading among the selected providers, even outside the range
    /// or from a provider with no window in this reply; None means none exists.
    pub earliest_sample_ms: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Window {
    pub quota_provider: String,
    pub account: Option<String>,
    /// Account-less readings carry their recorded credential instead.
    pub credential: Option<String>,
    pub pool: String,
    /// Length on the last selected reading, not necessarily earlier ones.
    pub window_minutes: Option<u64>,
    pub buckets: Vec<Bucket>,
    pub resets: Vec<Reset>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScopedWindow {
    /// An included computer from the same reply in All; absent in This.
    pub computer: Option<String>,
    pub window: Window,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScopedHistory {
    windows: Vec<ScopedWindow>,
    earliest_sample_ms: Option<i64>,
    computers: Computers,
    coverage: Option<Coverage<()>>,
}

impl ScopedHistory {
    pub fn windows(&self) -> &[ScopedWindow] {
        &self.windows
    }

    /// The earliest sample reported for the selected providers, as in `History`.
    pub fn earliest_sample_ms(&self) -> Option<i64> {
        self.earliest_sample_ms
    }

    pub fn computers(&self) -> Computers {
        self.computers
    }

    pub fn coverage(&self) -> Option<&Coverage<()>> {
        self.coverage.as_ref()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Bucket {
    pub start_ms: i64,
    /// Raw percent when recorded, otherwise normalized; never clamped to 100.
    pub used_percent_max: f64,
    pub samples: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Reset {
    /// Later reading in a drop, which can follow a reading before the range.
    pub at_ms: i64,
    pub from_percent: f64,
    pub to_percent: f64,
}

/// Keep the module's refusal code apart from unreadable replies and transport
/// failures so the eventual view can choose words without parsing a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Damaged(super::DamagedRead),
    Refused {
        code: String,
        message: String,
        detail: Option<Value>,
    },
    Unreadable(String),
    Transport(String),
}

impl Failure {
    pub fn from_call(error: &CallError) -> Self {
        if let Some(damage) = super::DamagedRead::from_call("astrocyte", error) {
            return Self::Damaged(damage);
        }
        match error {
            CallError::Module(refusal) => Self::Refused {
                code: refusal.code.clone(),
                message: refusal.message.clone(),
                detail: refusal.detail.clone(),
            },
            // Scoped reports and quota history return this error directly
            // to the pane. Keep transport details in the connection log.
            other => Self::Transport(super::out_of_reach("astrocyte", other)),
        }
    }

    pub fn damage(&self) -> Option<&super::DamagedRead> {
        match self {
            Self::Damaged(damage) => Some(damage),
            _ => None,
        }
    }
}

/// Successes require Astrocyte's live `result` wrapper, which the pinned
/// samples also carry. A bare success is not another accepted wire format.
pub fn history(body: &[u8]) -> Result<History, Failure> {
    decode_reply(body)
}

pub fn history_scoped(body: &[u8], computers: Computers) -> Result<ScopedHistory, Failure> {
    let mut result = scoped_result(body)?;
    let member = result
        .as_object_mut()
        .and_then(|map| map.remove("computers"));
    let coverage = Coverage::decode_quota(computers, member)
        .map_err(|_| Failure::Unreadable("invalid computer coverage".into()))?;
    let (windows, earliest_sample_ms) = if let Some(coverage) = &coverage {
        #[derive(Deserialize)]
        struct FleetHistory {
            windows: Vec<Value>,
            earliest_sample_ms: Option<i64>,
        }

        let history: FleetHistory = serde_json::from_value(result)
            .map_err(|error| Failure::Unreadable(error.to_string()))?;
        let windows = history
            .windows
            .into_iter()
            .filter_map(|mut value| {
                // Validate membership only for readable windows, using the ID
                // from the same element so a skipped series cannot shift IDs.
                let computer = value.as_object_mut().and_then(|map| map.remove("computer"));
                let window = decode_window(value)?;
                Some(match computer {
                    Some(Value::String(computer)) if coverage.includes(&computer) => {
                        Ok(ScopedWindow {
                            computer: Some(computer),
                            window,
                        })
                    }
                    _ => Err(Failure::Unreadable(
                        "quota series has no included computer".into(),
                    )),
                })
            })
            .collect::<Result<_, _>>()?;
        (windows, history.earliest_sample_ms)
    } else {
        let history: History = serde_json::from_value(result)
            .map_err(|error| Failure::Unreadable(error.to_string()))?;
        let windows = history
            .windows
            .into_iter()
            .map(|window| ScopedWindow {
                computer: None,
                window,
            })
            .collect();
        (windows, history.earliest_sample_ms)
    };
    Ok(ScopedHistory {
        windows,
        earliest_sample_ms,
        computers,
        coverage,
    })
}

fn decode_reply<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Failure> {
    #[derive(Deserialize)]
    struct ErrorBody {
        code: String,
        message: String,
        detail: Option<Value>,
    }
    #[derive(Deserialize)]
    struct Refused {
        error: ErrorBody,
    }
    if let Ok(refused) = serde_json::from_slice::<Refused>(body) {
        return Err(Failure::Refused {
            code: refused.error.code,
            message: refused.error.message,
            detail: refused.error.detail,
        });
    }
    super::decode(body).map_err(|error| Failure::Unreadable(error.to_string()))
}

fn windows<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Window>, D::Error> {
    let values = Vec::<Value>::deserialize(d)?;
    Ok(values.into_iter().filter_map(decode_window).collect())
}

/// An unreadable series cannot erase its readable neighbours. Log only the
/// error, not account or credential values.
fn decode_window(value: Value) -> Option<Window> {
    match serde_json::from_value(value) {
        Ok(window) => Some(window),
        Err(error) => {
            crate::log_line!("analytics: skipped unreadable quota series: {error}");
            None
        }
    }
}

pub async fn read(
    consumer: &SubcConsumer,
    from_ms: i64,
    to_ms: i64,
    grain: Grain,
    quota_providers: Option<&[String]>,
) -> Result<History, Failure> {
    let params = params(from_ms, to_ms, grain, quota_providers);
    let (target, identity, body) = request(Op::SpendQuotaHistory, &params);
    let bytes = super::call(consumer, target, identity, body, full_read_options())
        .await
        .map_err(|error| Failure::from_call(&error))?;
    history(&bytes)
}

pub(crate) fn prepare_scoped(
    from_ms: i64,
    to_ms: i64,
    grain: Grain,
    quota_providers: Option<&[String]>,
    computers: Computers,
) -> (Op, Value) {
    (
        Op::SpendQuotaHistory,
        params_scoped(from_ms, to_ms, grain, quota_providers, computers),
    )
}

pub async fn read_scoped(
    consumer: &SubcConsumer,
    from_ms: i64,
    to_ms: i64,
    grain: Grain,
    quota_providers: Option<&[String]>,
    computers: Computers,
) -> Result<ScopedHistory, Failure> {
    let (op, params) = prepare_scoped(from_ms, to_ms, grain, quota_providers, computers);
    let (target, identity, body) = request(op, &params);
    let bytes = super::call(consumer, target, identity, body, full_read_options())
        .await
        .map_err(|error| Failure::from_call(&error))?;
    history_scoped(&bytes, computers)
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! sample {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../../fixtures/analytics-quota-history-v1/",
                $name,
                ".json"
            ))
        };
    }

    #[test]
    fn hourly_history_keeps_windows_raw_percents_and_predecessor_reset() {
        let reply = history(sample!("history-hour")).unwrap();
        assert_eq!(reply.earliest_sample_ms, Some(-1));
        assert_eq!(reply.windows.len(), 3);
        let primary = &reply.windows[0];
        assert_eq!(primary.quota_provider, "claude");
        assert_eq!(primary.account.as_deref(), Some("synthetic-account"));
        assert_eq!(primary.credential, None);
        assert_eq!(primary.pool, "primary");
        assert_eq!(primary.window_minutes, Some(300));
        assert_eq!(
            primary.buckets,
            vec![Bucket {
                start_ms: 0,
                used_percent_max: 142.0,
                samples: 2,
            }]
        );
        assert_eq!(
            primary.resets,
            vec![Reset {
                at_ms: 0,
                from_percent: 197.0,
                to_percent: 103.0,
            }]
        );
        let secondary = &reply.windows[1];
        assert_eq!(secondary.quota_provider, "claude");
        assert_eq!(secondary.account.as_deref(), Some("synthetic-account"));
        assert_eq!(secondary.pool, "secondary");
        assert_eq!(secondary.window_minutes, Some(10080));
        assert_eq!(secondary.buckets[0].used_percent_max, 65.0);
        assert!(secondary.resets.is_empty());
        let credential = &reply.windows[2];
        assert_eq!(credential.quota_provider, "codex");
        assert_eq!(credential.account, None);
        assert_eq!(
            credential.credential.as_deref(),
            Some("synthetic-credential")
        );
        assert_eq!(credential.pool, "primary");
        assert_eq!(credential.buckets[0].samples, 1);
        assert_eq!(credential.buckets[0].used_percent_max, 12.0);
    }

    #[test]
    fn daily_history_keeps_filtered_earliest_and_account_less_credential() {
        let reply = history(sample!("history-day-credential")).unwrap();
        assert_eq!(reply.earliest_sample_ms, Some(0));
        assert_eq!(
            reply.windows,
            vec![Window {
                quota_provider: "codex".into(),
                account: None,
                credential: Some("synthetic-credential".into()),
                pool: "primary".into(),
                window_minutes: Some(300),
                buckets: vec![Bucket {
                    start_ms: 0,
                    used_percent_max: 12.0,
                    samples: 1,
                }],
                resets: vec![],
            }]
        );
    }

    #[test]
    fn every_refusal_keeps_astrocytes_code_and_message() {
        let refusals: &[(&[u8], &str)] = &[
            (sample!("invalid-range"), "invalid_range"),
            (sample!("hour-range-too-large"), "range_too_large"),
            (sample!("day-range-too-large"), "range_too_large"),
            (sample!("invalid-filter"), "invalid_filter"),
            (sample!("malformed-member"), "malformed"),
            (sample!("malformed-grain"), "malformed"),
            (sample!("malformed-required"), "malformed"),
        ];
        for (body, expected_code) in refusals {
            let Err(Failure::Refused { code, message, .. }) = history(body) else {
                panic!("expected refusal {expected_code}");
            };
            assert_eq!(code, *expected_code);
            assert!(!message.is_empty());
        }
        assert_eq!(
            history(sample!("invalid-filter")),
            Err(Failure::Refused {
                code: "invalid_filter".into(),
                message: "quota_providers must not be empty".into(),
                detail: None,
            })
        );
    }

    #[test]
    fn a_bare_or_double_wrapped_success_is_refused() {
        let frame: Value = serde_json::from_slice(sample!("history-hour")).unwrap();
        for wrong in [&frame["result"], &json!({"result": frame})] {
            assert!(matches!(
                history(&serde_json::to_vec(wrong).unwrap()),
                Err(Failure::Unreadable(_))
            ));
        }
    }

    #[test]
    fn an_unreadable_series_leaves_its_readable_neighbours() {
        let mut frame: Value = serde_json::from_slice(sample!("history-hour")).unwrap();
        frame["result"]["windows"][1]["buckets"][0]["samples"] = json!("unknown");
        let reply = history(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert_eq!(reply.windows.len(), 2);
        assert_eq!(reply.windows[0].pool, "primary");
        assert_eq!(reply.windows[0].resets[0].from_percent, 197.0);
        assert_eq!(reply.windows[1].quota_provider, "codex");
        assert_eq!(reply.earliest_sample_ms, Some(-1));
    }

    #[test]
    fn absent_and_null_optional_members_do_not_become_zero() {
        let mut frame: Value = serde_json::from_slice(sample!("history-day-credential")).unwrap();
        frame["result"]
            .as_object_mut()
            .unwrap()
            .remove("earliest_sample_ms");
        let window = frame["result"]["windows"][0].as_object_mut().unwrap();
        window.remove("account");
        window.remove("window_minutes");
        let reply = history(&serde_json::to_vec(&frame).unwrap()).unwrap();
        assert_eq!(reply.earliest_sample_ms, None);
        assert_eq!(reply.windows[0].account, None);
        assert_eq!(reply.windows[0].window_minutes, None);
        frame["result"]["earliest_sample_ms"] = Value::Null;
        frame["result"]["windows"][0]["window_minutes"] = Value::Null;
        assert_eq!(
            history(&serde_json::to_vec(&frame).unwrap()).unwrap(),
            reply
        );
    }

    #[test]
    fn a_missing_or_unreadable_windows_array_is_not_an_empty_history() {
        for result in [json!({}), json!({"windows": null}), json!({"windows": {}})] {
            assert!(matches!(
                history(&serde_json::to_vec(&json!({"result": result})).unwrap()),
                Err(Failure::Unreadable(_))
            ));
        }
        let reply = history(br#"{"result":{"windows":[],"earliest_sample_ms":null}}"#).unwrap();
        assert!(reply.windows.is_empty());
        assert_eq!(reply.earliest_sample_ms, None);
    }

    #[test]
    fn request_names_only_the_contract_params_and_routes_like_runs() {
        let providers = vec!["claude".into()];
        let hourly = params(0, 3_600_000, Grain::Hour, Some(&providers));
        assert_eq!(
            hourly,
            json!({
                "from_ms": 0, "to_ms": 3_600_000, "grain": "hour",
                "quota_providers": ["claude"]
            })
        );
        assert_eq!(
            params(1, 86_400_001, Grain::Day, None),
            json!({"from_ms": 1, "to_ms": 86_400_001, "grain": "day"})
        );
        assert_eq!(
            params(0, 1, Grain::Hour, Some(&[]))["quota_providers"],
            json!([])
        );
        assert_eq!(Op::SpendQuotaHistory.module(), Op::UsageRunsList.module());
        assert_eq!(Op::SpendQuotaHistory.target(), Op::UsageRunsList.target());
        let (_, _, body) = request(Op::SpendQuotaHistory, &hourly);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"method": "spend.quota.history", "params": hourly})
        );
    }

    #[test]
    fn quota_fleet_scoped_preparation_keeps_range_and_provider_filters() {
        use subc_protocol::RouteTarget;

        // Synthetic requests exercise omitted, populated and empty filters.
        let providers = ["claude".into(), "codex".into()];
        for (filter, expected_filter) in [
            (None, None),
            (Some(providers.as_slice()), Some(json!(["claude", "codex"]))),
            (Some(&[][..]), Some(json!([]))),
        ] {
            for computers in [Computers::This, Computers::All] {
                let (op, params) = prepare_scoped(1, 86_400_001, Grain::Day, filter, computers);
                assert!(matches!(op, Op::SpendQuotaHistory));
                let (target, _, bytes) = request(op, &params);
                assert_eq!(
                    target,
                    RouteTarget::ManagementSurface {
                        module_id: "astrocyte".into(),
                    }
                );
                let mut expected = json!({"from_ms": 1, "to_ms": 86_400_001, "grain": "day"});
                if let Some(filter) = &expected_filter {
                    expected["quota_providers"] = filter.clone();
                }
                if computers == Computers::All {
                    expected["computers"] = json!("fleet");
                }
                assert_eq!(
                    serde_json::from_slice::<Value>(&bytes).unwrap(),
                    json!({"method": "spend.quota.history", "params": expected})
                );
            }
        }
    }
}
