use super::super::through::{Reading, chat, rows};
use super::*;
use serde_json::json;

fn key() -> Key {
    ("broca".into(), "chat".into())
}

#[test]
fn cut_keeps_the_newest_rows_and_prunes_their_predecessors_records() {
    let mut chat = chat(401);
    assert_eq!(tool_keys(&chat.messages[..1]).next(), Some("call1"));
    for i in [1, 101, 102, 401] {
        let id = format!("m{i}");
        chat.wakes.insert(id.clone(), None);
        chat.notice_records.insert(id.clone(), None);
        chat.wake_transient.insert(id);
        let call = format!("call{i}");
        chat.notices.insert(call.clone(), Vec::new());
        chat.notices_due.push(call.clone());
        chat.notices_read.insert(call);
    }
    let before = chat.content_revision();
    assert!(chat.cut_history());
    assert_eq!(chat.messages.len(), 300);
    assert_eq!(chat.messages.first().unwrap().message_id, "m102");
    assert_eq!(chat.messages.last().unwrap().message_id, "m401");
    assert_eq!(chat.older, Some(Before::Ordinal(102)));
    assert_ne!(chat.content_revision(), before);
    assert!(chat.unsaved);
    let ids = HashSet::from(["m102".to_owned(), "m401".to_owned()]);
    assert_eq!(chat.wakes.into_keys().collect::<HashSet<_>>(), ids);
    assert_eq!(chat.notice_records.into_keys().collect::<HashSet<_>>(), ids);
    assert_eq!(chat.wake_transient, ids);
    let calls = HashSet::from(["call102".to_owned(), "call401".to_owned()]);
    assert_eq!(chat.notices.into_keys().collect::<HashSet<_>>(), calls);
    assert_eq!(chat.notices_due.into_iter().collect::<HashSet<_>>(), calls);
    assert_eq!(chat.notices_read, calls);
}

/// An older page nobody waits for any more is dropped when it comes, and the
/// chat can ask for it again at once. The rows it holds stay.
#[test]
fn an_older_page_let_go_of_is_dropped_and_can_be_asked_for_again() {
    let mut all = Transcripts::default();
    all.by.insert(key(), chat(3));
    all.let_older_go(&key());
    let asked = all.older_request(&key()).unwrap();
    all.begin_older(&key());
    assert!(all.older_request(&key()).is_none());

    all.let_older_go(&key());
    let again = all
        .older_request(&key())
        .expect("the page can be read again");
    all.begin_older(&key());
    let mut late = page(br#"{"result": {"messages": []}}"#).unwrap();
    late.messages = rows(10, 12);
    all.apply_older(&key(), &asked, Ok(late));
    let held = all.of(&key()).unwrap();
    assert_eq!(held.messages.len(), 3);
    assert!(held.reading_older, "the late page ended the read after it");
    all.apply_older(&key(), &again, Err("not now".into()));
    let held = all.of(&key()).unwrap();
    assert_eq!((held.messages.len(), held.reading_older), (3, false));
}

#[test]
fn cut_over_leaves_a_gap_before_the_next_cut() {
    let mut all = Transcripts::default();
    all.by.insert(key(), chat(400));
    assert!(
        !all.cut_if_large(&key()),
        "a chat at 400 messages must not be cut"
    );
    all.by.insert(key(), chat(401));
    assert!(
        all.cut_if_large(&key()),
        "a chat at 401 messages must be cut"
    );
    assert!(!all.cut_if_large(&key()), "a cut chat has room to grow");
}

#[test]
fn cut_starts_at_the_next_numbered_row_or_leaves_history_alone() {
    let mut chat = chat(405);
    for row in &mut chat.messages[105..] {
        row.ordinal = None;
    }
    assert!(!chat.cut_history());
    assert_eq!(chat.messages.len(), 405);
    chat.messages[110].ordinal = Some(111);
    assert!(chat.cut_history());
    assert_eq!(chat.messages[0].ordinal, Some(111));
}

#[test]
fn cut_raises_an_older_floor_but_preserves_a_newer_one_version_and_copy() {
    for (floor, expected) in [("m1", "m102"), ("m200", "m200")] {
        let mut chat = chat(401);
        chat.held.as_mut().unwrap().floor = floor.into();
        assert!(chat.cut_history());
        let held = chat.held.unwrap();
        assert_eq!(
            held.floor(),
            expected,
            "the claim floor must move up only when dropped"
        );
        assert_eq!(held.newest, "m401");
        assert_eq!(held.version, "v1");
        assert_eq!(held.copy.as_deref(), Some("served"));
    }
}

#[test]
fn cut_on_last_release_does_not_wait_for_the_larger_limit() {
    let mut all = Transcripts::default();
    all.by.insert(key(), chat(350));
    all.acquire(&key(), false);
    all.acquire(&key(), false);
    assert_eq!(all.release(&key()), None);
    assert_eq!(all.of(&key()).unwrap().messages.len(), 350);
    assert!(all.release(&key()).is_some());
    assert_eq!(all.of(&key()).unwrap().messages.len(), 300);
}

#[test]
fn cut_restarts_older_paging_at_the_new_boundary() {
    let mut all = Transcripts::default();
    all.by.insert(key(), chat(401));
    let abandoned = all.older_request(&key()).unwrap();
    all.begin_older(&key());
    assert!(all.cut_if_large(&key()));
    let mut incoming = page(br#"{"result":{"messages":[]}}"#).unwrap();
    incoming.messages = rows(2, 101);
    all.apply_older(&key(), &abandoned, Ok(incoming.clone()));
    assert_eq!(all.of(&key()).unwrap().messages[0].ordinal, Some(102));
    let next = all.older_request(&key()).unwrap();
    assert_eq!(next.before.param(), ("beforeOrdinal", json!(102)));
    all.begin_older(&key());
    all.apply_older(&key(), &next, Ok(incoming));
    let chat = all.of(&key()).unwrap();
    assert!(
        chat.messages
            .iter()
            .map(|row| row.ordinal)
            .eq((2..=401).map(Some))
    );
}

#[test]
fn simple_history_shares_the_retained_tail_without_moving_the_full_claim() {
    let mut chat = chat(401);
    chat.simple.messages = chat.messages.drain(..201).collect();
    chat.simple.next = Some(Before::Cursor("simple cursor".into()));
    chat.held = Held::of(&chat.messages, Some("v1"));
    assert!(chat.cut_history());
    assert_eq!(chat.messages.len(), 200);
    assert_eq!(chat.simple.messages.len(), 100);
    assert_eq!(chat.simple.messages[0].ordinal, Some(102));
    assert_eq!(chat.simple.next, Some(Before::Ordinal(102)));
    assert_eq!(chat.held.unwrap().floor(), "m202");
}

#[test]
fn a_rewrite_already_in_flight_cannot_publish_a_missing_anchor_after_the_cut() {
    let mut chat = chat(401);
    assert!(chat.cut_history());
    let mut dropped = rows(101, 101);
    dropped[0].ordinal = None;
    chat.apply(Update::Rewritten(dropped));
    assert!(chat.held.as_ref().unwrap().watched_floor.rereading());
    assert!(
        chat.messages
            .iter()
            .map(|row| row.ordinal)
            .eq((102..=401).map(Some))
    );
}

/// A chat held by one reader and reserved, with `len` messages.
fn reserved(len: u64) -> Transcripts {
    let mut all = Transcripts::default();
    all.by.insert(key(), chat(len));
    all.acquire(&key(), false);
    all.reserve(&key());
    all
}

fn first_row(all: &Transcripts) -> &str {
    &all.of(&key()).unwrap().messages[0].message_id
}

#[test]
fn a_reserved_chat_keeps_its_oldest_message_through_release_and_cuts() {
    let mut all = reserved(401);
    assert!(!all.needs_cut(&key()));
    assert!(!all.cut_if_large(&key()));
    let at = all.release(&key()).expect("the last reader let it go");
    assert_eq!(first_row(&all), "m1");
    // Being let go still closes what it watched, as for any other chat.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let task = runtime.spawn(std::future::pending::<()>());
    let (shown, mut hears) = tokio::sync::watch::channel(true);
    let reading = Reading::new(task.abort_handle(), shown, None);
    all.by.get_mut(&key()).unwrap().follow = Some(Box::new(reading));
    all.hide_if_still_let_go(&key(), at);
    assert!(!*hears.borrow_and_update());
    all.stop_if_still_let_go(&key(), at);
    assert!(all.of(&key()).unwrap().follow.is_none());
    assert_eq!(first_row(&all), "m1");
    // Its claim still names the oldest message it holds.
    assert_eq!(all.of(&key()).unwrap().held.as_ref().unwrap().floor(), "m1");

    // Shown again before the reservation ends, it is a shown chat: cut only
    // once its reader rests at its end.
    all.acquire(&key(), false);
    assert!(!all.unreserve(&key()));
    assert_eq!(first_row(&all), "m1");
    assert!(all.needs_cut(&key()));
}

#[test]
fn ending_a_reservation_nobody_returned_to_cuts_the_chat() {
    let mut all = reserved(401);
    all.release(&key());
    assert!(all.unreserve(&key()));
    assert_eq!(first_row(&all), "m102");
    assert_eq!(all.reserved().count(), 0);
    assert!(!all.unreserve(&key()), "only once");
}

#[test]
fn reserved_chats_are_not_forgotten_and_take_no_other_chats_place() {
    let mut all = reserved(401);
    all.release(&key());
    let other = |i: usize| -> Key { ("broca".into(), format!("other{i:03}")) };
    for i in 0..KEPT + 3 {
        all.acquire(&other(i), false);
        all.release(&other(i));
    }
    assert_eq!(first_row(&all), "m1");
    assert_eq!(all.by.len(), KEPT + 1, "as many others as without it");
    assert!(all.of(&other(2)).is_none() && all.of(&other(3)).is_some());
    // Let go longest ago of all, it goes first once it isn't reserved.
    all.unreserve(&key());
    assert!(all.of(&key()).is_none());
}

#[test]
fn a_reservation_ends_with_the_chat_it_kept() {
    // The computer it was read from went, or its owner refused the read.
    let mut all = reserved(401);
    all.release(&key());
    all.forget(&key());
    assert_eq!(all.reserved().count(), 0);
    all.reserve(&key());
    assert_eq!(all.reserved().count(), 0, "nothing is held to reserve");
    // The same session read again is another copy, kept as any other.
    all.by.insert(key(), chat(401));
    all.acquire(&key(), false);
    all.release(&key());
    assert_eq!(first_row(&all), "m102");
}
