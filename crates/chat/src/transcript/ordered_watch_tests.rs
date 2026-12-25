//! The ordered display feed's rules at the watch and the live assembly:
//! the pinned samples are the producer's bytes, every watch case replays,
//! a live view replaced by another (a new ring) starts over from its own
//! baseline, and a message's blocks are placed only in turn from its first
//! place.

use serde_json::{Value, json};

use super::live_tests::{
    announce, blocks, frames, manifest_names, notices, replay, text, watch, watch_cases, wire,
};
use super::*;

/// A display notice read from its wire shape.
fn read_notice(value: Value) -> Display {
    display(value.to_string().as_bytes()).unwrap()
}

/// The set's files are the producer's: its `SHA256SUMS` and `README.md`
/// have the digests its provenance names, every listed file has its
/// listed digest, and the directory holds nothing else.
#[test]
fn ordered_v6_files_match_the_published_checksums() {
    use sha2::{Digest, Sha256};

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-ordered-v6");
    let manifest = std::fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "4ba4a6d26e66c8752efcd8f2ca18756cdf24b594927e85aedd80a99eb2d47c83"
    );
    assert_eq!(
        hex::encode(Sha256::digest(
            std::fs::read(dir.join("README.md")).unwrap()
        )),
        "6b02c71d41dc12e3ce963331b31f564a7558b8074ba707008acafc2c66422ee4"
    );
    assert_eq!(manifest.lines().count(), 125);
    assert_eq!(
        manifest
            .lines()
            .filter(|line| line.ends_with(".json"))
            .count(),
        125
    );
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        let bytes = std::fs::read(dir.join(name)).unwrap();
        assert_eq!(hex::encode(Sha256::digest(bytes)), digest, "{name}");
    }
    let mut held: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    held.sort();
    let mut expected = manifest_names();
    expected.extend(["PROVENANCE.md", "README.md", "SHA256SUMS"].map(String::from));
    expected.sort();
    assert_eq!(held, expected);
}

/// Every watch case the set holds replays through one watch, numbers
/// checked, without starting over, and leaves what its recording shows.
#[test]
fn every_watch_case_replays_through_one_watch() {
    for case in watch_cases() {
        let mut transcript = Transcript::default();
        assert!(
            !watch(&mut transcript, &notices(&case)),
            "{case} started over"
        );
    }
    use BlockKind::{Text, Tool};
    let words = |list: &[(u64, BlockKind, &str)]| -> Vec<(u64, BlockKind, String)> {
        list.iter()
            .map(|(order, kind, text)| (*order, kind.clone(), (*text).to_owned()))
            .collect()
    };
    // OpenCode 2: an empty text block opens the step, which is stored after
    // its call ends; the next step's text follows.
    let transcript = replay("opencode2");
    let first = &transcript.finished[0];
    assert_eq!(first.message_id, "msg_26f9e53df00198VKIeAENOzIKu");
    assert_eq!(
        blocks(first),
        words(&[(0, Text, ""), (1, Text, "Ordered reply"), (2, Tool, "")])
    );
    assert_eq!(
        first.blocks[2].call.as_ref().map(|call| &call.phase),
        Some(&Phase::Answered)
    );
    let next = transcript.live.as_ref().unwrap();
    assert_eq!(next.message_id, "msg_26f9e5719001ExwU23f2YkF5yQ");
    assert_eq!(blocks(next), words(&[(0, Text, "All done")]));
    // Live words lost: the runner no longer announces the reply's blocks
    // when it stores it, so after the gap nothing of it shows live.
    for case in ["opencode2-gap", "pi-gap", "claude-code-gap"] {
        assert_eq!(notices(case).len(), 2, "{case}");
        let transcript = replay(case);
        assert!(
            transcript.live.is_none() && transcript.finished.is_empty(),
            "{case}"
        );
        assert!(transcript.pending.is_empty(), "{case}");
    }
    // An oversized text frame stands for a gap: the message it cut short
    // shows nothing more live, its later block included, and nothing of it
    // waits to be played into a later announcement.
    for case in ["oversize", "oversize-baseline"] {
        let transcript = replay(case);
        assert!(
            transcript.live.is_none() && transcript.finished.is_empty(),
            "{case}"
        );
        assert!(transcript.pending.is_empty(), "{case}");
    }
}

/// A watch numbers frames within one ring. A baseline of another ring, as
/// after the runner restarts, opens a new view whatever its numbers, and a
/// late batch of the ring left behind changes nothing, even when its
/// numbers follow on from the new view's. Frames of a ring whose baseline
/// the watch never had start the watch over.
#[test]
fn a_new_ring_starts_the_view_over_and_a_late_batch_of_the_old_one_is_dropped() {
    let mut transcript = Transcript::default();
    let mut seq = WatchSeq::default();
    let mut admit = |transcript: &mut Transcript, display: Display| {
        let Admitted { notice, recover } = seq.admit(display);
        let applied = notice.is_some();
        if let Some(notice) = notice {
            transcript.apply(Update::Display(notice));
        }
        (applied, recover)
    };
    for body in notices("anthropic") {
        assert_eq!(
            admit(&mut transcript, display(&body).unwrap()),
            (true, false)
        );
    }
    // The restart's baseline numbers past the old view's last frame (10).
    let restarted = json!({"seq": 12, "ring": "ring-b", "frame": {"kind": "display_gap"},
        "blocks": [{"messageID": "n", "order": 0, "blockKind": "text", "text": "Fresh"}]});
    assert_eq!(
        admit(&mut transcript, read_notice(restarted.clone())),
        (true, false)
    );
    assert!(transcript.finished.is_empty());
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        [(0, BlockKind::Text, "Fresh".to_string())]
    );
    // A batch of the old ring delivered late, numbered as if it followed.
    let late = json!({"seq": 13, "ring": "@RING@", "frames": [
        {"seq": 13, "frame": {"kind": "display", "messageID": "n", "order": 0, "partType": "text", "chunk": " stale"}},
        {"seq": 14, "frame": {"kind": "block", "messageID": "g@GENERATION@.17", "order": 0, "blockKind": "text"}}
    ]});
    assert_eq!(admit(&mut transcript, read_notice(late)), (false, false));
    let next = json!({"seq": 13, "ring": "ring-b", "frames": [
        {"seq": 13, "frame": {"kind": "display", "messageID": "n", "order": 0, "partType": "text", "chunk": " words"}}
    ]});
    assert_eq!(admit(&mut transcript, read_notice(next)), (true, false));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        (live.message_id.as_str(), live.blocks[0].text.as_str()),
        ("n", "Fresh words")
    );
    assert!(transcript.finished.is_empty());
    // The same baseline delivered again is a repeat, and so is a baseline
    // of the ring left behind.
    assert_eq!(
        admit(&mut transcript, read_notice(restarted)),
        (false, false)
    );
    let old_baseline = json!({"seq": 20, "ring": "@RING@", "frame": {"kind": "display_gap"}});
    assert_eq!(
        admit(&mut transcript, read_notice(old_baseline)),
        (false, false)
    );
    // Frames of a ring this watch never had a baseline for can't be
    // placed: the watch starts over, applying none of them.
    let unknown = json!({"seq": 14, "ring": "ring-c", "frames": [
        {"seq": 14, "frame": {"kind": "display_end"}}
    ]});
    assert_eq!(admit(&mut transcript, read_notice(unknown)), (false, true));
    assert!(!transcript.live.as_ref().unwrap().written);
    // Its own baseline opens it, numbered from anywhere.
    let small = json!({"seq": 1, "ring": "ring-c", "frame": {"kind": "display_gap"}});
    assert_eq!(admit(&mut transcript, read_notice(small)), (true, false));
    assert!(transcript.live.is_none());
}

/// A watch starts at its baseline. Frames before it can't be placed, so
/// the watch starts over; a numbered `windowExpired` in its place, for a
/// baseline too large to send, opens the watch, which reads on after it.
#[test]
fn a_watch_opens_at_its_baseline_or_an_expired_one() {
    let first = json!({"seq": 2, "ring": "@RING@", "frames": [
        {"seq": 2, "frame": {"kind": "block", "messageID": "m8", "order": 0, "blockKind": "text"}}
    ]});
    let mut seq = WatchSeq::default();
    assert_eq!(
        seq.admit(read_notice(first.clone())),
        Admitted {
            notice: None,
            recover: true
        }
    );
    let mut seq = WatchSeq::default();
    let opening = notices("oversize-baseline").remove(0);
    let Admitted { notice: opened, .. } = seq.admit(display(&opening).unwrap());
    assert!(matches!(
        opened,
        Some(Display::Expired(Expiry { seq: 5, .. }))
    ));
    let after = json!({"seq": 6, "ring": "@RING@", "frames": [
        {"seq": 6, "frame": {"kind": "block", "messageID": "m9", "order": 0, "blockKind": "text"}}
    ]});
    let Admitted { notice, recover } = seq.admit(read_notice(after));
    assert!(notice.is_some() && !recover);
    // A notice from before the expired one is a repeat.
    assert_eq!(
        seq.admit(read_notice(first)),
        Admitted {
            notice: None,
            recover: false
        }
    );
}

/// A message's first place is 0 on the ordered feed. A message whose
/// stream starts past it lost its start and shows nothing live; one whose
/// first block is an empty passage, as OpenCode 2 and Pi open a step, is
/// whole from its start.
#[test]
fn a_message_missing_its_first_place_shows_nothing_live() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("m", 1, "text"),
        text("m", 1, "Ordered reply"),
    ]));
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("m", 0, "text"),
        announce("m", 1, "text"),
        text("m", 1, "Ordered reply"),
    ]));
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        [
            (0, BlockKind::Text, String::new()),
            (1, BlockKind::Text, "Ordered reply".to_string())
        ]
    );
}

/// A gap ends the messages live then. Another message starting from its
/// first place doesn't let the interrupted one back in from a later place,
/// and nothing of the interrupted one waits for an announcement.
#[test]
fn an_interrupted_message_never_comes_back_as_a_fragment() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("a", 0, "text"),
        text("a", 0, "Started"),
        announce("a", 1, "text"),
        Frame::Gap,
        announce("b", 0, "text"),
        text("b", 0, "Next"),
        text("a", 2, "lost tail"),
        announce("a", 2, "text"),
        text("a", 2, "more tail"),
        announce("a", 3, "tool"),
    ]));
    let ids: Vec<_> = transcript
        .live
        .iter()
        .chain(&transcript.finished)
        .map(|live| live.message_id.as_str())
        .collect();
    assert_eq!(ids, ["b"]);
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        [(0, BlockKind::Text, "Next".to_string())]
    );
    assert!(transcript.pending.is_empty(), "{:?}", transcript.pending);
}

/// A place announced past one never announced lost its predecessor: it
/// and every place after it are left out, however often the stream or a
/// fresh watch's baseline repeats them, and the watch is not started over
/// for it. The places before the missing one stay.
#[test]
fn a_missing_middle_place_leaves_the_rest_out() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("m", 0, "text"),
        text("m", 0, "Kept"),
        announce("m", 2, "text"),
        text("m", 2, "Out of turn"),
        announce("m", 3, "tool"),
    ]));
    let kept = [(0, BlockKind::Text, "Kept".to_string())];
    assert_eq!(blocks(transcript.live.as_ref().unwrap()), kept);
    let baseline = json!({"seq": 1, "ring": "@RING@", "frame": {"kind": "display_gap"}, "blocks": [
        {"messageID": "m", "order": 0, "blockKind": "text", "text": "Kept"},
        {"messageID": "m", "order": 2, "blockKind": "text", "text": "Out of turn"},
        {"messageID": "m", "order": 3, "blockKind": "tool", "callId": "c1", "tool": "bash"}
    ]});
    for _ in 0..3 {
        // Each a fresh watch, as when the watch is opened again.
        let mut seq = WatchSeq::default();
        let Admitted { notice, recover } = seq.admit(read_notice(baseline.clone()));
        assert!(!recover);
        transcript.apply(Update::Display(notice.unwrap()));
        transcript.apply(frames(vec![
            announce("m", 4, "text"),
            text("m", 4, "Later"),
        ]));
        assert_eq!(blocks(transcript.live.as_ref().unwrap()), kept);
    }
}

/// A place already held may be announced again, late or as what it turns
/// out to be: a call that is a `say` message becomes one at its place, and
/// a repeated announcement moves nothing.
#[test]
fn a_late_repeat_at_a_held_place_is_announced_again() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(wire(json!([
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "tool", "callId": "s1"},
        {"kind": "block", "messageID": "m", "order": 1, "blockKind": "text"},
        {"kind": "display", "messageID": "m", "order": 1, "partType": "text", "chunk": "Words"},
        {"kind": "block", "messageID": "m", "order": 2, "blockKind": "reasoning"},
        {"kind": "block", "messageID": "m", "order": 0, "blockKind": "message", "callId": "s1", "tool": "say"},
        {"kind": "display", "messageID": "m", "order": 0, "partType": "message", "callId": "s1", "chunk": "Said"},
        {"kind": "block", "messageID": "m", "order": 1, "blockKind": "text"}
    ]))));
    assert_eq!(
        blocks(transcript.live.as_ref().unwrap()),
        [
            (0, BlockKind::Message, "Said".to_string()),
            (1, BlockKind::Text, "Words".to_string()),
            (2, BlockKind::Reasoning, String::new())
        ]
    );
}

/// A stored call takes its frames' progress by its own id even with no
/// block announced, and only its own: a frame of another call at its
/// place changes nothing.
#[test]
fn a_stored_call_takes_progress_by_its_identity_alone() {
    let mut transcript = Transcript {
        messages: super::live_tests::stored(json!([{"messageId": "m", "ordinal": 2,
        "role": "assistant", "parts": [
            {"type": "tool", "tool": "bash", "callId": "c1", "order": 1}
        ]}])),
        activity: Some(Activity::Busy),
        ..Transcript::default()
    };
    transcript.apply(frames(vec![
        super::live_tests::tool("m", Some(1), "c9", "running"),
        super::live_tests::tool("m", Some(1), "c1", "running"),
    ]));
    let progress: Vec<_> = transcript
        .finished
        .iter()
        .flat_map(|live| &live.progress)
        .map(|call| call.call_id.as_str())
        .collect();
    assert_eq!(progress, ["c1"]);
}

fn v7_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/phone-reader-ordered-v7")
}

fn v7_sample(name: &str) -> Vec<u8> {
    std::fs::read(v7_dir().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

#[test]
fn ordered_v7_files_match_the_published_checksums() {
    use sha2::{Digest, Sha256};

    let manifest = v7_sample("SHA256SUMS");
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "b8d0610c4cc7cb3a20f4bf25cc0ac24a5da215444f8c4e010293a44e1f86f1a6"
    );
    assert_eq!(
        hex::encode(Sha256::digest(v7_sample("README.md"))),
        "c46f574fc4dedc436448f5e2e51c7f531463144109e0a9f496cc51b64a013a04"
    );
    let mut verified = Vec::new();
    for line in std::str::from_utf8(&manifest).unwrap().lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        assert!(name.ends_with(".json"), "{name}");
        assert_eq!(
            hex::encode(Sha256::digest(v7_sample(name))),
            digest,
            "{name}"
        );
        verified.push(name.to_owned());
    }
    assert_eq!(verified.len(), 125);
    verified.extend(["PROVENANCE.md", "README.md", "SHA256SUMS"].map(String::from));
    verified.sort_unstable();
    let mut held: Vec<_> = std::fs::read_dir(v7_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    held.sort_unstable();
    assert_eq!(held, verified);
}

#[test]
fn every_ordered_v7_watch_case_replays_and_places_its_blocks() {
    const REQUEST: &str = "-01-session.display_watch.request.json";
    const NOTICE: &str = "-watch-notice.json";
    let manifest = String::from_utf8(v7_sample("SHA256SUMS")).unwrap();
    let names: Vec<_> = manifest
        .lines()
        .map(|line| line.split_once("  ").unwrap().1)
        .collect();
    let cases: Vec<_> = names
        .iter()
        .filter_map(|name| name.strip_suffix(REQUEST))
        .collect();
    assert_eq!(cases.len(), 25);
    let mut read = 0;
    for case in cases {
        let request: Value =
            serde_json::from_slice(&v7_sample(&format!("{case}{REQUEST}"))).unwrap();
        let harness = match case.split('-').next().unwrap() {
            "opencode2" => "opencode2",
            "pi" => "pi",
            "claude" => "claude-code",
            _ => "broca",
        };
        assert_eq!(request["method"], "session.display_watch", "{case}");
        assert_eq!(
            super::as_asked(request["params"].clone()),
            display::display_params(harness, "alfonso:head"),
            "{case}"
        );

        let mut files: Vec<_> = names
            .iter()
            .copied()
            .filter(|name| {
                name.strip_prefix(case)
                    .and_then(|rest| rest.strip_suffix(NOTICE))
                    .is_some_and(|number| number.len() == 3 && number.starts_with('-'))
            })
            .collect();
        files.sort_unstable();
        assert!(!files.is_empty(), "{case}: no notices");
        let mut next = None;
        let bodies: Vec<_> = files
            .into_iter()
            .enumerate()
            .map(|(i, file)| {
                assert_eq!(file, format!("{case}-{:02}{NOTICE}", i + 2));
                let body = v7_sample(file);
                let notice = display(&body).unwrap();
                assert_eq!(notice.ring(), Some("@RING@"), "{file}");
                match notice {
                    Display::Baseline(baseline) => {
                        assert_eq!((next, baseline.seq), (None, Some(1)), "{file}");
                        next = Some(2);
                    }
                    Display::Expired(expiry) => {
                        assert_eq!(expiry.seq, next.unwrap_or(5), "{file}");
                        assert_eq!(
                            case,
                            if i == 0 {
                                "oversize-baseline"
                            } else {
                                "oversize"
                            }
                        );
                        next = Some(expiry.seq + 1);
                    }
                    Display::Frames(batch) => {
                        let mut at = next.expect("a batch must follow an opening notice");
                        assert!(!batch.frames.is_empty(), "{file}");
                        for one in batch.frames {
                            assert_eq!(one.seq, Some(at), "{file}");
                            assert_ne!(one.frame, Frame::Other, "{file} at {at}");
                            at += 1;
                        }
                        assert_eq!(batch.seq, Some(at - 1), "{file}");
                        next = Some(at);
                    }
                }
                body
            })
            .collect();
        read += bodies.len();
        let mut transcript = Transcript::default();
        assert!(!watch(&mut transcript, &bodies), "{case} started over");
        assert_v7_assembly(case, &transcript);
    }
    assert_eq!(read, 62);
    assert_eq!(
        read,
        names.iter().filter(|name| name.ends_with(NOTICE)).count()
    );
}

fn assert_v7_assembly(case: &str, transcript: &Transcript) {
    use BlockKind::{Message, Reasoning, Text, Tool};
    let other = || BlockKind::Other("other".into());
    let without_summary = [
        (0, other(), ""),
        (1, Text, "Checking the order."),
        (2, Tool, ""),
    ];
    let attached = [
        (0, Reasoning, "thinking"),
        (1, other(), ""),
        (2, Text, "answer"),
        (3, Tool, ""),
    ];
    let ordered = &[(0, Text, ""), (1, Text, "Ordered reply"), (2, Tool, "")];
    let unrepairable = &[
        (0, Reasoning, ""),
        (1, Text, "Mislabelled reply"),
        (2, Tool, ""),
    ];
    let (finished, live): (Option<&[_]>, Option<&[_]>) = match case {
        "anthropic" | "gemini" | "openai-responses" => (
            Some(&[
                (0, Reasoning, "Weighing the order."),
                (1, Text, "Checking the order."),
                (2, Tool, ""),
            ]),
            Some(&[(0, Text, "")]),
        ),
        "openai-responses-no-summary" => (Some(&without_summary), Some(&[(0, Text, "")])),
        "attach" => (None, Some(&attached)),
        "call-before-one-chunk-say" => (None, Some(&[(0, Tool, ""), (1, Message, "Sent.")])),
        "five-blocks" => (
            None,
            Some(&[
                (0, Text, "Before"),
                (1, Tool, ""),
                (2, Tool, ""),
                (3, Reasoning, "Thinking"),
                (4, Text, "After"),
            ]),
        ),
        "say-before-streaming-call" => (None, Some(&[(0, Message, "On it."), (1, Tool, "")])),
        "say-sent-whole" => (None, Some(&[(0, Message, "Starting now."), (1, Tool, "")])),
        "say-announced-as-call" => (None, Some(&[(0, Message, "Hi")])),
        "replayed-call-before-its-block" => (None, Some(&[(0, Tool, "")])),
        "reset" => (None, Some(&[(0, Text, "final answer")])),
        "claude-code" | "pi" => (None, Some(ordered)),
        "opencode2" => (Some(ordered), Some(&[(0, Text, "All done")])),
        "opencode2-unrepairable" | "pi-unrepairable" => {
            (Some(unrepairable), Some(&[(0, Text, "All done")]))
        }
        "gap"
        | "oversize"
        | "oversize-baseline"
        | "openai-chat-unordered"
        | "claude-code-gap"
        | "claude-code-unrepairable"
        | "opencode2-gap"
        | "pi-gap" => (None, None),
        _ => panic!("no assembly expectation for {case}"),
    };

    assert_eq!(
        transcript.finished.len(),
        usize::from(finished.is_some()),
        "{case}"
    );
    assert_eq!(transcript.live.is_some(), live.is_some(), "{case}");
    for (reply, expected) in transcript
        .finished
        .iter()
        .chain(&transcript.live)
        .zip(finished.into_iter().chain(live))
    {
        let expected: Vec<_> = expected
            .iter()
            .map(|(order, kind, words)| (*order, kind.clone(), (*words).to_owned()))
            .collect();
        assert_eq!(blocks(reply), expected, "{case}");
    }
    assert!(transcript.pending.is_empty(), "{case}");

    let calls: Vec<_> = transcript
        .finished
        .iter()
        .chain(&transcript.live)
        .flat_map(Live::calls)
        .collect();
    let expected_call = match case {
        "pi" | "claude-code" => Some(("call_ordered", Some(2), Phase::Running)),
        "opencode2" => Some(("call_ordered", Some(2), Phase::Answered)),
        "opencode2-unrepairable" => Some(("call_unrepairable", Some(2), Phase::Answered)),
        "pi-unrepairable" => Some(("call_unrepairable", None, Phase::Answered)),
        "replayed-call-before-its-block" | "say-before-streaming-call" | "say-sent-whole" => {
            Some((
                "c1",
                Some(if case == "replayed-call-before-its-block" {
                    0
                } else {
                    1
                }),
                Phase::Running,
            ))
        }
        _ => None,
    };
    if let Some((id, order, phase)) = expected_call {
        assert_eq!(calls.len(), 1, "{case}");
        assert_eq!(
            (calls[0].call_id.as_str(), calls[0].order, &calls[0].phase),
            (id, order, &phase),
            "{case}"
        );
    }
    if case == "say-announced-as-call" {
        assert!(transcript.live.as_ref().unwrap().blocks[0].withdrawn);
    }
}

#[test]
fn claude_code_unrepairable_call_has_order_only_in_v7() {
    let case = "claude-code-unrepairable";
    let v7 = (2..=4)
        .map(|n| v7_sample(&format!("{case}-0{n}-watch-notice.json")))
        .collect::<Vec<_>>();
    let v6 = notices(case);
    let page_name = format!("{case}-page.json");
    for (bodies, stored, order) in [
        (v6, super::live_tests::sample(&page_name), None),
        (v7, v7_sample(&page_name), Some(2)),
    ] {
        for (i, seq) in [(1, 6), (2, 9)] {
            let Display::Frames(batch) = display(&bodies[i]).unwrap() else {
                panic!("a numbered batch")
            };
            let calls: Vec<_> = batch
                .frames
                .iter()
                .filter_map(|one| match &one.frame {
                    Frame::Tool(call) => Some((one.seq, call)),
                    _ => None,
                })
                .collect();
            assert_eq!(calls.len(), 1, "{order:?} at {seq}");
            let (at, call) = calls[0];
            assert_eq!(
                (at, call.order, &call.phase),
                (Some(seq), order, &Phase::Running)
            );
            assert_eq!(call.message_id, "msg_conformance_7");
            assert_eq!(call.call_id, "call_unrepairable");
            assert_eq!(
                call.call_key.as_deref(),
                Some("msg_conformance_7/call_unrepairable")
            );
            if seq == 9 {
                assert_eq!(
                    (batch.frames[0].seq, &batch.frames[0].frame),
                    (Some(8), &Frame::Gap)
                );
            }
        }

        let mut transcript = Transcript::default();
        assert!(!watch(&mut transcript, &bodies[..2]));
        let live = &transcript.finished[0];
        let calls: Vec<_> = live.calls().collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            (live.message_id.as_str(), live.blocks[2].order),
            ("msg_conformance_7", 2)
        );
        assert_eq!(
            (calls[0].call_id.as_str(), calls[0].order),
            ("call_unrepairable", order)
        );

        let saved = page(&stored).unwrap();
        assert!(saved.unreadable.is_empty());
        let reply = saved
            .messages
            .iter()
            .find(|m| m.message_id == "msg_conformance_7")
            .unwrap();
        assert_eq!(reply.parts.len(), 2);
        assert_eq!((reply.order_of(0), reply.order_of(1)), (None, None));
        assert_eq!(reply.parts[0], Part::Text("Mislabelled reply".into()));
        assert!(
            matches!(&reply.parts[1], Part::Tool { call_id: Some(id), call_key: Some(key), finished_at_ms: Some(_), .. }
            if id.as_ref() == "call_unrepairable" && key == "msg_conformance_7/call_unrepairable")
        );
        let pieces = live.pieces(Some(reply), None, true);
        assert_eq!(super::live_tests::shape(&pieces), ["stored 0", "stored 1"]);
        assert!(pieces.landed);
        let last = saved.messages.last().unwrap();
        assert_eq!(last.message_id, "msg_conformance_8");
        assert_eq!(last.order_of(0), Some(0));
        assert_eq!(last.parts, [Part::Text("All done".into())]);
    }
}
