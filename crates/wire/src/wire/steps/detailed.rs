//! Full step records for one visible Cache pane. A chat may have changed
//! programs; its older program's rows still belong to the same chart.

use std::collections::{BTreeMap, BTreeSet};

use cortexkit_usage_steps::{
    Cursor, MAX_READ_LIMIT, ReadReply, ReadRequest, StepRow, SubscribeRequest,
};
use serde_json::json;
use subc_client_rs::SubscribeOptions;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use super::{Event, FeedState, Stop, history::Session, place_refused, send, stop_for, watch_stop};
use crate::wire::{Op, REOPEN_AFTER, call_options, conn::Conn, decode, retry_wait};

/// Follow full rows only for this Cache pane's chat, including earlier hosts.
pub async fn follow_cache(conn: Conn, session: Session, tx: mpsc::UnboundedSender<Event>) {
    let mut failures = 0u32;
    while !tx.is_closed() {
        let delay = match watch_cache(&conn, &session, &tx).await {
            Ok(()) => REOPEN_AFTER,
            Err(Stop::Closed) => return,
            Err(Stop::Refused(reason)) => {
                let _ = send(&tx, Event::State(FeedState::Refused(reason)));
                return;
            }
            Err(stop) => {
                if let Stop::Retry(reason) = stop
                    && send(&tx, Event::State(FeedState::Retrying(reason))).is_err()
                {
                    return;
                }
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(delay).await;
    }
}

async fn hosts(conn: &Conn, session: &Session) -> (BTreeSet<String>, BTreeSet<String>) {
    let current = || BTreeSet::from([session.harness.clone()]);
    let reply = conn
        .call(
            Op::UsageStepsHosts,
            &json!({"session": session.session}),
            call_options(),
        )
        .await;
    match reply
        .map_err(|error| error.to_string())
        .and_then(|bytes| super::current::Hosts::read(&bytes))
    {
        Ok(hosts) => {
            let mut live = current();
            live.extend(hosts.live);
            let mut history = live.clone();
            history.extend(hosts.history);
            (live, history)
        }
        Err(why) => {
            crate::log_line!(
                "cache details: couldn't list step hosts: {why}; using the chat's current host"
            );
            (current(), current())
        }
    }
}

async fn watch_cache(
    conn: &Conn,
    session: &Session,
    tx: &mpsc::UnboundedSender<Event>,
) -> Result<(), Stop> {
    let (active, history) = hosts(conn, session).await;
    let (changed, mut notices) = mpsc::unbounded_channel();
    let mut watches = JoinSet::new();
    for harness in active {
        let options = SubscribeOptions {
            event_buffer: 64,
            ..Default::default()
        };
        let request = SubscribeRequest::new().for_session(&harness, &session.session);
        let mut watch = conn
            .watch(Op::UsageStepsSubscribe, &request, options)
            .await
            .map_err(watch_stop)?;
        let changed = changed.clone();
        watches.spawn(async move {
            while watch.next().await.is_some() {
                changed.send(harness.clone()).map_err(|_| Stop::Closed)?;
            }
            watch.ended().await.map_err(watch_stop)
        });
    }

    let mut cursors = BTreeMap::new();
    let mut all = Vec::new();
    for harness in history {
        let (rows, through) = read(conn, &harness, &session.session, None).await?;
        cursors.insert(harness, through);
        all.extend(rows);
    }
    all.sort_by_key(|row| row.occurred_at_ms);
    let through = cursors
        .values()
        .next()
        .expect("the current host was selected")
        .clone();
    send(tx, Event::Restart)?;
    send(tx, Event::Reply(ReadReply::new(all, None, through)))?;
    send(tx, Event::State(FeedState::Live))?;

    loop {
        tokio::select! {
            () = tx.closed() => return Err(Stop::Closed),
            ended = watches.join_next() => return ended.and_then(Result::ok).unwrap_or(Ok(())),
            Some(harness) = notices.recv() => {
                let (rows, through) = read(conn, &harness, &session.session, cursors.get(&harness).cloned()).await?;
                cursors.insert(harness, through.clone());
                if !rows.is_empty() { send(tx, Event::Reply(ReadReply::new(rows, None, through)))?; }
            }
        }
    }
}

async fn read(
    conn: &Conn,
    harness: &str,
    session: &str,
    mut after: Option<Cursor>,
) -> Result<(Vec<StepRow>, Cursor), Stop> {
    let mut rows = Vec::new();
    loop {
        let mut request = ReadRequest::new()
            .for_session(harness, session)
            .with_limit(MAX_READ_LIMIT);
        request.after = after.clone();
        let bytes = conn
            .call(Op::UsageStepsRead, &request, call_options())
            .await
            .map_err(|error| {
                if error
                    .code()
                    .is_some_and(|code| place_refused(after.is_some(), code))
                {
                    Stop::RouteDead
                } else {
                    stop_for(error)
                }
            })?;
        let page: ReadReply = decode(&bytes).map_err(|error| {
            Stop::Retry(format!(
                "{} sent a step page this app cannot read: {error}.",
                crate::module_names::ASTROCYTE
            ))
        })?;
        if page
            .rows
            .iter()
            .any(|row| row.harness != harness || row.session != session)
        {
            return Err(Stop::Retry(format!(
                "{} sent steps for another chat.",
                crate::module_names::ASTROCYTE
            )));
        }
        rows.extend(page.rows);
        let Some(next) = page.next else {
            return Ok((rows, page.through));
        };
        if after.as_ref() == Some(&next) {
            return Err(Stop::Retry(format!(
                "{} repeated a page of steps.",
                crate::module_names::ASTROCYTE
            )));
        }
        after = Some(next);
    }
}
