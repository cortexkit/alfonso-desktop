//! The account's readers, asked once before signing a list of shared settings.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::SubcConsumer;

use super::unique_json::UniqueJson;
use crate::wire::{Op, Request, call_options, request};

pub(crate) const LIST_CAPABILITY: &str = "fleet-setting-list/v1";
pub(crate) const READ_CAPABILITY: &str = "fleet-computers-read/v1";
const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
struct Readers {
    complete: bool,
    computers: Vec<Computer>,
}

#[derive(Deserialize)]
struct Computer {
    machine_id: String,
    reads: Option<Vec<String>>,
}

fn all_read_lists(bytes: &[u8]) -> bool {
    let Ok(UniqueJson(body)) = serde_json::from_slice(bytes) else {
        return false;
    };
    if body.get("error").is_some() {
        return false;
    }
    let Ok(readers) = Readers::deserialize(body.get("result").unwrap_or(&body)) else {
        return false;
    };
    let mut ids = BTreeSet::new();
    // Connected Devices includes this computer. Do not ignore a missing or
    // unreadable row: it could be the one computer that needs separate signatures.
    readers.complete
        && !readers.computers.is_empty()
        && readers.computers.iter().all(|row| {
            !row.machine_id.is_empty()
                && ids.insert(&row.machine_id)
                && row
                    .reads
                    .as_ref()
                    .is_some_and(|reads| reads.iter().any(|one| one == LIST_CAPABILITY))
        })
}

fn read_request() -> Request {
    request(Op::CallosumFleetComputersRead, &json!({}))
}

/// A lost or late answer permits only the separate signatures. Use a route
/// handle from this connection so the read cannot be sent again on a new one.
pub async fn read(consumer: &SubcConsumer, epoch: u64) -> bool {
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    let (target, identity, body) = read_request();
    let mut options = call_options();
    options.timeout = TIMEOUT;
    let read = async {
        if consumer.current_epoch() != epoch {
            return None;
        }
        let route = consumer
            .open_route(target, identity, options.clone())
            .await
            .ok()?;
        if consumer.current_epoch() != epoch {
            return None;
        }
        options.timeout = deadline.saturating_duration_since(tokio::time::Instant::now());
        if options.timeout.is_zero() {
            return None;
        }
        consumer.request(&route, body, options).await.ok()
    };
    tokio::time::timeout_at(deadline, read)
        .await
        .is_ok_and(|reply| {
            tokio::time::Instant::now() < deadline
                && consumer.current_epoch() == epoch
                && reply.as_deref().is_some_and(all_read_lists)
        })
}

#[cfg(test)]
mod tests;
