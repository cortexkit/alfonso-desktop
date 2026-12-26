use super::chat_marks::frame_until;
use super::*;
use crate::chat::scenes::hold_chat;
use crate::source::connection::testing::LinkControl;
use alfonso_core::wire::transcript;
use std::time::Instant;

mod media;
mod rich;
mod thinking;

/// No stored reply and no step end is told to this window. Each piece of the text
/// must extend the same visible message.
#[test]
fn a_message_grows_before_its_step_ends() {
    let mut w = SayWindow::new();
    w.rt.update(|s, _| s.data.chat_works(&w.key, true));
    for shown in ["Halfway", "Halfway through."] {
        let row = serde_json::json!({"messageId": "pending", "role": "assistant",
            "parts": [{"type": "message", "callId": "saying", "text": shown}]});
        w.rt.update(|s, _| s.data.chat_writes(&w.key, &row));
        frame_until(&mut w.rt, |rt| top_of(rt, shown).is_some(), shown);
    }
    assert!(top_of(&w.rt, "Halfway").is_none());
}

struct SayWindow {
    rt: Runtime<App>,
    key: transcript::Key,
    _link: LinkControl,
}

impl SayWindow {
    fn new() -> Self {
        Self::ending(false)
    }

    fn ending(removed: bool) -> Self {
        let mut rt = window_of((1728., 1080.));
        let agent = rt.state.model.agents[0].id.clone();
        let (live, link) = LinkControl::start();
        let mut key = None;
        rt.update(|s, _| {
            s.show_alone(agent.clone());
            let (chat, _) = hold_chat(s, &agent, Level::Everything, "details", Instant::now());
            // Held once more as a test tells it, so that what follows goes on from it.
            s.data
                .hold_messages(&chat, &crate::chat::scenes::marks_messages());
            let sent = serde_json::from_value(serde_json::json!({
                "messageId":"closing", "ordinal":4, "role":"assistant",
                "completedAtMs":4000, "parts":[if removed {
                    serde_json::json!({"type":"text","text":"","closingRemoved":true})
                }else{serde_json::json!({"type":"text","text":"sent"})}]
            }))
            .unwrap();
            s.data.chat_stores(&chat, &[sent]);
            key = Some(chat);
            *s.live = Some(live);
        });
        frame_until(
            &mut rt,
            |rt| top_of(rt, "The latest build passed.").is_some(),
            "the transcript has drawn its stored replies",
        );
        all_words_out(&mut rt);
        let key = key.unwrap();
        Self {
            rt,
            key,
            _link: link,
        }
    }
}

#[test]
fn a_chat_draws_only_the_ending_the_service_kept() {
    let w = SayWindow::ending(true);
    assert!(
        top_of(&w.rt, "sent").is_none(),
        "no text remains after Chat Views removed the closing line"
    );
    let w = SayWindow::new();
    assert!(
        top_of(&w.rt, "sent").is_some(),
        "a real reply is not a closing line"
    );
}

// When Chat Views cuts a closing line after prose, it marks the text that
// remains too. The mark is not a request to hide the whole part.
#[test]
fn a_stored_reply_with_sent_under_it_is_drawn_without_the_word() {
    let mut w = SayWindow::ending(true);
    let answer = "The order list still waits on your answer.";
    w.rt.update(|s, _| {
        let ending = serde_json::from_value(serde_json::json!({
            "messageId":"ending", "ordinal":5, "role":"assistant", "completedAtMs":5000,
            "parts":[{"type":"text","text":answer,"closingRemoved":true}]
        }))
        .unwrap();
        s.data.chat_stores(&w.key, &[ending]);
    });
    frame_until(
        &mut w.rt,
        |rt| top_of(rt, answer).is_some(),
        "the stored reply should be drawn",
    );
    assert!(
        top_of(&w.rt, "sent").is_none(),
        "the word under the reply was drawn"
    );
}
