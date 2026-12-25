//! Entorhinal's notices that a computer's installed list, or the computers
//! that report project folders, may have changed. The installed list's are
//! followed on this computer and, while a saved choice's result is shown, on
//! each paired one.

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use super::Request;
use crate::wire::conn::Conn;
use crate::wire::{self, Op, SnapshotRetry, WatchFailure};

const OP: Op = Op::CatalogInstalledWatch;

pub fn installed_watch() -> Request {
    Request::new(OP, json!({}))
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Cursor {
    pub(super) incarnation: String,
    pub(super) seq: u64,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Notice {
    Resync { cursor: Cursor },
}

/// A stream frame is bare and names only a cursor, never a package list.
pub(super) fn notice(bytes: &[u8]) -> serde_json::Result<Notice> {
    serde_json::from_slice(bytes)
}

/// A refusal that ends the watch rather than reopening it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotOffered,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update<'a> {
    /// An accepted cursor's service incarnation.
    Cursor(&'a str),
    /// The subscription ended and can no longer prove continuity.
    Interrupted,
    /// The service refused the subscription; don't reopen it.
    Refused(Refusal),
}

/// Follows one local connection until the caller no longer needs it or the
/// service refuses the subscription.
pub async fn follow(consumer: &SubcConsumer, epoch: u64, update: impl FnMut(Update<'_>)) {
    follow_watch(consumer, epoch, installed_watch(), update).await;
}

/// Follows `project.computers_watch` on one local connection, calling
/// `invalidate` when `project.computers` should be read again. During a
/// gap the directory can no longer confirm a computer's folders. Call
/// `interrupted` before each pause so the caller can mark it stale without
/// starting a read. A terminal refusal or a new connection ends this future
/// instead. The caller drops it when the last Projects page or form closes.
pub async fn follow_computers(
    consumer: &SubcConsumer,
    epoch: u64,
    mut invalidate: impl FnMut(),
    mut interrupted: impl FnMut(),
) {
    follow_watch(
        consumer,
        epoch,
        super::computers_watch(),
        |update| match update {
            Update::Cursor(_) => invalidate(),
            Update::Interrupted => interrupted(),
            Update::Refused(_) => {}
        },
    )
    .await;
}

async fn follow_watch(
    consumer: &SubcConsumer,
    epoch: u64,
    request: Request,
    mut update: impl FnMut(Update<'_>),
) {
    let mut retry = SnapshotRetry::default();
    while consumer.current_epoch() == epoch {
        let (target, identity, body) = wire::request(request.op(), request.params());
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let end = match consumer.subscribe(target, identity, body, options).await {
            Err(error) => Err(End::Call(error)),
            Ok(mut stream) => match receive(stream.events(), |cursor| {
                retry.failures = 0;
                if consumer.current_epoch() == epoch {
                    update(Update::Cursor(&cursor.incarnation));
                }
            })
            .await
            {
                Ok(()) => wire::ended(&mut stream).await.map_err(End::Call),
                Err(error) => Err(End::Frame(error)),
            },
        };
        if consumer.current_epoch() != epoch {
            return;
        }
        let Some(pause) = pause_before_reopening(request.op(), end, &mut retry, &mut update) else {
            return;
        };
        tokio::time::sleep(pause).await;
    }
}

fn pause_before_reopening(
    op: Op,
    end: Result<(), End>,
    retry: &mut SnapshotRetry,
    update: impl FnOnce(Update<'_>),
) -> Option<std::time::Duration> {
    match retry_result(op, end) {
        Ok(result) => {
            update(Update::Interrupted);
            Some(retry.after(&result))
        }
        Err(refusal) => {
            update(Update::Refused(refusal));
            None
        }
    }
}

/// Follows a paired computer's installed list over its link `conn`, until the
/// caller drops it or that computer refuses the subscription. The caller
/// ends it with the link it was opened over.
pub async fn follow_paired(conn: &Conn, mut update: impl FnMut(Update<'_>)) {
    let mut retry = SnapshotRetry::default();
    loop {
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let end = match conn.watch(OP, &json!({}), options).await {
            Err(error) => Err(End::Call(error)),
            Ok(mut watch) => {
                let mut last = None;
                let read = loop {
                    let Some(bytes) = watch.next().await else {
                        break Ok(());
                    };
                    match advance(&bytes, &mut last) {
                        Ok(false) => {}
                        Ok(true) => {
                            retry.failures = 0;
                            let cursor = last.as_ref().expect("an accepted cursor");
                            update(Update::Cursor(&cursor.incarnation));
                        }
                        Err(error) => break Err(End::Frame(error)),
                    }
                };
                match read {
                    Ok(()) => watch.ended().await.map_err(End::Call),
                    Err(error) => Err(error),
                }
            }
        };
        let Some(pause) = pause_before_reopening(OP, end, &mut retry, &mut update) else {
            return;
        };
        tokio::time::sleep(pause).await;
    }
}

/// Takes one frame of the stream into `last`: whether its cursor is news.
/// The first resync always counts, including after a reopen. Cursors compare
/// only within one incarnation of the producer's stream.
fn advance(bytes: &[u8], last: &mut Option<Cursor>) -> serde_json::Result<bool> {
    let Notice::Resync { cursor } = notice(bytes)?;
    let news = last
        .as_ref()
        .is_none_or(|last| cursor.incarnation != last.incarnation || cursor.seq > last.seq);
    if news {
        *last = Some(cursor);
    }
    Ok(news)
}

async fn receive(
    events: &mut mpsc::Receiver<Vec<u8>>,
    mut invalidate: impl FnMut(&Cursor),
) -> serde_json::Result<()> {
    let mut last = None;
    while let Some(bytes) = events.recv().await {
        if advance(&bytes, &mut last)? {
            invalidate(last.as_ref().expect("an accepted cursor"));
        }
    }
    Ok(())
}

enum End {
    Call(CallError),
    Frame(serde_json::Error),
}

/// If the module doesn't offer the watch or refuses permission, another
/// attempt requires showing the page (Catalog or Projects) again or
/// reconnecting. A broken route or stream can recover and uses the same
/// pauses as the other list watches.
fn retry_result(op: Op, end: Result<(), End>) -> Result<Result<(), WatchFailure>, Refusal> {
    let reason = match end {
        Ok(()) => return Ok(Ok(())),
        Err(End::Frame(error)) => format!("an unreadable update: {error}"),
        Err(End::Call(error)) => {
            let refusal = match &error {
                CallError::Module(refusal) => Some(refusal),
                _ => error.route_open_refusal(),
            };
            if let Some(refusal) = refusal.and_then(|body| unavailable(&body.code)) {
                wire::log_link_detail(op.name(), error.to_string());
                return Err(refusal);
            }
            if wire::watch_route_dead(op.name(), &error) {
                return Ok(Err(WatchFailure::RouteDead));
            }
            error.to_string()
        }
    };
    wire::log_link_detail(op.name(), reason.clone());
    Ok(Err(WatchFailure::Failed(reason)))
}

fn unavailable(code: &str) -> Option<Refusal> {
    if wire::not_offered(code) {
        return Some(Refusal::NotOffered);
    }
    (matches!(
        code,
        "forbidden"
            | "not_admitted"
            | "permission_denied"
            | "unauthorized"
            | "op_not_allowed"
            | "capability_forbidden"
    ) || code.ends_with("_required")
        || code.ends_with("_not_admitted"))
    .then_some(Refusal::Denied)
}

#[cfg(test)]
mod tests;
