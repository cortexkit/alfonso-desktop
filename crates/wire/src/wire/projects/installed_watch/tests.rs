use serde_json::{Value, json};
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::conn::Reach;

fn recording() -> Value {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/catalog-installed-v1/watch.json"
    ))
    .unwrap();
    rows.into_iter().next().unwrap()
}

fn bodies(record: &Value) -> Vec<Vec<u8>> {
    record["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| {
            assert_eq!(frame["type"], "StreamData");
            serde_json::to_vec(&frame["body"]).unwrap()
        })
        .collect()
}

#[test]
fn catalog_installed_watch_matches_the_recorded_request_and_frames() {
    let record = recording();
    let ask = installed_watch();
    assert_eq!(ask.op().module(), "entorhinal");
    assert_eq!(ask.op().reach(), Reach::Holder);
    assert_eq!(ask.op().name(), record["op"]);
    assert_eq!(ask.params(), &record["request"]);
    assert_eq!(
        bodies(&record)
            .iter()
            .map(|bytes| notice(bytes).unwrap())
            .collect::<Vec<_>>(),
        (0..3)
            .map(|seq| Notice::Resync {
                cursor: Cursor {
                    incarnation: "0123456789abcdef".into(),
                    seq,
                },
            })
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn catalog_installed_watch_counts_first_and_newer_cursors_once_per_subscription() {
    let frames = bodies(&recording());
    let play = |order: &[usize]| {
        let (send, receive) = mpsc::channel(8);
        for &index in order {
            send.try_send(frames[index].clone()).unwrap();
        }
        receive
    };
    let mut invalidations = Vec::new();
    receive(&mut play(&[0, 0, 1, 0, 2]), |cursor| {
        invalidations.push((cursor.incarnation.clone(), cursor.seq));
    })
    .await
    .unwrap();
    assert_eq!(invalidations.len(), 3);
    receive(&mut play(&[2]), |cursor| {
        invalidations.push((cursor.incarnation.clone(), cursor.seq));
    })
    .await
    .unwrap();
    assert_eq!(
        invalidations
            .iter()
            .map(|(incarnation, seq)| (incarnation.as_str(), *seq))
            .collect::<Vec<_>>(),
        [
            ("0123456789abcdef", 0),
            ("0123456789abcdef", 1),
            ("0123456789abcdef", 2),
            ("0123456789abcdef", 2)
        ],
        "the first frame after reopening must recheck"
    );
}

/// The watch carries no build failure: a frame before it, one when it
/// appears and one when it clears are bare resync notices, each of which
/// has the reader read `catalog.installed` again for its `pending_error`.
#[tokio::test]
async fn a_build_failure_appearing_and_clearing_sends_bare_resync_frames() {
    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/catalog-installed-v1.11/pending-error.json"
    ))
    .unwrap();
    let record = records
        .iter()
        .find(|record| record["op"] == "catalog.installed_watch")
        .unwrap();
    let frames = bodies(record);
    for frame in &frames {
        let body: Value = serde_json::from_slice(frame).unwrap();
        assert_eq!(
            body.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["cursor", "kind"]
        );
    }
    let (send, mut stream) = mpsc::channel(3);
    for frame in frames {
        send.try_send(frame).unwrap();
    }
    drop(send);
    let mut rereads = Vec::new();
    receive(&mut stream, |cursor| rereads.push(cursor.seq))
        .await
        .unwrap();
    assert_eq!(rereads, [0, 1, 2]);
}

#[tokio::test]
async fn catalog_installed_watch_rejects_malformed_frames_without_invalidation() {
    let frames = bodies(&recording());
    for bad in [
        json!({"result": recording()["frames"][0]["body"]}),
        json!({"kind":"snapshot","cursor":{"incarnation":"a","seq":0}}),
        json!({"kind":"resync","cursor":{"incarnation":"a","seq":-1}}),
        json!({"kind":"resync"}),
    ] {
        let (send, mut stream) = mpsc::channel(3);
        send.try_send(frames[0].clone()).unwrap();
        send.try_send(serde_json::to_vec(&bad).unwrap()).unwrap();
        send.try_send(frames[1].clone()).unwrap();
        drop(send);
        let mut invalidations = 0;
        let error = receive(&mut stream, |_| invalidations += 1)
            .await
            .unwrap_err();
        assert_eq!(invalidations, 1);
        assert!(matches!(
            retry_result(OP, Err(End::Frame(error))),
            Ok(Err(_))
        ));
    }
}

#[test]
fn catalog_installed_watch_distinguishes_terminal_refusals_from_reopen_backoff() {
    let module_end = |code: &str| {
        End::Call(CallError::Module(ErrorBody {
            code: code.into(),
            message: String::new(),
            detail: None,
        }))
    };
    for (code, expected) in [
        ("unknown_method", Refusal::NotOffered),
        ("unknown_op", Refusal::NotOffered),
        ("forbidden", Refusal::Denied),
        ("permission_denied", Refusal::Denied),
        ("not_admitted", Refusal::Denied),
    ] {
        let mut retry = SnapshotRetry::default();
        let mut received = None;
        assert_eq!(
            pause_before_reopening(OP, Err(module_end(code)), &mut retry, |update| {
                if let Update::Refused(refusal) = update {
                    received = Some(refusal);
                }
            }),
            None,
            "{code} must not reopen"
        );
        assert_eq!(received, Some(expected), "{code}");
    }
    let temporarily_busy = retry_result(OP, Err(module_end("busy"))).unwrap();
    let mut retry = SnapshotRetry::default();
    assert_eq!(retry.after(&temporarily_busy), wire::retry_wait(1));
    assert_eq!(retry.after(&temporarily_busy), wire::retry_wait(2));
    assert_eq!(
        retry.after(&retry_result(OP, Ok(())).unwrap()),
        wire::REOPEN_AFTER
    );
}

#[test]
fn the_directory_goes_stale_before_each_reopen_but_a_refusal_ends_the_watch() {
    let op = super::super::computers_watch().op();
    let error = |code: &str| Err(End::Call(CallError::Module(ErrorBody::new(code, ""))));
    let mut retry = SnapshotRetry::default();
    let mut gaps = 0;
    for (end, pause, count) in [
        (Ok(()), Some(wire::REOPEN_AFTER), 1),
        (error("busy"), Some(wire::retry_wait(1)), 2),
        (error("busy"), Some(wire::retry_wait(2)), 3),
        (error("permission_denied"), None, 3),
    ] {
        assert_eq!(
            pause_before_reopening(op, end, &mut retry, |update| {
                if update == Update::Interrupted {
                    gaps += 1;
                }
            }),
            pause
        );
        assert_eq!(gaps, count);
    }
}

/// A paired computer's list is followed over its own link: each news of its
/// cursors counts once, and its refusal ends the watch for good.
#[tokio::test]
async fn a_paired_computers_installed_list_is_followed_over_its_link() {
    use crate::wire::conn::fake::{Sent, refused_after};
    let frames = bodies(&recording());
    let (conn, fake) = refused_after(
        [0, 1, 1, 0, 2].map(|at| Ok(frames[at].clone())),
        "permission_denied",
    );
    let mut seen = Vec::new();
    follow_paired(&conn, |update| {
        seen.push(match update {
            Update::Cursor(_) => "news",
            Update::Interrupted => "gap",
            Update::Refused(Refusal::Denied) => "denied",
            Update::Refused(Refusal::NotOffered) => "not offered",
        });
    })
    .await;
    assert_eq!(seen, ["news", "news", "news", "denied"]);
    let sent = fake.sent.lock().unwrap();
    let [
        Sent::Watch {
            module,
            method,
            params,
            ..
        },
    ] = sent.as_slice()
    else {
        panic!("one watch, got {sent:?}");
    };
    assert_eq!(
        (*module, *method, params.as_slice()),
        ("entorhinal", "catalog.installed_watch", b"{}".as_slice())
    );
}

/// The directory of computers sends the same cursor-only notices, read by
/// the same reader: the first, then only a newer cursor or a new
/// incarnation, prompts another read.
#[tokio::test]
async fn the_computers_watch_is_this_computers_and_reads_its_recorded_notices() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/project-computers-v1/watch-v1.1.json"
    ))
    .unwrap();
    let [record] = rows.as_slice() else {
        panic!("expected one recording")
    };
    let ask = super::super::computers_watch();
    assert_eq!(ask.op().name(), record["op"]);
    assert_eq!(ask.op().module(), "entorhinal");
    assert_eq!(ask.op().reach(), Reach::ThisComputer);
    assert_eq!(ask.op().far_module(), None);
    assert_eq!(ask.params(), &record["request"]);

    let frames = bodies(record);
    let mut moved = serde_json::from_slice::<Value>(&frames[0]).unwrap();
    moved["cursor"]["incarnation"] = "fedcba9876543210".into();
    let reopened = serde_json::to_vec(&moved).unwrap();
    let (send, mut events) = mpsc::channel(8);
    for frame in [&frames[0], &frames[1], &frames[0], &frames[1], &reopened] {
        send.try_send(frame.clone()).unwrap();
    }
    drop(send);
    let mut invalidations = 0;
    receive(&mut events, |_| invalidations += 1).await.unwrap();
    assert_eq!(invalidations, 3);
}
