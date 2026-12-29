use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
};

use serde_json::json;
use tokio::{sync::mpsc, time::timeout};

use super::fake::*;
use super::*;
use crate::wire::{
    SnapshotEvent, SnapshotWatch, call_options, describe_core, graph, maybe_sent, out_of_reach,
};

#[tokio::test]
async fn holder_read_sends_the_request_body_and_returns_its_bytes() {
    let expected = br#"{"result":{"lanes":[]}}"#.to_vec();
    let (conn, fake) = answers([Ok(expected.clone())]);
    let op = Op::CoreBoardState;
    let params = json!({"agent_id":"agent-a"});
    let body = request(op, &params).2;
    let options = call_options();
    assert_eq!(
        conn.call(op, &params, options.clone()).await.unwrap(),
        expected
    );
    let sent = fake.sent.lock().unwrap();
    let [
        Sent::Call {
            module,
            body: actual,
            deadline,
            ..
        },
    ] = sent.as_slice()
    else {
        panic!("expected one call, got {sent:?}");
    };
    assert_eq!(Some(*module), op.far_module());
    assert_eq!(*module, "prefrontal");
    assert_eq!(*actual, body);
    assert_eq!(*deadline, options.timeout);
}

#[tokio::test]
async fn holder_watch_sends_only_the_method_and_params_and_turns_null_into_an_object() {
    let op = Op::McContextWatch;
    let options = SubscribeOptions {
        route_open_timeout: Duration::from_secs(9),
        ..Default::default()
    };
    for (input, encoded) in [
        (
            json!({"session":"a","cursor":3}),
            br#"{"session":"a","cursor":3}"#.as_slice(),
        ),
        (Value::Null, b"{}".as_slice()),
    ] {
        let (conn, fake) = paired(Fake::default());
        let body: Value = serde_json::from_slice(&request(op, &input).2).unwrap();
        conn.watch(op, &input, options.clone()).await.unwrap();
        assert_eq!(
            fake.sent.lock().unwrap().as_slice(),
            &[Sent::Watch {
                module: op.far_module().unwrap(),
                method: op.name(),
                params: encoded.to_vec(),
                deadline: options.route_open_timeout,
            }]
        );
        assert_eq!(op.far_module(), Some("magic-context"));
        assert_eq!(body["method"], op.name());
        assert_eq!(body["params"], input);
        if !input.is_null() {
            assert_eq!(serde_json::to_vec(&body["params"]).unwrap(), encoded);
        }
    }
}

fn assert_refusal(error: CallError, code: &str, message: &str, detail: Option<Value>) {
    let CallError::Module(body) = error else {
        panic!("expected module refusal, got {error:?}");
    };
    assert_eq!(body.code, code);
    assert_eq!(body.message, message);
    assert_eq!(body.detail, detail);
}

#[tokio::test]
async fn paired_call_preserves_a_module_refusal() {
    let detail = Some(json!({"unknown":"for_user"}));
    let (conn, fake) = answers([Err(refused(
        "unknown_method",
        "Not served here",
        detail.clone(),
    ))]);
    let error = conn
        .call(Op::CoreBoardState, &json!({}), call_options())
        .await
        .unwrap_err();
    assert_refusal(error, "unknown_method", "Not served here", detail);
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn paired_failure_uses_existing_words_and_may_have_been_sent() {
    for (failure, expected) in [
        (PairedFailure::TimedOut, "Chat Views didn’t answer in time."),
        (
            PairedFailure::CannotBeReached,
            "Chat Views can’t be reached right now.",
        ),
    ] {
        let (conn, _) = answers([Err(PairedError::Failed(failure))]);
        let error = conn
            .call(Op::OccipitalTranscriptPage, &json!({}), call_options())
            .await
            .unwrap_err();
        assert!(
            matches!(&error, CallError::OutcomeUnknown(source) if source.downcast_ref::<PairedFailure>() == Some(&failure))
        );
        assert!(maybe_sent(&error));
        assert_eq!(out_of_reach("occipital", &error), expected);
    }
}

#[test]
fn a_change_whose_answer_is_gone_is_maybe_sent_and_says_it_ran() {
    let error: CallError = PairedError::Failed(PairedFailure::AnswerGone).into();
    assert!(
        matches!(&error, CallError::OutcomeUnknown(source) if source.downcast_ref::<PairedFailure>() == Some(&PairedFailure::AnswerGone))
    );
    assert!(maybe_sent(&error));
    assert_eq!(
        out_of_reach("occipital", &error),
        crate::wire::PAIRED_ANSWER_GONE
    );
    assert_eq!(
        out_of_reach("occipital", &error),
        "The change ran on the other computer, but its answer is missing."
    );
}

#[tokio::test]
async fn a_paired_read_the_catalog_does_not_share_is_not_sent() {
    for (computer, expected) in [
        (
            Some("Test VM"),
            "Test VM doesn’t share this with this app yet.",
        ),
        (
            None,
            "The other computer doesn’t share this with this app yet.",
        ),
    ] {
        let (_, fake) = answers([Err(PairedError::NotSent(PairedFailure::ReadNotShared))]);
        let conn = Conn::Paired {
            fingerprint: "paired-a".into(),
            link: fake.clone(),
            name: computer.map(str::to_owned),
        };
        let error = conn
            .call(Op::RoutingHeadChoices, &json!({}), call_options())
            .await
            .unwrap_err();
        assert!(matches!(error, CallError::NotSent(_)));
        assert!(!maybe_sent(&error));
        assert!(!super::super::waiting_helps(&error));
        assert!(error.to_string().contains("method=\"route.head_choices\""));
        assert_eq!(out_of_reach("Routing", &error), expected);
        assert_eq!(fake.sent.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn store_busy_resends_the_same_read_after_the_named_pause() {
    let (conn, fake) = answers([Err(busy(15)), Ok(b"answer".to_vec())]);
    let options = CallOptions {
        timeout: Duration::from_secs(2),
        ..Default::default()
    };
    assert_eq!(
        conn.call(
            Op::CoreBoardState,
            &json!({"agent_id":"a"}),
            options.clone()
        )
        .await
        .unwrap(),
        b"answer"
    );
    let sent = fake.sent.lock().unwrap();
    let [
        Sent::Call {
            module: first_module,
            body: first,
            deadline: first_deadline,
            at: start,
        },
        Sent::Call {
            module: second_module,
            body: second,
            deadline: second_deadline,
            at: resend,
        },
    ] = sent.as_slice()
    else {
        panic!("expected one resend, got {sent:?}");
    };
    let pause = Duration::from_millis(15);
    assert_eq!((first_module, first), (second_module, second));
    assert_eq!(*first_deadline, options.timeout);
    assert!(
        *resend - *start >= pause,
        "resent before retry_after_ms elapsed"
    );
    assert!(
        *second_deadline <= *first_deadline - pause,
        "the resend got a new deadline"
    );
}

/// On a paired computer too, only prefrontal's `store_busy` is sent again:
/// another module's comes back as the refusal it is.
#[tokio::test]
async fn store_busy_from_another_paired_module_is_not_resent() {
    let (conn, fake) = answers([Err(busy(15)), Ok(b"should not send".to_vec())]);
    let options = CallOptions {
        timeout: Duration::from_secs(2),
        ..Default::default()
    };
    let result = conn
        .call(Op::OccipitalTranscriptPage, &json!({}), options)
        .await;
    assert!(matches!(result, Err(CallError::Module(body)) if body.code == "store_busy"));
    assert_eq!(fake.sent.lock().unwrap().len(), 1, "sent again");
}

#[tokio::test]
async fn store_busy_never_schedules_a_resend_past_the_call_deadline() {
    let (conn, fake) = answers([Err(busy(100)), Ok(b"should not send".to_vec())]);
    let options = CallOptions {
        timeout: Duration::from_millis(30),
        ..Default::default()
    };
    let result = timeout(
        Duration::from_secs(1),
        conn.call(Op::CoreBoardState, &json!({}), options),
    )
    .await
    .expect("a retry pause past the deadline must not be scheduled");
    assert_eq!(
        fake.sent.lock().unwrap().len(),
        1,
        "resent after the deadline"
    );
    assert!(matches!(result, Err(CallError::Module(body)) if body.code == "store_busy"));
}

#[tokio::test]
async fn this_computer_op_never_reaches_a_paired_link_as_call_or_watch() {
    let (conn, fake) = paired(Fake::default());
    let op = Op::OccipitalModelNames;
    let call = conn.call(op, &(), call_options()).await;
    let watch = conn.watch(op, &(), SubscribeOptions::default()).await;
    let sent = fake.sent.lock().unwrap();
    assert!(
        sent.is_empty(),
        "local-only operation reached the link: {sent:?}"
    );
    for error in [call.err().unwrap(), watch.err().unwrap()] {
        assert!(
            matches!(&error, CallError::NotSent(source) if source.downcast_ref::<LocalOnly>().is_some_and(|local| local.0 == op))
        );
        assert!(!maybe_sent(&error));
        assert_eq!(
            out_of_reach("occipital", &error),
            "Chat Views can’t be reached right now."
        );
    }
}

fn streaming(items: impl IntoIterator<Item = Result<Vec<u8>, PairedError>>) -> Conn {
    paired(Fake {
        stream: Mutex::new(FakeStream {
            items: items.into_iter().collect(),
            dropped: None,
        }),
        ..Default::default()
    })
    .0
}

#[tokio::test]
async fn paired_watch_delivers_events_and_keeps_a_terminal_refusal() {
    let detail = Some(json!({"source":"remote"}));
    let conn = streaming([
        Ok(b"first".to_vec()),
        Ok(b"second".to_vec()),
        Err(refused(
            "not_admitted",
            "Cannot follow this chat",
            detail.clone(),
        )),
    ]);
    let mut watch = conn
        .watch(Op::OccipitalChatWatch, &(), SubscribeOptions::default())
        .await
        .unwrap();
    assert_eq!(watch.next().await.as_deref(), Some(b"first".as_slice()));
    assert_eq!(watch.next().await.as_deref(), Some(b"second".as_slice()));
    assert_eq!(watch.next().await, None);
    assert_refusal(
        watch.ended().await.unwrap_err(),
        "not_admitted",
        "Cannot follow this chat",
        detail,
    );
    assert_eq!(watch.next().await, None);
}

#[tokio::test]
async fn paired_watch_reports_a_clean_end() {
    let mut watch = streaming([Ok(b"event".to_vec())])
        .watch(Op::OccipitalChatWatch, &(), SubscribeOptions::default())
        .await
        .unwrap();
    assert_eq!(watch.next().await.as_deref(), Some(b"event".as_slice()));
    assert_eq!(watch.next().await, None);
    assert!(watch.ended().await.is_ok());
}

#[tokio::test]
async fn paired_approval_presence_watch_keeps_the_transport_end_separate_from_notices() {
    use crate::wire::paired_approval::presence::{Notice, decode_notice, presence_watch};

    let vectors: Value = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/callosum-presence-v1/cases.json"
    )))
    .unwrap();
    let notice = serde_json::to_vec(&vectors["notice"]).unwrap();
    for terminal in [
        None,
        Some(refused("fed_not_exposed", "Watch refused", None)),
    ] {
        let conn = streaming(std::iter::once(Ok(notice.clone())).chain(terminal.clone().map(Err)));
        let plan = presence_watch("paired-a");
        let (op, params) = plan.for_connection(&conn).unwrap();
        let mut watch = conn
            .watch(op, params, SubscribeOptions::default())
            .await
            .unwrap();
        assert!(matches!(
            decode_notice(&watch.next().await.unwrap()),
            Ok(Notice::Request(_))
        ));
        assert_eq!(watch.next().await, None);
        match terminal {
            None => assert!(watch.ended().await.is_ok()),
            Some(_) => assert_refusal(
                watch.ended().await.unwrap_err(),
                "fed_not_exposed",
                "Watch refused",
                None,
            ),
        }
    }
}

#[tokio::test]
async fn asking_how_a_paired_watch_ended_before_its_end_waits_for_the_end() {
    let mut watch = streaming([
        Ok(b"event".to_vec()),
        Err(refused("not_allowed", "No", None)),
    ])
    .watch(Op::OccipitalChatWatch, &(), SubscribeOptions::default())
    .await
    .unwrap();
    let Err(CallError::Module(body)) = watch.ended().await else {
        panic!("the refusal that ends the watch must come out, not a clean end");
    };
    assert_eq!(body.code, "not_allowed");
    assert_eq!(watch.next().await, None);
}

#[tokio::test]
async fn dropping_a_paired_watch_drops_its_stream() {
    let dropped = Arc::new(AtomicBool::new(false));
    let (conn, fake) = paired(Fake {
        stream: Mutex::new(FakeStream {
            items: VecDeque::new(),
            dropped: Some(dropped.clone()),
        }),
        ..Default::default()
    });
    let watch = conn
        .watch(Op::OccipitalChatWatch, &(), SubscribeOptions::default())
        .await
        .unwrap();
    assert!(
        !dropped.load(Ordering::SeqCst),
        "the stream is live until the watch is dropped"
    );
    drop(watch);
    assert!(
        dropped.load(Ordering::SeqCst),
        "the stream outlived the watch"
    );
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn paired_work_graph_watch_decodes_a_snapshot_frame() {
    let sample: Value = serde_json::from_str(fixture!("work-graph-v1/live-consult.json")).unwrap();
    let frame = serde_json::to_vec(&json!({
        "frame": "snapshot",
        "digest": "graph-version",
        "body": sample["reply"]["result"],
    }))
    .unwrap();
    let conn = streaming([Ok(frame)]);
    let op = Op::CoreWorkGraphWatch;
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut state = SnapshotWatch::<graph::Graph>::default();
    state.want();
    let wanted = state.start().unwrap();
    let driver = watch_snapshot_params(
        conn,
        op,
        json!({"id":"ct_wg_live"}),
        wanted,
        tx,
        graph::decode_graph,
        |error| describe_core(error, "the run chart", true),
    );
    let read = async {
        let Some(SnapshotEvent::Versioned(source, graph, unreadable, digest)) = rx.recv().await
        else {
            panic!("expected a decoded work graph snapshot");
        };
        assert_eq!(source, op);
        assert_eq!(graph.id, "ct_wg_live");
        assert!(unreadable.is_empty());
        assert_eq!(digest, "graph-version");
        rx.close();
    };
    tokio::join!(read, driver);
}

#[test]
fn paired_identity_depends_on_the_fingerprint_and_never_matches_here() {
    let first = paired(Fake::default()).0;
    let same = paired(Fake::default()).0;
    let different = Conn::Paired {
        fingerprint: "paired-b".into(),
        name: None,
        link: Arc::new(Fake::default()),
    };
    assert!(first.same_connection(&same));
    assert!(first.clone().same_connection(&first));
    assert!(!first.same_connection(&different));
    assert!(!same_paired_connection(first.paired_fingerprint(), None));
    assert!(!same_paired_connection(None, first.paired_fingerprint()));
}

mod reach;

/// A link that writes down the order each change was given and refuses it.
#[derive(Default)]
struct Ordered(Mutex<Vec<(String, crate::wire::ChangeOrder)>>);

impl PairedLink for Ordered {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(PairedError::NotSent(PairedFailure::ComputerTooOld)) })
    }

    fn change<'a>(
        &'a self,
        _: &'static str,
        order: crate::wire::ChangeOrder,
        head: Vec<u8>,
        _: Option<Vec<u8>>,
        _: Duration,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        let head: Value = serde_json::from_slice(&head).unwrap();
        let method = head["method"].as_str().unwrap().to_owned();
        self.0.lock().unwrap().push((method, order));
        Box::pin(async { Err(PairedError::NotSent(PairedFailure::AppTooOld)) })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async { Err(PairedError::Failed(PairedFailure::ComputerTooOld)) })
    }
}

fn named(name: Option<&str>) -> (Conn, Arc<Ordered>) {
    let link = Arc::new(Ordered::default());
    let conn = Conn::Paired {
        fingerprint: "paired-a".into(),
        name: name.map(str::to_owned),
        link: link.clone(),
    };
    (conn, link)
}

/// The person's Stop goes ahead of what is under way. Everything else keeps
/// its order: "Send now" needs the message it moves to be there already, and
/// an upload its earlier pieces.
#[tokio::test]
async fn only_what_stops_running_work_goes_ahead_of_earlier_changes() {
    use crate::wire::ChangeOrder::{InTurn, Now};
    let (conn, link) = named(None);
    let write = Write::new(conn, Default::default());
    let ops = [
        (Op::OccipitalStop, Now),
        (Op::OccipitalStopAll, Now),
        (Op::OccipitalSendMessage, InTurn),
        (Op::OccipitalRetryUnsent, InTurn),
        (Op::OccipitalPromoteSend, InTurn),
        (Op::OccipitalUploadChunk, InTurn),
        (Op::AgentArchiveCancel, InTurn),
    ];
    for (op, _) in ops {
        let params = json!({});
        assert!(write.call(op, &params, call_options()).await.is_err());
        let framed = write.framed(op, &params, b"piece".to_vec(), call_options());
        assert!(framed.await.is_err());
    }
    let expected: Vec<_> = ops
        .iter()
        .flat_map(|&(op, order)| vec![(op.name().to_owned(), order); 2])
        .collect();
    assert_eq!(*link.0.lock().unwrap(), expected);
    assert_eq!(Op::ShellsStop.change_order(), Now);
    // Changes offered by a catalog always go in turn, so no stop may be one.
    for op in DETAILS_OFFERS {
        assert_eq!(op.change_order(), InTurn, "{op:?}");
    }
}

/// A computer without a common version says in the place of any other failure
/// who needs the update, and nothing of the request was sent.
#[tokio::test]
async fn a_computer_without_a_common_version_says_who_needs_the_update() {
    let computer = "Workshop needs a CortexKit update before Alfonso can connect.";
    let app = "This Alfonso is too old to connect to Workshop. Update Alfonso.";
    let (conn, _) = named(Some("Workshop"));
    let read = conn
        .call(Op::CoreBoardState, &json!({}), call_options())
        .await
        .unwrap_err();
    let watch = conn
        .watch(Op::McContextWatch, &json!({}), Default::default())
        .await
        .err()
        .unwrap();
    let change = Write::new(conn, Default::default())
        .call(Op::OccipitalSendMessage, &json!({}), call_options())
        .await
        .unwrap_err();
    for (error, words) in [(&read, computer), (&watch, computer), (&change, app)] {
        assert_eq!(out_of_reach("occipital", error), words);
        assert!(!maybe_sent(error));
        let wait = crate::wire::unsent::wait_for(error, words).unwrap();
        assert!(!wait.unreachable, "a waiting question shows the sentence");
        assert!(says_too_old(words));
    }
    let (conn, _) = named(None);
    let unnamed = conn
        .call(Op::CoreBoardState, &json!({}), call_options())
        .await
        .unwrap_err();
    assert_eq!(
        out_of_reach("occipital", &unnamed),
        "The other computer needs a CortexKit update before Alfonso can connect."
    );
    assert!(!says_too_old(
        "Chat Views can\u{2019}t be reached right now."
    ));
}
