//! What the driver itself decides: how a failure on the connection reaches
//! the chat's rules, and when a follow ends.

use super::*;
use crate::wire::conn::{PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream};
use alfonso_chat::follow::{Asked, Watched};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

#[test]
fn the_rules_name_operations_and_the_service_as_the_app_does() {
    assert_eq!(Asked::Page.name(), Op::OccipitalTranscriptPage.name());
    for (what, op) in [
        (Watched::Transcript, Op::OccipitalTranscriptWatch),
        (Watched::Display, Op::OccipitalDisplayWatch),
        (Watched::Notices, Op::OccipitalNoticesWatch),
    ] {
        assert_eq!(what.name(), op.name());
    }
    let restarting = Refusal::Module(subc_protocol::ErrorBody::new("module_warming", "wait"));
    let here = CallError::Module(subc_protocol::ErrorBody::new("module_warming", "wait"));
    assert_eq!(
        follow::describe(&restarting, true, &mut Vec::new()),
        describe(&here, true)
    );
}

#[test]
fn a_lost_route_opens_a_watch_again_and_fails_a_request() {
    let lost = super::super::route_dead_for_test();
    assert!(matches!(refusal_of(&lost), Refusal::RouteDead(_)));
    let words = "The transcript\u{2019}s reader can\u{2019}t be reached right now.";
    assert!(matches!(call_refusal_of(&lost), Refusal::Other(said) if said == words));
    let far = CallError::from(PairedError::NotSent(PairedFailure::CannotBeReached));
    assert!(matches!(refusal_of(&far), Refusal::Other(said) if said == words));
}

/// Answers every page with one message and leaves every watch open, counting
/// those that are.
#[derive(Default)]
struct Quiet(Arc<Mutex<Vec<&'static str>>>);

struct Open(&'static str, Arc<Mutex<Vec<&'static str>>>);

impl Drop for Open {
    fn drop(&mut self) {
        let mut open = self.1.lock().unwrap();
        let at = open.iter().position(|open| *open == self.0).unwrap();
        open.remove(at);
    }
}

impl PairedStream for Open {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(std::future::pending())
    }
}

impl PairedLink for Quiet {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let page = br#"{"result":{"version":"v1","messages":[{"messageId":"m1","ordinal":1,"role":"assistant","timestamp":0,"parts":[]}]}}"#;
        Box::pin(async move { Ok(page.to_vec()) })
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let open = self.0.clone();
        Box::pin(async move {
            open.lock().unwrap().push(method);
            Ok(Box::new(Open(method, open)) as Box<dyn PairedStream>)
        })
    }
}

struct Following {
    open: Arc<Mutex<Vec<&'static str>>>,
    shown: watch::Sender<bool>,
    updates: mpsc::UnboundedReceiver<Update>,
    task: tokio::task::JoinHandle<()>,
}

fn following() -> Following {
    let link = Quiet::default();
    let open = link.0.clone();
    let conn = Conn::Paired {
        fingerprint: "workshop".into(),
        name: None,
        link: Arc::new(link),
    };
    let (shown, visible) = watch::channel(true);
    let (tx, updates) = mpsc::unbounded_channel();
    let key = ("broca".into(), "chat".into());
    let (_, sessions) = bindings(None);
    let task = tokio::spawn(follow_session(conn, key, None, visible, sessions, tx));
    Following {
        open,
        shown,
        updates,
        task,
    }
}

impl Following {
    async fn settled(&mut self) -> (Vec<&'static str>, Vec<Update>) {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let mut open = self.open.lock().unwrap().clone();
        open.sort_unstable();
        let updates = std::iter::from_fn(|| self.updates.try_recv().ok()).collect();
        (open, updates)
    }
}

const ALL: [&str; 3] = [
    "session.display_watch",
    "session.notices_watch",
    "session.transcript_watch",
];

#[tokio::test(start_paused = true)]
async fn hiding_a_chat_closes_its_live_watches_and_says_so_once() {
    let mut following = following();
    assert_eq!(following.settled().await.0, ALL);
    following.shown.send_replace(false);
    let (open, updates) = following.settled().await;
    assert_eq!(open, ["session.transcript_watch"]);
    assert!(matches!(updates[..], [Update::Unwatched]));
    following.shown.send_replace(true);
    let (open, updates) = following.settled().await;
    assert_eq!(open, ALL);
    assert!(updates.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_follow_ends_with_whoever_takes_its_updates_or_shows_the_chat() {
    for shown_goes in [true, false] {
        let mut following = following();
        assert_eq!(following.settled().await.0, ALL);
        if shown_goes {
            drop(following.shown);
        } else {
            drop(following.updates);
        }
        tokio::time::timeout(Duration::from_secs(1), following.task)
            .await
            .expect("the follow must end")
            .unwrap();
        assert!(following.open.lock().unwrap().is_empty());
    }
}

/// Stopping the task is how the app lets a chat go for good.
#[tokio::test(start_paused = true)]
async fn a_stopped_follow_leaves_no_watch_open() {
    let mut following = following();
    assert_eq!(following.settled().await.0, ALL);
    following.task.abort();
    assert!(following.settled().await.0.is_empty());
}
