use super::super::wake::{self, ReadError, sample};
use super::*;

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
fn wake_holds_page_and_following_rows_until_records_land() {
    let mut all = chat();
    all.apply_update(&key(), 0, Update::Page(newest()));
    assert!(
        all.of(&key()).unwrap().messages.is_empty(),
        "a wake row was visible before its lookup answered"
    );
    let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
    let mut answer = newest().messages[1].clone();
    answer.message_id = "after_page".into();
    answer.ordinal = Some(7);
    all.apply_update(&key(), 0, Update::Turns(vec![answer]));
    assert!(
        all.of(&key()).unwrap().messages.is_empty(),
        "a later assistant row overtook the held page"
    );
    all.apply_wakes(&key(), &asked, Ok(reply()), Instant::now());
    let held = all.of(&key()).unwrap();
    assert_eq!(held.messages.len(), 7);
    assert_eq!(held.messages[0].message_id, "msg_1");
    assert_eq!(held.messages[6].message_id, "after_page");
    assert_eq!(held.wakes["msg_1"].as_ref().unwrap().items.len(), 7);
    assert_eq!(
        held.wakes["msg_3"].as_ref().unwrap().omitted_items,
        Some(38)
    );
    assert_eq!(held.wakes["msg_6"].as_ref().unwrap().items.len(), 1);
    assert_eq!(held.wakes["msg_4"], None);
    assert_eq!(held.wakes["msg_5"], None);
}

#[test]
fn wake_answered_ids_are_never_asked_again() {
    let mut all = chat();
    all.apply_update(&key(), 0, Update::Page(newest()));
    let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
    all.apply_wakes(&key(), &asked, Ok(reply()), Instant::now());
    all.apply_update(&key(), 0, Update::Page(newest()));
    assert_eq!(all.of(&key()).unwrap().messages.len(), 6);
    assert!(
        all.begin_wakes(&key(), Instant::now()).is_none(),
        "an answered id was asked again"
    );
    // An unsolicited late record cannot replace a row already shown plain.
    let mut late = reply();
    late.messages
        .insert("msg_4".into(), late.messages["msg_1"].clone());
    all.apply_wakes(&key(), &asked, Ok(late), Instant::now());
    assert_eq!(all.of(&key()).unwrap().wakes["msg_4"], None);
}

#[test]
fn wake_a_second_follower_cannot_release_pending_rows() {
    let mut all = chat();
    all.apply_update(&key(), 0, Update::Page(newest()));
    let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
    all.acquire(&key(), true);
    assert!(all.of(&key()).unwrap().messages.is_empty());
    all.apply_wakes(&key(), &asked, Ok(reply()), Instant::now());
    assert_eq!(all.of(&key()).unwrap().messages.len(), 6);
}

#[test]
fn wake_not_served_releases_every_chat_and_skips_later_holds() {
    let mut all = chat();
    let other = ("opencode2".into(), "another_chat".into());
    all.apply_test(&other, Update::Readable(Readable::Ready));
    all.apply_update(&key(), 0, Update::Page(newest()));
    all.apply_update(&other, 0, Update::Page(newest()));
    let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
    all.apply_wakes(
        &key(),
        &asked,
        Err(ReadError::NotServed("unknown_method".into())),
        Instant::now(),
    );
    assert_eq!(
        all.of(&key()).unwrap().messages.len(),
        6,
        "a refused read still held its page"
    );
    assert_eq!(
        all.of(&other).unwrap().messages.len(),
        6,
        "a refusal left another chat held"
    );
    let mut row = newest().messages[0].clone();
    row.message_id = "later_wake".into();
    row.ordinal = Some(7);
    all.apply_update(&other, 0, Update::Turns(vec![row]));
    assert_eq!(all.of(&other).unwrap().messages.len(), 7);
    assert!(all.begin_wakes(&other, Instant::now()).is_none());
}

#[test]
fn wake_unserved_cooldown_allows_only_one_probe_after_ten_minutes() {
    let mut all = chat();
    let now = Instant::now();
    all.apply_update(&key(), 0, Update::Page(newest()));
    let asked = all.begin_wakes(&key(), now).unwrap();
    all.apply_wakes(
        &key(),
        &asked,
        Err(ReadError::NotServed("forbidden".into())),
        now,
    );
    assert!(!all.wake_allowed(now + wake::RETRY_AFTER - Duration::from_secs(1)));
    assert!(all.wake_allowed(now + wake::RETRY_AFTER));
    all.wake_retry_at = Some(Instant::now() - Duration::from_secs(1));
    let mut row = newest().messages[0].clone();
    row.message_id = "probe_wake".into();
    row.ordinal = Some(7);
    all.apply_update(&key(), 0, Update::Turns(vec![row]));
    let probe = all.begin_wakes(&key(), Instant::now()).unwrap();
    assert_eq!(all.of(&key()).unwrap().messages.len(), 6);
    // The probing chat still holds its rows even as other watch facts arrive.
    all.apply_update(&key(), 0, Update::Held(None));
    assert_eq!(all.of(&key()).unwrap().messages.len(), 6);
    let other = ("opencode2".into(), "other_probe".into());
    all.apply_test(&other, Update::Readable(Readable::Ready));
    all.apply_update(&other, 0, Update::Page(newest()));
    assert_eq!(all.of(&other).unwrap().messages.len(), 6);
    assert!(all.begin_wakes(&other, Instant::now()).is_none());
    all.apply_wakes(&key(), &probe, Ok(Default::default()), Instant::now());
    assert_eq!(all.of(&key()).unwrap().messages.len(), 7);
    assert!(all.wake_retry_at.is_none());
}

#[test]
fn wake_batches_watch_and_older_rows_and_core_never_reads() {
    let mut all = chat();
    let template = newest().messages[0].clone();
    let turns: Vec<_> = (0..205)
        .map(|i| {
            let mut row = template.clone();
            row.message_id = format!("batch_{i}");
            row.ordinal = Some(i + 1);
            row
        })
        .collect();
    all.apply_update(&key(), 0, Update::Turns(turns));
    for size in [100, 100, 5] {
        assert!(all.of(&key()).unwrap().messages.is_empty());
        let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
        assert_eq!(asked.message_ids.len(), size);
        assert!(all.begin_wakes(&key(), Instant::now()).is_none());
        all.apply_wakes(&key(), &asked, Ok(Default::default()), Instant::now());
    }
    assert_eq!(all.of(&key()).unwrap().messages.len(), 205);
    let held = all.by.get_mut(&key()).unwrap();
    held.older = Some(Before::Ordinal(1));
    let asked = all.older_request(&key()).unwrap();
    all.begin_older(&key());
    let mut old = newest();
    old.messages.truncate(1);
    old.messages[0].message_id = "old_wake".into();
    old.messages[0].ordinal = Some(0);
    all.apply_older(&key(), &asked, Ok(old));
    assert_eq!(all.of(&key()).unwrap().messages.len(), 205);
    assert!(all.of(&key()).unwrap().reading_older);
    let asked = all.begin_wakes(&key(), Instant::now()).unwrap();
    assert_eq!(asked.message_ids, ["old_wake"]);
    all.apply_wakes(&key(), &asked, Ok(Default::default()), Instant::now());
    assert_eq!(all.of(&key()).unwrap().messages[0].message_id, "old_wake");
    assert!(!all.of(&key()).unwrap().reading_older);
    let mut core = Transcripts::default();
    core.apply_test(&key(), Update::Page(newest()));
    assert_eq!(core.of(&key()).unwrap().messages.len(), 6);
    assert!(core.begin_wakes(&key(), Instant::now()).is_none());
}
