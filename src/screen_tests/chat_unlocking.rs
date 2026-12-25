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
        here.refuse_when(PAGE, json!({"session": agent}), REFUSAL)
            .events("session.transcript_watch", Vec::new());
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
