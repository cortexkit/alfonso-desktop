//! The live watch over a paired computer's link, on a paused clock: every
//! subscription it asks for is recorded with the time it was asked, and the
//! test plays each one's frames and end.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::*;
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};

type Frame = Result<Option<Vec<u8>>, PairedError>;

/// One subscription the watch asked for.
struct Asked {
    at: Instant,
    method: &'static str,
    params: Value,
    /// Its stream's frames and end; dropping it leaves the stream open.
    frames: Option<mpsc::UnboundedSender<Frame>>,
    /// Whether the watch let the stream go.
    dropped: Arc<AtomicBool>,
}

struct Link {
    asked: mpsc::UnboundedSender<Asked>,
    /// Subscriptions refused before any stream opens, in order.
    refused: Mutex<VecDeque<PairedError>>,
}

struct Stream {
    frames: mpsc::UnboundedReceiver<Frame>,
    dropped: Arc<AtomicBool>,
}

impl PairedStream for Stream {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async move {
            match self.frames.recv().await {
                Some(frame) => frame,
                None => std::future::pending().await,
            }
        })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

impl PairedLink for Link {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("the live watch reads nothing")
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let refused = self.refused.lock().unwrap().pop_front();
        let (send, frames) = mpsc::unbounded_channel();
        let dropped = Arc::new(AtomicBool::new(false));
        self.asked
            .send(Asked {
                at: Instant::now(),
                method,
                params: serde_json::from_slice(&params).unwrap(),
                frames: refused.is_none().then_some(send),
                dropped: dropped.clone(),
            })
            .unwrap();
        Box::pin(async move {
            match refused {
                Some(refusal) => Err(refusal),
                None => Ok(Box::new(Stream { frames, dropped }) as Box<dyn PairedStream>),
            }
        })
    }
}

fn refusal() -> PairedError {
    PairedError::Refused {
        code: "unavailable".into(),
        message: "not now".into(),
        detail: None,
    }
}

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// The watch following over a fake link, its stop, the subscriptions it
/// asks for and the frames it passes on.
struct Following {
    stop: watch::Sender<bool>,
    asked: mpsc::UnboundedReceiver<Asked>,
    heard: mpsc::UnboundedReceiver<Vec<u8>>,
    task: tokio::task::JoinHandle<()>,
}

fn follow(refused: Vec<PairedError>) -> Following {
    let (asked, asks) = mpsc::unbounded_channel();
    let conn = Conn::Paired {
        fingerprint: "workshop".into(),
        link: Arc::new(Link {
            asked,
            refused: Mutex::new(refused.into()),
        }),
        name: None,
    };
    let (stop, stopped) = watch::channel(false);
    let (pass, heard) = mpsc::unbounded_channel();
    let task = tokio::spawn(follow_live(conn, key(), stopped, move |frame| {
        pass.send(frame).is_ok()
    }));
    Following {
        stop,
        asked: asks,
        heard,
        task,
    }
}

const OPEN: &[u8] = br#"{"callKeys":[]}"#;
const LIVE: &[u8] = br#"{"callKey":"ck_test","liveSeq":2}"#;

/// No other subscription is asked for in a long while.
async fn asks_nothing_more(following: &mut Following) {
    let more = tokio::time::timeout(Duration::from_secs(3600), following.asked.recv()).await;
    assert!(more.is_err(), "the watch was asked for again");
}

#[tokio::test(start_paused = true)]
async fn a_quiet_watch_passes_its_frames_on_and_asks_for_nothing_more() {
    let mut following = follow(Vec::new());
    let first = following.asked.recv().await.unwrap();
    assert_eq!(first.method, "session.tool_records_watch");
    assert_eq!(
        first.params,
        json!({"session": "alfonso:head", "acceptLive": true})
    );
    let frames = first.frames.as_ref().unwrap();
    frames.send(Ok(Some(OPEN.to_vec()))).unwrap();
    frames.send(Ok(Some(LIVE.to_vec()))).unwrap();
    assert_eq!(following.heard.recv().await.unwrap(), OPEN);
    assert_eq!(following.heard.recv().await.unwrap(), LIVE);
    // A session that never ends keeps the one subscription open, with no
    // timer asking for it or anything else again.
    asks_nothing_more(&mut following).await;
    assert!(!first.dropped.load(Ordering::SeqCst));
    assert!(following.heard.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_stop_drops_the_subscription_while_its_stream_stays_open() {
    let mut following = follow(Vec::new());
    let first = following.asked.recv().await.unwrap();
    first
        .frames
        .as_ref()
        .unwrap()
        .send(Ok(Some(OPEN.to_vec())))
        .unwrap();
    assert_eq!(following.heard.recv().await.unwrap(), OPEN);
    following.stop.send_replace(true);
    following.task.await.unwrap();
    assert!(first.dropped.load(Ordering::SeqCst));
    // A frame the stream still has is never passed on.
    let _ = first.frames.as_ref().unwrap().send(Ok(Some(LIVE.to_vec())));
    assert!(following.heard.try_recv().is_err());
    assert!(following.asked.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_clean_end_waits_before_the_watch_opens_again() {
    let mut following = follow(Vec::new());
    let first = following.asked.recv().await.unwrap();
    let frames = first.frames.as_ref().unwrap();
    frames.send(Ok(Some(OPEN.to_vec()))).unwrap();
    assert_eq!(following.heard.recv().await.unwrap(), OPEN);
    let ended = Instant::now();
    frames.send(Ok(None)).unwrap();
    let second = following.asked.recv().await.unwrap();
    assert_eq!(second.at - ended, REOPEN_AFTER);
    assert!(first.dropped.load(Ordering::SeqCst));
    // The reopened watch's own opening frame is passed on as any other.
    second
        .frames
        .as_ref()
        .unwrap()
        .send(Ok(Some(OPEN.to_vec())))
        .unwrap();
    assert_eq!(following.heard.recv().await.unwrap(), OPEN);
    asks_nothing_more(&mut following).await;
}

#[tokio::test(start_paused = true)]
async fn refusals_wait_longer_each_time_and_a_heard_frame_starts_them_over() {
    // Three refused before a stream opens, then streams that end refused.
    let mut following = follow(vec![refusal(), refusal(), refusal()]);
    let mut at = Vec::new();
    for _ in 0..3 {
        at.push(following.asked.recv().await.unwrap().at);
    }
    let fourth = following.asked.recv().await.unwrap();
    at.push(fourth.at);
    let frames = fourth.frames.as_ref().unwrap();
    frames.send(Err(refusal())).unwrap();
    let fifth = following.asked.recv().await.unwrap();
    at.push(fifth.at);
    // One that passes a frame on before it is refused starts over at a
    // second.
    let frames = fifth.frames.as_ref().unwrap();
    frames.send(Ok(Some(OPEN.to_vec()))).unwrap();
    assert_eq!(following.heard.recv().await.unwrap(), OPEN);
    let refused = Instant::now();
    frames.send(Err(refusal())).unwrap();
    let sixth = following.asked.recv().await.unwrap();
    let waits: Vec<u64> = at
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).as_secs())
        .collect();
    assert_eq!(waits, [1, 2, 4, 8]);
    assert_eq!(sixth.at - refused, Duration::from_secs(1));
    // Nothing that ended was ever passed on.
    assert!(following.heard.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_stop_during_the_pause_opens_nothing_again() {
    let mut following = follow(vec![refusal()]);
    following.asked.recv().await.unwrap();
    following.stop.send_replace(true);
    following.task.await.unwrap();
    assert!(following.asked.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_follower_gone_ends_the_watch() {
    let mut following = follow(Vec::new());
    let first = following.asked.recv().await.unwrap();
    drop(following.heard);
    first
        .frames
        .as_ref()
        .unwrap()
        .send(Ok(Some(OPEN.to_vec())))
        .unwrap();
    following.task.await.unwrap();
    assert!(first.dropped.load(Ordering::SeqCst));
    assert!(following.asked.try_recv().is_err());
}

#[test]
fn the_pause_grows_to_a_minute_and_a_clean_end_keeps_it_short() {
    let mut pause = LivePause::default();
    let refused: Result<(), String> = Err("refused".into());
    let waits: Vec<u64> = (0..9)
        .map(|_| pause.after(&refused, false).as_secs())
        .collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    assert_eq!(pause.after(&Ok(()), false), REOPEN_AFTER);
    // A clean end doesn't forget the refusals; a heard frame does.
    assert_eq!(pause.after(&refused, false).as_secs(), 60);
    assert_eq!(pause.after(&refused, true).as_secs(), 1);
}
