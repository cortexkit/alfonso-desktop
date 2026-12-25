use super::alone::{read_and_watch, watch_display, watch_notices};
use super::*;
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
use serde_json::json;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::{sync::watch, time::Instant};

const RETRIES: [u64; 6] = [0, 5, 15, 35, 75, 135];

#[derive(Debug)]
struct Call {
    at: Duration,
    method: String,
    params: Value,
}

struct ChatLink {
    start: Instant,
    calls: mpsc::UnboundedSender<Call>,
    streams: Mutex<VecDeque<Stream>>,
    empty: bool,
    empty_replies: Mutex<VecDeque<Value>>,
}

#[derive(Clone, Default)]
struct Stream {
    notice: Option<&'static [u8]>,
    following: Option<&'static [u8]>,
    duration: Duration,
    refusal: Option<(&'static str, &'static str)>,
    stay_open: bool,
}

impl PairedStream for Stream {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async move {
            if let Some(notice) = self.notice.take() {
                return Ok(Some(notice.to_vec()));
            }
            if let Some(next) = self.following.take() {
                return Ok(Some(next.to_vec()));
            }
            if !self.duration.is_zero() {
                tokio::time::sleep(self.duration).await;
            }
            if self.stay_open {
                return std::future::pending().await;
            }
            match self.refusal.take() {
                Some((code, message)) => Err(PairedError::Refused {
                    code: code.into(),
                    message: message.into(),
                    detail: None,
                }),
                None => Ok(None),
            }
        })
    }
}

impl ChatLink {
    fn record(&self, method: String, params: Value) {
        self.calls
            .send(Call {
                at: self.start.elapsed(),
                method,
                params,
            })
            .unwrap();
    }
}

impl PairedLink for ChatLink {
    fn call(
        &self,
        _: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let body: Value = serde_json::from_slice(&body).unwrap();
        let method = body["method"].as_str().unwrap();
        assert_eq!(method, Op::OccipitalTranscriptPage.name());
        let params = &body["params"];
        self.record(method.to_owned(), params.clone());
        let row = |id, ordinal| {
            json!({
                "messageId": id, "ordinal": ordinal, "role": "assistant", "timestamp": 0,
                "parts": [{ "type": "text", "text": "A message" }],
            })
        };
        let result = if let Some(since) = params["claim"]["sinceMessageId"].as_str() {
            let new = if since == "held" {
                vec![row("new", 2)]
            } else {
                Vec::new()
            };
            json!({"claim": "matched", "vouchedFromMessageId": since, "newTurns": new})
        } else if params.get("claim").is_some() {
            self.empty_replies
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected empty claim read")
        } else {
            let messages = if self.empty {
                Vec::new()
            } else {
                vec![row("held", 1)]
            };
            json!({"version": "v1", "messages": messages})
        };
        Box::pin(async move { Ok(serde_json::to_vec(&json!({"result": result})).unwrap()) })
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.record(method.to_owned(), serde_json::from_slice(&params).unwrap());
        let stream = self.streams.lock().unwrap().pop_front();
        Box::pin(async move {
            match stream {
                Some(stream) => Ok(Box::new(stream) as Box<dyn PairedStream>),
                None => std::future::pending().await,
            }
        })
    }
}

fn connection(streams: Vec<Stream>, empty: bool) -> (Conn, mpsc::UnboundedReceiver<Call>) {
    connection_with_empty_replies(streams, empty, Vec::new())
}

fn connection_with_empty_replies(
    streams: Vec<Stream>,
    empty: bool,
    empty_replies: Vec<Value>,
) -> (Conn, mpsc::UnboundedReceiver<Call>) {
    let (calls, receive) = mpsc::unbounded_channel();
    let conn = Conn::Paired {
        fingerprint: "workshop".into(),
        name: None,
        link: Arc::new(ChatLink {
            start: Instant::now(),
            calls,
            streams: Mutex::new(streams.into()),
            empty,
            empty_replies: Mutex::new(empty_replies.into()),
        }),
    };
    (conn, receive)
}

fn refusals() -> Vec<Stream> {
    ["connection is full", "reader is full"]
        .into_iter()
        .cycle()
        .take(5)
        .map(|message| Stream {
            notice: None,
            refusal: Some(("watch_capacity", message)),
            ..Stream::default()
        })
        .collect()
}

fn transcript(
    conn: Conn,
    visible: watch::Receiver<bool>,
    tx: mpsc::UnboundedSender<Update>,
) -> tokio::task::AbortHandle {
    tokio::spawn(async move {
        read_and_watch(
            conn,
            "broca".into(),
            "chat".into(),
            tx,
            Arc::default(),
            &visible,
            None,
        )
        .await;
    })
    .abort_handle()
}

async fn through_watches(
    calls: &mut mpsc::UnboundedReceiver<Call>,
    op: Op,
    mut count: usize,
) -> (Vec<Call>, Vec<Call>) {
    let (mut reads, mut watches) = (Vec::new(), Vec::new());
    while count > 0 {
        let call = tokio::time::timeout(Duration::from_secs(150), calls.recv())
            .await
            .expect("the next request must arrive before the test deadline")
            .expect("the driver must keep retrying");
        if call.method == op.name() {
            watches.push(call);
            count -= 1;
        } else {
            assert_eq!(call.method, Op::OccipitalTranscriptPage.name());
            reads.push(call);
        }
    }
    (reads, watches)
}

fn seconds(calls: &[Call]) -> Vec<u64> {
    calls.iter().map(|call| call.at.as_secs()).collect()
}

#[tokio::test(start_paused = true)]
async fn the_next_watch_claim_uses_the_cut_floor() {
    let mut chat = alfonso_chat::transcript::through::chat(401);
    let (conn, mut calls) = connection(refusals(), false);
    let (_shown, visible) = watch::channel(true);
    let (tx, _updates) = mpsc::unbounded_channel();
    let resume = chat.held_copy().cloned();
    tokio::spawn(async move {
        read_and_watch(
            conn,
            "broca".into(),
            "chat".into(),
            tx,
            Arc::default(),
            &visible,
            resume,
        )
        .await;
    });
    let (_, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 1).await;
    assert_eq!(watches[0].params["claim"]["heldFloorMessageId"], "m1");
    assert!(chat.cut_history());
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 3).await;
    assert_eq!(reads.len(), 1, "the existing capacity retry reads once");
    assert_eq!(reads[0].params["claim"]["heldFloorMessageId"], "m102");
    for watch in watches {
        assert_eq!(
            watch.params["claim"]["heldFloorMessageId"], "m102",
            "the follower must claim from the raised floor"
        );
        assert_eq!(watch.params["claim"]["sinceMessageId"], "m401");
    }
}

#[tokio::test(start_paused = true)]
async fn a_rewrite_below_the_cut_reads_the_newest_page_without_publishing_the_rewrite() {
    let mut chat = alfonso_chat::transcript::through::chat(401);
    let rewrite = br#"{"claim":"diverged","resync":{"messages":[{"messageId":"m101","ordinal":101,"role":"assistant","timestamp":0,"parts":[]}]}}"#;
    let (tx, mut told) = mpsc::unbounded_channel();
    alfonso_chat::transcript::through::apply_claimed(
        chat.held_copy().unwrap(),
        &notice(rewrite).unwrap(),
        &tx,
    )
    .expect("the whole chat takes the rewrite");
    assert!(matches!(told.try_recv(), Ok(Update::Rewritten(_))));
    assert!(chat.cut_history());
    let (conn, mut calls) = connection(
        vec![Stream {
            notice: Some(rewrite),
            refusal: None,
            ..Stream::default()
        }],
        false,
    );
    let (_shown, visible) = watch::channel(true);
    let (tx, mut updates) = mpsc::unbounded_channel();
    let resume = chat.held_copy().cloned();
    tokio::spawn(async move {
        read_and_watch(
            conn,
            "broca".into(),
            "chat".into(),
            tx,
            Arc::default(),
            &visible,
            resume,
        )
        .await;
    });
    let (reads, _) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 2).await;
    assert_eq!(reads.len(), 2);
    assert_eq!(reads[0].params["claim"]["heldFloorMessageId"], "m102");
    assert!(
        reads[1].params.get("claim").is_none(),
        "recovery reads the newest page without the old claim"
    );
    while let Ok(update) = updates.try_recv() {
        if matches!(update, Update::Page(_)) {
            assert!(
                chat.messages
                    .iter()
                    .map(|row| row.ordinal)
                    .eq((102..=401).map(Some)),
                "the bad rewrite must not change any held row before the reread"
            );
            chat.apply_alone(update);
            assert_eq!(
                chat.messages
                    .iter()
                    .map(|row| row.ordinal)
                    .collect::<Vec<_>>(),
                [Some(1)]
            );
            assert_eq!(chat.older, None);
            return;
        }
        assert!(
            !matches!(update, Update::Rewritten(_)),
            "the rejected rewrite must never reach the transcript"
        );
        chat.apply_alone(update);
    }
    panic!("the newest page never reached the transcript");
}

#[tokio::test(start_paused = true)]
async fn kept_capacity_refusals_do_not_read_a_page_again() {
    let (conn, mut calls) = connection(refusals(), false);
    let (_shown, visible) = watch::channel(false);
    let (tx, _updates) = mpsc::unbounded_channel();
    transcript(conn, visible, tx);
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 6).await;
    assert_eq!(
        seconds(&reads),
        [0],
        "a kept chat must only read its first page"
    );
    assert!(reads[0].params.get("claim").is_none());
    assert_eq!(watches[0].params["claim"]["sinceMessageId"], "held");
    for watch in &watches[1..] {
        assert_eq!(watch.params["claim"], watches[0].params["claim"]);
    }
}

#[tokio::test(start_paused = true)]
async fn capacity_retry_waits_five_seconds_then_backs_off_to_a_minute() {
    let (conn, mut calls) = connection(refusals(), false);
    let (_shown, visible) = watch::channel(false);
    let (tx, _updates) = mpsc::unbounded_channel();
    transcript(conn, visible, tx);
    let (_, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 6).await;
    assert_eq!(
        seconds(&watches),
        RETRIES,
        "watch retries must start at five seconds and cap at a minute"
    );
}

#[tokio::test(start_paused = true)]
async fn shown_capacity_refusals_only_read_from_the_claim_and_at_least_thirty_seconds_apart() {
    let (conn, mut calls) = connection(refusals(), false);
    let (_shown, visible) = watch::channel(true);
    let (tx, mut updates) = mpsc::unbounded_channel();
    transcript(conn, visible, tx);
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 6).await;
    assert_eq!(seconds(&watches), RETRIES);
    assert_eq!(seconds(&reads), [0, 35, 75, 135]);
    assert!(reads[0].params.get("claim").is_none());
    for (read, reopened) in reads[1..].iter().zip(&watches[3..]) {
        assert_eq!(read.params["claim"]["heldVersion"], "v1");
        assert_eq!(read.params["claim"]["heldFloorMessageId"], "held");
        assert_eq!(reopened.params["claim"]["sinceMessageId"], "new");
    }
    assert_eq!(reads[1].params["claim"], watches[2].params["claim"]);
    assert_eq!(reads[2].params["claim"], watches[3].params["claim"]);
    assert_eq!(reads[3].params["claim"], watches[4].params["claim"]);
    assert!(
        std::iter::from_fn(|| updates.try_recv().ok()).any(|update| {
            matches!(update, Update::Turns(messages) if messages[0].message_id == "new")
        })
    );
}

#[tokio::test(start_paused = true)]
async fn a_kept_transcript_stops_claim_reads_when_its_last_holder_leaves() {
    let (conn, mut calls) = connection(refusals(), false);
    let (shown, visible) = watch::channel(false);
    let (tx, _updates) = mpsc::unbounded_channel();
    let key = ("broca".into(), "chat".into());
    let mut all = Transcripts::default();
    all.acquire(&key, false);
    let task = transcript(conn, visible.clone(), tx);
    all.begin_follow(&key, Reading::new(task, shown, None));
    assert!(*visible.borrow());
    let (reads, _) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 4).await;
    assert_eq!(seconds(&reads), [0, 35]);

    let at = all.release(&key).unwrap();
    all.hide_if_still_let_go(&key, at);
    assert!(!*visible.borrow());
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 2).await;
    assert_eq!(seconds(&watches), [75, 135]);
    assert!(
        reads.is_empty(),
        "a kept transcript still retries its watch but does not read"
    );
}

#[tokio::test(start_paused = true)]
async fn a_kept_empty_transcript_only_retries_its_empty_claim() {
    let (conn, mut calls) = connection(refusals(), true);
    let (_shown, visible) = watch::channel(false);
    let (tx, _updates) = mpsc::unbounded_channel();
    transcript(conn, visible, tx);
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 6).await;
    assert_eq!(seconds(&reads), [0]);
    assert!(reads[0].params.get("claim").is_none());
    assert_eq!(seconds(&watches), RETRIES);
    for watch in watches {
        assert_eq!(watch.params["claim"], json!({"heldVersion": "v1"}));
    }
}

#[tokio::test(start_paused = true)]
async fn a_shown_empty_transcript_reads_from_its_version_until_the_first_message() {
    let unchanged = empty_page_fixture(fixture_bytes!(
        "phone-reader-empty-claim-v1/02-empty-claim-unchanged.json"
    ));
    let first_message = empty_page_fixture(fixture_bytes!(
        "phone-reader-empty-claim-v1/04-empty-claim-first-message.json"
    ));
    let (conn, mut calls) = connection_with_empty_replies(
        refusals(),
        true,
        vec![unchanged.clone(), unchanged, first_message],
    );
    let (_shown, visible) = watch::channel(true);
    let (tx, mut updates) = mpsc::unbounded_channel();
    transcript(conn, visible, tx);

    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 6).await;
    assert_eq!(
        seconds(&reads),
        [0, 35, 75, 135],
        "a shown empty chat must read at the first retry due after thirty seconds"
    );
    assert!(reads[0].params.get("claim").is_none());
    let empty_claim = json!({"heldVersion": "v1"});
    for read in &reads[1..] {
        assert_eq!(read.params["claim"], empty_claim);
    }
    assert_eq!(seconds(&watches), RETRIES);
    for watch in &watches[..5] {
        assert_eq!(watch.params["claim"], empty_claim);
    }
    assert_eq!(
        watches[5].params["claim"],
        json!({
            "heldVersion": "v1", "heldFloorMessageId": "m0", "sinceMessageId": "m0",
        })
    );
    assert!(matches!(updates.try_recv(), Ok(Update::Page(page)) if page.messages.is_empty()));
    assert!(matches!(updates.try_recv(), Ok(Update::Held(None))));
    // A read the reader answers `unchanged` brings the session's facts
    // alone. These recorded answers name no running call, so each says that
    // none is known to run; the claim and what is held stay as they were.
    for _ in 0..2 {
        assert!(matches!(updates.try_recv(), Ok(Update::Running(None))));
    }
    assert!(
        matches!(updates.try_recv(), Ok(Update::Page(page)) if page.messages[0].message_id == "m0" && page.accepts.is_some())
    );
    assert!(matches!(updates.try_recv(), Ok(Update::Held(Some(held))) if held.newest == "m0"));
}

fn empty_page_fixture(bytes: &[u8]) -> Value {
    let body: Value = serde_json::from_slice(bytes).unwrap();
    let mut result = body["result"].clone();
    result["version"] = json!("v1");
    result
}

#[tokio::test(start_paused = true)]
async fn an_unusable_empty_claim_reply_falls_back_to_the_newest_page() {
    let (conn, mut calls) = connection_with_empty_replies(
        refusals(),
        true,
        vec![json!({"claim": "cursor_expired", "version": "v1"})],
    );
    let (_shown, visible) = watch::channel(true);
    let (tx, _updates) = mpsc::unbounded_channel();
    transcript(conn, visible, tx);
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 4).await;
    assert_eq!(seconds(&reads), [0, 35, 35]);
    assert_eq!(reads[1].params["claim"], json!({"heldVersion": "v1"}));
    assert!(reads[2].params.get("claim").is_none());
    assert_eq!(watches[3].params["claim"], json!({"heldVersion": "v1"}));
}

#[tokio::test(start_paused = true)]
async fn a_delivered_transcript_notice_resets_capacity_backoff_to_five_seconds() {
    let mut streams = refusals();
    streams[2].notice = Some(br#"{"queuedSends":[]}"#);
    let (conn, mut calls) = connection(streams, false);
    let (_shown, visible) = watch::channel(false);
    let (tx, mut updates) = mpsc::unbounded_channel();
    transcript(conn, visible, tx);
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 5).await;
    assert_eq!(seconds(&reads), [0]);
    assert_eq!(seconds(&watches), [0, 5, 15, 20, 30]);
    assert!(std::iter::from_fn(|| updates.try_recv().ok()).any(|u| matches!(u, Update::Queued(_))));
}

#[tokio::test(start_paused = true)]
async fn other_refusals_and_clean_ends_still_read_the_newest_page_each_time() {
    let unrelated = Stream {
        notice: None,
        refusal: Some(("reader_unavailable", "watch_capacity")),
        ..Stream::default()
    };
    for stream in [unrelated, Stream::default()] {
        let (conn, mut calls) = connection(vec![stream; 2], false);
        let (_shown, visible) = watch::channel(true);
        let (tx, _updates) = mpsc::unbounded_channel();
        transcript(conn, visible, tx);
        let (reads, watches) = through_watches(&mut calls, Op::OccipitalTranscriptWatch, 3).await;
        assert_eq!(seconds(&watches), [0, 1, 3]);
        assert_eq!(seconds(&reads), [0, 1, 3]);
        assert!(reads.iter().all(|read| read.params.get("claim").is_none()));
    }
}

#[tokio::test(start_paused = true)]
async fn display_and_notices_retry_capacity_without_reads() {
    for op in [Op::OccipitalDisplayWatch, Op::OccipitalNoticesWatch] {
        let (conn, mut calls) = connection(refusals(), false);
        let (tx, _updates) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            match op {
                Op::OccipitalDisplayWatch => {
                    watch_display(conn, "broca".into(), "chat".into(), tx, Arc::default()).await
                }
                _ => watch_notices(conn, ("broca".into(), "chat".into()), tx).await,
            }
        });
        let (reads, watches) = through_watches(&mut calls, op, 6).await;
        assert_eq!(seconds(&watches), RETRIES, "{}", op.name());
        assert!(reads.is_empty(), "{}", op.name());
    }
}

#[tokio::test(start_paused = true)]
async fn empty_opening_notices_do_not_spend_the_paired_watch_budget() {
    let opening = Stream {
        notice: Some(br#"{"callKeys":[]}"#),
        ..Stream::default()
    };
    let (conn, mut calls) = connection(vec![opening; 8], false);
    let (tx, mut updates) = mpsc::unbounded_channel();
    tokio::spawn(watch_notices(conn, ("broca".into(), "chat".into()), tx));
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalNoticesWatch, 8).await;
    assert_eq!(seconds(&watches), [0, 1, 3, 7, 15, 31, 63, 123]);
    assert!(reads.is_empty());
    for _ in 0..7 {
        assert!(matches!(updates.try_recv(), Ok(Update::NoticesListening)));
    }
}

#[tokio::test(start_paused = true)]
async fn real_notices_or_a_stable_watch_restore_the_short_reconnect_pause() {
    let opening = Stream {
        notice: Some(br#"{"callKeys":[]}"#),
        ..Stream::default()
    };
    let mut streams = vec![opening; 6];
    streams[1].following = Some(br#"{"callKeys":[]}"#);
    streams[2].following = Some(br#"{"callKeys":["new-call"]}"#);
    streams[5].duration = Duration::from_secs(10);
    let (conn, mut calls) = connection(streams, false);
    let (tx, mut updates) = mpsc::unbounded_channel();
    tokio::spawn(watch_notices(conn, ("broca".into(), "chat".into()), tx));
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalNoticesWatch, 7).await;
    assert_eq!(seconds(&watches), [0, 1, 3, 4, 6, 10, 21]);
    assert!(reads.is_empty());
    assert!(
        std::iter::from_fn(|| updates.try_recv().ok())
            .any(|u| matches!(u, Update::NoticesNamed(keys) if keys == ["new-call"]))
    );
}

#[tokio::test(start_paused = true)]
async fn paired_subscription_refusals_use_the_capacity_schedule() {
    let limited = Stream {
        notice: None,
        refusal: Some(("fed_subscription_limit", "")),
        ..Stream::default()
    };
    let (conn, mut calls) = connection(vec![limited; 6], false);
    let (tx, _updates) = mpsc::unbounded_channel();
    tokio::spawn(watch_notices(conn, ("broca".into(), "chat".into()), tx));
    let (reads, watches) = through_watches(&mut calls, Op::OccipitalNoticesWatch, 6).await;
    assert_eq!(seconds(&watches), RETRIES);
    assert!(reads.is_empty());
}

/// A feed can be perfectly healthy after an event we cannot use. In that
/// case it is the reader that must close it, not the computer sending it.
async fn reopens_after(op: Op, notice: &'static [u8]) {
    let stream = Stream {
        notice: Some(notice),
        refusal: None,
        stay_open: true,
        ..Stream::default()
    };
    let (conn, mut calls) = connection(vec![stream], false);
    let (tx, _updates) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        match op {
            Op::OccipitalDisplayWatch => {
                watch_display(conn, "broca".into(), "chat".into(), tx, Arc::default()).await
            }
            Op::OccipitalNoticesWatch => {
                watch_notices(conn, ("broca".into(), "chat".into()), tx).await
            }
            _ => unreachable!(),
        }
    });
    let (reads, watches) = through_watches(&mut calls, op, 2).await;
    assert!(reads.is_empty());
    assert_eq!(seconds(&watches), [0, 1]);
    assert!(watches[1].params.get("sinceSeq").is_none());
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn display_reopens_after_a_missing_frame_even_if_the_old_watch_stays_open() {
    reopens_after(Op::OccipitalDisplayWatch, br#"{"seq":3,"frames":[{"seq":1,"frame":{"kind":"display_gap"}},{"seq":3,"frame":{"kind":"display_end"}}]}"#).await;
}

#[tokio::test(start_paused = true)]
async fn display_reopens_after_an_unnumbered_expiry_even_if_the_old_watch_stays_open() {
    reopens_after(Op::OccipitalDisplayWatch, br#"{"windowExpired":true}"#).await;
}

/// A fresh subscription could receive the same oversized baseline again.
/// The Chat Views service skips that baseline and sends later frames on the same watch.
#[tokio::test(start_paused = true)]
async fn an_oversized_baseline_does_not_open_another_watch() {
    let stream = Stream {
        notice: Some(br#"{"seq":10,"windowExpired":{"oldestSeq":10}}"#),
        refusal: None,
        stay_open: true,
        ..Stream::default()
    };
    let (conn, mut calls) = connection(vec![stream], false);
    let (tx, mut updates) = mpsc::unbounded_channel();
    let task = tokio::spawn(watch_display(
        conn,
        "broca".into(),
        "chat".into(),
        tx,
        Arc::default(),
    ));
    let (_, watches) = through_watches(&mut calls, Op::OccipitalDisplayWatch, 1).await;
    assert_eq!(seconds(&watches), [0]);
    let delivered = tokio::time::timeout(Duration::from_secs(2), updates.recv())
        .await
        .unwrap();
    assert!(matches!(delivered, Some(Update::Display(_))));
    assert!(
        tokio::time::timeout(Duration::from_secs(65), calls.recv())
            .await
            .is_err(),
        "opened the same oversized baseline again"
    );
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn display_reopens_after_an_unreadable_notice_even_if_the_old_watch_stays_open() {
    reopens_after(Op::OccipitalDisplayWatch, b"{").await;
}

#[tokio::test(start_paused = true)]
async fn notices_reopen_after_an_unreadable_notice_even_if_the_old_watch_stays_open() {
    reopens_after(Op::OccipitalNoticesWatch, b"{").await;
}
