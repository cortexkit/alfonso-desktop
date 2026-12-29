//! Plans needs the current limits and one fee multiple per day, not the
//! account evidence behind each measurement. The two arrays have different
//! shapes: reading both as full observations would silently lose every row.

use super::{Failure, Request, nullable, report};
use crate::wire::{Op, full_read_options, request};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;
use subc_client_rs::SubcConsumer;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Head {
    pub quota_provider: String,
    #[serde(deserialize_with = "nullable")]
    pub plan: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub window_pool_key: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub pool_scope: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub pool_models: Option<Vec<String>>,
    #[serde(deserialize_with = "nullable")]
    pub window_minutes: Option<u64>,
    pub fee_paid_nanos: i64,
    #[serde(deserialize_with = "nullable")]
    pub fee_multiplier: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    pub multiplier: Option<f64>,
    pub low_resolution: bool,
    pub eligibility_reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Point {
    pub quota_provider: String,
    #[serde(deserialize_with = "nullable")]
    pub plan: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub window_pool_key: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub pool_scope: Option<String>,
    pub observation_day: String,
    #[serde(deserialize_with = "nullable")]
    pub fee_multiplier: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Table {
    #[serde(deserialize_with = "rows")]
    pub latest: Vec<Head>,
    #[serde(deserialize_with = "rows")]
    pub series: Vec<Point>,
}

fn rows<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    let rows = Vec::<Value>::deserialize(d)?;
    let count = rows.len();
    let read: Vec<_> = rows
        .into_iter()
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect();
    if read.len() != count {
        crate::log_line!(
            "analytics: skipped {} unreadable plan rows",
            count - read.len()
        );
        if read.is_empty() {
            return Err(serde::de::Error::custom("no readable plan rows"));
        }
    }
    Ok(read)
}

pub fn table(body: &[u8]) -> Result<Table, Failure> {
    super::super::decode_reply(body)
}

/// Older Spending Trackers reject `view`. Keep their original decoder so
/// that absent scope fields retain their meaning on those versions only.
pub fn full_table(body: &[u8]) -> Result<Table, Failure> {
    report(body).map(Table::from)
}

impl From<super::Report> for Table {
    fn from(full: super::Report) -> Self {
        Table {
            latest: full
                .latest
                .into_iter()
                .map(|row| Head {
                    quota_provider: row.quota_provider,
                    plan: row.plan,
                    window_pool_key: row.window_pool_key,
                    pool_scope: row.pool_scope,
                    pool_models: row.pool_models,
                    window_minutes: row.window_minutes,
                    fee_paid_nanos: row.fee_paid_nanos,
                    fee_multiplier: row.fee_multiplier,
                    multiplier: row.multiplier,
                    low_resolution: row.low_resolution,
                    eligibility_reasons: row.eligibility_reasons,
                })
                .collect(),
            series: full
                .series
                .into_iter()
                .map(|row| Point {
                    quota_provider: row.quota_provider,
                    plan: row.plan,
                    window_pool_key: row.window_pool_key,
                    pool_scope: row.pool_scope,
                    observation_day: row.observation_day,
                    fee_multiplier: row.fee_multiplier,
                })
                .collect(),
        }
    }
}

async fn load<F: Future<Output = Result<Vec<u8>, Failure>>>(
    ask: Request,
    mut send: impl FnMut(Value) -> F,
) -> Result<Table, Failure> {
    let result = send(ask.table_params()).await.and_then(|body| table(&body));
    // Only the refusal of the additional parameter warrants another read.
    // A bad reply, a denied request or a size limit never widens the read.
    if matches!(&result, Err(Failure::Refused { code, .. }) if code == "malformed") {
        return full_table(&send(ask.params()).await?);
    }
    result
}

pub async fn read_table(consumer: &SubcConsumer, ask: Request) -> Result<Table, Failure> {
    load(ask, |params| async move {
        let (target, identity, body) = request(Op::SpendMultiplierReport, &params);
        crate::wire::call(consumer, target, identity, body, full_read_options())
            .await
            .map_err(|error| Failure::from_call(&error))
    })
    .await
}

#[cfg(test)]
mod tests;
