//! The records of replies that name no recipient, read beside the `ask`
//! calls' records. The record's shape is Prefrontal's for a `peer_send`
//! call, with made-up ids.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{
    AskCalls, Filed, MAX_CALLS, RETRY_AFTER, Recipient, recorded_call, replies::MAX_READS,
    unaddressed_reply,
};
use crate::wire::{
    tool_display::{self, Records},
    transcript::{Key, Part},
};

const AGENT: &str = "agent_0123456789abcdef";
const SENT: &str = "pm_0123456789abcdef";

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// Prefrontal's record of a reply that went to [`AGENT`] as [`SENT`].
fn sent_record() -> Value {
    json!({"durationMs": 281, "messageId": SENT, "outcome": "success", "state": "sent", "toAgent": AGENT})
}

/// A read that answered with `calls`, each call's key to its record.
fn answered(calls: Value) -> Records {
    let calls: serde_json::Map<String, Value> = calls
        .as_object()
        .unwrap()
        .iter()
        .map(|(call, record)| (call.clone(), json!({"detail": false, "record": record})))
        .collect();
    let body = json!({"result": {"calls": calls, "loadingWindowMs": 5000}});
    tool_display::records(&serde_json::to_vec(&body).unwrap()).unwrap()
}

/// Reads `call`'s record as a reply and applies `records`.
fn read(all: &mut AskCalls, call: &str, records: Result<Records, String>, now: Instant) {
    let asked = all
        .request_with_replies(&key(), &[], &[call], now)
        .expect("the reply is due");
    all.begin(&asked);
    all.apply(&asked, records, now);
}

fn part(value: Value) -> Part {
    serde_json::from_value(value).unwrap()
}

#[test]
fn only_an_ended_reply_that_names_nobody_has_its_record_read() {
    let call = |input: Value| {
        json!({"type": "tool", "tool": "peer_send", "callKey": "ck_reply", "input": input,
            "finishedAtMs": 2, "status": "completed"})
    };
    let reply = json!({"reply_to_pmid": "pm_1111111111111111", "message": "On it."});
    assert_eq!(
        unaddressed_reply(&part(call(reply.clone()))),
        Some("ck_reply")
    );
    assert_eq!(recorded_call(&part(call(reply.clone()))), Some("ck_reply"));
    // A send that names its recipient, or goes outside, says where it went.
    for named in [
        json!({"agent": "Milo"}),
        json!({"agent_id": AGENT}),
        json!({"external": {"session_id": "ses_outside"}}),
    ] {
        let mut input = reply.clone();
        input
            .as_object_mut()
            .unwrap()
            .extend(named.as_object().unwrap().clone());
        assert_eq!(
            unaddressed_reply(&part(call(input.clone()))),
            None,
            "{input}"
        );
    }
    // A send that answers nothing is no reply.
    for input in [
        json!({"message": "Hello."}),
        json!({"reply_to_pmid": "", "message": "Hello."}),
    ] {
        assert_eq!(
            unaddressed_reply(&part(call(input.clone()))),
            None,
            "{input}"
        );
    }
    // A refused, unanswered or running send has no record of a recipient,
    // and a call with no key has no record at all.
    let mut refused = call(reply.clone());
    refused["isError"] = true.into();
    refused["status"] = "error".into();
    let mut unanswered = call(reply.clone());
    unanswered["unanswered"] = "interrupted".into();
    let running = json!({"type": "tool", "tool": "peer_send", "callKey": "ck_reply", "input": reply,
        "startedAtMs": 1});
    let mut keyless = call(reply.clone());
    keyless.as_object_mut().unwrap().remove("callKey");
    for one in [refused, unanswered, running, keyless] {
        assert_eq!(unaddressed_reply(&part(one.clone())), None, "{one}");
    }
    // Without a row input, the whole arguments say it.
    let whole = json!({"type": "tool", "tool": "peer_send", "callKey": "ck_reply",
        "arguments": reply.to_string(), "finishedAtMs": 2});
    assert_eq!(unaddressed_reply(&part(whole)), Some("ck_reply"));
    // A saved page holds a send as when it ended and how long its reply
    // was, with neither the reply nor a status.
    let saved = json!({"type": "tool", "tool": "peer_send", "callKey": "ck_reply",
        "schemaPin": "tool:prefrontal:peer_send@1", "input": reply.clone(),
        "outputBytes": 31, "finishedAtMs": 2});
    assert_eq!(unaddressed_reply(&part(saved)), Some("ck_reply"));
    // Another tool is never read as a reply.
    let ask = json!({"type": "tool", "tool": "ask", "callKey": "ck_ask", "input": {"question": "Ship it?"}});
    assert_eq!(unaddressed_reply(&part(ask.clone())), None);
    assert_eq!(recorded_call(&part(ask)), Some("ck_ask"));
}

/// The `ask` calls and the replies go out in one read, ask calls first,
/// and never more than one read's worth of keys.
#[test]
fn replies_ride_the_ask_calls_read_within_its_bound() {
    let all = AskCalls::default();
    let now = Instant::now();
    let asked = all
        .request_with_replies(
            &key(),
            &["ck_ask_open", "ck_ask_done"],
            &["ck_reply", "ck_reply"],
            now,
        )
        .unwrap();
    assert_eq!(asked.calls, ["ck_ask_done", "ck_ask_open"]);
    assert_eq!(asked.replies, ["ck_reply"]);
    let params = asked.params().unwrap();
    assert_eq!(
        params,
        json!({"session": "alfonso:head", "callKeys": ["ck_ask_done", "ck_ask_open", "ck_reply"]})
    );
    // A chat with replies alone still reads them.
    let alone = all
        .request_with_replies(&key(), &[], &["ck_reply"], now)
        .unwrap();
    assert!(alone.calls.is_empty());
    assert_eq!(alone.replies, ["ck_reply"]);

    let asks: Vec<String> = (0..MAX_CALLS - 1)
        .map(|n| format!("ck_ask_{n:03}"))
        .collect();
    let asks: Vec<&str> = asks.iter().map(String::as_str).collect();
    let full = all
        .request_with_replies(&key(), &asks, &["ck_reply_a", "ck_reply_b"], now)
        .unwrap();
    assert_eq!(full.calls.len() + full.replies.len(), MAX_CALLS);
    assert_eq!(full.replies, ["ck_reply_a"]);
    assert!(full.params().is_ok());
}

/// The record says where the reply went and the id it was sent as; it is
/// read once, and then never asked for again.
#[test]
fn a_replys_record_names_its_recipient_once() {
    let mut all = AskCalls::default();
    let now = Instant::now();
    let asked = all
        .request_with_replies(&key(), &["ck_ask_open"], &["ck_reply"], now)
        .unwrap();
    all.begin(&asked);
    assert!(
        all.request_with_replies(&key(), &["ck_ask_open"], &["ck_reply"], now)
            .is_none(),
        "asked twice at once"
    );
    let records = answered(json!({"ck_reply": sent_record(), "ck_ask_open": {"askId": "ask_1"}}));
    assert_eq!(all.apply(&asked, Ok(records), now), None);
    let recipient = Recipient {
        agent: AGENT.into(),
        message: Some(SENT.into()),
    };
    assert_eq!(all.recipient(&key(), "ck_reply", None), Some(&recipient));
    assert_eq!(
        all.recipient(&key(), "ck_reply", Some(SENT)),
        Some(&recipient)
    );
    assert_eq!(
        all.filed(&key(), "ck_ask_open"),
        Some(&Filed::Ask("ask_1".into()))
    );
    // Nothing more is read while nothing changes.
    assert!(
        all.request_with_replies(&key(), &["ck_ask_open"], &["ck_reply"], now)
            .is_none()
    );
    assert!(
        all.request_with_replies(&key(), &[], &["ck_reply"], now + RETRY_AFTER * 10)
            .is_none()
    );
    // The record belongs to its own chat and call.
    let other: Key = (key().0, "another-chat".into());
    assert_eq!(all.recipient(&other, "ck_reply", None), None);
    assert_eq!(all.recipient(&key(), "ck_other", None), None);
    // A send whose own reply names another message is not the one the
    // record is of.
    assert_eq!(
        all.recipient(&key(), "ck_reply", Some("pm_9999999999999999")),
        None
    );
}

/// A message Prefrontal holds until its recipient is free has that
/// recipient all the same, and a record with no message id still names
/// where it went.
#[test]
fn a_held_reply_and_one_with_no_message_id_have_their_recipient() {
    for record in [
        json!({"messageId": SENT, "outcome": "success", "state": "held", "toAgent": AGENT}),
        json!({"outcome": "success", "state": "sent", "toAgent": AGENT}),
        json!({"messageId": null, "outcome": "success", "state": "sent", "toAgent": AGENT}),
    ] {
        let mut all = AskCalls::default();
        let now = Instant::now();
        read(
            &mut all,
            "ck_reply",
            Ok(answered(json!({"ck_reply": record.clone()}))),
            now,
        );
        let found = all.recipient(&key(), "ck_reply", Some(SENT));
        assert_eq!(found.map(|r| r.agent.as_str()), Some(AGENT), "{record}");
    }
}

/// A record that is refused, incomplete or not what a send writes names
/// nobody, and is not asked for again.
#[test]
fn a_record_that_confirms_less_names_nobody() {
    let with = |change: Value| {
        let mut record = sent_record();
        for (name, value) in change.as_object().unwrap() {
            if *value == "<absent>" {
                record.as_object_mut().unwrap().remove(name);
            } else {
                record[name.as_str()] = value.clone();
            }
        }
        record
    };
    for record in [
        with(json!({"outcome": "error"})),
        with(json!({"outcome": "<absent>"})),
        with(json!({"state": "failed"})),
        with(json!({"state": "<absent>"})),
        // An outside session has no Alfonso to name.
        with(json!({"toAgent": "<absent>"})),
        with(json!({"toAgent": ""})),
        with(json!({"toAgent": 7})),
        with(json!({"messageId": 7})),
        with(json!({"messageId": "not a message id"})),
        with(json!({"messageId": "pm_"})),
        json!({"askId": "ask_1"}),
        json!("sent"),
    ] {
        let mut all = AskCalls::default();
        let now = Instant::now();
        read(
            &mut all,
            "ck_reply",
            Ok(answered(json!({"ck_reply": record.clone()}))),
            now,
        );
        assert_eq!(all.recipient(&key(), "ck_reply", None), None, "{record}");
        assert!(
            all.request_with_replies(&key(), &[], &["ck_reply"], now + RETRY_AFTER)
                .is_none(),
            "{record} was asked for again"
        );
    }
}

/// A record for a call that wasn't asked about, or for another chat's
/// call, is nobody's recipient here.
#[test]
fn records_the_read_did_not_ask_for_are_left_alone() {
    let mut all = AskCalls::default();
    let now = Instant::now();
    read(
        &mut all,
        "ck_reply",
        Ok(answered(
            json!({"ck_reply": sent_record(), "ck_foreign": sent_record()}),
        )),
        now,
    );
    assert!(all.recipient(&key(), "ck_reply", None).is_some());
    assert_eq!(all.recipient(&key(), "ck_foreign", None), None);
    assert!(
        all.request_with_replies(&key(), &[], &["ck_foreign"], now)
            .is_some(),
        "an unasked record settled a call"
    );
}

/// A missing record is asked for again after the loading window, and a
/// failed read after a pause; after [`MAX_READS`] misses a reply is taken
/// as having no record and never asked for again. A record that lands
/// before then settles it.
#[test]
fn a_missing_record_is_asked_for_a_few_times_then_never_again() {
    let mut all = AskCalls::default();
    let mut now = Instant::now();
    let window = Duration::from_secs(5);
    for miss in 1..MAX_READS {
        let asked = all
            .request_with_replies(&key(), &[], &["ck_reply"], now)
            .unwrap();
        all.begin(&asked);
        let (result, wait) = if miss % 2 == 1 {
            (Ok(answered(json!({}))), window)
        } else {
            (Err("Chat Views didn't answer in time".into()), RETRY_AFTER)
        };
        assert_eq!(all.apply(&asked, result, now), Some(wait), "miss {miss}");
        assert!(
            all.request_with_replies(
                &key(),
                &[],
                &["ck_reply"],
                now + wait - Duration::from_millis(1)
            )
            .is_none(),
            "asked again before the pause"
        );
        now += wait;
    }
    let asked = all
        .request_with_replies(&key(), &[], &["ck_reply"], now)
        .unwrap();
    all.begin(&asked);
    assert_eq!(all.apply(&asked, Ok(answered(json!({}))), now), None);
    assert_eq!(all.recipient(&key(), "ck_reply", None), None);
    assert!(
        all.request_with_replies(&key(), &[], &["ck_reply"], now + RETRY_AFTER * 100)
            .is_none()
    );

    // A late record, read on the second try, still names the recipient.
    let mut all = AskCalls::default();
    let now = Instant::now();
    read(&mut all, "ck_reply", Ok(answered(json!({}))), now);
    assert_eq!(all.recipient(&key(), "ck_reply", None), None);
    read(
        &mut all,
        "ck_reply",
        Ok(answered(json!({"ck_reply": sent_record()}))),
        now + window,
    );
    assert_eq!(
        all.recipient(&key(), "ck_reply", None)
            .map(|r| r.agent.as_str()),
        Some(AGENT)
    );
}

/// A chat cut short keeps only the replies it still holds, and one let go
/// or read elsewhere keeps none; a read that lands after either applies
/// nothing.
#[test]
fn a_cut_or_forgotten_chat_drops_its_replies() {
    let mut all = AskCalls::default();
    let now = Instant::now();
    let other: Key = (key().0, "another-chat".into());
    for chat in [key(), other.clone()] {
        let asked = all
            .request_with_replies(&chat, &[], &["ck_kept", "ck_cut"], now)
            .unwrap();
        all.begin(&asked);
        all.apply(
            &asked,
            Ok(answered(
                json!({"ck_kept": sent_record(), "ck_cut": sent_record()}),
            )),
            now,
        );
    }
    let reading = all
        .request_with_replies(&key(), &[], &["ck_late"], now)
        .unwrap();
    all.begin(&reading);
    all.retain_calls(&key(), &HashSet::from(["ck_kept"]));
    assert!(all.recipient(&key(), "ck_kept", None).is_some());
    assert_eq!(all.recipient(&key(), "ck_cut", None), None);
    let mut late = reading.clone();
    assert!(!all.drop_stale(&mut late), "a cut call is still read");
    assert!(late.replies.is_empty());

    all.forget_chat(&key());
    assert_eq!(all.recipient(&key(), "ck_kept", None), None);
    assert!(
        all.request_with_replies(&key(), &[], &["ck_kept"], now)
            .is_some()
    );
    assert!(all.recipient(&other, "ck_cut", None).is_some());
}
