//! What becomes of an open call when its chat's list changes around it.

use alfonso_chat::list::sample::Sample;

use super::*;

const LIVE: &str = "step";

fn tool(call: &str, words: &str) -> Value {
    json!({"type": "tool", "tool": "echo", "callId": call, "input": {"text": words},
        "startedAtMs": 1_000})
}

fn step(parts: &[Value]) -> Value {
    json!({"messageId": LIVE, "role": "assistant", "parts": parts})
}

fn asked() -> Message {
    serde_json::from_value(json!({"messageId": "ask", "ordinal": 1, "role": "user",
        "parts": [{"type": "text", "text": "Echo three times."}]}))
    .unwrap()
}

fn key(rt: &Runtime<App>) -> ChatKey {
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.state.data.chat_of(&agent).unwrap()
}

fn hear(rt: &mut Runtime<App>, answer: &alfonso_chat::list::shared::Answer) {
    let key = key(rt);
    rt.update(|s, _| {
        s.data.hear_chat_list(&key, answer);
        s.wake_for_poll();
    });
    settle(rt, 4);
}

/// Whether `words` are drawn or spoken. While a call runs, the top line of its
/// dialog draws how long it has run, and only a screen reader says "Running".
fn says(rt: &Runtime<App>, words: &str) -> bool {
    let is_label = |el: &rune::ElementInfo| el.label.as_deref() == Some(words);
    has_text(rt, words) || rt.elements().iter().any(is_label)
}

/// The entry of the call `call`, as the chat has it.
fn entry_of(rt: &Runtime<App>, call: &str) -> String {
    let messages = rt.state.data.peek_messages(&key(rt), None).unwrap();
    let is_it = |part: &Part| matches!(part, Part::Tool { call_id: Some(id), .. } if **id == *call);
    let mut calls = messages.calls();
    calls.find(|it| is_it(it.part)).unwrap().entry.to_owned()
}

/// A chat whose Alfonso writes a step with three calls, and the second of
/// them open.
fn on_the_second() -> (Runtime<App>, Sample, String) {
    let mut rt = window_for_session((1000., 700.), asked(), "ses_list");
    let chat = key(&rt);
    let mut sample = None;
    rt.update(|s, _| sample = Some(s.data.hold_messages(&chat, &[asked()])));
    let mut sample = sample.unwrap();
    let parts = [tool("a", "one"), tool("b", "two"), tool("c", "three")];
    hear(&mut rt, &sample.writes(&step(&parts)));
    rt.update(|s, _| s.data.tell_chat(&chat, &None));
    let entry = entry_of(&rt, "b");
    let call = CallRef::Entry(entry.clone());
    rt.update(|s, tx| assert!(super::super::reopen(s, &chat, &call, tx)));
    settle(&mut rt, 4);
    letter(&mut rt, "2");
    assert_eq!(opened(&rt).entry(), Some(&*entry));
    assert!(has_text(&rt, "2 of 3") && has_text(&rt, "two"));
    (rt, sample, entry)
}

/// The step is written again without the open call. The dialog keeps what it
/// had, says so, and the calls beside it can still be reached.
#[test]
fn a_call_whose_step_is_tried_again_stays_open_and_says_so() {
    let (mut rt, mut sample, entry) = on_the_second();
    assert!(!has_text(&rt, super::super::TRIED_AGAIN));
    assert!(opened(&rt).runs);

    hear(&mut rt, &sample.writes(&step(&[tool("a", "one")])));
    assert_eq!(opened(&rt).entry(), Some(&*entry));
    assert!(has_text(&rt, super::super::TRIED_AGAIN));
    assert!(has_text(&rt, "two"), "what it had is gone");
    assert!(has_text(&rt, "2 of 3"));
    assert!(!opened(&rt).runs, "a call that is no more still runs");
    assert!(!says(&rt, "Running"));

    press(&mut rt, Key::Right);
    assert_eq!(opened(&rt).entry(), Some(&*entry), "that call is gone, too");
    press(&mut rt, Key::Left);
    assert_eq!(opened(&rt).entry(), Some(&*entry_of(&rt, "a")));
    assert!(!has_text(&rt, super::super::TRIED_AGAIN));
    assert!(has_text(&rt, "1 of 1"));
}

/// The step is stored under another name, and then the whole chat is read anew.
#[test]
fn an_open_call_stays_when_its_message_is_renamed_and_its_chat_is_read_anew() {
    let (mut rt, mut sample, entry) = on_the_second();
    let ended = |call: &str, words: &str| {
        let mut part = tool(call, words);
        part["finishedAtMs"] = json!(2_000);
        part
    };
    let parts = [ended("a", "one"), ended("b", "two"), ended("c", "three")];
    let stored = json!({"messageId": "stored", "liveID": LIVE, "ordinal": 2, "role": "assistant",
        "parts": parts});
    hear(&mut rt, &sample.stores(std::slice::from_ref(&stored)));
    // Its result isn't in the chat. Until that is read the call looks as it did.
    assert!(says(&rt, "Running"));
    let message: Message = serde_json::from_value(stored).unwrap();
    let send = reads(&rt).iter().find_map(|read| match read {
        Recorded::Exact(Request::Exact(_, 2, id), send) if id == "stored" => Some(send),
        _ => None,
    });
    let unavailable = None;
    let whole = ExactMessage {
        message,
        unavailable,
    };
    send.expect("the whole read").send(Ok(whole)).unwrap();
    settle(&mut rt, 4);
    let holds = |rt: &Runtime<App>| {
        assert_eq!(opened(rt).entry(), Some(&*entry));
        assert_eq!(opened(rt).id.message, "stored");
        assert!(has_text(rt, "two") && has_text(rt, "Done"));
        assert!(!has_text(rt, super::super::TRIED_AGAIN));
    };
    holds(&rt);
    assert!(has_text(&rt, "2 of 3"));

    // Another list takes the place of the one that was held, as after a move to
    // another computer.
    let page = json!({"messages": [
        {"messageId": "ask", "ordinal": 1, "role": "user",
            "parts": [{"type": "text", "text": "Echo three times."}]},
        {"messageId": "stored", "liveID": LIVE, "ordinal": 2, "role": "assistant", "parts": parts},
        {"messageId": "next", "ordinal": 3, "role": "assistant",
            "parts": [ended("d", "four")]},
    ]});
    let chat = key(&rt);
    rt.update(|s, _| {
        s.data.hold_chat_list(&chat, &Sample::of_page(&page));
        s.wake_for_poll();
    });
    settle(&mut rt, 4);
    holds(&rt);
    assert!(has_text(&rt, "2 of 4"));
}

/// Whether a call runs is what the list says of its entry. Nothing in the part
/// says it for a call that is stored before it has ended.
#[test]
fn a_stored_call_without_an_end_runs() {
    let part = json!({"type": "tool", "tool": "echo", "callId": "a", "callKey": "k",
        "arguments": {"text": "slow"}, "startedAtMs": 1_000});
    let message = json!({"messageId": "m", "ordinal": 2, "role": "assistant", "parts": [part]});
    let message: Message = serde_json::from_value(message).unwrap();
    let mut rt = window_with_message((1000., 700.), message);
    let row = "row-".to_owned() + &crate::chat::served::call("m", "a");
    hit(&mut rt, &row);
    assert!(says(&rt, "Running"));
}
