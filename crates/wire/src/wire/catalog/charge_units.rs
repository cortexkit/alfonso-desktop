//! Units the catalog prices for the provider of a saved key.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Op, Request, no_coverage, request, result_or_bare};
use crate::wire::connectors::{Connector, cost::Unit};

pub fn provider_request(connector: &Connector) -> Option<Request> {
    let provider_id = connector.fusiform_provider_id.as_deref()?;
    if provider_id.is_empty() {
        return None;
    }
    Some(request(
        Op::FusiformCatalogGet,
        &json!({"provider_id": provider_id, "fact_prefixes": ["rate."]}),
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// Only catalog-backed units, possibly none. Dollars don't depend on a rate.
    Rates(BTreeSet<Unit>),
    NoCoverage,
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Transport,
    Refused,
    Unreadable,
}

impl Lookup {
    pub fn units(&self) -> impl Iterator<Item = Unit> + '_ {
        let rates = match self {
            Self::Rates(rates) => Some(rates),
            Self::NoCoverage | Self::Failed(_) => None,
        };
        std::iter::once(Unit::Usd).chain(rates.into_iter().flatten().copied())
    }
}

/// Interpret an already completed lookup for the provider named in the
/// request. An empty `models` object is an answer, not a read failure.
pub fn decode_reply(provider_id: &str, reply: Result<&[u8], &CallError>) -> Lookup {
    match reply {
        Ok(body) => model_units(provider_id, body)
            .map(Lookup::Rates)
            .unwrap_or(Lookup::Failed(Failure::Unreadable)),
        Err(error) if no_coverage(error) => Lookup::NoCoverage,
        Err(CallError::Module(_)) => Lookup::Failed(Failure::Refused),
        Err(_) => Lookup::Failed(Failure::Transport),
    }
}

fn model_units(provider_id: &str, body: &[u8]) -> Option<BTreeSet<Unit>> {
    let reply = result_or_bare(body).ok()?;
    let models = reply.get("models")?.as_object()?;
    let mut units = BTreeSet::new();
    for (model, facts) in models {
        if model
            .split_once('/')
            .is_some_and(|(provider, id)| provider == provider_id && !id.is_empty())
        {
            units.extend(
                facts
                    .as_object()?
                    .iter()
                    .filter_map(|(name, fact)| rate_unit(name, fact)),
            );
        }
    }
    Some(units)
}

fn rate_unit(name: &str, fact: &Value) -> Option<Unit> {
    // Descriptions, aliases to other rates, and unspecified prices do not
    // establish a billable unit. Only the numeric prices in models do.
    if name.strip_prefix("rate.")?.is_empty()
        || fact.get("state")?.as_str()? != "priced"
        || !fact.get("units")?.is_number()
    {
        return None;
    }
    let Some((_, rest)) = name.split_once(".per_") else {
        // Token rates can also end in selectors, such as `.mode.fast`.
        return Some(Unit::Token);
    };
    match rest.split('.').next()? {
        "second" => Some(Unit::Second),
        "character" => Some(Unit::Character),
        "image" => Some(Unit::Image),
        "request" => Some(Unit::Request),
        "result" => Some(Unit::Result),
        "video" => Some(Unit::Video),
        "utf8_byte" => Some(Unit::Utf8Byte),
        "utf16_unit" => Some(Unit::Utf16Unit),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
