//! The working line's start, replayed over Occipital's recorded newest page
//! `phone-reader-reply-method-v5/14-newest-page-turn-ends`: a chat whose
//! last turn began with the person's message `m13`, written at 13,000 ms,
//! and ended with the reply `m16`, written at 16,000 ms, which the reader
//! lists among its turn ends.

use super::working_since;
use crate::model::AgentState;
use crate::wire::outbox::{self, Outbox, SendState};
use crate::wire::transcript::{Key, Transcripts, TurnEnd, Update, page};
use serde_json::{Value, json};

const RECORDED: &[u8] = include_bytes!(
    "../../../../../fixtures/phone-reader-reply-method-v5/14-newest-page-turn-ends.json"
);

/// When the last turn began and ended, by its messages' write times.
const A_STARTED: i64 = 13_000;
const A_ENDED: i64 = 16_000;
/// When the person sends the next message, and when the runner reports the
/// turn it starts.
const SENT: i64 = 30_000;
const B_STARTED: i64 = SENT + 5_000;

fn key() -> Key {
    ("broca".into(), "ses-reply-method".into())
}

fn held(recorded: &Value) -> Transcripts {
    let mut all = Transcripts::default();
    let page = page(&serde_json::to_vec(recorded).unwrap()).unwrap();
    all.apply_test(&key(), Update::Page(page));
    all
}

fn recorded() -> Value {
    serde_json::from_slice(RECORDED).unwrap()
}

fn send_at(all: &Transcripts, at: i64) -> Outbox {
    let mut outbox = Outbox::default();
    let sent = outbox::new_sent("a", &key(), "Next".into(), Vec::new(), at, false, all);
    outbox.sent.push(sent);
    outbox
}

#[test]
fn a_send_counts_from_when_it_was_sent_until_the_runner_reports_its_turn() {
    let all = held(&recorded());
    let chat = all.of(&key()).unwrap();
    assert_eq!(
        chat.turn_end("m16"),
        TurnEnd::Ended,
        "the recorded turn ended"
    );
    // The fleet row hasn't caught up: it still says the Alfonso works, since
    // the turn that ended began.
    let stale = (AgentState::Working, A_STARTED);
    let none = Outbox::default();
    assert_eq!(
        working_since(chat, stale.0, stale.1, &none, &key()),
        None,
        "a start older than the turn's end is never used"
    );
    let outbox = send_at(&all, SENT);
    assert_eq!(
        working_since(chat, stale.0, stale.1, &outbox, &key()),
        Some(SENT),
        "before the runner reports the new turn, it counts from the send"
    );
    assert_eq!(
        working_since(chat, AgentState::Working, B_STARTED, &outbox, &key()),
        Some(B_STARTED),
        "once the runner reports the new turn, it counts from its start"
    );
    // The fleet row that saw the turn end says the Alfonso is idle since.
    assert_eq!(
        working_since(chat, AgentState::Idle, A_ENDED + 500, &outbox, &key()),
        Some(SENT)
    );
    assert_eq!(
        working_since(chat, AgentState::Idle, A_ENDED + 500, &none, &key()),
        None
    );
}

#[test]
fn a_send_that_failed_or_went_to_another_chat_starts_nothing() {
    let all = held(&recorded());
    let chat = all.of(&key()).unwrap();
    let mut refused = send_at(&all, SENT);
    refused.sent[0].state = SendState::HostRefused(None);
    assert_eq!(
        working_since(chat, AgentState::Idle, A_ENDED, &refused, &key()),
        None
    );
    let elsewhere = send_at(&all, SENT);
    let other: Key = ("broca".into(), "another".into());
    assert_eq!(
        working_since(chat, AgentState::Idle, A_ENDED, &elsewhere, &other),
        None
    );
}

#[test]
fn a_send_held_by_the_chat_counts_from_when_it_was_written() {
    // The message arrived, so the outbox let it go, and the runner has not
    // reported the turn yet.
    let mut recorded = recorded();
    recorded["result"]["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "messageId": "m17", "ordinal": 17, "role": "user", "createdAtMs": SENT + 400,
            "parts": [{"type": "text", "text": "Next"}]
        }));
    let all = held(&recorded);
    let chat = all.of(&key()).unwrap();
    assert_eq!(
        working_since(
            chat,
            AgentState::Working,
            A_STARTED,
            &Outbox::default(),
            &key()
        ),
        Some(SENT + 400)
    );
}

#[test]
fn a_send_queued_behind_the_last_turn_counts_from_that_turns_end() {
    let all = held(&recorded());
    let chat = all.of(&key()).unwrap();
    let queued = send_at(&all, A_STARTED + 1_000);
    assert_eq!(
        working_since(chat, AgentState::Working, A_STARTED, &queued, &key()),
        Some(A_ENDED)
    );
}

#[test]
fn a_page_without_turn_ends_never_restarts_the_old_timer_after_idle() {
    let mut body = recorded();
    body["result"].as_object_mut().unwrap().remove("turnEnds");
    let mut all = held(&body);
    let empty = Outbox::default();
    let chat = all.of(&key()).unwrap();
    assert_eq!(chat.turn_end("m16"), TurnEnd::Unknown);
    let idle = A_ENDED + 500;
    // The old user rows are not evidence of a current send. In particular,
    // the previous idle time is not a substitute for one.
    assert_eq!(
        working_since(chat, AgentState::Idle, idle, &empty, &key()),
        None
    );
    use crate::wire::residence::Activity;
    all.apply_update_at(&key(), 0, Update::Activity(Activity::Idle), idle);
    let outbox = send_at(&all, SENT);
    all.apply_update_at(&key(), 0, Update::Activity(Activity::Busy), SENT + 100);
    let chat = all.of(&key()).unwrap();
    assert!(chat.in_turn());
    assert_eq!(
        working_since(chat, AgentState::Working, A_STARTED, &outbox, &key()),
        Some(SENT)
    );
    body["result"]["activity"] = json!("busy");
    body["result"]["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "messageId": "m17", "ordinal": 17, "role": "user", "createdAtMs": SENT + 400,
            "parts": [{"type": "text", "text": "Next"}]
        }));
    all.apply_test(
        &key(),
        Update::Page(page(&serde_json::to_vec(&body).unwrap()).unwrap()),
    );
    let chat = all.of(&key()).unwrap();
    assert_eq!(
        working_since(chat, AgentState::Working, A_STARTED, &empty, &key()),
        Some(SENT + 400)
    );
    assert_eq!(
        working_since(chat, AgentState::Working, B_STARTED, &empty, &key()),
        Some(B_STARTED)
    );
}

#[test]
fn a_steer_and_a_send_with_no_receipt_cannot_start_the_timer() {
    let all = held(&recorded());
    let chat = all.of(&key()).unwrap();
    let mut outbox = send_at(&all, SENT);
    outbox.sent[0].into_turn = true;
    assert_eq!(
        working_since(chat, AgentState::Idle, A_ENDED, &outbox, &key()),
        None
    );
    outbox.sent[0].into_turn = false;
    for state in [
        SendState::Unknown("Lost reply".into()),
        SendState::Unconfirmed,
    ] {
        outbox.sent[0].state = state;
        assert_eq!(
            working_since(chat, AgentState::Idle, A_ENDED, &outbox, &key()),
            None
        );
    }
}
