//! How a quick chat shows a reply: as the answer to the person when its row
//! says `replyMethod: "text"`, or, for a row that names no method, when the
//! page's `turnSaid` says its turn sent no `say`; a `say` method makes it
//! notes on the work whatever `turnSaid` says. The recorded page names
//! neither, since it predates both; each case changes that one page.

use serde_json::json;

use super::*;

/// The recorded reply's words, and where it stands on the page.
const REPLY: &str = "The sample shelf is ready.";
const AT: usize = 1;

/// The words of a reply come one after the other while it is written.
#[test]
fn a_quick_reply_grows_on_screen_before_storage() {
    for runner in RUNNERS {
        let Chat { mut rig, chat, a } = opened(runner, Archive::ChatV1);
        running(&mut rig, &a, &chat, "streaming");
        for words in ["Glass ", "Glass shelf. "] {
            a.tells(|list| {
                list.writes(&json!({"messageId": "pending", "role": "assistant",
                    "parts": [{"type": "text", "text": words}]}))
            });
            until_drawn(&mut rig, words.trim_end());
        }
        assert!(!drawn_text(&rig.rt, "Glass"));
        assert!(writes(&a).is_empty());
    }
}

/// Studio's chat read from the recorded page with `change` made to it, once
/// it holds the reply.
pub(super) fn opened_with(change: fn(&mut Value)) -> Chat {
    let (mut rig, a) = listed(Runner::ModelRunner);
    queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV1, change);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the chat shows");
    rig.until("the reply held", |rig| {
        shown_as(rig, &chat, REPLY).is_some()
    });
    Chat { rig, a, chat }
}

#[test]
fn a_reply_marked_as_text_is_the_answer() {
    let opened = opened_with(|page| {
        page["result"]["messages"][AT]["replyMethod"] = json!("text");
    });
    assert_eq!(shown_as(&opened.rig, &opened.chat, REPLY), Some("answer"));
}

#[test]
fn an_unmarked_reply_whose_turn_sent_no_say_is_the_answer() {
    let opened = opened_with(|page| {
        page["result"]["turnEnds"] = json!(["g4a77f6d497a3e1d1.6"]);
        page["result"]["turnSaid"] = json!({"g4a77f6d497a3e1d1.6": false});
    });
    assert_eq!(shown_as(&opened.rig, &opened.chat, REPLY), Some("answer"));
}

#[test]
fn a_say_method_makes_the_reply_notes_whatever_turn_said_says() {
    let opened = opened_with(|page| {
        page["result"]["messages"][AT]["replyMethod"] = json!("say");
        page["result"]["turnSaid"] = json!({"g4a77f6d497a3e1d1.6": false});
    });
    assert_eq!(shown_as(&opened.rig, &opened.chat, REPLY), Some("note"));
}

/// The page as recorded names neither: the app guesses no method, and the
/// reply stays a note on the work.
#[test]
fn an_unmarked_reply_with_no_word_on_its_turn_stays_a_note() {
    let opened = opened_with(|_| {});
    assert_eq!(shown_as(&opened.rig, &opened.chat, REPLY), Some("note"));
}
