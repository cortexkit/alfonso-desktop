use alfonso_core::{
    model::ThreadEntry,
    panes::call_dialog::CallId,
    wire::{snapshot, transcript},
};
use serde_json::json;

use super::*;

fn visible(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|node| {
        node.visible[2] > 0.
            && node.visible[3] > 0.
            && [node.text.as_deref(), node.label.as_deref()]
                .into_iter()
                .flatten()
                .any(|text| text.contains(words))
    })
}

#[test]
fn an_open_ask_dialog_draws_the_arriving_reply() {
    let page = "Focus";
    let (mut rt, _link) = inputs::live_page(page);
    inputs::one_case(&mut rt, "ask opens", false);
    let mut pending = rt
        .state
        .data
        .asks
        .pending
        .rows
        .values()
        .next()
        .unwrap()
        .clone();
    let id = pending.ask.id.clone();
    rt.update(|s, _| {
        assert!(crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ))
    });
    super::super::settle(&mut rt, 4);
    let words = "The rehearsal needs one more review.";
    assert!(!visible(&rt, words));
    pending.ask.thread.push(ThreadEntry {
        who: "agent".into(),
        text: words.into(),
        at_ms: rt.state.model.now,
        attachments: Vec::new(),
        delivered_ms: None,
    });
    inputs::queue(&mut rt, move |data| {
        data.apply_asks(snapshot::Update::All {
            rows: vec![pending],
            at: None,
        });
    });
    assert!(
        visible(&rt, words),
        "the ask reply did not draw in its arrival frame"
    );
    assert_fresh(&mut Pictures::new(), &mut rt, page, "open ask reply");
    // The draw can queue a seen mark for the new thread entry.
    super::super::settle(&mut rt, 4);
    Fresh(Pictures::new()).one_frame(&mut rt, "same asks list", page, |rt| {
        inputs::one_case(rt, "same asks list", false);
    });
}

#[test]
fn an_open_tool_call_draws_the_arriving_completion() {
    let page = "Focus";
    let (mut rt, _link) = inputs::live_page(page);
    let (_, chat) = rt
        .state
        .shown_chats(crate::state::FIRST)
        .into_iter()
        .next()
        .unwrap();
    let id = CallId {
        message: "rehearsal-call".into(),
        part: 0,
    };
    let at = rt.state.model.now;
    let message = |part: serde_json::Value| -> transcript::Message {
        serde_json::from_value(json!({
            "messageId": id.message, "ordinal": 401, "role": "assistant", "parts": [part],
        }))
        .unwrap()
    };
    let running = message(json!({
        "type": "tool", "tool": "bash", "callKey": "ck_rehearsal",
        "status": "running", "startedAtMs": at - 1000,
    }));
    let apply = |chat: transcript::Key, message| {
        move |data: &mut crate::source::Data| {
            data.update_transcript(&chat, |held| {
                held.apply_test(&chat, transcript::Update::Turns(vec![message]));
            });
        }
    };
    inputs::queue(&mut rt, apply(chat.clone(), running));
    rt.update(|s, tx| assert!(crate::dialog::call::reopen(s, &chat, &id, tx)));
    super::super::settle(&mut rt, 4);
    let words = "The rehearsal finished successfully.";
    assert!(!visible(&rt, words));
    let finished = message(json!({
        "type": "tool", "tool": "bash", "callKey": "ck_rehearsal",
        "status": "completed", "startedAtMs": at - 1000, "finishedAtMs": at,
        "content": words,
    }));
    inputs::queue(&mut rt, apply(chat, finished));
    assert!(
        visible(&rt, words),
        "the tool output did not draw in its arrival frame"
    );
    assert_fresh(
        &mut Pictures::new(),
        &mut rt,
        page,
        "open tool call completion",
    );
}

#[test]
fn an_open_notices_panel_draws_an_arriving_notice() {
    let page = "Focus";
    let (mut rt, _link) = inputs::live_page(page);
    inputs::queue(&mut rt, |data| {
        data.apply_notices(snapshot::Update::All {
            rows: Vec::new(),
            at: None,
        });
    });
    rt.update(crate::notices_panel::toggle);
    super::super::settle(&mut rt, 4);
    assert!(rt.state.windows.first().notices_panel.is_open());
    let words = "Rehearsal notice";
    assert!(!visible(&rt, words));
    inputs::one_case(&mut rt, "notice", false);
    assert!(
        visible(&rt, words),
        "the new notice did not draw in its arrival frame"
    );
    assert_fresh(&mut Pictures::new(), &mut rt, page, "open notices panel");
    Fresh(Pictures::new()).one_frame(&mut rt, "same notices list", page, |rt| {
        inputs::one_case(rt, "same notices list", false);
    });
}
