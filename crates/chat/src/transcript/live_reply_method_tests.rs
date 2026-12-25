use serde_json::{Value, json};

use super::live_tests::{frames, wire};
use super::*;
use ReplyMethod::{Say, Text, Unknown};

#[test]
fn broca_switches_method_without_inheriting_the_previous_step() {
    let read = |file: &str| {
        std::fs::read(format!(
            "{}/../../fixtures/phone-reader-reply-method-broca-v1/{file}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    };
    let saved = page(&read("01-newest-page")).unwrap();
    assert!(saved.unreadable.is_empty());
    assert_eq!(
        saved
            .messages
            .iter()
            .map(|m| m.reply_method)
            .collect::<Vec<_>>(),
        [Unknown, Unknown, Say, Unknown, Text, Unknown, Unknown]
    );
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(saved));
    let last = &transcript.messages.last().unwrap().message_id;
    assert_eq!(transcript.turn_end(last), TurnEnd::Ended);
    assert_eq!(transcript.turn_said(last), Some(false));
    let mut watch = WatchSeq::default();
    let mut words = Vec::new();
    let mut tools = 0;
    let mut ends = 0;
    for i in 2..=11 {
        let notice = display(&read(&format!("02-watch-{i:02}-notice"))).unwrap();
        let admitted = watch.admit(notice);
        assert!(!admitted.recover);
        match admitted.notice.unwrap() {
            Display::Baseline(b) => assert_eq!(b.frame, Frame::Gap),
            Display::Frames(batch) => {
                for event in batch.frames {
                    match event.frame {
                        Frame::Tool(_) => tools += 1,
                        Frame::Text {
                            chunk,
                            reply_method,
                            ..
                        } => words.push((chunk, reply_method)),
                        Frame::End => ends += 1,
                        other => panic!("unexpected frame: {other:?}"),
                    }
                }
            }
            _ => panic!("unexpected notice"),
        }
    }
    assert_eq!(
        words,
        [
            ("Plain-text answer under the second plan.".to_owned(), Text),
            ("Answer with an unknown method.".to_owned(), Unknown)
        ]
    );
    assert_eq!((tools, ends), (4, 3));
}

#[test]
fn ordered_recordings_keep_the_method_on_each_block_and_on_the_following_step() {
    let mut watch = WatchSeq::default();
    let mut chat = Transcript::default();
    let mut take = |raw: &[u8], chat: &mut Transcript| {
        let admitted = watch.admit(display(raw).unwrap());
        assert!(!admitted.recover);
        chat.apply(Update::Display(admitted.notice.expect("next frame")));
    };
    let recorded: [&[u8]; 5] = [
        fixture_bytes!("phone-reader-reply-method-v3/08-ordered-watch-02-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/08-ordered-watch-03-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/08-ordered-watch-04-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/08-ordered-watch-05-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/08-ordered-watch-06-notice.json"),
    ];
    for bytes in recorded {
        take(bytes, &mut chat);
    }
    let check = |chat: &Transcript| {
        let live = chat.live.as_ref().unwrap();
        assert_eq!(live.message_id, "m21");
        let block = live.block(0).unwrap();
        assert_eq!(
            (block.text.as_str(), block.reply_method),
            ("Checking the gate.", Say)
        );
        let block = live.block(1).unwrap();
        assert_eq!(
            (block.text.as_str(), block.reply_method),
            ("The gate is green", Say)
        );
    };
    check(&chat);
    let baseline = |body: &[u8]| {
        let outer: Value = serde_json::from_slice(body).unwrap();
        display(&serde_json::to_vec(&outer["result"]).unwrap()).unwrap()
    };
    let mut late = Transcript::default();
    late.apply(Update::Display(baseline(fixture_bytes!(
        "phone-reader-reply-method-v3/09-ordered-baseline.json"
    ))));
    check(&late);
    let Display::Baseline(unordered) = baseline(fixture_bytes!(
        "phone-reader-reply-method-v3/10-message-baseline.json"
    )) else {
        panic!("one baseline")
    };
    assert!(matches!(
        unordered.frame,
        Frame::Text {
            order: None,
            reply_method: Say,
            ..
        }
    ));
    take(
        fixture_bytes!("phone-reader-reply-method-v3/11-ordered-watch-01-notice.json"),
        &mut chat,
    );
    take(
        fixture_bytes!("phone-reader-reply-method-v3/11-ordered-watch-02-notice.json"),
        &mut chat,
    );
    let live = chat.live.as_ref().unwrap();
    assert_eq!(live.message_id, "m22");
    let block = live.block(0).unwrap();
    assert_eq!(
        (block.text.as_str(), block.reply_method),
        ("All green.", Text)
    );
}

#[test]
fn the_recorded_watch_decodes_each_steps_method_without_placing_unordered_words() {
    let samples: [&[u8]; 6] = [
        fixture_bytes!("phone-reader-reply-method-v3/06-watch-02-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/06-watch-03-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/06-watch-04-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/06-watch-05-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/06-watch-06-notice.json"),
        fixture_bytes!("phone-reader-reply-method-v3/06-watch-07-notice.json"),
    ];
    let mut watch = WatchSeq::default();
    let mut transcript = Transcript::default();
    let mut words = Vec::new();
    let mut ends = 0;
    for bytes in samples {
        let Admitted { notice, recover } = watch.admit(display(bytes).unwrap());
        assert!(!recover);
        let notice = notice.expect("each recorded notice advances the stream");
        match &notice {
            Display::Baseline(baseline) => assert_eq!(baseline.frame, Frame::Gap),
            Display::Frames(batch) => {
                for entry in &batch.frames {
                    match &entry.frame {
                        Frame::Text {
                            message_id,
                            order: None,
                            reasoning: false,
                            chunk,
                            reply_method,
                            ..
                        } => words.push((message_id.clone(), chunk.clone(), *reply_method)),
                        Frame::End => ends += 1,
                        frame => panic!("unexpected recorded frame: {frame:?}"),
                    }
                }
            }
            other => panic!("unexpected recorded notice: {other:?}"),
        }
        transcript.apply(Update::Display(notice));
    }
    assert_eq!(
        words,
        [
            ("m17".into(), "Looking at the gate. ".into(), Text),
            ("m18".into(), "Still looking. ".into(), Unknown),
            ("m19".into(), "Noting it.".into(), Say),
        ]
    );
    assert_eq!(ends, 2);
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
}

#[test]
fn the_recorded_late_baseline_decodes_the_latest_steps_method() {
    // The one-shot read wraps its body; watch notices carry it bare.
    let response: Value = serde_json::from_slice(fixture_bytes!(
        "phone-reader-reply-method-v3/07-baseline.json"
    ))
    .unwrap();
    let mut watch = WatchSeq::default();
    let notice = watch.admit(display(&serde_json::to_vec(&response["result"]).unwrap()).unwrap());
    assert!(!notice.recover);
    let Some(Display::Baseline(baseline)) = notice.notice else {
        panic!("the recorded baseline opens a new watch");
    };
    let Frame::Text {
        message_id,
        order: None,
        chunk,
        reply_method,
        ..
    } = baseline.frame
    else {
        panic!("the baseline carries unordered text");
    };
    assert!(baseline.blocks.is_empty());
    assert_eq!((message_id.as_str(), chunk.as_str()), ("m19", "Noting it."));
    assert_eq!(
        reply_method, Say,
        "the late baseline lost its recorded method"
    );
}

#[test]
fn an_applied_text_frame_replaces_only_its_blocks_method() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
        {"kind": "block", "messageID": "m", "order": 1, "blockKind": "reasoning"},
        {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "First",
            "replyMethod": "text", "richUi": {"dialect": "1.0", "catalogDigest": "original"}}
    ]))));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(live.block(0).unwrap().reply_method, Text);
    assert_eq!(live.block(1).unwrap().reply_method, Unknown);

    transcript.apply(frames(wire(json!([
        {"kind": "display", "messageID": "m", "order": 0, "partType": "reasoning", "chunk": "wrong",
            "replyMethod": "say", "richUi": {"dialect": "1.0", "catalogDigest": "wrong"}},
        {"kind": "display", "messageID": "m", "order": 1, "partType": "reasoning", "chunk": "Think",
            "replyMethod": "say"},
        {"kind": "display", "messageID": "m", "order": 0, "partType": "message", "chunk": "wrong",
            "callId": "c", "replyMethod": "say"}
    ]))));
    let live = transcript.live.as_ref().unwrap();
    let text = live.block(0).unwrap();
    let reasoning = live.block(1).unwrap();
    assert_eq!((text.text.as_str(), text.reply_method), ("First", Text));
    assert_eq!(
        (reasoning.text.as_str(), reasoning.reply_method),
        ("Think", Unknown)
    );
    assert_eq!(live.rich_ui.as_ref().unwrap().catalog_digest, "original");

    transcript.apply(frames(wire(json!([
        {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "",
            "replyMethod": "say"}
    ]))));
    let text = transcript.live.as_ref().unwrap().block(0).unwrap();
    assert_eq!((text.text.as_str(), text.reply_method), ("First", Say));

    transcript.apply(frames(wire(json!([
        {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": " words"}
    ]))));
    let text = transcript.live.as_ref().unwrap().block(0).unwrap();
    assert_eq!(
        (text.text.as_str(), text.reply_method),
        ("First words", Unknown)
    );
}

#[test]
fn an_applied_say_frame_replaces_the_matching_calls_method() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "message", "callId": "c", "tool": "say"},
        {"kind": "display", "messageID": "m", "order": 0, "partType": "message", "chunk": "The",
            "callId": "c", "callKey": "key", "replyMethod": "say"}
    ]))));
    let block = transcript.live.as_ref().unwrap().block(0).unwrap();
    assert_eq!((block.text.as_str(), block.reply_method), ("The", Say));

    transcript.apply(frames(wire(json!([
        {"kind": "display", "messageID": "m", "order": 0, "partType": "message", "chunk": "wrong",
            "callId": "other", "callKey": "other-key", "replyMethod": "text"},
        {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "wrong",
            "replyMethod": "text"}
    ]))));
    let block = transcript.live.as_ref().unwrap().block(0).unwrap();
    assert_eq!((block.text.as_str(), block.reply_method), ("The", Say));
    assert_eq!(block.call_id.as_deref(), Some("c"));
    assert_eq!(block.call_key.as_deref(), Some("key"));

    transcript.apply(frames(wire(json!([
        {"kind": "display", "messageID": "m", "order": 0, "partType": "message", "chunk": " build",
            "callId": "c"}
    ]))));
    let block = transcript.live.as_ref().unwrap().block(0).unwrap();
    assert_eq!(
        (block.text.as_str(), block.reply_method),
        ("The build", Unknown)
    );

    transcript.apply(frames(wire(json!([
        {"kind": "display", "messageID": "m", "order": 0, "partType": "message", "chunk": " passed.",
            "callId": "c", "replyMethod": "say"},
        {"kind": "message", "messageID": "m", "order": 0, "callId": "c", "frozen": true}
    ]))));
    let block = transcript.live.as_ref().unwrap().block(0).unwrap();
    assert_eq!(
        (block.text.as_str(), block.reply_method),
        ("The build passed.", Say)
    );
    assert_eq!(block.call_key.as_deref(), Some("key"));
    assert!(block.frozen);
}

#[test]
fn an_ordered_baseline_attributes_each_block_and_replaces_earlier_methods() {
    let mut baseline = json!({
        "seq": 1, "ring": "ring", "frame": {"kind": "display_gap"},
        "blocks": [
            {"messageID": "m", "order": 0, "blockKind": "text", "text": "A passage.",
                "replyMethod": "text", "richUi": {"dialect": "1.0", "catalogDigest": "mid-turn"}},
            {"messageID": "m", "order": 1, "blockKind": "message", "text": "The answer.",
                "callId": "c", "callKey": "key", "tool": "say", "replyMethod": "say"},
            {"messageID": "m", "order": 2, "blockKind": "text", "text": "Another passage."},
            {"messageID": "m", "order": 3, "blockKind": "reasoning", "text": "A thought.",
                "replyMethod": "say"},
            {"messageID": "m", "order": 4, "blockKind": "text", "text": "An older passage.",
                "replyMethod": null},
            {"messageID": "m", "order": 5, "blockKind": "text", "text": "A future method.",
                "replyMethod": "other"}
        ]
    });
    let mut watch = WatchSeq::default();
    let mut transcript = Transcript::default();
    let mut apply = |body: &Value, transcript: &mut Transcript| {
        let notice = watch.admit(display(&serde_json::to_vec(body).unwrap()).unwrap());
        assert!(!notice.recover);
        transcript.apply(Update::Display(notice.notice.unwrap()));
    };
    let check = |transcript: &Transcript, expected_methods| {
        let live = transcript.live.as_ref().unwrap();
        assert_eq!(live.message_id, "m");
        assert_eq!(live.rich_ui.as_ref().unwrap().catalog_digest, "mid-turn");
        assert_eq!(
            live.blocks
                .iter()
                .map(|block| (block.order, block.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (0, "A passage."),
                (1, "The answer."),
                (2, "Another passage."),
                (3, "A thought."),
                (4, "An older passage."),
                (5, "A future method."),
            ]
        );
        assert_eq!(
            live.blocks
                .iter()
                .map(|block| block.reply_method)
                .collect::<Vec<_>>(),
            expected_methods
        );
        assert!(
            live.blocks
                .iter()
                .all(|block| block.before_watch == block.text.len())
        );
        let message = live.block(1).unwrap();
        assert_eq!(message.kind, BlockKind::Message);
        assert_eq!(message.call_id.as_deref(), Some("c"));
        assert_eq!(message.call_key.as_deref(), Some("key"));
    };
    apply(&baseline, &mut transcript);
    check(&transcript, [Text, Say, Unknown, Unknown, Unknown, Unknown]);

    baseline["seq"] = json!(2);
    baseline["blocks"][0]["replyMethod"] = json!("say");
    baseline["blocks"][1]
        .as_object_mut()
        .unwrap()
        .remove("replyMethod");
    apply(&baseline, &mut transcript);
    check(
        &transcript,
        [Say, Unknown, Unknown, Unknown, Unknown, Unknown],
    );
}

#[test]
fn handover_uses_the_named_stored_copy_without_sharing_methods_across_chats() {
    let mut chats = Transcripts::default();
    let first = ("broca".into(), "first".into());
    let second = ("broca".into(), "second".into());
    let mut baseline = json!({"frame": {"kind": "display_gap"}, "blocks": [
        {"messageID": "live", "order": 0, "blockKind": "text", "text": "Hi", "replyMethod": "text"}
    ]});
    let read_baseline =
        |body: &Value| Update::Display(display(&serde_json::to_vec(body).unwrap()).unwrap());
    chats.apply_test(&first, read_baseline(&baseline));
    baseline["blocks"][0]
        .as_object_mut()
        .unwrap()
        .remove("replyMethod");
    chats.apply_test(&second, read_baseline(&baseline));

    let mut saved = json!({"result": {
        "version": "v1",
        "liveIDs": [{"liveID": "live", "messageID": "stored"}],
        "messages": [{"messageId": "stored", "ordinal": 1, "role": "assistant", "replyMethod": "text",
            "parts": [{"order": 0, "type": "text", "text": "Hi."}]}]
    }});
    let read_page = |body: &Value| Update::Page(page(&serde_json::to_vec(body).unwrap()).unwrap());
    chats.apply_test(&first, read_page(&saved));
    saved["result"]["messages"][0]
        .as_object_mut()
        .unwrap()
        .remove("replyMethod");
    chats.apply_test(&second, read_page(&saved));

    for (chat, method) in [(&first, Text), (&second, Unknown)] {
        let transcript = chats.of(chat).unwrap();
        let live = transcript.live.as_ref().unwrap();
        assert_eq!(live.message_id, "stored");
        assert_eq!(transcript.streamed_as("stored"), "live");
        assert_eq!(live.block(0).unwrap().reply_method, method);
        let copy = live.stored_copy(&transcript.messages).unwrap();
        assert_eq!(copy.reply_method, method);
        let pieces = live.pieces(Some(copy), None, false);
        assert!(pieces.landed);
        assert!(matches!(pieces.list.as_slice(), [Piece::Stored {
            order: Some(0), part: Part::Text(text), ..
        }] if text == "Hi."));
    }
}
