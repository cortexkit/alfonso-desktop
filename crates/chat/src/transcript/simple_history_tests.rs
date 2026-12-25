use super::through::Reading;
use super::*;

const NEWEST: &[u8] = fixture_bytes!("phone-reader-simple-v5/01-newest-page.json");

fn loading() -> Transcripts {
    let mut all = Transcripts::default();
    assert!(all.acquire(&key(), true).is_some());
    all
}

fn full_page() -> Page {
    page(
        br#"{"result":{"messages":[
        {"messageId":"m1707","ordinal":1707,"role":"assistant","parts":[]},
        {"messageId":"full-work","ordinal":1720,"role":"assistant","parts":[]}
    ],"nextBeforeOrdinal":1707,"version":"history:7:incarnation:inc-a"}}"#,
    )
    .unwrap()
}

#[test]
fn simple_newest_keeps_only_older_rows_and_reads_on_from_its_cursor() {
    let mut all = loading();
    let asked = all
        .simple_newest_request(&key())
        .expect("Simple can read while full is out");
    let mut sent = simple_params(&key(), &asked);
    let mut recorded: Value = serde_json::from_slice(fixture_bytes!(
        "phone-reader-simple-v5/01-newest-page.request.json"
    ))
    .unwrap();
    // This recording predates the running call. The Simple view's newest
    // page now asks for it too, as `phone-reader-running-v2` records.
    recorded["params"]["acceptRunning"] = true.into();
    assert_eq!(sent["limit"], PAGE);
    sent["limit"] = recorded["params"]["limit"].clone();
    assert_eq!(
        sent, recorded["params"],
        "the newest request has no paging position"
    );
    all.begin_simple(&key());
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    let full = full_page();
    all.apply_test(&key(), Update::Page(full.clone()));
    assert!(
        all.simple_request(&key()).is_none(),
        "the newest Simple read is still out"
    );
    all.apply_simple(&key(), &asked, page(NEWEST));
    release_wakes(&mut all);

    assert_eq!(
        simple_ids(&all),
        ["m1704", "m1706"],
        "only rows older than the full page survive"
    );
    let held = all.of(&key()).unwrap();
    assert_eq!(held.messages, full.messages);
    assert!(held.simple.seeded && !held.simple.at_start);
    assert!(all.simple_newest_request(&key()).is_none());
    assert_eq!(
        all.simple_request(&key()).unwrap().before,
        Some(Before::Ordinal(1313))
    );
}

#[test]
fn simple_newest_with_nothing_visible_reaches_the_start() {
    let mut all = loading();
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    all.apply_test(&key(), Update::Page(full_page()));
    let asked = all.simple_newest_request(&key()).unwrap();
    let empty = page(fixture_bytes!(
        "phone-reader-simple-v5/11-nothing-visible.json"
    ))
    .unwrap();
    assert_eq!(empty.empty_reason.as_deref(), Some("nothing_visible"));
    all.begin_simple(&key());
    all.apply_simple(&key(), &asked, Ok(empty));
    let held = all.of(&key()).unwrap();
    assert_eq!(
        held.state,
        State::Live,
        "the Simple result must not replace the full state"
    );
    assert!(held.simple.messages.is_empty());
    assert!(
        held.simple.at_start,
        "nothing visible at the start is still the start"
    );
    assert!(all.simple_request(&key()).is_none());
    assert!(all.simple_newest_request(&key()).is_none());
}

#[test]
fn simple_newest_answered_first_drops_full_copies_by_message_id() {
    let mut all = loading();
    let asked = all.simple_newest_request(&key()).unwrap();
    all.begin_simple(&key());
    all.apply_simple(&key(), &asked, page(NEWEST));
    assert_eq!(all.of(&key()).unwrap().state, State::Loading);
    assert!(all.simple_newest_request(&key()).is_none());

    let mut full = full_page();
    // The same id on the full page wins even if its ordinal differs.
    full.messages[0].message_id = "m1704".into();
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    all.apply_test(&key(), Update::Page(full));
    release_wakes(&mut all);
    assert_eq!(
        simple_ids(&all),
        ["m1706"],
        "the later full page owns m1704"
    );
    assert_eq!(
        all.simple_request(&key()).unwrap().before,
        Some(Before::Ordinal(1313))
    );
}

#[test]
fn simple_newest_answer_sent_before_a_resync_is_dropped() {
    let mut all = loading();
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    all.apply_test(&key(), Update::Page(full_page()));
    let asked = all.simple_newest_request(&key()).unwrap();
    all.begin_simple(&key());
    all.apply_test(&key(), Update::Rewritten(full_page().messages));
    all.apply_simple(&key(), &asked, page(NEWEST));
    release_wakes(&mut all);
    assert!(
        simple_ids(&all).is_empty(),
        "the resync superseded the Simple answer"
    );
    assert!(
        all.simple_newest_request(&key()).is_some(),
        "a fresh Simple read can go out"
    );
}

fn sample(name: &str) -> Vec<u8> {
    match name {
        "01" => fixture_bytes!("phone-reader-simple-v1/01-newest-page.json").to_vec(),
        "02" => fixture_bytes!("phone-reader-simple-v1/02-older-past-the-bound.json").to_vec(),
        "02-request" => {
            fixture_bytes!("phone-reader-simple-v1/02-older-past-the-bound.request.json").to_vec()
        }
        "03" => fixture_bytes!("phone-reader-simple-v1/03-older-to-the-start.json").to_vec(),
        _ => unreachable!("{name}"),
    }
}

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// A chat holding the full history's newest messages, `from` on, with
/// an older page to read: what the Chat tab starts from.
fn held_from(from: u64) -> Transcripts {
    let mut all = Transcripts::default();
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    let template = page(&sample("01")).unwrap().messages[0].clone();
    let messages = (from..from + 3)
        .map(|ordinal| {
            let mut row = template.clone();
            row.message_id = format!("held_{ordinal}");
            row.ordinal = Some(ordinal);
            row
        })
        .collect();
    all.apply_test(
        &key(),
        Update::Replaced(messages, Some(Before::Ordinal(from))),
    );
    release_wakes(&mut all);
    all
}

/// Rows wait for their wake records; these chats have none.
fn release_wakes(all: &mut Transcripts) {
    while let Some(wakes) = all.begin_wakes(&key(), Instant::now()) {
        all.apply_wakes(&key(), &wakes, Ok(Default::default()), Instant::now());
    }
}

/// Applies a Simple page as the app does, releasing the wake lookup it
/// waits on with no records.
fn read(all: &mut Transcripts, name: &str) -> SimpleRequest {
    let asked = all.simple_request(&key()).expect("a Simple read is due");
    all.begin_simple(&key());
    assert!(all.simple_request(&key()).is_none(), "one read at a time");
    all.apply_simple(&key(), &asked, page(&sample(name)));
    release_wakes(all);
    asked
}

fn simple_ids(all: &Transcripts) -> Vec<String> {
    let held = all.of(&key()).unwrap();
    held.simple
        .messages
        .iter()
        .map(|m| m.message_id.clone())
        .collect()
}

#[test]
fn audit_simple_v2_pages_back_through_an_empty_page_to_the_start() {
    let mut all = held_from(1800);
    for (before, body) in [
        (
            1800,
            fixture_bytes!("phone-reader-simple-v5/01-newest-page.json").as_slice(),
        ),
        (
            1313,
            fixture_bytes!("phone-reader-simple-v5/02-older-past-the-bound.json").as_slice(),
        ),
        (
            113,
            fixture_bytes!("phone-reader-simple-v5/03-older-to-the-start.json").as_slice(),
        ),
    ] {
        let asked = all.simple_request(&key()).unwrap();
        let params = simple_params(&key(), &asked);
        assert_eq!(params["beforeOrdinal"], before);
        assert_eq!(params["view"], "simple");
        assert!(params.get("acceptHeldCopy").is_none());
        let page = page(body).unwrap();
        assert_eq!(
            page.version.as_deref(),
            Some("history:7:incarnation:inc-a:simple:3")
        );
        assert_eq!(page.held_copy, None);
        if before == 1313 {
            assert!(page.messages.is_empty());
            assert_eq!(page.before, Some(Before::Ordinal(113)));
        }
        all.begin_simple(&key());
        all.apply_simple(&key(), &asked, Ok(page));
        release_wakes(&mut all);
    }
    assert_eq!(
        simple_ids(&all),
        ["m1", "m1704", "m1706", "m1707", "m1709", "m1711"]
    );
    assert!(all.of(&key()).unwrap().simple.at_start);
    assert_eq!(all.of(&key()).unwrap().messages.len(), 3);
    assert!(all.simple_request(&key()).is_none());
}

/// Reads go back from the oldest message held, on from where each
/// stopped, through a read that finds nothing, to the chat's start; the
/// messages held, which the Transcript tab draws, don't change.
#[test]
fn the_chat_tab_reads_back_through_the_simple_view_to_the_start() {
    let mut all = held_from(1400);
    let first = read(&mut all, "01");
    assert_eq!(first.before, Some(Before::Ordinal(1400)));
    assert_eq!(
        simple_ids(&all),
        ["m1304", "m1306", "m1307", "m1309", "m1311"]
    );
    let second = read(&mut all, "02");
    assert_eq!(second.before, Some(Before::Ordinal(1213)));
    let held = all.of(&key()).unwrap();
    assert!(!held.simple.at_start, "an empty page short of the start");
    assert_eq!(held.simple.reads, 2);
    let third = read(&mut all, "03");
    assert_eq!(third.before, Some(Before::Ordinal(213)));
    assert_eq!(
        simple_ids(&all),
        ["m1", "m1304", "m1306", "m1307", "m1309", "m1311"]
    );
    let held = all.of(&key()).unwrap();
    assert!(held.simple.at_start);
    assert_eq!(held.messages.len(), 3, "the full chat's messages stay");
    assert!(
        all.simple_request(&key()).is_none(),
        "nothing before the start"
    );
}

/// The request is the full stream's read with `view: "simple"`, as the
/// sample's, at the app's own page size.
#[test]
fn a_simple_read_asks_for_the_view_from_its_place() {
    let asked = SimpleRequest {
        before: Some(Before::Ordinal(1213)),
        generation: 0,
        history_cut: 0,
        simple_cut: 0,
    };
    let mut sent = simple_params(&key(), &asked);
    let recorded: Value = serde_json::from_slice(&sample("02-request")).unwrap();
    assert_eq!(sent["limit"], PAGE);
    sent["limit"] = recorded["params"]["limit"].clone();
    assert_eq!(sent, recorded["params"]);
}

/// Rows already held, as when the Transcript tab read further back, go
/// before nothing twice; reading on starts from the lower place.
#[test]
fn simple_rows_already_held_are_not_repeated() {
    let mut all = held_from(1306);
    read(&mut all, "01");
    assert_eq!(simple_ids(&all), ["m1304"]);
    all.by.get_mut(&key()).unwrap().simple.next = Some(Before::Ordinal(1500));
    let asked = all.simple_request(&key()).unwrap();
    assert_eq!(asked.before, Some(Before::Ordinal(1306)));
}

/// A failed read can be asked again from the same place, as an older
/// page can: whether to try again is the pane's to decide. The failure
/// is kept until a read goes through, and a newest page read anew
/// starts the Simple history over.
#[test]
fn a_failed_simple_read_can_be_asked_again_and_a_new_page_starts_over() {
    let mut all = held_from(1400);
    let asked = all.simple_request(&key()).unwrap();
    all.begin_simple(&key());
    all.apply_simple(
        &key(),
        &asked,
        Err("Chat Views didn't answer in time".into()),
    );
    let held = all.of(&key()).unwrap();
    assert!(held.simple.error.is_some() && !held.simple.reading);
    assert_eq!(
        all.simple_request(&key()),
        Some(asked),
        "the failed read is asked again from where it was"
    );
    let mut newest = page(&sample("01")).unwrap();
    newest.before = Some(Before::Ordinal(1213));
    all.apply_test(&key(), Update::Page(newest));
    release_wakes(&mut all);
    assert_eq!(all.of(&key()).unwrap().simple, SimpleHistory::default());
    assert!(all.simple_request(&key()).is_some());
}

/// A follow that starts again while a Simple read is out drops that
/// read's answer, which carries the earlier follow's generation. The
/// read is no longer out, so the next one can go; otherwise the chat
/// would never read further back.
#[test]
fn a_follow_started_again_lets_the_next_simple_read_go() {
    let mut all = held_from(1400);
    let asked = all.simple_request(&key()).unwrap();
    all.begin_simple(&key());
    assert!(all.simple_request(&key()).is_none(), "a read is out");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (shown, _watching) = tokio::sync::watch::channel(true);
    all.begin_follow(
        &key(),
        Reading::new(runtime.spawn(async {}).abort_handle(), shown, None),
    );
    all.apply_simple(&key(), &asked, page(&sample("01")));
    release_wakes(&mut all);
    assert!(simple_ids(&all).is_empty(), "the stale answer is dropped");
    assert_eq!(
        all.simple_request(&key()).and_then(|again| again.before),
        Some(Before::Ordinal(1400)),
        "the read goes again from where the dropped one was"
    );
}
