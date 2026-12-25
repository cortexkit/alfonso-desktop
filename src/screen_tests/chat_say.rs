use super::chat_marks::frame_until;
use super::*;
use crate::chat::scenes::hold_chat;
use crate::shown::Shown;
use crate::source::connection::testing::LinkControl;
use alfonso_core::wire::residence::Activity;
use alfonso_core::wire::transcript::{self, ChatDetails, Update};
use std::time::Instant;

mod media;
mod rich;
mod thinking;

/// No stored reply, step end or block announcement is sent to this window.
/// Each live text chunk must extend the same visible message.
#[test]
fn a_plain_watch_draws_a_growing_message_before_the_step_ends() {
    let mut w = SayWindow::new(true);
    let mut watch = transcript::WatchSeq::default();
    let session = w.key.1.clone();
    let mut deliver = |w: &mut SayWindow, body: serde_json::Value| {
        let admitted = watch.receive(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert!(!admitted.recover);
        w.rt.update(|s, _| {
            s.data
                .transcripts
                .apply_test(&w.key, Update::Activity(Activity::Busy));
            s.data
                .transcripts
                .apply_test(&w.key, Update::Display(admitted.notice.unwrap()));
        });
    };
    deliver(
        &mut w,
        serde_json::json!({"seq":1,"frame":{"kind":"display_gap"}}),
    );
    for (seq, chunk, shown) in [
        (2, "Halfway", "Halfway"),
        (3, " through.", "Halfway through."),
    ] {
        deliver(
            &mut w,
            serde_json::json!({"seq":seq,"frames":[{"seq":seq,"frame":{
            "kind":"display","sessionID":session,"messageID":"pending","partType":"message",
            "callId":"saying","chunk":chunk}}]}),
        );
        frame_until(&mut w.rt, |rt| top_of(rt, shown).is_some(), shown);
        let held = w.rt.state.data.transcripts.of(&w.key).unwrap();
        assert!(!held.live.as_ref().unwrap().written);
        assert!(!held.messages.iter().any(|m| m.message_id == "pending"));
    }
    assert!(top_of(&w.rt, "Halfway").is_none());
}

struct SayWindow {
    rt: Runtime<App>,
    agent: String,
    key: transcript::Key,
    _link: LinkControl,
}

impl SayWindow {
    fn new(details_say: bool) -> Self {
        Self::ending(details_say, false)
    }

    fn ending(details_say: bool, removed: bool) -> Self {
        let mut rt = window_of((1728., 1080.));
        let agent = rt.state.model.agents[0].id.clone();
        let (live, link) = LinkControl::start();
        let mut key = None;
        rt.update(|s, _| {
            s.show_alone(agent.clone());
            let (chat, _) = hold_chat(s, &agent, Level::Everything, "details", Instant::now());
            let sent = serde_json::from_value(serde_json::json!({
                "messageId":"closing", "ordinal":4, "role":"assistant",
                "completedAtMs":4000, "parts":[if removed {
                    serde_json::json!({"type":"text","text":"","closingRemoved":true})
                }else{serde_json::json!({"type":"text","text":"sent"})}]
            }))
            .unwrap();
            s.data
                .transcripts
                .apply_test(&chat, Update::Turns(vec![sent]));
            if details_say {
                apply_details(s, &chat, "first");
            }
            key = Some(chat);
            *s.live = Some(live);
        });
        frame_until(
            &mut rt,
            |rt| top_of(rt, "The latest build passed.").is_some(),
            "the transcript has drawn its stored replies",
        );
        let key = key.unwrap();
        let held = rt.state.data.transcripts.of(&key).unwrap();
        assert!(held.messages.iter().any(|m| m.message_id == "closing"));
        assert!(
            !held
                .messages
                .iter()
                .flat_map(|m| &m.parts)
                .any(|p| matches!(p, transcript::Part::Message(_)))
        );
        Self {
            rt,
            agent,
            key,
            _link: link,
        }
    }

    fn read(&mut self, model: &str) {
        self.rt.update(|s, _| apply_details(s, &self.key, model));
    }

    fn builds(&self) -> usize {
        self.rt
            .state
            .chat_reader(crate::state::FIRST, 2, &self.agent)
            .unwrap()
            .built_rows()
    }
}

fn apply_details(s: &mut App, key: &transcript::Key, model: &str) {
    let mut details: ChatDetails = transcript::chat_details(include_bytes!(
        "../../fixtures/phone-reader-say-v1/03-details.json"
    ))
    .unwrap();
    // Only the message-tool answer differs; composer bounds stay the same.
    details.attachments = None;
    let request = Shown::quiet(&mut s.data.attachment_details)
        .begin(key, Some(("test".into(), model.into())));
    s.data.apply_chat_details(key, &request, Ok(details));
}

#[test]
fn a_chat_draws_only_the_ending_the_service_kept() {
    let w = SayWindow::ending(true, true);
    assert!(w.rt.state.data.attachment_details.says(&w.key));
    assert!(
        top_of(&w.rt, "sent").is_none(),
        "no text remains after Chat Views removed the closing line"
    );
    let w = SayWindow::new(true);
    assert!(
        top_of(&w.rt, "sent").is_some(),
        "a real reply is not a closing line"
    );
}

#[test]
fn the_same_chat_without_a_say_answer_keeps_sent_as_a_real_reply() {
    let w = SayWindow::new(false);
    assert!(!w.rt.state.data.attachment_details.says(&w.key));
    assert!(top_of(&w.rt, "sent").is_some());
}

// When Chat Views cuts a closing line after prose, it marks the text that
// remains too. The mark is not a request to hide the whole part.
#[test]
fn a_stored_reply_with_sent_under_it_is_drawn_without_the_word() {
    let mut w = SayWindow::ending(true, true);
    let answer = "The order list still waits on your answer.";
    w.rt.update(|s, _| {
        let ending = serde_json::from_value(serde_json::json!({
            "messageId":"ending", "ordinal":5, "role":"assistant", "completedAtMs":5000,
            "parts":[{"type":"text","text":answer,"closingRemoved":true}]
        }))
        .unwrap();
        s.data
            .transcripts
            .apply_test(&w.key, Update::Turns(vec![ending]));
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

#[test]
fn details_arriving_after_the_first_draw_keep_real_text_without_input() {
    let mut w = SayWindow::new(false);
    assert!(top_of(&w.rt, "sent").is_some());
    let before = w.builds();
    w.read("first");
    frame_until(
        &mut w.rt,
        |rt| {
            rt.state.data.attachment_details.says(&w.key)
                && rt
                    .state
                    .chat_reader(crate::state::FIRST, 2, &w.agent)
                    .unwrap()
                    .built_rows()
                    > before
        },
        "late session details reclassify text as commentary",
    );
    assert!(top_of(&w.rt, "sent").is_some());
    let changed = w.builds() - before;
    assert!(changed > 0, "the previously drawn chat should be built");
    let after = w.builds();
    w.rt.frame(0.);
    assert_eq!(w.builds(), after, "the answer caused a second rebuild");
    eprintln!("details arrival: {changed} row builds");
}

#[test]
fn a_details_answer_equal_to_the_last_builds_no_row() {
    let mut w = SayWindow::new(true);
    let before = w.builds();
    w.read("changed-model");
    w.rt.frame(0.);
    assert_eq!(w.builds(), before, "the same details caused a rebuild");
}

#[test]
fn a_streamed_reply_never_flashes_an_ending_held_by_chat_views() {
    let mut w = SayWindow::ending(true, true);
    let recorded: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../fixtures/phone-reader-closing-word-v1/07-ordered-baseline-holding.json"
    ))
    .unwrap();
    let baseline = transcript::display(&serde_json::to_vec(&recorded["result"]).unwrap()).unwrap();
    w.rt.update(|s, _| {
        s.data
            .transcripts
            .apply_test(&w.key, Update::Activity(Activity::Busy));
        s.data
            .transcripts
            .apply_test(&w.key, Update::Display(baseline));
    });
    frame_until(
        &mut w.rt,
        |rt| {
            assert!(
                top_of(rt, "sent").is_none(),
                "the closing line flashed in the chat"
            );
            let shown = |r: &crate::reveal::Reveal| {
                let live = rt
                    .state
                    .data
                    .transcripts
                    .of(&w.key)
                    .and_then(|t| t.live.as_ref());
                live.and_then(|live| live.blocks.get(1))
                    .is_some_and(|block| block.text[..r.shown(block)] == *"The gate is green.\n")
            };
            rt.state.chats[&w.agent]
                .reveal()
                .0
                .is_some_and(|r| r.message_id == "m13" && shown(r))
                && top_of(rt, "The gate is green.").is_some()
        },
        "the display stream should have been projected",
    );
    for _ in 0..4 {
        w.rt.frame(0.);
        assert!(top_of(&w.rt, "sent").is_none());
    }
}
