//! Following an archive at the computer it started on: the end check after
//! the final frame and the bounded retry after a watch ends early. The
//! recorded watch (paired-app-actions-v1) has one final frame and no end, so
//! every stream end here is synthetic and labelled as such.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::time::Instant;

use super::*;
use crate::wire::{REOPEN_AFTER, retry_wait};

const AGENT: &str = "agent_0000000000000042";

/// The recorded watch's final frame.
fn recorded_frame() -> Status {
    let rows = read(root("paired-app-actions-v1").join("archive.json"));
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["op"] == "agent.archive_watch")
        .unwrap()
        .clone();
    ok::<Status>(&row["frames"][0])
}

/// A non-final status of the same archive, made up for a test.
fn synthetic_working(cut: &str) -> Status {
    Status {
        cut_id: cut.into(),
        agent_id: AGENT.into(),
        state: Stage::Freezing,
        kept_chat_copy: false,
    }
}

/// One watch's frames as a test scripts them; once they run out it stays
/// open with nothing more, as a stream that never ends does.
struct Script(VecDeque<Result<Option<Status>, Error>>);

impl StatusFrames for Script {
    async fn frame(&mut self) -> Result<Option<Status>, Error> {
        match self.0.pop_front() {
            Some(frame) => frame,
            None => std::future::pending().await,
        }
    }
}

/// What a follow did: how many status reads and watches it made, the
/// statuses it passed on, and how long it ran.
struct Followed {
    reads: usize,
    watches: usize,
    emitted: Vec<Status>,
    took: std::time::Duration,
}

/// Follows the recorded archive with status reads that answer `statuses`
/// in turn (then fail) and watches that give `watches` in turn.
async fn follow_with(
    statuses: Vec<Result<Status, Error>>,
    watches: Vec<Vec<Result<Option<Status>, Error>>>,
) -> Followed {
    let cut = recorded_frame().cut_id;
    let statuses = Arc::new(Mutex::new(VecDeque::from(statuses)));
    let watches = Arc::new(Mutex::new(VecDeque::from(watches)));
    let (reads, opened) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(0)));
    let mut emitted = Vec::new();
    let started = Instant::now();
    follow(
        AGENT,
        &cut,
        || {
            *reads.lock().unwrap() += 1;
            let next = statuses.lock().unwrap().pop_front();
            async move { next.unwrap_or(Err(Error::Unanswered { maybe_sent: false })) }
        },
        || {
            *opened.lock().unwrap() += 1;
            let next = watches.lock().unwrap().pop_front();
            async move {
                next.map(|frames| Script(frames.into()))
                    .ok_or(Error::Unanswered { maybe_sent: false })
            }
        },
        |status| emitted.push(status),
    )
    .await;
    let (reads, watches) = (*reads.lock().unwrap(), *opened.lock().unwrap());
    Followed {
        reads,
        watches,
        emitted,
        took: started.elapsed(),
    }
}

#[tokio::test(start_paused = true)]
async fn the_final_frame_is_followed_by_a_check_of_the_watch_end() {
    let done = recorded_frame();
    // Synthetic: the recorded frame, then a clean end.
    let followed = follow_with(
        vec![Ok(synthetic_working(&done.cut_id))],
        vec![vec![Ok(Some(done.clone())), Ok(None)]],
    )
    .await;
    assert_eq!(followed.reads, 1);
    assert_eq!(followed.watches, 1);
    assert_eq!(
        followed.emitted,
        [synthetic_working(&done.cut_id), done.clone()]
    );
    assert_eq!(
        followed.took,
        std::time::Duration::ZERO,
        "a clean end ends it at once"
    );

    // The recorded watch itself never ends: the end check gives up after
    // its allowance and the follow still ends on the final frame.
    let followed = follow_with(vec![], vec![vec![Ok(Some(done.clone()))]]).await;
    assert_eq!((followed.reads, followed.watches), (1, 1));
    assert_eq!(followed.emitted, [done]);
    assert_eq!(followed.took, REOPEN_AFTER);
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_ends_early_is_opened_again_after_a_bounded_wait() {
    let done = recorded_frame();
    let working = synthetic_working(&done.cut_id);
    // Synthetic: a clean end before the final frame; the next watch has
    // the recorded frame.
    let followed = follow_with(
        vec![Ok(working.clone()), Ok(working.clone())],
        vec![
            vec![Ok(Some(working.clone())), Ok(None)],
            vec![Ok(Some(done.clone())), Ok(None)],
        ],
    )
    .await;
    assert_eq!((followed.reads, followed.watches), (2, 2));
    assert_eq!(followed.took, REOPEN_AFTER);
    assert_eq!(followed.emitted.last(), Some(&done));

    // Synthetic: an error ends the first watch early; the wait after it
    // grows with each failure in a row and stays bounded.
    let lost = Err(Error::Unanswered { maybe_sent: false });
    let followed = follow_with(
        vec![],
        vec![
            vec![lost.clone()],
            vec![lost],
            vec![Ok(Some(done.clone())), Ok(None)],
        ],
    )
    .await;
    assert_eq!((followed.reads, followed.watches), (3, 3));
    assert_eq!(followed.took, retry_wait(1) + retry_wait(2));
    assert_eq!(followed.emitted, [done]);
}

#[tokio::test(start_paused = true)]
async fn a_status_of_another_archive_is_not_passed_on() {
    let done = recorded_frame();
    let mut other = done.clone();
    other.cut_id = "another".into();
    let followed = follow_with(
        vec![Ok(other)],
        vec![vec![Ok(Some(done.clone())), Ok(None)]],
    )
    .await;
    assert_eq!(followed.emitted, [done]);
}

/// Resumes the recorded archive over a new link with `tries` status reads
/// that answer `statuses` in turn (then fail) and watches that give
/// `watches` in turn: what [`follow_with`] says, and the read passed on as
/// the one that resumed it.
async fn resume_with(
    tries: u32,
    statuses: Vec<Result<Status, Error>>,
    watches: Vec<Vec<Result<Option<Status>, Error>>>,
) -> (Followed, Option<Status>) {
    let cut = recorded_frame().cut_id;
    let statuses = Arc::new(Mutex::new(VecDeque::from(statuses)));
    let watches = Arc::new(Mutex::new(VecDeque::from(watches)));
    let (reads, opened) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(0)));
    let mut emitted = Vec::new();
    let mut resumed = None;
    let started = Instant::now();
    resume(
        AGENT,
        &cut,
        tries,
        || {
            *reads.lock().unwrap() += 1;
            let next = statuses.lock().unwrap().pop_front();
            async move { next.unwrap_or(Err(Error::Unanswered { maybe_sent: false })) }
        },
        || {
            *opened.lock().unwrap() += 1;
            let next = watches.lock().unwrap().pop_front();
            async move {
                next.map(|frames| Script(frames.into()))
                    .ok_or(Error::Unanswered { maybe_sent: false })
            }
        },
        |status| resumed = Some(status),
        |status| emitted.push(status),
    )
    .await;
    let (reads, watches) = (*reads.lock().unwrap(), *opened.lock().unwrap());
    let followed = Followed {
        reads,
        watches,
        emitted,
        took: started.elapsed(),
    };
    (followed, resumed)
}

#[tokio::test(start_paused = true)]
async fn a_new_link_is_watched_only_after_a_status_read_of_this_archive_answers() {
    let done = recorded_frame();
    let working = synthetic_working(&done.cut_id);
    let mut other = working.clone();
    other.cut_id = "another".into();
    // Synthetic: a failed read, then one about another archive, then this
    // one's; only then is the watch opened, which has the recorded frame.
    let (followed, resumed) = resume_with(
        3,
        vec![
            Err(Error::Unanswered { maybe_sent: false }),
            Ok(other),
            Ok(working.clone()),
            Ok(working.clone()),
        ],
        vec![vec![Ok(Some(done.clone())), Ok(None)]],
    )
    .await;
    assert_eq!(resumed, Some(working.clone()));
    assert_eq!(followed.watches, 1, "one watch, after the read answered");
    assert_eq!(followed.emitted, [working, done]);
    assert_eq!(followed.took, retry_wait(1) + retry_wait(2));
}

#[tokio::test(start_paused = true)]
async fn a_new_link_whose_reads_never_answer_is_never_watched() {
    let done = recorded_frame();
    let mut other = synthetic_working(&done.cut_id);
    other.cut_id = "another".into();
    // Synthetic: progress on the watch that is never opened.
    let (followed, resumed) = resume_with(
        3,
        vec![Ok(other.clone()), Err(Error::UnreadableReply), Ok(other)],
        vec![vec![Ok(Some(done)), Ok(None)]],
    )
    .await;
    assert_eq!(resumed, None);
    assert_eq!(
        (followed.reads, followed.watches),
        (3, 0),
        "bounded, and no watch"
    );
    assert!(followed.emitted.is_empty());
    assert_eq!(followed.took, retry_wait(1) + retry_wait(2));

    // A read that says the archive ended resumes it and opens no watch.
    let (followed, resumed) = resume_with(3, vec![Ok(recorded_frame())], vec![]).await;
    assert_eq!(resumed, Some(recorded_frame()));
    assert_eq!((followed.reads, followed.watches), (1, 0));
}
