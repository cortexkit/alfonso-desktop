//! The ordered display stream through the live assembly and the handover:
//! Chat Views' `phone-reader-ordered-v6` samples replayed through the
//! production readers, and the cases no recording holds yet, built from
//! frames shaped like them.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::live::{Start, start_of, untagged};
use super::*;

/// A sample of `phone-reader-ordered-v6`, by its file name.
pub(super) fn sample(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../fixtures/phone-reader-ordered-v6/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The watch notices a case's samples recorded, in order.
pub(super) fn notices(case: &str) -> Vec<Vec<u8>> {
    (2..10)
        .map(|n| format!("{case}-0{n}-watch-notice.json"))
        .take_while(|name| {
            std::path::Path::new(&format!(
                "{}/../../fixtures/phone-reader-ordered-v6/{name}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .exists()
        })
        .map(|name| sample(&name))
        .collect()
}

/// `notices` read as one watch reads them, numbers checked, into
/// `transcript`. Whether the watch would have started over.
pub(super) fn watch(transcript: &mut Transcript, notices: &[Vec<u8>]) -> bool {
    let mut seq = WatchSeq::default();
    for body in notices {
        let Admitted { notice, recover } = seq.admit(display(body).unwrap());
        if let Some(notice) = notice {
            transcript.apply(Update::Display(notice));
        }
        if recover {
            return true;
        }
    }
    false
}

/// A case's notices replayed into a fresh transcript.
pub(super) fn replay(case: &str) -> Transcript {
    let mut transcript = Transcript::default();
    assert!(
        !watch(&mut transcript, &notices(case)),
        "{case} started over"
    );
    transcript
}

/// A stored page's messages.
pub(super) fn page_of(name: &str) -> Vec<Message> {
    page(&sample(name)).unwrap().messages
}

/// Messages read from `rows`, as a page carries them.
pub(super) fn stored(rows: Value) -> Vec<Message> {
    page(json!({"result": {"messages": rows}}).to_string().as_bytes())
        .unwrap()
        .messages
}

pub(super) fn frames(list: Vec<Frame>) -> Update {
    Update::Display(Display::frames(list))
}

/// Frames read from their wire shape.
pub(super) fn wire(list: Value) -> Vec<Frame> {
    serde_json::from_value(list).unwrap()
}

pub(super) fn announce(message: &str, order: u64, kind: &str) -> Frame {
    wire(json!([{"kind": "block", "messageID": message, "order": order, "blockKind": kind}]))
        .remove(0)
}

pub(super) fn call_block(message: &str, order: u64, call: &str, tool: &str) -> Frame {
    wire(
        json!([{"kind": "block", "messageID": message, "order": order,
        "blockKind": "tool", "callId": call, "tool": tool}]),
    )
    .remove(0)
}

pub(super) fn text(message: &str, order: u64, chunk: &str) -> Frame {
    wire(
        json!([{"kind": "display", "messageID": message, "order": order,
        "partType": "text", "chunk": chunk}]),
    )
    .remove(0)
}

pub(super) fn thought(message: &str, order: u64, chunk: &str) -> Frame {
    wire(
        json!([{"kind": "display", "messageID": message, "order": order,
        "partType": "reasoning", "chunk": chunk}]),
    )
    .remove(0)
}

pub(super) fn tool(message: &str, order: Option<u64>, call: &str, phase: &str) -> Frame {
    let mut frame = json!({"kind": "tool", "messageID": message, "callId": call,
        "tool": "bash", "phase": phase, "startedAtMs": 1000, "asOfMs": 1500});
    if let Some(order) = order {
        frame["order"] = order.into();
    }
    wire(json!([frame])).remove(0)
}

/// Each block of `live` as its place, kind and words.
pub(super) fn blocks(live: &Live) -> Vec<(u64, BlockKind, String)> {
    live.blocks
        .iter()
        .map(|block| (block.order, block.kind.clone(), block.text.clone()))
        .collect()
}

/// What each place of a reply shows: a stored part by its index, a live
/// block by its place and words.
pub(super) fn shape(pieces: &Pieces) -> Vec<String> {
    pieces
        .list
        .iter()
        .map(|piece| match piece {
            Piece::Stored { at, progress, .. } => match progress {
                Some(call) => format!("stored {at} {:?}", call.phase),
                None => format!("stored {at}"),
            },
            Piece::Live { block, words, .. } => match block.kind {
                BlockKind::Tool => format!("live {} call", block.order),
                _ => format!("live {} {words}", block.order),
            },
        })
        .collect()
}

/// The file names the set's `SHA256SUMS` lists.
pub(super) fn manifest_names() -> Vec<String> {
    String::from_utf8(sample("SHA256SUMS"))
        .unwrap()
        .lines()
        .map(|line| line.split_once("  ").unwrap().1.to_owned())
        .collect()
}

/// Every watch case the set holds, by the request it starts with.
pub(super) fn watch_cases() -> Vec<String> {
    manifest_names()
        .iter()
        .filter_map(|name| name.strip_suffix("-01-session.display_watch.request.json"))
        .map(str::to_owned)
        .collect()
}

/// Every watch case asks as the app does for the harness it was recorded
/// on (Model Runner's cases on `broca`, the others on their own), and each
/// of its notices carries
/// the live view's ring and numbers that follow on: a baseline, or a
/// numbered `windowExpired` standing for one too large to send, opens the
/// watch, and every frame after it is numbered in turn. Every notice the
/// manifest lists is read, and every frame is one the app knows.
#[test]
fn every_ordered_sample_reads_with_its_numbers() {
    let cases = watch_cases();
    assert_eq!(cases.len(), 25, "{cases:?}");
    let mut harnesses = std::collections::BTreeSet::new();
    let mut read = 0;
    for case in &cases {
        let request: Value = serde_json::from_slice(&sample(&format!(
            "{case}-01-session.display_watch.request.json"
        )))
        .unwrap();
        let harness = request["params"]["harness"].as_str().unwrap();
        let expected = match case.split('-').next().unwrap() {
            "opencode2" => "opencode2",
            "pi" => "pi",
            "claude" => "claude-code",
            _ => "broca",
        };
        assert_eq!(harness, expected, "{case}");
        harnesses.insert(harness.to_owned());
        assert_eq!(
            super::as_asked(request["params"].clone()),
            display::display_params(harness, "alfonso:head"),
            "{case}"
        );
        let mut next: Option<u64> = None;
        for (n, body) in notices(case).iter().enumerate() {
            read += 1;
            let notice = display(body).unwrap();
            assert_eq!(notice.ring(), Some("@RING@"), "{case} {n}");
            match notice {
                Display::Baseline(baseline) => {
                    assert_eq!((n, baseline.seq), (0, Some(1)), "{case}");
                    next = Some(2);
                }
                Display::Expired(expiry) => {
                    match next {
                        Some(next) => assert_eq!(expiry.seq, next, "{case}"),
                        None => assert_eq!(n, 0, "{case}"),
                    }
                    next = Some(expiry.seq + 1);
                }
                Display::Frames(batch) => {
                    let mut at = next.unwrap_or_else(|| panic!("{case}: frames before a baseline"));
                    for one in &batch.frames {
                        assert_eq!(one.seq, Some(at), "{case}");
                        assert_ne!(one.frame, Frame::Other, "{case} {at}");
                        at += 1;
                    }
                    assert_eq!(batch.seq, Some(at - 1), "{case}");
                    next = Some(at);
                }
            }
        }
    }
    let listed = manifest_names()
        .iter()
        .filter(|name| name.ends_with("-watch-notice.json"))
        .count();
    assert_eq!(read, listed, "a watch notice was left unread");
    assert_eq!(
        harnesses.into_iter().collect::<Vec<_>>(),
        ["broca", "claude-code", "opencode2", "pi"]
    );
    // A read with no cursor comes wrapped in `result`; a watch's baseline is
    // what it holds, the block apps don't draw at its own place.
    let read: Value = serde_json::from_slice(&sample("attach-baseline.json")).unwrap();
    let Display::Baseline(baseline) = display(read["result"].to_string().as_bytes()).unwrap()
    else {
        panic!("a baseline")
    };
    let listed: Vec<_> = baseline
        .blocks
        .iter()
        .map(|one| (one.block.order, one.block.kind.clone(), one.text.clone()))
        .collect();
    assert_eq!(
        listed,
        [
            (0, BlockKind::Reasoning, Some("thinking".into())),
            (1, BlockKind::Other("other".into()), None),
            (2, BlockKind::Text, Some("answer".into())),
            (3, BlockKind::Tool, None),
        ]
    );
    assert_eq!(
        (baseline.seq, baseline.ring.as_deref()),
        (Some(7), Some("@RING@"))
    );
}

/// Each case, recorded or built by Chat Views from events shaped like the
/// runner's, places every block at its
/// order, whatever order its content arrives in.
#[test]
fn the_ordered_samples_place_each_block_at_its_order() {
    use BlockKind::{Message, Reasoning, Text, Tool};
    let step = |words: Vec<(u64, BlockKind, &str)>| -> Vec<(u64, BlockKind, String)> {
        words
            .into_iter()
            .map(|(order, kind, text)| (order, kind, text.into()))
            .collect()
    };
    let other = || BlockKind::Other("other".into());
    for case in ["anthropic", "gemini", "openai-responses"] {
        let transcript = replay(case);
        let first = &transcript.finished[0];
        assert_eq!(first.message_id, "g@GENERATION@.6");
        assert_eq!(
            blocks(first),
            step(vec![
                (0, Reasoning, "Weighing the order."),
                (1, Text, "Checking the order."),
                (2, Tool, ""),
            ]),
            "{case}"
        );
        let call = first.blocks[2].call.as_ref().unwrap();
        assert_eq!((&call.phase, call.order), (&Phase::Answered, Some(2)));
        let next = transcript.live.as_ref().unwrap();
        assert_eq!(next.message_id, "g@GENERATION@.17");
        assert_eq!(blocks(next), step(vec![(0, Text, "")]), "{case}");
        assert!(next.written);
    }
    // Encrypted reasoning with no summary is a block apps don't draw,
    // announced at order 0 all the same.
    let transcript = replay("openai-responses-no-summary");
    assert_eq!(
        blocks(&transcript.finished[0]),
        step(vec![
            (0, other(), ""),
            (1, Text, "Checking the order."),
            (2, Tool, "")
        ])
    );
    let transcript = replay("attach");
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        step(vec![
            (0, Reasoning, "thinking"),
            (1, other(), ""),
            (2, Text, "answer"),
            (3, Tool, "")
        ])
    );
    let transcript = replay("call-before-one-chunk-say");
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        step(vec![(0, Tool, ""), (1, Message, "Sent.")])
    );
    let transcript = replay("five-blocks");
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        step(vec![
            (0, Text, "Before"),
            (1, Tool, ""),
            (2, Tool, ""),
            (3, Reasoning, "Thinking"),
            (4, Text, "After"),
        ])
    );
    let transcript = replay("say-before-streaming-call");
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        blocks(live),
        step(vec![(0, Message, "On it."), (1, Tool, "")])
    );
    assert_eq!(live.blocks[1].call.as_ref().unwrap().phase, Phase::Running);
    // The call's frame, replayed before its block in the recording's
    // stream, reaches the app after it.
    let transcript = replay("replayed-call-before-its-block");
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(live.blocks[0].call.as_ref().unwrap().call_id, "c1");
    // A block announced as a call becomes a `say` at the same place, and
    // its state frame, naming the message, place and call, withdraws it.
    let transcript = replay("say-announced-as-call");
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(blocks(live), step(vec![(0, Message, "Hi")]));
    assert!(live.blocks[0].withdrawn);
    // A gap in the batch drops what the stream showed.
    let transcript = replay("gap");
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
    // A reset: the call frames of an announcement this watch never saw
    // wait, the gap drops them and the reply announced after it, and the
    // reply is placed again from 0 with only its text.
    let transcript = replay("reset");
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(live.message_id, "g@GENERATION@.20");
    assert_eq!(blocks(live), step(vec![(0, Text, "final answer")]));
    assert!(live.written && live.calls().next().is_none());
    assert!(transcript.finished.is_empty() && transcript.pending.is_empty());
    // A reply the runner doesn't order shows nothing live, and its call's
    // frames place nothing while the transcript holds no such call.
    let transcript = replay("openai-chat-unordered");
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
}

/// A baseline taken mid-step holds each live block with its words so far,
/// the block apps don't draw at its own place; those words count as
/// written before the watch, and words after it as new.
#[test]
fn a_baseline_with_a_hidden_block_places_its_blocks_and_counts_their_words_as_seen() {
    let read: Value = serde_json::from_slice(&sample("attach-baseline.json")).unwrap();
    let mut transcript = Transcript::default();
    let mut seq = WatchSeq::default();
    let Admitted { notice, .. } =
        seq.admit(display(read["result"].to_string().as_bytes()).unwrap());
    transcript.apply(Update::Display(notice.unwrap()));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        blocks(live),
        [
            (0, BlockKind::Reasoning, "thinking".to_string()),
            (1, BlockKind::Other("other".into()), String::new()),
            (2, BlockKind::Text, "answer".into()),
            (3, BlockKind::Tool, String::new()),
        ]
    );
    let seen: Vec<_> = live.blocks.iter().map(|b| b.before_watch).collect();
    assert_eq!(seen, [8, 0, 6, 0]);
    // Frames the baseline already holds are not applied again.
    let Admitted { notice, recover } =
        seq.admit(display(&sample("attach-04-watch-notice.json")).unwrap());
    assert_eq!((notice, recover), (None, false));
    transcript.apply(frames(vec![text("g@GENERATION@.6", 2, " more")]));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(live.blocks[2].text, "answer more");
    assert_eq!(live.blocks[2].before_watch, 6);
}

/// An oversized update stands for the missing frame, not the end of the
/// watch. It leaves no fragment to append to, even when it was the opening
/// snapshot. The next complete message has a place of its own.
#[test]
fn an_oversized_update_skips_the_incomplete_message_and_keeps_the_watch() {
    let partial = json!({"seq":9,"frame":{"kind":"display_gap"},"blocks":[
        {"messageID":"cut","order":0,"blockKind":"text","text":"First half"}
    ]});
    let lost = json!({"seq":10,"windowExpired":{"oldestSeq":10}});
    let later = json!({"seq":13,"frames":[
        {"seq":11,"frame":{"kind":"display","messageID":"cut","partType":"text","order":0,"chunk":"tail"}},
        {"seq":12,"frame":{"kind":"block","messageID":"cut","order":1,"blockKind":"text"}},
        {"seq":13,"frame":{"kind":"display","messageID":"cut","partType":"text","order":1,"chunk":"More"}}
    ]});
    let fresh = json!({"seq":15,"frames":[
        {"seq":14,"frame":{"kind":"block","messageID":"next","order":0,"blockKind":"text"}},
        {"seq":15,"frame":{"kind":"display","messageID":"next","partType":"text","order":0,"chunk":"Whole"}}
    ]});
    let bytes = |value: &Value| serde_json::to_vec(value).unwrap();
    for mut events in [vec![bytes(&partial)], vec![]] {
        events.push(bytes(&lost));
        events.push(bytes(&later));
        let mut transcript = Transcript::default();
        assert!(!watch(&mut transcript, &events));
        assert!(transcript.live.is_none() && transcript.finished.is_empty());
        assert!(transcript.pending.is_empty());
        let complete = stored(json!([{"messageId":"cut","role":"assistant","ordinal":1,
            "parts":[{"type":"text","order":0,"text":"First half and tail"},
                     {"type":"text","order":1,"text":"More"}]}]));
        transcript.apply(Update::Turns(complete));
        assert_eq!(transcript.messages.len(), 1);
        assert_eq!(transcript.messages[0].message_id, "cut");
        assert_eq!(transcript.messages[0].parts.len(), 2);
        events.push(bytes(&fresh));
        let mut transcript = Transcript::default();
        assert!(!watch(&mut transcript, &events));
        assert!(transcript.finished.is_empty());
        let current = transcript.live.unwrap();
        assert_eq!(current.message_id, "next");
        assert_eq!(current.blocks[0].text, "Whole");
    }
}

/// A watch applies each numbered frame once: a notice delivered again
/// adds nothing, a skipped number stops what follows and starts the watch
/// over, and a reopened watch counts afresh.
#[test]
fn repeated_numbers_apply_once_and_a_skipped_one_starts_the_watch_over() {
    let case = notices("five-blocks");
    let mut transcript = Transcript::default();
    let mut repeated = case.clone();
    repeated.insert(2, case[1].clone());
    repeated.push(case[2].clone());
    assert!(!watch(&mut transcript, &repeated));
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        blocks(replay("five-blocks").live.as_ref().unwrap())
    );
    // A batch that skips a number applies what came before the skip.
    let mut seq = WatchSeq::default();
    seq.admit(display(&case[0]).unwrap());
    let skipping = json!({"seq": 5, "ring": "@RING@", "frames": [
        {"seq": 2, "frame": {"kind": "block", "messageID": "m8", "order": 0, "blockKind": "text"}},
        {"seq": 4, "frame": {"kind": "display", "messageID": "m8", "order": 0, "partType": "text", "chunk": "Lost"}},
        {"seq": 5, "frame": {"kind": "display_end"}}
    ]});
    let Admitted { notice, recover } = seq.admit(display(skipping.to_string().as_bytes()).unwrap());
    assert!(recover, "a skipped number didn't start the watch over");
    let Some(Display::Frames(kept)) = notice else {
        panic!("the frames before the skip")
    };
    assert_eq!(kept.frames.len(), 1);
    // A frame with no number can't be told from a repeat.
    let unnumbered =
        json!({"seq": 3, "ring": "@RING@", "frames": [{"frame": {"kind": "display_end"}}]});
    let mut seq = WatchSeq::default();
    seq.admit(display(&case[0]).unwrap());
    assert!(
        seq.admit(display(unnumbered.to_string().as_bytes()).unwrap())
            .recover
    );
    // A reopened watch starts again from its own baseline.
    let mut transcript = Transcript::default();
    assert!(!watch(&mut transcript, &case));
    assert!(!watch(&mut transcript, &case));
    assert_eq!(
        transcript.live.as_ref().unwrap().blocks[0].text,
        "Before",
        "a reopened watch's frames were taken for repeats or doubled"
    );
}

/// Ordered content this app can't read fails its whole notice, so the
/// watch starts over rather than placing what follows.
#[test]
fn ordered_content_that_cannot_be_read_fails_its_notice() {
    let notice = |frame: Value| {
        display(
            json!({"seq": 2, "frames": [{"seq": 2, "frame": frame}]})
                .to_string()
                .as_bytes(),
        )
    };
    assert!(notice(json!({"kind": "block", "messageID": "m8", "blockKind": "text"})).is_err());
    assert!(
        notice(json!({"kind": "block", "messageID": "m8", "order": "first", "blockKind": "text"}))
            .is_err()
    );
    assert!(
        notice(json!({"kind": "display", "order": 0, "partType": "text", "chunk": "x"})).is_err()
    );
    assert!(
        notice(json!({"kind": "tool", "messageID": "m8", "order": 1, "phase": "running"})).is_err()
    );
    // The same frame of a reply that names no order is only set aside.
    assert!(notice(json!({"kind": "display", "partType": "text", "chunk": "x"})).is_ok());
    let baseline = json!({"seq": 3, "frame": {"kind": "display_gap"},
        "blocks": [{"messageID": "m8", "blockKind": "text", "text": "x"}]});
    assert!(display(baseline.to_string().as_bytes()).is_err());
}

/// A call's frame that arrives before its block's announcement waits for
/// it and applies once the block is announced, never at a place of its
/// own. What waits is bounded and dropped by a gap.
#[test]
fn a_call_frame_before_its_block_waits_for_the_announcement() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("m8", 0, "text"),
        tool("m8", Some(1), "c1", "running"),
    ]));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(live.blocks.len(), 1, "the call took a place of its own");
    assert_eq!(transcript.pending.len(), 1);
    transcript.apply(frames(vec![call_block("m8", 1, "c1", "bash")]));
    let live = transcript.live.as_ref().unwrap();
    let call = live.blocks[1]
        .call
        .as_ref()
        .expect("the waiting frame applied");
    assert_eq!(
        (call.call_id.as_str(), &call.phase),
        ("c1", &Phase::Running)
    );
    assert!(transcript.pending.is_empty());
    // Bounded: the oldest of too many goes.
    for n in 0..70 {
        transcript.apply(frames(vec![text("m9", n, "x")]));
    }
    assert_eq!(transcript.pending.len(), 64);
    transcript.apply(frames(vec![Frame::Gap]));
    assert!(transcript.pending.is_empty() && transcript.live.is_none());
}

/// Content goes to the block of its own message and place, and a call's
/// or a `say`'s to the block of its own call: mismatched content changes
/// nothing, and content of another message never lands in this one.
#[test]
fn content_of_another_message_or_call_is_not_applied() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m8", "order": 0, "blockKind": "message", "callId": "s1", "tool": "say"},
        {"kind": "block", "messageID": "m8", "order": 1, "blockKind": "tool", "callId": "c1", "tool": "bash"},
        {"kind": "block", "messageID": "m8", "order": 2, "blockKind": "text"},
        {"kind": "display", "messageID": "m8", "order": 0, "partType": "message", "callId": "s2", "chunk": "Wrong call"},
        {"kind": "display", "messageID": "m8", "order": 2, "partType": "reasoning", "chunk": "Wrong kind"},
        {"kind": "display", "messageID": "m9", "order": 2, "partType": "text", "chunk": "Another message"},
        {"kind": "tool", "messageID": "m8", "order": 1, "callId": "c9", "tool": "bash", "phase": "running"},
        {"kind": "display", "messageID": "m8", "order": 0, "partType": "message", "callId": "s1", "chunk": "Right"}
    ]))));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        blocks(live),
        [
            (0, BlockKind::Message, "Right".to_string()),
            (1, BlockKind::Tool, String::new()),
            (2, BlockKind::Text, String::new()),
        ]
    );
    assert!(
        live.blocks[1].call.is_none(),
        "another call's frame applied"
    );
    // The other message's text waits for its own block.
    assert_eq!(transcript.pending.len(), 1);
}

/// A `say` message's state frame applies only where it names the block's
/// message, place and call. The v1 sample's withdrawal named no message,
/// so it changes nothing; v2's names it and withdraws the message. A
/// frozen message keeps its words and takes no more.
#[test]
fn a_say_state_frame_applies_only_at_its_message_place_and_call() {
    let begun = || {
        let mut transcript = Transcript::default();
        let notices = notices("say-announced-as-call");
        let Display::Frames(mut batch) = display(&notices[1]).unwrap() else {
            panic!("frames")
        };
        batch.frames.pop();
        transcript.apply(Update::Display(display(&notices[0]).unwrap()));
        transcript.apply(Update::Display(Display::Frames(batch)));
        transcript
    };
    let state = |frame: Value| wire(json!([frame])).remove(0);
    // Shaped as v1 published it: no `messageID`.
    let mut transcript = begun();
    transcript.apply(frames(vec![state(
        json!({"kind": "message", "callId": "s1", "order": 0, "withdrawn": true}),
    )]));
    let block = &transcript.live.as_ref().unwrap().blocks[0];
    assert!(!block.withdrawn, "a state frame with no message applied");
    // Another call, or another place, is no match.
    for frame in [
        json!({"kind": "message", "messageID": "m8", "callId": "s9", "order": 0, "withdrawn": true}),
        json!({"kind": "message", "messageID": "m8", "callId": "s1", "order": 3, "withdrawn": true}),
        json!({"kind": "message", "messageID": "m9", "callId": "s1", "order": 0, "withdrawn": true}),
    ] {
        transcript.apply(frames(vec![state(frame)]));
    }
    assert!(!transcript.live.as_ref().unwrap().blocks[0].withdrawn);
    // v2's own frame withdraws it.
    let transcript = replay("say-announced-as-call");
    assert!(transcript.live.as_ref().unwrap().blocks[0].withdrawn);
    // Frozen: the words stay, later ones don't join.
    let mut transcript = begun();
    transcript.apply(frames(vec![
        state(json!({"kind": "message", "messageID": "m8", "callId": "s1", "order": 0, "frozen": true})),
        wire(json!([{"kind": "display", "messageID": "m8", "order": 0, "partType": "message",
            "callId": "s1", "chunk": " after the loss"}]))
        .remove(0),
    ]));
    let block = &transcript.live.as_ref().unwrap().blocks[0];
    assert_eq!((block.text.as_str(), block.frozen), ("Hi", true));
}

/// A call that ended never runs again: a running frame delayed or
/// replayed after its end changes nothing.
#[test]
fn a_late_running_frame_never_undoes_a_calls_end() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        call_block("m8", 0, "c1", "bash"),
        tool("m8", Some(0), "c1", "answered"),
        tool("m8", Some(0), "c1", "running"),
    ]));
    let call = transcript.live.as_ref().unwrap().blocks[0]
        .call
        .clone()
        .unwrap();
    assert_eq!(call.phase, Phase::Answered);
}

/// A baseline is authoritative: the blocks it lists, with the words it
/// gives, replace what the stream showed, and a reply it doesn't list is
/// gone until the transcript stores it. Its end marks the reply complete.
#[test]
fn a_baseline_replaces_what_the_stream_showed() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("m", 0, "reasoning"),
        thought("m", 0, "Thinking it through."),
        announce("m", 1, "text"),
        text("m", 1, "Hello there, watcher"),
    ]));
    let baseline = |blocks: Value, frame: &str| {
        display(
            json!({"seq": 9, "frame": {"kind": frame}, "blocks": blocks})
                .to_string()
                .as_bytes(),
        )
        .unwrap()
    };
    // The reasoning that showed at 0 is now a block apps don't draw.
    transcript.apply(Update::Display(baseline(
        json!([
            {"messageID": "m", "order": 0, "blockKind": "other"},
            {"messageID": "m", "order": 1, "blockKind": "text", "text": "Hello there"}
        ]),
        "display_end",
    )));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        blocks(live),
        [
            (0, BlockKind::Other("other".into()), String::new()),
            (1, BlockKind::Text, "Hello there".to_string())
        ]
    );
    assert!(live.written);
    // A baseline of another message leaves nothing of this one live.
    transcript.apply(Update::Display(baseline(
        json!([{"messageID": "n", "order": 0, "blockKind": "text", "text": "Next"}]),
        "display_gap",
    )));
    assert!(transcript.finished.is_empty());
    assert_eq!(
        transcript.live.map(|live| live.message_id),
        Some("n".into())
    );
}

/// Words a baseline gives count as written before the watch; words that
/// arrive after don't.
#[test]
fn words_from_a_baseline_count_as_written_before_the_watch() {
    let mut transcript = Transcript::default();
    transcript.apply(Update::Display(
        display(
            json!({"seq": 1, "frame": {"kind": "display_gap"}, "blocks": [
                {"messageID": "m", "order": 0, "blockKind": "text", "text": "Hello"}
            ]})
            .to_string()
            .as_bytes(),
        )
        .unwrap(),
    ));
    assert_eq!(transcript.live.as_ref().unwrap().blocks[0].before_watch, 5);
    transcript.apply(frames(vec![text("m", 0, " there")]));
    let block = &transcript.live.as_ref().unwrap().blocks[0];
    assert_eq!(
        (block.text.as_str(), block.before_watch),
        ("Hello there", 5)
    );
}

/// A reply the stream moves on from stays, complete, until the transcript
/// holds it. An oversized notice drops only what hasn't been stored.
#[test]
fn a_reply_left_for_the_next_message_stays_until_the_transcript_holds_it() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("a", 0, "text"),
        text("a", 0, "First step."),
    ]));
    // The next step is announced before the transcript holds the first.
    transcript.apply(frames(vec![
        announce("b", 0, "text"),
        text("b", 0, "Second"),
    ]));
    assert_eq!(
        transcript.live.as_ref().map(|l| l.message_id.as_str()),
        Some("b")
    );
    let left: Vec<_> = transcript
        .finished
        .iter()
        .map(|l| (l.message_id.as_str(), l.blocks[0].text.as_str(), l.written))
        .collect();
    assert_eq!(
        left,
        [("a", "First step.", true)],
        "the first step's words vanished"
    );
    transcript.apply(Update::Turns(stored(
        json!([{"messageId": "a", "ordinal": 1,
        "role": "assistant", "parts": [{"type": "text", "text": "First step.", "order": 0}]}]),
    )));
    assert!(transcript.finished.is_empty());
    transcript.apply(frames(vec![
        announce("c", 0, "text"),
        text("c", 0, "Third"),
    ]));
    assert_eq!(transcript.live.as_ref().unwrap().blocks[0].text, "Third");
    transcript.apply(Update::Display(Display::expired(12)));
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
    assert_eq!(transcript.messages.len(), 1);
    assert_eq!(transcript.messages[0].message_id, "a");
}

/// The tag a model writes at a reply's start, which the host strips
/// from the stored copy, doesn't show in a text block's live words: held
/// back while the text could still be one, dropped with its spaces when it
/// is, however the stream splits it or a baseline repeats it, in each text
/// block on its own. Text that only looks like a tag at first shows whole.
#[test]
fn a_replys_leading_tag_never_shows_in_its_live_words() {
    assert_eq!(start_of(""), Start::Undecided);
    assert_eq!(start_of("§1"), Start::Undecided);
    assert_eq!(start_of("§12§ "), Start::Undecided);
    assert_eq!(untagged("§12§  Done."), Some("Done."));
    assert_eq!(untagged("§12§Done."), Some("Done."));
    assert_eq!(untagged("§§ not a tag"), Some("§§ not a tag"));
    assert_eq!(untagged("§ 3 is the section"), Some("§ 3 is the section"));
    assert_eq!(untagged("Plain."), Some("Plain."));

    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("m", 0, "text"),
        announce("m", 1, "other"),
        announce("m", 2, "text"),
    ]));
    for chunk in ["§", "23", "§ ", "Che", "cking the build."] {
        transcript.apply(frames(vec![text("m", 0, chunk), text("m", 2, chunk)]));
        let live = transcript.live.as_ref().unwrap();
        for block in &live.blocks {
            assert!(
                !block.text.contains('§'),
                "the tag showed: {:?}",
                block.text
            );
        }
    }
    assert_eq!(
        transcript.live.as_ref().unwrap().blocks[0].text,
        "Checking the build."
    );
    // A baseline repeats the passage from its start, tag and all.
    transcript.apply(Update::Display(
        display(
            json!({"seq": 1, "frame": {"kind": "display_gap"}, "blocks": [
                {"messageID": "m", "order": 0, "blockKind": "text", "text": "§23§ Checking the build. Done"}
            ]})
            .to_string()
            .as_bytes(),
        )
        .unwrap(),
    ));
    assert_eq!(
        transcript.live.as_ref().unwrap().blocks[0].text,
        "Checking the build. Done"
    );
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("n", 0, "text"),
        text("n", 0, "§"),
        text("n", 0, "4 of the spec"),
    ]));
    assert_eq!(transcript.live.unwrap().blocks[0].text, "§4 of the spec");
}

/// A step of reasoning alone stays after the next step begins until its
/// stored copy arrives. The copy stands for the step whatever it holds:
/// reasoning it doesn't hold goes with the rest of the live step.
#[test]
fn reasoning_left_for_the_next_message_stays_until_its_stored_copy_arrives() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("a", 0, "reasoning"),
        thought("a", 0, "Core already takes the question."),
    ]));
    transcript.apply(frames(vec![
        announce("b", 0, "reasoning"),
        thought("b", 0, "Next I check"),
    ]));
    let left: Vec<_> = transcript
        .finished
        .iter()
        .map(|l| l.blocks[0].text.as_str())
        .collect();
    assert_eq!(
        left,
        ["Core already takes the question."],
        "the reasoning vanished"
    );
    // The step's own copy holds its call but not the reasoning; the host
    // stored the step as it ended, so the reasoning goes with it.
    transcript.apply(Update::Turns(stored(
        json!([{"messageId": "a", "ordinal": 1,
        "role": "assistant", "parts": [{"type": "tool", "tool": "read", "callId": "c", "order": 1,
        "finishedAtMs": 2}]}]),
    )));
    assert!(transcript.finished.is_empty());
}

/// A passage's stored part takes its place whatever words it holds: a host
/// stores a reply only once its words are final, so a copy shorter than the
/// stream showed, or worded otherwise, stands for the reply with no wait
/// and no end from the stream. A live passage at a place the copy doesn't
/// hold goes, down to a copy with no parts at all. Another message's copy
/// is no copy of it, whatever its words.
#[test]
fn a_stored_copy_takes_a_replys_place_whatever_words_it_holds() {
    let live = Live::of_blocks(
        "m",
        vec![
            Block::passage(0, BlockKind::Text, "First part."),
            Block::passage(1, BlockKind::Text, "Second part"),
        ],
        false,
    );
    let copy = |id: &str, parts: Value| {
        stored(json!([{"messageId": id, "ordinal": 1, "role": "assistant", "parts": parts}]))
    };
    let text = |order: u64, words: &str| json!({"type": "text", "text": words, "order": order});
    let shorter = copy("m", json!([text(0, "First part."), text(1, "Second")]));
    assert_eq!(
        shape(&live.pieces(Some(&shorter[0]), None, true)),
        ["stored 0", "stored 1"]
    );
    assert!(live.landed(&shorter, true));
    let reworded = copy("m", json!([text(0, "Other words."), text(1, "Entirely.")]));
    assert!(live.landed(&reworded, true));
    // The copy holds nothing at the second place: nothing stands there.
    let without = copy("m", json!([text(0, "First part.")]));
    assert_eq!(
        shape(&live.pieces(Some(&without[0]), None, true)),
        ["stored 0"]
    );
    assert!(live.landed(&without, true));
    let empty = copy("m", json!([]));
    assert_eq!(empty[0].placement(), Placement::Ordered);
    assert!(live.pieces(Some(&empty[0]), None, true).list.is_empty());
    assert!(live.landed(&empty, true));
    assert!(!live.landed(
        &copy("n", json!([text(0, "First part."), text(1, "Second part")])),
        true
    ));
}

/// An ordered reply's stored copy is the message with its id, and only
/// that one: a stored reply whose words match is not taken for it. Without
/// a copy, a complete reply is let go once the turn is over.
#[test]
fn an_ordered_reply_is_its_stored_copy_by_id_alone() {
    let mut transcript = Transcript {
        messages: stored(json!([
            {"messageId": "u1", "role": "user", "parts": [{"type": "text", "text": "Please read the notes."}]},
            {"messageId": "m41", "role": "assistant", "parts": [
                {"type": "text", "text": "Reading the notes first. Done.", "order": 0}]}
        ])),
        ..Transcript::default()
    };
    transcript.apply(frames(vec![
        announce("live-7f3a", 0, "text"),
        text("live-7f3a", 0, "Reading the notes first. Done."),
        Frame::End,
    ]));
    let live = transcript.live.clone().unwrap();
    assert!(
        live.stored_copy(&transcript.messages).is_none(),
        "taken by its words"
    );
    assert!(!live.landed(&transcript.messages, false));
    let later = Instant::now() + UNMATCHED_GRACE;
    assert!(live.unmatched(&transcript.messages, false, later));
    assert!(
        !live.unmatched(&transcript.messages, true, later),
        "let go in a turn"
    );
}

/// A complete reply no stored copy matches is let go once its session is
/// out of a turn and [`UNMATCHED_GRACE`] has passed, so its words don't
/// stay under the chat's last message for good; while the turn goes on,
/// or once a copy matches, it isn't.
#[test]
fn a_reply_no_copy_matches_is_let_go_once_the_turn_is_over() {
    let long_ago = Instant::now()
        .checked_sub(UNMATCHED_GRACE + Duration::from_secs(1))
        .expect("a clock past the grace");
    let orphan = Live {
        written_at: Some(long_ago),
        ..Live::of_blocks(
            "pi-live-9",
            vec![Block::passage(
                0,
                BlockKind::Reasoning,
                "Words no stored reply holds.",
            )],
            true,
        )
    };
    let mut transcript = Transcript {
        finished: vec![orphan.clone()],
        activity: Some(Activity::Busy),
        ..Transcript::default()
    };
    transcript.apply(Update::Held(None));
    assert_eq!(
        transcript.finished.len(),
        1,
        "let go while the turn goes on"
    );
    transcript.apply(Update::Activity(Activity::Idle));
    assert!(
        transcript.finished.is_empty(),
        "kept after the turn was over"
    );
    let now = Instant::now();
    assert_eq!(
        orphan.unmatched_at(&[], false),
        Some(long_ago + UNMATCHED_GRACE)
    );
    let fresh = Live {
        written_at: Some(now),
        ..orphan
    };
    assert!(!fresh.unmatched(&[], false, now), "let go before its grace");
}

/// A tool may finish after a rename but before the renamed page arrives.
/// The frame must not claim any other tool or guess a place for a new one.
#[test]
fn an_orderless_frame_needs_one_matching_call_and_keeps_its_key() {
    let keyed = |phase: &str, key: &str| {
        let mut frame = tool("reply", None, "id", phase);
        let Frame::Tool(call) = &mut frame else {
            unreachable!()
        };
        call.call_key = Some(key.into());
        frame
    };
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        call_block("reply", 0, "other", "bash"),
        call_block("reply", 1, "id", "bash"),
        announce("reply", 2, "tool"),
        tool("elsewhere", None, "id", "answered"),
        tool("reply", None, "unknown", "answered"),
    ]));
    assert_eq!(transcript.live.as_ref().unwrap().calls().count(), 0);
    transcript.apply(frames(vec![
        keyed("running", "key"),
        tool("reply", None, "id", "running"),
        keyed("answered", "different"),
    ]));
    let live = transcript.live.as_ref().unwrap();
    let call = live.block(1).unwrap().call.as_ref().unwrap();
    assert_eq!(call.phase, Phase::Running);
    assert_eq!(call.call_key.as_deref(), Some("key"));
    assert_eq!(live.calls().count(), 1);
    transcript.apply(frames(vec![
        keyed("answered", "key"),
        keyed("running", "key"),
    ]));
    assert_eq!(
        transcript
            .live
            .as_ref()
            .unwrap()
            .block(1)
            .unwrap()
            .call
            .as_ref()
            .unwrap()
            .phase,
        Phase::Answered
    );

    let mut ambiguous = Transcript::default();
    ambiguous.apply(frames(vec![
        call_block("reply", 0, "id", "bash"),
        call_block("reply", 1, "id", "bash"),
        keyed("running", "key"),
    ]));
    assert_eq!(ambiguous.live.as_ref().unwrap().calls().count(), 0);

    let mut existing = Transcript {
        messages: stored(
            json!([{"messageId":"reply", "ordinal":1, "role":"assistant", "parts":[
                {"type":"tool","tool":"bash","callId":"id","callKey":"key"}
            ]}]),
        ),
        activity: Some(Activity::Busy),
        ..Transcript::default()
    };
    existing.apply(frames(vec![
        keyed("running", "key"),
        keyed("answered", "different"),
    ]));
    assert_eq!(
        shape(&existing.finished[0].pieces(existing.messages.first(), None, true)),
        ["stored 0 Running"]
    );
}

/// A runner may name the call's view pin on its first frame only. A later
/// frame without one, such as the call's answer, keeps the pin given
/// before, so the call's tool card stays found; a frame naming another pin
/// replaces it.
#[test]
fn a_call_frame_without_a_view_pin_keeps_the_one_given_before() {
    let framed = |phase: &str, pin: Option<&str>| {
        let mut frame = json!({"kind": "tool", "messageID": "reply", "order": 0,
            "callId": "id", "callKey": "key", "tool": "echo", "phase": phase});
        if let Some(pin) = pin {
            frame["schemaPin"] = pin.into();
        }
        wire(json!([frame])).remove(0)
    };
    let held = |transcript: &Transcript| {
        let call = transcript.live.as_ref().unwrap().block(0).unwrap();
        let call = call.call.as_ref().unwrap();
        (call.phase.clone(), call.schema_pin.clone())
    };
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        call_block("reply", 0, "id", "echo"),
        framed("running", Some("tp1:echo:a:1")),
    ]));
    assert_eq!(
        held(&transcript),
        (Phase::Running, Some("tp1:echo:a:1".into()))
    );
    transcript.apply(frames(vec![framed("answered", None)]));
    assert_eq!(
        held(&transcript),
        (Phase::Answered, Some("tp1:echo:a:1".into())),
        "the answer without a pin dropped the one given before"
    );
    transcript.apply(frames(vec![framed("answered", Some("tp1:echo:b:2"))]));
    assert_eq!(
        held(&transcript),
        (Phase::Answered, Some("tp1:echo:b:2".into())),
        "a frame naming another pin replaces it"
    );
}

/// A call on the stream is its stored tool part by the key both carry.
/// Where either has none, it is by the id the model gave the call, and
/// two keys that differ are two calls whatever their ids.
#[test]
fn a_streamed_call_is_its_stored_part_by_key_then_by_id() {
    let frame = |key: Option<&str>| {
        let mut frame = json!({"callId": "c1", "kind": "tool",
            "messageID": "m", "phase": "running", "tool": "bash"});
        if let Some(key) = key {
            frame["callKey"] = key.into();
        }
        LiveCall::of(&frame).unwrap()
    };
    let stored = |key: Option<&str>, id: &str| {
        let mut part = json!({"type": "tool", "tool": "bash", "callId": id});
        if let Some(key) = key {
            part["callKey"] = key.into();
        }
        let row = json!({"messageId": "m", "role": "assistant", "parts": [part]});
        let message: Message = serde_json::from_value(row).unwrap();
        message.parts[0].clone()
    };
    assert!(frame(Some("k")).stored_as(&stored(Some("k"), "c1")));
    assert!(
        !frame(Some("k")).stored_as(&stored(Some("other"), "c1")),
        "two keys that differ"
    );
    assert!(
        frame(None).stored_as(&stored(None, "c1")),
        "no key on either"
    );
    assert!(
        frame(None).stored_as(&stored(Some("k"), "c1")),
        "no key on the frame"
    );
    assert!(
        frame(Some("k")).stored_as(&stored(None, "c1")),
        "no key on the part"
    );
    assert!(!frame(None).stored_as(&stored(None, "c2")), "another call");
    assert!(!frame(None).stored_as(&Part::Text("c1".into())));
}

/// The ordered frames carry a reply's display-tag stamp to the live reply.
#[test]
fn an_ordered_reply_keeps_its_stamp() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
        {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "Hi",
            "richUi": {"dialect": "1.0", "catalogDigest": "abc"}}
    ]))));
    let stamp = transcript.live.unwrap().rich_ui.unwrap();
    assert_eq!(
        (stamp.dialect.as_str(), stamp.catalog_digest.as_str()),
        ("1.0", "abc")
    );
}

/// Recordings of the feed before it was ordered (Prefrontal's vectors, a
/// Broca worker's attach, Occipital's tool frames and `say` frames): every
/// frame still reads as before, words, reasoning, calls, a `say` message's
/// text and its state included, but none names an `order`, so on the
/// ordered feed none places anything live.
#[test]
fn the_unordered_feed_still_reads_and_places_nothing() {
    let read = |bytes: &[u8]| {
        let reply: Value = serde_json::from_slice(bytes).unwrap();
        let body = reply.get("result").unwrap_or(&reply);
        display(body.to_string().as_bytes()).unwrap()
    };
    let samples: [&[u8]; 14] = [
        fixture_bytes!("phone-watch-v1.3/display-baseline.json"),
        fixture_bytes!("phone-watch-v1.3/display-incremental.json"),
        fixture_bytes!("phone-reader/live-attach.notice-1.json"),
        fixture_bytes!("phone-reader/live-attach.notice-5.json"),
        fixture_bytes!("phone-reader/live-reattach.notice-1.json"),
        fixture_bytes!("phone-reader-tool-frames-v1/01-baseline-mid-call.json"),
        fixture_bytes!("phone-reader-tool-frames-v1/02-calls-answered-and-a-gap.json"),
        fixture_bytes!("phone-reader-tool-frames-v1/03-run-end-ends-running-call.json"),
        fixture_bytes!("phone-reader-say-live-v1/03-watch-notice.json"),
        fixture_bytes!("phone-reader-say-live-v1/04-watch-notice.json"),
        fixture_bytes!("phone-reader-say-live-v1/06-watch-notice.json"),
        fixture_bytes!("phone-reader-say-live-v2/08-watch-notice.json"),
        fixture_bytes!("phone-reader-say-live-v2/09-session.display_read-baseline-unstored.json"),
        fixture_bytes!("phone-reader-live-ids-v1/02-unstored-message-frames.json"),
    ];
    let mut transcript = Transcript::default();
    let (mut words, mut thinking, mut calls, mut said, mut ended) =
        (String::new(), 0, Vec::new(), String::new(), Vec::new());
    for bytes in samples {
        let notice = read(bytes);
        let listed: Vec<Frame> = match &notice {
            Display::Baseline(baseline) => {
                calls.extend(
                    baseline
                        .calls
                        .iter()
                        .map(|c| (c.call_id.clone(), c.phase.clone())),
                );
                vec![baseline.frame.clone()]
            }
            Display::Frames(batch) => batch.frames.iter().map(|one| one.frame.clone()).collect(),
            Display::Expired(_) => Vec::new(),
        };
        for frame in listed {
            match frame {
                Frame::Text {
                    order: None,
                    reasoning: false,
                    chunk,
                    ..
                } => words.push_str(&chunk),
                Frame::Text {
                    order: None,
                    reasoning: true,
                    ..
                } => thinking += 1,
                Frame::Tool(call) => calls.push((call.call_id.clone(), call.phase.clone())),
                Frame::Say {
                    order: None, chunk, ..
                } => said.push_str(&chunk),
                Frame::SayEnded {
                    message_id: None,
                    withdrawn,
                    ..
                } => ended.push(withdrawn),
                _ => {}
            }
        }
        transcript.apply(Update::Display(notice));
    }
    assert!(
        words.contains("Hello") && words.contains("Xxx Xxxxxxx xx Xxxxxxxxxxx"),
        "{words:?}"
    );
    assert!(thinking > 0);
    assert!(calls.contains(&("c1".into(), Phase::Running)));
    assert!(calls.contains(&("c2".into(), Phase::Answered)));
    assert!(calls.contains(&("c3".into(), Phase::Unanswered)));
    assert!(
        said.starts_with("Build passed. <Badge tone=\"success\">1,651 tests</Badge> \u{e9}"),
        "{said:?}"
    );
    assert!(said.contains("Checking the"));
    // Neither a complete message nor the next running tool gives it a
    // position on the old feed, even when both arrive together.
    assert!(said.contains("Starting now."));
    assert!(calls.contains(&("call_bash".into(), Phase::Running)));
    assert_eq!(
        ended,
        [false, true],
        "a frozen and then a withdrawn message"
    );
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
}

/// A call's frames from a reply the runner doesn't order bring the stored
/// call up to date, and nothing else: with no stored call they place
/// nothing; a stored call that ended keeps what its copy says; a stored
/// call still running shows the stream's progress over its stored part,
/// which a gap drops.
#[test]
fn unordered_call_frames_only_bring_a_stored_call_up_to_date() {
    let read = |bytes: &[u8]| {
        let reply: Value = serde_json::from_slice(bytes).unwrap();
        Update::Display(display(&serde_json::to_vec(&reply["result"]).unwrap()).unwrap())
    };
    let running = stored(
        json!([{"messageId": "m1", "ordinal": 1, "role": "assistant", "parts": [
            {"type": "tool", "tool": "bash", "callId": "c1"},
            {"type": "tool", "tool": "bash", "callId": "c2"},
            {"type": "tool", "tool": "bash", "callId": "c3"}
        ]}]),
    );
    let mut transcript = Transcript {
        messages: running.clone(),
        activity: Some(Activity::Busy),
        ..Transcript::default()
    };
    transcript.apply(read(fixture_bytes!(
        "phone-reader-tool-frames-v1/01-baseline-mid-call.json"
    )));
    let progress = &transcript.finished[0].progress;
    assert_eq!(progress[0].call_id, "c1");
    // It had run 99 s when the frame was built; this app's clock adds the
    // time since it arrived.
    let arrived = progress[0].received.unwrap();
    assert_eq!(
        progress[0].running_for(arrived + Duration::from_secs(2)),
        Some(Duration::from_secs(101))
    );
    let pieces = transcript.finished[0].pieces(Some(&running[0]), None, true);
    assert_eq!(
        shape(&pieces)[0],
        "stored 0 Running",
        "the stored call lost the stream's progress"
    );
    assert!(!pieces.landed);
    // The gap drops the progress shown so far; the frames after it bring
    // only their own calls up to date.
    transcript.apply(read(fixture_bytes!(
        "phone-reader-tool-frames-v1/02-calls-answered-and-a-gap.json"
    )));
    transcript.apply(read(fixture_bytes!(
        "phone-reader-tool-frames-v1/03-run-end-ends-running-call.json"
    )));
    let progress: Vec<_> = transcript.finished[0]
        .progress
        .iter()
        .map(|call| {
            (
                call.call_id.as_str(),
                call.phase.clone(),
                call.unanswered.as_deref(),
            )
        })
        .collect();
    assert_eq!(progress, [("c3", Phase::Unanswered, Some("interrupted"))]);
    assert!(transcript.live.is_none(), "a call frame began a reply");
    // The OpenAI Chat recording: its stored call has ended, so its frames
    // change nothing.
    let mut transcript = Transcript {
        messages: page_of("openai-chat-unordered-page.json"),
        ..Transcript::default()
    };
    assert!(!watch(&mut transcript, &notices("openai-chat-unordered")));
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
}

/// The stored call takes its place as soon as its message, place and call
/// match, with the call's input; the stream's progress shows on it until
/// the copy ends the call, and never a run the session no longer has.
/// Whichever arrives first, one row stands at the place.
#[test]
fn a_stored_call_takes_its_place_at_once_with_the_streams_progress() {
    let case = notices("anthropic");
    let page = page_of("anthropic-page.json");
    // The copy as Broca stores a step whose call is still running: the call
    // has no end yet.
    let mut running = page.clone();
    let Part::Tool { finished_at_ms, .. } = &mut running[0].parts[2] else {
        panic!("a call")
    };
    *finished_at_ms = None;
    // The stream first, the copy after.
    let mut transcript = Transcript::default();
    let Display::Frames(mut batch) = display(&case[1]).unwrap() else {
        panic!("frames")
    };
    batch.frames.pop();
    transcript.apply(Update::Display(display(&case[0]).unwrap()));
    transcript.apply(Update::Display(Display::Frames(batch)));
    let live = transcript.live.clone().unwrap();
    assert_eq!(
        shape(&live.pieces(None, None, true)),
        [
            "live 0 Weighing the order.",
            "live 1 Checking the order.",
            "live 2 call"
        ]
    );
    let pieces = live.pieces(Some(&running[0]), None, true);
    assert_eq!(shape(&pieces), ["stored 0", "stored 1", "stored 2 Running"]);
    let Piece::Stored {
        part: Part::Tool { arguments, .. },
        ..
    } = &pieces.list[2]
    else {
        panic!("the stored call")
    };
    assert_eq!(arguments.as_deref(), Some("{}"));
    assert!(!pieces.landed, "handed over while the call ran");
    // Out of a turn, a running call shows no run.
    assert_eq!(
        shape(&live.pieces(Some(&running[0]), None, false))[2],
        "stored 2"
    );
    // The copy first, then the stream: the call's frame brings the stored
    // call up to date, and a stale running frame after its end changes
    // nothing.
    let mut transcript = Transcript {
        messages: running.clone(),
        activity: Some(Activity::Busy),
        ..Transcript::default()
    };
    assert!(!watch(&mut transcript, &case));
    let first = transcript
        .finished
        .iter()
        .find(|l| l.message_id == "g@GENERATION@.6")
        .unwrap();
    assert_eq!(
        first.blocks[2].call.as_ref().unwrap().phase,
        Phase::Answered
    );
    transcript.apply(frames(vec![
        wire(json!([{"kind": "tool", "messageID": "g@GENERATION@.6",
        "order": 2, "callId": "toolu_sample", "tool": "work", "phase": "running"}]))
        .remove(0),
    ]));
    let first = transcript
        .finished
        .iter()
        .find(|l| l.message_id == "g@GENERATION@.6")
        .unwrap();
    assert_eq!(
        first.blocks[2].call.as_ref().unwrap().phase,
        Phase::Answered
    );
    assert_eq!(
        shape(&first.pieces(Some(&transcript.messages[0]), None, true)),
        ["stored 0", "stored 1", "stored 2 Answered"]
    );
    // Once the copy ends the call, the copy stands for the reply.
    assert!(first.landed(&page, true));
    // A frame for the call once its copy has ended changes nothing.
    let mut stored_first = Transcript {
        messages: page.clone(),
        ..Transcript::default()
    };
    stored_first.apply(frames(vec![tool(
        "g@GENERATION@.6",
        Some(2),
        "toolu_sample",
        "running",
    )]));
    assert!(stored_first.finished.is_empty() && stored_first.pending.is_empty());
}

/// A copy may leave a place empty, as one with reasoning apps don't draw
/// does: the places it holds still hand over one by one, and the hole
/// holds nothing back.
#[test]
fn a_stored_copy_with_a_hole_hands_over_place_by_place() {
    let transcript = replay("openai-responses-no-summary");
    let page = page_of("openai-responses-no-summary-page.json");
    assert_eq!(page[0].placement(), Placement::Ordered);
    let first = &transcript.finished[0];
    let pieces = first.pieces(Some(&page[0]), None, true);
    assert_eq!(shape(&pieces), ["stored 0", "stored 1"]);
    assert!(pieces.landed);
    assert!(first.landed(&page, true));
}

/// The stored parts' places: all present and rising, none, or uneven.
#[test]
fn a_copy_places_its_parts_all_none_or_unevenly() {
    let placed = |orders: Value| {
        let parts: Vec<Value> = orders
            .as_array()
            .unwrap()
            .iter()
            .map(|order| {
                let mut part = json!({"type": "text", "text": "x"});
                if !order.is_null() {
                    part["order"] = order.clone();
                }
                part
            })
            .collect();
        stored(json!([{"messageId": "m", "role": "assistant", "parts": parts}]))[0].placement()
    };
    assert_eq!(placed(json!([0, 2, 7])), Placement::Ordered);
    assert_eq!(placed(json!([null, null])), Placement::Unordered);
    assert_eq!(placed(json!([0, null])), Placement::Malformed);
    assert_eq!(placed(json!([1, 1])), Placement::Malformed);
    assert_eq!(placed(json!([2, 1])), Placement::Malformed);
}

/// A copy whose places can't be matched one by one never mixes with live
/// places: the live reply keeps the message's place until the pacing of its
/// words has shown them all, and then the copy replaces it whole, whatever
/// it holds. A call or a passage the copy doesn't hold goes with the rest.
/// A call the copy still records as running keeps the stream's progress or
/// end on its stored part, so a call the stream saw end never runs again.
#[test]
fn a_copy_without_usable_places_replaces_the_reply_whole() {
    let transcript = replay("anthropic");
    let first = &transcript.finished[0];
    let unordered = page_of("openai-chat-unordered-page.json");
    // That copy's call has another id; this one names the reply's own.
    let mut whole = unordered.clone();
    whole[0].message_id = "g@GENERATION@.6".into();
    let Part::Tool { call_id, .. } = &mut whole[0].parts[2] else {
        panic!("a call")
    };
    *call_id = Some("toolu_sample".into());
    let pieces = first.pieces(Some(&whole[0]), None, true);
    assert!(pieces.landed);
    assert_eq!(shape(&pieces), ["stored 0", "stored 1", "stored 2"]);
    // A copy of the two passages alone stands for the reply too.
    let mut text_only = whole.clone();
    text_only[0].parts.truncate(2);
    let pieces = first.pieces(Some(&text_only[0]), None, true);
    assert!(pieces.landed);
    assert_eq!(shape(&pieces), ["stored 0", "stored 1"]);
    // The copy still records the call as running; the stream saw it end.
    let mut running = whole.clone();
    let Part::Tool { finished_at_ms, .. } = &mut running[0].parts[2] else {
        panic!("a call")
    };
    *finished_at_ms = None;
    let pieces = first.pieces(Some(&running[0]), None, true);
    assert_eq!(
        shape(&pieces),
        ["stored 0", "stored 1", "stored 2 Answered"]
    );
    assert!(!pieces.landed, "handed over before the copy ended the call");
    // Uneven places: the same, and logged once, without words.
    let mut uneven = page_of("anthropic-page.json");
    uneven[0].orders[1] = None;
    assert_eq!(uneven[0].placement(), Placement::Malformed);
    assert!(first.pieces(Some(&uneven[0]), None, true).landed);
    let mut logged = std::collections::HashSet::new();
    handover::log_misplaced(&mut logged, &[first], &uneven);
    handover::log_misplaced(&mut logged, &[first], &uneven);
    assert_eq!(logged.len(), 1);
}

/// An announced block that may still show something holds back the places
/// after it, so nothing appears above what is already shown; a block apps
/// don't draw, a withdrawn message, a call's result and a file the reply
/// carries hold nothing back, and neither does an empty block the reply
/// ended or the stored copy passed.
#[test]
fn only_a_block_that_may_still_show_holds_back_what_follows() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "text"},
        {"kind": "display", "messageID": "m", "order": 0, "partType": "text", "chunk": "First."},
        {"kind": "block", "messageID": "m", "order": 1, "blockKind": "file"},
        {"kind": "block", "messageID": "m", "order": 2, "blockKind": "tool", "callId": "c1", "tool": "bash"},
        {"kind": "block", "messageID": "m", "order": 3, "blockKind": "tool_result", "callId": "c1"},
        {"kind": "block", "messageID": "m", "order": 4, "blockKind": "other"},
        {"kind": "block", "messageID": "m", "order": 5, "blockKind": "text"},
        {"kind": "block", "messageID": "m", "order": 6, "blockKind": "tool", "callId": "c2", "tool": "read"}
    ]))));
    let live = transcript.live.clone().unwrap();
    assert_eq!(
        shape(&live.pieces(None, None, true)),
        ["live 0 First.", "live 2 call"],
        "a file or a call's result drew, or the empty text let the next call pass"
    );
    transcript.apply(frames(vec![text("m", 5, "Then.")]));
    let live = transcript.live.clone().unwrap();
    assert_eq!(
        shape(&live.pieces(None, None, true)),
        [
            "live 0 First.",
            "live 2 call",
            "live 5 Then.",
            "live 6 call"
        ]
    );
    // A call announced before its tool is known waits; once it becomes a
    // `say` that is withdrawn, it holds nothing back.
    let mut transcript = Transcript::default();
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "tool", "callId": "s1"},
        {"kind": "block", "messageID": "m", "order": 1, "blockKind": "text"},
        {"kind": "display", "messageID": "m", "order": 1, "partType": "text", "chunk": "After."}
    ]))));
    assert!(shape(&transcript.live.as_ref().unwrap().pieces(None, None, true)).is_empty());
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "message", "callId": "s1"},
        {"kind": "message", "messageID": "m", "order": 0, "callId": "s1", "withdrawn": true}
    ]))));
    assert_eq!(
        shape(&transcript.live.as_ref().unwrap().pieces(None, None, true)),
        ["live 1 After."]
    );
    // An empty block the stored copy passed holds nothing back.
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("m", 0, "text"),
        call_block("m", 1, "c1", "bash"),
    ]));
    let live = transcript.live.clone().unwrap();
    assert!(shape(&live.pieces(None, None, true)).is_empty());
    let copy = stored(json!([{"messageId": "m", "role": "assistant", "parts": [
        {"type": "tool", "tool": "bash", "callId": "c1", "order": 1}]}]));
    assert_eq!(
        shape(&live.pieces(Some(&copy[0]), None, true)),
        ["stored 0"]
    );
}

/// A call whose frames brought its stored part up to date before its
/// block was announced, as when the stream's frames are replayed, keeps
/// its end once the block is announced: a running frame replayed after
/// that doesn't make it run again.
#[test]
fn a_call_ended_before_its_block_is_announced_stays_ended() {
    let mut transcript = Transcript {
        messages: stored(
            json!([{"messageId": "m", "ordinal": 2, "role": "assistant", "parts": [
                {"type": "tool", "tool": "bash", "callId": "c1", "order": 1}
            ]}]),
        ),
        activity: Some(Activity::Busy),
        ..Transcript::default()
    };
    transcript.apply(frames(vec![tool("m", Some(1), "c1", "answered")]));
    assert_eq!(transcript.finished[0].progress[0].phase, Phase::Answered);
    // The stored copy holds no part at 0; the stream announces what was
    // there as a block apps don't draw.
    transcript.apply(frames(vec![
        announce("m", 0, "other"),
        call_block("m", 1, "c1", "bash"),
        tool("m", Some(1), "c1", "running"),
    ]));
    let live = transcript
        .live
        .iter()
        .chain(&transcript.finished)
        .find(|live| live.block(1).is_some())
        .expect("the announced block");
    assert_eq!(
        live.block(1)
            .unwrap()
            .call
            .as_ref()
            .map(|call| call.phase.clone()),
        Some(Phase::Answered)
    );
    assert!(live.progress.is_empty(), "the call shows twice");
}

/// A reply placed again from its start, by a gap or a baseline, is a new
/// reply to the reveal even under the same id.
#[test]
fn a_reply_placed_again_is_begun_anew() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![announce("m", 0, "text"), text("m", 0, "Old ")]));
    let first = transcript.live.as_ref().unwrap().epoch;
    transcript.apply(frames(vec![Frame::Gap, announce("m", 0, "text")]));
    let again = transcript.live.as_ref().unwrap().epoch;
    assert_ne!(first, again);
    transcript.apply(Update::Display(
        display(
            json!({"seq": 1, "frame": {"kind": "display_gap"}, "blocks": [
                {"messageID": "m", "order": 0, "blockKind": "text", "text": "answer"}
            ]})
            .to_string()
            .as_bytes(),
        )
        .unwrap(),
    ));
    assert_ne!(transcript.live.as_ref().unwrap().epoch, again);
}
