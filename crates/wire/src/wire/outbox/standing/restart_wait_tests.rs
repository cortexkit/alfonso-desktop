use super::super::{Outbox, outcome};
use super::*;
use crate::wire::transcript::QueuedSend;
use serde_json::{Value, json};

const RECEIPT: &[u8] = fixture_bytes!("phone-reader-send-awaits-v2/01-send-restarting.json");
const RESTARTING: &[u8] = fixture_bytes!("phone-reader-send-awaits-v2/02-page-restarting.json");
const STARTED: &[u8] = fixture_bytes!("phone-reader-send-awaits-v2/03-page-started.json");
const LINE: &str = "The runner is restarting. Your message will start when it’s ready.";

/// The sends that a recorded page lists.
fn queued(bytes: &[u8]) -> Vec<Value> {
    let body: Value = serde_json::from_slice(bytes).unwrap();
    body["result"]["queuedSends"].as_array().unwrap().clone()
}

fn entry(row: &Value) -> QueuedSend {
    serde_json::from_value(row.clone()).unwrap()
}

fn sent(state: SendState) -> Sent {
    let mut sent = Sent::for_test("Is the release ready?", state);
    sent.id = "c-first".into();
    sent
}

/// How `sent` stands where `entry` says how far it is, and `behind` is the turn
/// that runs.
fn stands_with(sent: &Sent, entry: Option<&QueuedSend>, behind: Option<&Behind>) -> Standing {
    let waits =
        entry.and_then(|entry| entry.waits("Abel", 0, Zone::Local, sentences::Language::English));
    standing_behind(
        sent,
        (behind, waits.as_ref()),
        "Abel",
        Computers {
            moved_to: || None,
            serving: None,
            naming: Default::default(),
        },
        |_| "12:00".into(),
        (0, || 0),
        Zone::Local,
    )
}

fn seen(sent: &Sent, entry: &QueuedSend) -> Standing {
    stands_with(sent, Some(entry), None)
}

fn ordinary(sent: &Sent) -> Standing {
    stands_with(sent, None, None)
}

#[test]
fn the_sending_computer_shows_the_account_wait_instead_of_a_turn() {
    for (recorded, line) in [
        (
            fixture!("chat-list-account-wait-v1/limit.json"),
            "Waiting for the Fonso’s account. Trying again at 00:33.",
        ),
        (
            fixture!("chat-list-account-wait-v1/sign-in.json"),
            "Waiting for you to sign in to “person@example.invalid”.",
        ),
    ] {
        let answer: Value = serde_json::from_str(recorded).unwrap();
        let row = answer["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "c-1")
            .unwrap();
        let mut queued = row["content"].clone();
        queued["clientMessageId"] = row["id"].clone();
        let mut sent = sent(SendState::Taken);
        sent.id = "c-1".into();
        let waits =
            entry(&queued).waits("Abel", 1_000_000, Zone::Utc, sentences::Language::English);
        let shown = standing_behind(
            &sent,
            (None, waits.as_ref()),
            "Abel",
            Computers {
                moved_to: || None,
                serving: None,
                naming: Default::default(),
            },
            |_| "00:16".into(),
            (1_000_000, || 1_000_000),
            Zone::Utc,
        );
        assert_eq!(shown.line, line);
        assert!(!shown.try_now && !shown.try_again);
    }
}

/// The person sent it, and then let the Fonso sleep until they wake it. Written
/// by hand from Chat Views' description, which has no recording yet.
#[test]
fn a_message_held_for_a_sleeping_fonso_says_when_it_goes_on() {
    let entry = entry(&json!({
        "clientMessageId": "c-first", "state": "queued",
        "held": {"sinceMs": 1_000, "untilMs": 601_000},
        "awaits": {"party": "person", "reason": "agent_asleep", "sinceMs": 5_000},
    }));
    assert_eq!(entry.wait_words(sentences::Language::English), None);
    let words = entry.sleep_words("Abel", sentences::Language::English);
    assert_eq!(words.as_deref(), Some("This waits until Abel wakes up."));
    let mut held = sent(SendState::Held);
    assert_eq!(seen(&held, &entry).line, "This waits until Abel wakes up.");
    assert_eq!(ordinary(&held).line, "Sending\u{2026}");
    // One that was meant for a turn is in none while Chat Views holds it.
    held.into_turn = true;
    assert_eq!(seen(&held, &entry).line, "This waits until Abel wakes up.");
}

/// Whether the app still holds a message or Chat Views has taken it, a person reads
/// the same line and the same reason under it. Only the choices differ: the app
/// has nothing to send again once Chat Views has it. Chat Views recorded four of
/// the waits; the others are the same entries with another cause.
#[test]
fn a_message_that_chat_views_holds_reads_as_one_that_the_app_holds() {
    let backup = fixture!("chat-list-holds-v1/from-the-backup.json");
    let sign_in = fixture!("chat-list-holds-v1/paused-for-a-sign-in.json");
    let limit = fixture!("chat-list-holds-v1/paused-at-a-limit.json");
    let vault = fixture!("chat-list-holds-v1/locked-vault.json");
    let mut lines = std::collections::BTreeSet::new();
    for (recorded, cause) in [
        (backup, Some("needs_folder")),
        (backup, Some("still_used")),
        (backup, Some("failing")),
        (backup, Some("restoring")),
        (sign_in, Some("auth_required")),
        (sign_in, Some("spend_limit")),
        (sign_in, Some("spend_check")),
        (sign_in, Some("tool_held")),
        (limit, Some("account_limit")),
        (vault, None),
    ] {
        let mut recorded: Value = serde_json::from_str(recorded).unwrap();
        let mut listed = recorded["entries"][0].take();
        let awaits = &mut listed["content"]["awaits"];
        if let Some(cause) = cause {
            awaits["cause"] = json!(cause);
        }
        // What the runner answers the app for the same.
        let mut refusal = subc_protocol::ErrorBody::new("runner_refused", "for the log");
        refusal.detail = Some(json!({
            "class": "transient", "runnerCode": awaits["reason"], "cause": cause,
            "path": awaits["path"],
        }));
        let held = QueuedSend::of_entry(&serde_json::from_value(listed).unwrap()).unwrap();
        let there = seen(&sent(SendState::Held), &held);

        let message = sent(SendState::Sending);
        let delivery = message.recorded_delivery(Err(subc_client_rs::CallError::Module(refusal)));
        let mut outbox = Outbox::default();
        outbox.sent.push(message);
        outbox.apply_delivery("c-first", delivery);
        outbox.due_retries_at(0., 0);
        outbox.due_retries_at(6., 0);
        let here = ordinary(&outbox.sent[0]);

        assert!(here.reason.is_some(), "{cause:?}");
        assert_eq!(
            (&there.line, &there.reason, there.tone, there.floats),
            (&here.line, &here.reason, here.tone, here.floats),
            "{cause:?}"
        );
        assert_eq!(there.choices().count(), 0, "{cause:?}");
        assert_eq!((there.press, &there.tip), (None, &None));
        lines.insert(there.line);
    }
    assert_eq!(lines.len(), 3, "{lines:?}");
}

#[test]
fn queued_restart_standing_also_follows_a_third_party_runner_update() {
    let receipt = fixture_bytes!("phone-reader-send-awaits-v2/04-send-updating-thalamus.json");
    let page = fixture_bytes!("phone-reader-send-awaits-v2/05-page-updating-thalamus.json");
    let message = sent(outcome(Ok(receipt.to_vec())));
    assert_eq!(message.state, SendState::Taken);
    let rows = queued(page);
    assert_eq!(rows.len(), 1);
    let waiting = entry(&rows[0]);
    let wait = waiting.awaits.as_ref().unwrap();
    assert_eq!(
        (wait.since_ms, wait.deadline_ms),
        (1_000_500, Some(1_660_000))
    );
    assert_eq!(seen(&message, &waiting).line, LINE);
}

#[test]
fn queued_restart_standing_follows_the_first_accepted_send() {
    let mut sent = sent(SendState::Sending);
    let waiting = entry(&queued(RESTARTING)[0]);
    let wait = waiting.awaits.as_ref().unwrap();
    assert_eq!(waiting.client_message_id, sent.id);
    assert_eq!(wait.since_ms, 1_797_191_953_751);
    assert_eq!(wait.deadline_ms, Some(1_797_192_103_748));
    assert_eq!(seen(&sent, &waiting), ordinary(&sent));

    // What the message waits for can be known before the receipt is here: the
    // accepted line then says it at once.
    sent.state = outcome(Ok(RECEIPT.to_vec()));
    assert_eq!(sent.state, SendState::Taken);
    let turn = Behind {
        name: "Abel".into(),
        send_now: true,
    };
    for behind in [None, Some(&turn)] {
        let mut expected = stands_with(&sent, None, behind);
        assert_eq!(expected.send_now, behind.is_some());
        assert_eq!(expected.tone, Tone::Quiet);
        expected.line = LINE.into();
        assert_eq!(stands_with(&sent, Some(&waiting), behind), expected);
    }

    let started = entry(&queued(STARTED)[0]);
    assert_eq!(started.client_message_id, sent.id);
    assert_eq!(started.state, "queued");
    assert!(started.awaits.is_none());
    assert_eq!(seen(&sent, &started), ordinary(&sent));
}

/// The same wait for the Credential Vault, which the Fonso's keys come from.
#[test]
fn a_message_that_waits_for_the_vault_names_it() {
    let mut row = queued(RESTARTING)[0].clone();
    row["awaits"]["reason"] = json!("credential_vault_unavailable");
    assert_eq!(
        seen(&sent(SendState::Taken), &entry(&row)).line,
        "The Credential Vault on the Fonso’s computer can’t be reached right now. Your message \
         will start when it’s back."
    );
}

#[test]
fn queued_restart_standing_ignores_whatever_is_no_wait_for_a_runner() {
    let sent = sent(SendState::Taken);
    let recorded = &queued(RESTARTING)[0];
    for (label, field, value) in [
        ("unsent", "state", json!("unsent")),
        ("unconfirmed", "state", json!("unknown")),
        ("future state", "state", json!("future")),
        ("held", "held", json!({"sinceMs": 0, "untilMs": 1})),
        (
            "invalid wait",
            "awaits",
            json!({"party":"runner", "reason":"runner_restart"}),
        ),
        ("null wait", "awaits", Value::Null),
    ] {
        let mut row = recorded.clone();
        row[field] = value;
        assert_eq!(seen(&sent, &entry(&row)), ordinary(&sent), "{label}");
    }
    for (field, value) in [("party", "caller"), ("reason", "future_reason")] {
        let mut row = recorded.clone();
        row["awaits"][field] = json!(value);
        assert_eq!(seen(&sent, &entry(&row)), ordinary(&sent), "{value}");
    }
}

#[test]
fn queued_restart_standing_preserves_promotion_steer_and_failure_feedback() {
    let waiting = entry(&queued(RESTARTING)[0]);
    let mut sent = sent(SendState::Taken);
    for promote in [
        Promote::Moving("request".into()),
        Promote::Done(Promoted::Promoted),
        Promote::Done(Promoted::Delivered),
        Promote::Done(Promoted::NotQueued),
        Promote::Done(Promoted::NoActiveRun),
        Promote::Failed {
            reason: "The turn changed".into(),
            request: None,
            again: true,
        },
    ] {
        sent.promote = promote;
        assert_eq!(seen(&sent, &waiting), ordinary(&sent), "{:?}", sent.promote);
    }
    sent.promote = Promote::Not;
    sent.steer = true;
    sent.into_turn = true;
    assert_eq!(seen(&sent, &waiting).line, "Adding to this turn");
    sent.steer = false;
    sent.into_turn = false;
    for state in [SendState::NotSent("refused".into()), SendState::Unconfirmed] {
        sent.state = state;
        assert_eq!(seen(&sent, &waiting), ordinary(&sent), "{:?}", sent.state);
    }
    // Chat Views holds the message itself until its chat can take it, so what the
    // chat waits for is why it isn't on its way.
    sent.state = SendState::Held;
    assert_eq!(seen(&sent, &waiting).line, LINE);
}
