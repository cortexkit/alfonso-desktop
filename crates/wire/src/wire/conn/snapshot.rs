use std::{
    sync::{Arc, atomic::AtomicI64},
    time::Duration,
};

use serde_json::Value;
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, timeout};

use super::Conn;
use crate::wire::{
    Op, SnapshotEvent, SnapshotResult, SnapshotRetry, WatchFailure, read_snapshot,
    send_snapshot_end, snapshot_end, snapshot_wanted,
};

/// Follows snapshots on the given computer and decodes their frames as the
/// watch on this computer does. Like that one, it stops once no pane has
/// wanted the snapshot for a while (`snapshot_wanted`), which it checks every
/// few seconds while it waits for an event or for its next try.
pub async fn watch_snapshot_params<T>(
    conn: Conn,
    op: Op,
    params: Value,
    wanted: Arc<AtomicI64>,
    tx: mpsc::UnboundedSender<SnapshotEvent<T>>,
    decode: fn(&[u8]) -> SnapshotResult<T>,
    describe: fn(&CallError) -> String,
) {
    const CHECK_WANTED_EVERY: Duration = Duration::from_secs(5);
    let framed = matches!(
        op,
        Op::CoreWorkGraphWatch | Op::CoreArtifactListForUserWatch | Op::CoreReviewListForUserWatch
    );
    let mut retry = SnapshotRetry::default();
    while snapshot_wanted(&wanted) && !tx.is_closed() {
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let result = match conn.watch(op, &params, options).await {
            Err(error) => Err(WatchFailure::of(op.module(), &error, describe)),
            Ok(mut watch) => loop {
                if !snapshot_wanted(&wanted) || tx.is_closed() {
                    break Ok(());
                }
                let bytes = match timeout(CHECK_WANTED_EVERY, watch.next()).await {
                    Err(_) => continue,
                    Ok(None) => break snapshot_end(watch.ended(), op.module(), describe).await,
                    Ok(Some(bytes)) => bytes,
                };
                let decoded = if framed {
                    read_snapshot(op, &bytes, decode)
                } else {
                    decode(&bytes).map(|(list, unreadable)| SnapshotEvent::Notice(list, unreadable))
                };
                match decoded {
                    Ok(event) => {
                        retry.failures = 0;
                        if tx.send(event).is_err() {
                            return;
                        }
                    }
                    Err(reason) => break Err(WatchFailure::Failed(reason)),
                }
            },
        };
        let wait = retry.after(&result);
        if !send_snapshot_end(op, framed, result, &tx) {
            return;
        }
        // Stop waiting promptly when no pane wants the snapshot anymore.
        let until = Instant::now() + wait;
        while snapshot_wanted(&wanted) && !tx.is_closed() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            sleep(left.min(CHECK_WANTED_EVERY)).await;
        }
    }
    let _ = tx.send(if framed {
        SnapshotEvent::WatchStopped(op)
    } else {
        SnapshotEvent::Stopped
    });
}
