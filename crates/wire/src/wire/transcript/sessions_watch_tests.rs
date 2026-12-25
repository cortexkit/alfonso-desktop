use super::super::{
    SnapshotEvent,
    sessions::{AgentSessions, Notice, Row},
};
use super::*;

/// Worker chats remain readable without an Alfonso binding or its lookup.
#[tokio::test]
async fn a_broca_session_without_an_entorhinal_record_is_ready() {
    let lookups = std::cell::Cell::new(0);
    let ready = lookup_with("broca", || async {
        lookups.set(lookups.get() + 1);
        Ok(None)
    })
    .await;
    assert_eq!(
        ready,
        Ok(Readable::Ready),
        "an unrecorded Broca worker chat must be readable"
    );
    assert_eq!(lookups.get(), 0, "Broca workers need no Entorhinal lookup");
    let (_, state) = bindings(None);
    assert_eq!(
        watched_readable(&state, "broca", "worker-session"),
        Some(Readable::Ready)
    );
}

fn binding(runner: Option<&str>) -> Notice {
    Notice::Resync {
        sessions: Some(vec![Row {
            harness: "opencode".into(),
            session: "home".into(),
            runner: runner.map(str::to_owned),
            role: None,
            registered_at_ms: Some(700),
            liveness: None,
        }]),
    }
}

#[tokio::test]
async fn sessions_watch_host_move_restarts_the_reader_without_a_timed_lookup() {
    let mut entry = AgentSessions::default();
    entry.apply(SnapshotEvent::Notice(binding(None), vec![]));
    let (_, mut state) = bindings(Some(entry.subscribe()));
    assert_eq!(
        watched_readable(&state, "opencode", "home"),
        Some(Readable::Unrecorded)
    );
    let movement = moved_with(
        "opencode",
        "home",
        Readable::Unrecorded,
        &mut state,
        RECHECK,
        || async { panic!("a healthy watch performed a timed lookup") },
    );
    let rebind = async {
        tokio::task::yield_now().await;
        entry.apply(SnapshotEvent::Notice(
            Notice::Changes {
                sessions: vec![Row {
                    harness: "opencode".into(),
                    session: "home".into(),
                    runner: Some("thalamus-harness".into()),
                    role: None,
                    registered_at_ms: Some(700),
                    liveness: None,
                }],
                removed: vec![],
            },
            vec![],
        ));
    };
    tokio::time::timeout(Duration::from_secs(1), async {
        tokio::join!(movement, rebind);
    })
    .await
    .unwrap();
    assert_eq!(
        watched_readable(&state, "opencode", "home"),
        Some(Readable::Ready)
    );
}

#[tokio::test]
async fn sessions_watch_down_makes_the_host_lookup_due_immediately() {
    let mut entry = AgentSessions::default();
    entry.apply(SnapshotEvent::Notice(binding(None), vec![]));
    let (_, mut state) = bindings(Some(entry.subscribe()));
    let calls = std::cell::Cell::new(0);
    let movement = moved_with(
        "opencode",
        "home",
        Readable::Unrecorded,
        &mut state,
        RECHECK,
        || {
            calls.set(calls.get() + 1);
            std::future::ready(Ok(Readable::Ready))
        },
    );
    let down = async {
        tokio::task::yield_now().await;
        entry.apply(SnapshotEvent::Down(Some("watch_capacity".into())));
    };
    tokio::time::timeout(Duration::from_secs(1), async {
        tokio::join!(movement, down);
    })
    .await
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(watched_readable(&state, "opencode", "home"), None);
}

#[tokio::test]
async fn sessions_watch_late_owner_attaches_without_restarting_or_rereading() {
    let mut entry = AgentSessions::default();
    entry.apply(SnapshotEvent::Notice(binding(None), vec![]));
    let (attach, mut state) = bindings(None);
    assert_eq!(watched_readable(&state, "opencode", "home"), None);
    let key = ("opencode".into(), "home".into());
    let mut all = Transcripts::default();
    all.acquire(&key, true);
    let reader = tokio::spawn(std::future::pending::<()>());
    let (shown, _) = tokio::sync::watch::channel(true);
    let reading = Reading::new(reader.abort_handle(), shown, attach);
    let generation = all.begin_follow(&key, reading);
    let calls = std::cell::Cell::new(0);
    let (first, looked_up) = tokio::sync::oneshot::channel();
    let mut first = Some(first);
    let (mut late_answer, reply) = tokio::sync::oneshot::channel::<Result<Readable, String>>();
    let mut reply = Some(reply);
    {
        // A short injected interval exercises the same timer without
        // making this core-only test wait a minute for its first lookup.
        let movement = moved_with(
            "opencode",
            "home",
            Readable::Unrecorded,
            &mut state,
            Duration::from_millis(10),
            || {
                calls.set(calls.get() + 1);
                if let Some(first) = first.take() {
                    let _ = first.send(());
                }
                let reply = reply
                    .take()
                    .expect("a healthy attachment started a second lookup");
                async move {
                    reply
                        .await
                        .unwrap_or_else(|_| Err("lookup cancelled".into()))
                }
            },
        );
        tokio::pin!(movement);
        let learn_owner = async {
            looked_up.await.unwrap();
            assert!(needs_bindings(&mut all, &key));
            attach_bindings(&mut all, &key, entry.subscribe());
            assert!(!needs_bindings(&mut all, &key));
            late_answer.closed().await;
            assert!(
                late_answer.send(Ok(Readable::Ready)).is_err(),
                "the late fallback answer was still accepted"
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        };
        tokio::time::timeout(Duration::from_secs(1), async {
            tokio::select! {
                () = &mut movement => panic!("attaching the same host restarted the reader and would reread its page"),
                () = learn_owner => {},
            }
        }).await.expect("late attachment did not cancel the in-flight lookup");
    }
    assert_eq!(
        watched_readable(&state, "opencode", "home"),
        Some(Readable::Unrecorded),
        "the late owner did not attach its watched state"
    );
    assert_eq!(
        calls.get(),
        1,
        "a healthy late attachment kept the timed lookup running"
    );
    assert_eq!(
        all.of(&key).unwrap().generation,
        generation,
        "ownership restarted the follow"
    );
}
