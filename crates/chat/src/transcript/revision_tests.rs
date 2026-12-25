use super::*;

fn chat_page(id: &str, ordinal: u64) -> Page {
    let body = serde_json::json!({"result": {
        "messages":[{"messageId":id, "ordinal":ordinal, "role":"assistant",
                     "parts":[{"type":"text", "text":id}]}],
        "nextBeforeOrdinal":ordinal,
    }});
    page(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn pending_history() -> (Transcripts, Key, OlderRequest) {
    let key = ("broca".into(), "chat".into());
    let mut all = Transcripts::default();
    all.apply_test(&key, Update::Readable(Readable::Ready));
    all.apply_test(&key, Update::Page(chat_page("latest", 70)));
    let request = all.older_request(&key).unwrap();
    all.begin_older(&key);
    (all, key, request)
}

#[test]
fn a_replaced_history_drops_the_old_page_even_if_the_cursor_is_unchanged() {
    let (mut all, key, request) = pending_history();
    let fresh = chat_page("cleaned", 70);
    all.apply_test(
        &key,
        Update::Replaced(fresh.messages.clone(), fresh.before.clone()),
    );
    all.apply_older(&key, &request, Ok(chat_page("obsolete", 15)));
    let held = all.of(&key).unwrap();
    assert_eq!(held.messages, fresh.messages);
    assert_eq!(held.older, fresh.before);
    let next = all.older_request(&key).unwrap();
    all.begin_older(&key);
    all.apply_older(&key, &next, Ok(chat_page("earlier", 16)));
    assert_eq!(all.of(&key).unwrap().messages[0].message_id, "earlier");
}

#[test]
fn a_new_page_releases_paging_without_waiting_for_the_obsolete_read() {
    let (mut all, key, request) = pending_history();
    all.apply_test(&key, Update::Page(chat_page("fresh", 80)));
    let next = all.older_request(&key).expect("new history can page back");
    assert_eq!(next.before, Before::Ordinal(80));
    all.begin_older(&key);
    all.apply_older(
        &key,
        &request,
        Err("error from the previous history".into()),
    );
    let held = all.of(&key).unwrap();
    assert!(held.reading_older && held.older_error.is_none());
    all.apply_older(&key, &next, Ok(chat_page("earlier", 25)));
    assert_eq!(all.of(&key).unwrap().older, Some(Before::Ordinal(25)));
}

#[test]
fn a_replacement_waiting_for_wakes_never_pages_from_the_superseded_cursor() {
    let (mut all, key, request) = pending_history();
    let mut old = chat_page("earlier", 15);
    old.messages[0].role = Role::User;
    all.apply_older(&key, &request, Ok(old));
    let retired = all.begin_wakes(&key, Instant::now()).unwrap();
    assert_eq!(retired.message_ids, ["earlier"]);

    let mut fresh = chat_page("changed", 80);
    fresh.messages[0].role = Role::User;
    all.apply_test(
        &key,
        Update::Replaced(fresh.messages.clone(), fresh.before.clone()),
    );
    assert!(all.older_request(&key).is_none());
    assert!(all.simple_request(&key).is_none());
    let replacement = all.begin_wakes(&key, Instant::now()).unwrap();
    assert_eq!(replacement.message_ids, ["changed"]);
    all.apply_wakes(&key, &retired, Ok(Default::default()), Instant::now());
    assert_eq!(all.of(&key).unwrap().messages[0].message_id, "latest");
    all.apply_wakes(&key, &replacement, Ok(Default::default()), Instant::now());
    assert_eq!(all.of(&key).unwrap().messages, fresh.messages);
    assert_eq!(all.older_request(&key).unwrap().before, Before::Ordinal(80));
    assert!(all.simple_request(&key).is_some());
}

#[test]
fn an_append_keeps_paging_but_a_rewrite_discards_the_in_flight_page() {
    let (mut all, key, request) = pending_history();
    all.apply_test(&key, Update::Turns(chat_page("more", 71).messages));
    all.apply_older(&key, &request, Ok(chat_page("prior", 55)));
    assert_eq!(all.of(&key).unwrap().messages[0].message_id, "prior");
    let older = all.older_request(&key).unwrap();
    all.begin_older(&key);
    all.apply_test(&key, Update::Rewritten(chat_page("more", 71).messages));
    all.apply_older(&key, &older, Ok(chat_page("obsolete", 9)));
    let held = all.of(&key).unwrap();
    assert_eq!(held.messages.len(), 3);
    assert_eq!(held.messages[0].message_id, "prior");
    assert_eq!(all.older_request(&key).unwrap().before, Before::Ordinal(55));
}

fn revisions(held: &Transcript) -> (u64, u64) {
    (held.revision(), held.content_revision())
}

fn content_moved(before: (u64, u64), held: &Transcript) {
    assert_ne!(held.revision(), before.0);
    assert_ne!(held.content_revision(), before.1);
}

#[test]
fn display_replies_move_revision_without_moving_content_revision() {
    let text = |id: &str, chunk: &str| Frame::Text {
        message_id: id.into(),
        order: Some(0),
        reasoning: false,
        chunk: chunk.into(),
        rich_ui: None,
        reply_method: ReplyMethod::Unknown,
    };
    let block = |id: &str| {
        Frame::Block(Box::new(Announced {
            message_id: id.into(),
            order: 0,
            kind: BlockKind::Text,
            call_id: None,
            tool: None,
        }))
    };
    let mut held = Transcript::default();
    held.apply(Update::Activity(Activity::Busy));
    let content = held.content_revision();
    for frames in [
        vec![block("a"), text("a", "First ")],
        vec![text("a", "reply.")],
        vec![Frame::End],
        vec![block("b"), text("b", "Second reply.")],
    ] {
        let revision = held.revision();
        held.apply(Update::Display(Display::frames(frames)));
        assert_ne!(held.revision(), revision);
        assert_eq!(
            held.content_revision(),
            content,
            "display frames are not stored content"
        );
    }
    assert_eq!(held.live.as_ref().unwrap().blocks[0].text, "Second reply.");
    assert_eq!(held.finished[0].blocks[0].text, "First reply.");
    let revision = held.revision();
    held.apply(Update::Unwatched);
    // They stay for a while, in case the chat is shown again at once.
    assert!(held.live.is_some() && !held.finished.is_empty());
    assert_ne!(held.revision(), revision);
    assert_eq!(held.content_revision(), content);
    let revision = held.revision();
    held.stop();
    assert_ne!(held.revision(), revision);
    assert_eq!(held.content_revision(), content);
}

#[test]
fn messages_and_run_and_chat_state_move_both_revisions() {
    let mut held = Transcript::default();
    let a_page = page(fixture_bytes!("phone-reader-simple-v1/01-newest-page.json")).unwrap();
    let rows = a_page.messages.clone();
    for update in [
        Update::Readable(Readable::Ready),
        Update::Page(a_page),
        Update::Turns(rows.clone()),
        Update::Rewritten(rows.clone()),
        Update::Replaced(rows, None),
        Update::Run(LastRun {
            state: "active".into(),
            ..LastRun::default()
        }),
        Update::Activity(Activity::Busy),
        Update::Failed("disconnected".into()),
    ] {
        let before = revisions(&held);
        held.apply(update);
        content_moved(before, &held);
    }
    let before = revisions(&held);
    let mut reread = Transcript::default();
    reread.apply(Update::Failed("disconnected".into()));
    content_moved(before, &reread);
}

#[test]
fn older_and_simple_reads_move_both_revisions() {
    let key = ("broca".into(), "chat".into());
    for simple in [false, true] {
        for fails in [false, true] {
            let mut chats = Transcripts::default();
            let mut newest =
                page(fixture_bytes!("phone-reader-simple-v1/01-newest-page.json")).unwrap();
            newest.before = Some(Before::Ordinal(1_000));
            chats.apply_test(&key, Update::Page(newest));
            chats.apply_test(&key, Update::Readable(Readable::Ready));
            let result = if fails {
                Err("unavailable".into())
            } else {
                page(fixture_bytes!(
                    "phone-reader-simple-v1/02-older-past-the-bound.json"
                ))
            };
            let before = revisions(chats.of(&key).unwrap());
            if simple {
                let asked = chats.simple_request(&key).unwrap();
                chats.begin_simple(&key);
                content_moved(before, chats.of(&key).unwrap());
                let before = revisions(chats.of(&key).unwrap());
                chats.apply_simple(&key, &asked, result);
                content_moved(before, chats.of(&key).unwrap());
            } else {
                let asked = chats.older_request(&key).unwrap();
                chats.begin_older(&key);
                content_moved(before, chats.of(&key).unwrap());
                let before = revisions(chats.of(&key).unwrap());
                chats.apply_older(&key, &asked, result);
                content_moved(before, chats.of(&key).unwrap());
            }
        }
    }
}

#[test]
fn publishing_wakes_and_notice_records_moves_both_revisions() {
    let key = ("broca".into(), "chat".into());
    let mut chats = Transcripts::with_notice_records(true);
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    let before = revisions(chats.of(&key).unwrap());
    chats.apply_test(
        &key,
        Update::Page(
            page(fixture_bytes!(
                "phone-reader-simple-hand-off-v6/02-full-page.json"
            ))
            .unwrap(),
        ),
    );
    assert_eq!(
        revisions(chats.of(&key).unwrap()),
        before,
        "the page is waiting for its records"
    );
    let now = Instant::now();
    let asked = chats.begin_wakes(&key, now).unwrap();
    let records = super::super::wake::decode_records(fixture_bytes!(
        "phone-reader-simple-hand-off-v6/03-hand-off-records.json"
    ))
    .unwrap();
    chats.apply_wakes(&key, &asked, Ok(records), now);
    let held = chats.of(&key).unwrap();
    content_moved(before, held);
    assert!(held.wakes.contains_key("m3"));
    assert!(held.notice_records["m3"].is_some());
}

#[test]
fn notices_riding_calls_move_both_revisions_only_when_they_change() {
    let key = ("broca".into(), "chat".into());
    let calls = vec!["ck_one".into()];
    let mut chats = Transcripts::default();
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    let before = revisions(chats.of(&key).unwrap());
    let read = || {
        super::super::notices::decode(
            br#"{"result":{"calls":{"ck_one":[{"sender":"magic-context","text":"A notice"}]}}}"#,
        )
    };
    chats.apply_notices(&key, &calls, read());
    content_moved(before, chats.of(&key).unwrap());
    let before = revisions(chats.of(&key).unwrap());
    chats.apply_notices(&key, &calls, read());
    assert_eq!(revisions(chats.of(&key).unwrap()), before);
    chats.apply_notices(&key, &calls, Ok(HashMap::new()));
    content_moved(before, chats.of(&key).unwrap());
}
