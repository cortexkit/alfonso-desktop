use super::super::wake::{self, ReadError, sample};
use super::*;
use crate::wire::request;

fn key() -> Key {
    ("opencode2".into(), "ses_head".into())
}

fn newest() -> Page {
    page(&sample("01-page.json")).unwrap()
}

fn chat() -> Transcripts {
    let mut all = Transcripts::default();
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    all
}

fn reply() -> wake::Records {
    wake::decode_records(&sample("02-wake-records.json")).unwrap()
}

#[test]
fn wake_request_matches_the_pinned_bytes() {
    let mut all = chat();
    all.apply_update(&key(), 0, Update::Page(newest()));
    let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
    let (_, _, body) = request(
        Op::OccipitalWakeRecords,
        &wake::params(&key(), &asked.message_ids, false),
    );
    assert_eq!(body, sample("02-wake-records.request.json"));
    assert_eq!(Op::OccipitalWakeRecords.module(), "occipital");
}

#[test]
fn wake_failure_keeps_plain_rows_and_stale_replies_do_nothing() {
    let mut all = chat();
    all.apply_update(&key(), 0, Update::Page(newest()));
    let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
    let stale = WakeRequest {
        generation: 9,
        message_ids: asked.message_ids.clone(),
    };
    all.apply_wakes(&key(), &stale, Ok(reply()), Instant::now());
    assert!(all.of(&key()).unwrap().messages.is_empty());
    all.apply_wakes(
        &key(),
        &asked,
        Err(ReadError::Failed("timed out".into())),
        Instant::now(),
    );
    assert_eq!(all.of(&key()).unwrap().messages.len(), 6);
    all.apply_update(&key(), 0, Update::Page(newest()));
    assert!(all.begin_wakes(&key(), Instant::now()).is_none());
    assert!(all.of(&key()).unwrap().wakes.values().all(Option::is_none));
    assert!(
        cache::take_changed(&mut all).is_empty(),
        "transient failures must be retried after reopening"
    );
}
