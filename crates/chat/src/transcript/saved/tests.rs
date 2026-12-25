use super::*;

/// A host's note of a known kind keeps its kind through a saved chat,
/// so a reopened chat says what happened, as a fresh read does.
#[test]
fn a_host_note_keeps_its_kind_when_saved() {
    use crate::transcript::HostNote;
    for note in [HostNote::Interrupted, HostNote::ContinuedAfterOutputLimit] {
        let json = serde_json::to_string(&SavedPart::of(&Part::HostNote(note))).unwrap();
        let back: SavedPart = serde_json::from_str(&json).unwrap();
        assert_eq!(back.into_part(), Part::HostNote(note), "{json}");
    }
}

#[test]
fn a_claim_from_before_part_positions_never_resumes_a_sparse_reply() {
    let page = super::super::page(fixture_bytes!(
        "phone-reader-ordered-v6/openai-responses-no-summary-page.json"
    ))
    .unwrap();
    let held = Transcript {
        held: Held::from_page(&page),
        messages: page.messages,
        ..Transcript::default()
    };
    assert!(held.held.is_some());
    assert_eq!(held.messages[0].orders, [Some(1), Some(2)]);
    let bytes = contents(&key(), &held, false).unwrap();
    let mut old: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    old["format"] = 23.into();
    assert_eq!(
        old["messages"][0].as_object_mut().unwrap().remove("orders"),
        Some(serde_json::json!([1, 2]))
    );
    let old = read(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert!(old.is_none(), "the old claim would bypass a fresh page");
    let mut reopened = Transcripts::default();
    restore(&mut reopened, vec![read(&bytes).unwrap().unwrap()]);
    let chat = reopened.of(&key()).unwrap();
    assert_eq!(chat.held, held.held);
    assert_eq!(chat.messages[0].orders, [Some(1), Some(2)]);
}

#[test]
fn a_restored_transcript_has_its_own_content_revision() {
    let page = super::super::page(fixture_bytes!(
        "phone-reader-held-copy-v3/07-full-newest-page.json"
    ))
    .unwrap();
    let held = Transcript {
        held: Held::from_page(&page),
        messages: page.messages,
        ..Transcript::default()
    };
    let contents = contents(&key(), &held, false).unwrap();
    let reopen = || {
        serde_json::from_slice::<Saved>(&contents)
            .unwrap()
            .into_transcript(1)
    };
    let first = reopen().content_revision();
    assert_ne!(
        first, 0,
        "restored messages are already held before the first live update"
    );
    assert_ne!(first, reopen().content_revision());
}

#[test]
fn hand_off_marks_and_words_round_trip_in_saved_chats() {
    let page = super::super::page(fixture_bytes!(
        "phone-reader-simple-hand-off-v6/02-full-page.json"
    ))
    .unwrap();
    let records = crate::wake::decode_records(fixture_bytes!(
        "phone-reader-simple-hand-off-v6/03-hand-off-records.json"
    ))
    .unwrap();
    let held = Transcript {
        held: Held::from_page(&page),
        messages: page.messages,
        notice_records: records
            .notices
            .unwrap()
            .into_iter()
            .map(|(id, record)| (id, Some(record)))
            .collect(),
        ..Transcript::default()
    };
    let saved: Saved = serde_json::from_slice(&contents(&key(), &held, true).unwrap()).unwrap();
    assert_eq!(saved.format, FORMAT);
    let reopened = saved.into_transcript(7);
    let marks: Vec<_> = reopened
        .messages
        .iter()
        .filter(|row| row.marks.hand_off)
        .collect();
    assert_eq!(
        marks.iter().map(|row| row.ordinal).collect::<Vec<_>>(),
        [Some(3), Some(7)]
    );
    assert_eq!(
        reopened.hand_off_words(marks[0]),
        Some("Is the release ready to tag?")
    );
    assert_eq!(reopened.hand_off_words(marks[1]), None);
}

#[test]
fn runner_entries_fallback_reasons_and_host_frames_round_trip_in_saved_chats() {
    let pages: [&[u8]; 3] = [
        fixture_bytes!("phone-reader-runner-entry-v1/01-newest-page.json"),
        fixture_bytes!("phone-reader-fallback-reason-v2/01-newest-page.json"),
        fixture_bytes!("phone-reader-host-frames-v2/01-newest-page.json"),
    ];
    for bytes in pages {
        let page = super::super::page(bytes).unwrap();
        let held = Transcript {
            held: Held::from_page(&page),
            messages: page.messages,
            ..Transcript::default()
        };
        let saved: Saved =
            serde_json::from_slice(&contents(&key(), &held, false).unwrap()).unwrap();
        assert_eq!(saved.format, FORMAT);
        assert_eq!(saved.into_transcript(7).messages, held.messages);
    }
}

#[test]
fn a_format_16_chat_is_read_fresh_to_recover_runner_facts() {
    let old = br#"{
        "format":16, "harness":"broca", "session":"s",
        "held":{"floor":"m1", "newest":"m1", "version":"v"},
        "messages":[{
            "id":"m1", "ordinal":1, "role":"assistant", "parts":[],
            "model_fallback":{"requested":"first", "answered":"second"}
        }]
    }"#;
    let parsed: Saved = serde_json::from_slice(old).unwrap();
    assert!(parsed.held.is_some());
    assert_eq!(parsed.messages[0].runner_entry, None);
    assert_eq!(
        parsed.messages[0].model_fallback.as_ref().unwrap().reason,
        None
    );
    assert!(read(old).unwrap().is_none());
}

#[test]
fn audit_held_copy_survives_a_saved_chat_and_format_14_is_read_fresh() {
    let page = super::super::page(fixture_bytes!(
        "phone-reader-held-copy-v3/07-full-newest-page.json"
    ))
    .unwrap();
    let held = Transcript {
        held: Held::from_page(&page),
        older: page.before,
        messages: page.messages,
        ..Transcript::default()
    };
    let bytes = contents(&key(), &held, false).unwrap();
    let mut old: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(old["format"], FORMAT);
    assert_eq!(old["held"]["heldCopy"], "c560d9cd50f0570727da417cd6dccedb1");
    old["format"] = 14.into();
    old["held"].as_object_mut().unwrap().remove("heldCopy");
    assert!(read(&serde_json::to_vec(&old).unwrap()).unwrap().is_none());
    let saved = vec![read(&bytes).unwrap().unwrap()];
    let mut reopened = Transcripts::default();
    restore(&mut reopened, saved);
    let reopened = reopened.of(&key()).unwrap();
    assert_eq!(reopened.held, held.held);
    assert_eq!(reopened.messages, held.messages);
}

#[test]
fn wake_saved_records_and_absences_need_no_reread() {
    use super::super::super::wake::{self, sample};
    let mut all = Transcripts::default();
    all.apply_test(
        &key(),
        super::super::Update::Readable(super::super::Readable::Ready),
    );
    all.apply_test(
        &key(),
        super::super::Update::Page(super::super::page(&sample("01-page.json")).unwrap()),
    );
    assert!(
        take_changed(&mut all).is_empty(),
        "a held page must not save its future claim"
    );
    let asked = all.begin_wakes(&key(), std::time::Instant::now()).unwrap();
    all.apply_wakes(
        &key(),
        &asked,
        Ok(wake::decode_records(&sample("02-wake-records.json")).unwrap()),
        std::time::Instant::now(),
    );
    let writes = take_changed(&mut all);
    assert_eq!(writes.len(), 1);
    let saved: Saved = serde_json::from_slice(&writes[0].1).unwrap();
    assert_eq!(saved.format, FORMAT);
    let mut reopened = Transcripts::default();
    restore(&mut reopened, vec![saved]);
    assert_eq!(
        reopened.of(&key()).unwrap().wakes,
        all.of(&key()).unwrap().wakes
    );
    assert_eq!(
        reopened.of(&key()).unwrap().messages,
        all.of(&key()).unwrap().messages
    );
    reopened.apply_test(
        &key(),
        super::super::Update::Page(super::super::page(&sample("01-page.json")).unwrap()),
    );
    assert!(
        reopened
            .begin_wakes(&key(), std::time::Instant::now())
            .is_none()
    );
    assert_eq!(reopened.of(&key()).unwrap().wakes["msg_4"], None);
    assert_eq!(
        reopened.of(&key()).unwrap().wakes["msg_1"]
            .as_ref()
            .unwrap()
            .items
            .len(),
        7
    );
}

#[test]
fn model_fallback_tagged_rows_survive_saved_chat_round_trip() {
    let page = super::super::page(fixture_bytes!(
        "phone-reader-host-notes-v2/01-page-host-notes.json"
    ))
    .unwrap();
    let held = Transcript {
        messages: page.messages,
        ..Transcript::default()
    };
    let bytes = contents(&key(), &held, false).unwrap();
    let saved: Saved = serde_json::from_slice(&bytes).unwrap();
    let back = saved.into_transcript(7);
    assert!(back.messages[4].model_fallback.is_some());
    assert!(back.messages[5].model_fallback.is_none());
    assert!(back.messages[6].model_fallback.is_some());
    assert_eq!(back.messages, held.messages);
}

fn message(id: &str, ordinal: u64, parts: Vec<Part>) -> Message {
    Message {
        message_id: id.into(),
        ordinal: Some(ordinal),
        role: Role::Assistant,
        reply_method: Default::default(),
        parts,
        created_at_ms: Some(5),
        client_message_id: None,
        marks: Default::default(),
        rich_ui: None,
        error: None,
        model_fallback: None,
        runner_entry: None,
        host_frames: Vec::new(),
        orders: Vec::new(),
    }
}

fn key() -> Key {
    ("opencode".into(), "ses_saved".into())
}

#[test]
fn a_closing_part_stays_distinct_from_an_ordinary_empty_part_in_the_cache() {
    for part in [Part::ClosingOnly, Part::Text(String::new())] {
        let bytes = serde_json::to_vec(&SavedPart::of(&part)).unwrap();
        let saved: SavedPart = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.into_part(), part);
    }
}

#[test]
fn unreadable_parts_round_trip_in_the_saved_chat_format() {
    let held = Transcript {
        messages: vec![message("m1", 1, vec![Part::Unreadable])],
        ..Transcript::default()
    };
    let bytes = contents(&key(), &held, false).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    // The marker needs no format of its own: it saves in the current one.
    assert_eq!(json["format"], FORMAT);
    assert_eq!(
        json["messages"][0]["parts"][0],
        serde_json::json!({
            "kind": "other", "part_type": "unreadable"
        })
    );
    let saved: Saved = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved.into_transcript(7).messages, held.messages);
}

#[test]
fn unreadable_parts_saved_as_other_by_older_builds_load_as_markers() {
    let saved: SavedPart =
        serde_json::from_str(r#"{"kind":"other","part_type":"unreadable"}"#).unwrap();
    assert_eq!(saved.into_part(), Part::Unreadable);
    assert_eq!(
        SavedPart::Other {
            part_type: "patch".into()
        }
        .into_part(),
        Part::Other("patch".into())
    );
}

#[test]
fn a_saved_chat_reads_back_as_it_was_held() {
    let held = Transcript {
        messages: vec![
            message("m1", 1, vec![Part::Text("Hello".into())]),
            Message {
                error: Some(crate::transcript::MessageError {
                    name: "APIError".into(),
                    message: "Overloaded".into(),
                    status_code: Some(529),
                    is_retryable: Some(true),
                }),
                ..message("m1b", 1, Vec::new())
            },
            Message {
                role: Role::Other("system".into()),
                client_message_id: Some("c1".into()),
                marks: Default::default(),
                rich_ui: None,
                ..message(
                    "m2",
                    2,
                    vec![
                        Part::Reasoning {
                            text: "Thinking".into(),
                            part_key: Some("prt_r".into()),
                        },
                        Part::Injected {
                            text: "Reminder".into(),
                            host_code: None,
                        },
                        Part::Tool {
                            call_id: None,
                            media: Vec::new(),
                            tool: "bash".into(),
                            arguments: Some("{\"command\":\"ls\"}".into()),
                            content: None,
                            arguments_truncated: true,
                            output_bytes: Some(12),
                            status: Some("error".into()),
                            is_error: Some(true),
                            started_at_ms: Some(1_000),
                            finished_at_ms: Some(1_250),
                            unanswered: Some("interrupted".into()),
                            call_key: Some("call_ls".into()),
                            part_key: None,
                            provider_executed: true,
                            schema_pin: None,
                            input: None,
                            input_truncated_fields: Vec::new(),
                        },
                        Part::File {
                            name: Some("shot.png".into()),
                            mime: Some("image/png".into()),
                            bytes: Some(840_503),
                            sha256: Some("ab12".into()),
                            width: Some(1600),
                            height: Some(900),
                            video: None,
                        },
                        Part::File {
                            name: Some("IMG_0043.MOV".into()),
                            mime: Some("video/quicktime".into()),
                            bytes: Some(3535),
                            sha256: Some("cd34".into()),
                            width: None,
                            height: None,
                            video: Some(crate::media::VideoFacts {
                                duration_ms: Some(1000),
                                width: 32,
                                height: 64,
                                codec: "hevc".into(),
                            }),
                        },
                        Part::Other("patch".into()),
                        Part::Message(Box::new(crate::transcript::SayMessage {
                            text: "Build passed.".into(),
                            reply_to: Some(crate::transcript::SayReply {
                                message_id: "m1".into(),
                                quote: Some("Did it pass?".into()),
                                verified: true,
                            }),
                            media: vec![
                                crate::transcript::SayMedia {
                                    kind: "link".into(),
                                    artifact: None,
                                    mime: None,
                                    byte_count: None,
                                    width: None,
                                    height: None,
                                    name: None,
                                    title: Some("Run".into()),
                                    url: Some("https://example.com/run".into()),
                                    ..Default::default()
                                },
                                crate::transcript::SayMedia {
                                    kind: "diff".into(),
                                    artifact: Some("art_5e1f0a2b".into()),
                                    repo: Some(crate::transcript::DiffRepo {
                                        host: Some("github.com".into()),
                                        owner: Some("cortexkit".into()),
                                        name: "occipital".into(),
                                    }),
                                    pr: Some(crate::transcript::PullRequest {
                                        number: 512,
                                        head: Some("a".repeat(40)),
                                    }),
                                    files: vec![crate::transcript::DiffFile {
                                        path: "TEMPLATES.md".into(),
                                        from: Some("ROWS.md".into()),
                                        added: Some(3),
                                        removed: Some(1),
                                        binary: false,
                                    }],
                                    added: Some(3),
                                    removed: Some(1),
                                    ..Default::default()
                                },
                            ],
                            level: Some("chat".into()),
                            call_id: None,
                            call_key: Some("call_say".into()),
                            part_key: Some("4".into()),
                        })),
                    ],
                )
            },
        ],
        older: Some(Before::Cursor("c".into())),
        readable: super::super::Readable::Ready,
        held: Some(Held {
            floor: "m1".into(),
            newest: "m2".into(),
            version: "v".into(),
            copy: None,
            watched_floor: Default::default(),
        }),
        ..Transcript::default()
    };
    let bytes = contents(&key(), &held, false).unwrap();
    let saved: Saved = serde_json::from_slice(&bytes).unwrap();
    let back = saved.into_transcript(7);
    assert_eq!(back.messages, held.messages);
    assert_eq!(back.older, held.older);
    assert_eq!(back.readable, super::super::Readable::Unrecorded);
    assert_eq!(back.held, held.held);
    // It comes back as a kept chat that reads nothing until shown.
    assert_eq!((back.users, back.let_go), (0, Some(7)));
    assert!(back.follow.is_none());
}

#[test]
fn a_chat_too_large_keeps_only_what_its_claim_covers() {
    let long = "x".repeat(MOST_BYTES);
    let held = Transcript {
        messages: vec![
            message("old", 4, vec![Part::Text(long)]),
            message("floor", 9, vec![Part::Text("kept".into())]),
            message("new", 10, vec![Part::Text("kept".into())]),
        ],
        older: Some(Before::Ordinal(4)),
        held: Some(Held {
            floor: "floor".into(),
            newest: "new".into(),
            version: "v".into(),
            copy: None,
            watched_floor: Default::default(),
        }),
        ..Transcript::default()
    };
    let saved: Saved = serde_json::from_slice(&contents(&key(), &held, false).unwrap()).unwrap();
    let back = saved.into_transcript(1);
    let ids: Vec<_> = back
        .messages
        .iter()
        .map(|m| m.message_id.as_str())
        .collect();
    assert_eq!(ids, ["floor", "new"]);
    // Older history is read from before the oldest message kept.
    assert_eq!(back.older, Some(Before::Ordinal(9)));
    // With no claim to keep to, a chat that large is not saved.
    let unclaimed = Transcript { held: None, ..held };
    assert!(contents(&key(), &unclaimed, false).is_none());
}

#[test]
fn chats_read_back_are_kept_and_one_a_pane_reads_is_left_alone() {
    let held = Transcript {
        messages: vec![message("m1", 1, vec![Part::Text("Saved".into())])],
        ..Transcript::default()
    };
    let other: Key = ("opencode".into(), "ses_shown".into());
    let saved = [&key(), &other].map(|key| {
        let bytes = contents(key, &held, false).unwrap();
        read(&bytes).unwrap().unwrap()
    });
    assert!(read(b"{").is_err());
    let mut all = Transcripts::default();
    all.by.insert(
        other.clone(),
        Transcript {
            users: 1,
            ..Transcript::default()
        },
    );
    restore(&mut all, saved.into());
    assert_eq!(all.by[&key()].messages.len(), 1);
    assert_eq!(all.by[&key()].users, 0);
    assert!(
        all.by[&other].messages.is_empty(),
        "a chat a pane reads was replaced by its saved copy"
    );
}
