use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::time::{Duration, Instant};

use super::*;

type Said = Result<PermissionSetupWatchSnapshot, PermissionSetupError>;

fn requests() -> PermissionSetupWatchSnapshot {
    let lines = fixture!("permission-setup-v1/permission_setup.jsonl");
    serde_json::from_str(lines.lines().nth(5).unwrap()).unwrap()
}

fn none() -> PermissionSetupWatchSnapshot {
    PermissionSetupWatchSnapshot::new(Vec::new())
}

/// A watch that says what it was given, then stays open.
struct Played(VecDeque<Said>);

impl Subscription for Played {
    async fn next(&mut self) -> Said {
        match self.0.pop_front() {
            Some(said) => said,
            None => std::future::pending().await,
        }
    }
}

type Opening = Result<Vec<Said>, PermissionSetupError>;

/// A feed over `openings`, one for each time the watch is opened, and when
/// each was.
fn feed(openings: Vec<Opening>) -> (Feed, Arc<Mutex<Vec<Instant>>>, Arc<AtomicUsize>) {
    let openings = Mutex::new(VecDeque::from(openings));
    let (opened, woken) = (Arc::new(Mutex::new(Vec::new())), Arc::default());
    let (times, wakes): (Arc<Mutex<Vec<Instant>>>, Arc<AtomicUsize>) =
        (opened.clone(), Arc::clone(&woken));
    let feed = Feed::start_with(
        &Handle::current(),
        4,
        move || {
            times.lock().unwrap().push(Instant::now());
            let next = openings.lock().unwrap().pop_front();
            async move {
                match next {
                    Some(opening) => opening.map(|said| Played(said.into())),
                    None => std::future::pending().await,
                }
            }
        },
        move || {
            wakes.fetch_add(1, Ordering::SeqCst);
        },
    );
    (feed, opened, woken)
}

async fn next(feed: &mut Feed) -> Listed {
    loop {
        if let Some(listed) = feed.take() {
            return listed;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// Each list replaces the one before. When the watch is lost, nothing is
/// known of the requests, until a new watch says its own first list.
#[tokio::test(start_paused = true)]
async fn a_lost_watch_is_unknown_until_the_next_one_says_its_list() {
    let (mut feed, opened, woken) = feed(vec![
        Ok(vec![
            Ok(requests()),
            Err(PermissionSetupError::OutcomeUnknown),
        ]),
        Ok(vec![Ok(none())]),
    ]);
    assert_eq!(feed.epoch(), 4);
    assert_eq!(feed.take(), None, "nothing said yet");
    // Both changes come at once here: the later one stands.
    assert_eq!(next(&mut feed).await, None);
    assert_eq!(next(&mut feed).await, Some(Arc::new(none())));
    let opened = opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 2);
    assert!(
        opened[1] - opened[0] >= REOPEN_AFTER,
        "a pause between them"
    );
    assert_eq!(woken.load(Ordering::SeqCst), 3);
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_ends_at_once_is_opened_ever_more_slowly() {
    let once = || Ok(vec![Ok(none()), Err(PermissionSetupError::Protocol)]);
    let (feed, opened, _) = feed(vec![once(), once(), once(), once()]);
    tokio::time::sleep(Duration::from_secs(600)).await;
    let opened = opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 5);
    let pauses: Vec<_> = opened.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(
        pauses.windows(2).all(|pair| pair[1] > pair[0]),
        "{pauses:?}"
    );
    drop(feed);
}

#[tokio::test(start_paused = true)]
async fn a_service_without_the_watch_is_asked_once() {
    let (mut feed, opened, _) = feed(vec![Err(PermissionSetupError::Unsupported)]);
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(opened.lock().unwrap().len(), 1);
    assert_eq!(feed.take(), None);
}
