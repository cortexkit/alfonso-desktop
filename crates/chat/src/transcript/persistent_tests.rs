//! Replay Chat Views' pages, details and display watches for timed model work.

use super::super::*;
use crate::decode;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/phone-reader-persistent-reasoning-v1"
    ))
}

#[test]
fn published_bytes() {
    use sha2::{Digest, Sha256};
    let sums = std::fs::read(root().join("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&sums)),
        "24464d1eca32301d6e35656c185ddf26b1bbe375a4cf6f140f022ce6dde0627b"
    );
    let files = std::str::from_utf8(&sums).unwrap();
    assert_eq!(files.lines().count(), 23);
    for line in files.lines() {
        let (expected, path) = line.split_once("  ").unwrap();
        let bytes = std::fs::read(root().join(path)).unwrap();
        assert_eq!(hex::encode(Sha256::digest(bytes)), expected, "{path}");
    }
}

fn sample(name: &str, file: &str) -> Vec<u8> {
    std::fs::read(root().join(format!("{name}-{file}.json"))).unwrap()
}

fn recorded_page(name: &str) -> Page {
    let p = page(&sample(name, "page")).unwrap();
    assert!(p.unreadable.is_empty(), "{:?}", p.unreadable);
    let details: Value = decode(&sample(name, "details")).unwrap();
    let run: LastRun = serde_json::from_value(details["lastRun"].clone()).unwrap();
    assert_eq!(Some(&run), p.last_run.as_ref());
    p
}

fn finished(name: &str, calls: &[(&str, u64)], text: &str) -> Page {
    let p = recorded_page(name);
    assert_eq!(p.messages.len(), 4);
    let mut frames = Vec::new();
    for file in ["02-watch-notice", "03-watch-notice", "04-watch-notice"] {
        match display(&sample(name, file)).unwrap() {
            Display::Baseline(baseline) if baseline.frame == Frame::Gap => {
                assert_eq!(file, "02-watch-notice")
            }
            Display::Frames(batch) => frames.extend(batch.frames.into_iter().map(|one| one.frame)),
            other => panic!("unexpected: {other:?}"),
        }
    }
    assert!(frames.contains(&Frame::End));
    assert!(!frames.contains(&Frame::Other));
    let tools: Vec<_> = frames
        .iter()
        .filter_map(|f| {
            if let Frame::Tool(t) = f {
                Some(t)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(tools.len(), 2 * calls.len());
    let parts = &p.messages[1].parts;
    for (tool, size) in calls {
        let part=parts.iter().find(|part| matches!(part,Part::Tool{tool:t,output_bytes:Some(n),is_error, ..} if t==tool && n==size && *is_error!=Some(true))).unwrap();
        let phases: Vec<_> = tools
            .iter()
            .filter(|t| t.tool == *tool && t.stored_as(part) && !t.is_error)
            .map(|t| t.phase.clone())
            .collect();
        assert_eq!(phases, [Phase::Running, Phase::Answered]);
    }
    assert_eq!(p.messages[3].parts, [Part::Text(text.into())]);
    p
}

#[test]
fn deadline_preserves_the_partial_answer_and_hides_provider_timing_items() {
    let p = finished("api_deadline", &[("work", 6)], "Partial findings so far");
    let run = p.last_run.unwrap();
    assert_eq!(run.state, "error");
    let error = run.error.as_ref().unwrap();
    assert_eq!(error.class, "permanent");
    assert_eq!(error.provider_code.as_deref(), Some("reasoning_deadline"));
    assert_eq!(
        run.ending(0, Zone::Local).unwrap().words,
        "The reply stopped: the model reached its time limit."
    );
    assert!(
        p.messages[1]
            .parts
            .iter()
            .any(|part| matches!(part, Part::Tool{part_key:Some(k),..} if k=="3"))
    );
    assert_eq!(
        p.messages[1].parts.len(),
        1,
        "no provider timing data in the chat"
    );
}

#[test]
fn both_clocks_have_results_in_the_finished_reply() {
    let p = finished(
        "chatgpt",
        &[("clock.curr_time", 30), ("clock.sleep", 42)],
        "Measured; the work took under a second.",
    );
    assert_eq!(p.last_run.unwrap().state, "completed");
    assert_eq!(p.messages[1].parts.len(), 2);
}

#[test]
fn clock_order() {
    let p = page(&sample("chatgpt", "page")).unwrap();
    let stored: Vec<_> = p.messages[1]
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Tool { tool, .. } => Some(tool.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(stored, ["clock.curr_time", "clock.sleep"]);
    let mut started = vec![];
    for file in ["03-watch-notice", "04-watch-notice"] {
        let Display::Frames(batch) = display(&sample("chatgpt", file)).unwrap() else {
            panic!("expected display frames");
        };
        for frame in batch.frames.into_iter().map(|one| one.frame) {
            if let Frame::Tool(call) = frame
                && call.phase == Phase::Running
            {
                started.push(call.tool);
            }
        }
    }
    assert_eq!(
        started, stored,
        "clock call starts must match the order on the saved page"
    );
}

#[test]
fn attaching_during_sleep_keeps_one_running_call_across_the_gap() {
    let name = "chatgpt_sleeping";
    let page = recorded_page(name);
    let run = page.last_run.as_ref().unwrap();
    assert_eq!(run.state, "active");
    assert!(run.awaits.is_none() && run.reason.is_none() && run.error.is_none());
    assert!(run.ending(0, Zone::Local).is_none());
    assert_eq!(page.messages.len(), 2);
    let parts = &page.messages[1].parts;
    assert_eq!(parts.len(), 2);
    assert!(matches!(&parts[1], Part::Tool {tool,output_bytes:None,..} if tool=="clock.sleep"));
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(page.clone()));
    transcript.apply(Update::Display(
        display(&sample(name, "02-watch-notice")).unwrap(),
    ));
    let Display::Frames(batch) = display(&sample(name, "03-watch-notice")).unwrap() else {
        panic!("expected a batch");
    };
    let frames: Vec<Frame> = batch.frames.iter().map(|one| one.frame.clone()).collect();
    assert!(
        matches!(&frames[..], [Frame::Tool(_),Frame::Tool(_),Frame::Tool(before),Frame::Gap,Frame::Tool(after)] if before.call_id == after.call_id && before.phase==Phase::Running && after.phase==Phase::Running)
    );
    transcript.apply(Update::Display(Display::Frames(batch)));
    // This runner doesn't order its replies, so its call frames only bring
    // the stored calls up to date: past the gap, the sleep still runs on
    // its stored part, and nothing else shows from the stream.
    assert!(transcript.live.is_none());
    let kept = &transcript.finished[0];
    assert_eq!(kept.message_id, page.messages[1].message_id);
    let progress: Vec<_> = kept
        .progress
        .iter()
        .map(|call| (call.tool.as_str(), call.phase.clone()))
        .collect();
    assert_eq!(progress, [("clock.sleep", Phase::Running)]);
    assert!(kept.progress[0].stored_as(&parts[1]));
    let pieces = kept.pieces(Some(&page.messages[1]), None, true);
    assert!(matches!(
        &pieces.list[..],
        [
            Piece::Stored { progress: None, .. },
            Piece::Stored { progress: Some(call), .. }
        ] if call.tool == "clock.sleep"
    ));
}
