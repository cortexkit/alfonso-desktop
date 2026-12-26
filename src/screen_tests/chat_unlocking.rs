use serde_json::json;

use super::paired_reads::{REMOTE_WORDS, drawn, window_with_recorder};
use crate::views::Component;

#[test]
fn chat_unlocking_explains_an_empty_chat_until_its_automatic_retry_answers() {
    const WORDS: &str = "This chat is still unlocking after a restart. It tries again by itself.";
    const REFUSAL: &[u8] =
        include_bytes!("../../fixtures/phone-reader-read-cause-v1/01-page-key-unavailable.json");
    const REPLY: &[u8] =
        include_bytes!("../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json");
    const PAGE: &str = "session.transcript_page";
    let mut window = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        here.refuse_when(PAGE, json!({"session": agent}), REFUSAL);
    });

    window.until("the unlocking sentence", |rt| drawn(rt, WORDS));
    let frame: serde_json::Value = serde_json::from_slice(REFUSAL).unwrap();
    let private = frame["message"].as_str().unwrap();
    for item in window
        .rt
        .elements()
        .into_iter()
        .filter(|item| !item.exiting)
    {
        for words in [item.text, item.label].into_iter().flatten() {
            assert!(
                !words.contains(private) && !words.contains("key_unavailable"),
                "a private refusal was drawn or spoken: {words}"
            );
        }
    }
    assert!(!drawn(&window.rt, REMOTE_WORDS));

    window
        .here
        .replace_reply_when(PAGE, json!({"session": window.agent}), REPLY);
    window.until(
        "the retried page's message in place of the unlocking sentence",
        |rt| drawn(rt, REMOTE_WORDS) && !drawn(rt, WORDS),
    );
}

/// A message that the person sent stands in the pane before anything was read of
/// the chat. It doesn't take away why nothing else is there.
#[test]
fn a_message_sent_to_a_chat_that_cant_be_read_leaves_the_reason_over_it() {
    use alfonso_core::wire::outbox::{self, SendState};

    const PAGE: &str = "session.transcript_page";
    const SAID: &str = "Are you there again?";
    const LOCKED: &str = "This chat is still unlocking after a restart. It tries again by itself.";
    const OLD: &str = "Update CortexKit on this computer to read this chat.";
    let old = json!({"code": "unknown_operation", "message": "no such operation"}).to_string();
    let locked =
        include_bytes!("../../fixtures/phone-reader-read-cause-v1/01-page-key-unavailable.json");
    for (refusal, words) in [(&locked[..], LOCKED), (old.as_bytes(), OLD)] {
        let mut window = window_with_recorder(|s, agent, here| {
            s.show_pane_alone(agent.to_owned(), Component::Chat);
            s.chats.remove(agent);
            here.refuse_when(PAGE, json!({"session": agent}), refusal);
        });
        window.until("the reason alone", |rt| drawn(rt, words));
        let agent = window.agent.clone();
        window.rt.update(|s, _| {
            let mut sent = outbox::refused(&agent, SAID.into(), Vec::new(), "", s.model.now);
            (sent.harness, sent.session) = ("broca".into(), agent.clone());
            sent.state = SendState::Taken;
            s.data.outbox.sent.push(sent);
        });
        window.until("the message", |rt| drawn(rt, SAID));
        window.idle();
        let line = super::top_of(&window.rt, words).expect("the reason went");
        assert!(line < super::top_of(&window.rt, SAID).unwrap(), "{words}");

        window.here.replace_reply_when(
            PAGE,
            json!({"session": agent}),
            include_bytes!(
                "../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"
            ),
        );
        window.until("the chat", |rt| drawn(rt, REMOTE_WORDS));
        assert!(!drawn(&window.rt, words), "it has nothing to say any more");
    }
}
