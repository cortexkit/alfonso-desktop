//! A message refused because the program its chat runs in isn't installed,
//! or doesn't work: it stays unsent with its words, survives a restart of
//! the app, and goes again only on a press, under a new id.

use super::*;
use crate::wire::transcript::QueuedSend;

fn refusal(body: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(serde_json::from_str(body).unwrap()))
}

const MISSING: &str = fixture!("harness-install-made-up/send-refused-not-installed.reply.json");
const BROKEN: &str = fixture!("harness-install-made-up/send-refused-broken.reply.json");

#[test]
fn a_program_switched_off_while_waiting_does_not_trigger_a_retry() {
    let entry =
        serde_json::from_str(fixture!("chat-list-queued-refusals-v1-pretag/off.json")).unwrap();
    let mut queued = QueuedSend::of_entry(&entry).unwrap();
    let mut sent = Sent::for_test("hello", SendState::Taken);
    assert_eq!(end_queued(&mut sent, &queued, 5), None);
    assert!(matches!(sent.state, SendState::NeedsProgram(ref needs) if needs.switched_off));
    assert!(sent.waiting.is_none());
    queued.cause = None;
    assert!(NeedsProgram::queued(&queued).is_none());
    queued.cause = Some("switched_off".into());
    queued.reason = Some("error".into());
    assert!(NeedsProgram::queued(&queued).is_none());
}

#[test]
fn a_switched_off_program_is_not_a_broken_installation() {
    let mut body: serde_json::Value = serde_json::from_str(BROKEN).unwrap();
    body["detail"]["cause"] = "switched_off".into();
    let direct = outcome(refusal(&body.to_string()));
    assert!(matches!(direct, SendState::NeedsProgram(ref needs) if needs.switched_off));
    let entry = serde_json::from_value(serde_json::json!({
        "clientMessageId": "client-1", "state": "unsent", "reason": "error",
        "runnerCode": "harness_broken", "cause": "switched_off"
    }))
    .unwrap();
    let mut sent = Sent::for_test("Look at the doc", SendState::Held);
    assert_eq!(end_queued(&mut sent, &entry, 5), None);
    assert!(matches!(sent.state, SendState::NeedsProgram(ref needs) if needs.switched_off));
}

fn needs(broken: bool, reason: &str) -> SendState {
    SendState::NeedsProgram(NeedsProgram {
        switched_off: false,
        broken,
        reason: Some(reason.into()),
    })
}

#[test]
fn a_refusal_over_the_program_keeps_the_message_for_a_press() {
    for (body, state) in [
        (
            MISSING,
            needs(false, "Claude Code isn't installed on this computer."),
        ),
        (
            BROKEN,
            needs(true, "Claude Code 2.1.9 stalls before the first reply."),
        ),
    ] {
        assert_eq!(outcome(refusal(body)), state);
        let mut outbox = Outbox::default();
        let sent = Sent::for_test("Look at the doc", SendState::Sending);
        let id = sent.id.clone();
        let delivery = sent.recorded_delivery(refusal(body));
        outbox.sent.push(sent);
        outbox.apply_delivery(&id, delivery);
        let held = outbox.get(&id).unwrap();
        assert_eq!(held.state, state);
        assert!(held.waiting.is_none(), "the app sends it no more by itself");

        // The drafts file keeps it as it stands.
        let file = serde_json::to_vec(&outbox.kept()).unwrap();
        let saved: std::collections::BTreeMap<String, Vec<SavedMessage>> =
            serde_json::from_slice(&file).unwrap();
        let mut opened = Outbox::default();
        opened.restore_kept("a", &saved["a"], "Alfonso closed");
        assert_eq!(opened.get(&id).unwrap().state, state);

        let again = opened.retry(&id).unwrap();
        assert_ne!(again, id, "the runner refused the first id for good");
        let sending = opened.get(&again).unwrap();
        assert_eq!(sending.state, SendState::Sending);
        assert_eq!(sending.text, "Look at the doc");
        assert_eq!(opened.retry(&again), None, "one press, one message");
    }
}

/// A refusal over the program can also end a message Occipital held while
/// the runner was restarting.
#[test]
fn a_message_held_during_a_restart_can_end_the_same_way() {
    for (code, broken) in [("harness_not_installed", false), ("harness_broken", true)] {
        let entry: QueuedSend = serde_json::from_value(serde_json::json!({
            "clientMessageId": "client-1",
            "state": "unsent",
            "reason": "error",
            "runnerCode": code,
        }))
        .unwrap();
        let mut sent = Sent::for_test("Look at the doc", SendState::Held);
        assert_eq!(end_queued(&mut sent, &entry, 5), None);
        assert_eq!(
            sent.state,
            SendState::NeedsProgram(NeedsProgram {
                switched_off: false,
                broken,
                reason: None
            })
        );
        assert_eq!(sent.not_before, None);
    }
}
