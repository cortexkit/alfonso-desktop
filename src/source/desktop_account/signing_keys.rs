//! Hands the account library CortexKit's signed list of signing keys, which
//! the CortexKit service on this computer keeps. The library asks for it as
//! the app joins an account and checks it itself.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::wire::trust_keys::{self, NoKeyList};
use alfonso_fed::KeyListCall;
use subc_client_rs::SubcConsumer;

use crate::source::connection::Slot;

/// How long a join waits for the app's connection to the service. An app that
/// starts goes on with a saved join at once, a moment before it is connected.
const CONNECTED_WITHIN: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(200);

pub(super) fn call(slot: Arc<Slot>) -> KeyListCall {
    Arc::new(move || {
        let slot = slot.clone();
        Box::pin(async move { newest(&slot, CONNECTED_WITHIN).await })
    })
}

async fn newest(slot: &Slot, within: Duration) -> Result<String, String> {
    let list = match connected(slot, within).await {
        Some(consumer) => trust_keys::newest(&consumer).await,
        None => Err(NoKeyList::NoConnection),
    };
    list.map_err(|why| why.to_string())
}

async fn connected(slot: &Slot, within: Duration) -> Option<Arc<SubcConsumer>> {
    let end = Instant::now() + within;
    loop {
        if let Some(consumer) = slot.get() {
            return Some(consumer.clone());
        }
        if Instant::now() >= end {
            return None;
        }
        tokio::time::sleep(LOOK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_join_without_a_connection_to_the_service_hears_so_after_a_while() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let start = Instant::now();
        let within = Duration::from_millis(300);
        let answer = runtime.block_on(newest(&Slot::default(), within));
        assert_eq!(answer, Err("no connection to the CortexKit service".into()));
        assert!(
            start.elapsed() >= within,
            "the connection may be on its way"
        );
    }
}
