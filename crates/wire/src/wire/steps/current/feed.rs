//! Follows compact chart bars without walking the full step ledger.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cortexkit_usage_steps::SubscribeRequest;
use subc_client_rs::{CallError, CatalogList, SubscribeOptions};
use tokio::sync::{mpsc, watch};

use super::{Bounds, Changes, DEFAULT_BARS, Interval, Request, Session, Shared, Snapshot, Version};
use crate::wire::conn::{
    Conn,
    details_catalog::{CatalogKind, CatalogOp},
};
use crate::wire::steps::{
    Bar, Event, FeedState, KEPT_FOR_MS, Stop, follower, send, stop_for, watch_stop,
};
use crate::wire::{Op, REOPEN_AFTER, call_options, provider_of, retry_wait};

pub fn local_offer(list: &CatalogList) -> Option<Version> {
    [Version::V2, Version::V1].into_iter().find(|version| {
        provider_of(list, version.capability())
            .is_ok_and(|module| module == Op::UsageStepsSummary.module())
    })
}

pub fn paired_operation() -> CatalogOp {
    CatalogOp {
        module: Op::UsageStepsSummary.module(),
        method: Op::UsageStepsSummary.name(),
        kind: CatalogKind::Query,
    }
}

struct Batch {
    request: Request,
    through: super::Cursor,
    charts: BTreeMap<String, (Arc<Session>, Bounds)>,
}

impl Batch {
    fn new(request: Request, snapshot: Snapshot) -> Self {
        let charts = snapshot
            .sessions
            .into_iter()
            .zip(snapshot.bounds)
            .map(|(chart, bounds)| (chart.session.clone(), (Arc::new(chart), bounds)))
            .collect();
        Self {
            request,
            through: snapshot.through,
            charts,
        }
    }

    fn needs_snapshot(&self, changes: &Changes) -> bool {
        changes.refresh.iter().any(|id| self.wants(id))
            || self
                .charts
                .values()
                .any(|(_, bounds)| bounds.valid_until_ms <= changes.as_of_ms)
    }

    fn wants(&self, id: &str) -> bool {
        self.request
            .sessions
            .binary_search_by(|session| session.as_str().cmp(id))
            .is_ok()
    }

    fn apply(&mut self, changes: Changes) -> bool {
        self.through = changes.through;
        let mut shared = Shared::default();
        let mut changed = false;
        let limit = self.request.limit.unwrap_or(DEFAULT_BARS);
        for row in changes.rows {
            if !self.wants(&row.session) {
                continue;
            }
            let position = (row.step.occurred_at_ms, row.step.order);
            let valid_until_ms = row.committed_at_ms.saturating_add(KEPT_FOR_MS + 1);
            let bar = Bar {
                step: shared.current_step(&row.session, row.step),
            };
            let (chart, bounds) = self.charts.entry(row.session.clone()).or_insert_with(|| {
                (
                    Arc::new(Session {
                        session: row.session,
                        harness: bar.harness().to_owned(),
                        model: None,
                        provider: None,
                        bars: Vec::new(),
                    }),
                    Bounds {
                        oldest_ms: position.0,
                        valid_until_ms,
                        latest: position,
                        model: None,
                    },
                )
            });
            let chart = Arc::make_mut(chart);
            if bounds.latest <= position {
                bounds.latest = position;
                chart.harness = bar.harness().to_owned();
            }
            if row.model.is_some() && bounds.model.is_none_or(|model| model <= position) {
                bounds.model = Some(position);
                chart.model = row.model;
                chart.provider = row.provider;
            }
            bounds.oldest_ms = bounds.oldest_ms.min(position.0);
            bounds.valid_until_ms = bounds.valid_until_ms.min(valid_until_ms);
            if let Some(at) = chart.bars.iter().position(|held| {
                held.harness() == bar.harness() && held.step_ref() == bar.step_ref()
            }) {
                chart.bars.remove(at);
            }
            let at = chart
                .bars
                .partition_point(|held| (held.at_ms, held.order) < position);
            chart.bars.insert(at, bar);
            if chart.bars.len() > limit {
                chart.bars.remove(0);
            }
            changed = true;
        }
        changed
    }
}

enum End {
    Feed(Stop),
    Refusal(CallError),
}

impl From<Stop> for End {
    fn from(stop: Stop) -> Self {
        Self::Feed(stop)
    }
}

async fn snapshot(conn: &Conn, request: &Request) -> Result<Snapshot, End> {
    let bytes = conn
        .call(Op::UsageStepsSummary, request, call_options())
        .await
        .map_err(|error| {
            if matches!(error, CallError::Module(_)) || error.code().is_some() {
                End::Refusal(error)
            } else {
                End::Feed(stop_for(error))
            }
        })?;
    request.read(&bytes).map_err(|why| unreadable(&why))
}

fn unreadable(why: &str) -> End {
    Stop::Retry(format!(
        "{} sent a cache chart this app cannot read: {why}.",
        crate::module_names::ASTROCYTE
    ))
    .into()
}

async fn interval(conn: &Conn, version: Version, after: super::Cursor) -> Result<Changes, End> {
    let mut walk = Interval::new(after, None).with_version(version);
    loop {
        let bytes = conn
            .call(Op::UsageStepsRead, &walk.params(None), call_options())
            .await
            .map_err(|error| {
                if version == Version::V2 && version_refusal(&error) {
                    End::Refusal(error)
                } else if error
                    .code()
                    .is_some_and(|code| super::super::place_refused(true, code))
                {
                    // This cursor no longer names retained steps. Reopen with a fresh snapshot.
                    End::Feed(Stop::RouteDead)
                } else {
                    End::Feed(stop_for(error))
                }
            })?;
        if let Some(changes) = walk.read(&bytes).map_err(|why| unreadable(&why))? {
            return Ok(changes);
        }
    }
}

fn version_refusal(error: &CallError) -> bool {
    match error {
        CallError::Module(refusal) if refusal.code == "invalid_request" => {
            matches!(
                refusal.message.as_str(),
                "version must be 1 or 2" | "version requires view: changes"
            )
        }
        _ => matches!(error.code(), Some("malformed" | "unknown_operation")),
    }
}

fn publish(
    tx: &mpsc::UnboundedSender<Event>,
    version: Version,
    batches: &[Batch],
) -> Result<(), Stop> {
    let mut charts: Vec<_> = batches
        .iter()
        .flat_map(|batch| batch.charts.values().map(|(chart, _)| chart.clone()))
        .collect();
    charts.sort_by(|a, b| {
        b.last_at()
            .cmp(&a.last_at())
            .then_with(|| a.session.cmp(&b.session))
    });
    send(tx, Event::Chart(version, charts))
}

async fn follow_once(
    conn: &Conn,
    version: Version,
    ids: BTreeSet<String>,
    tx: &mpsc::UnboundedSender<Event>,
) -> Result<(), End> {
    // The watch queues commits that happen while the chart is in flight.
    let options = SubscribeOptions {
        event_buffer: 64,
        ..Default::default()
    };
    let mut notices = conn
        .watch(Op::UsageStepsSubscribe, &SubscribeRequest::new(), options)
        .await
        .map_err(watch_stop)?;
    let mut batches = Vec::new();
    for request in Request::batches(ids, DEFAULT_BARS) {
        let request = request.with_version(version);
        let answer = snapshot(conn, &request).await?;
        batches.push(Batch::new(request, answer));
    }
    publish(tx, version, &batches)?;
    send(tx, Event::State(FeedState::Live))?;
    while notices.next().await.is_some() {
        let mut changed = false;
        for batch in &mut batches {
            let changes = interval(conn, version, batch.through.clone()).await?;
            if batch.needs_snapshot(&changes) {
                // Refresh the selection in one snapshot: a replaced step may
                // expose an older bar or move to another chat.
                let answer = snapshot(conn, &batch.request).await?;
                let request = batch.request.clone();
                *batch = Batch::new(request, answer);
                changed = true;
            } else {
                changed |= batch.apply(changes);
            }
        }
        if changed {
            publish(tx, version, &batches)?;
        }
    }
    notices
        .ended()
        .await
        .map_err(|error| watch_stop(error).into())
}

/// A selection change cancels a read of the old selection. A refused summary
/// uses the full-step feed until the caller starts a different catalog's feed.
pub async fn follow(
    conn: Conn,
    version: Version,
    mut wanted: watch::Receiver<BTreeSet<String>>,
    tx: mpsc::UnboundedSender<Event>,
) {
    let mut failures = 0u32;
    while !tx.is_closed() {
        let ids = wanted.borrow_and_update().clone();
        if ids.is_empty() {
            if wanted.changed().await.is_err() {
                return;
            }
            continue;
        }
        let result = tokio::select! {
            biased;
            change = wanted.changed() => {
                if change.is_err() { return; }
                failures = 0;
                continue;
            }
            result = follow_once(&conn, version, ids, &tx) => result,
        };
        let delay = match result {
            Ok(()) => REOPEN_AFTER,
            Err(End::Refusal(error)) => {
                crate::log_line!(
                    "cache chart: {version:?} chart read refused on {}: {error}; using full steps",
                    conn.paired_fingerprint().unwrap_or("this computer")
                );
                if send(&tx, Event::Strategy(None)).is_ok() && send(&tx, Event::Restart).is_ok() {
                    follower(conn, tx).await;
                }
                return;
            }
            Err(End::Feed(Stop::Closed)) => return,
            Err(End::Feed(Stop::Refused(reason))) => {
                let _ = send(&tx, Event::State(FeedState::Refused(reason)));
                return;
            }
            Err(End::Feed(stop)) => {
                if let Stop::Retry(reason) = stop
                    && send(&tx, Event::State(FeedState::Retrying(reason))).is_err()
                {
                    return;
                }
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::select! {
            change = wanted.changed() => {
                if change.is_err() { return; }
                failures = 0;
            }
            _ = tokio::time::sleep(delay) => {}
        }
    }
}
