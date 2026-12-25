use super::alone::read_and_watch;
use super::*;
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::{sync::watch, task::AbortHandle, time::Instant};

const NEWEST: &[u8] = fixture_bytes!("phone-reader-claim-retry-v2/01-newest-page.json");
const UNSTABLE: &[u8] = fixture_bytes!("phone-reader-claim-retry-v2/02-claim-unstable.json");
const MATCHED: &[u8] = fixture_bytes!("phone-reader-claim-retry-v2/03-claim-retried.json");
const REFUSED: &[u8] = fixture_bytes!("phone-reader-claim-retry-v2/04-claim-refused.json");
const RETRIED_REQUEST: &[u8] =
    fixture_bytes!("phone-reader-claim-retry-v2/03-claim-retried.request.json");
const EMPTY: &[u8] = fixture_bytes!("phone-reader-empty-claim-v1/01-empty-page.json");
const EMPTY_WATCH_MATCH: &[u8] =
    fixture_bytes!("phone-reader-empty-claim-v1/03-empty-claim-watch-first-message.json");
const EMPTY_READ_MATCH: &[u8] =
    fixture_bytes!("phone-reader-empty-claim-v1/04-empty-claim-first-message.json");

#[derive(Clone, Copy)]
enum Reply {
    Body(&'static [u8]),
    Frame(&'static str),
}

impl Reply {
    fn bytes(self) -> Result<Vec<u8>, PairedError> {
        match self {
            Self::Body(bytes) => Ok(bytes.to_vec()),
            Self::Frame(code) => Err(PairedError::Refused {
                code: code.into(),
                message: "the chat changed while the reader checked it".into(),
                detail: None,
            }),
        }
    }
}

struct Stream(Option<Reply>);

impl PairedStream for Stream {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async move {
            match self.0.take() {
                Some(reply) => reply.bytes().map(Some),
                None => std::future::pending().await,
            }
        })
    }
}

#[derive(Debug)]
struct Request {
    elapsed: Duration,
    method: String,
    bytes: Vec<u8>,
}

struct Link {
    start: Instant,
    requests: mpsc::UnboundedSender<Request>,
    reads: Mutex<VecDeque<Reply>>,
    watches: Mutex<VecDeque<Reply>>,
    first_page: Mutex<Option<&'static [u8]>>,
    newest: &'static [u8],
}

impl Link {
    fn record(&self, method: &str, bytes: Vec<u8>) {
        self.requests
            .send(Request {
                elapsed: self.start.elapsed(),
                method: method.into(),
                bytes,
            })
            .unwrap();
    }
}

impl PairedLink for Link {
    fn call(
        &self,
        _: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let request: Value = serde_json::from_slice(&body).unwrap();
        self.record(request["method"].as_str().unwrap(), body);
        let reply = if request["params"].get("claim").is_some() {
            self.reads
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Reply::Body(UNSTABLE))
        } else {
            Reply::Body(
                self.first_page
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap_or(self.newest),
            )
        };
        Box::pin(async move { reply.bytes() })
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.record(method, params);
        let first = self.watches.lock().unwrap().pop_front();
        Box::pin(async move { Ok(Box::new(Stream(first)) as Box<dyn PairedStream>) })
    }
}

struct Follow {
    shown: watch::Sender<bool>,
    requests: mpsc::UnboundedReceiver<Request>,
    updates: mpsc::UnboundedReceiver<Update>,
    task: AbortHandle,
}

impl Drop for Follow {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Follow {
    fn start(
        resume: Option<Held>,
        reads: Vec<Reply>,
        watches: Vec<Reply>,
        newest: &'static [u8],
    ) -> Self {
        Self::pages(resume, reads, watches, newest, newest)
    }

    fn pages(
        resume: Option<Held>,
        reads: Vec<Reply>,
        watches: Vec<Reply>,
        first: &'static [u8],
        newest: &'static [u8],
    ) -> Self {
        let (send_requests, requests) = mpsc::unbounded_channel();
        let (tx, updates) = mpsc::unbounded_channel();
        let (shown, visible) = watch::channel(true);
        let conn = Conn::Paired {
            fingerprint: "workshop".into(),
            name: None,
            link: Arc::new(Link {
                start: Instant::now(),
                requests: send_requests,
                reads: Mutex::new(reads.into()),
                watches: Mutex::new(watches.into()),
                first_page: Mutex::new(Some(first)),
                newest,
            }),
        };
        let task = tokio::spawn(async move {
            read_and_watch(
                conn,
                "broca".into(),
                "alfonso:s1".into(),
                tx,
                Arc::default(),
                &visible,
                resume,
            )
            .await;
        })
        .abort_handle();
        Self {
            shown,
            requests,
            updates,
            task,
        }
    }

    fn resume(reads: Vec<Reply>) -> Self {
        Self::start(
            Held::from_page(&page(NEWEST).unwrap()),
            reads,
            vec![],
            NEWEST,
        )
    }

    async fn next(&mut self) -> Request {
        tokio::time::timeout(Duration::from_secs(30), self.requests.recv())
            .await
            .expect("the next transcript request must arrive before the test deadline")
            .expect("the transcript must keep following")
    }

    fn take_updates(&mut self) -> Vec<Update> {
        std::iter::from_fn(|| self.updates.try_recv().ok()).collect()
    }
}

fn assert_newest(request: &Request) {
    assert_eq!(request.method, Op::OccipitalTranscriptPage.name());
    let body: Value = serde_json::from_slice(&request.bytes).unwrap();
    assert!(
        body["params"].get("claim").is_none(),
        "the fallback must ask for a fresh newest page, not send another claim"
    );
}

#[tokio::test(start_paused = true)]
async fn unstable_resume_retries_the_exact_held_claim() {
    let mut follow = Follow::resume(vec![Reply::Body(UNSTABLE), Reply::Body(MATCHED)]);
    let first = follow.next().await;
    let retried = follow.next().await;
    assert_eq!(
        retried.bytes, first.bytes,
        "the next request must repeat the exact held claim, not read a new page"
    );
    assert_eq!(retried.elapsed, Duration::from_millis(250));

    let actual: Value = serde_json::from_slice(&retried.bytes).unwrap();
    let mut expected: Value = serde_json::from_slice(RETRIED_REQUEST).unwrap();
    // This recording predates the running call, which every newest page
    // read now asks for as well (`phone-reader-running-v1`).
    expected["params"]["acceptRunning"] = true.into();
    // The recording predates the ordered feed, which a claim's page read
    // now asks for too (`phone-reader-ordered-v6`).
    if ordered_feed() {
        expected["params"]["acceptOrderedFrames"] = true.into();
    }
    expected["params"]["acceptTurnEnds"] = true.into();
    expected["params"]["acceptTurnSaid"] = true.into();
    let held = page(NEWEST).unwrap();
    assert_eq!(
        actual["params"]["claim"]["heldFloorMessageId"],
        held.messages.first().unwrap().message_id
    );
    assert_eq!(
        actual["params"]["claim"]["sinceMessageId"],
        held.messages.last().unwrap().message_id
    );
    assert_eq!(actual, expected);

    assert_eq!(
        follow.next().await.method,
        Op::OccipitalTranscriptWatch.name()
    );
    let updates = follow.take_updates();
    assert!(
        updates.iter().any(
            |update| matches!(update, Update::Held(Some(next)) if next.copy == held.held_copy)
        )
    );
    assert!(
        !updates
            .iter()
            .any(|update| matches!(update, Update::Page(_) | Update::Replaced(..)))
    );
}

#[tokio::test(start_paused = true)]
async fn terminal_resume_refusal_reads_the_newest_page_once_without_waiting() {
    let mut follow = Follow::resume(vec![Reply::Body(REFUSED)]);
    let claim = follow.next().await;
    let newest = follow.next().await;
    assert_newest(&newest);
    assert_eq!(newest.elapsed, claim.elapsed);
    assert_eq!(
        follow.next().await.method,
        Op::OccipitalTranscriptWatch.name()
    );
    assert_eq!(
        follow
            .take_updates()
            .iter()
            .filter(|u| matches!(u, Update::Page(_)))
            .count(),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn unstable_resume_falls_back_after_three_retries() {
    let mut follow = Follow::resume(vec![Reply::Body(UNSTABLE); 4]);
    let first = follow.next().await;
    for after_ms in [250, 1_250, 3_250] {
        let retried = follow.next().await;
        assert_eq!(retried.bytes, first.bytes);
        assert_eq!(retried.elapsed, Duration::from_millis(after_ms));
    }
    let newest = follow.next().await;
    assert_newest(&newest);
    assert_eq!(newest.elapsed, Duration::from_millis(3_250));
    assert_eq!(
        follow.next().await.method,
        Op::OccipitalTranscriptWatch.name()
    );
}

#[tokio::test(start_paused = true)]
async fn unstable_resume_error_frame_retries_like_an_error_body() {
    let mut follow = Follow::resume(vec![
        Reply::Frame("observation_unstable"),
        Reply::Body(MATCHED),
    ]);
    let first = follow.next().await;
    let retried = follow.next().await;
    assert_eq!(retried.bytes, first.bytes);
    assert_eq!(retried.elapsed, Duration::from_millis(250));
    assert_eq!(
        follow.next().await.method,
        Op::OccipitalTranscriptWatch.name()
    );
}

#[tokio::test(start_paused = true)]
async fn hidden_during_retry_parks_until_shown_then_starts_a_fresh_claim() {
    let mut replies = vec![Reply::Body(UNSTABLE); 5];
    replies.push(Reply::Body(MATCHED));
    let mut follow = Follow::resume(replies);
    let first = follow.next().await;
    assert_eq!(follow.next().await.bytes, first.bytes);
    follow.shown.send_replace(false);
    tokio::time::advance(Duration::from_secs(10)).await;
    tokio::task::yield_now().await;
    assert!(
        follow.requests.try_recv().is_err(),
        "a hidden chat must not retry or fall back while no one shows it"
    );
    follow.shown.send_replace(true);
    let resumed = follow.next().await;
    assert_eq!(
        resumed.bytes, first.bytes,
        "reopening a kept chat starts with its held claim, not a newest-page read"
    );
    for after_ms in [250, 1_250, 3_250] {
        let retry = follow.next().await;
        assert_eq!(retry.bytes, first.bytes);
        assert_eq!(
            retry.elapsed - resumed.elapsed,
            Duration::from_millis(after_ms)
        );
    }
    assert_eq!(
        follow.next().await.method,
        Op::OccipitalTranscriptWatch.name()
    );
}

#[tokio::test(start_paused = true)]
async fn watch_retries_the_same_claim_after_a_first_answer_error_or_error_frame() {
    let mut follow = Follow::start(
        None,
        vec![],
        vec![
            Reply::Body(UNSTABLE),
            Reply::Frame("observation_unstable"),
            Reply::Body(MATCHED),
        ],
        NEWEST,
    );
    assert_newest(&follow.next().await);
    let watch = follow.next().await;
    assert_eq!(watch.method, Op::OccipitalTranscriptWatch.name());
    for after_ms in [250, 1_250] {
        let retried = follow.next().await;
        assert_eq!(retried.method, watch.method);
        assert_eq!(retried.bytes, watch.bytes);
        assert_eq!(retried.elapsed, Duration::from_millis(after_ms));
    }
    assert!(
        follow
            .take_updates()
            .iter()
            .any(|u| matches!(u, Update::Run(run) if run.run_id == "r1" && run.state == "active")),
        "the accepted verdict publishes the run even when there are no new turns"
    );
    assert!(follow.requests.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn intake_finishes_without_sending_or_claiming_a_partial_page() {
    let done = fixture_bytes!("phone-reader-history-intake-v1/03-newest-page-intake-done.json");
    let partial =
        fixture_bytes!("phone-reader-history-intake-v1/02-newest-page-intake-running.json");
    for (first, watches) in [
        (
            br#"{"result":{"messages":[],"version":"v","historyIntake":"running"}}"#.as_slice(),
            0,
        ),
        (
            br#"{"result":{"messages":[],"historyIntake":"running"}}"#.as_slice(),
            0,
        ),
        (partial.as_slice(), 3),
    ] {
        let mut follow = Follow::pages(
            None,
            vec![],
            vec![Reply::Frame("watch_capacity"); watches],
            first,
            done,
        );
        assert_newest(&follow.next().await);
        for _ in 0..watches {
            assert_eq!(
                follow.next().await.method,
                Op::OccipitalTranscriptWatch.name()
            );
        }
        let fresh = follow.next().await;
        assert_newest(&fresh);
        assert!(!fresh.elapsed.is_zero(), "must not spin");
        assert_eq!(
            follow.next().await.method,
            Op::OccipitalTranscriptWatch.name()
        );
        let pages: Vec<_> = follow
            .take_updates()
            .into_iter()
            .filter_map(|u| match u {
                Update::Page(p) => Some((p.history_intake, p.messages.len())),
                _ => None,
            })
            .collect();
        assert_eq!(
            pages,
            [(true, if watches == 0 { 0 } else { 2 }), (false, 4)]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn empty_watch_retries_a_bare_error_notice_from_the_same_version() {
    let bare_error = br#"{"error":{"code":"observation_unstable","message":"the chat changed","terminal":false}}"#;
    let mut follow = Follow::start(
        None,
        vec![],
        vec![Reply::Body(bare_error), Reply::Body(EMPTY_WATCH_MATCH)],
        EMPTY,
    );
    assert_newest(&follow.next().await);
    let watch = follow.next().await;
    let version = page(EMPTY).unwrap().version.unwrap();
    let actual: Value = serde_json::from_slice(&watch.bytes).unwrap();
    assert_eq!(
        actual,
        without_ordered(serde_json::json!({
            "harness": "broca", "session": "alfonso:s1", "claim": {"heldVersion": version},
            "acceptOrderedFrames": true, "acceptRunning": true, "acceptHeldCopy": true,
            "acceptTurnEnds": true, "acceptTurnSaid": true,
        }))
    );
    let retry = follow.next().await;
    assert_eq!(retry.method, Op::OccipitalTranscriptWatch.name());
    assert_eq!(retry.bytes, watch.bytes);
    assert_eq!(retry.elapsed, Duration::from_millis(250));
    let following = follow.next().await;
    assert_eq!(following.method, Op::OccipitalTranscriptWatch.name());
    let params: Value = serde_json::from_slice(&following.bytes).unwrap();
    assert_eq!(params["claim"]["sinceMessageId"], "m0");
}

#[tokio::test(start_paused = true)]
async fn empty_claim_page_retries_after_watch_capacity_is_reached() {
    let mut follow = Follow::start(
        None,
        vec![Reply::Body(UNSTABLE), Reply::Body(EMPTY_READ_MATCH)],
        vec![Reply::Frame("watch_capacity"); 3],
        EMPTY,
    );
    assert_newest(&follow.next().await);
    for _ in 0..3 {
        assert_eq!(
            follow.next().await.method,
            Op::OccipitalTranscriptWatch.name()
        );
    }
    let read = follow.next().await;
    assert_eq!(read.method, Op::OccipitalTranscriptPage.name());
    let version = page(EMPTY).unwrap().version.unwrap();
    let actual: Value = serde_json::from_slice(&read.bytes).unwrap();
    assert_eq!(
        actual["params"],
        without_ordered(serde_json::json!({
            "harness": "broca", "session": "alfonso:s1", "claim": {"heldVersion": version},
            "limit": PAGE, "acceptOrderedFrames": true, "acceptRunning": true,
            "acceptHeldCopy": true, "acceptTurnEnds": true, "acceptTurnSaid": true,
        }))
    );
    let retry = follow.next().await;
    assert_eq!(retry.bytes, read.bytes);
    assert_eq!(retry.elapsed - read.elapsed, Duration::from_millis(250));
    let following = follow.next().await;
    assert_eq!(following.method, Op::OccipitalTranscriptWatch.name());
    let params: Value = serde_json::from_slice(&following.bytes).unwrap();
    assert_eq!(params["claim"]["sinceMessageId"], "m0");
}

/// Chat Views' newer answers (`phone-reader-claim-retry-v3`): a claim on a
/// busy chat is answered at once, and only a history rewritten during the
/// read says "try again", as an error frame.
mod newer_answers {
    use super::*;

    const NEWEST: &[u8] = fixture_bytes!("phone-reader-claim-retry-v3/01-newest-page.json");
    const BUSY: &[u8] = fixture_bytes!("phone-reader-claim-retry-v3/02-claim-busy.json");
    const UNSTABLE: &[u8] = fixture_bytes!("phone-reader-claim-retry-v3/03-claim-unstable.json");
    const EXPIRED: &[u8] = fixture_bytes!("phone-reader-claim-retry-v3/04-claim-retried.json");
    const REFUSED: &[u8] = fixture_bytes!("phone-reader-claim-retry-v3/05-claim-refused.json");

    fn resume(reads: Vec<Reply>) -> Follow {
        Follow::start(
            Held::from_page(&page(NEWEST).unwrap()),
            reads,
            vec![],
            NEWEST,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn a_busy_chat_confirms_the_held_page_without_another_read() {
        let mut follow = resume(vec![Reply::Body(BUSY)]);
        let claim = follow.next().await;
        assert_eq!(claim.method, Op::OccipitalTranscriptPage.name());
        let watch = follow.next().await;
        assert_eq!(watch.method, Op::OccipitalTranscriptWatch.name());
        assert_eq!(watch.elapsed, Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn a_rewritten_history_is_asked_again_and_its_page_replaces_the_held_one() {
        let frame: Value = serde_json::from_slice(UNSTABLE).unwrap();
        assert_eq!(frame["code"], "observation_unstable");
        let mut follow = resume(vec![
            Reply::Frame("observation_unstable"),
            Reply::Body(EXPIRED),
        ]);
        let first = follow.next().await;
        let retried = follow.next().await;
        assert_eq!(retried.bytes, first.bytes);
        assert_eq!(retried.elapsed, Duration::from_millis(250));
        let watch = follow.next().await;
        assert_eq!(watch.method, Op::OccipitalTranscriptWatch.name());

        let ClaimReply::Verdict(expired) = claim_answer(EXPIRED).unwrap() else {
            panic!("the history has another version, which is a verdict");
        };
        assert_eq!(expired.outcome, Outcome::CursorExpired);
        let rows = expired.resync.unwrap();
        assert!(!rows.is_empty());
        let params: Value = serde_json::from_slice(&watch.bytes).unwrap();
        assert_eq!(
            params["claim"]["heldVersion"],
            serde_json::json!(expired.version),
            "the watch claims the page that replaced the held one"
        );
    }

    #[test]
    fn a_claim_that_can_never_be_checked_is_refused_for_good() {
        let ClaimReply::Refused(error) = claim_answer(REFUSED).unwrap() else {
            panic!("a claim with no message is no verdict");
        };
        assert_eq!(error.code, "invalid_claim");
        assert!(error.terminal);
    }
}

/// `params` as the app sends them: without the ordered feed's flag while
/// [`crate::wire::transcript::ordered_feed`] is off.
fn without_ordered(mut params: Value) -> Value {
    if !ordered_feed() {
        params
            .as_object_mut()
            .unwrap()
            .remove("acceptOrderedFrames");
    }
    params
}
