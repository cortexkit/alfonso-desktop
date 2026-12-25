//! A reply Pi streams under the id it mints for it, joined to the message
//! it stores: Chat Views' `pi` recording and its stored page replayed through
//! the watch and the live assembly in both orders of arrival, and cases
//! built from frames and pages shaped like them.

use super::through::{Reading, apply_claimed};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::live_tests::{
    announce, blocks, call_block, frames, notices, replay, sample, shape, text, tool, watch, wire,
};
use super::*;

/// The id Pi streamed the recorded reply under, and the one it stored it as.
const LIVE: &str = "live-8dd796eb-35e0-42da-93ec-ea6a17adfe6d";
const STORED: &str = "bdac2b21";

/// The ids of the replies the live assembly holds, the one being written
/// first.
fn held_ids(transcript: &Transcript) -> Vec<&str> {
    transcript
        .live
        .iter()
        .chain(&transcript.finished)
        .map(|live| live.message_id.as_str())
        .collect()
}

/// That the transcript shows each reply once: no reply held twice, and no
/// reply still under its live id once its stored message is held.
fn shown_once(transcript: &Transcript, at: &str) {
    let ids = held_ids(transcript);
    let mut distinct = ids.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), ids.len(), "{at}: {ids:?}");
    let stored = transcript.messages.iter().any(|m| m.message_id == STORED);
    assert!(
        !(stored && ids.contains(&LIVE)),
        "{at}: shown under both ids: {ids:?}"
    );
}

/// A case's notices with each frame in a notice of its own, so the
/// transcript can be looked at after every frame.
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

/// `notices` applied one at a time through one watch, `check`ed after each.
fn watch_each(transcript: &mut Transcript, notices: &[Vec<u8>], check: impl Fn(&Transcript, &str)) {
    let mut seq = WatchSeq::default();
    for (n, body) in notices.iter().enumerate() {
        let Admitted { notice, recover } = seq.admit(display(body).unwrap());
        assert!(!recover, "notice {n} started the watch over");
        if let Some(notice) = notice {
            transcript.apply(Update::Display(notice));
        }
        check(transcript, &format!("after notice {n}"));
    }
}

fn pi_page() -> Page {
    page(&sample("pi-page.json")).unwrap()
}

/// The recorded Pi page with its call swapped for another call at the same
/// place, so a test can show that the live call's progress never lands on
/// a stored call that isn't its own.
fn pi_page_with_another_call() -> Page {
    let mut body: Value = serde_json::from_slice(&sample("pi-page.json")).unwrap();
    let call = &mut body["result"]["messages"][1]["parts"][2];
    assert_eq!(call["callId"], "call_ordered");
    call["callId"] = json!("toolu_other");
    call["callKey"] = json!("cf-block_order_storage-tool/bdac2b21/toolu_other");
    page(body.to_string().as_bytes()).unwrap()
}

/// What the recorded Pi stream shows once renamed: an empty passage, the
/// reply's words and its call, all under the stored id.
fn assert_renamed_pi_reply(transcript: &Transcript) {
    assert_eq!(held_ids(transcript), [STORED]);
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        blocks(live),
        [
            (0, BlockKind::Text, String::new()),
            (1, BlockKind::Text, "Ordered reply".to_string()),
            (2, BlockKind::Tool, String::new()),
        ]
    );
    let call = live.blocks[2]
        .call
        .as_ref()
        .expect("the call's frame after the rename reached its block");
    assert_eq!(
        (
            call.call_id.as_str(),
            call.call_key.as_deref(),
            call.message_id.as_str(),
            &call.phase
        ),
        (
            "call_ordered",
            Some("cf-block_order_storage-tool/bdac2b21/call_ordered"),
            STORED,
            &Phase::Running
        )
    );
    assert!(transcript.pending.is_empty(), "{:?}", transcript.pending);
}

/// Pi's recorded reply streams under its live id until the `rekey` frame
/// names the stored id: from then on it is the stored message's reply,
/// and the call frame that names the stored id reaches the call's block
/// under the id the model gave the call and the key its runner gave it.
#[test]
fn the_pi_reply_takes_its_stored_id_at_its_rename() {
    let transcript = replay("pi");
    assert_renamed_pi_reply(&transcript);
}

/// The recorded stream and Pi's ordered page holding the stored row join
/// whichever arrives first, and whenever the page arrives in the stream,
/// with the reply shown once after every frame: never under both ids, and
/// never twice under the stored one. The recorded page holds the live
/// call, still running, so the live call's progress shows on its stored
/// part; a page holding another call at that place never takes the live
/// call's progress.
#[test]
fn the_pi_stored_page_joins_its_live_reply_in_either_order() {
    let stored = pi_page();
    assert_eq!(
        stored.live_ids,
        [LiveId {
            live_id: LIVE.into(),
            message_id: STORED.into(),
        }]
    );
    let stream = frame_by_frame("pi");
    assert_eq!(stream.len(), 7);
    let check = |transcript: &Transcript, at: &str| shown_once(transcript, at);

    // The stream first, then the page.
    let mut transcript = Transcript::default();
    watch_each(&mut transcript, &stream, check);
    transcript.apply(Update::Page(stored.clone()));
    shown_once(&transcript, "after the page");
    assert_renamed_pi_reply(&transcript);
    let live = transcript.live.as_ref().unwrap();
    let copy = live
        .stored_copy(&transcript.messages)
        .expect("its stored copy");
    let call_part = &copy.parts[2];
    assert_eq!(
        live.calls()
            .filter(|call| call.stored_as(call_part))
            .count(),
        1,
        "the live call is the page's call"
    );
    assert_eq!(
        shape(&live.pieces(Some(copy), None, true)),
        ["stored 0", "stored 1", "stored 2 Running"]
    );
    // The same stream with a page whose call at that place is another.
    let mut transcript = Transcript::default();
    watch_each(&mut transcript, &stream, check);
    transcript.apply(Update::Page(pi_page_with_another_call()));
    shown_once(&transcript, "after the page with another call");
    assert_renamed_pi_reply(&transcript);
    let live = transcript.live.as_ref().unwrap();
    let copy = live
        .stored_copy(&transcript.messages)
        .expect("its stored copy");
    let call_part = &copy.parts[2];
    assert!(live.calls().all(|call| !call.stored_as(call_part)));
    assert_eq!(
        shape(&live.pieces(Some(copy), None, true)),
        ["stored 0", "stored 1", "stored 2"],
        "another call took the live call's progress"
    );

    // The page first, then the stream's frames, which still name the live
    // id: a stored step replayed before its live frames.
    let mut transcript = Transcript::default();
    transcript.apply(Update::Page(stored.clone()));
    watch_each(&mut transcript, &stream, |transcript, at| {
        check(transcript, at);
        assert!(!held_ids(transcript).contains(&LIVE), "{at}");
    });
    assert_renamed_pi_reply(&transcript);

    // The page arriving between the stream's frames, before its rename.
    let mut transcript = Transcript::default();
    watch_each(&mut transcript, &stream[..5], check);
    assert_eq!(held_ids(&transcript), [LIVE]);
    transcript.apply(Update::Page(stored));
    shown_once(&transcript, "after the page");
    assert_eq!(held_ids(&transcript), [STORED]);
    let mut seq = WatchSeq::default();
    for body in &stream[..5] {
        seq.admit(display(body).unwrap());
    }
    for body in &stream[5..] {
        let Admitted { notice, recover } = seq.admit(display(body).unwrap());
        assert!(!recover);
        transcript.apply(Update::Display(notice.unwrap()));
        shown_once(&transcript, "after the rest of the stream");
    }
    assert_renamed_pi_reply(&transcript);
}

/// The Pi reply with a stored row that holds what it streamed: once both
/// have arrived, in either order, the stored copy stands for the whole
/// reply, and the stream replayed by a reopened watch shows its words once.
/// The recorded page was read while the call still ran; here its call has
/// ended, as the next page read after the call returns holds it.
#[test]
fn a_pi_reply_matching_its_stored_copy_lands_on_it() {
    let mut body: Value = serde_json::from_slice(&sample("pi-page.json")).unwrap();
    let call = &mut body["result"]["messages"][1]["parts"][2];
    assert_eq!(call["callId"], "call_ordered");
    assert!(call.get("finishedAtMs").is_none());
    call["finishedAtMs"] = json!(1797168318900_u64);
    let matching = page(body.to_string().as_bytes()).unwrap();
    let stream = notices("pi");
    for page_first in [false, true] {
        let mut transcript = Transcript {
            activity: Some(Activity::Busy),
            ..Transcript::default()
        };
        if page_first {
            transcript.apply(Update::Page(matching.clone()));
        }
        assert!(!watch(&mut transcript, &stream));
        if !page_first {
            transcript.apply(Update::Page(matching.clone()));
        }
        shown_once(&transcript, "joined");
        let live = transcript.live.as_ref().unwrap();
        assert_eq!(live.message_id, STORED);
        assert!(
            live.landed(&transcript.messages, true),
            "page first: {page_first}"
        );
        assert!(!watch(&mut transcript, &stream));
        shown_once(&transcript, "replayed");
        let live = transcript.live.as_ref().unwrap();
        assert_eq!(live.blocks[1].text, "Ordered reply");
    }
}

/// Frames still naming the live id after the rename, delayed or replayed,
/// are the stored message's: its words join the passage shown, and a block
/// announced under the old id takes its place in the stored message.
#[test]
fn frames_still_naming_the_live_id_follow_the_rename() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("live-x", 0, "text"),
        text("live-x", 0, "Hel"),
        Frame::Rekey {
            live_id: "live-x".into(),
            message_id: "s1".into(),
        },
        text("live-x", 0, "lo"),
        call_block("live-x", 1, "c1", "bash"),
        tool("s1", Some(1), "c1", "running"),
    ]));
    assert_eq!(held_ids(&transcript), ["s1"]);
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        blocks(live),
        [
            (0, BlockKind::Text, "Hello".to_string()),
            (1, BlockKind::Tool, String::new())
        ]
    );
    assert_eq!(
        live.blocks[1].call.as_ref().map(|call| &call.phase),
        Some(&Phase::Running)
    );
}

/// A frame naming the stored id before the transcript knows the pair waits;
/// once a page names the pair, the reply shown under the live id takes the
/// stored id and the frame reaches its block.
#[test]
fn a_frame_waiting_under_the_stored_id_applies_once_a_page_names_the_pair() {
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("live-x", 0, "text"),
        call_block("live-x", 1, "c1", "bash"),
        tool("s1", Some(1), "c1", "running"),
    ]));
    assert_eq!(held_ids(&transcript), ["live-x"]);
    assert_eq!(transcript.pending.len(), 1);
    let named = json!({"result": {
        "liveIDs": [{"liveID": "live-x", "messageID": "s1"}],
        "messages": [{"messageId": "s1", "ordinal": 1, "role": "assistant", "replyMethod": "text", "parts": [
            {"type": "tool", "order": 1, "tool": "bash", "callId": "c1"}
        ]}]
    }});
    transcript.apply(Update::Page(page(named.to_string().as_bytes()).unwrap()));
    assert_eq!(held_ids(&transcript), ["s1"]);
    assert!(transcript.pending.is_empty());
    let live = transcript.live.as_ref().unwrap();
    assert_eq!(
        live.stored_copy(&transcript.messages).unwrap().reply_method,
        ReplyMethod::Text
    );
    assert_eq!(
        live.blocks[1]
            .call
            .as_ref()
            .map(|call| call.call_id.as_str()),
        Some("c1")
    );
}

/// Nothing names the pair to a reader of the plain feed. A step with a call is
/// told by the call; one without stays as it is, and so does a reply whose own
/// message is stored.
#[test]
fn a_step_is_told_by_its_call_where_nothing_names_the_pair() {
    let running = |id: &str| {
        wire(
            json!([{"kind": "tool", "messageID": id, "order": 0, "callId": "c1",
            "callKey": "run/s1/c1", "tool": "read", "phase": "running"}]),
        )
    };
    let row = |id: &str, key: &str| {
        json!({"messageId": id, "ordinal": 1, "role": "assistant", "parts": [
            {"type": "tool", "tool": "read", "callId": "c1", "callKey": key}
        ]})
    };
    let after = |id: &str, rows: Value| {
        let mut transcript = Transcript::default();
        transcript.apply(frames(vec![call_block(id, 0, "c1", "read")]));
        transcript.apply(frames(running(id)));
        transcript.apply(Update::Turns(stored_rows(rows)));
        held_ids(&transcript)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(after("live-x", json!([row("s1", "run/s1/c1")])), ["s1"]);
    assert_eq!(
        after("live-x", json!([row("s1", "run/s1/another")])),
        ["live-x"]
    );
    assert_eq!(
        after(
            "s0",
            json!([row("s0", "run/s0/c1"), row("s1", "run/s1/c1")])
        ),
        ["s0"]
    );
}

/// A baseline of a reopened watch, taken just before the rename or just
/// after it, leaves one reply under the stored id: a baseline still naming
/// the live id is renamed by the frame after it, or at once when the pair
/// is already known.
#[test]
fn a_baseline_on_either_side_of_the_rename_keeps_one_reply() {
    let baseline = |id: &str| {
        json!({"seq": 1, "ring": "ring-b", "frame": {"kind": "display_gap"}, "blocks": [
            {"messageID": id, "order": 0, "blockKind": "text", "text": "Hi"}
        ]})
        .to_string()
        .into_bytes()
    };
    let rekey = json!({"seq": 2, "ring": "ring-b", "frames": [
        {"seq": 2, "frame": {"kind": "rekey", "liveID": "live-x", "messageID": "s1"}}
    ]})
    .to_string()
    .into_bytes();
    // Just before: the baseline names the live id, the frame after it
    // renames the reply.
    let mut transcript = Transcript::default();
    assert!(!watch(
        &mut transcript,
        &[baseline("live-x"), rekey.clone()]
    ));
    assert_eq!(held_ids(&transcript), ["s1"]);
    // The pair already known from a page, as when the stream lags the
    // stored row: a baseline still naming the live id is the stored reply.
    let mut transcript = Transcript::default();
    let named = json!({"result": {
        "liveIDs": [{"liveID": "live-x", "messageID": "s1"}],
        "messages": [{"messageId": "s1", "ordinal": 1, "role": "assistant",
            "parts": [{"type": "text", "order": 0, "text": "Hi there"}]}]
    }});
    transcript.apply(Update::Page(page(named.to_string().as_bytes()).unwrap()));
    assert!(!watch(&mut transcript, &[baseline("live-x")]));
    assert_eq!(held_ids(&transcript), ["s1"]);
    // Just after: the baseline names the stored id, and a frame of the old
    // id delivered later still lands in it.
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("live-x", 0, "text"),
        Frame::Rekey {
            live_id: "live-x".into(),
            message_id: "s1".into(),
        },
    ]));
    assert!(!watch(&mut transcript, &[baseline("s1")]));
    transcript.apply(frames(vec![text("live-x", 0, " there")]));
    assert_eq!(held_ids(&transcript), ["s1"]);
    assert_eq!(transcript.live.as_ref().unwrap().blocks[0].text, "Hi there");
}

/// A rename is one to one and holds for the session: one that names a
/// live id or a stored id already in another rename, or an id as itself,
/// is left out, and no reply takes an id from it.
#[test]
fn a_rename_that_contradicts_one_known_is_left_out() {
    let rekey = |live: &str, stored: &str| Frame::Rekey {
        live_id: live.into(),
        message_id: stored.into(),
    };
    let mut transcript = Transcript::default();
    transcript.apply(frames(vec![
        announce("live-a", 0, "text"),
        rekey("live-a", "s1"),
    ]));
    transcript.apply(frames(vec![
        rekey("live-a", "s2"),
        announce("live-b", 0, "text"),
        rekey("live-b", "s1"),
        rekey("live-c", "live-c"),
    ]));
    let named = json!({"result": {
        "liveIDs": [{"liveID": "live-b", "messageID": "s2"}, {"liveID": "live-a", "messageID": "s2"}],
        "messages": [{"messageId": "s2", "ordinal": 1, "role": "assistant", "parts": []}]
    }});
    transcript.apply(Update::Page(page(named.to_string().as_bytes()).unwrap()));
    assert_eq!(transcript.aliases.stored("live-a"), Some("s1"));
    assert_eq!(transcript.aliases.stored("live-c"), None);
    // `live-b` took `s2` from the page, since nothing else had it.
    assert_eq!(held_ids(&transcript), ["s2", "s1"]);
}

/// The renames are kept for the follow that learned them, the newest 512,
/// whatever later pages name: a page that names none of them forgets
/// none. A new follow of the session starts with none.
#[test]
fn renames_are_kept_for_the_follow_and_bounded() {
    let mut transcript = Transcript::default();
    for n in 0..=512 {
        transcript.join(&format!("live-{n}"), &format!("s{n}"));
    }
    assert_eq!(transcript.aliases.stored("live-0"), None);
    assert_eq!(transcript.aliases.stored("live-1"), Some("s1"));
    assert_eq!(transcript.aliases.stored("live-512"), Some("s512"));
    let unrelated = json!({"result": {"messages": [
        {"messageId": "other", "ordinal": 9, "role": "assistant", "parts": []}
    ]}});
    transcript.apply(Update::Page(
        page(unrelated.to_string().as_bytes()).unwrap(),
    ));
    assert_eq!(transcript.aliases.stored("live-1"), Some("s1"));
    let key: Key = ("broca".into(), "alfonso:head".into());
    let mut all = Transcripts::default();
    all.hold_for_test(key.clone(), transcript);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (shown, _watching) = tokio::sync::watch::channel(true);
    all.begin_follow(
        &key,
        Reading::new(runtime.spawn(async {}).abort_handle(), shown, None),
    );
    assert_eq!(all.of(&key).unwrap().aliases.stored("live-1"), None);
}

/// A reply's `liveIDs` names only its own rows: an entry for a message it
/// doesn't carry, or one that can't be read, is left out. An answer to a
/// claim sends its renames just before the messages they name.
#[test]
fn a_reply_lists_live_ids_only_for_its_own_rows() {
    let row = json!({"messageId": "s1", "ordinal": 3, "role": "assistant",
        "parts": [{"type": "text", "order": 0, "text": "Hi"}]});
    let listed = json!([
        {"liveID": "live-1", "messageID": "s1"},
        {"liveID": "live-2", "messageID": "not-here"},
        {"liveID": 5, "messageID": "s1"},
        {"liveID": "", "messageID": "s1"}
    ]);
    let only = [LiveId {
        live_id: "live-1".into(),
        message_id: "s1".into(),
    }];
    let read = page(
        json!({"result": {"messages": [row.clone()], "liveIDs": listed.clone()}})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    assert_eq!(read.live_ids, only);
    assert!(
        page(
            json!({"result": {"messages": [row.clone()]}})
                .to_string()
                .as_bytes()
        )
        .unwrap()
        .live_ids
        .is_empty()
    );
    let held_rows = stored_rows(json!([{"messageId": "s0", "ordinal": 2, "role": "user",
        "parts": [{"type": "text", "text": "Go"}]}]));
    let held = Held::of(&held_rows, Some("v")).unwrap();
    for answer in [
        json!({"claim": "matched", "vouchedFromMessageId": "s0", "newTurns": [row.clone()],
            "liveIDs": listed.clone()}),
        json!({"claim": "diverged", "resync": {"messages": [row.clone()]},
            "liveIDs": listed.clone()}),
    ] {
        let claimed = notice(answer.to_string().as_bytes()).unwrap();
        assert_eq!(claimed.live_ids, only);
        let (tx, mut rx) = mpsc::unbounded_channel();
        apply_claimed(&held, &claimed, &tx).unwrap();
        let mut sent = Vec::new();
        while let Ok(update) = rx.try_recv() {
            sent.push(match update {
                Update::LiveIds(ids) => {
                    assert_eq!(ids, only);
                    "renames"
                }
                Update::Turns(_) | Update::Rewritten(_) => "messages",
                Update::Held(_) => "claim",
                _ => "other",
            });
        }
        assert_eq!(sent, ["renames", "messages", "claim"]);
    }
}

fn stored_rows(rows: Value) -> Vec<Message> {
    super::live_tests::stored(rows)
}

/// The reads and watches that serve the chat's history ask for the
/// ordered reply, as Chat Views' recorded ordered page did; a read of one
/// message by position, for the step log, doesn't.
#[test]
fn reads_of_the_chats_history_ask_for_live_ids() {
    let mut recorded: Value = serde_json::from_slice(&sample("pi-page.request.json")).unwrap();
    assert_eq!(recorded["method"], "session.transcript_page");
    let harness = recorded["params"]["harness"].as_str().unwrap();
    assert_eq!(harness, "pi");
    let mut asked = claim_page_params(harness, "alfonso:head", None, false);
    asked["limit"] = recorded["params"]["limit"].clone();
    recorded["params"]["acceptTurnEnds"] = true.into();
    recorded["params"]["acceptTurnSaid"] = true.into();
    recorded["params"]["acceptRunning"] = true.into();
    assert_eq!(asked, super::as_asked(recorded["params"].clone()));
    let rows = stored_rows(json!([{"messageId": "s0", "ordinal": 2, "role": "user",
        "parts": [{"type": "text", "text": "Go"}]}]));
    let held = Held::of(&rows, Some("v")).unwrap();
    for params in [
        claim_page_params("broca", "alfonso:head", Some(&held), true),
        claim_watch_params("broca", "alfonso:head", &held, true),
        empty_watch_params("broca", "alfonso:head", "v", None, true),
    ] {
        assert_eq!(
            params.get("acceptOrderedFrames").is_some(),
            crate::transcript::ordered_feed(),
            "{params}"
        );
    }
    let key: Key = ("broca".into(), "alfonso:head".into());
    assert!(exact_params(&key, 2).get("acceptOrderedFrames").is_none());
}
