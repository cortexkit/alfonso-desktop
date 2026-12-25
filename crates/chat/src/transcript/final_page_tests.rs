//! The ordered feed's final stored pages, recorded on OpenCode 2, Pi and
//! Claude Code (Chat Views' `phone-reader-ordered-v6`), replayed through
//! the watch and the live assembly: each reply hands over to its stored
//! row, a stored row with no part orders replaces all of its message's
//! live blocks and finds its call by message and call id, and a gap drops
//! every live block while the stored rows stay.

use serde_json::{Value, json};

use super::live_tests::{
    announce, blocks, frames, notices, replay, sample, shape, text, tool, watch,
};
use super::*;

/// Each host's first block is empty. It still occupies order zero, so the
/// answer and the call that follows must keep positions one and two.
#[test]
fn declared_hosts_keep_the_empty_first_block_and_the_call_after_the_answer() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-ordered-declared-v1");
    for host in ["01-opencode2", "02-pi", "03-claude-code"] {
        let body = std::fs::read(root.join(format!("{host}-page.json"))).unwrap();
        let read = page(&body).unwrap();
        let [message] = read.messages.as_slice() else {
            panic!("expected one reply on {host}")
        };
        assert!(message.rich_ui.is_none(), "{host}");
        assert!(
            matches!(message.parts.as_slice(), [Part::Text(first), Part::Text(answer), Part::Tool {tool,..}] if first.is_empty() && answer == "Ordered reply" && tool == "conformance_echo"),
            "{host}"
        );
        assert_eq!(
            [0, 1, 2].map(|i| message.order_of(i)),
            [Some(0), Some(1), Some(2)],
            "{host}"
        );
    }
}

/// A case's stored page, as a page read hands it to the transcript.
fn page_read(case: &str) -> Page {
    let read = page(&sample(&format!("{case}-page.json"))).unwrap();
    assert!(!read.messages.is_empty(), "{case}: the page holds no rows");
    read
}

/// A case's stored page with the call `call_id` of message `at` not yet
/// ended, as a page read while the call still runs holds it.
fn page_with_running_call(case: &str, at: usize, call_id: &str) -> Page {
    let mut body: Value = serde_json::from_slice(&sample(&format!("{case}-page.json"))).unwrap();
    let parts = body["result"]["messages"][at]["parts"]
        .as_array_mut()
        .unwrap();
    let call = parts
        .iter_mut()
        .find(|part| part["callId"] == call_id)
        .unwrap_or_else(|| panic!("{case}: no call {call_id}"));
    assert!(
        call.as_object_mut()
            .unwrap()
            .remove("finishedAtMs")
            .is_some()
    );
    page(body.to_string().as_bytes()).unwrap()
}

/// A transcript of a session in a turn, so a running call can show so.
fn busy() -> Transcript {
    Transcript {
        activity: Some(Activity::Busy),
        ..Transcript::default()
    }
}

/// A case's notices with each frame in a notice of its own, so a page can
/// be read between any two frames.
fn frame_by_frame(case: &str) -> Vec<Vec<u8>> {
    notices(case)
        .iter()
        .flat_map(|body| {
            let notice: Value = serde_json::from_slice(body).unwrap();
            match notice["frames"].as_array() {
                Some(list) => list
                    .iter()
                    .map(|one| {
                        json!({"seq": one["seq"], "ring": notice["ring"], "frames": [one]})
                            .to_string()
                            .into_bytes()
                    })
                    .collect(),
                None => vec![body.clone()],
            }
        })
        .collect()
}

/// `bodies` read through the one watch `seq` into `transcript`, none of
/// them starting the watch over.
fn feed(seq: &mut WatchSeq, transcript: &mut Transcript, bodies: &[Vec<u8>]) {
    for body in bodies {
        let Admitted { notice, recover } = seq.admit(display(body).unwrap());
        assert!(!recover, "the watch started over");
        if let Some(notice) = notice {
            transcript.apply(Update::Display(notice));
        }
    }
}

/// The reply with id `id` the live assembly holds, being written or left
/// for its stored copy.
fn held<'a>(transcript: &'a Transcript, id: &str) -> Option<&'a Live> {
    transcript
        .live
        .iter()
        .chain(&transcript.finished)
        .find(|live| live.message_id == id)
}

/// The stored row with id `id`.
fn row<'a>(transcript: &'a Transcript, id: &str) -> &'a Message {
    transcript
        .messages
        .iter()
        .find(|message| message.message_id == id)
        .unwrap_or_else(|| panic!("no stored row {id}"))
}

/// Each stored piece's order and its index in the stored parts.
fn placed(pieces: &Pieces) -> Vec<(Option<u64>, usize)> {
    pieces
        .list
        .iter()
        .map(|piece| match piece {
            Piece::Stored { order, at, .. } => (*order, *at),
            Piece::Live { block, .. } => panic!("a live block at {}", block.order),
        })
        .collect()
}

/// Claude Code's recorded reply: an empty passage, its words, and a call
/// whose frames carry order 2, running when the reply is stored. The page
/// takes each place over with the call's progress on its stored part. The
/// rewrite Claude Code stores once the call returns has no part at 0 and
/// keeps orders 1 and 2, so no place moves, and it stands for the reply.
#[test]
fn claude_code_hands_over_to_its_page_and_its_shortened_rewrite() {
    let mut transcript = busy();
    assert!(!watch(&mut transcript, &notices("claude-code")));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(live.message_id, "msg_conformance_4");
    assert_eq!(
        blocks(live),
        [
            (0, BlockKind::Text, String::new()),
            (1, BlockKind::Text, "Ordered reply".to_string()),
            (2, BlockKind::Tool, String::new()),
        ]
    );
    let call = live.blocks[2].call.as_ref().unwrap();
    assert_eq!(
        (call.call_id.as_str(), call.order, &call.phase),
        ("call_ordered", Some(2), &Phase::Running)
    );

    transcript.apply(Update::Page(page_read("claude-code")));
    let live = transcript.live.as_ref().unwrap();
    let copy = live.stored_copy(&transcript.messages).unwrap();
    assert_eq!(copy.placement(), Placement::Ordered);
    let pieces = live.pieces(Some(copy), None, true);
    assert_eq!(shape(&pieces), ["stored 0", "stored 1", "stored 2 Running"]);
    assert!(!pieces.landed, "handed over while the call ran");
    assert_eq!(live.calls().count(), 1);

    transcript.apply(Update::Page(page_read("claude-code-after-rewrite")));
    let live = transcript.live.as_ref().unwrap();
    let copy = live.stored_copy(&transcript.messages).unwrap();
    assert_eq!(copy.placement(), Placement::Ordered);
    assert_eq!(copy.parts.len(), 2);
    let pieces = live.pieces(Some(copy), None, true);
    assert_eq!(
        placed(&pieces),
        [(Some(1), 0), (Some(2), 1)],
        "a place moved in the rewrite"
    );
    assert_eq!(pieces.taken, [0, 1, 2]);
    assert!(pieces.landed);
    assert!(live.landed(&transcript.messages, true));
    assert_eq!(row(&transcript, "msg_conformance_5").parts.len(), 1);
}

/// Claude Code's page read before its frames: the frames replayed after
/// it join the stored row under the same id, the call's progress on the
/// stored call, which is the live call by its id.
#[test]
fn claude_code_page_first_joins_its_frames_once() {
    let mut transcript = busy();
    transcript.apply(Update::Page(page_read("claude-code")));
    assert!(!watch(&mut transcript, &notices("claude-code")));
    let live = held(&transcript, "msg_conformance_4").unwrap();
    assert!(transcript.finished.is_empty());
    let copy = live.stored_copy(&transcript.messages).unwrap();
    assert_eq!(
        shape(&live.pieces(Some(copy), None, true)),
        ["stored 0", "stored 1", "stored 2 Running"]
    );
    assert_eq!(
        live.calls()
            .filter(|call| call.stored_as(&copy.parts[2]))
            .count(),
        1
    );
}

/// OpenCode 2 stores a call and its result in one part, every part with
/// its order: the page takes the first reply over place by place and lets
/// it go, and the next reply's text hands over at its own place.
#[test]
fn opencode2_hands_over_to_its_page_with_every_part_ordered() {
    let mut transcript = busy();
    assert!(!watch(&mut transcript, &notices("opencode2")));
    assert_eq!(
        transcript.finished[0].message_id,
        "msg_26f9e53df00198VKIeAENOzIKu"
    );
    let first = transcript.finished[0].clone();
    let stored = page_read("opencode2");
    let assistants: Vec<_> = stored
        .messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .collect();
    assert_eq!(assistants.len(), 2);
    assert!(
        assistants
            .iter()
            .all(|m| m.placement() == Placement::Ordered)
    );
    let pieces = first.pieces(Some(assistants[0]), None, true);
    assert_eq!(shape(&pieces), ["stored 0", "stored 1", "stored 2"]);
    assert!(pieces.landed);
    transcript.apply(Update::Page(stored));
    assert!(transcript.finished.is_empty(), "the first reply stayed");
    let next = transcript.live.as_ref().unwrap();
    assert_eq!(next.message_id, "msg_26f9e5719001ExwU23f2YkF5yQ");
    let copy = next.stored_copy(&transcript.messages).unwrap();
    let pieces = next.pieces(Some(copy), None, true);
    assert_eq!(placed(&pieces), [(Some(0), 0)]);
    assert!(pieces.landed);
}

/// A reply the runner couldn't order: announced with reasoning at 0, stored
/// as empty text with no order on any part. On each runner the stored row
/// replaces all of the message's live blocks whole, its call found by the
/// message and call id, and the next reply hands over in order.
#[test]
fn an_unrepairable_reply_is_replaced_whole_by_its_stored_row() {
    // Every case is checked before a missing call end fails the test.
    let mut missing_end = Vec::new();
    for (case, reply, next, parts) in [
        (
            "opencode2-unrepairable",
            "msg_26f9e5d0c001LKFxfGGcblYb8B",
            "msg_26f9e5e49001TtE7IofQpMILf4",
            3,
        ),
        ("pi-unrepairable", "3fed4b53", "1f625131", 3),
        (
            "claude-code-unrepairable",
            "msg_conformance_7",
            "msg_conformance_8",
            2,
        ),
    ] {
        let mut transcript = busy();
        assert!(!watch(&mut transcript, &notices(case)), "{case}");
        let before = held(&transcript, reply).cloned();
        if case == "claude-code-unrepairable" {
            // The next reply's live words were lost: the gap dropped both.
            assert!(before.is_none(), "{case}");
            assert!(transcript.live.is_none(), "{case}");
        } else {
            let live = before.as_ref().unwrap_or_else(|| panic!("{case}: {reply}"));
            assert_eq!(
                blocks(live),
                [
                    (0, BlockKind::Reasoning, String::new()),
                    (1, BlockKind::Text, "Mislabelled reply".to_string()),
                    (2, BlockKind::Tool, String::new()),
                ],
                "{case}"
            );
            let phase = live.blocks[2]
                .call
                .as_ref()
                .filter(|call| call.call_id == "call_unrepairable")
                .or_else(|| {
                    live.progress
                        .iter()
                        .find(|call| call.call_id == "call_unrepairable")
                })
                .map(|call| call.phase.clone());
            if phase != Some(Phase::Answered) {
                missing_end.push(format!("{case}: {phase:?}"));
            }
            let next_live = held(&transcript, next).unwrap();
            assert_eq!(
                blocks(next_live),
                [(0, BlockKind::Text, "All done".to_string())],
                "{case}"
            );
        }
        transcript.apply(Update::Page(page_read(case)));
        let copy = row(&transcript, reply);
        assert_eq!(copy.placement(), Placement::Unordered, "{case}");
        assert_eq!(copy.parts.len(), parts, "{case}");
        assert_eq!(row(&transcript, next).placement(), Placement::Ordered);
        if let Some(live) = &before {
            let pieces = live.pieces(Some(copy), None, true);
            let whole: Vec<_> = (0..parts).map(|at| (None, at)).collect();
            assert_eq!(placed(&pieces), whole, "{case}");
            assert!(pieces.landed, "{case}");
            assert_eq!(pieces.taken, [0, 1, 2], "{case}");
        }
        assert!(
            transcript.finished.iter().all(|l| l.message_id != reply),
            "{case}: the reply stayed beside its stored row"
        );
        if let Some(next_live) = held(&transcript, next) {
            let copy = row(&transcript, next);
            let pieces = next_live.pieces(Some(copy), None, true);
            assert_eq!(placed(&pieces), [(Some(0), 0)], "{case}");
            assert!(pieces.landed, "{case}");
        }
        assert!(
            transcript.pending.is_empty(),
            "{case}: {:?}",
            transcript.pending
        );
    }
    assert!(
        missing_end.is_empty(),
        "the call's recorded end did not reach the live call of the same \
         message and call id: {missing_end:?}"
    );
}

/// Pi's call of the reply it couldn't order runs after the reply is
/// stored, with no order. Its frames reach the stored row's call by the
/// message and call id, whether the page arrives before them or after:
/// a frame of the same call id under another message, or of another call
/// in the message, changes nothing.
#[test]
fn an_unordered_stored_call_takes_its_frames_by_message_and_call_id() {
    let case = "pi-unrepairable";
    let stream = frame_by_frame(case);
    assert_eq!(stream.len(), 12);
    let running = page_with_running_call(case, 1, "call_unrepairable");

    // The page, read while the call runs, arrives just after Pi gives the
    // live reply its stored message id.
    let mut transcript = busy();
    let mut seq = WatchSeq::default();
    feed(&mut seq, &mut transcript, &stream[..6]);
    transcript.apply(Update::Page(running.clone()));
    transcript.apply(frames(vec![
        tool("another-message", None, "call_unrepairable", "answered"),
        tool("3fed4b53", None, "call_other", "answered"),
    ]));
    let live = held(&transcript, "3fed4b53").unwrap();
    let copy = row(&transcript, "3fed4b53");
    assert_eq!(
        shape(&live.pieces(Some(copy), None, true)),
        ["stored 0", "stored 1", "stored 2"],
        "another message's or another call's frame reached the call"
    );
    feed(&mut seq, &mut transcript, &stream[6..7]);
    let live = held(&transcript, "3fed4b53").unwrap();
    let copy = row(&transcript, "3fed4b53");
    assert_eq!(
        shape(&live.pieces(Some(copy), None, true)),
        ["stored 0", "stored 1", "stored 2 Running"]
    );
    feed(&mut seq, &mut transcript, &stream[7..]);
    let live = held(&transcript, "3fed4b53").unwrap();
    let copy = row(&transcript, "3fed4b53");
    let pieces = live.pieces(Some(copy), None, true);
    assert_eq!(
        shape(&pieces),
        ["stored 0", "stored 1", "stored 2 Answered"]
    );
    assert!(!pieces.landed, "handed over before the copy ended the call");
    transcript.apply(Update::Page(page_read(case)));
    assert_eq!(
        transcript.live.as_ref().map(|l| l.message_id.as_str()),
        Some("1f625131")
    );
    assert!(
        transcript
            .finished
            .iter()
            .all(|l| l.message_id != "3fed4b53")
    );

    // The call's frames all before the page, read while the call ran.
    let mut transcript = busy();
    assert!(!watch(&mut transcript, &notices(case)));
    transcript.apply(Update::Page(running));
    let live = held(&transcript, "3fed4b53");
    assert!(
        live.is_some(),
        "the call's end, read before the page, was lost: the reply was let go \
         as soon as a page holding its call still running arrived"
    );
    let live = live.unwrap();
    let copy = row(&transcript, "3fed4b53");
    assert_eq!(
        shape(&live.pieces(Some(copy), None, true)),
        ["stored 0", "stored 1", "stored 2 Answered"]
    );
    transcript.apply(Update::Page(page_read(case)));
    assert!(
        transcript
            .finished
            .iter()
            .all(|l| l.message_id != "3fed4b53")
    );
}

/// Claude Code sends the stored reply's call again after the gap. Against
/// a page holding the call ended, it changes nothing; against a page read
/// while the call ran, it shows on the stored call by its id until the
/// page that ends it. Read before any page, it places nothing.
#[test]
fn claude_codes_call_sent_again_after_the_gap_reaches_only_its_stored_call() {
    let case = "claude-code-unrepairable";
    let stored = page_read(case);
    assert_eq!(stored.messages.len(), 4);

    let mut transcript = busy();
    transcript.apply(Update::Page(stored.clone()));
    assert!(!watch(&mut transcript, &notices(case)));
    assert!(
        transcript.live.is_none() && transcript.finished.is_empty(),
        "the ended call showed again"
    );
    assert!(transcript.pending.is_empty(), "{:?}", transcript.pending);
    assert_eq!(transcript.messages.len(), 4, "the gap took a stored row");

    let mut transcript = busy();
    transcript.apply(Update::Page(page_with_running_call(
        case,
        1,
        "call_unrepairable",
    )));
    assert!(!watch(&mut transcript, &notices(case)));
    assert!(transcript.live.is_none());
    let progress = held(&transcript, "msg_conformance_7").unwrap();
    let copy = row(&transcript, "msg_conformance_7");
    assert_eq!(
        shape(&progress.pieces(Some(copy), None, true)),
        ["stored 0", "stored 1 Running"]
    );
    assert_eq!(
        progress
            .progress
            .iter()
            .map(|call| call.call_id.as_str())
            .collect::<Vec<_>>(),
        ["call_unrepairable"]
    );
    transcript.apply(Update::Page(stored.clone()));
    assert!(transcript.finished.is_empty(), "the ended call still ran");

    let mut transcript = busy();
    assert!(!watch(&mut transcript, &notices(case)));
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
    transcript.apply(Update::Page(stored));
    assert!(transcript.live.is_none() && transcript.finished.is_empty());
}

/// A gap that names no message drops every live block and everything
/// waiting for one, and keeps the stored rows: the reply whose live words
/// were lost shows only once stored, and a reply announced afresh from its
/// first place after the gap starts over.
#[test]
fn a_gap_drops_every_live_block_and_keeps_the_stored_rows() {
    for case in ["opencode2-gap", "pi-gap", "claude-code-gap"] {
        let stored = page_read(case);
        let reply = &stored.messages[1];
        assert_eq!(reply.placement(), Placement::Unordered, "{case}");
        assert_eq!(reply.prose().0, "Recovered at storage", "{case}");
        let mut transcript = busy();
        transcript.apply(frames(vec![
            announce("earlier", 0, "text"),
            text("earlier", 0, "Before the gap"),
            tool("unannounced", Some(1), "c1", "running"),
        ]));
        assert!(transcript.live.is_some() && !transcript.pending.is_empty());
        transcript.apply(Update::Page(stored.clone()));
        assert!(!watch(&mut transcript, &notices(case)), "{case}");
        assert!(
            transcript.live.is_none() && transcript.finished.is_empty(),
            "{case}"
        );
        assert!(transcript.pending.is_empty(), "{case}");
        assert_eq!(transcript.messages, stored.messages, "{case}");
    }
    // Claude Code's next reply was announced and then lost to the gap; the
    // same reply announced again from its first place shows afresh and
    // hands over to its stored row.
    let mut transcript = replay("claude-code-unrepairable");
    assert!(transcript.live.is_none());
    transcript.apply(frames(vec![
        announce("msg_conformance_8", 0, "text"),
        text("msg_conformance_8", 0, "All done"),
    ]));
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(blocks(live), [(0, BlockKind::Text, "All done".to_string())]);
    transcript.apply(Update::Page(page_read("claude-code-unrepairable")));
    let live = transcript.live.as_ref().unwrap();
    let copy = live.stored_copy(&transcript.messages).unwrap();
    let pieces = live.pieces(Some(copy), None, true);
    assert_eq!(placed(&pieces), [(Some(0), 0)]);
    assert!(pieces.landed);
}
