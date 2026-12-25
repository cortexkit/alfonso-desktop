/// Occipital's `phone-reader-host-notes-v3`: OpenCode 2's three notes
/// asking the agent to go on read as their kinds, from the host part's
/// `hostCode`, never as the person's text or the host's own sentence.
#[test]
fn host_notes_read_by_their_code() {
    let page = page(fixture_bytes!(
        "phone-reader-host-notes-v3/01-page-host-notes.json"
    ))
    .unwrap();
    let parts: Vec<&Part> = page.messages.iter().flat_map(|m| &m.parts).collect();
    assert_eq!(
        parts,
        [
            &Part::HostNote(HostNote::ContinuedAfterInterruption),
            &Part::HostNote(HostNote::ContinuedAfterRestart),
            &Part::HostNote(HostNote::ContinuedAfterOutputLimit),
        ]
    );
    // A code this app doesn't know, or a note not marked as the host's,
    // stays the injected text it was.
    let unknown: Part = serde_json::from_value(serde_json::json!({
        "type": "injected", "host": true, "hostCode": "something_new", "text": "Go on."
    }))
    .unwrap();
    assert_eq!(unknown.chat_notice_text(), Some("Go on."));
    let not_host: Part = serde_json::from_value(serde_json::json!({
        "type": "injected", "hostCode": "claude_code_mid_turn", "text": "Go on."
    }))
    .unwrap();
    assert_eq!(not_host.chat_notice_text(), Some("Go on."));
}

use super::through::{Reading, apply_claimed, take_notice};
use super::*;
use tokio::sync::mpsc;

#[test]
fn runner_contract_host_frames_resolve_to_parts_on_full_and_simple_pages() {
    let bytes = fixture_bytes!("phone-reader-host-frames-v2/01-newest-page.json");
    let decoded = page(bytes).unwrap();
    let raw: Value = serde_json::from_slice(bytes).unwrap();
    let rows = raw["result"]["messages"].as_array().unwrap();
    assert!(decoded.unreadable.is_empty());
    assert_eq!(decoded.messages.len(), 13);
    // These are array positions: the wrappers share the words' wire part number.
    let parts: [&[usize]; 13] = [
        &[1],
        &[1],
        &[1],
        &[1],
        &[1],
        &[1],
        &[],
        &[1, 4],
        &[1],
        &[1],
        &[],
        &[1, 4],
        &[],
    ];
    for (index, ((row, wire), expected_parts)) in
        decoded.messages.iter().zip(rows).zip(parts).enumerate()
    {
        assert_eq!(row.ordinal, Some(index as u64 + 1));
        let expected: Vec<_> = expected_parts
            .iter()
            .map(|&part| HostFrame {
                part,
                code: "claude_code_mid_turn".into(),
            })
            .collect();
        assert_eq!(row.host_frames, expected, "{}", row.message_id);
        if index < 6 {
            let words = wire["text"].as_str().unwrap();
            assert_eq!(row.role, Role::User);
            assert_eq!(
                row.client_message_id,
                Some(format!("client-steer-{}", index + 1))
            );
            assert_eq!(
                row.parts,
                [
                    Part::Injected {
                        text: wire["parts"][0]["text"].as_str().unwrap().into(),
                        host_code: Some("claude_code_mid_turn".into()),
                    },
                    Part::Text(words.into()),
                    Part::Injected {
                        text: wire["parts"][2]["text"].as_str().unwrap().into(),
                        host_code: Some("claude_code_mid_turn".into()),
                    },
                ]
            );
        } else if index == 12 {
            let words = wire["text"].as_str().unwrap();
            assert_eq!(row.role, Role::Other("system".into()));
            assert_eq!(row.parts, [Part::Text(words.into())]);
            assert!(words.contains(rows[0]["text"].as_str().unwrap()));
        }
    }
    let two = &decoded.messages[7];
    assert_eq!(
        two.parts[two.host_frames[0].part],
        Part::Text("Try the blue dial. ".into())
    );
    assert_eq!(
        two.parts[two.host_frames[1].part],
        Part::Text("Leave the brass latch open.".into())
    );
    let wake = &decoded.messages[11];
    assert!(
        matches!(&wake.parts[wake.host_frames[0].part], Part::Injected { text, host_code: None }
        if text.contains("Inbox: 1 notice (1 wake)."))
    );
    assert_eq!(
        wake.parts[wake.host_frames[1].part],
        Part::Text("Leave the brass latch open.".into())
    );

    let simple = page(fixture_bytes!(
        "phone-reader-host-frames-v2/02-simple-page.json"
    ))
    .unwrap();
    assert!(simple.unreadable.is_empty());
    let wake = simple
        .messages
        .iter()
        .find(|row| row.ordinal == Some(12))
        .unwrap();
    assert_eq!(
        wake.host_frames,
        [HostFrame {
            part: 0,
            code: "claude_code_mid_turn".into()
        }]
    );
    assert_eq!(
        wake.parts,
        [Part::Text("Leave the brass latch open.".into())]
    );
}

#[test]
fn invalid_host_frames_leave_the_message_and_its_parts_intact() {
    for list in [
        serde_json::json!(null),
        serde_json::json!({"partKey":"1","code":"any_host"}),
        serde_json::json!([{"partKey":"1","code":"any_host"},{"partKey":"missing","code":"any_host"}]),
        serde_json::json!([{"partKey":"1","code":"any_host"},{"partKey":"1","code":"other_host"}]),
    ] {
        let row: Message = serde_json::from_value(serde_json::json!({
            "messageId":"sent", "role":"user", "hostFrames":list,
            "parts":[
                {"partKey":"1","type":"text","text":"First"},
                {"partKey":"2","type":"injected","text":"Second"}
            ]
        }))
        .unwrap();
        assert_eq!(row.message_id, "sent");
        assert!(row.host_frames.is_empty());
        assert_eq!(
            row.parts,
            [
                Part::Text("First".into()),
                Part::Injected {
                    text: "Second".into(),
                    host_code: None
                },
            ]
        );
    }
}

#[test]
fn claude_code_host_frames_are_not_chat_notices() {
    let decoded = page(fixture_bytes!(
        "phone-reader-host-frames-v2/01-newest-page.json"
    ))
    .unwrap();
    for row in &decoded.messages[..6] {
        assert!(matches!(row.parts[0], Part::Injected { .. }));
        assert!(matches!(row.parts[2], Part::Injected { .. }));
        assert_eq!(row.parts[0].chat_notice_text(), None);
        assert_eq!(row.parts[2].chat_notice_text(), None);
    }
}

#[test]
fn runner_contract_runner_entry_page_reads_every_row_and_part() {
    let decoded = page(fixture_bytes!(
        "phone-reader-runner-entry-v1/01-newest-page.json"
    ))
    .unwrap();
    assert!(decoded.unreadable.is_empty());
    assert_eq!(decoded.messages.len(), 5);
    for (index, row) in decoded.messages.iter().enumerate() {
        assert_eq!(row.ordinal, Some(index as u64 + 1));
        assert_eq!(
            row.role,
            if index == 0 {
                Role::User
            } else {
                Role::Assistant
            }
        );
        assert_eq!(
            row.parts,
            match index {
                0 => vec![Part::Text("synthetic please".into())],
                1 => vec![Part::Text("No response requested.".into())],
                _ => vec![],
            }
        );
    }
    assert_eq!(
        decoded.messages[2].runner_entry,
        Some(RunnerEntry {
            code: RunnerEntryCode::HostStoredNoReply,
        }),
        "row 3 is an empty entry written by the runner"
    );
    assert_eq!(
        decoded.messages[3].runner_entry,
        Some(RunnerEntry {
            code: RunnerEntryCode::Other("a_later_code".into()),
        })
    );
    for index in [0, 1, 4] {
        assert_eq!(decoded.messages[index].runner_entry, None);
    }
}

#[test]
fn empty_step_words_distinguish_the_runner_from_the_model() {
    let decoded = page(fixture_bytes!(
        "phone-reader-runner-entry-v1/01-newest-page.json"
    ))
    .unwrap();
    let rows = &decoded.messages;
    assert_eq!(step_reply(rows, 0, false), None);
    assert_eq!(step_reply(rows, 1, false), None);
    assert_eq!(
        step_reply(rows, 2, false),
        Some(StepReply::RunnerWritten {
            summary: "No reply saved",
            detail: "The host saved no reply for this step, so the runner wrote this empty entry."
                .into(),
        })
    );
    assert_eq!(
        step_reply(&rows[..4], 3, true),
        Some(StepReply::RunnerWritten {
            summary: "Written by the runner",
            detail: "The runner wrote this empty entry. Its reason: a_later_code.".into(),
        }),
        "a marked entry is already final even at the end of a running turn"
    );
    assert_eq!(step_reply(rows, 4, true), None);
    assert_eq!(
        step_reply(rows, 4, false),
        Some(StepReply::Failed("Failed, no reply".into()))
    );
}

#[test]
fn runner_contract_fallback_reason_page_reads_every_row_and_part() {
    let decoded = page(fixture_bytes!(
        "phone-reader-fallback-reason-v2/01-newest-page.json"
    ))
    .unwrap();
    assert!(decoded.unreadable.is_empty());
    assert_eq!(decoded.messages.len(), 4);
    for (index, (row, reason)) in decoded
        .messages
        .iter()
        .zip([
            Some(ModelFallbackReason {
                by: ModelFallbackBy::Client,
                category: Some("cyber".into()),
                cause: ModelFallbackCause::RefusedHere,
            }),
            Some(ModelFallbackReason {
                by: ModelFallbackBy::Provider,
                category: Some("cyber".into()),
                cause: ModelFallbackCause::Round,
            }),
            None,
            // A provider that names no refusal category: the reason
            // stands without one.
            Some(ModelFallbackReason {
                by: ModelFallbackBy::Provider,
                category: None,
                cause: ModelFallbackCause::RefusedHere,
            }),
        ])
        .enumerate()
    {
        let ordinal = index as u64 + 1;
        assert_eq!(row.ordinal, Some(ordinal));
        assert_eq!(row.role, Role::Assistant);
        assert_eq!(row.parts, [Part::Text(format!("Reply {ordinal}."))]);
        assert_eq!(
            row.model_fallback,
            Some(ModelFallback {
                requested: "claude-opus-5-5".into(),
                answered: "claude-opus-4-8".into(),
                reason,
            })
        );
    }
}

#[test]
fn null_runner_entry_and_fallback_read_as_absent() {
    let decoded = page(
        br#"{"result":{"messages":[{
        "messageId":"reply", "role":"assistant", "parts":[{"type":"text", "text":"The reply"}],
        "runnerEntry":null, "modelFallback":null
    }],"version":"v"}}"#,
    )
    .unwrap();
    assert!(decoded.unreadable.is_empty());
    let row = &decoded.messages[0];
    assert_eq!(row.parts, [Part::Text("The reply".into())]);
    assert_eq!(row.runner_entry, None);
    assert_eq!(row.model_fallback, None);
}

#[test]
fn runner_entry_without_code_keeps_the_reply_readable() {
    let decoded = page(
        br#"{"result":{"messages":[{
        "messageId":"reply", "role":"assistant", "parts":[], "runnerEntry":{}
    }],"version":"v"}}"#,
    )
    .unwrap();
    assert!(decoded.unreadable.is_empty());
    assert_eq!(decoded.messages.len(), 1);
    let row = &decoded.messages[0];
    assert_eq!(row.role, Role::Assistant);
    assert!(row.parts.is_empty());
    assert_eq!(row.runner_entry, None);
}

#[test]
fn model_fallback_with_only_by_keeps_the_models_but_not_a_reason() {
    let decoded = page(
        br#"{"result":{"messages":[{
        "messageId":"reply", "role":"assistant", "parts":[{"type":"text", "text":"The reply"}],
        "modelFallback":{"requested":"first", "answered":"second", "by":"client"}
    }],"version":"v"}}"#,
    )
    .unwrap();
    assert!(decoded.unreadable.is_empty());
    assert_eq!(decoded.messages.len(), 1);
    let row = &decoded.messages[0];
    assert_eq!(row.parts, [Part::Text("The reply".into())]);
    assert_eq!(
        row.model_fallback,
        Some(ModelFallback {
            requested: "first".into(),
            answered: "second".into(),
            reason: None,
        })
    );
}

#[test]
fn model_fallback_reason_keeps_unrecognized_strings() {
    let decoded = page(
        br#"{"result":{"messages":[{
        "messageId":"reply", "role":"assistant", "parts":[],
        "modelFallback":{"requested":"first", "answered":"second", "by":"future_by",
            "category":"future_category", "cause":"future_cause"}
    }],"version":"v"}}"#,
    )
    .unwrap();
    assert!(decoded.unreadable.is_empty());
    assert_eq!(decoded.messages.len(), 1);
    assert_eq!(
        decoded.messages[0].model_fallback.as_ref().unwrap().reason,
        Some(ModelFallbackReason {
            by: ModelFallbackBy::Other("future_by".into()),
            category: Some("future_category".into()),
            cause: ModelFallbackCause::Other("future_cause".into()),
        })
    );
}

#[test]
fn model_fallback_tagged_rows_decode_in_pages_claims_and_watches() {
    let bytes = fixture_bytes!("phone-reader-host-notes-v2/01-page-host-notes.json");
    let page = page(bytes).unwrap();
    assert!(page.unreadable.is_empty());
    assert_eq!(page.messages.len(), 7);
    let expected = Some(ModelFallback {
        requested: "claude-fable-5-2".into(),
        answered: "claude-opus-4-8".into(),
        reason: None,
    });
    assert_eq!(page.messages[4].model_fallback, expected);
    assert_eq!(page.messages[5].model_fallback, None);
    assert_eq!(
        page.messages[6].model_fallback,
        Some(ModelFallback {
            requested: "provider/requested".into(),
            answered: "provider/answered".into(),
            reason: None,
        })
    );
    let value: Value = serde_json::from_slice(bytes).unwrap();
    for claim in [
        serde_json::json!({"claim":"matched", "vouchedFromMessageId":"held", "newTurns":value["result"]["messages"]}),
        serde_json::json!({"claim":"diverged", "resync":{"messages":value["result"]["messages"]}}),
    ] {
        let watch = notice(&serde_json::to_vec(&claim).unwrap()).unwrap();
        let read = claim_reply(&serde_json::to_vec(&serde_json::json!({"result":claim})).unwrap())
            .unwrap();
        for decoded in [watch, read] {
            assert!(decoded.unreadable.is_empty());
            let rows = decoded.resync.as_ref().unwrap_or(&decoded.new_turns);
            assert_eq!(rows, &page.messages);
        }
    }
}

#[test]
fn model_fallback_unreadable_metadata_keeps_reply() {
    for malformed in [
        Value::Null,
        serde_json::json!(false),
        serde_json::json!("not a fallback"),
        serde_json::json!([]),
        serde_json::json!({}),
        serde_json::json!({"requested":"model"}),
        serde_json::json!({"requested":1, "answered":"model"}),
        serde_json::json!({"requested":"model", "answered":{}}),
    ] {
        let bytes = serde_json::to_vec(&serde_json::json!({"result":{"messages":[{
            "messageId":"reply", "ordinal":5, "role":"assistant",
            "parts":[{"type":"text", "text":"The reply"}],
            "modelFallback":malformed
        }]}}))
        .unwrap();
        let page = page(&bytes).unwrap();
        assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
        assert_eq!(page.messages.len(), 1);
        assert_eq!(page.messages[0].model_fallback, None);
        assert_eq!(page.messages[0].parts, vec![Part::Text("The reply".into())]);
    }
}

/// In `phone-reader-say-v2`, a `say` message also carries what
/// prefrontal recorded when the agent sent it: the person's message it
/// answers, the quote prefrontal checked against the person's words,
/// the items it carries and its alert level. One whose quote didn't
/// match still names the message it answers, but carries no quote.
#[test]
fn the_say_samples_with_the_record_read_its_reply_quote_and_items() {
    for body in [
        fixture_bytes!("phone-reader-say-v2/01-newest-page.json").as_slice(),
        fixture_bytes!("phone-reader-say-v2/02-exact-read.json").as_slice(),
    ] {
        let page = page(body).unwrap();
        let m2 = page.messages.iter().find(|m| m.message_id == "m2").unwrap();
        let Some(Part::Message(said)) = m2.parts.last() else {
            panic!("m2 ends with no message: {:?}", m2.parts);
        };
        let reply = said.reply_to.as_ref().unwrap();
        assert_eq!(reply.message_id, "m1");
        assert_eq!(reply.quote.as_deref(), Some("Did the build pass?"));
        assert_eq!(said.level.as_deref(), Some("attention"));
        assert_eq!(said.call_key.as_deref(), Some("ck_say"));
        let [image, link] = &said.media[..] else {
            panic!("not an image and a link: {:?}", said.media);
        };
        assert_eq!(image.kind, "image");
        assert_eq!(image.artifact.as_deref(), Some("art_1234abcd"));
        assert_eq!((image.width, image.height), (Some(1280), Some(720)));
        assert_eq!(link.kind, "link");
        assert_eq!(link.title.as_deref(), Some("Gate run"));
        assert_eq!(
            link.url.as_deref(),
            Some("https://github.com/cortexkit/occipital/actions")
        );
    }
    let page = page(fixture_bytes!("phone-reader-say-v2/01-newest-page.json")).unwrap();
    let m8 = page.messages.iter().find(|m| m.message_id == "m8").unwrap();
    let [Part::Message(said)] = &m8.parts[..] else {
        panic!("m8 isn't one message: {:?}", m8.parts);
    };
    let reply = said.reply_to.as_ref().unwrap();
    assert_eq!(
        (reply.message_id.as_str(), reply.quote.as_deref()),
        ("m1", None)
    );
}

/// In `phone-reader-say-diff-v1`, a `say` message carries change sets:
/// a pull request with a renamed and a binary file, a commit, and a
/// range in a checkout that names only the repository's name.
#[test]
fn the_say_diff_samples_read_each_change_set_and_its_files() {
    for body in [
        fixture_bytes!("phone-reader-say-diff-v1/01-newest-page.json").as_slice(),
        fixture_bytes!("phone-reader-say-diff-v1/02-exact-read.json").as_slice(),
    ] {
        let page = page(body).unwrap();
        let m2 = page.messages.iter().find(|m| m.message_id == "m2").unwrap();
        let Some(Part::Message(said)) = m2.parts.last() else {
            panic!("m2 ends with no message: {:?}", m2.parts);
        };
        let [pr, commit] = &said.media[..] else {
            panic!("not two change sets: {:?}", said.media);
        };
        assert_eq!(pr.kind, "diff");
        assert_eq!(pr.artifact.as_deref(), Some("art_5e1f0a2b"));
        let repo = pr.repo.as_ref().unwrap();
        assert_eq!(
            (
                repo.host.as_deref(),
                repo.owner.as_deref(),
                repo.name.as_str()
            ),
            (Some("github.com"), Some("cortexkit"), "occipital")
        );
        let request = pr.pr.as_ref().unwrap();
        assert_eq!(request.number, 512);
        assert_eq!(request.head.as_deref(), Some(&*"a".repeat(40)));
        assert_eq!((pr.added, pr.removed), (Some(45), Some(8)));
        let [changed, renamed, binary] = &pr.files[..] else {
            panic!("not three files: {:?}", pr.files);
        };
        assert_eq!(changed.path, "crates/occipital-lang/src/geometry/layout.rs");
        assert_eq!((changed.added, changed.removed), (Some(42), Some(7)));
        assert_eq!(
            (renamed.from.as_deref(), renamed.path.as_str()),
            (
                Some("crates/occipital-registry/ROWS.md"),
                "crates/occipital-registry/TEMPLATES.md"
            )
        );
        assert!(binary.binary && binary.added.is_none());
        assert_eq!(commit.commit.as_deref(), Some(&*"b".repeat(40)));
        assert!(commit.files[1].binary);
        assert_eq!(commit.files[1].from.as_deref(), Some("assets/logo.png"));
    }
    let page = page(fixture_bytes!(
        "phone-reader-say-diff-v1/01-newest-page.json"
    ))
    .unwrap();
    let m8 = page.messages.iter().find(|m| m.message_id == "m8").unwrap();
    let [Part::Message(said)] = &m8.parts[..] else {
        panic!("m8 isn't one message: {:?}", m8.parts);
    };
    let [range] = &said.media[..] else {
        panic!("not one change set: {:?}", said.media);
    };
    let repo = range.repo.as_ref().unwrap();
    assert_eq!((repo.host.as_deref(), repo.name.as_str()), (None, "notes"));
    let commits = range.range.as_ref().unwrap();
    assert_eq!(
        (commits.base.as_str(), commits.head.as_str()),
        (&*"c".repeat(40), &*"d".repeat(40))
    );
}

/// An item a `say` carries that this app can't read is left out, and the
/// message and its other items still show.
#[test]
fn an_unreadable_item_leaves_the_message_and_its_other_items() {
    let bytes = serde_json::to_vec(&serde_json::json!({"result":{"messages":[{
        "messageId":"reply", "ordinal":5, "role":"assistant",
        "parts":[{"type":"message", "callId":"toolu_1", "text":"Here",
                  "media":[{"kind":"diff", "files":[{"added":1}]},
                           {"kind":"link", "url":"https://example.com/"}]}]
    }]}}))
    .unwrap();
    let page = page(&bytes).unwrap();
    let [Part::Message(said)] = &page.messages[0].parts[..] else {
        panic!("no message: {:?}", page.messages[0].parts);
    };
    assert_eq!(said.text, "Here");
    let [link] = &said.media[..] else {
        panic!("not the link alone: {:?}", said.media);
    };
    assert_eq!(link.url.as_deref(), Some("https://example.com/"));
}

/// A `say` call that Occipital serves as a `message` part reads as what
/// the agent said. A quote that wasn't matched against the person's
/// words is dropped, and a message part without text still marks its
/// place as unreadable.
#[test]
fn a_say_message_part_reads_as_what_the_agent_said() {
    let bytes = serde_json::to_vec(&serde_json::json!({"result":{"messages":[{
        "messageId":"reply", "ordinal":5, "role":"assistant",
        "parts":[
            {"type":"message", "partIndex":3, "partKey":"3", "callId":"toolu_1", "callKey":"k1",
             "text":"Build passed. <Badge tone=\"success\">1,649 tests</Badge>",
             "replyTo":{"messageId":"m118", "quote":"Did the build pass?", "verified":true},
             "media":[{"kind":"image", "artifact":"art_1234abcd", "mime":"image/png",
                       "byteCount":48211, "width":1280, "height":720},
                      {"kind":"link", "url":"https://example.com/run/1"}],
             "level":"chat"},
            {"type":"message", "callId":"toolu_2", "text":"Unquoted",
             "replyTo":{"messageId":"m119", "quote":"made up"}},
            {"type":"message", "callId":"toolu_3"}
        ]
    }]}}))
    .unwrap();
    let page = page(&bytes).unwrap();
    let parts = &page.messages[0].parts;
    let Part::Message(said) = &parts[0] else {
        panic!("not a message: {:?}", parts[0]);
    };
    assert_eq!(
        said.text,
        "Build passed. <Badge tone=\"success\">1,649 tests</Badge>"
    );
    let reply = said.reply_to.as_ref().unwrap();
    assert_eq!(reply.message_id, "m118");
    assert_eq!(reply.quote.as_deref(), Some("Did the build pass?"));
    assert_eq!(said.media.len(), 2);
    assert_eq!(said.media[0].artifact.as_deref(), Some("art_1234abcd"));
    assert_eq!(said.media[0].width, Some(1280));
    assert_eq!(
        said.media[1].url.as_deref(),
        Some("https://example.com/run/1")
    );
    assert_eq!(said.part_key.as_deref(), Some("3"));
    let Part::Message(unquoted) = &parts[1] else {
        panic!("not a message: {:?}", parts[1]);
    };
    assert_eq!(unquoted.media, Vec::new(), "v0 serves no media");
    let reply = unquoted.reply_to.as_ref().unwrap();
    assert_eq!(reply.message_id, "m119");
    assert_eq!(reply.quote, None, "an unmatched quote is never kept");
    assert_eq!(parts[2], Part::Unreadable);
}

#[test]
fn rich_reply_samples_keep_optional_stamps_in_pages_exact_reads_and_live_frames() {
    let page = page(fixture_bytes!(
        "occipital-reader-samples-v4/63-newest-page.json"
    ))
    .unwrap();
    let stamped = page
        .messages
        .iter()
        .find(|m| m.ordinal == Some(99))
        .unwrap();
    let stamp = stamped.rich_ui.as_ref().unwrap();
    assert_eq!(stamp.dialect, "1.0");
    assert_eq!(
        stamp.catalog_digest,
        "beb0904e8b402916d84d7609a8b06db30ac308f692dcc048db2dc1138cd0c986"
    );
    assert!(
        page.messages
            .iter()
            .any(|m| m.role == Role::User && m.rich_ui.is_none())
    );
    let exact = exact_message(
        fixture_bytes!("occipital-reader-samples-v4/64-exact-read.json"),
        &stamped.message_id,
    )
    .unwrap();
    assert_eq!(exact.message.rich_ui.as_ref(), Some(stamp));
    let malformed = serde_json::json!({"result": {"messages": [{
        "messageId": "bad-stamp", "role": "assistant", "parts": [{"type":"text", "text":"Still readable"}],
        "richUi": {"dialect": 10, "catalogDigest": null}
    }]}});
    let plain = super::page(&serde_json::to_vec(&malformed).unwrap()).unwrap();
    assert_eq!(plain.messages.len(), 1);
    assert!(plain.messages[0].rich_ui.is_none());
    for bytes in [
        fixture_bytes!("occipital-reader-samples-v4/61-display-watch.notice-2.json").as_slice(),
        fixture_bytes!("occipital-reader-samples-v4/61-display-watch.notice-3.json").as_slice(),
    ] {
        let Display::Frames(batch) = display(bytes).unwrap() else {
            panic!("frames expected")
        };
        // These frames name no `order`, so on the ordered feed they place
        // nothing live; their stamp still reads on each. An ordered
        // reply carries its stamp to the live reply
        // (`live_tests::an_ordered_reply_keeps_its_stamp`).
        assert!(batch.frames.iter().any(|one| matches!(
            &one.frame,
            Frame::Text { rich_ui: Some(rich), .. } if rich == stamp
        )));
    }
}

/// A bare reply as the success body the daemon delivers.
fn wrapped(bare: &str) -> Vec<u8> {
    let value: Value = serde_json::from_str(bare).unwrap();
    serde_json::to_vec(&serde_json::json!({ "result": value })).unwrap()
}

/// The notices that rode a chat's calls are read beside its page, in
/// Occipital's recorded order: nothing before the watch listens, then
/// every call held at once, each call once, and a call the watch names
/// again. A call that arrives later is read too.
#[test]
fn notices_are_read_once_the_watch_listens_then_as_it_names_calls() {
    use super::super::notices;
    let recorded = |name: &str| -> Value {
        let path = format!(
            "{}/../../fixtures/phone-reader-notices-v1/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let body = |name: &str| serde_json::to_vec(&recorded(name)).unwrap();
    let mut all = Transcripts::default();
    let key: Key = ("opencode2".into(), "ses_head".into());
    all.apply_test(&key, Update::Readable(Readable::Ready));
    all.apply_test(&key, Update::Page(page(&body("01-page.json")).unwrap()));
    assert_eq!(
        all.notices_request(&key),
        None,
        "read before the watch listens"
    );
    all.apply_test(&key, Update::NoticesListening);
    let asked = all.notices_request(&key).expect("every call is due");
    assert_eq!(
        notices::params(&key, &asked, false),
        recorded("02-notices.request.json")["params"]
    );
    all.begin_notices(&key, &asked);
    assert_eq!(all.notices_request(&key), None, "two reads at once");
    all.apply_notices(&key, &asked, notices::decode(&body("02-notices.json")));
    let held = &all.of(&key).unwrap().notices;
    assert_eq!(held["ck_one"].len(), 1);
    assert_eq!(held["ck_two"].len(), 2);
    assert!(!held.contains_key("ck_three"));
    assert_eq!(all.notices_request(&key), None, "a call read twice");
    let named = notices::hint(&body("04-notices-watch-hint.json")).unwrap();
    all.apply_test(&key, Update::NoticesNamed(named));
    let asked = all.notices_request(&key).expect("the named call is due");
    assert_eq!(
        notices::params(&key, &asked, false),
        recorded("05-notices-after-hint.request.json")["params"]
    );
    all.begin_notices(&key, &asked);
    all.apply_notices(
        &key,
        &asked,
        notices::decode(&body("05-notices-after-hint.json")),
    );
    assert!(
        all.of(&key).unwrap().notices["ck_three"][0]
            .text
            .starts_with("Context is at 71%")
    );
    // A call in a message that arrives later is read too.
    let mut later = all.of(&key).unwrap().messages[0].clone();
    later.message_id = "msg_later".into();
    later.parts = vec![Part::Tool {
        call_id: None,
        media: Vec::new(),
        tool: "bash".into(),
        arguments: None,
        content: None,
        arguments_truncated: false,
        output_bytes: None,
        status: None,
        is_error: Some(false),
        started_at_ms: None,
        finished_at_ms: None,
        unanswered: None,
        call_key: Some("ck_later".into()),
        part_key: None,
        provider_executed: false,
        schema_pin: None,
        input: None,
        input_truncated_fields: Vec::new(),
    }];
    all.apply_test(&key, Update::Turns(vec![later]));
    assert_eq!(
        all.notices_request(&key),
        Some(vec!["ck_later".to_string()])
    );
}

#[test]
fn turn_note_hints_reread_and_replace_the_live_form() {
    use super::super::notices;
    let sample = |name: &str| {
        let path = format!(
            "{}/../../fixtures/phone-reader-notices-v3/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(path).unwrap()
    };
    let mut all = Transcripts::default();
    let key: Key = ("opencode2".into(), "ses_head".into());
    all.apply_test(&key, Update::Readable(Readable::Ready));
    all.apply_test(&key, Update::Page(page(&sample("01-page")).unwrap()));
    all.apply_test(&key, Update::NoticesListening);
    let asked = all.notices_request(&key).unwrap();
    assert_eq!(asked, ["ck_one", "ck_two", "ck_three", "ck_four"]);
    all.begin_notices(&key, &asked);
    all.apply_notices(&key, &asked, notices::decode(&sample("02-notices")));
    assert!(all.notices_request(&key).is_none());

    for name in ["04-notices-watch-hint", "05-notices-watch-hint-no-form"] {
        all.apply_test(
            &key,
            Update::NoticesNamed(notices::hint(&sample(name)).unwrap()),
        );
    }
    let asked = all.notices_request(&key).unwrap();
    assert_eq!(asked, ["ck_three", "ck_four"], "hints still batch calls");
    all.begin_notices(&key, &asked);
    all.apply_notices(&key, &asked, notices::decode(&sample("06-notices-live")));
    let held = &all.of(&key).unwrap().notices;
    assert!(held["ck_three"][0].is_turn_note());
    assert!(!held["ck_four"][0].is_turn_note());
    let old_text = held["ck_four"][0].text.clone();

    all.apply_test(&key, Update::Page(page(&sample("07-page-again")).unwrap()));
    assert!(
        all.notices_request(&key).is_none(),
        "an unchanged page needs no reread"
    );
    let corrected = notices::hint(&sample("08-notices-watch-hint-corrected")).unwrap();
    all.apply_test(&key, Update::NoticesNamed(corrected.clone()));
    let asked = all
        .notices_request(&key)
        .expect("a known call is reread on its hint");
    assert_eq!(asked, ["ck_four"]);
    all.begin_notices(&key, &asked);
    // A hint while the read is out must survive that read's answer.
    all.apply_test(&key, Update::NoticesNamed(corrected));
    assert!(
        all.notices_request(&key).is_none(),
        "only one read at a time"
    );
    let revision = all.of(&key).unwrap().revision();
    all.apply_notices(
        &key,
        &asked,
        notices::decode(&sample("09-notices-corrected")),
    );
    let held = all.of(&key).unwrap();
    assert!(
        held.notices["ck_four"][0].is_turn_note(),
        "the stored form replaces the live fallback"
    );
    assert_eq!(held.notices["ck_four"][0].text, old_text);
    assert_ne!(
        held.revision(),
        revision,
        "the pane must redraw the corrected form"
    );
    assert_eq!(all.notices_request(&key), Some(vec!["ck_four".into()]));
}

#[test]
fn turn_note_reread_replaces_an_omitted_call() {
    use super::super::notices;
    let mut all = Transcripts::default();
    let key = ("opencode2".into(), "ses_head".into());
    all.apply_test(&key, Update::Readable(Readable::Ready));
    all.apply_test(&key, Update::NoticesListening);
    let calls = vec!["ck_one".into()];
    let read = notices::decode(
        br#"{"result":{"calls":{"ck_one":[{"sender":"magic-context","text":"Old notice"}]}}}"#,
    );
    all.apply_notices(&key, &calls, read);
    all.apply_test(&key, Update::NoticesNamed(calls.clone()));
    let asked = all.notices_request(&key).unwrap();
    all.begin_notices(&key, &asked);
    let revision = all.of(&key).unwrap().revision();
    all.apply_notices(&key, &asked, Ok(HashMap::new()));
    let held = all.of(&key).unwrap();
    assert!(
        !held.notices.contains_key("ck_one"),
        "an omitted call has no notices"
    );
    assert_ne!(held.revision(), revision);
}

/// Each message a module sent carries at most one mark, in Occipital's
/// `phone-reader-notices-v2`; the person's own carries none.
#[test]
fn a_page_says_who_sent_each_message_the_person_did_not_write() {
    let path = format!(
        "{}/../../fixtures/phone-reader-notices-v2/01-page-marks.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let page = page(&std::fs::read(path).unwrap()).unwrap();
    let marks: Vec<&Marks> = page.messages.iter().map(|m| &m.marks).collect();
    assert_eq!(marks[0], &Marks::default(), "the person's own");
    assert_eq!(
        marks[1].speaks_for.as_ref().map(|s| s.agent_id.as_str()),
        Some("agent_example_head")
    );
    assert_eq!(
        marks[2].notice,
        Some(NoticeMark {
            sender: "prefrontal-core".into(),
            delivered_as: Some("steer".into()),
        })
    );
    assert_eq!(
        marks[3].sent_by.as_ref().map(|s| s.module.as_str()),
        Some("example-notifier")
    );
    assert_eq!(marks[4], &Marks::default(), "the Fonso's answer");
}

#[test]
fn a_session_two_followers_share_is_kept_until_both_let_go() {
    let mut all = Transcripts::default();
    let key: Key = ("broca".into(), "ses_step".into());
    all.acquire(&key, false);
    all.acquire(&key, false);
    all.release(&key);
    assert!(all.followed(&key), "one follower is left");
    all.release(&key);
    assert!(!all.followed(&key), "the last follower let it go");
    assert!(all.of(&key).is_some(), "it is kept");
}

#[test]
fn a_page_says_which_files_a_message_may_carry() {
    // The recorded page is bare, as published; the wire wraps it.
    let recorded: Value = serde_json::from_slice(fixture_bytes!(
        "phone-message-idempotency-v1/transcript-page.json"
    ))
    .unwrap();
    let served = serde_json::to_vec(&serde_json::json!({ "result": recorded["reply"] })).unwrap();
    assert_eq!(
        super::page(&served).unwrap().accepts,
        Some(Vec::new()),
        "takes none"
    );
    let mut takes = recorded["reply"].clone();
    takes["acceptsAttachments"] = true.into();
    takes["acceptedMimeTypes"] = serde_json::json!(["image/png", "application/pdf"]);
    let served = serde_json::to_vec(&serde_json::json!({ "result": takes })).unwrap();
    assert_eq!(
        super::page(&served).unwrap().accepts,
        Some(vec!["image/png".to_string(), "application/pdf".to_string()])
    );
    // Prefrontal's own newest page of a session whose model it couldn't
    // place says "unknown": the page reads, and offers no files.
    let unknown = fixture_bytes!("phone-reader/opencode-newest.json");
    let served = serde_json::to_vec(&serde_json::json!({
        "result": serde_json::from_slice::<Value>(unknown).unwrap()
    }))
    .unwrap();
    let page = super::page(&served).expect("an unknown answer reads");
    assert_eq!(page.accepts, Some(Vec::new()), "unknown offers none");
    assert_eq!(page.messages.len(), 1);
    takes.as_object_mut().unwrap().remove("acceptsAttachments");
    takes.as_object_mut().unwrap().remove("acceptedMimeTypes");
    let served = serde_json::to_vec(&serde_json::json!({ "result": takes })).unwrap();
    assert_eq!(
        super::page(&served).unwrap().accepts,
        None,
        "a page that says neither"
    );
}

/// Occipital names each reasoning passage's part, as it does a tool
/// call's, and Magic Context names the reasoning it dropped by that key.
#[test]
fn a_reasoning_passage_keeps_its_part_key() {
    let page = super::page(
        fixture!("phone-reader-queued-sends-v1/06-newest-page-while-queued.json").as_bytes(),
    )
    .unwrap();
    let keys: Vec<_> = page
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|part| match part {
            Part::Reasoning { part_key, .. } => Some(part_key.as_deref()),
            _ => None,
        })
        .collect();
    assert!(
        keys.contains(&Some("prt_183909de3001pkAonOCHSU9RCM")),
        "{keys:?}"
    );
}

/// Occipital's list of this app's held and refused sends, on a newest
/// page, on a claim's answer and as a notice of its own, recorded in
/// `phone-reader-queued-sends-v1`. A page or an answer with the
/// session's facts and no list lists none; a notice of the list alone
/// is never read as a claim's answer.
#[test]
fn the_held_sends_come_with_pages_answers_and_notices_of_their_own() {
    let page = |name: &str| {
        let raw = match name {
            "06" => fixture!("phone-reader-queued-sends-v1/06-newest-page-while-queued.json"),
            _ => fixture!("phone-reader-queued-sends-v1/08-newest-page-after-delivery.json"),
        };
        super::page(raw.as_bytes()).unwrap()
    };
    let queued = page("06").queued;
    assert_eq!(queued.len(), 2);
    assert!(
        queued
            .iter()
            .all(|send| send.state == "queued" && !send.unsent())
    );
    assert!(page("08").queued.is_empty());
    let notice = |n: usize| -> &'static str {
        match n {
            1 => {
                fixture!("phone-reader-queued-sends-v1/02-transcript-watch-opted-in.notice-1.json")
            }
            2 => {
                fixture!("phone-reader-queued-sends-v1/02-transcript-watch-opted-in.notice-2.json")
            }
            3 => {
                fixture!("phone-reader-queued-sends-v1/02-transcript-watch-opted-in.notice-3.json")
            }
            _ => {
                fixture!("phone-reader-queued-sends-v1/02-transcript-watch-opted-in.notice-8.json")
            }
        }
    };
    assert_eq!(queued_notice(notice(2).as_bytes()).unwrap().len(), 1);
    assert_eq!(
        queued_notice(notice(8).as_bytes()),
        Some(Vec::new()),
        "it emptied"
    );
    for answer in [1, 3] {
        assert_eq!(
            queued_notice(notice(answer).as_bytes()),
            None,
            "an answer isn't a list"
        );
    }
    assert_eq!(
        super::notice(notice(1).as_bytes()).unwrap().queued,
        Some(Vec::new())
    );
    let carried = super::notice(notice(3).as_bytes()).unwrap().queued.unwrap();
    assert_eq!(
        carried[0].client_message_id,
        "22d44c9a-187c-499c-bf40-b48958157e80"
    );
    // Applied, the list replaces the one held.
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(page("06")));
    transcript.apply(Update::Queued(queued_notice(notice(8).as_bytes()).unwrap()));
    assert!(transcript.queued.is_empty());
    // What a refused send's entry carries (`phone-reader-account-wait-v2`).
    let refused =
        queued_notice(fixture!("phone-reader-account-wait-v2/05-queued-limit.json").as_bytes())
            .unwrap();
    assert!(refused[0].unsent());
    assert_eq!(
        (refused[0].runner_code.as_deref(), refused[0].retry_after_ms),
        (Some("account_limit_exhausted"), Some(120_000))
    );
}

/// The watch asks Occipital for its notices of the list alone, as the
/// recorded opted-in watch did, and for the running call besides.
#[test]
fn an_occipital_watch_asks_for_the_held_sends() {
    let mut recorded: Value = serde_json::from_str(fixture!(
        "phone-reader-queued-sends-v1/02-transcript-watch-opted-in.request.json"
    ))
    .unwrap();
    let claim = recorded["claim"].clone();
    let harness = recorded["harness"].as_str().unwrap().to_owned();
    let session = recorded["session"].as_str().unwrap().to_owned();
    // The recorded request predates these history opt-ins.
    recorded["acceptRunning"] = true.into();
    if ordered_feed() {
        recorded["acceptOrderedFrames"] = true.into();
    }
    recorded["acceptTurnEnds"] = true.into();
    recorded["acceptTurnSaid"] = true.into();
    assert_eq!(watch_params(&harness, &session, claim), recorded);
}

/// A run stopped by an attachment the model can't take says so; when the
/// runner names only the provider's own code, it reads as any provider
/// refusal (`phone-reader-media-limit-v1`, files 01 and 02).
#[test]
fn a_run_stopped_by_an_attachment_limit_says_so() {
    let ending = |raw: &str| {
        let facts: Value = serde_json::from_str(raw).unwrap();
        let run: LastRun = serde_json::from_value(facts["lastRun"].clone()).unwrap();
        run.ending(4_102_444_000_000, crate::clock::Zone::Local)
            .unwrap()
    };
    let media = ending(fixture!(
        "phone-reader-media-limit-v1/01-last-run-media-limit.json"
    ));
    assert_eq!(
        (media.tone, media.words.as_str()),
        (
            Tone::Failed,
            "The reply stopped: an attachment is more than this model can take."
        )
    );
    // The runner names only the provider's own code, which Chat Views
    // doesn't pass on, so the error has no code and reads plainly.
    let provider = ending(fixture!(
        "phone-reader-media-limit-v1/02-last-run-provider-code-only.json"
    ));
    assert_eq!(provider.words, PLAIN_FAILURE);
    let queued = queued_notice(
        fixture!("phone-reader-media-limit-v1/03-unsent-media-limit.json").as_bytes(),
    )
    .unwrap();
    assert!(queued[0].unsent());
    assert_eq!(
        queued[0].runner_code.as_deref(),
        Some("media_limit_exceeded")
    );
}

/// A run that ended on a wait for the model's accounts reads as waiting,
/// never as failed, with the time it frees up when one is named; one no
/// account may serve reads as failed (`phone-reader-account-wait-v2`,
/// files 09 to 12).
#[test]
fn a_run_that_ended_on_the_models_accounts_waits_rather_than_fails() {
    let ending = |raw: &str| {
        let facts: Value = serde_json::from_str(raw).unwrap();
        let run: LastRun = serde_json::from_value(facts["lastRun"].clone()).unwrap();
        // Before the sample's reset time, so the time is named.
        run.ending(4_102_444_000_000, crate::clock::Zone::Local)
            .unwrap()
    };
    let limit = ending(fixture!(
        "phone-reader-account-wait-v2/09-run-end-limit.json"
    ));
    assert_eq!(limit.tone, Tone::Waiting);
    assert!(
        limit.words.starts_with(
            "No answer: the Fonso\u{2019}s account is at its usage limit. It resets in "
        ),
        "{}",
        limit.words
    );
    let selection = ending(fixture!(
        "phone-reader-account-wait-v2/10-run-end-selection.json"
    ));
    assert_eq!(selection.tone, Tone::Waiting);
    assert_eq!(
        selection.words,
        "No answer yet: no account could take this turn."
    );
    let untimed = ending(fixture!(
        "phone-reader-account-wait-v2/11-run-end-no-timing.json"
    ));
    assert_eq!(
        (untimed.tone, untimed.words.as_str()),
        (
            Tone::Waiting,
            "No answer: the Fonso\u{2019}s account is at its usage limit."
        )
    );
    let final_ = ending(fixture!(
        "phone-reader-account-wait-v2/12-run-end-final.json"
    ));
    assert_eq!(final_.tone, Tone::Failed);
    assert_eq!(
        final_.words,
        "No answer: none of the Fonso\u{2019}s accounts can take this turn."
    );
}

#[test]
fn a_failed_opencode_reply_carries_the_error_its_host_stored() {
    // Prefrontal's newest page with one failed reply per OpenCode 1 error
    // name, a completed reply and the person's messages, none of
    // them failed.
    let recorded = fixture_bytes!("phone-reader/opencode-failed-assistant.json");
    let served = serde_json::to_vec(&serde_json::json!({
        "result": serde_json::from_slice::<Value>(recorded).unwrap()
    }))
    .unwrap();
    let page = super::page(&served).unwrap();
    assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
    let failed: Vec<(&str, &MessageError)> = page
        .messages
        .iter()
        .filter_map(|m| Some((m.message_id.as_str(), m.error.as_ref()?)))
        .collect();
    assert_eq!(failed.len(), 6);
    let by_id = |id: &str| failed.iter().find(|(m, _)| *m == id).unwrap().1;
    let overloaded = by_id("failed-assistant-8");
    assert_eq!(
        (overloaded.status_code, overloaded.is_retryable),
        (Some(529), Some(true))
    );
    assert!(
        overloaded.summary().contains("may work"),
        "{}",
        overloaded.summary()
    );
    let refused = by_id("failed-assistant-3");
    assert!(refused.message.contains("thinking"));
    assert!(refused.summary().contains("refused this request (400)"));
    assert!(by_id("failed-assistant-4").summary().contains("signing in"));
    assert!(by_id("failed-assistant-5").message.is_empty());
    assert_eq!(by_id("failed-assistant-7").summary(), "The reply failed.");
    for id in ["completed-assistant", "user-question", "user-retry"] {
        let message = page.messages.iter().find(|m| m.message_id == id).unwrap();
        assert_eq!(message.error, None, "{id}");
    }
    // An error this app can't read leaves the message readable.
    let mut odd: Value = serde_json::from_slice(recorded).unwrap();
    odd["messages"][0]["error"] = "overloaded".into();
    let served = serde_json::to_vec(&serde_json::json!({ "result": odd })).unwrap();
    let page = super::page(&served).unwrap();
    assert!(page.unreadable.is_empty());
    assert_eq!(page.messages.len(), 9);
}

#[test]
fn a_newest_page_reads_its_messages_and_where_the_older_page_starts() {
    let page = page(fixture_bytes!("phone-reader/01-page-newest.reply.json")).unwrap();
    assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
    assert_eq!(page.before, Some(Before::Ordinal(6)));
    let shape: Vec<_> = page
        .messages
        .iter()
        .map(|m| (m.message_id.as_str(), m.ordinal, m.role.clone()))
        .collect();
    assert_eq!(shape[0], ("m6", Some(6), Role::Assistant));
    assert_eq!(shape[1], ("m7", Some(7), Role::Tool));
    // A text part and a tool call with its result's size.
    let first = &page.messages[0].parts;
    assert!(matches!(&first[0], Part::Text(text) if !text.is_empty()));
    assert!(
        matches!(&first[1], Part::Tool { tool, output_bytes: Some(59), arguments_truncated: false, .. } if tool == "bash")
    );
    // This runner records no write times yet.
    assert!(page.messages.iter().all(|m| m.created_at_ms.is_none()));
}

/// An OpenCode 2 reply as Occipital streams it live: a gap on the idle
/// chat, two batches of text frames stamped with `richUi`, then the
/// message's and the run's ends. Every frame is read, the stamp doesn't
/// set one aside, and the frames hold every word of the reply. They name
/// no place, so the ordered feed shows the reply once it is stored.
#[test]
fn an_opencode2_reply_streams_whole_through_the_live_lane() {
    let mut transcript = Transcript::default();
    let notices: [&[u8]; 4] = [
        fixture_bytes!("phone-reader-opencode2-live-v1/02-watch-notice.json"),
        fixture_bytes!("phone-reader-opencode2-live-v1/03-watch-notice.json"),
        fixture_bytes!("phone-reader-opencode2-live-v1/05-watch-notice.json"),
        fixture_bytes!("phone-reader-opencode2-live-v1/06-watch-notice.json"),
    ];
    let (mut words, mut ends) = (String::new(), 0);
    let mut text_frames = 0;
    for (at, body) in notices.iter().enumerate() {
        let notice = display(body).unwrap();
        if let Display::Frames(batch) = &notice {
            for one in &batch.frames {
                assert!(
                    one.frame != Frame::Other,
                    "notice {at} has a frame the app sets aside"
                );
                match &one.frame {
                    Frame::Text {
                        chunk, order: None, ..
                    } => {
                        text_frames += 1;
                        words.push_str(chunk);
                    }
                    Frame::End => ends += 1,
                    _ => {}
                }
            }
        }
        transcript.apply(Update::Display(notice));
    }
    assert_eq!(text_frames, 2);
    assert!(ends > 0, "the stream never ended the reply");
    assert!(
        words.starts_with("# Repotting a fern")
            && words.ends_with("keep it out of direct sun for a week."),
        "{words:?}"
    );
    // This runner doesn't order its replies yet: its frames name no
    // `order`, so on the ordered feed they place nothing live and the
    // reply shows once stored.
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
}

/// Occipital states the session's service tier beside its model, and
/// the page's model carries it.
#[test]
fn a_page_carries_the_heads_service_tier() {
    let page = page(fixture_bytes!(
        "phone-session-tier-v1/02-newest-page-fast.json"
    ))
    .unwrap();
    let model = page.model.expect("the page names the model");
    assert_eq!(model.service_tier.as_deref(), Some("fast"));
    assert_eq!(model.model, "claude-opus-4-1");
}

#[test]
fn a_pi_chat_reads_like_a_broca_one() {
    // A real Pi session on Thalamus's Pi runner, as Occipital serves it:
    // the call's result, stored by Pi as its own message, is folded into
    // the call and leaves a `tool` row with no parts.
    let page = page(fixture_bytes!("phone-reader-pi-v1/01-pi-newest-page.json")).unwrap();
    assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
    assert_eq!(page.before, None, "the first page offers no older one");
    let shape: Vec<_> = page
        .messages
        .iter()
        .map(|m| (m.ordinal, m.role.clone(), m.parts.len()))
        .collect();
    assert_eq!(
        shape[..4],
        [
            (Some(1), Role::User, 1),
            (Some(2), Role::Assistant, 1),
            (Some(3), Role::Tool, 0),
            (Some(4), Role::Assistant, 1),
        ]
    );
    assert_eq!(page.messages.len(), 8);
    assert!(matches!(
        &page.messages[1].parts[0],
        Part::Tool { tool, output_bytes: Some(10), .. } if tool == "bash"
    ));
}

/// How each recorded ending reads: Thalamus's OpenCode 2 runner ended a
/// real run each way, and Occipital served the session's newest page.
#[test]
fn each_recorded_run_ending_reads_in_words() {
    let ending = |bytes: &[u8]| {
        let page = page(bytes).unwrap();
        assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
        assert_eq!(
            page.activity,
            Some(Activity::Idle),
            "every recorded run ended"
        );
        page.last_run.unwrap().ending(0, crate::clock::Zone::Local)
    };
    let words = |bytes: &[u8]| ending(bytes).map(|ending| (ending.tone, ending.words));
    // A page's bytes, and the ending its line should say.
    type Expected<'a> = (&'a [u8], Option<(Tone, &'a str)>);
    let pages: [Expected; 7] = [
        (
            fixture_bytes!("phone-reader-run-endings-v1/01-completed-newest-page.json"),
            None,
        ),
        (
            fixture_bytes!("phone-reader-run-endings-v1/02-max-steps-newest-page.json"),
            Some((
                Tone::Stopped,
                "The Fonso reached its step limit, so the reply ended here.",
            )),
        ),
        (
            fixture_bytes!("phone-reader-run-endings-v1/03-error-provider-newest-page.json"),
            // A permanent error with no code: nothing says who stopped it.
            Some((Tone::Failed, PLAIN_FAILURE)),
        ),
        (
            fixture_bytes!(
                "phone-reader-run-endings-v1/04-error-compaction-unavailable-newest-page.json"
            ),
            Some((
                Tone::Failed,
                "The Fonso couldn\u{2019}t make room in its context, so the reply never \
                 started.",
            )),
        ),
        (
            fixture_bytes!(
                "phone-reader-run-endings-v1/05-completed-tool-not-offered-newest-page.json"
            ),
            None,
        ),
        (
            fixture_bytes!("phone-reader-run-endings-v1/06-cancelled-newest-page.json"),
            Some((Tone::Stopped, "The reply was stopped before it finished.")),
        ),
        (
            fixture_bytes!("phone-reader-run-endings-v1/07-interrupted-newest-page.json"),
            Some((
                Tone::Failed,
                "The Fonso\u{2019}s runner restarted during this reply, so it didn\u{2019}t finish.",
            )),
        ),
    ];
    for (i, (bytes, expected)) in pages.into_iter().enumerate() {
        let expected = expected.map(|(tone, words)| (tone, words.to_string()));
        assert_eq!(words(bytes), expected, "set {}", i + 1);
    }
}

/// A run its host interrupted, or whose host process exited, ended
/// without failing: the line says so quietly, as the phone does. Only a
/// runner that restarted keeps its own line.
#[test]
fn a_run_the_host_interrupted_reads_as_an_interruption() {
    let ending = |reason: &str| {
        let run: LastRun = serde_json::from_value(serde_json::json!({
            "runId": "run_1", "state": "interrupted", "reason": reason,
        }))
        .unwrap();
        run.ending(0, crate::clock::Zone::Local)
            .map(|ending| (ending.tone, ending.words))
    };
    for reason in ["host_interrupted", "host_exited", "something_new"] {
        assert_eq!(
            ending(reason),
            Some((
                Tone::Stopped,
                "The reply was interrupted before it finished.".into()
            )),
            "{reason}"
        );
    }
    assert_eq!(
        ending("runner_crash"),
        Some((
            Tone::Failed,
            "The Fonso\u{2019}s runner restarted during this reply, so it didn\u{2019}t finish."
                .into()
        ))
    );
}

/// A run waiting for an account reads one line with no time, since the
/// runner asks again every few seconds; the phone shows the same line.
#[test]
fn an_account_search_wait_reads_one_line_without_a_time() {
    for reason in ACCOUNT_SEARCH {
        let run: LastRun = serde_json::from_value(serde_json::json!({
            "runId": "r1",
            "state": "active",
            "awaits": {"party": "runner", "reason": reason, "sinceMs": 0, "nextMs": 5_000},
        }))
        .unwrap();
        let ending = run.ending(1_000, crate::clock::Zone::Local).unwrap();
        assert_eq!(
            (ending.tone, ending.words.as_str()),
            (Tone::Waiting, ACCOUNT_SEARCH_LINE),
            "{reason}"
        );
    }
}

/// How each ending the runner doesn't reach yet reads. These samples are
/// session details, which the app doesn't read; their `lastRun` has the
/// shape a page and a watch notice carry.
#[test]
fn each_other_run_ending_reads_in_words() {
    let run = |bytes: &[u8]| -> LastRun {
        let reply: Value = serde_json::from_slice(bytes).unwrap();
        let body = reply.get("result").unwrap_or(&reply);
        serde_json::from_value(body["lastRun"].clone()).unwrap()
    };
    let words = |bytes: &[u8], now: i64| {
        run(bytes)
            .ending(now, crate::clock::Zone::Local)
            .map(|e| (e.tone, e.words))
    };
    let failed = |words: &str| Some((Tone::Failed, words.to_string()));
    let waiting = |words: &str| Some((Tone::Waiting, words.to_string()));
    let s = |name: &str| -> &'static [u8] {
        match name {
            "S1" => fixture_bytes!(
                "phone-reader-run-endings-v1/S1-active-compaction-wait-details-synthetic.json"
            ),
            "S2" => fixture_bytes!(
                "phone-reader-run-endings-v1/S2-active-context-ceiling-wait-details-synthetic.json"
            ),
            "S3" => fixture_bytes!(
                "phone-reader-run-endings-v1/S3-paused-auth-required-details-synthetic.json"
            ),
            "S4" => fixture_bytes!(
                "phone-reader-run-endings-v1/S4-paused-restart-details-synthetic.json"
            ),
            "S5" => fixture_bytes!(
                "phone-reader-run-endings-v1/S5-context-ceiling-details-synthetic.json"
            ),
            "S6" => fixture_bytes!(
                "phone-reader-run-endings-v1/S6-error-transient-details-synthetic.json"
            ),
            "S7" => fixture_bytes!(
                "phone-reader-run-endings-v1/S7-error-auth-required-details-synthetic.json"
            ),
            "S8" => fixture_bytes!(
                "phone-reader-run-endings-v1/S8-error-provider-unavailable-details-synthetic.json"
            ),
            _ => fixture_bytes!(
                "phone-reader-run-endings-v1/S9-error-context-overflow-details-synthetic.json"
            ),
        }
    };
    assert_eq!(
        words(s("S1"), 0),
        waiting("Waiting while its context is summarized.")
    );
    assert_eq!(
        words(s("S2"), 0),
        waiting("Waiting for room in its context.")
    );
    assert_eq!(
        words(s("S3"), 0),
        waiting("Waiting for you to sign in to the model\u{2019}s provider.")
    );
    assert_eq!(
        words(s("S4"), 0),
        waiting("Waiting for the Fonso\u{2019}s runner to restart.")
    );
    assert_eq!(
        words(s("S5"), 0),
        Some((
            Tone::Stopped,
            "The Fonso\u{2019}s context is full, so the reply ended here.".into()
        ))
    );
    assert_eq!(
        words(s("S6"), 0),
        failed("A temporary error stopped the reply.")
    );
    assert_eq!(
        words(s("S7"), 0),
        failed("The model\u{2019}s provider needs you to sign in again.")
    );
    // Until the provider can be used again, the line names when; after
    // that moment, it names no time.
    // (Whether that moment shows with its day depends on the computer's
    // time zone, which `moment`'s own test covers.)
    let resets = run(s("S8")).error.unwrap().resets_at_ms.unwrap();
    let before = resets - 60_000;
    assert_eq!(
        words(s("S8"), before),
        failed(&format!(
            "The model\u{2019}s provider isn\u{2019}t available until {}.",
            super::moment(resets, before, crate::clock::Zone::Local)
        ))
    );
    assert_eq!(
        words(s("S8"), resets),
        failed("The model\u{2019}s provider isn\u{2019}t available right now.")
    );
    assert_eq!(
        words(s("S9"), 0),
        failed("The reply didn\u{2019}t fit in the Fonso\u{2019}s context.")
    );
    // A run that simply goes on says nothing, and neither does a state
    // this app doesn't know.
    for state in ["active", "a_state_from_later"] {
        let run = LastRun {
            run_id: "run_1".into(),
            state: state.into(),
            ..Default::default()
        };
        assert_eq!(run.ending(0, crate::clock::Zone::Local), None, "{state}");
    }
}

/// A later moment shows as a time of day on the same day, and with its
/// day otherwise, in the computer's time zone.
#[test]
fn a_later_moment_names_its_day_only_when_it_isnt_today() {
    use chrono::{Local, NaiveTime, TimeZone as _};
    let at = |days: i64, hour: u32| {
        let date = Local::now().date_naive() + chrono::Duration::days(days);
        let time = NaiveTime::from_hms_opt(hour, 0, 0).unwrap();
        Local
            .from_local_datetime(&date.and_time(time))
            .earliest()
            .unwrap()
            .timestamp_millis()
    };
    let (noon, evening, tomorrow) = (at(0, 12), at(0, 18), at(1, 18));
    assert_eq!(
        super::moment(evening, noon, crate::clock::Zone::Local),
        crate::clock::clock(evening, crate::clock::Zone::Local)
    );
    assert_eq!(
        super::moment(tomorrow, noon, crate::clock::Zone::Local),
        format!(
            "{} {}",
            crate::clock::day(tomorrow, crate::clock::Zone::Local),
            crate::clock::clock(tomorrow, crate::clock::Zone::Local)
        )
    );
}

#[test]
fn a_call_the_provider_ran_is_marked_and_a_call_this_computer_ran_is_not() {
    // Occipital's set marks the call its provider ran, a hosted tool, on
    // the newest page and on the exact read of its message.
    let tools = |body: &[u8]| -> Vec<(String, bool)> {
        page(body)
            .unwrap()
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|part| match part {
                Part::Tool {
                    tool,
                    provider_executed,
                    ..
                } => Some((tool.clone(), *provider_executed)),
                _ => None,
            })
            .collect()
    };
    let marked = [("bash".to_string(), true)];
    assert_eq!(
        tools(fixture_bytes!(
            "phone-reader-provider-tools-v1/01-newest-page.json"
        )),
        marked
    );
    assert_eq!(
        tools(fixture_bytes!(
            "phone-reader-provider-tools-v1/02-exact-read.json"
        )),
        marked
    );
    // A page of calls this computer ran carries no mark.
    let unmarked = tools(fixture_bytes!(
        "phone-reader-tool-times-v1/01-opencode-newest-page.json"
    ));
    assert!(!unmarked.is_empty());
    assert!(
        unmarked.iter().all(|(_, provider)| !provider),
        "{unmarked:?}"
    );
}

#[test]
fn a_file_on_a_message_reads_with_its_name_type_and_size() {
    // Occipital's page of an OpenCode 2 chat: a message of text and an
    // image, then a message of the image alone.
    let page = page(fixture_bytes!(
        "phone-reader-files-v1/01-files-newest-page.json"
    ))
    .unwrap();
    assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
    let pixel = Part::File {
        name: Some("pixel.png".into()),
        mime: Some("image/png".into()),
        bytes: Some(69),
        sha256: None,
        width: None,
        height: None,
        video: None,
    };
    let parts: Vec<_> = page.messages.iter().map(|m| m.parts.clone()).collect();
    assert!(matches!(&parts[0][..], [Part::Text(_), file] if *file == pixel));
    assert_eq!(parts[1], [pixel]);
}

#[test]
fn a_file_reads_with_its_digest_and_an_image_with_its_size() {
    // Occipital's second set: images carry their digest and their size
    // as drawn (the photo is turned upright, 4 wide and 8 tall), and a
    // PDF its digest alone.
    let page = page(fixture_bytes!(
        "phone-reader-files-v2/01-files-newest-page.json"
    ))
    .unwrap();
    let files: Vec<_> = page
        .messages
        .iter()
        .flat_map(|m| m.parts.iter())
        .filter_map(|part| match part {
            Part::File {
                name,
                sha256,
                width,
                height,
                ..
            } => Some((name.clone().unwrap(), sha256.is_some(), *width, *height)),
            _ => None,
        })
        .collect();
    assert_eq!(
        files,
        [
            ("pixel.png".to_string(), true, Some(1), Some(1)),
            ("pixel.png".to_string(), true, Some(1), Some(1)),
            ("photo.jpg".to_string(), true, Some(4), Some(8)),
            ("notes.pdf".to_string(), true, None, None),
        ]
    );
}

#[test]
fn a_page_names_the_effort_a_runner_falls_back_to() {
    let page = page(fixture_bytes!(
        "phone-session-default-effort-v1/02-newest-page-default-effort.json"
    ))
    .unwrap();
    let model = page.model.unwrap();
    assert_eq!(model.variant, None);
    assert_eq!(model.default_variant.as_deref(), Some("xhigh"));
}

#[test]
fn a_page_with_write_times_and_the_next_model_reads_both() {
    let page = page(&wrapped(fixture!("phone-reader/newest-page-model.json"))).unwrap();
    assert_eq!(page.messages[0].created_at_ms, Some(705));
    assert_eq!(page.activity, Some(Activity::Busy));
    let model = page.model.clone().unwrap();
    assert_eq!(
        (
            model.provider.as_str(),
            model.model.as_str(),
            model.variant.as_deref()
        ),
        ("anthropic", "claude-opus-4-1", Some("thinking"))
    );
    // The transcript keeps it, and a notice naming another model
    // replaces it.
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(page.clone()));
    assert_eq!(transcript.model, page.model);
    let claimed = notice(fixture_bytes!("phone-reader/matched-claim-model.json")).unwrap();
    let mut next = claimed.model.expect("the notice names the next model");
    next.variant = Some("high".into());
    transcript.apply(Update::Model(next.clone()));
    assert_eq!(transcript.model, Some(next));
}

#[test]
fn a_display_notice_ending_a_reply_says_so_and_others_do_not() {
    let ending = display(fixture_bytes!("phone-watch-v1.3/display-incremental.json")).unwrap();
    assert!(ending.ends_a_reply());
    assert!(Display::baseline(Frame::End).ends_a_reply());
    let text = Frame::Text {
        message_id: "m".into(),
        order: Some(0),
        reasoning: false,
        chunk: "hi".into(),
        rich_ui: None,
        reply_method: ReplyMethod::Unknown,
    };
    assert!(!Display::frames(vec![text, Frame::Gap]).ends_a_reply());
    assert!(!Display::expired(7).ends_a_reply());
}

fn assistant(id: &str, parts: Vec<Part>) -> Message {
    Message {
        message_id: id.into(),
        ordinal: Some(1),
        role: Role::Assistant,
        reply_method: ReplyMethod::Unknown,
        parts,
        created_at_ms: None,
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

#[test]
fn a_message_that_arrives_again_replaces_the_one_held_and_a_new_one_follows() {
    let message = |id: &str, ordinal: u64, text: &str| Message {
        message_id: id.into(),
        ordinal: Some(ordinal),
        role: Role::Assistant,
        reply_method: ReplyMethod::Unknown,
        parts: vec![Part::Text(text.into())],
        created_at_ms: None,
        client_message_id: None,
        marks: Default::default(),
        rich_ui: None,
        error: None,
        model_fallback: None,
        runner_entry: None,
        host_frames: Vec::new(),
        orders: Vec::new(),
    };
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(Page {
        messages: vec![message("a", 1, "first"), message("b", 2, "half a rep")],
        unreadable: Vec::new(),
        before: None,
        empty_reason: None,
        version: Some("v".into()),
        held_copy: None,
        activity_token: None,
        activity: None,
        model: None,
        last_run: None,
        sender: None,
        accepts: None,
        history_intake: false,
        host_unknown: false,
        queued: Vec::new(),
        running: None,
        live_ids: Vec::new(),
        turn_ends: None,
        turn_said: None,
        fallback: None,
    }));
    transcript.apply(Update::Turns(vec![
        message("b", 2, "half a reply, now whole"),
        message("c", 3, "next"),
    ]));
    let shape: Vec<_> = transcript
        .messages
        .iter()
        .map(|m| (m.message_id.as_str(), m.parts.clone()))
        .collect();
    assert_eq!(
        shape,
        [
            ("a", vec![Part::Text("first".into())]),
            ("b", vec![Part::Text("half a reply, now whole".into())]),
            ("c", vec![Part::Text("next".into())]),
        ]
    );
    assert_eq!(transcript.state, State::Live);
}

/// What the app holds before each claim vector: the vectors' first
/// message, under the version before the rewrite.
fn held() -> Held {
    Held {
        floor: "restart-0".into(),
        newest: "restart-0".into(),
        version: "activity-202a9493-2".into(),
        copy: None,
        watched_floor: Arc::default(),
    }
}

#[test]
fn a_matched_answer_appends_and_moves_the_claim_to_the_newest_message() {
    let claimed = notice(fixture_bytes!("phone-reader/opencode-matched.json")).unwrap();
    let (next, update) = held().after(&claimed).unwrap();
    assert!(
        matches!(update, Update::Turns(ref turns) if turns.len() == 1 && turns[0].message_id == "restart-1")
    );
    assert_eq!(
        next,
        Held {
            newest: "restart-1".into(),
            ..held()
        }
    );
}

#[test]
fn a_matched_answer_that_vouches_for_nothing_is_refused() {
    let mut body: Value =
        serde_json::from_slice(fixture_bytes!("phone-reader/opencode-matched.json")).unwrap();
    body.as_object_mut().unwrap().remove("vouchedFromMessageId");
    assert!(notice(&serde_json::to_vec(&body).unwrap()).is_err());
}

#[test]
fn a_rewrite_replaces_held_history_from_its_first_message_and_takes_the_new_version() {
    let claimed = notice(fixture_bytes!("phone-reader/opencode-diverged.json")).unwrap();
    let (next, update) = held().after(&claimed).unwrap();
    let Update::Rewritten(messages) = update else {
        panic!("a rewrite")
    };
    assert_eq!(
        messages
            .iter()
            .map(|m| m.message_id.as_str())
            .collect::<Vec<_>>(),
        ["restart-0", "restart-1"]
    );
    assert_eq!(
        next,
        Held {
            newest: "restart-1".into(),
            version: "activity-202a9493-3".into(),
            ..held()
        }
    );

    let claimed = notice(fixture_bytes!("phone-reader/opencode-cursor-expired.json")).unwrap();
    let (next, update) = held().after(&claimed).unwrap();
    assert!(matches!(update, Update::Replaced(ref messages, None) if messages.len() == 2));
    assert_eq!(next.version, "activity-202a9493-3");
}

#[test]
fn a_rewrite_keeps_held_messages_older_than_it() {
    let message = |id: &str, ordinal: u64| Message {
        message_id: id.into(),
        ordinal: Some(ordinal),
        role: Role::Assistant,
        reply_method: ReplyMethod::Unknown,
        parts: vec![Part::Text(format!("{id} before"))],
        created_at_ms: None,
        client_message_id: None,
        marks: Default::default(),
        rich_ui: None,
        error: None,
        model_fallback: None,
        runner_entry: None,
        host_frames: Vec::new(),
        orders: Vec::new(),
    };
    let mut transcript = Transcript {
        messages: vec![message("a", 1), message("b", 2), message("c", 3)],
        ..Transcript::default()
    };
    let mut rewritten = message("b", 2);
    rewritten.parts = vec![Part::Text("b after".into())];
    transcript.apply(Update::Rewritten(vec![rewritten.clone()]));
    assert_eq!(transcript.messages, [message("a", 1), rewritten]);
}

/// After an OpenCode restart, Prefrontal gave a session's messages new
/// ordinals: the same messages came back near 2^52. A rewrite with the
/// new ordinals must replace the held copies of those messages, not keep
/// them beside it.
#[test]
fn a_rewrite_that_numbers_history_anew_holds_each_message_once() {
    let message = |id: &str, ordinal: u64| Message {
        message_id: id.into(),
        ordinal: Some(ordinal),
        role: Role::Assistant,
        reply_method: ReplyMethod::Unknown,
        parts: vec![Part::Text(id.into())],
        created_at_ms: None,
        client_message_id: None,
        marks: Default::default(),
        rich_ui: None,
        error: None,
        model_fallback: None,
        runner_entry: None,
        host_frames: Vec::new(),
        orders: Vec::new(),
    };
    let base = 4_503_599_627_370_496;
    let ids = |transcript: &Transcript| -> Vec<String> {
        transcript
            .messages
            .iter()
            .map(|m| m.message_id.clone())
            .collect()
    };
    // The rewrite starts at a held message: everything held from it on
    // is replaced, including `x`, which the rewrite no longer has.
    let mut transcript = Transcript {
        messages: vec![
            message("a", 31),
            message("b", 32),
            message("x", 33),
            message("c", 34),
        ],
        ..Transcript::default()
    };
    transcript.apply(Update::Rewritten(vec![
        message("b", base),
        message("c", base + 1),
        message("d", base + 2),
    ]));
    assert_eq!(ids(&transcript), ["a", "b", "c", "d"]);
    // The rewrite starts at a message not held: what is held stays
    // before it, but a held copy of a message it carries goes.
    let mut transcript = Transcript {
        messages: vec![message("a", 31), message("b", 32)],
        ..Transcript::default()
    };
    transcript.apply(Update::Rewritten(vec![
        message("n", base),
        message("b", base + 1),
    ]));
    assert_eq!(ids(&transcript), ["a", "n", "b"]);
}

#[test]
fn an_older_page_goes_before_the_messages_held_without_repeating_any() {
    let newest = page(fixture_bytes!("phone-reader/01-page-newest.reply.json")).unwrap();
    let older = page(fixture_bytes!("phone-reader/02-page-older.reply.json")).unwrap();
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(newest.clone()));
    assert_eq!(transcript.older, Some(Before::Ordinal(6)));
    transcript.apply(Update::Older(older));
    let ordinals: Vec<u64> = transcript
        .messages
        .iter()
        .filter_map(|m| m.ordinal)
        .collect();
    assert_eq!(ordinals, [2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(transcript.older, Some(Before::Ordinal(2)));
    // A page that overlaps what is held adds nothing twice.
    transcript.apply(Update::Older(newest));
    assert_eq!(transcript.messages.len(), 8);
}

/// A page of Occipital's, wrapped as the daemon delivers it: `rows` each
/// as `(id, ordinal)`, an absent ordinal for history older than a cut,
/// and the page's way back.
fn reader_page(rows: &[(&str, Option<u64>)], back: Value) -> Vec<u8> {
    let rows: Vec<Value> = rows
        .iter()
        .map(|(id, ordinal)| {
            let mut row = serde_json::json!({ "messageId": id, "role": "user", "parts": [] });
            if let Some(ordinal) = ordinal {
                row["ordinal"] = Value::from(*ordinal);
            }
            row
        })
        .collect();
    let mut result = serde_json::json!({ "messages": rows, "version": "v" });
    if let Value::Object(back) = back {
        result.as_object_mut().unwrap().extend(back);
    }
    serde_json::to_vec(&serde_json::json!({ "result": result })).unwrap()
}

#[test]
fn an_empty_newest_page_that_points_back_wants_its_older_page_read() {
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(
        page(&reader_page(
            &[],
            serde_json::json!({ "nextBeforeCursor": "c1" }),
        ))
        .unwrap(),
    ));
    assert!(transcript.wants_older());
    // While it is read, it is not asked for twice; a failed read is not
    // retried by itself.
    transcript.reading_older = true;
    assert!(!transcript.wants_older());
    transcript.reading_older = false;
    transcript.older_error = Some("refused".into());
    assert!(!transcript.wants_older());
    // Its messages are the transcript's first rows.
    transcript.apply(Update::Older(
        page(&reader_page(
            &[("u1", None), ("u2", None)],
            serde_json::json!({ "reachedStart": true }),
        ))
        .unwrap(),
    ));
    assert_eq!(transcript.state, State::Live);
    assert_eq!(transcript.messages.len(), 2);
    assert!(!transcript.wants_older());
    // A new chat's empty page, which has reached its start, wants nothing.
    let mut new_chat = Transcript::default();
    new_chat.apply(Update::Page(
        page(&reader_page(
            &[],
            serde_json::json!({ "reachedStart": true }),
        ))
        .unwrap(),
    ));
    assert!(!new_chat.wants_older());
}

#[test]
fn older_history_past_a_cut_is_read_by_cursor_until_its_start() {
    // The oldest numbered page gives a cursor, not an ordinal, because
    // unnumbered history lies before it.
    let numbered = page(&reader_page(
        &[("n1", Some(1)), ("n2", Some(2))],
        serde_json::json!({ "nextBeforeCursor": "c1" }),
    ))
    .unwrap();
    assert_eq!(numbered.before, Some(Before::Cursor("c1".into())));
    assert_eq!(
        Before::Cursor("c1".into()).param(),
        ("beforeCursor", Value::from("c1"))
    );
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(numbered));
    // Unnumbered pages come oldest first and keep their own order.
    let first = page(&reader_page(
        &[("u3", None), ("u4", None)],
        serde_json::json!({ "nextBeforeCursor": "c2" }),
    ))
    .unwrap();
    transcript.apply(Update::Older(first));
    assert_eq!(transcript.older, Some(Before::Cursor("c2".into())));
    let start = page(&reader_page(
        &[("u1", None), ("u2", None)],
        serde_json::json!({ "reachedStart": true }),
    ))
    .unwrap();
    transcript.apply(Update::Older(start.clone()));
    let ids: Vec<&str> = transcript
        .messages
        .iter()
        .map(|m| m.message_id.as_str())
        .collect();
    assert_eq!(ids, ["u1", "u2", "u3", "u4", "n1", "n2"]);
    assert_eq!(transcript.older, None, "reading went on past the start");
    // A page read twice adds nothing twice.
    transcript.apply(Update::Older(start));
    assert_eq!(transcript.messages.len(), 6);
}

#[test]
fn a_moved_heads_history_pages_back_past_its_cut_as_recorded() {
    let sample = |name: &str| {
        let path = format!(
            "{}/../../fixtures/phone-reader-head-history-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        page(&std::fs::read(path).unwrap()).unwrap()
    };
    let numbered = sample("01-oldest-numbered-page");
    let ordinal = |messages: &[Message], at: usize| messages.get(at).and_then(|m| m.ordinal);
    assert_eq!(ordinal(&numbered.messages, 0), Some(1));
    assert_eq!(ordinal(&numbered.messages, 62), Some(63));
    // Unnumbered history lies before the cut, so the oldest numbered page
    // gives a cursor and no ordinal.
    let Some(Before::Cursor(cursor)) = numbered.before.clone() else {
        panic!("the oldest numbered page names no cursor");
    };
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(numbered));
    let first = sample("02-before-cursor-page-1");
    assert!(first.messages.iter().all(|m| m.ordinal.is_none()));
    assert_ne!(
        first.before,
        Some(Before::Cursor(cursor)),
        "the cursor did not move"
    );
    transcript.apply(Update::Older(first));
    transcript.apply(Update::Older(sample("03-before-cursor-page-2")));
    // Held oldest first: page 2, then page 1 ending at the cut, then the
    // numbered history from ordinal 1, with no message twice.
    let ids: Vec<&str> = transcript
        .messages
        .iter()
        .map(|m| m.message_id.as_str())
        .collect();
    assert_eq!(ids.len(), 163);
    let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), 163, "a message is held twice");
    assert_eq!(ids[49], "msg_0d0003100000ruY33iV73gEfGu");
    assert_eq!(ids[50], "msg_0d0003200000k5Yq4lr7lbUrl1");
    assert_eq!(ids[99], "msg_0d0006300000KSvqdHL5r1F5z6");
    assert_eq!(ordinal(&transcript.messages, 100), Some(1));
    assert!(
        matches!(transcript.older, Some(Before::Cursor(_))),
        "reading stopped before the session's start"
    );
}

#[test]
fn a_page_sent_newest_first_still_reads_oldest_first() {
    let row = |id: &str, ordinal: u64| serde_json::json!({ "messageId": id, "ordinal": ordinal, "role": "user", "parts": [] });
    let body = serde_json::to_vec(
        &serde_json::json!({ "result": { "messages": [row("c", 3), row("b", 2), row("a", 1)] } }),
    )
    .unwrap();
    let ids: Vec<_> = page(&body)
        .unwrap()
        .messages
        .into_iter()
        .map(|m| m.message_id)
        .collect();
    assert_eq!(ids, ["a", "b", "c"]);
}

#[test]
fn a_watch_notice_carries_the_turns_after_the_claim() {
    let claimed = notice(fixture_bytes!("phone-reader/06-watch-behind.notice-1.json")).unwrap();
    assert_eq!(claimed.outcome, Outcome::Matched);
    let ids: Vec<_> = claimed
        .new_turns
        .iter()
        .map(|m| m.message_id.as_str())
        .collect();
    assert_eq!(ids, ["m9"]);
}

#[test]
fn unreadable_parts_keep_the_rest_of_the_pinned_page_readable() {
    let newest = page(fixture_bytes!(
        "phone-reader-unreadable-part-v1/01-newest-page.json"
    ))
    .unwrap();
    assert!(newest.unreadable.is_empty());
    assert_eq!(newest.messages.len(), 2);
    let user = &newest.messages[0];
    assert_eq!(user.message_id, "msg_a");
    assert_eq!(user.role, Role::User);
    assert_eq!(
        user.parts,
        [
            Part::Text("Here is the screenshot.".into()),
            Part::Unreadable
        ]
    );
    assert_eq!(
        user.prose(),
        ("Here is the screenshot.".into(), String::new())
    );
    let answer = &newest.messages[1];
    assert_eq!(answer.message_id, "msg_b");
    assert_eq!(answer.role, Role::Assistant);
    assert_eq!(answer.parts.len(), 2);
    assert!(
        matches!(&answer.parts[0], Part::Tool { tool, output_bytes: Some(21), .. } if tool == "read")
    );
    assert_eq!(
        answer.parts[1],
        Part::Text("The screenshot shows the error.".into())
    );
    assert_eq!(
        answer.prose(),
        ("The screenshot shows the error.".into(), String::new())
    );

    let exact = page(fixture_bytes!(
        "phone-reader-unreadable-part-v1/02-exact-read.json"
    ))
    .unwrap();
    assert_eq!(exact.messages.len(), 1);
    assert_eq!(exact.messages[0].message_id, "msg_b");
    assert_eq!(exact.messages[0].parts.len(), 2);
    assert!(
        matches!(&exact.messages[0].parts[0], Part::Tool { tool, output_bytes: Some(21), .. } if tool == "read")
    );
    assert_eq!(exact.messages[0].parts[1], answer.parts[1]);
    assert_eq!(exact.messages[0].prose(), answer.prose());
}

#[test]
fn an_unknown_part_is_kept_by_its_type_and_an_unreadable_message_does_not_lose_the_page() {
    let body = serde_json::to_vec(&serde_json::json!({ "result": { "messages": [
        { "messageId": "a", "ordinal": 1, "role": "assistant", "parts": [{ "type": "image", "mime": "image/png" }] },
        { "messageId": "b", "ordinal": "two", "role": "user", "parts": [] },
        { "messageId": "c", "ordinal": 3, "role": "user", "parts": [{ "type": "text", "text": "hi" }] },
    ] } }))
    .unwrap();
    let page = page(&body).unwrap();
    assert_eq!(page.messages.len(), 2);
    assert_eq!(page.messages[0].parts, [Part::Other("image".into())]);
    assert_eq!(page.unreadable.len(), 1);
    assert!(page.unreadable[0].starts_with("b:"));
}

/// One of the phone's Stop samples, as text.
fn stop_sample(name: &str) -> &'static str {
    match name {
        "53-stop" => fixture!("phone-reader-stop-v1/53-stop.json"),
        "53-stop.request" => {
            fixture!("phone-reader-stop-v1/53-stop.request.json")
        }
        "54-stop-repeat" => {
            fixture!("phone-reader-stop-v1/54-stop-repeat.json")
        }
        "55-stop-unknown-run" => {
            fixture!("phone-reader-stop-v1/55-stop-unknown-run.json")
        }
        "56-stop-broca.refusal" => {
            fixture!("phone-reader-stop-v1/56-stop-broca.refusal.json")
        }
        "57-stop-newest-page-after" => {
            fixture!("phone-reader-stop-v1/57-stop-newest-page-after.json")
        }
        other => panic!("no sample {other}"),
    }
}

#[test]
fn stop_is_offered_only_while_the_run_goes_on_and_the_reader_lets_the_app_stop_it() {
    let after = page(stop_sample("57-stop-newest-page-after").as_bytes()).unwrap();
    assert_eq!(
        after.last_run,
        Some(LastRun {
            run_id: "run_038ba1e25b9c80d79afc70f6".into(),
            state: "cancelled".into(),
            ..Default::default()
        })
    );
    assert!(after.sender.as_ref().is_some_and(|sender| sender.interrupt));
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(after));
    assert_eq!(transcript.stoppable(), None, "the run was cancelled");
    // A notice that the next turn started.
    transcript.apply(Update::Run(LastRun {
        run_id: "run_next".into(),
        state: "active".into(),
        ..Default::default()
    }));
    assert_eq!(transcript.stoppable(), Some("run_next"));
    // A running turn without a `sender.interrupt` grant offers nothing.
    let mut reply: Value = serde_json::from_str(stop_sample("57-stop-newest-page-after")).unwrap();
    reply["result"]["lastRun"]["state"] = "active".into();
    reply["result"].as_object_mut().unwrap().remove("sender");
    let mut core = Transcript::default();
    core.apply(Update::Page(
        page(&serde_json::to_vec(&reply).unwrap()).unwrap(),
    ));
    assert_eq!(
        core.last_run.as_ref().map(|run| run.state.as_str()),
        Some("active")
    );
    assert_eq!(core.stoppable(), None);
}

/// Occipital's recording of a Stop on an Alfonso's own chat, hosted by
/// Broca, whose run waited on a tool result that never came: the run is
/// offered for Stop, the stop is the apps' own request and answers
/// `stopped`, and the next run, started by the messages queued behind
/// it, is offered in turn. A run paused for a restart resumes by itself
/// and offers no Stop.
/// A run that ended because the paid key's account has no credit left,
/// as Occipital serves it on details, the newest page and a claim's
/// answer (`phone-reader-out-of-credit-v1`), says so; a permanent error
/// that names no code keeps the general words.
#[test]
fn a_run_that_ran_out_of_credit_says_so() {
    let run_of = |raw: &str| -> LastRun {
        let body: Value = serde_json::from_str(raw).unwrap();
        serde_json::from_value(body["result"]["lastRun"].clone()).unwrap()
    };
    let out = run_of(fixture!(
        "phone-reader-out-of-credit-v1/01-details-out-of-credit.json"
    ));
    let page = page(
        fixture!("phone-reader-out-of-credit-v1/02-newest-page-out-of-credit.json").as_bytes(),
    )
    .unwrap();
    assert_eq!(page.last_run.as_ref(), Some(&out));
    let claimed = claim_reply(
        fixture!("phone-reader-out-of-credit-v1/03-claim-out-of-credit.json").as_bytes(),
    )
    .unwrap();
    assert_eq!(claimed.last_run.as_ref(), Some(&out));
    let ending = out.ending(0, crate::clock::Zone::Local).unwrap();
    assert_eq!(ending.tone, Tone::Failed);
    assert_eq!(
        ending.words,
        "No answer: the Fonso\u{2019}s account is out of credit."
    );
    let plain = run_of(fixture!(
        "phone-reader-out-of-credit-v1/04-details-permanent-no-code.json"
    ));
    assert_eq!(
        plain.ending(0, crate::clock::Zone::Local).unwrap().words,
        PLAIN_FAILURE,
        "an error with no code doesn't say the provider stopped it"
    );
}

/// A run its runner stopped under the runaway-reply rules, as Occipital
/// serves it (`phone-reader-run-stopped-v1`): each of the two causes has
/// its own line, word for word the phone's, and reads quietly, not as a
/// failure. Their class is `permanent`, whose general line would say
/// the model's provider refused the request, which is untrue for a stop
/// the runner made itself.
#[test]
fn a_run_its_runner_stopped_says_why_in_its_own_words() {
    for (sample, code, words) in [
        (
            fixture!("phone-reader-run-stopped-v1/01-last-run-output-limit.json"),
            "output_limit",
            "The reply stopped: the model hit its output limit three times in a row.",
        ),
        (
            fixture!("phone-reader-run-stopped-v1/02-last-run-tool-loop.json"),
            "tool_loop",
            "The reply stopped: the Fonso kept repeating the same action with the same result.",
        ),
    ] {
        let body: Value = serde_json::from_str(sample).unwrap();
        let run: LastRun = serde_json::from_value(body["lastRun"].clone()).unwrap();
        let error = run.error.as_ref().expect("the run ended in an error");
        assert_eq!(error.provider_code.as_deref(), Some(code));
        assert_eq!(error.class, "permanent", "{code}");
        let ending = run.ending(0, crate::clock::Zone::Local).unwrap();
        assert_eq!(ending.tone, Tone::Stopped, "{code}");
        assert_eq!(ending.words, words, "{code}");
    }
}

/// Every error code runner contract 0.10.2 names, on a run that ended
/// with class `permanent`. The line says the provider refused only
/// where the provider stopped the request. A stop on our side reads
/// plainly, and so do a code newer than this app and an error with no
/// code, which doesn't say who stopped it. The older name for an
/// account out of credit reads as the newer one does.
#[test]
fn a_permanent_error_blames_the_provider_only_where_the_provider_stopped_it() {
    const REFUSED: &str = "The model\u{2019}s provider refused the request.";
    const PLAIN: &str = "The reply stopped because of an error.";
    const NO_CREDIT: &str = "No answer: the Fonso\u{2019}s account is out of credit.";
    let words = |code: Option<&str>| {
        let mut error = serde_json::json!({ "class": "permanent" });
        if let Some(code) = code {
            error["providerCode"] = serde_json::json!(code);
        }
        let run: LastRun = serde_json::from_value(serde_json::json!({
            "error": error, "reason": "error", "runId": "r", "state": "error"
        }))
        .unwrap();
        let ending = run.ending(0, crate::clock::Zone::Local).unwrap();
        assert_eq!(ending.tone, Tone::Failed, "{code:?}");
        ending.words
    };
    assert_eq!(words(None), PLAIN);
    for code in [
        "provider_error",
        "cyber_policy",
        "bio_policy",
        "misalignment_policy_violation",
        "content_filter",
        "access_terminated_error",
        "output_ceiling",
        "response_deadline",
        "context_overflow",
    ] {
        assert_eq!(words(Some(code)), REFUSED, "{code}");
    }
    for code in [
        "host_policy_refused",
        "routing_decision_refused",
        "pre_user_unavailable",
        "account_changed",
        "a_code_newer_than_this_app",
    ] {
        assert_eq!(words(Some(code)), PLAIN, "{code}");
    }
    for code in ["billing_exhausted", "insufficient_quota"] {
        assert_eq!(words(Some(code)), NO_CREDIT, "{code}");
    }
    for (code, cause) in [
        ("tls_untrusted", "isn\u{2019}t trusted. A company network"),
        ("tls_expired", "has expired. Check the date and time"),
        ("tls_wrong_host", "something else answered"),
        (
            "proxy_unreachable",
            "proxy of the Fonso\u{2019}s computer doesn\u{2019}t answer",
        ),
        ("proxy_refused", "Whoever runs that network can allow it"),
        (
            "proxy_wants_sign_in",
            "wants a sign-in. Add it to the proxy settings",
        ),
    ] {
        let words = words(Some(code));
        assert!(words.starts_with("No answer: "), "{code}: {words}");
        assert!(words.contains(cause), "{code}: {words}");
    }
}

/// A code this app has no words for, on an error of another class,
/// keeps that class's line: a new cause that needs a sign-in still says
/// so.
#[test]
fn a_code_newer_than_the_app_keeps_the_line_of_its_class() {
    let run: LastRun = serde_json::from_value(serde_json::json!({
        "error": { "class": "auth_required", "providerCode": "a_code_newer_than_this_app" },
        "reason": "error", "runId": "r", "state": "error"
    }))
    .unwrap();
    assert_eq!(
        run.ending(0, crate::clock::Zone::Local).unwrap().words,
        "The model\u{2019}s provider needs you to sign in again."
    );
}

/// A run paused because its model account already runs as many replies
/// as it may, and one that ended that way, as Occipital serves them
/// (`phone-reader-capacity-wait-v1`). Both read as waits, never as
/// failures: the paused one names when its runner tries again while that
/// time is ahead, and leaves the time out once it isn't.
#[test]
fn a_run_waiting_for_a_busy_account_never_reads_as_failed() {
    let run_of = |raw: &str| -> LastRun {
        let body: Value = serde_json::from_str(raw).unwrap();
        serde_json::from_value(body["lastRun"].clone()).unwrap()
    };
    let paused = run_of(fixture!("phone-reader-capacity-wait-v1/01-paused.json"));
    // A second before the time the runner named.
    let ending = paused
        .ending(1_795_342_189_183, crate::clock::Zone::Local)
        .unwrap();
    assert_eq!(ending.tone, Tone::Waiting);
    assert!(
        ending.words.starts_with(
            "Waiting for the Fonso\u{2019}s account, which is busy with other replies. \
             Trying again at "
        ),
        "{}",
        ending.words
    );
    let past = run_of(fixture!(
        "phone-reader-capacity-wait-v1/02-paused-past-reset.json"
    ));
    assert_eq!(
        past.ending(1_795_342_200_000, crate::clock::Zone::Local)
            .unwrap()
            .words,
        "Waiting for the Fonso\u{2019}s account, which is busy with other replies."
    );
    // The first sample read after its time has passed says the same.
    assert_eq!(
        paused
            .ending(1_795_342_200_000, crate::clock::Zone::Local)
            .unwrap()
            .words,
        past.ending(1_795_342_200_000, crate::clock::Zone::Local)
            .unwrap()
            .words
    );

    let ended = run_of(fixture!("phone-reader-capacity-wait-v1/03-run-end.json"));
    let ending = ended
        .ending(1_795_342_189_183, crate::clock::Zone::Local)
        .unwrap();
    assert_eq!(ending.tone, Tone::Waiting);
    assert!(
        ending.words.starts_with(
            "No answer yet: this Fonso\u{2019}s model account is busy with other replies. \
             It\u{2019}s checked again at "
        ),
        "{}",
        ending.words
    );
    assert_eq!(
        ended
            .ending(1_795_342_200_000, crate::clock::Zone::Local)
            .unwrap()
            .words,
        "No answer yet: this Fonso\u{2019}s model account is busy with other replies."
    );
}

/// A run Broca paused because its account is at its limit, as Occipital
/// serves it on details, the newest page and a claim's answer
/// (`phone-reader-account-pause-v1`): it says it waits until the time the
/// runner named, never that it failed, and offers no Stop, since the
/// runner resumes it by itself. Once it resumed and finished, it reads as
/// any finished run.
#[test]
fn a_run_paused_on_an_account_limit_says_until_when_and_offers_no_stop() {
    let run_of = |raw: &str| -> LastRun {
        let body: Value = serde_json::from_str(raw).unwrap();
        serde_json::from_value(body["result"]["lastRun"].clone()).unwrap()
    };
    let paused = run_of(fixture!(
        "phone-reader-account-pause-v1/01-details-paused.json"
    ));
    assert_eq!(paused.resume_not_before_ms, Some(1_790_000_600_000));
    let page =
        page(fixture!("phone-reader-account-pause-v1/02-newest-page-paused.json").as_bytes())
            .unwrap();
    assert_eq!(page.last_run.as_ref(), Some(&paused));
    let claimed =
        claim_reply(fixture!("phone-reader-account-pause-v1/03-claim-paused.json").as_bytes())
            .unwrap();
    assert_eq!(claimed.last_run.as_ref(), Some(&paused));
    // Before the named time, it names it.
    let ending = paused
        .ending(1_790_000_000_000, crate::clock::Zone::Local)
        .unwrap();
    assert_eq!(ending.tone, Tone::Waiting);
    assert!(
        ending
            .words
            .starts_with("Waiting for the Fonso\u{2019}s account. Trying again at "),
        "{}",
        ending.words
    );
    // Past it, or with no time named, it still waits, without a time.
    let late = paused
        .ending(1_790_000_700_000, crate::clock::Zone::Local)
        .unwrap();
    assert_eq!(late.tone, Tone::Waiting);
    assert_eq!(late.words, "Waiting for the Fonso\u{2019}s account.");
    let mut transcript = Transcript::default();
    transcript.apply(Update::Sender(Sender {
        interrupt: true,
        ..Sender::default()
    }));
    transcript.apply(Update::Run(paused));
    assert_eq!(
        transcript.stoppable(),
        None,
        "Stop offered on a pause that ends by itself"
    );
    let finished = run_of(fixture!(
        "phone-reader-account-pause-v1/04-details-resumed-and-finished.json"
    ));
    assert_eq!(finished.resume_not_before_ms, None);
    assert_eq!(
        finished.ending(1_790_000_700_000, crate::clock::Zone::Local),
        None
    );
}

#[test]
fn run_awaits_v3_fixtures_match_the_published_checksums() {
    use sha2::{Digest, Sha256};

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-run-awaits-v3");
    let manifest = std::fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "2ef504abebd90104e090e97644a1087728ac166fa0b1fc677e955a7ac1b8b3b3"
    );
    assert_eq!(manifest.lines().count(), 44);
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        let bytes = std::fs::read(dir.join(name)).unwrap();
        assert_eq!(hex::encode(Sha256::digest(bytes)), digest, "{name}");
    }
}

/// A run that says what it waits on (`phone-reader-run-awaits-v2`) is
/// worded from those fields: why the runner holds it and when it goes
/// on, which try a retry is on, what the person must do, when the sender
/// may send again, and since when for a wait on someone this app doesn't
/// know, which never reads as a failure. A run that ended for good reads
/// as its state does.
#[test]
fn a_run_is_worded_from_what_it_waits_on() {
    let run_of = |raw: &str| -> LastRun {
        let body: Value = serde_json::from_str(raw).unwrap();
        serde_json::from_value(body["result"]["lastRun"].clone()).unwrap()
    };
    let since = 1_790_000_000_000;
    let at = |seconds: i64| since + seconds * 1000;
    let said = |name: &str| -> Option<Said> {
        let raw = std::fs::read_to_string(format!(
            "{}/../../fixtures/phone-reader-run-awaits-v2/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        run_of(&raw)
            .ending(since, crate::clock::Zone::Local)
            .and_then(|ending| ending.said)
    };
    let ending = |name: &str, seconds: i64| -> Option<(Tone, String)> {
        let raw = std::fs::read_to_string(format!(
            "{}/../../fixtures/phone-reader-run-awaits-v2/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let run = run_of(&raw);
        assert!(
            run.awaits.is_some() || name.contains("completed"),
            "{name} lost its awaits"
        );
        run.ending(at(seconds), crate::clock::Zone::Local)
            .map(|ending| (ending.tone, ending.words))
    };
    let now = at(1);
    let waits = |words: String| Some((Tone::Waiting, words));
    assert_eq!(
        ending("01-details-account-limit-floor-passed", 40),
        waits("Waiting for the Fonso\u{2019}s account.".into())
    );
    assert_eq!(
        ending("02-details-account-limit", 1),
        waits(format!(
            "Waiting for the Fonso\u{2019}s account. Trying again at {}.",
            moment(at(30), now, crate::clock::Zone::Local)
        ))
    );
    assert_eq!(
        ending("03-details-host-retry", 1),
        waits("Retrying in 2 s. Attempt 2.".into())
    );
    assert_eq!(ending("04-details-held-tool", 1), None);
    assert_eq!(
        ending("05-details-auth-required", 1),
        waits("Waiting for you to sign in to \u{201c}work account\u{201d}.".into())
    );
    assert_eq!(
        ending("06-details-terminal-account-wait", 1),
        waits(format!(
            "No answer yet. Sending again works from {}.",
            moment(at(30), now, crate::clock::Zone::Local)
        ))
    );
    assert_eq!(
        ending("07-details-terminal-retryable", 1),
        Some((
            Tone::Failed,
            "The reply stopped because of an error. Sending again may work.".into()
        ))
    );
    assert_eq!(
        ending("08-details-terminal-final", 1),
        Some((
            Tone::Failed,
            "The reply stopped because of an error.".into()
        ))
    );
    assert_eq!(ending("09-details-completed", 1), None);
    // The host's own words about its retry go with the line, to open
    // under it, never in it.
    let host = said("03-details-host-retry").expect("the host's words were lost");
    assert_eq!(
        (host.text.as_str(), host.who()),
        ("Retrying in 2 seconds.", "its host program".to_string())
    );
    assert_eq!(said("02-details-account-limit"), None);
    // A wait for a party this app doesn't know, with no time it is due,
    // says only that it waits, read now or days on.
    assert_eq!(
        ending("10-details-unknown-party-action", 1),
        waits("Waiting.".into())
    );
    assert_eq!(
        ending("10-details-unknown-party-action", 2 * 86_400),
        waits("Waiting.".into())
    );
}

/// Words the runner or a plugin wrote about a wait are quoted under the
/// line, captioned by whose they are, and never become the line. A wait
/// this app can't read is left out, and the rest of the run still reads.
#[test]
fn a_waits_own_words_are_quoted_and_an_unreadable_wait_is_left_out() {
    let run: LastRun = serde_json::from_value(serde_json::json!({
        "runId": "r1",
        "state": "paused",
        "reason": "account_limit",
        "awaits": {
            "party": "runner",
            "reason": "account_limit",
            "sinceMs": 1_790_000_000_000_i64,
            "message": {"text": "Waiting for the work account to reset", "from": "plugin"}
        }
    }))
    .unwrap();
    let ending = run
        .ending(1_790_000_001_000, crate::clock::Zone::Local)
        .unwrap();
    assert!(
        !ending.words.contains("work account to reset"),
        "{}",
        ending.words
    );
    let said = ending.said.unwrap();
    assert_eq!(said.text, "Waiting for the work account to reset");
    assert_eq!(said.who(), "its sign-in plugin");
    let unreadable: LastRun = serde_json::from_value(serde_json::json!({
        "runId": "r2",
        "state": "paused",
        "reason": "account_limit",
        "awaits": {"party": 5}
    }))
    .unwrap();
    assert_eq!(unreadable.awaits, None);
    assert_eq!(unreadable.reason.as_deref(), Some("account_limit"));
    assert_eq!(
        unreadable
            .ending(1_790_000_001_000, crate::clock::Zone::Local)
            .unwrap()
            .tone,
        Tone::Waiting
    );
}

/// A pause the phone words reads in its words; one the app has no words
/// for, with or without a reason, shows no line rather than a bare
/// "Paused.".
#[test]
fn a_pause_without_words_shows_no_line() {
    let paused = |reason: Option<&str>| -> Option<String> {
        let run: LastRun = serde_json::from_value(serde_json::json!({
            "runId": "r1",
            "state": "paused",
            "reason": reason,
        }))
        .unwrap();
        run.ending(1_790_000_001_000, crate::clock::Zone::Local)
            .map(|ending| ending.words)
    };
    assert_eq!(
        paused(Some("account_limit")).as_deref(),
        Some("Waiting for the Fonso\u{2019}s account.")
    );
    assert_eq!(paused(Some("maintenance_window")), None);
    assert_eq!(paused(None), None);
}

/// A Broca session no Alfonso owns, such as one of Magic Context's dreamer
/// runs, is read from Broca directly: its page and claim read like any
/// other, but carry no `sender`, so the app offers no Stop even while its
/// run goes on and no message takes a steer. Once Entorhinal records the
/// session, `sender` comes back with the details.
#[test]
fn a_session_no_alfonso_owns_reads_but_offers_nothing_to_do() {
    // The samples are the handlers' bodies; Occipital's reply wraps them.
    let wrapped = |raw: &str| format!(r#"{{"result":{raw}}}"#).into_bytes();
    let page = page(&wrapped(fixture!(
        "phone-reader-unrecorded-v1/01-newest-page.json"
    )))
    .expect("the page reads");
    assert!(!page.messages.is_empty());
    assert!(page.sender.is_none(), "no sender on the page");
    let run = page.last_run.clone().expect("its run");
    assert_eq!(run.state, "active");
    let mut transcript = Transcript {
        readable: Readable::Ready,
        ..Transcript::default()
    };
    transcript.apply(Update::Page(page));
    assert_eq!(transcript.stoppable(), None, "no Stop while it runs");
    assert!(!transcript.takes_steer());
    let claimed = claim_reply(&wrapped(fixture!(
        "phone-reader-unrecorded-v1/02-matched-claim.json"
    )))
    .expect("the claim reads");
    assert!(claimed.sender.is_none(), "no sender on the claim");
    let details = |raw: &str| -> Option<Sender> {
        let body: Value = serde_json::from_str(raw).unwrap();
        body.get("sender")
            .map(|sender| serde_json::from_value(sender.clone()).unwrap())
    };
    assert_eq!(
        details(fixture!("phone-reader-unrecorded-v1/03-details.json")),
        None
    );
    let recorded = details(fixture!(
        "phone-reader-unrecorded-v1/04-details-once-recorded.json"
    ))
    .expect("a recorded session names its sender");
    transcript.apply(Update::Sender(recorded));
    assert_eq!(transcript.stoppable(), Some(run.run_id.as_str()));
}

/// A run paused while its runner restarts offers Stop, as Occipital
/// serves it: the person need not wait for the restart to send again.
#[test]
fn a_run_paused_for_its_runner_to_restart_is_offered_for_stop() {
    let body: Value = serde_json::from_str::<Value>(fixture!(
        "phone-reader-restart-resume-v1/01-details-paused.json"
    ))
    .unwrap()["result"]
        .clone();
    let run: LastRun = serde_json::from_value(body["lastRun"].clone()).unwrap();
    let sender: Sender = serde_json::from_value(body["sender"].clone()).unwrap();
    assert_eq!(
        (run.state.as_str(), run.reason.as_deref()),
        ("paused", Some("restart"))
    );
    let mut transcript = Transcript::default();
    transcript.apply(Update::Sender(sender));
    transcript.apply(Update::Run(run.clone()));
    assert_eq!(transcript.stoppable(), Some(run.run_id.as_str()));
}

/// A notice that brings messages is logged by count and its first and
/// last id; one that brings none isn't logged.
#[test]
fn a_notice_that_brings_messages_is_logged_by_their_ids() {
    let raw = fixture!("phone-reader/matched-claim-model.json");
    let mut claimed = notice(raw.as_bytes()).unwrap();
    assert_eq!(
        notice_rows(&claimed).as_deref(),
        Some("a notice brought 1 new (m23..m23)")
    );
    claimed.new_turns.clear();
    assert_eq!(notice_rows(&claimed), None);
}

/// A chat reopened from the app's cache reads on from its claim, and
/// never reads a page; the claim's answer still says the app may stop
/// the run and add to the turn, so Stop and steering work in it.
#[test]
fn a_chat_read_on_from_its_claim_learns_what_the_app_may_do() {
    let raw = fixture!("phone-reader/matched-claim-model.json");
    let claimed = notice(raw.as_bytes()).unwrap();
    let sender = claimed.sender.clone().expect("the answer names the sender");
    assert!(sender.interrupt);
    let (tx, mut rx) = mpsc::unbounded_channel();
    apply_claimed(&held(), &claimed, &tx);
    let mut transcript = Transcript::default();
    while let Ok(update) = rx.try_recv() {
        transcript.apply(update);
    }
    assert_eq!(transcript.sender, sender, "the claim's sender was dropped");
    transcript.apply(Update::Run(LastRun {
        run_id: "run_now".into(),
        state: "active".into(),
        ..Default::default()
    }));
    assert_eq!(transcript.stoppable(), Some("run_now"));
}

#[test]
fn a_quiet_import_finishes_without_a_run_or_a_send() {
    let mut held = Held::from_page(
        &page(fixture_bytes!(
            "phone-reader-history-intake-v1/02-newest-page-intake-running.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut intake = true;
    let mut body = serde_json::json!({"claim":"matched", "vouchedFromMessageId":held.floor,
        "newTurns":[], "historyIntake":"running"});
    let notice = |held: &mut Held, intake: &mut bool, body: &Value| {
        take_notice(
            held,
            intake,
            "quiet",
            &serde_json::to_vec(body).unwrap(),
            &tx,
        )
    };
    assert_eq!(notice(&mut held, &mut intake, &body), Watch::Kept);
    assert!(intake);
    body.as_object_mut().unwrap().remove("historyIntake");
    assert_eq!(
        notice(&mut held, &mut intake, &body),
        Watch::Read,
        "the first complete claim must reread the newest page"
    );
    assert!(!intake);
    assert_eq!(notice(&mut held, &mut intake, &body), Watch::Kept);
}

/// A chat whose program the runner lost touch with says so on its newest
/// page, as Occipital recorded it, and loses the mark once the program
/// is found, under the same version. A claim's answer with the session's
/// facts and no mark says it was found; one with no facts says nothing.
#[test]
fn a_chat_whose_program_was_lost_says_so_until_it_is_found() {
    let lost = page(fixture_bytes!(
        "phone-reader-host-unknown-v1/02-newest-page-host-unknown.json"
    ))
    .unwrap();
    let found = page(fixture_bytes!(
        "phone-reader-host-unknown-v1/04-newest-page-host-found.json"
    ))
    .unwrap();
    assert!(lost.host_unknown && !found.host_unknown);
    assert_eq!(lost.version, found.version);
    let key: Key = ("opencode2".into(), "ses_head".into());
    let mut all = Transcripts::default();
    all.apply_test(&key, Update::Page(lost));
    assert!(all.of(&key).unwrap().host_unknown);
    assert_eq!(
        all.of(&key)
            .unwrap()
            .last_run
            .as_ref()
            .map(|r| r.state.as_str()),
        Some("active"),
        "the run stays active while the program is lost"
    );
    all.apply_test(&key, Update::Page(found));
    assert!(!all.of(&key).unwrap().host_unknown);

    let answer = |facts: bool, mark: bool| {
        let mut body = serde_json::json!({
            "claim": "matched", "vouchedFromMessageId": "m1", "newTurns": [],
        });
        if facts {
            body["activity"] = "busy".into();
        }
        if mark {
            body["host"] = "unknown".into();
        }
        notice(&serde_json::to_vec(&body).unwrap()).unwrap()
    };
    assert_eq!(answer(false, false).host_unknown, None);
    assert_eq!(answer(true, true).host_unknown, Some(true));
    assert_eq!(answer(true, false).host_unknown, Some(false));
}

/// The facts read after a stop of an old run replace the held run, so
/// Stop names the run that is active; the held messages stay as they were.
#[test]
fn facts_read_again_name_the_run_that_is_active() {
    let key: Key = ("opencode2".into(), "ses_stale".into());
    let mut all = Transcripts::default();
    let mut held = Transcript::default();
    held.sender.interrupt = true;
    held.last_run = Some(LastRun {
        run_id: "run_old".into(),
        state: "active".into(),
        ..Default::default()
    });
    all.hold_for_test(key.clone(), held);
    assert_eq!(all.of(&key).unwrap().stoppable(), Some("run_old"));
    let page = page(fixture_bytes!(
        "phone-reader-host-unknown-v1/02-newest-page-host-unknown.json"
    ))
    .unwrap();
    let messages = all.of(&key).unwrap().messages.len();
    all.apply_facts(&key, page);
    let after = all.of(&key).unwrap();
    assert_eq!(
        after.last_run.as_ref().map(|r| r.run_id.as_str()),
        Some("r1")
    );
    assert_eq!(
        after.messages.len(),
        messages,
        "the facts read changed the messages"
    );
}

#[test]
fn a_read_with_a_claim_answers_only_what_is_new() {
    let claimed = claim_reply(fixture_bytes!("phone-reader/04-claim-behind.reply.json")).unwrap();
    assert_eq!(claimed.outcome, Outcome::Matched);
    // A reply's answer is inside `{"result": ...}`; a notice's bare body
    // is not a reply.
    assert!(claim_reply(fixture_bytes!("phone-reader/06-watch-behind.notice-1.json")).is_err());
    // Applied to the claim the app held, it sends the new message and
    // moves the claim's newest message from m8 to m9, keeping its floor.
    let held = Held {
        floor: "m6".into(),
        newest: "m8".into(),
        version: "history:0:lineage:b1e99ee9-edce-4f82-9b7d-0f8d60beb737".into(),
        copy: None,
        watched_floor: Arc::default(),
    };
    let (tx, mut rx) = mpsc::unbounded_channel();
    let next = apply_claimed(&held, &claimed, &tx).unwrap();
    assert_eq!(next.newest, "m9");
    let mut sent = Vec::new();
    while let Ok(update) = rx.try_recv() {
        sent.push(update);
    }
    assert!(
        matches!(
            sent.as_slice(),
            [.., Update::Turns(turns), Update::Held(Some(now))]
                if turns.len() == 1 && *now == next
        ),
        "the window got no new turn, or not what is held after it"
    );
}

#[test]
fn transcripts_nothing_shows_stay_within_their_limits() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let key = |i: usize| -> Key { ("opencode".into(), format!("ses_{i:03}")) };
    // One held by a pane, and more let go than are kept, all reading.
    // Each let go one's number orders it: ses_001 was let go first.
    let mut all = Transcripts::default();
    for i in 0..=KEPT + 2 {
        let task = runtime.spawn(std::future::pending::<()>());
        all.by.insert(
            key(i),
            Transcript {
                follow: Reading::held(&task),
                users: usize::from(i == 0),
                let_go: (i > 0).then_some(i as u64),
                ..Transcript::default()
            },
        );
    }
    all.trim();
    // The held one stays and reads on; of those let go, the last let go
    // stay.
    assert!(all.by[&key(0)].follow.is_some());
    assert_eq!(all.by.len(), KEPT + 1);
    assert!(!all.by.contains_key(&key(1)) && !all.by.contains_key(&key(2)));
    // Of the kept, only the last let go still read.
    let following: Vec<usize> = (1..=KEPT + 2)
        .filter(|i| all.by.get(&key(*i)).is_some_and(|t| t.follow.is_some()))
        .collect();
    assert_eq!(
        following,
        ((KEPT + 3 - FOLLOWING_KEPT)..=KEPT + 2).collect::<Vec<_>>()
    );
}

/// The chats on screen hold three watches each on their host and kept
/// ones one each, so with many on screen fewer kept chats go on reading,
/// leaving room on the host for reads and sends.
#[test]
fn kept_chats_read_on_only_while_the_chats_shown_leave_room() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let key = |i: usize| -> Key { ("opencode2".into(), format!("ses_{i:03}")) };
    let following = |all: &Transcripts| {
        all.by
            .values()
            .filter(|held| held.users == 0 && held.follow.is_some())
            .count()
    };
    let mut all = Transcripts::default();
    // Ten let go and still reading; one chat on screen.
    for i in 0..11 {
        let task = runtime.spawn(std::future::pending::<()>());
        all.by.insert(
            key(i),
            Transcript {
                follow: Reading::held(&task),
                users: usize::from(i == 0),
                let_go: (i > 0).then_some(i as u64),
                ..Transcript::default()
            },
        );
    }
    all.trim();
    assert_eq!(following(&all), FOLLOWING_KEPT);
    // Six on screen: 18 of the 24 watches, so six kept read on.
    for i in 1..=5 {
        let task = runtime.spawn(std::future::pending::<()>());
        all.by.insert(
            key(100 + i),
            Transcript {
                follow: Reading::held(&task),
                users: 1,
                ..Transcript::default()
            },
        );
    }
    all.trim();
    assert_eq!(following(&all), WATCHES - 6 * WATCHES_SHOWN);
    assert!(
        all.by[&key(10)].follow.is_some() && all.by[&key(4)].follow.is_none(),
        "the ones let go longest ago should stop first"
    );
    // Showing another chat makes room for itself: the newest kept chat
    // shown again leaves fewer kept ones reading.
    all.acquire(&key(10), true);
    assert_eq!(following(&all), WATCHES - 7 * WATCHES_SHOWN);
}

/// The display stream asks for what Occipital's recorded `say` watch
/// asks for: running calls and a `say` message's words as written. It
/// also asks for the ordered feed, exactly as Chat Views' ordered watch
/// was recorded asking.
#[test]
fn the_display_watch_asks_for_say_words_and_running_calls() {
    let recorded: Value = serde_json::from_str(fixture!(
        "phone-reader-say-live-v1/01-session.display_watch.request.json"
    ))
    .unwrap();
    let asked = display::display_params("broca", "alfonso:head");
    for (member, value) in recorded["params"].as_object().unwrap() {
        assert_eq!(&asked[member], value, "{member}");
    }
    let mut ordered: Value = serde_json::from_str(fixture!(
        "phone-reader-ordered-v6/anthropic-01-session.display_watch.request.json"
    ))
    .unwrap();
    if !ordered_feed() {
        ordered["params"]
            .as_object_mut()
            .unwrap()
            .remove("acceptOrderedFrames");
    }
    assert_eq!(asked, ordered["params"]);
}

/// A chat shown again straight after nothing showed it, as when a pane
/// switches between the Chat and Transcript tabs, keeps watching its
/// display stream, so the reply being written stays. One that stays
/// hidden stops watching it once [`HIDE_AFTER`] has passed.
#[test]
fn a_chat_shown_again_at_once_keeps_its_display_stream() {
    let mut all = Transcripts::default();
    let key: Key = ("broca".into(), "ses_tabs".into());
    all.acquire(&key, false);
    let (shown, watching) = tokio::sync::watch::channel(true);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let handle = runtime.spawn(async {}).abort_handle();
    all.begin_follow(&key, Reading::new(handle, shown, None));
    let at = all.release(&key).unwrap();
    assert!(*watching.borrow(), "letting go stopped the stream at once");
    all.acquire(&key, false);
    all.hide_if_still_let_go(&key, at);
    assert!(*watching.borrow(), "a chat shown again stopped its stream");
    let at = all.release(&key).unwrap();
    all.hide_if_still_let_go(&key, at);
    assert!(!*watching.borrow(), "a hidden chat kept its stream");
}

#[test]
fn a_transcript_let_go_shows_again_at_once_with_what_it_held() {
    let mut all = Transcripts::default();
    let key: Key = ("opencode".into(), "ses_kept".into());
    all.acquire(&key, false);
    all.by.get_mut(&key).unwrap().messages =
        vec![assistant("m1", vec![Part::Text("Held.".into())])];
    all.release(&key);
    all.acquire(&key, false);
    assert!(all.followed(&key));
    assert_eq!(
        all.of(&key).map(|held| held.messages.len()),
        Some(1),
        "what it held is gone"
    );
}

/// A chat with no messages is watched from the version of its empty
/// page, and the first message's notice makes it a page the app holds,
/// as Occipital's recording shows.
#[test]
fn an_empty_chat_is_watched_from_its_version_until_a_message_lands() {
    let empty = page(fixture_bytes!(
        "phone-reader-empty-claim-v1/01-empty-page.json"
    ))
    .unwrap();
    assert!(empty.messages.is_empty());
    let version = empty.version.unwrap();
    let watch: Value = serde_json::from_str(fixture!(
        "phone-reader-empty-claim-v1/03-empty-claim-watch-first-message.request.json"
    ))
    .unwrap();
    assert_eq!(empty_claim(&version), watch["params"]["claim"]);
    let first = notice(fixture_bytes!(
        "phone-reader-empty-claim-v1/03-empty-claim-watch-first-message.json"
    ))
    .unwrap();
    let (held, update) = after_empty(&version, &first).unwrap();
    assert_eq!(
        held.claim(),
        serde_json::json!({
            "heldFloorMessageId": "m0", "heldVersion": version, "sinceMessageId": "m0",
        })
    );
    let Update::Replaced(messages, _) = update else {
        panic!("the first message didn't replace the empty page");
    };
    assert!(matches!(&messages[0].parts[0], Part::Text(text) if text == "Hello"));
    // A page that is still empty holds nothing, so the page is read again.
    let still_empty = Claimed {
        resync: Some(Vec::new()),
        ..first
    };
    assert!(after_empty(&version, &still_empty).is_none());
}

/// Broca renumbered a chat's messages from 1 when it moved to runner
/// contract 0.8, under a new history version. A chat the app holds from
/// before, as a saved chat does, claims the old version; the reader
/// answers `cursor_expired` with the whole newest page, which replaces
/// what the app held rather than merging with it by ordinal.
#[test]
fn a_chat_held_before_brocas_renumbering_is_replaced_whole() {
    let before = page(fixture_bytes!(
        "phone-reader-broca-renumber-v1/01-before-newest-page.json"
    ))
    .unwrap();
    let held = Held::of(&before.messages, before.version.as_deref()).unwrap();
    let asked: Value = serde_json::from_str(fixture!(
        "phone-reader-broca-renumber-v1/03-after-claim-held-before.request.json"
    ))
    .unwrap();
    assert_eq!(held.claim(), asked["params"]["claim"]);
    let claimed = claim_reply(fixture_bytes!(
        "phone-reader-broca-renumber-v1/03-after-claim-held-before.json"
    ))
    .unwrap();
    assert_eq!(claimed.outcome, Outcome::CursorExpired);
    let (now, update) = held.after(&claimed).unwrap();
    let after = page(fixture_bytes!(
        "phone-reader-broca-renumber-v1/02-after-newest-page.json"
    ))
    .unwrap();
    assert_eq!(Some(now.version.clone()), after.version);
    let Update::Replaced(messages, _) = update else {
        panic!("the renumbered page was not taken whole");
    };
    let numbered: Vec<_> = messages
        .iter()
        .map(|m| (m.message_id.as_str(), m.ordinal))
        .collect();
    assert_eq!(
        numbered,
        [
            ("m0", Some(1)),
            ("m1", Some(2)),
            ("m2", Some(3)),
            ("m3", Some(4))
        ]
    );
}

/// A Broca call's row gains its result in place while the page version
/// stays the same, so a claim from the row held before it is answered
/// `diverged` from that row: the held rows through `validThroughMessageId`
/// stay, and the resync, which starts with the row's new copy, replaces
/// the rest.
#[test]
fn a_row_changed_in_place_arrives_as_a_resync_from_it() {
    let output = |transcript: &Transcript, id: &str| {
        let message = transcript.messages.iter().find(|m| m.message_id == id)?;
        message.parts.iter().find_map(|part| match part {
            Part::Tool { output_bytes, .. } => Some(*output_bytes),
            _ => None,
        })
    };
    for (held_page, claim, kept) in [
        ("01-page-small", "04-claim-small", &[][..]),
        ("02-page-large", "05-claim-large", &["m40"][..]),
    ] {
        let read = |name: &str| {
            std::fs::read(format!(
                "{}/../../fixtures/phone-reader-in-place-v1/{name}.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap()
        };
        let before = page(&read(held_page)).unwrap();
        let held = Held::of(&before.messages, before.version.as_deref()).unwrap();
        let asked: Value = serde_json::from_slice(&read(&format!("{claim}.request"))).unwrap();
        assert_eq!(held.claim(), asked["params"]["claim"], "{claim}");
        let mut transcript = Transcript::default();
        transcript.apply(Update::Page(before));
        assert_eq!(
            output(&transcript, "m41"),
            Some(None),
            "{held_page}: still running"
        );

        let claimed = claim_reply(&read(claim)).unwrap();
        assert_eq!(claimed.outcome, Outcome::Diverged, "{claim}");
        let (now, update) = held.after(&claimed).unwrap();
        transcript.apply(update);
        let ids: Vec<&str> = transcript
            .messages
            .iter()
            .map(|m| m.message_id.as_str())
            .collect();
        let expected: Vec<&str> = kept.iter().copied().chain(["m41", "m42", "m43"]).collect();
        assert_eq!(ids, expected, "{claim}: held rows kept, the rest replaced");
        assert_eq!(
            output(&transcript, "m41"),
            Some(Some(14)),
            "{claim}: the call finished"
        );
        assert_eq!(now.newest, "m43", "{claim}");
    }
    // A claim from the page after the result matches with nothing new.
    let caught_up = claim_reply(fixture_bytes!(
        "phone-reader-in-place-v1/06-claim-caught-up.json"
    ))
    .unwrap();
    assert_eq!(caught_up.outcome, Outcome::Matched);
    assert!(caught_up.new_turns.is_empty());
}

/// A watch that sends a rewrite is kept: the reader goes on from the
/// history it sent, so the app only moves what it holds to match. The
/// same answers arrive here as a watch's notices, a rewrite and then a
/// match with nothing new.
#[test]
fn a_watch_is_kept_after_a_rewrite_and_holds_what_the_reader_now_claims() {
    // A watch notice is the answer itself, where a reply wraps it.
    let as_notice = |name: &str| {
        let reply: Value = serde_json::from_slice(
            &std::fs::read(format!(
                "{}/../../fixtures/phone-reader-in-place-v1/{name}.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        )
        .unwrap();
        serde_json::to_vec(&reply["result"]).unwrap()
    };
    let before = page(fixture_bytes!(
        "phone-reader-in-place-v1/01-page-small.json"
    ))
    .unwrap();
    let mut held = Held::of(&before.messages, before.version.as_deref()).unwrap();
    let version = held.version.clone();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut intake = false;

    let rewrite = as_notice("04-claim-small");
    assert_eq!(
        take_notice(&mut held, &mut intake, "s", &rewrite, &tx),
        Watch::Kept,
        "a rewrite dropped the watch"
    );
    // What the reader's watch claims after its rewrite: the same floor,
    // the resync's newest message, the notice's version.
    assert_eq!(
        held.claim(),
        serde_json::json!({
            "heldFloorMessageId": "m41",
            "heldVersion": version,
            "sinceMessageId": "m43",
        })
    );
    let mut sent = Vec::new();
    while let Ok(update) = rx.try_recv() {
        sent.push(update);
    }
    assert!(
        matches!(
            sent.as_slice(),
            [.., Update::Rewritten(rows), Update::Held(Some(now))]
                if rows.len() == 3 && *now == held
        ),
        "the rewrite didn't reach the transcript"
    );

    let after = held.clone();
    let caught_up = as_notice("06-claim-caught-up");
    assert_eq!(
        take_notice(&mut held, &mut intake, "s", &caught_up, &tx),
        Watch::Kept
    );
    assert_eq!(held, after, "a match with nothing new moved the claim");

    // A notice the app can't read or apply still drops the watch, and
    // the newest page is read again.
    assert_eq!(
        take_notice(&mut held, &mut intake, "s", b"{\"claim\":\"matched\"}", &tx),
        Watch::Read
    );
    let unknown = br#"{"claim":"some_later_verdict"}"#;
    assert_eq!(
        take_notice(&mut held, &mut intake, "s", unknown, &tx),
        Watch::Read
    );
}

/// Occipital's own record of one watch that goes on after a rewrite.
/// Each notice names in `answers` the claim the reader computed it
/// against, so the sample shows what the reader's watch holds after
/// each notice. The app, applying the same notices, holds the same.
#[test]
fn the_app_and_a_kept_watch_hold_the_same_after_each_notice() {
    let claim_of =
        |held: &Held| claim_watch_params("broca", "alfonso:s1", held, true)["claim"].clone();
    let json = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap();
    let held_page = page(fixture_bytes!(
        "phone-reader-watch-continues-v1/01-page.json"
    ))
    .unwrap();
    let mut held = Held::from_page(&held_page).unwrap();
    let mut chat = Transcript::default();
    chat.apply(Update::Page(held_page));
    let opened = json(fixture_bytes!(
        "phone-reader-watch-continues-v1/02-watch-diverged.request.json"
    ));
    assert_eq!(claim_of(&held), opened["params"]["claim"]);

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut intake = false;
    let rewrite = fixture_bytes!("phone-reader-watch-continues-v1/02-watch-diverged.json");
    assert_eq!(json(rewrite)["answers"], claim_of(&held));
    assert_eq!(
        take_notice(&mut held, &mut intake, "s", rewrite, &tx),
        Watch::Kept
    );

    // The next notice comes on the same watch, with no new request, and
    // answers the claim the app now holds.
    let next = fixture_bytes!("phone-reader-watch-continues-v1/03-watch-matched.json");
    assert_eq!(json(next)["answers"], claim_of(&held));
    assert_eq!(
        take_notice(&mut held, &mut intake, "s", next, &tx),
        Watch::Kept
    );
    assert_eq!(held.newest, "m44");
    assert_eq!(
        held.copy.as_deref(),
        json(next)["heldCopy"].as_str(),
        "the copy the last notice named"
    );
    while let Ok(update) = rx.try_recv() {
        chat.apply(update);
    }
    let ids: Vec<&str> = chat
        .messages
        .iter()
        .map(|m| m.message_id.as_str())
        .collect();
    assert_eq!(ids, ["m40", "m41", "m42", "m43", "m44"]);
}

/// An exact read of a Broca call carries the text the model was given,
/// never Broca's stored envelope: text as is, JSON as compact text, a
/// denial and an error as the lines the model read, both marked as
/// failures. A call that returned files lists them in order beside its
/// text. The newest page carries each call's size, and neither text nor
/// files.
#[test]
fn a_broca_calls_full_read_is_what_the_model_read() {
    let call = |name: &str, id: &str| {
        let bytes = std::fs::read(format!(
            "{}/../../fixtures/phone-reader-tool-output-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let read = exact_message(&bytes, id).unwrap();
        assert_eq!(read.unavailable, None, "{name}");
        match read.message.parts.into_iter().next() {
            Some(Part::Tool {
                content,
                is_error,
                output_bytes,
                media,
                ..
            }) => (content.unwrap(), is_error, output_bytes, media),
            other => panic!("{name}: {other:?}"),
        }
    };
    for (name, id, text, failed) in [
        (
            "01-text",
            "m1",
            "1: pub fn limit() -> u32 {\n2:     40\n3: }\n",
            false,
        ),
        (
            "02-json",
            "m3",
            r#"{"symbols":[{"line":1,"name":"limit"}]}"#,
            false,
        ),
        ("03-denied", "m5", "denied: the person declined", true),
        (
            "04-error",
            "m7",
            "tool provider restarting\nmodule: aft\ncode: module_reloading\nnothing was sent",
            true,
        ),
    ] {
        let (content, is_error, output_bytes, media) = call(name, id);
        assert_eq!(content, text, "{name}");
        assert_eq!(is_error, Some(failed), "{name}");
        assert_eq!(output_bytes, Some(text.len() as u64), "{name}");
        assert!(media.is_empty(), "{name}");
    }
    let (content, _, _, media) = call("05-picture-and-document", "m9");
    assert_eq!(content, "before-media\nafter-media");
    assert_eq!(
        media,
        [
            ToolFile {
                mime: Some("image/png".into()),
                bytes: Some(4749),
                sha256: Some(
                    "2bb3f6f7eb60006453f46d1a1f6fb72cb30be54fbe604d29a31a8a41cc0a5fe7".into()
                ),
                width: Some(640),
                height: Some(160),
            },
            ToolFile {
                mime: Some("application/pdf".into()),
                bytes: Some(584),
                sha256: Some(
                    "b7442ba422acb7aa7660b99e95858e049e8fac32dbc1b34a19e285b1adc0ae2f".into()
                ),
                width: None,
                height: None,
            },
        ]
    );
    let newest = page(fixture_bytes!(
        "phone-reader-tool-output-v1/06-newest-page.json"
    ))
    .unwrap();
    let calls: Vec<_> = newest
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|part| match part {
            Part::Tool {
                content,
                media,
                output_bytes,
                ..
            } => Some((content.is_none() && media.is_empty(), *output_bytes)),
            _ => None,
        })
        .collect();
    assert_eq!(
        calls,
        [42, 39, 27, 76, 24].map(|size| (true, Some(size))),
        "the newest page carries sizes only"
    );
}

/// A tool part says when the call ran and whether it failed: Occipital's
/// OpenCode page carries the times and `status`, a Broca page marks a
/// failure only with `isError`.
#[test]
fn a_tool_part_carries_its_times_and_a_failure_without_status() {
    let tools = |page: Page| -> Vec<Part> {
        page.messages
            .into_iter()
            .flat_map(|m| m.parts)
            .filter(|p| matches!(p, Part::Tool { .. }))
            .collect()
    };
    // The same turn served from an OpenCode 1 chat and from one on
    // Thalamus's OpenCode 2 runner, whose parts are keyed by slot.
    let samples: [&[u8]; 2] = [
        fixture_bytes!("phone-reader-tool-times-v1/01-opencode-newest-page.json"),
        fixture_bytes!("phone-reader-tool-times-v2/01-opencode2-newest-page.json"),
    ];
    for bytes in samples {
        let times: Vec<_> = tools(page(bytes).unwrap())
            .iter()
            .map(|part| match part {
                Part::Tool {
                    tool,
                    started_at_ms,
                    finished_at_ms,
                    is_error,
                    ..
                } => (
                    tool.clone(),
                    *started_at_ms,
                    *finished_at_ms,
                    *is_error == Some(true),
                ),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            times,
            vec![
                (
                    "bash".into(),
                    Some(1793500001000),
                    Some(1793500001250),
                    false
                ),
                (
                    "read".into(),
                    Some(1793500002000),
                    Some(1793500002040),
                    true
                ),
                ("bash".into(), None, None, false),
            ]
        );
    }
    let broca = tools(
        page(fixture_bytes!(
            "phone-reader-tool-error-v1/10-broca-newest-page.json"
        ))
        .unwrap(),
    );
    let failed: Vec<_> = broca
        .iter()
        .filter_map(|part| match part {
            Part::Tool {
                tool,
                is_error: Some(true),
                status: None,
                ..
            } => Some(tool.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(failed, vec!["read"]);
}

/// A newest page with no `activity` reading keeps the one the chat held:
/// a busy chat read anew while its run changes state stays busy, so its
/// live display stream isn't ended mid-step.
#[test]
fn a_page_with_no_activity_keeps_the_last_reading() {
    let newest = |activity| Page {
        messages: Vec::new(),
        unreadable: Vec::new(),
        before: None,
        empty_reason: None,
        version: Some("v".into()),
        held_copy: None,
        activity_token: None,
        activity,
        model: None,
        last_run: None,
        sender: None,
        accepts: None,
        history_intake: false,
        host_unknown: false,
        queued: Vec::new(),
        running: None,
        live_ids: Vec::new(),
        turn_ends: None,
        turn_said: None,
        fallback: None,
    };
    let mut transcript = Transcript {
        activity: Some(Activity::Busy),
        ..Transcript::default()
    };
    transcript.apply(Update::Page(newest(None)));
    assert_eq!(transcript.activity, Some(Activity::Busy));
    assert!(transcript.in_turn());
    transcript.apply(Update::Page(newest(Some(Activity::Idle))));
    assert_eq!(transcript.activity, Some(Activity::Idle));
}
