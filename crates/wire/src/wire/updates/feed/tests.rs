use super::*;
use serde_json::Value;
use subc_control::UpdatesWatchEvent;
use tokio::sync::{mpsc, oneshot};

type Frame = Result<UpdatesStatus, CallError>;
struct Stream(mpsc::UnboundedReceiver<Frame>);

impl Subscription for Stream {
    async fn next(&mut self) -> Result<Option<UpdatesStatus>, CallError> {
        self.0.recv().await.transpose()
    }
}

fn start(epoch: u64) -> (Feed, mpsc::UnboundedReceiver<mpsc::UnboundedSender<Frame>>) {
    let (open, calls) = mpsc::unbounded_channel();
    let feed = Feed::start_with(
        &Handle::current(),
        epoch,
        move || {
            let (send, receive) = mpsc::unbounded_channel();
            open.send(send).unwrap();
            std::future::ready(Ok(Stream(receive)))
        },
        || {},
    );
    (feed, calls)
}

fn recorded(index: usize) -> UpdatesStatus {
    let frame: Value = serde_json::from_str(
        fixture!("updates-v1/daemon-watch.jsonl")
            .lines()
            .nth(index)
            .unwrap(),
    )
    .unwrap();
    let UpdatesWatchEvent::Status { status } =
        serde_json::from_value(frame["body"].clone()).unwrap()
    else {
        panic!("expected a complete report")
    };
    status
}

async fn next(feed: &mut Feed) -> (Report, Check) {
    feed.inbox.changed().await.unwrap();
    feed.inbox.borrow().clone()
}

fn failure() -> CallError {
    CallError::NotSent(std::io::Error::other("connection closed").into())
}

#[tokio::test(start_paused = true)]
async fn ends_forget_the_report_and_reopen_just_one_subscription() {
    let (mut feed, mut calls) = start(4);
    assert_eq!(feed.take(), Some((Report::Opening, Check::Idle)));
    let stream = calls.recv().await.unwrap();
    for i in 0..=4 {
        let status = recorded(i);
        stream.send(Ok(status.clone())).unwrap();
        assert_eq!(
            next(&mut feed).await,
            (Report::Snapshot(Arc::new(status)), Check::Idle)
        );
        assert!(feed.take().is_none());
    }
    stream.send(Err(failure())).unwrap();
    assert_eq!(next(&mut feed).await, (Report::Unavailable, Check::Idle));
    assert!(calls.try_recv().is_err());
    let before = tokio::time::Instant::now();
    let retried = calls.recv().await.unwrap();
    assert!(before.elapsed() >= retry_wait(1));
    retried.send(Ok(recorded(6))).unwrap();
    assert_eq!(
        next(&mut feed).await.0,
        Report::Snapshot(Arc::new(recorded(6)))
    );
    drop(retried);
    assert_eq!(next(&mut feed).await.0, Report::Unavailable);
    let before = tokio::time::Instant::now();
    let reopened = calls.recv().await.unwrap();
    assert!(before.elapsed() >= retry_wait(2));
    assert!(stream.is_closed());
    assert!(calls.try_recv().is_err());
    drop(feed);
    reopened.closed().await;
    assert!(calls.recv().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn duplicate_opening_does_not_redraw_and_clean_end_waits() {
    let (mut feed, mut calls) = start(5);
    let _ = feed.take();
    let stream = calls.recv().await.unwrap();
    stream.send(Ok(recorded(1))).unwrap();
    assert_eq!(
        next(&mut feed).await.0,
        Report::Snapshot(Arc::new(recorded(1)))
    );
    stream.send(Ok(recorded(1))).unwrap();
    tokio::task::yield_now().await;
    assert!(feed.take().is_none());
    let before = tokio::time::Instant::now();
    drop(stream);
    assert_eq!(next(&mut feed).await.0, Report::Unavailable);
    let _second = calls.recv().await.unwrap();
    assert!(before.elapsed() >= REOPEN_AFTER);
}

#[tokio::test(start_paused = true)]
async fn overlapping_presses_share_a_check_and_its_old_snapshot_cannot_win() {
    let (mut feed, mut calls) = start(6);
    let stream = calls.recv().await.unwrap();
    let (respond, receive) = oneshot::channel();
    let (duplicate, repeated) = oneshot::channel();
    let handle = Handle::current();
    feed.request_with(&handle, async { receive.await.unwrap() }, || {});
    feed.request_with(&handle, async { repeated.await.unwrap() }, || {});
    assert!(duplicate.is_closed());
    assert_eq!(feed.take(), Some((Report::Opening, Check::Requesting)));
    stream.send(Ok(recorded(1))).unwrap();
    let held = Report::Snapshot(Arc::new(recorded(1)));
    assert_eq!(next(&mut feed).await, (held.clone(), Check::Requesting));
    let pending = serde_json::from_slice(fixture_bytes!("updates-v1/daemon-pending.json")).unwrap();
    respond.send(Ok(pending)).unwrap();
    assert_eq!(
        next(&mut feed).await,
        (held.clone(), Check::Answered(UpdatesRefresh::Pending))
    );
    feed.request_with(&handle, async { Err(failure()) }, || {});
    assert_eq!(feed.take().unwrap().1, Check::Requesting);
    assert_eq!(next(&mut feed).await, (held, Check::Failed));
    assert!(calls.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn replacement_discards_queued_results_and_cancels_the_old_check() {
    let (mut old, mut calls) = start(7);
    let stream = calls.recv().await.unwrap();
    let (reply, receive) = oneshot::channel();
    old.request_with(&Handle::current(), async { receive.await.unwrap() }, || {});
    stream.send(Ok(recorded(1))).unwrap();
    tokio::task::yield_now().await;
    assert!(matches!(old.inbox.borrow().0, Report::Snapshot(_)));
    drop(old);
    let (mut new, mut reopened) = start(8);
    let fresh = reopened.recv().await.unwrap();
    stream.closed().await;
    assert!(reply.is_closed());
    assert_eq!(new.epoch(), 8);
    assert_eq!(new.take(), Some((Report::Opening, Check::Idle)));
    fresh.send(Ok(recorded(2))).unwrap();
    assert_eq!(
        next(&mut new).await,
        (Report::Snapshot(Arc::new(recorded(2))), Check::Idle)
    );
}
