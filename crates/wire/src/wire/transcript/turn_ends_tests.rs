use super::TurnEnd::{Ended, NotEnded};
use super::*;
use alfonso_chat::transcript::through::{apply_claimed, take_notice};

#[path = "turn_said_tests.rs"]
mod said;

const NEWEST: &str = "01-page";
const WATCH: &str = "04-watch-run-ended";
const MISSED: &str = "05-claim-missed-end-then-a-run";
fn key() -> Key {
    ("broca".into(), "alfonso:s1".into())
}

fn fixture(name: &str, suffix: &str) -> Vec<u8> {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/phone-reader-turn-ends-v1"
    );
    std::fs::read(format!("{root}/{name}{suffix}.json")).unwrap()
}

fn read(name: &str) -> Page {
    let page = page(&fixture(name, "")).unwrap();
    assert!(page.unreadable.is_empty(), "{name}: {:?}", page.unreadable);
    page
}

fn reply(name: &str) -> Claimed {
    let reply = claim_reply(&fixture(name, "")).unwrap();
    assert!(
        reply.unreadable.is_empty(),
        "{name}: {:?}",
        reply.unreadable
    );
    reply
}

fn held(all: &Transcripts) -> &Transcript {
    all.of(&key()).unwrap()
}

fn ids(all: &Transcripts) -> Vec<&str> {
    held(all)
        .messages
        .iter()
        .map(|row| row.message_id.as_str())
        .collect()
}

fn show(page: Page) -> Transcripts {
    let mut all = Transcripts::default();
    let claim = Held::from_page(&page);
    all.apply_test(&key(), Update::Page(page));
    all.apply_test(&key(), Update::Held(claim));
    all
}

fn drain(all: &mut Transcripts, rx: &mut mpsc::UnboundedReceiver<Update>) {
    while let Ok(update) = rx.try_recv() {
        all.apply_test(&key(), update);
    }
}

fn apply(all: &mut Transcripts, answer: &Claimed) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    apply_claimed(held(all).held_copy().unwrap(), answer, &tx).unwrap();
    drain(all, &mut rx);
}

fn reopen(writes: Vec<(String, Vec<u8>)>, name: &str) -> Transcripts {
    let dir = std::env::temp_dir().join(format!("alfonso-turn-ends-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    cache::write_all(&dir, writes);
    let mut all = Transcripts::default();
    cache::restore(&mut all, cache::read_saved(&dir));
    std::fs::remove_dir_all(dir).unwrap();
    all
}

#[test]
fn turn_ends_cache_reopen_learns_a_no_row_watch_end_and_a_missed_end() {
    let mut initial = show(read(NEWEST));
    assert_eq!(held(&initial).turn_end("m6"), NotEnded);
    let mut watched = reopen(cache::take_changed(&mut initial), "watch");
    let cached = held(&watched).held_copy().unwrap().clone();
    let rev = held(&watched).content_revision();
    assert_eq!(watched.acquire(&key(), true), Some(Some(cached.clone())));
    assert_eq!(held(&watched).turn_end("m4"), Ended, "the cache lost m4");
    assert_eq!(held(&watched).turn_end("m6"), NotEnded);
    let mut claim = cached.clone();
    let (tx, mut rx) = mpsc::unbounded_channel();
    assert_eq!(
        take_notice(&mut claim, &mut false, &key().1, &fixture(WATCH, ""), &tx),
        Watch::Kept
    );
    drain(&mut watched, &mut rx);
    assert_eq!(claim, cached, "the no-row notice must not change the claim");
    assert_eq!(ids(&watched), ["m3", "m4", "m5", "m6"]);
    assert_eq!(
        held(&watched).turn_end("m6"),
        Ended,
        "the no-row watch lost the end of m6"
    );
    assert!(held(&watched).content_revision() > rev);
    let after_watch = reopen(cache::take_changed(&mut watched), "after-watch");
    assert_eq!(held(&after_watch).turn_end("m6"), Ended);

    let mut initial = show(read(NEWEST));
    let mut missed = reopen(cache::take_changed(&mut initial), "missed");
    assert_eq!(missed.acquire(&key(), true), Some(Some(cached)));
    apply(&mut missed, &reply(MISSED));
    assert_eq!(ids(&missed), ["m3", "m4", "m5", "m6", "m7", "m8"]);
    for (id, end) in [
        ("m4", Ended),
        ("m5", NotEnded),
        ("m6", Ended),
        ("m7", NotEnded),
        ("m8", Ended),
    ] {
        assert_eq!(held(&missed).turn_end(id), end, "{id}");
    }
}
