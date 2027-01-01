//! Recorded and made-up replies played word by word into a real window,
//! whose rows are then held to the ones of a window that was given the whole
//! chat at once.

use crate::chat::levels::Level;
use serde_json::{Value, json};

use super::chat_replay::Replay;
use super::*;

pub(super) fn block(order: u64, kind: &str) -> Value {
    let mut block = json!({"kind": "block", "messageID": "m8", "order": order,
        "blockKind": kind, "sessionID": "sample"});
    if kind == "tool" {
        block["tool"] = json!("read");
        block["callId"] = json!(format!("c{order}"));
    }
    block
}

pub(super) fn tool(order: u64, ended: bool) -> Value {
    let mut call = json!({"kind": "tool", "messageID": "m8", "order": order, "tool": "read",
        "callId": format!("c{order}"), "sessionID": "sample", "phase": "running",
        "startedAtMs": 990, "input": {"path": format!("file-{order}.rs")}});
    if ended {
        call["phase"] = json!("answered");
        call["finishedAtMs"] = json!(1_200);
        call["outputBytes"] = json!(48);
    }
    call
}

pub(super) fn word(order: u64, text: &str) -> Value {
    let part = if order == 0 { "reasoning" } else { "text" };
    json!({"kind": "display", "messageID": "m8", "order": order, "partType": part,
        "sessionID": "sample", "chunk": text})
}

/// A reply as its stream sends it, a frame at a time: thinking, two calls
/// that run side by side, words, another call, and the answer.
fn written() -> Vec<Value> {
    let words = |order: u64, text: &str| -> Vec<Value> {
        text.split_inclusive(' ')
            .map(|one| word(order, one))
            .collect()
    };
    let mut frames = vec![block(0, "reasoning")];
    frames.extend(words(0, "The machine may still be asleep."));
    frames.extend([block(1, "tool"), block(2, "tool")]);
    frames.extend([tool(1, false), tool(2, false), tool(2, true), tool(1, true)]);
    frames.push(block(3, "text"));
    frames.extend(words(3, "Both files are there. One more to read."));
    frames.extend([block(4, "tool"), tool(4, false), tool(4, true)]);
    frames.push(block(5, "text"));
    frames.extend(words(5, "Yes. It is **ready**, and the build passes."));
    frames
}

pub(super) fn page() -> Vec<u8> {
    json!({"result": {"messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user",
         "parts": [{"type": "text", "text": "Look at both files."}]},
        {"messageId": "m2", "ordinal": 2, "role": "assistant", "parts": [
            {"type": "reasoning", "text": "Two files."},
            {"type": "tool", "tool": "read", "callId": "a", "status": "completed",
             "input": {"path": "a.rs"}, "startedAtMs": 10, "finishedAtMs": 20},
            {"type": "tool", "tool": "read", "callId": "b", "status": "completed",
             "input": {"path": "b.rs"}, "startedAtMs": 10, "finishedAtMs": 30},
            {"type": "text", "text": "I read both."}]},
        {"messageId": "m7", "ordinal": 3, "role": "user",
         "parts": [{"type": "text", "text": "Is the test machine ready?"}]}
    ], "activity": "busy", "version": "v1"}})
    .to_string()
    .into_bytes()
}

pub(super) fn replay(level: Level) -> Replay {
    let mut replay = Replay::new("broca", "broca", "sample", &page());
    let agent = replay.rt.state.model.agents[0].id.clone();
    replay.rt.update(|s, _| {
        s.chat_pick(s.windows.first_id(), &agent, level);
    });
    settle(&mut replay.rt, 4);
    replay
}

/// Every word and coloured box drawn in the chat, with its place above the
/// chat's end.
fn drawn(rt: &Runtime<App>) -> Vec<String> {
    let [_, top, _, height] = rect_of(rt, &chat_area(&rt.state, 2)).expect("the chat is drawn");
    let elements = rt.elements();
    let end = rect_of(rt, "end").expect("the chat's end is in sight");
    let list = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("rows-2"))
        .expect("the list is drawn");
    elements
        .iter()
        .filter(|element| element.path.starts_with(&list.path) && !element.exiting)
        .filter(|element| {
            let [_, y, _, h] = element.rect;
            y + h > top && y < top + height
        })
        .filter(|element| element.text.is_some() || element.fill.a > 0.)
        .map(|element| {
            let [x, y, w, h] = element.rect;
            let place = [x, end[1] - y, w, h].map(|at| (at * 100.).round() / 100.);
            format!("{:?} {:?} {place:?}", element.text, element.fill)
        })
        .collect()
}

#[test]
fn a_reply_played_word_by_word_draws_what_the_whole_chat_draws() {
    let mut kinds = std::collections::BTreeSet::new();
    for level in Level::ALL {
        let mut replay = replay(level);
        let agent = replay.rt.state.model.agents[0].id.clone();
        // This window has no session: its chat is only ever put there whole.
        let mut fresh = window_of((1280., 960.));
        fresh.update(|s, _| {
            s.show_alone(agent.clone());
            s.chat_pick(s.windows.first_id(), &agent, level);
        });
        for (at, frame) in written().into_iter().enumerate() {
            replay.display(&[frame]);
            settle(&mut replay.rt, 40);
            let reader = replay
                .rt
                .state
                .chat_reader(crate::state::FIRST, 2, &agent)
                .unwrap();
            kinds.extend(
                reader
                    .row_keys()
                    .iter()
                    .filter_map(|key| Some(key.rsplit_once(':')?.1.to_owned())),
            );
            let key = replay.rt.state.data.chat_of(&agent).unwrap();
            let whole = replay.rt.state.data.told_chats[&key].sample.opening();
            fresh.update(|s, _| {
                crate::chat::served::lives_in(s, &agent, &key);
                s.data.hold_chat_as(&key, &whole, 0);
            });
            settle(&mut fresh, 6);
            // Which words are out by now is another matter.
            all_words_out(&mut replay.rt);
            all_words_out(&mut fresh);
            assert_eq!(
                drawn(&replay.rt),
                drawn(&fresh),
                "after frame {at} at {level:?}"
            );
        }
    }
    assert!(kinds.len() >= 3, "{kinds:?}");
}

/// A stream that had a gap sends the reply being written again from its
/// start. A line stands as the person left it: shut, though the stretch the
/// Fonso works in is open by itself.
#[test]
fn a_line_the_person_shut_is_shut_again_after_the_stream_had_a_gap() {
    let mut replay = replay(Level::Activity);
    let agent = replay.rt.state.model.agents[0].id.clone();
    let first = crate::state::FIRST;
    let frames = [
        block(0, "tool"),
        tool(0, true),
        block(1, "tool"),
        tool(1, true),
    ];
    let send = |replay: &mut Replay, frames: &[Value]| {
        replay.display(frames);
        settle(&mut replay.rt, 6);
    };
    send(&mut replay, &frames);
    let lines = |replay: &Replay| -> Vec<(String, bool)> {
        let reader = replay.rt.state.chat_reader(first, 2, &agent).unwrap();
        let keys = reader.row_keys().into_iter();
        keys.filter_map(|key| Some((key.clone(), reader.stretch_open(&key)?)))
            .collect()
    };
    let before = lines(&replay);
    let (line, open) = before.last().cloned().expect("the reply's line");
    assert_eq!((before.len(), open), (2, true), "{before:?}");
    replay
        .rt
        .update(|s, _| s.chat_toggle_stretch(first, 2, &agent, &line));
    settle(&mut replay.rt, 4);
    assert_eq!(lines(&replay).last(), Some(&(line.clone(), false)));

    send(&mut replay, &[json!({"kind": "display_gap"})]);
    for frame in frames {
        send(&mut replay, &[frame]);
    }
    assert_eq!(lines(&replay).last(), Some(&(line, false)));
}

/// A chat is opened while its Fonso rests, with its last steps folded as one
/// line. The Fonso goes on with another step: the line stays shut and in its
/// place, and only the new step stands below it.
#[test]
fn steps_folded_while_the_fonso_rested_stay_folded_when_it_goes_on() {
    let page = json!({"result": {"messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user",
         "parts": [{"type": "text", "text": "Look at both files."}]},
        {"messageId": "m2", "ordinal": 2, "role": "assistant", "parts": [
            {"type": "tool", "tool": "read", "callId": "a", "status": "completed",
             "input": {"path": "a.rs"}, "startedAtMs": 10, "finishedAtMs": 20},
            {"type": "tool", "tool": "read", "callId": "b", "status": "completed",
             "input": {"path": "b.rs"}, "startedAtMs": 10, "finishedAtMs": 30}]}
    ], "activity": "idle", "version": "v1"}});
    let mut replay = Replay::new("broca", "broca", "sample", page.to_string().as_bytes());
    let agent = replay.rt.state.model.agents[0].id.clone();
    let first = crate::state::FIRST;
    replay.rt.update(|s, _| {
        s.chat_pick(s.windows.first_id(), &agent, Level::Activity);
    });
    settle(&mut replay.rt, 4);
    let lines = |replay: &Replay| -> Vec<(String, bool)> {
        let reader = replay.rt.state.chat_reader(first, 2, &agent).unwrap();
        let keys = reader.row_keys().into_iter();
        keys.filter_map(|key| Some((key.clone(), reader.stretch_open(&key)?)))
            .collect()
    };
    // The Fonso's steps that have rows of their own below the line.
    let below = |replay: &Replay| {
        use crate::chat::rows::What;
        let reader = replay.rt.state.chat_reader(first, 2, &agent).unwrap();
        let rows = reader.drawn_rows();
        let rows = rows.skip_while(|row| !matches!(row.what, What::Line { .. }));
        rows.filter(|row| matches!(row.what, What::Entry(_) | What::Item(_)))
            .count()
    };
    let kinds = |replay: &Replay| {
        let reader = replay.rt.state.chat_reader(first, 2, &agent).unwrap();
        let rows = reader.drawn_rows();
        rows.map(|row| format!("{:?}", row.what))
            .collect::<Vec<_>>()
    };
    let before = lines(&replay);
    assert!(matches!(&before[..], [(_, false)]), "{before:?}");
    assert_eq!(below(&replay), 0);

    replay.works(true);
    for frame in [block(0, "tool"), tool(0, false)] {
        replay.display(&[frame]);
        settle(&mut replay.rt, 6);
        assert_eq!(lines(&replay), before);
    }
    assert_eq!(below(&replay), 1, "{:#?}", kinds(&replay));
    replay.display(&[tool(0, true), block(1, "tool"), tool(1, false)]);
    settle(&mut replay.rt, 6);
    assert_eq!(lines(&replay), before);
    assert_eq!(below(&replay), 2);
}
