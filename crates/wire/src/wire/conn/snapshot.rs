use std::{
    sync::{Arc, atomic::AtomicI64},
    time::Duration,
};

use serde_json::Value;
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, timeout};

use super::Conn;
use crate::wire::persona_authoring::private::{PersonaList, decode_list_snapshot, list_params};
use crate::wire::{
    Op, SnapshotEvent, SnapshotResult, SnapshotRetry, WatchFailure, not_offered, read_snapshot,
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
        Op::CoreWorkGraphWatch
            | Op::CoreArtifactListForUserWatch
            | Op::CoreReviewListForUserWatch
            | Op::CorePersonaListWatch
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

/// The refusal code of `error` when it says the module doesn't offer the
/// operation at all (`unknown_method` and the other not-offered codes), either
/// from the module or from the router opening the route to it.
pub(crate) fn not_offered_code(error: &CallError) -> Option<&str> {
    let body = match error {
        CallError::Module(refusal) => refusal,
        _ => error.route_open_refusal()?,
    };
    not_offered(&body.code).then_some(body.code.as_str())
}

fn describe_list(error: &CallError) -> String {
    crate::wire::describe_core(error, "the private personas", true)
}

/// Follows `persona.list_watch` (params `{}`) on `conn` and sends its frames to
/// `tx` until `tx` closes or the task is stopped.
///
/// Runs like `watch_snapshot_params`: frames are read by `read_snapshot` with
/// `persona.list`'s own decoder; every stream end is checked through `ended()`,
/// a clean end reopens after a short pause, and a refusal or failed update is
/// logged and retried after a growing pause without ever putting an error on
/// screen (`WatchDown` only tells the holder the stream is down).
///
/// An Agent Coordination that doesn't offer `persona.list_watch` (`unknown_method`)
/// logs one line, sends one `WatchNotOffered`, and returns without reopening:
/// the caller keeps its ordinary page-open and post-write reads on this link
/// and tries the watch again only over a new connection.
pub async fn watch_persona_list(conn: Conn, tx: mpsc::UnboundedSender<SnapshotEvent<PersonaList>>) {
    const OP: Op = Op::CorePersonaListWatch;
    let mut retry = SnapshotRetry::default();
    while !tx.is_closed() {
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let mut unsupported = None;
        let result: Result<(), WatchFailure> = match conn.watch(OP, &list_params(), options).await {
            Err(error) => match not_offered_code(&error) {
                Some(code) => {
                    unsupported = Some(code.to_owned());
                    Ok(())
                }
                None => Err(WatchFailure::of(OP.module(), &error, describe_list)),
            },
            Ok(mut watch) => loop {
                let bytes = tokio::select! {
                    _ = tx.closed() => return,
                    next = watch.next() => match next {
                        Some(bytes) => bytes,
                        None => {
                            let end = tokio::select! {
                                _ = tx.closed() => return,
                                end = watch.ended() => end,
                            };
                            match end {
                                Ok(()) => break Ok(()),
                                Err(error) => match not_offered_code(&error) {
                                    Some(code) => {
                                        unsupported = Some(code.to_owned());
                                        break Ok(());
                                    }
                                    None => {
                                        break Err(WatchFailure::of(OP.module(), &error, describe_list));
                                    }
                                },
                            }
                        }
                    },
                };
                match read_snapshot(OP, &bytes, decode_list_snapshot) {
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
        if let Some(code) = unsupported {
            crate::log_line!(
                "prefrontal {}: {code}; reading the private persona list only on open and after writes until the next connection",
                OP.name()
            );
            let _ = tx.send(SnapshotEvent::WatchNotOffered(OP));
            return;
        }
        let wait = retry.after(&result);
        if !send_snapshot_end(OP, true, result, &tx) {
            return;
        }
        tokio::select! {
            _ = tx.closed() => return,
            _ = sleep(wait) => {}
        }
    }
    let _ = tx.send(SnapshotEvent::WatchStopped(OP));
}

#[cfg(test)]
mod persona_watch_tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use subc_protocol::ErrorBody;

    use super::*;
    use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream, fake};
    use crate::wire::persona_authoring::private::list_reply;

    fn vector(name: &str) -> Value {
        let text = match name {
            "snapshot" => {
                fixture!("app-read-watch-v1/persona.list_watch-snapshot.json")
            }
            "hint" => {
                fixture!("app-read-watch-v1/persona.list_watch-hint.json")
            }
            "refused" => {
                fixture!("app-read-watch-v1/persona.list_watch-refused.json")
            }
            other => panic!("{other}"),
        };
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn persona_list_watch_recordings_decode_by_the_read_decoder() {
        assert_eq!(Op::CorePersonaListWatch.name(), "persona.list_watch");
        assert_eq!(
            Op::CorePersonaListWatch.module(),
            Op::CorePersonaList.module()
        );
        assert_eq!(list_params(), json!({}));

        let snapshot = vector("snapshot");
        assert_eq!(snapshot["request"]["method"], "persona.list_watch");
        assert_eq!(snapshot["request"]["params"], list_params());
        for (notice, read) in [("snapshot", "read"), ("changed", "changedRead")] {
            let bytes = serde_json::to_vec(&snapshot[notice]).unwrap();
            let event = read_snapshot(OP_WATCH, &bytes, decode_list_snapshot).unwrap();
            let SnapshotEvent::Versioned(op, list, _, digest) = event else {
                panic!("{notice} must be a snapshot")
            };
            assert_eq!(op, Op::CorePersonaListWatch);
            let expected_bytes = serde_json::to_vec(&json!({"result": snapshot[read]})).unwrap();
            let expected = list_reply(Ok(&expected_bytes)).unwrap();
            assert_eq!(list, expected);
            assert!(list.is_complete());
            assert_eq!(digest, snapshot[notice]["digest"].as_str().unwrap());
        }
        let first = read_snapshot(
            OP_WATCH,
            &serde_json::to_vec(&snapshot["snapshot"]).unwrap(),
            decode_list_snapshot,
        )
        .unwrap();
        let SnapshotEvent::Versioned(_, first_list, _, _) = first else {
            unreachable!()
        };
        assert_eq!(first_list.rows().len(), 1);

        let hint = vector("hint");
        assert_eq!(hint["request"]["params"], list_params());
        for key in ["hint", "changedHint"] {
            let bytes = serde_json::to_vec(&hint[key]).unwrap();
            let event = read_snapshot(OP_WATCH, &bytes, decode_list_snapshot).unwrap();
            let SnapshotEvent::Hint(op, digest) = event else {
                panic!("{key} must be a hint")
            };
            assert_eq!(op, Op::CorePersonaListWatch);
            assert_eq!(digest, hint[key]["digest"].as_str().unwrap());
        }

        // A wrapped notice is not the frame shape Prefrontal sends.
        let wrapped = serde_json::to_vec(&json!({"result": snapshot["snapshot"]})).unwrap();
        assert!(read_snapshot(OP_WATCH, &wrapped, decode_list_snapshot).is_err());

        // Refusals: only an older module's not-offered code stops the watch.
        let refused = vector("refused");
        assert_eq!(refused["request"]["method"], "persona.list_watch");
        let body: ErrorBody = serde_json::from_value(refused["error"].clone()).unwrap();
        assert_eq!(body.code, "caller_not_admitted");
        assert_eq!(not_offered_code(&CallError::Module(body)), None);
        assert_eq!(
            not_offered_code(&CallError::Module(ErrorBody::new(
                "unknown_method",
                "unknown method"
            ))),
            Some("unknown_method")
        );
    }

    const OP_WATCH: Op = Op::CorePersonaListWatch;

    /// What one watch says, a notice or its end.
    type Said = Result<Vec<u8>, PairedError>;

    struct Link {
        watches: Mutex<Vec<Value>>,
        scripts: Mutex<VecDeque<Vec<Said>>>,
    }

    struct Stream {
        items: VecDeque<Said>,
    }

    impl PairedStream for Stream {
        fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
            Box::pin(async { self.items.pop_front().transpose() })
        }
    }

    impl PairedLink for Link {
        fn call(
            &self,
            _module: &'static str,
            _body: Vec<u8>,
            _deadline: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn watch(
            &self,
            _module: &'static str,
            method: &'static str,
            params: Vec<u8>,
            _deadline: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            Box::pin(async move {
                self.watches.lock().unwrap().push(json!({
                    "method": method,
                    "params": serde_json::from_slice::<Value>(&params).unwrap(),
                }));
                let items = self.scripts.lock().unwrap().pop_front().unwrap_or_default();
                Ok(Box::new(Stream {
                    items: items.into(),
                }) as Box<dyn PairedStream>)
            })
        }
    }

    fn conn_with(scripts: Vec<Vec<Result<Vec<u8>, PairedError>>>) -> (Conn, std::sync::Arc<Link>) {
        let link = std::sync::Arc::new(Link {
            watches: Mutex::new(Vec::new()),
            scripts: Mutex::new(scripts.into()),
        });
        (
            Conn::Paired {
                fingerprint: "paired-test".into(),
                link: link.clone(),
                name: None,
            },
            link,
        )
    }

    fn end_with(code: &str) -> Vec<Result<Vec<u8>, PairedError>> {
        vec![Err(fake::refused(code, "", None))]
    }

    #[tokio::test(start_paused = true)]
    async fn an_older_module_stops_without_retrying_until_opened_again() {
        let (conn, link) = conn_with(vec![
            end_with("unknown_method"),
            end_with("unknown_method"),
            end_with("unknown_method"),
        ]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch_persona_list(conn, tx));

        assert!(matches!(
            rx.recv().await,
            Some(SnapshotEvent::WatchNotOffered(op)) if op == OP_WATCH
        ));
        task.await.unwrap();
        assert!(
            rx.try_recv().is_err(),
            "nothing else follows WatchNotOffered"
        );

        tokio::time::advance(Duration::from_secs(3_600)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            link.watches.lock().unwrap().len(),
            1,
            "never retried on this link"
        );
        assert_eq!(
            link.watches.lock().unwrap()[0]["method"],
            "persona.list_watch"
        );
        assert_eq!(link.watches.lock().unwrap()[0]["params"], json!({}));
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_is_checked_at_stream_end_and_retried_after_a_pause() {
        let (conn, link) = conn_with(vec![
            end_with("caller_not_admitted"),
            end_with("caller_not_admitted"),
            vec![], // clean end after second refusal is followed by a reopen
        ]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch_persona_list(conn, tx));

        assert!(matches!(
            rx.recv().await,
            Some(SnapshotEvent::WatchDown(op, Some(_))) if op == OP_WATCH
        ));
        assert_eq!(
            link.watches.lock().unwrap().len(),
            1,
            "not retried before the pause"
        );
        // No further try before the first backoff ends.
        tokio::time::advance(Duration::from_secs(29)).await;
        tokio::task::yield_now().await;
        assert_eq!(link.watches.lock().unwrap().len(), 1);

        // After the growing pause the watch opens again on its own: a refusal
        // was not taken for the end of the watch.
        tokio::time::advance(Duration::from_secs(2)).await;
        tokio::task::yield_now().await;
        assert!(matches!(
            rx.recv().await,
            Some(SnapshotEvent::WatchDown(op, Some(_))) if op == OP_WATCH
        ));
        assert_eq!(link.watches.lock().unwrap().len(), 2);

        task.abort();
        let _ = task.await;
    }

    #[tokio::test(start_paused = true)]
    async fn recorded_frames_flow_and_an_unreadable_frame_reopens() {
        let snapshot = vector("snapshot");
        let first = serde_json::to_vec(&snapshot["snapshot"]).unwrap();
        let changed = serde_json::to_vec(&snapshot["changed"]).unwrap();
        let (conn, _link) = conn_with(vec![vec![Ok(first), Ok(changed)], vec![]]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch_persona_list(conn, tx));

        let mut seen = Vec::new();
        for _ in 0..2 {
            match rx.recv().await.unwrap() {
                SnapshotEvent::Versioned(_, list, _, _) => seen.push(list.rows().len()),
                _ => panic!("expected snapshot"),
            }
        }
        assert_eq!(seen, [1, 2]);
        task.abort();
        let _ = task.await;
    }
}
