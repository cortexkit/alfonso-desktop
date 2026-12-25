//! The running call Chat Views names, through this app's transcript reader:
//! the reads that ask for it, the answers that carry it, and how a
//! transcript holds it. The answers are Occipital's recorded
//! `phone-reader-running-v1` and `-v2` sets, byte for byte.

use super::alone::read_and_watch;
use super::*;
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
use alfonso_chat::transcript::through::take_notice;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

macro_rules! v1 {
    ($file:literal) => {
        &include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-running-v1/",
            $file
        ))[..]
    };
}

macro_rules! v2 {
    ($file:literal) => {
        &include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-running-v2/",
            $file
        ))[..]
    };
}

const BASH_KEY: &str = "82c9029684600d3b96c5b2f17583d10b:14";
const BASH_PIN: &str =
    "tp2:bash:fece043c76d6486032df9f269966407e71193edcbcfd98012d037f2aee526eb4:2";
const READ_KEY: &str = "82c9029684600d3b96c5b2f17583d10b:15";
const SIMPLE_VERSION: &str = "history:1:incarnation:04b5538f05a483166012d9d5bd71eea4:simple:3";

fn bash() -> Running {
    Running {
        call_key: BASH_KEY.into(),
        tool: "bash".into(),
        pin: Some(BASH_PIN.into()),
        started_at_ms: Some(1_796_901_958_469),
    }
}

/// The `read` call the v2 set starts while `bash` runs: a key and a tool,
/// no pin.
fn read() -> Running {
    Running {
        call_key: READ_KEY.into(),
        tool: "read".into(),
        pin: None,
        started_at_ms: Some(1_796_901_958_472),
    }
}

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// `ours` asks what the recorded request asks, by method and every member,
/// but for the page size, which this app chooses itself, the members in
/// `left_out`, and the members in `added`, which this app asks for besides.
fn asks_as_recorded(op: Op, ours: &Value, recorded: &[u8], left_out: &[&str], added: &[&str]) {
    let recorded: Value = serde_json::from_slice(recorded).unwrap();
    assert_eq!(recorded["method"], op.name());
    let mut want = recorded["params"].as_object().unwrap().clone();
    // Full-history requests opt into ordering and the reader's turn facts.
    if ours.get("view").is_none() {
        if crate::wire::transcript::ordered_feed() {
            want.insert("acceptOrderedFrames".into(), true.into());
        }
        want.insert("acceptTurnEnds".into(), true.into());
        want.insert("acceptTurnSaid".into(), true.into());
    }
    let mut have = ours.as_object().unwrap().clone();
    for name in std::iter::once(&"limit").chain(left_out) {
        want.remove(*name);
        have.remove(*name);
    }
    for name in added {
        assert!(have.remove(*name).is_some(), "this app asks for {name} too");
    }
    assert_eq!(Value::Object(have), Value::Object(want));
}

#[test]
fn the_newest_page_and_every_watch_ask_for_the_running_call_as_recorded() {
    let (harness, session) = key();
    let page_op = Op::OccipitalTranscriptPage;
    let watch_op = Op::OccipitalTranscriptWatch;
    // The newest page, with no claim.
    let newest = claim_page_params(&harness, &session, None, ACCEPT_HELD_COPY);
    assert_eq!(newest["limit"], PAGE);
    asks_as_recorded(
        page_op,
        &newest,
        v1!("01-page-before-the-turn.request.json"),
        &[],
        &["acceptHeldCopy"],
    );
    asks_as_recorded(
        page_op,
        &newest,
        v1!("03-page-call-running.request.json"),
        &[],
        &["acceptHeldCopy"],
    );
    // The watch from what that page holds, the same request in 02 and 06.
    let held = Held::from_page(&page(v1!("01-page-before-the-turn.json")).unwrap()).unwrap();
    let watch = claim_watch_params(&harness, &session, &held, ACCEPT_HELD_COPY);
    for recorded in [
        v1!("02-watch-call-started.request.json"),
        v1!("06-watch-run-ended.request.json"),
    ] {
        asks_as_recorded(
            watch_op,
            &watch,
            recorded,
            &[],
            &["acceptHeldCopy", "acceptQueuedSends"],
        );
    }
    // A newest page read on from that claim asks too.
    let resumed = claim_page_params(&harness, &session, Some(&held), ACCEPT_HELD_COPY);
    assert_eq!(resumed["acceptRunning"], true);
    assert_eq!(resumed["claim"], held.claim());
    // An empty page is watched from its version alone, as the recorded
    // Simple watches are. This app opens no watch of the Simple view: the
    // full view's empty page makes the same claim on the one watch it has.
    let empty = page(v2!("01-simple-page-before-the-turn.json")).unwrap();
    assert!(empty.messages.is_empty());
    let version = empty.version.clone().unwrap();
    assert_eq!(version, SIMPLE_VERSION);
    let empty_watch = empty_watch_params(&harness, &session, &version, None, ACCEPT_HELD_COPY);
    for recorded in [
        v2!("02-simple-watch-bash-running.request.json"),
        v2!("03-simple-watch-newer-call-without-pin.request.json"),
        v2!("06-simple-watch-older-call-again.request.json"),
        v2!("07-simple-watch-run-ended.request.json"),
    ] {
        asks_as_recorded(
            watch_op,
            &empty_watch,
            recorded,
            &["view"],
            &["acceptHeldCopy"],
        );
    }
    // The Simple view's newest page asks, as recorded, and its older pages
    // don't.
    let newest_simple = SimpleRequest {
        before: None,
        generation: 0,
        history_cut: 0,
        simple_cut: 0,
    };
    let simple = simple_params(&key(), &newest_simple);
    for recorded in [
        v2!("01-simple-page-before-the-turn.request.json"),
        v2!("04-simple-page-two-running.request.json"),
    ] {
        asks_as_recorded(page_op, &simple, recorded, &[], &[]);
    }
    let older_simple = SimpleRequest {
        before: Some(Before::Ordinal(40)),
        ..newest_simple
    };
    assert!(
        simple_params(&key(), &older_simple)
            .get("acceptRunning")
            .is_none()
    );
    // An exact read and the session's details never ask: Chat Views would
    // add the call to the details only for a read that asked, as recorded.
    assert!(exact_params(&key(), 3).get("acceptRunning").is_none());
    assert!(
        attachment_details_params(&key())
            .get("acceptRunning")
            .is_none()
    );
    let details: Value =
        serde_json::from_slice(v1!("05-details-call-running.request.json")).unwrap();
    assert_eq!(details["params"]["acceptRunning"], true);
}

#[test]
fn only_the_follows_own_answers_change_the_running_call() {
    let mut all = Transcripts::default();
    all.apply_test(
        &key(),
        Update::Page(page(v1!("03-page-call-running.json")).unwrap()),
    );
    let revision = all.of(&key()).unwrap().revision();
    // Every answer repeats it; the same call again is no change.
    all.apply_test(&key(), Update::Running(Some(bash())));
    assert_eq!(all.of(&key()).unwrap().revision(), revision);
    // An older page, the list of queued sends and an answer without the
    // session's facts never carry it, so they leave it as it is.
    let mut older = page(v2!("04-simple-page-two-running.json")).unwrap();
    older.before = None;
    all.apply_test(&key(), Update::Older(older.clone()));
    all.apply_test(&key(), Update::SimpleOlder(older));
    all.apply_test(&key(), Update::Queued(Vec::new()));
    assert_eq!(all.of(&key()).unwrap().running, Some(bash()));
    let queued = br#"{"queuedSends":[]}"#;
    let mut held = Held::from_page(&page(v1!("03-page-call-running.json")).unwrap()).unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut intake = false;
    assert_eq!(
        take_notice(&mut held, &mut intake, "alfonso:head", queued, &tx),
        Watch::Queued
    );
    assert!(matches!(rx.try_recv(), Ok(Update::Queued(_))));
    assert!(rx.try_recv().is_err());
    // An `unchanged` answer is never taken for a list of queued sends, even
    // when it carries one.
    let mut unchanged: Value =
        serde_json::from_slice(v2!("02-simple-watch-bash-running.json")).unwrap();
    unchanged["queuedSends"] = json!([]);
    assert!(queued_notice(&serde_json::to_vec(&unchanged).unwrap()).is_none());
    // Once the follow stops, nothing keeps it up to date, so it is let go.
    let at = all.release(&key()).unwrap();
    all.stop_if_still_let_go(&key(), at);
    assert_eq!(all.of(&key()).unwrap().running, None);
}

#[test]
fn the_simple_views_newest_page_names_the_call_only_until_the_full_page() {
    let newest = || SimpleRequest {
        before: None,
        generation: 0,
        history_cut: 0,
        simple_cut: 0,
    };
    let mut all = Transcripts::default();
    all.acquire(&key(), true);
    all.apply_simple(
        &key(),
        &newest(),
        Ok(page(v2!("04-simple-page-two-running.json")).unwrap()),
    );
    assert_eq!(all.of(&key()).unwrap().running, Some(read()));
    // The full follow's newest page then says, in order with its watch.
    all.apply_test(
        &key(),
        Update::Page(page(v1!("03-page-call-running.json")).unwrap()),
    );
    assert_eq!(all.of(&key()).unwrap().running, Some(bash()));
    all.apply_test(&key(), Update::Running(None));
    // A Simple newest page read beside the follow can't undo its answers.
    let mut all_after = all;
    let asked = SimpleRequest {
        generation: all_after.of(&key()).unwrap().generation,
        ..newest()
    };
    all_after.apply_simple(
        &key(),
        &asked,
        Ok(page(v2!("04-simple-page-two-running.json")).unwrap()),
    );
    assert_eq!(all_after.of(&key()).unwrap().running, None);
}

/// A computer that answers every page read with `page`, opens the first
/// transcript watch with `notices`, then keeps every watch open with
/// nothing more, and notes each request.
struct Recorded {
    page: &'static [u8],
    notices: Mutex<Option<Vec<&'static [u8]>>>,
    asked: Mutex<Vec<(String, Value)>>,
}

struct Notices(VecDeque<&'static [u8]>);

impl PairedStream for Notices {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async move {
            match self.0.pop_front() {
                Some(notice) => Ok(Some(notice.to_vec())),
                None => std::future::pending().await,
            }
        })
    }
}

impl PairedLink for Recorded {
    fn call(
        &self,
        _: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let body: Value = serde_json::from_slice(&body).unwrap();
        let method = body["method"].as_str().unwrap().to_owned();
        self.asked
            .lock()
            .unwrap()
            .push((method, body["params"].clone()));
        Box::pin(async move { Ok(self.page.to_vec()) })
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let params = serde_json::from_slice(&params).unwrap();
        self.asked.lock().unwrap().push((method.to_owned(), params));
        let notices = self.notices.lock().unwrap().take();
        Box::pin(async move {
            match notices {
                Some(notices) => Ok(Box::new(Notices(notices.into())) as Box<dyn PairedStream>),
                None => std::future::pending().await,
            }
        })
    }
}

/// Follows the chat on `link` and returns each running call it names, in
/// order, once it has named `count`: the newest page's, then each answer's
/// that says. The follow then runs on for two minutes of the test's clock,
/// and the requests it made are returned with them.
async fn follow(link: Arc<Recorded>, count: usize) -> (Vec<Option<Running>>, Vec<(String, Value)>) {
    let conn = Conn::Paired {
        fingerprint: "workshop".into(),
        name: None,
        link: link.clone(),
    };
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (_shown, visible) = tokio::sync::watch::channel(true);
    let task = tokio::spawn(async move {
        let (harness, session) = key();
        read_and_watch(conn, harness, session, tx, Arc::default(), &visible, None).await;
    });
    let mut named = Vec::new();
    while named.len() < count {
        let update = tokio::time::timeout(Duration::from_secs(60), rx.recv())
            .await
            .expect("the follow names the next running call in time")
            .expect("the follow goes on");
        match update {
            Update::Page(page) => named.push(page.running),
            Update::Running(running) => named.push(running),
            _ => {}
        }
    }
    tokio::time::sleep(Duration::from_secs(120)).await;
    task.abort();
    while let Ok(update) = rx.try_recv() {
        assert!(
            !matches!(update, Update::Page(_) | Update::Running(_)),
            "the follow named a running call again with nothing new"
        );
    }
    let asked = link.asked.lock().unwrap().clone();
    (named, asked)
}

#[tokio::test(start_paused = true)]
async fn a_follow_asks_for_the_running_call_and_takes_each_notice_in_order() {
    let link = Arc::new(Recorded {
        page: v1!("01-page-before-the-turn.json"),
        notices: Mutex::new(Some(vec![
            v1!("02-watch-call-started.json"),
            v1!("06-watch-run-ended.json"),
        ])),
        asked: Mutex::default(),
    });
    let (named, asked) = follow(link, 3).await;
    assert_eq!(named, [None, Some(bash()), None]);
    let methods: Vec<&str> = asked.iter().map(|(method, _)| method.as_str()).collect();
    assert_eq!(
        methods,
        [
            Op::OccipitalTranscriptPage.name(),
            Op::OccipitalTranscriptWatch.name()
        ]
    );
    assert!(
        asked
            .iter()
            .all(|(_, params)| params["acceptRunning"] == true)
    );
}

/// While a chat's newest page is empty, its one watch answers `unchanged`
/// each time the session's facts change. Each answer is applied on that
/// same watch: no second watch, and no read of the newest page again.
#[tokio::test(start_paused = true)]
async fn an_empty_chats_watch_takes_every_unchanged_answer_on_the_same_watch() {
    let link = Arc::new(Recorded {
        page: v2!("01-simple-page-before-the-turn.json"),
        notices: Mutex::new(Some(vec![
            v2!("02-simple-watch-bash-running.json"),
            v2!("03-simple-watch-newer-call-without-pin.json"),
            v2!("06-simple-watch-older-call-again.json"),
            v2!("07-simple-watch-run-ended.json"),
        ])),
        asked: Mutex::default(),
    });
    let (named, asked) = follow(link, 5).await;
    assert_eq!(
        named,
        [None, Some(bash()), Some(read()), Some(bash()), None]
    );
    assert_eq!(asked.len(), 2, "one newest page and one watch: {asked:?}");
    let (method, params) = &asked[1];
    assert_eq!(method, Op::OccipitalTranscriptWatch.name());
    assert_eq!(params["claim"], json!({"heldVersion": SIMPLE_VERSION}));
    assert_eq!(params["acceptRunning"], true);
}
