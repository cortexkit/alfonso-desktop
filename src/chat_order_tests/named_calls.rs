//! Antigravity's chat once its runner names its calls: Chat Views'
//! `phone-reader-antigravity-v3`, a live watch while two `echo` calls run
//! (the first answered, the second failed) and the page stored after both
//! turns. Each is replayed through the transcript, the live feed and the
//! chat's fold at every level, live first and page first.
use super::{Reading, Update, Value, one_by_one, page};
use crate::chat::items::{Call, Entry, Item, Trailing};
use crate::chat::levels::Level;
use alfonso_core::panes::call_dialog;
use alfonso_core::wire::residence::Activity;
use alfonso_core::wire::transcript::{LiveCall, Message, Part, Phase};

fn sample(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/fixtures/phone-reader-antigravity-v3/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The two recorded calls: the message each is in, the id the model gave
/// it, and how it ended in the call dialog's words.
const CALLS: [(&str, &str, &str); 2] = [
    ("step-1", "e36ebbdc-136c-4752-b62e-2fde3cd5fce2", "Done"),
    ("step-5", "8ff9ba8c-03bf-4a02-b05c-0f82b24df7c5", "Failed"),
];
const PIN: &str = "tp1:echo:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:1";

const PROMPT: &str = "arrival ANTIGRAVITY_READER_SAMPLE: Please echo the sample text.";
const WORDS: &str = "words I will echo the sample text.";
const ANSWER: &str = "words The echo is complete.";
/// Every row of the stored page, before the chat's fold: each turn once.
const STORED: [&str; 8] = [PROMPT, WORDS, "call", ANSWER, PROMPT, WORDS, "call", ANSWER];

/// The stored copy of the call at `which` of [`CALLS`], from the page.
fn stored_call(messages: &[Message], which: usize) -> &Part {
    let (message, call_id, _) = CALLS[which];
    messages
        .iter()
        .find(|m| m.message_id == message)
        .and_then(|m| {
            m.parts.iter().find(|part| {
                matches!(part, Part::Tool { call_id: Some(id), .. } if id.as_ref() == call_id)
            })
        })
        .unwrap_or_else(|| panic!("{message} holds no call {call_id}"))
}

/// The page's key, start, finish, failure and output size of a stored call.
fn facts(part: &Part) -> (&str, u64, u64, bool, u64) {
    let Part::Tool {
        call_key: Some(key),
        started_at_ms: Some(started),
        finished_at_ms: Some(finished),
        is_error,
        output_bytes: Some(bytes),
        ..
    } = part
    else {
        panic!("a stored call without its key, times or size: {part:?}")
    };
    (key, *started, *finished, *is_error == Some(true), *bytes)
}

/// The calls the live feed holds, the one being written and the ones it
/// moved on from, by their call's key.
fn live_calls(r: &Reading) -> Vec<LiveCall> {
    let chat = r.app.data.transcripts.of(&r.key).unwrap();
    let mut calls: Vec<LiveCall> = chat
        .live
        .iter()
        .chain(&chat.finished)
        .flat_map(|live| live.calls().cloned())
        .collect();
    calls.sort_by(|a, b| a.call_key.cmp(&b.call_key));
    calls
}

/// The call rows the chat holds, before its fold leaves any out.
fn item_calls(r: &Reading) -> Vec<&Call> {
    r.app.chats[&r.agent]
        .projected()
        .0
        .iter()
        .filter_map(|item| match item {
            Item::Work { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .filter_map(|entry| match entry {
            Entry::Call(call) => Some(call),
            _ => None,
        })
        .collect()
}

/// A v4 page uses the plan name too. Both the successful and the failed
/// call must retain their title, row identity and tool version through the
/// handoff, even when the page beats the live frames to the window.
#[test]
fn the_plan_name_survives_either_arrival_order() {
    let read = |file: &str| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures/phone-reader-antigravity-v4")
                .join(file),
        )
        .unwrap()
    };
    let stored = page(&read("page.json")).unwrap();
    assert!(stored.unreadable.is_empty());
    let notices = [
        read("live-02-watch-notice.json"),
        read("live-03-watch-notice.json"),
    ];
    let expected = [
        ("step-1", "e968f8a5-f2cc-403e-8347-7229c8aa359e", false),
        ("step-5", "250dcbee-3c8a-4a39-a37b-19e17d4df9eb", true),
    ];
    let check = |r: &Reading| {
        let rows = item_calls(r);
        assert_eq!(rows.len(), expected.len());
        for (row, (step, id, failed)) in rows.into_iter().zip(expected) {
            assert_eq!(crate::chat::call_row::parse(&row.id), Some((step, id)));
            assert_eq!(row.title, "echo");
            let pinned = row.pinned.as_ref().unwrap();
            assert_eq!(pinned.tool, "echo");
            assert_eq!(pinned.pin, PIN);
            assert_eq!(pinned.key, format!("{step}/{id}"));
            assert_eq!(row.failed, failed);
        }
    };
    for level in Level::ALL {
        for page_first in [false, true] {
            let mut r = Reading::on("antigravity");
            r.app.set_chat_level(crate::state::FIRST, 2, Some(level));
            for from_page in [page_first, !page_first] {
                if from_page {
                    r.update(Update::Page(stored.clone()));
                    r.rest();
                } else {
                    r.watch(&notices);
                }
                check(&r);
            }
            assert_eq!(r.drawn(), drawn_stored(level));
        }
    }
}

/// How a call's row names its tool, and whether it names the call's key
/// and tool version, by which its tool card is found.
#[derive(Clone, Copy)]
enum Named {
    /// From the stored page: the tool's full name, with key and version.
    Stored,
    /// From the live feed's frames, which name the version too but give
    /// the tool only its short name.
    Live,
    /// From live frames without a version: a host that doesn't name its
    /// calls. Its row says the short name and finds no tool card.
    LiveUnpinned,
}

/// That `row` is the call at `which` of [`CALLS`], with the page's times,
/// running or ended as `ended` says, and named as `named` says.
fn row_is(row: &Call, which: usize, ended: bool, named: Named, page: &[Message], stage: &str) {
    let (message, call_id, _) = CALLS[which];
    let (key, started, finished, failed, _) = facts(stored_call(page, which));
    assert_eq!(
        crate::chat::call_row::parse(&row.id),
        Some((message, call_id)),
        "{stage}"
    );
    assert_eq!(row.at, started as i64, "{stage} {key}");
    if ended {
        assert_eq!(row.end, finished as i64, "{stage} {key}");
        assert_eq!(row.failed, failed, "{stage} {key}");
        let trailing = if failed {
            r#"Some(Text(Note { text: "Failed", tone: Danger }))"#
        } else {
            "None"
        };
        assert_eq!(format!("{:?}", row.trailing), trailing, "{stage} {key}");
        assert_eq!(
            row.took,
            format!("{} ms", finished - started),
            "{stage} {key}"
        );
    } else {
        assert_eq!(row.end, 0, "{stage} {key}");
        assert!(!row.failed, "{stage} {key}");
        assert_eq!(
            row.trailing,
            Some(Trailing::Running { elapsed: None }),
            "{stage} {key}"
        );
    }
    let pinned = row.pinned.as_ref().map(|pinned| {
        (
            pinned.tool.as_str(),
            pinned.key.as_str(),
            pinned.pin.as_str(),
        )
    });
    let (tool, pin) = match named {
        Named::Stored => ("mcp_thalamus_echo", Some(PIN)),
        Named::Live => ("echo", Some(PIN)),
        Named::LiveUnpinned => ("echo", None),
    };
    assert_eq!(row.title, tool, "{stage} {key}");
    assert_eq!(pinned, pin.map(|pin| (tool, key, pin)), "{stage} {key}");
}

/// That the live feed holds the calls of [`CALLS`] up to `held`, each with
/// the page's key, start and, once answered, its finish, failure and size.
fn live_matches_page(r: &Reading, held: usize, answered: usize, page: &[Message], stage: &str) {
    let calls = live_calls(r);
    assert_eq!(calls.len(), held, "{stage}: {calls:?}");
    for (which, live) in calls.iter().enumerate() {
        let (message, call_id, _) = CALLS[which];
        let (key, started, finished, failed, bytes) = facts(stored_call(page, which));
        assert_eq!(live.message_id, message, "{stage}");
        assert_eq!(live.call_id, call_id, "{stage}");
        assert_eq!(live.call_key.as_deref(), Some(key), "{stage}");
        assert_eq!(live.schema_pin.as_deref(), Some(PIN), "{stage} {key}");
        assert_eq!(live.started_at_ms, Some(started), "{stage} {key}");
        if which < answered {
            assert_eq!(live.phase, Phase::Answered, "{stage} {key}");
            assert_eq!(live.finished_at_ms, Some(finished), "{stage} {key}");
            assert_eq!(live.is_error, failed, "{stage} {key}");
            assert_eq!(live.output_bytes, Some(bytes), "{stage} {key}");
        } else {
            assert_eq!(live.phase, Phase::Running, "{stage} {key}");
            assert_eq!(live.finished_at_ms, None, "{stage} {key}");
            assert!(!live.is_error, "{stage} {key}");
        }
    }
}

/// What the pane draws once the page is held, at each level, while the
/// session still runs. Conversation shows nothing: the replies' words wait
/// for the turn's end, which Antigravity doesn't report, and the prompts are
/// a module's notices.
fn drawn_stored(level: Level) -> Vec<&'static str> {
    match level {
        Level::Conversation => vec![],
        Level::Activity => vec!["stretch", PROMPT, "call", PROMPT, "call"],
        Level::Work => [&["stretch"][..], &STORED[..]].concat(),
        Level::Everything => STORED.to_vec(),
    }
}

/// That the chat holds the two stored calls once each, as rows of the page
/// that open the call dialog on the stored call: done or failed by the
/// call's finish time and error, with its size.
fn stored_once(r: &Reading, page: &[Message], stage: &str) {
    assert_eq!(r.shows(), STORED, "{stage}");
    let rows = item_calls(r);
    assert_eq!(rows.len(), 2, "{stage}");
    for (which, row) in rows.into_iter().enumerate() {
        row_is(row, which, true, Named::Stored, page, stage);
        let (_, _, outcome) = CALLS[which];
        let part = stored_call(page, which);
        let ended = call_dialog::outcome(part).unwrap();
        assert_eq!(ended.label, outcome, "{stage}");
        assert!(!ended.running, "{stage}");
        let (_, _, _, _, bytes) = facts(part);
        let (message, _, _) = CALLS[which];
        let at = page
            .iter()
            .find(|m| m.message_id == message)
            .unwrap()
            .parts
            .iter()
            .position(|held| held == part)
            .unwrap();
        let id = call_dialog::CallId {
            message: message.into(),
            part: at,
        };
        let raw = call_dialog::raw(&id, part, None).unwrap();
        assert_eq!(raw.output.size(), format!("{bytes} B"), "{stage}");
    }
    // The step log lists the stored steps alone, each once: the live feed's
    // copies of the calls add none, and the empty tool rows are left out.
    let chat = r.app.data.transcripts.of(&r.key).unwrap();
    let steps: Vec<_> = alfonso_core::step_log::steps_of(&chat.messages)
        .map(|(_, m)| m.message_id.as_str())
        .collect();
    assert_eq!(
        steps,
        ["step-0", "step-1", "step-3", "step-4", "step-5", "step-7"],
        "{stage}"
    );
}

/// The drawn call rows, which are the held ones wherever the level draws
/// calls at all.
fn drawn_are_held(r: &Reading, stage: &str) {
    let drawn: Vec<&Call> = super::drawn_calls(r);
    let held = item_calls(r);
    let calls = r
        .drawn()
        .iter()
        .filter(|row| row.starts_with("call"))
        .count();
    assert_eq!(drawn.len(), calls, "{stage}");
    if !drawn.is_empty() {
        assert_eq!(drawn, held, "{stage}");
    }
}

/// Each call shows running, then done or failed, from the live feed's
/// frames alone, with the start and finish times the page later stores and
/// the key and tool version that find the call's tool card while it runs.
/// The page then takes each row over by the call's key, in the same row
/// and under the tool's full name, so no call or turn shows twice. Read
/// page first, the frames change nothing.
#[test]
fn each_named_call_ends_live_and_hands_over_to_its_stored_row_at_every_level() {
    let request: Value =
        serde_json::from_slice(&sample("live-01-session.display_watch.request.json")).unwrap();
    assert_eq!(request["method"], "session.display_watch");
    assert_eq!(request["params"]["harness"], "antigravity");
    assert_eq!(request["params"]["acceptToolFrames"], true);
    let stored = page(&sample("page.json")).unwrap();
    let messages = stored.messages.clone();
    let frames = one_by_one(&sample("live-03-watch-notice.json"));
    assert_eq!(frames.len(), 4);
    // After each frame: how many calls the feed holds, how many of them
    // are answered, and what the chat draws of them.
    let live: [(usize, usize, &[&str]); 4] = [
        (1, 0, &["call running"]),
        (1, 1, &["call"]),
        (2, 1, &["call", "call running"]),
        (2, 2, &["call", "call"]),
    ];
    for level in Level::ALL {
        let mut r = Reading::on("antigravity");
        r.app.set_chat_level(crate::state::FIRST, 2, Some(level));
        r.watch(&[sample("live-02-watch-notice.json")]);
        for (n, (frame, (held, answered, rows))) in frames.iter().zip(live).enumerate() {
            let stage = format!("{level:?} frame {n}");
            r.watch(std::slice::from_ref(frame));
            live_matches_page(&r, held, answered, &messages, &stage);
            let calls = item_calls(&r);
            assert_eq!(calls.len(), held, "{stage}");
            for (which, row) in calls.into_iter().enumerate() {
                row_is(row, which, which < answered, Named::Live, &messages, &stage);
            }
            let drawn = match level {
                Level::Conversation => vec![],
                Level::Activity | Level::Work => [&["stretch"][..], rows].concat(),
                Level::Everything => rows.to_vec(),
            };
            assert_eq!(r.drawn(), drawn, "{stage}");
            drawn_are_held(&r, &stage);
        }
        let live_ids: Vec<String> = item_calls(&r).iter().map(|c| c.id.clone()).collect();

        r.update(Update::Page(stored.clone()));
        r.rest();
        let stage = format!("{level:?} stored");
        stored_once(&r, &messages, &stage);
        let ids: Vec<String> = item_calls(&r).iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids, live_ids, "{stage}: a call changed rows");
        assert_eq!(r.drawn(), drawn_stored(level), "{stage}");
        drawn_are_held(&r, &stage);

        r.update(Update::Activity(Activity::Idle));
        r.rest();
        let stage = format!("{level:?} idle");
        stored_once(&r, &messages, &stage);
        let at_rest = match level {
            Level::Activity => vec!["stretch"],
            other => drawn_stored(other),
        };
        assert_eq!(r.drawn(), at_rest, "{stage}");
        drawn_are_held(&r, &stage);

        let mut first = Reading::on("antigravity");
        first
            .app
            .set_chat_level(crate::state::FIRST, 2, Some(level));
        first.update(Update::Page(stored.clone()));
        first.rest();
        let stage = format!("{level:?} page first");
        stored_once(&first, &messages, &stage);
        assert_eq!(first.drawn(), drawn_stored(level), "{stage}");
        first.watch(&[
            sample("live-02-watch-notice.json"),
            sample("live-03-watch-notice.json"),
        ]);
        let stage = format!("{level:?} page then frames");
        stored_once(&first, &messages, &stage);
        let ids: Vec<String> = item_calls(&first).iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids, live_ids, "{stage}");
        assert_eq!(first.drawn(), drawn_stored(level), "{stage}");
        drawn_are_held(&first, &stage);
    }
}

/// The same frames from a host that doesn't name its calls' tool versions:
/// with no `schemaPin`, each live row keeps its key but finds no tool card.
#[test]
fn a_live_call_without_a_tool_version_stays_unpinned() {
    let mut notice: Value = serde_json::from_slice(&sample("live-03-watch-notice.json")).unwrap();
    for one in notice["frames"].as_array_mut().unwrap() {
        let frame = one["frame"].as_object_mut().unwrap();
        assert!(frame.remove("schemaPin").is_some(), "{frame:?}");
    }
    let messages = page(&sample("page.json")).unwrap().messages;
    let mut r = Reading::on("antigravity");
    r.app
        .set_chat_level(crate::state::FIRST, 2, Some(Level::Everything));
    r.watch(&[sample("live-02-watch-notice.json")]);
    r.watch(&one_by_one(&serde_json::to_vec(&notice).unwrap()));
    let calls = live_calls(&r);
    assert_eq!(calls.len(), 2, "{calls:?}");
    for call in &calls {
        assert_eq!(call.schema_pin, None, "{call:?}");
        assert!(call.call_key.is_some(), "{call:?}");
    }
    let rows = item_calls(&r);
    assert_eq!(rows.len(), 2);
    for (which, row) in rows.into_iter().enumerate() {
        row_is(row, which, true, Named::LiveUnpinned, &messages, "unpinned");
    }
}

/// Other hosts' recordings whose live frames already name a tool version
/// (Chat Views' `phone-reader-ordered-v6`): each call row the frames alone
/// draw names the call's key and version under the frame's tool name, so
/// its tool card is found while the call runs.
#[test]
fn other_hosts_live_calls_with_a_tool_version_find_their_tool_card() {
    let mut joined = 0;
    for case in ["claude-code", "opencode2", "pi"] {
        let mut r = Reading::on(&super::harness_of(case));
        r.watch(&super::notices(case));
        let rows = item_calls(&r);
        let chat = r.app.data.transcripts.of(&r.key).unwrap();
        for call in live_calls(&r) {
            let Some(pin) = call.schema_pin.as_deref() else {
                continue;
            };
            // A reply renamed once stored keeps the row id of the name it
            // was first streamed under.
            let reply = chat.streamed_as(&call.message_id);
            let row = rows
                .iter()
                .find(|row| {
                    crate::chat::call_row::parse(&row.id) == Some((reply, call.call_id.as_str()))
                })
                .unwrap_or_else(|| panic!("{case}: no row for {call:?}"));
            let pinned = row.pinned.as_ref().map(|pinned| {
                (
                    pinned.tool.as_str(),
                    pinned.key.as_str(),
                    pinned.pin.as_str(),
                )
            });
            let key = call
                .call_key
                .as_deref()
                .expect("a pinned frame names its key");
            assert_eq!(pinned, Some((call.tool.as_str(), key, pin)), "{case}");
            joined += 1;
        }
    }
    assert!(joined > 0, "no recorded frame named a tool version");
}
