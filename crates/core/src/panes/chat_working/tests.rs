//! The working line's start, replayed over Occipital's recorded newest page
//! `phone-reader-reply-method-v5/14-newest-page-turn-ends`: a chat whose
//! last turn began with the person's message `m13`, written at 13,000 ms,
//! and ended with the reply `m16`, written at 16,000 ms, which the reader
//! lists among its turn ends.

use super::*;
use crate::wire::outbox;
use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Answer, Taken};
use serde_json::json;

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

/// A chat as its list tells it.
struct Told {
    sample: Sample,
    held: Held,
    now: Now,
}

impl Told {
    fn of(page: &Value) -> Self {
        let sample = Sample::of_page(page);
        let mut held = Held::new();
        assert_eq!(held.opened(&sample.opening()), Taken::Done);
        let mut now = Now::new();
        // The app hears that the chat is idle as its list opens.
        now.take(&held, &held.runs(View::Full), Some(A_ENDED));
        Self { sample, held, now }
    }

    fn hears(&mut self, answer: &Answer, received: i64) {
        assert_eq!(self.held.noticed(answer), Taken::Done);
        let runs = self.held.runs(View::Full);
        self.now.take(&self.held, &runs, Some(received));
    }

    fn since(&self, state: AgentState, since: i64, outbox: &Outbox) -> Option<i64> {
        working_since((&self.held, &self.now), state, since, outbox, &key())
    }
}

fn recorded() -> Value {
    serde_json::from_slice(RECORDED).unwrap()
}

fn send_at(at: i64) -> Outbox {
    let mut outbox = Outbox::default();
    let sent = outbox::new_sent("a", &key(), "Next".into(), Vec::new(), at, false, None);
    outbox.sent.push(sent);
    outbox
}

#[test]
fn a_send_counts_from_when_it_was_sent_until_the_runner_reports_its_turn() {
    let chat = Told::of(&recorded());
    // The fleet row hasn't caught up: it still says the Alfonso works, since
    // the turn that ended began.
    let stale = (AgentState::Working, A_STARTED);
    let none = Outbox::default();
    assert_eq!(
        chat.since(stale.0, stale.1, &none),
        None,
        "a start older than the turn's end is never used"
    );
    let outbox = send_at(SENT);
    assert_eq!(
        chat.since(stale.0, stale.1, &outbox),
        Some(SENT),
        "before the runner reports the new turn, it counts from the send"
    );
    assert_eq!(
        chat.since(AgentState::Working, B_STARTED, &outbox),
        Some(B_STARTED),
        "once the runner reports the new turn, it counts from its start"
    );
    // The fleet row that saw the turn end says the Alfonso is idle since.
    assert_eq!(
        chat.since(AgentState::Idle, A_ENDED + 500, &outbox),
        Some(SENT)
    );
    assert_eq!(chat.since(AgentState::Idle, A_ENDED + 500, &none), None);
}

#[test]
fn a_send_that_failed_or_went_to_another_chat_starts_nothing() {
    let chat = Told::of(&recorded());
    let mut refused = send_at(SENT);
    refused.sent[0].state = SendState::HostRefused(None);
    assert_eq!(chat.since(AgentState::Idle, A_ENDED, &refused), None);
    let elsewhere = send_at(SENT);
    let other: Key = ("broca".into(), "another".into());
    assert_eq!(
        working_since(
            (&chat.held, &chat.now),
            AgentState::Idle,
            A_ENDED,
            &elsewhere,
            &other
        ),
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
    let chat = Told::of(&recorded);
    assert_eq!(
        chat.since(AgentState::Working, A_STARTED, &Outbox::default()),
        Some(SENT + 400)
    );
}

#[test]
fn a_send_queued_behind_the_last_turn_counts_from_that_turns_end() {
    let chat = Told::of(&recorded());
    let queued = send_at(A_STARTED + 1_000);
    assert_eq!(
        chat.since(AgentState::Working, A_STARTED, &queued),
        Some(A_ENDED)
    );
}

#[test]
fn an_idle_chat_never_restarts_the_old_timer() {
    let mut chat = Told::of(&recorded());
    let empty = Outbox::default();
    let idle = A_ENDED + 500;
    // The old user rows are not evidence of a current send. In particular,
    // the previous idle time is not a substitute for one.
    assert_eq!(chat.since(AgentState::Idle, idle, &empty), None);
    let answer = chat.sample.stands(json!({"activity": {"state": "idle"}}));
    chat.hears(&answer, idle);
    let outbox = send_at(SENT);
    let answer = chat.sample.stands(json!({"activity": {"state": "busy"}}));
    chat.hears(&answer, SENT + 100);
    assert!(chat.now.in_turn());
    assert_eq!(
        chat.since(AgentState::Working, A_STARTED, &outbox),
        Some(SENT)
    );
    let next = json!({
        "messageId": "m17", "ordinal": 17, "role": "user", "createdAtMs": SENT + 400,
        "parts": [{"type": "text", "text": "Next"}]
    });
    let answer = chat.sample.stores(&[next]);
    chat.hears(&answer, SENT + 500);
    assert_eq!(
        chat.since(AgentState::Working, A_STARTED, &empty),
        Some(SENT + 400)
    );
    assert_eq!(
        chat.since(AgentState::Working, B_STARTED, &empty),
        Some(B_STARTED)
    );
}

#[test]
fn a_steer_and_a_send_with_no_receipt_cannot_start_the_timer() {
    let chat = Told::of(&recorded());
    let mut outbox = send_at(SENT);
    outbox.sent[0].into_turn = true;
    assert_eq!(chat.since(AgentState::Idle, A_ENDED, &outbox), None);
    outbox.sent[0].into_turn = false;
    for state in [
        SendState::Unknown("Lost reply".into()),
        SendState::Unconfirmed,
    ] {
        outbox.sent[0].state = state;
        assert_eq!(chat.since(AgentState::Idle, A_ENDED, &outbox), None);
    }
}
