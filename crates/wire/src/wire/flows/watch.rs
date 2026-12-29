//! Following one overview over basal's `flow.overview_watch`.
//!
//! A watch starts with the whole overview. Asked with `changes`, basal then
//! sends only the rows that changed, against the digest of the state it sent
//! before. They are put into that state here, so the rest of the app is given
//! whole overviews either way, and one rule in `reads.rs` decides which of
//! them, and of the answers to reads, counts.
//!
//! A frame that doesn't follow on the one before it means that one went
//! missing. The watch is then opened again, which starts it over with the
//! whole overview; what shows stays meanwhile.
//!
//! The contract is `fixtures/flows-overview-watch-v2/`.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, atomic::AtomicI64},
    time::Duration,
};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};
use tokio::{
    sync::mpsc::UnboundedSender,
    time::{Instant, sleep, timeout},
};

use super::super::{
    REOPEN_AFTER, SnapshotRetry, WatchFailure,
    conn::{Conn, Watch},
    send_snapshot_end, snapshot_wanted,
};
use super::{
    Op, Overview, Scope, SnapshotEvent, describe_for, overview, overview_notice, overview_params,
    text,
};

const OP: Op = Op::BasalFlowOverviewWatch;

/// How often a watch checks whether its overview still shows.
const CHECK_WANTED_EVERY: Duration = Duration::from_secs(5);

/// The requests an older basal refused because it doesn't know them, shared
/// by every overview read over one client. They are asked again over a new
/// connection, since basal may have been updated by then.
#[derive(Default)]
pub struct Refused {
    /// Only the changed rows, on the watch.
    pub(super) changes: OverLink,
    /// Only the removed flows, on a read.
    pub(super) only_removed: OverLink,
}

/// The connection, by its number, over which something was refused last.
#[derive(Default)]
pub(super) struct OverLink(Mutex<Option<u64>>);

impl OverLink {
    pub(super) fn holds(&self, link: u64) -> bool {
        *self.0.lock().expect("a refused request") == Some(link)
    }

    pub(super) fn note(&self, link: u64) {
        *self.0.lock().expect("a refused request") = Some(link);
    }
}

/// Whether basal refused a request's params, as it does with one it doesn't
/// know. A bad id is refused with the same code, so only the same request
/// going through without the newer param shows that the param was at fault.
pub(super) fn refuses_params(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal) if refusal.code == "invalid_params")
}

/// What the watch for `scope` asks: with `changes`, for the changed rows
/// alone after the first overview.
pub fn watch_params(scope: &Scope, changes: bool) -> Value {
    let mut params = overview_params(scope);
    if changes {
        params["changes"] = true.into();
    }
    params
}

/// The overview that the frames of one open watch add up to, with its digest.
/// None before the first, and after a hint, which names a state without
/// giving it.
#[derive(Default)]
struct Sent(Option<(String, Overview)>);

#[derive(Deserialize)]
struct Kind {
    frame: String,
}

#[derive(Deserialize)]
struct Changes {
    /// The digest of the state the rows are a change to.
    base: String,
    digest: String,
    /// The flows no longer listed, by id.
    gone: Vec<String>,
}

impl Sent {
    /// Takes the watch's next frame and gives what it says. An error means a
    /// frame is missing, as one that can't be read is: nothing later on this
    /// watch can be relied on.
    fn take(&mut self, bytes: &[u8]) -> Result<SnapshotEvent<Overview>, String> {
        let before = self.0.take();
        let unreadable = |error| format!("an unreadable update: {error}");
        let kind: Kind = serde_json::from_slice(bytes).map_err(unreadable)?;
        if kind.frame != "changes" {
            let event = overview_notice(bytes)?;
            if let SnapshotEvent::Versioned(_, overview, _, digest) = &event {
                self.0 = Some((digest.clone(), overview.clone()));
            }
            return Ok(event);
        }
        let frame: Value = serde_json::from_slice(bytes).map_err(unreadable)?;
        let changes = Changes::deserialize(&frame).map_err(unreadable)?;
        let (_, held) = before
            .filter(|(digest, _)| *digest == changes.base)
            .ok_or("a change to an overview that never arrived")?;
        let (next, unreadable) = changed(held, changes.gone, &frame)?;
        self.0 = Some((changes.digest.clone(), next.clone()));
        Ok(SnapshotEvent::Versioned(
            OP,
            next,
            unreadable,
            changes.digest,
        ))
    }
}

/// `held` with the rows of `frame` in place of those they name, and without
/// the flows in `gone`, and a line for each row this app can't read. Such a
/// row is left out, its earlier version too, as a whole overview would.
fn changed(
    held: Overview,
    gone: Vec<String>,
    frame: &Value,
) -> Result<(Overview, Vec<String>), String> {
    let (mut next, unreadable) = overview(frame)?;
    let rows = frame.get("flows").and_then(Value::as_array);
    let named = rows
        .into_iter()
        .flatten()
        .filter_map(|r| text(r, "flow_id"));
    let replaced: HashSet<String> = gone.into_iter().chain(named).collect();
    let mut flows = held.flows;
    flows.retain(|flow| !replaced.contains(&flow.id));
    flows.append(&mut next.flows);
    // The panes show the rows in the order they are held in, which must not
    // depend on when each one came: basal lists installed flows by id.
    flows.sort_by(|a, b| a.id.cmp(&b.id));
    next.flows = flows;
    // The frame doesn't carry this: basal sends the whole overview when it
    // changes.
    next.membership_unknown = held.membership_unknown;
    Ok((next, unreadable))
}

/// Follows the overview of `scope` until nothing shows it any longer.
pub async fn watch_list(
    consumer: Arc<SubcConsumer>,
    refused: Arc<Refused>,
    scope: Scope,
    wanted: Arc<AtomicI64>,
    tx: UnboundedSender<SnapshotEvent<Overview>>,
) {
    let conn = Conn::Here(consumer.clone());
    let link = move || consumer.current_epoch();
    watch_over(conn, link, &refused, &scope, &wanted, &tx).await;
}

/// [`watch_list`] over `conn`, the link to a paired computer that the app
/// numbers `link`. Another link to that computer gets a watch of its own.
pub async fn watch_list_there(
    conn: Conn,
    link: u64,
    refused: Arc<Refused>,
    scope: Scope,
    wanted: Arc<AtomicI64>,
    tx: UnboundedSender<SnapshotEvent<Overview>>,
) {
    watch_over(conn, move || link, &refused, &scope, &wanted, &tx).await;
}

async fn watch_over(
    conn: Conn,
    link: impl Fn() -> u64,
    refused: &Refused,
    scope: &Scope,
    wanted: &AtomicI64,
    tx: &UnboundedSender<SnapshotEvent<Overview>>,
) {
    let open = move |params: Value| {
        let conn = conn.clone();
        async move {
            let options = SubscribeOptions {
                event_buffer: 8,
                ..Default::default()
            };
            conn.watch(OP, &params, options).await
        }
    };
    follow(open, link, refused, scope, wanted, tx).await;
}

/// Why a watch ended.
enum End {
    Call(CallError),
    /// A frame is missing.
    Missing(String),
}

/// Runs the watch with `open`, which opens it with the params it is given,
/// over the connection whose number `link` gives. As every list's watch does,
/// it opens again after a pause that grows with each failure.
async fn follow<F: Future<Output = Result<Watch, CallError>>>(
    open: impl Fn(Value) -> F,
    link: impl Fn() -> u64,
    refused: &Refused,
    scope: &Scope,
    wanted: &AtomicI64,
    tx: &UnboundedSender<SnapshotEvent<Overview>>,
) {
    let mut retry = SnapshotRetry::default();
    // The connection over which basal has just refused the params with
    // `changes`, so that the next try over it goes without.
    let mut without = None;
    // Whether frames have followed on one another since one went missing.
    let mut steady = true;
    while snapshot_wanted(wanted) && !tx.is_closed() {
        let over = link();
        let bare = without.take() == Some(over);
        let changes = !bare && !refused.changes.holds(over);
        let mut sent = Sent::default();
        let mut first = true;
        let end = match open(watch_params(scope, changes)).await {
            Err(error) => Err(End::Call(error)),
            Ok(mut watch) => loop {
                if !snapshot_wanted(wanted) || tx.is_closed() {
                    break Ok(());
                }
                let bytes = match timeout(CHECK_WANTED_EVERY, watch.next()).await {
                    Err(_) => continue,
                    Ok(None) => break watch.ended().await.map_err(End::Call),
                    Ok(Some(bytes)) => bytes,
                };
                match sent.take(&bytes) {
                    Err(reason) => break Err(End::Missing(reason)),
                    Ok(event) => {
                        if bare {
                            refused.changes.note(over);
                        }
                        // The overview a watch opens with follows on nothing,
                        // so it doesn't show that frames arrive again. If it
                        // counted, a watch that always loses the next frame
                        // would open again without end.
                        steady |= !std::mem::take(&mut first);
                        if steady {
                            retry.failures = 0;
                        }
                        if tx.send(event).is_err() {
                            return;
                        }
                    }
                }
            },
        };
        let result = match end {
            Err(End::Call(error)) if changes && first && refuses_params(&error) => {
                without = Some(over);
                continue;
            }
            Err(End::Missing(reason)) if steady => {
                steady = false;
                log_line!("flows: opening the overview watch anew: {reason}");
                pause(REOPEN_AFTER, wanted, tx).await;
                continue;
            }
            Err(End::Missing(reason)) => Err(WatchFailure::Failed(reason)),
            Err(End::Call(error)) => Err(WatchFailure::of(OP.module(), &error, |error| {
                describe_for(error, false, "the automations", true)
            })),
            Ok(()) => Ok(()),
        };
        let wait = retry.after(&result);
        if !send_snapshot_end(OP, true, result, tx) {
            return;
        }
        pause(wait, wanted, tx).await;
    }
    let _ = tx.send(SnapshotEvent::WatchStopped(OP));
}

/// Waits for `wait`, or until nothing shows the overview any longer.
async fn pause(wait: Duration, wanted: &AtomicI64, tx: &UnboundedSender<SnapshotEvent<Overview>>) {
    let until = Instant::now() + wait;
    while snapshot_wanted(wanted) && !tx.is_closed() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        sleep(left.min(CHECK_WANTED_EVERY)).await;
    }
}

#[cfg(test)]
mod tests;
