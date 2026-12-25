//! A reply to another Alfonso's message that names no recipient, drawn in
//! the chat once the record of its call says whom it went to: the same
//! name and creature as a send that names that Alfonso itself. Ids are
//! made up.

use std::time::{Duration, Instant};

use alfonso_core::wire::{
    tool_display,
    transcript::{Message, Update},
};
use rune::Runtime;
use serde_json::{Value, json};

use super::window_of;
use crate::{
    chat::{levels::Level, scenes::hold_chat},
    state::App,
};

const SENT: &str = "pm_0123456789abcdef";
// The first colon belongs to the JSON, not to the recipient label.
const WORDS: &str = r#"FINCH → WREN thanks; keeping the generic `{"outcome":"cancelled"}`."#;
/// The card of the send that names its recipient, and of the reply, with
/// words between them so that neither follows the other.
const NAMED: &str = "sends:0";
const REPLY: &str = "sends:2";

fn wait_for(rt: &mut Runtime<App>, expected: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        if Instant::now() >= deadline {
            let keys: Vec<_> = rt
                .elements()
                .into_iter()
                .filter_map(|e| e.key.filter(|key| key.starts_with("sends")))
                .collect();
            panic!(
                "did not see {expected}; cards drawn: {keys:?}\nnamed: {:#?}\nreply: {:#?}",
                drawn(rt, NAMED),
                drawn(rt, REPLY)
            );
        }
        rt.frame(0.);
    }
}

/// What a card draws, element by element, without where it stands: each
/// element's role, words, fill, corners, size and border.
fn drawn(rt: &Runtime<App>, card: &str) -> Option<Vec<String>> {
    let elements = rt.elements();
    let row = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(card) && !e.exiting)?;
    let inside = format!("{}/", row.path);
    Some(
        elements
            .iter()
            .filter(|e| e.path.starts_with(&inside) && !e.exiting)
            .map(|e| {
                format!(
                    "{} {:?} {:?} {:?} {:?} {} {}x{} {:?}",
                    e.role,
                    e.text,
                    e.label,
                    e.fill,
                    e.effective_fill,
                    e.radius,
                    e.rect[2],
                    e.rect[3],
                    e.border_color,
                )
            })
            .collect(),
    )
}

fn says(rt: &Runtime<App>, card: &str, words: &str) -> bool {
    drawn(rt, card).is_some_and(|drawn| drawn.iter().any(|e| e.contains(&format!("{words:?}"))))
}

#[test]
fn a_recorded_reply_draws_its_recipient_as_a_named_send_does() {
    let mut rt = window_of((1728., 1080.));
    let own = rt.state.model.agents[0].id.clone();
    let other = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.id != own)
        .expect("the sample fleet has a second Fonso")
        .clone();
    let mut held = None;
    rt.update(|s, _| {
        s.show_alone(own.clone());
        let (chat, _) = hold_chat(s, &own, Level::Everything, "peer-reply", Instant::now());
        let send = |key: &str, input: Value| {
            json!({"type": "tool", "tool": "peer_send", "callKey": key,
                "schemaPin": "tool:prefrontal:peer_send@1", "input": input,
                "outputBytes": 31, "startedAtMs": 4000, "finishedAtMs": 4281})
        };
        let sends: Message = serde_json::from_value(json!({
            "messageId": "sends", "ordinal": 4, "role": "assistant", "completedAtMs": 4300,
            "parts": [
                send("ck_named", json!({"agent_id": other.id, "message": WORDS})),
                {"type": "text", "text": "And the answer to the other question."},
                send("ck_reply", json!({"reply_to_pmid": "pm_1111111111111111", "message": WORDS})),
                {"type": "text", "text": "Both sent."},
            ],
        }))
        .unwrap();
        s.data
            .transcripts
            .apply_test(&chat, Update::Turns(vec![sends]));
        // The window has no link in a test, so the chat is made from what
        // the data layer holds, as a recording is.
        s.project_recorded_chat();
        held = Some(chat);
    });
    let chat = held.unwrap();
    wait_for(&mut rt, "both sends drawn", |rt| {
        says(rt, NAMED, &other.name) && says(rt, REPLY, "Unknown")
    });
    assert!(says(&rt, NAMED, WORDS), "{:?}", drawn(&rt, NAMED));
    assert!(says(&rt, REPLY, WORDS), "{:?}", drawn(&rt, REPLY));
    // Until its record is read, the reply names nobody.
    assert!(says(&rt, REPLY, "Unknown"));
    assert_ne!(drawn(&rt, REPLY), drawn(&rt, NAMED));

    rt.update(|s, _| {
        let now = Instant::now();
        let asked = s
            .data
            .ask_calls
            .request_with_replies(&chat, &[], &["ck_reply"], now)
            .expect("the reply's record is due");
        assert_eq!(asked.replies, ["ck_reply"]);
        s.data.ask_calls.begin(&asked);
        let body = json!({"result": {"calls": {"ck_reply": {"detail": false, "record": {
            "durationMs": 281, "messageId": SENT, "outcome": "success", "state": "sent",
            "toAgent": other.id,
        }}}, "loadingWindowMs": 5000}});
        let records = tool_display::records(&serde_json::to_vec(&body).unwrap()).unwrap();
        s.data.ask_calls.apply(&asked, Ok(records), now);
        *s.data.asks_read += 1;
        s.project_recorded_chat();
    });
    wait_for(&mut rt, "the reply naming its recipient", |rt| {
        says(rt, REPLY, &other.name)
    });
    assert!(!says(&rt, REPLY, "Unknown"));
    assert!(says(&rt, REPLY, WORDS));
    assert_eq!(
        drawn(&rt, REPLY),
        drawn(&rt, NAMED),
        "the reply draws its recipient otherwise than a send that names it"
    );
}
