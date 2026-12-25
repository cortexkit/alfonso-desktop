//! Spending Tracker's monthly allowance balances for saved keys. It reports
//! these separately from the paid spend counted against spending limits.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};
use subc_client_rs::SubcConsumer;

use super::connectors::cost::{Allowance, Unit};
use super::projects::computers::is_machine_id;
use super::{Op, Request, call, call_options, decode, request};

const MAX_CREDENTIALS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    InvalidCredentials,
    CallFailed,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub time_zone: String,
    pub month: String,
    /// One row for every requested credential, regardless of reply order.
    pub keys: BTreeMap<String, Key>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub balance: Balance,
    /// Computers whose usage is not included in the balance.
    pub computers_missing: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Balance {
    Active {
        allowance: Allowance,
        /// Both figures are kept as sent. Usage can exceed the allowance.
        used: String,
        left: String,
    },
    None,
    UnitNotBilled {
        allowance: Allowance,
    },
}

fn credential_set<'a>(credentials: &[&'a str]) -> Result<HashSet<&'a str>, Failure> {
    if !(1..=MAX_CREDENTIALS).contains(&credentials.len()) {
        return Err(Failure::InvalidCredentials);
    }
    let mut ids = HashSet::with_capacity(credentials.len());
    for &id in credentials {
        if id.trim().is_empty() || !ids.insert(id) {
            return Err(Failure::InvalidCredentials);
        }
    }
    Ok(ids)
}

/// Builds the local read for distinct, nonblank credential ids in caller order.
pub fn left_request(credentials: &[&str]) -> Result<Request, Failure> {
    credential_set(credentials)?;
    Ok(request(
        Op::AllowanceLeft,
        &json!({ "credentials": credentials }),
    ))
}

/// Reads the requested balances once. A failed call does not supply a balance.
pub async fn read(consumer: &SubcConsumer, credentials: &[&str]) -> Result<Left, Failure> {
    let (target, identity, body) = left_request(credentials)?;
    let bytes = call(consumer, target, identity, body, call_options())
        .await
        .map_err(|_| Failure::CallFailed)?;
    left_reply(&bytes, credentials)
}

/// Decodes the wrapped reply. An unreadable row invalidates the batch, since
/// a missing balance must not be mistaken for an unset allowance.
pub fn left_reply(body: &[u8], credentials: &[&str]) -> Result<Left, Failure> {
    let mut remaining = credential_set(credentials)?;
    let reply: Value = decode(body).map_err(|_| Failure::Unreadable)?;
    let time_zone = reply["time_zone"]
        .as_str()
        .filter(|zone| !zone.trim().is_empty())
        .ok_or(Failure::Unreadable)?;
    let month = reply["month"]
        .as_str()
        .filter(|month| valid_month(month))
        .ok_or(Failure::Unreadable)?;
    let rows = reply["keys"].as_array().ok_or(Failure::Unreadable)?;
    if rows.len() != remaining.len() {
        return Err(Failure::Unreadable);
    }
    let mut keys = BTreeMap::new();
    for row in rows {
        let id = row["credential"].as_str().ok_or(Failure::Unreadable)?;
        if !remaining.remove(id) {
            return Err(Failure::Unreadable);
        }
        keys.insert(id.to_owned(), decode_key(row).ok_or(Failure::Unreadable)?);
    }
    Ok(Left {
        time_zone: time_zone.into(),
        month: month.into(),
        keys,
    })
}

fn valid_month(month: &str) -> bool {
    let [year @ .., b'-', tens, ones] = month.as_bytes() else {
        return false;
    };
    year.len() == 4
        && year != b"0000"
        && year.iter().all(u8::is_ascii_digit)
        && matches!((tens, ones), (b'0', b'1'..=b'9') | (b'1', b'0'..=b'2'))
}

fn decode_key(row: &Value) -> Option<Key> {
    let allowance = row.get("allowance");
    let used = row.get("used");
    let left = row.get("left");
    let balance = match (row["status"].as_str()?, allowance, used, left) {
        ("active", Some(allowance), Some(used), Some(left)) => {
            let allowance = Allowance::decode(allowance)?;
            Balance::Active {
                used: reported_amount(used, allowance.unit())?,
                left: reported_amount(left, allowance.unit())?,
                allowance,
            }
        }
        ("none", None, None, None) => Balance::None,
        ("unit_not_billed", Some(allowance), None, None) => Balance::UnitNotBilled {
            allowance: Allowance::decode(allowance)?,
        },
        _ => return None,
    };
    let mut seen = HashSet::new();
    let mut computers_missing = Vec::new();
    for computer in row["computers_missing"].as_array()? {
        let id = computer.as_str()?;
        if !is_machine_id(id) || !seen.insert(id) {
            return None;
        }
        computers_missing.push(id.to_owned());
    }
    Some(Key {
        balance,
        computers_missing,
    })
}

fn reported_amount(value: &Value, unit: Unit) -> Option<String> {
    let amount = value.as_str()?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let valid = match amount.split_once('.') {
        None => digits(amount),
        // Metered USD usage retains nanodollars, even though the configured
        // allowance is in cents.
        Some((whole, fraction)) => {
            unit == Unit::Usd && digits(whole) && digits(fraction) && fraction.len() <= 9
        }
    };
    valid.then(|| amount.to_owned())
}

#[cfg(test)]
mod tests;
