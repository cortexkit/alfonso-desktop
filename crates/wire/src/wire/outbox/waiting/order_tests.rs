//! The messages of one chat arrive in the order they were written, also when
//! Occipital couldn't take the first ones for now.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{Outbox, SendState, Sent, moving::MoveReaders};

const WITHDRAWN: &str =
    fixture!("phone-reader-catalog-withdrawn-v1/01-send-refused-withdrawn.json");
const MINUTE: i64 = 60_000;

fn refused(code: &str, detail: Value) -> Result<Vec<u8>, CallError> {
    let mut body = subc_protocol::ErrorBody::new(code, "refused");
    body.detail = Some(detail);
    Err(CallError::Module(body))
}

fn withdrawn() -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(serde_json::from_str(WITHDRAWN).unwrap()))
}

fn taken() -> Result<Vec<u8>, CallError> {
    Ok(json!({"result": {"ok": true}}).to_string().into_bytes())
}

/// The person writes message `id` to the chat of `agent`, and its press is
/// let through.
fn write_to(outbox: &mut Outbox, agent: &str, id: &str) {
    let mut sent = Sent::for_test(id, SendState::Sending);
    (sent.id, sent.agent) = (id.into(), agent.into());
    outbox.enqueue(sent);
    outbox.ready(id);
}

fn write(outbox: &mut Outbox, id: &str) {
    write_to(outbox, "a", id);
}

/// The messages that leave at `now` and Unix millisecond `wall`, in order.
fn leave(outbox: &mut Outbox, now: f64, wall: i64) -> Vec<String> {
    outbox.due_retries_at(now, wall);
    let mut left = Vec::new();
    for agent in ["a", "b"] {
        while let Some(id) = outbox
            .advance(agent, now, MoveReaders::default(), |_| None)
            .send
        {
            left.push(id);
        }
    }
    left
}

fn answer(outbox: &mut Outbox, id: &str, result: Result<Vec<u8>, CallError>, wall: i64) {
    let sent = outbox.get(id).expect("message is kept");
    outbox.apply_delivery_at(id, sent.recorded_delivery(result), wall);
}

/// Two messages, both refused for now, the second one 30 seconds later.
fn two_refused(wall: i64) -> Outbox {
    let mut outbox = Outbox::default();
    write(&mut outbox, "do a");
    assert_eq!(leave(&mut outbox, 0., wall), ["do a"]);
    // Written before the first one has its answer, so it leaves, too.
    write(&mut outbox, "no, b");
    assert_eq!(leave(&mut outbox, 1., wall), ["no, b"]);
    answer(&mut outbox, "do a", withdrawn(), wall);
    leave(&mut outbox, 2., wall);
    answer(&mut outbox, "no, b", withdrawn(), wall + MINUTE / 2);
    assert_eq!(leave(&mut outbox, 3., wall), [""; 0]);
    outbox
}

#[test]
fn a_later_message_goes_only_once_the_first_one_was_taken() {
    let wall = super::super::now_ms();
    let mut outbox = two_refused(wall);
    // Long after both of their own waits, only the first one is tried.
    for now in [40., 80., 120.] {
        assert_eq!(leave(&mut outbox, now, wall), ["do a"], "at {now}");
        assert_eq!(leave(&mut outbox, now + 1., wall), [""; 0], "at {now}");
        answer(&mut outbox, "do a", withdrawn(), wall);
        leave(&mut outbox, now + 2., wall);
    }
    assert_eq!(leave(&mut outbox, 160., wall), ["do a"]);
    answer(&mut outbox, "do a", taken(), wall);
    assert_eq!(leave(&mut outbox, 160.1, wall), ["no, b"], "at once");
}

#[test]
fn a_new_message_tries_the_first_one_at_once_and_goes_after_it() {
    let wall = super::super::now_ms();
    let mut outbox = two_refused(wall);
    write(&mut outbox, "and c");
    assert!(outbox.get("and c").unwrap().resends(), "it waits, too");
    for id in ["do a", "no, b", "and c"] {
        assert_eq!(leave(&mut outbox, 4., wall), [id]);
        answer(&mut outbox, id, taken(), wall);
    }

    // The list is still no good: the new message says what the first one
    // waits for, and doesn't try by itself.
    let mut outbox = two_refused(wall);
    write(&mut outbox, "and c");
    assert_eq!(leave(&mut outbox, 4., wall), ["do a"]);
    answer(&mut outbox, "do a", withdrawn(), wall);
    assert_eq!(leave(&mut outbox, 5., wall), [""; 0]);
    let (first, new) = (outbox.get("do a").unwrap(), outbox.get("and c").unwrap());
    assert_eq!(new.model_list, first.model_list);
    assert_eq!(new.state, first.state);
    assert!(outbox.due_retries_at(6., wall).next.is_some());
}

/// The first message was refused until its account is free in three hours, and
/// the person writes another, perhaps after picking another model: the first
/// one is tried now, not in three hours.
#[test]
fn a_new_message_doesnt_wait_for_a_time_the_first_one_was_given() {
    let wall = super::super::now_ms();
    let three_hours = 3 * 60 * MINUTE;
    let limit = || {
        refused(
            "runner_refused",
            json!({"class": "transient", "runnerCode": "account_limit_exhausted",
                   "retryAfterMs": three_hours}),
        )
    };
    let mut outbox = Outbox::default();
    write(&mut outbox, "first");
    leave(&mut outbox, 0., wall);
    answer(&mut outbox, "first", limit(), wall);
    assert_eq!(leave(&mut outbox, 60., wall + MINUTE), [""; 0]);
    write(&mut outbox, "second");
    assert_eq!(leave(&mut outbox, 61., wall + MINUTE), ["first"]);
    // Refused again: both wait for the time it names, and neither ends
    // before it.
    answer(&mut outbox, "first", limit(), wall + MINUTE);
    assert_eq!(leave(&mut outbox, 62., wall + MINUTE), [""; 0]);
    assert_eq!(leave(&mut outbox, 3_000., wall + 50 * MINUTE), [""; 0]);
    assert!(outbox.get("second").unwrap().resends());
    let wall = wall + MINUTE + three_hours;
    assert_eq!(leave(&mut outbox, 10_900., wall), ["first"]);
    answer(&mut outbox, "first", taken(), wall);
    assert_eq!(leave(&mut outbox, 10_901., wall), ["second"]);
}

#[test]
fn a_first_message_that_ends_or_is_deleted_lets_the_next_one_go() {
    let wall = super::super::now_ms();
    let mut outbox = two_refused(wall);
    // Ten minutes after its first refusal the first one ends; the second one
    // was refused half a minute later and still has its own time.
    let left = leave(&mut outbox, 601., wall + 10 * MINUTE);
    assert_eq!(left, ["no, b"]);
    assert!(!outbox.get("do a").unwrap().resends());

    let mut outbox = two_refused(wall);
    outbox.discard("do a");
    assert_eq!(leave(&mut outbox, 4., wall), ["no, b"]);
}

#[test]
fn a_waiting_message_holds_back_no_other_chat() {
    let wall = super::super::now_ms();
    let mut outbox = two_refused(wall);
    write_to(&mut outbox, "b", "to another");
    assert_eq!(leave(&mut outbox, 4., wall), ["to another"]);
}
