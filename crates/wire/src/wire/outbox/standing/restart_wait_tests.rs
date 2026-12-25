use super::super::{Readable, outcome};
use super::*;
use crate::wire::residence::Activity;
use crate::wire::transcript::{Sender, Transcripts, Update, page, queued_notice};
use serde_json::{Value, json};

const RECEIPT: &[u8] = fixture_bytes!("phone-reader-send-awaits-v2/01-send-restarting.json");
const RESTARTING: &[u8] = fixture_bytes!("phone-reader-send-awaits-v2/02-page-restarting.json");
const STARTED: &[u8] = fixture_bytes!("phone-reader-send-awaits-v2/03-page-started.json");
const LINE: &str = "The runner is restarting. Your message will start when it’s ready.";

fn chat() -> (Key, Transcripts) {
    let key = ("broca".into(), "ses_head".into());
    let mut chats = Transcripts::default();
    chats.apply_test(&key, Update::Page(page(RESTARTING).unwrap()));
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    chats.apply_test(
        &key,
        Update::Sender(Sender {
            modes: vec!["steer".into()],
            promote: true,
            ..Sender::default()
        }),
    );
    (key, chats)
}

fn sent(key: &Key, state: SendState) -> Sent {
    let mut sent = Sent::for_test("Is the release ready?", state);
    sent.id = "c-first".into();
    (sent.harness, sent.session) = key.clone();
    sent
}

fn seen(sent: &Sent, key: &Key, chat: &Transcript) -> Standing {
    standing_in_chat(
        sent,
        Some((key, chat)),
        "Abel",
        Computers {
            moved_to: || None,
            serving: None,
        },
        |_| "12:00".into(),
        (0, || 0),
        Zone::Local,
    )
}

fn ordinary(sent: &Sent, chat: &Transcript) -> Standing {
    standing(
        sent,
        behind(sent, chat, "Abel").as_ref(),
        || Some("Abel"),
        || None,
        |_| "12:00".into(),
        (0, || 0),
        Zone::Local,
    )
}

#[test]
fn queued_restart_standing_also_follows_a_third_party_runner_update() {
    let receipt = fixture_bytes!("phone-reader-send-awaits-v2/04-send-updating-thalamus.json");
    let bytes = fixture_bytes!("phone-reader-send-awaits-v2/05-page-updating-thalamus.json");
    let key = ("opencode2".into(), "sample-chat".into());
    let mut chats = Transcripts::default();
    chats.apply_test(&key, Update::Page(page(bytes).unwrap()));
    let waiting = chats.of(&key).unwrap();
    let message = sent(&key, outcome(Ok(receipt.to_vec())));
    assert_eq!(message.state, SendState::Taken);
    assert_eq!(waiting.queued.len(), 1);
    let wait = waiting.queued[0].awaits.as_ref().unwrap();
    assert_eq!(
        (wait.since_ms, wait.deadline_ms),
        (1_000_500, Some(1_660_000))
    );
    assert_eq!(seen(&message, &key, waiting).line, LINE);
    let other = ("broca".into(), key.1.clone());
    assert_ne!(seen(&message, &other, waiting).line, LINE);
}

#[test]
fn queued_restart_standing_uses_the_newest_page_for_the_first_accepted_send() {
    let (key, mut chats) = chat();
    let mut sent = sent(&key, SendState::Sending);
    let waiting = chats.of(&key).unwrap();
    let entry = &waiting.queued[0];
    let wait = entry.awaits.as_ref().unwrap();
    assert_eq!(entry.client_message_id, sent.id);
    assert_eq!(wait.since_ms, 1_797_191_953_751);
    assert_eq!(wait.deadline_ms, Some(1_797_192_103_748));
    assert_eq!(seen(&sent, &key, waiting), ordinary(&sent, waiting));

    // The page can be here before the receipt: the accepted line shows the
    // wait immediately, without a new page or a stored copy of the message.
    sent.state = outcome(Ok(RECEIPT.to_vec()));
    assert_eq!(sent.state, SendState::Taken);
    for (activity, send_now) in [(Activity::Idle, false), (Activity::Busy, true)] {
        chats.apply_test(&key, Update::Activity(activity));
        let waiting = chats.of(&key).unwrap();
        let mut expected = ordinary(&sent, waiting);
        assert_eq!(expected.send_now, send_now);
        assert_eq!(expected.tone, Tone::Quiet);
        expected.line = LINE.into();
        assert_eq!(seen(&sent, &key, waiting), expected);
    }

    chats.apply_test(&key, Update::Page(page(STARTED).unwrap()));
    let started = chats.of(&key).unwrap();
    assert_eq!(started.queued[0].client_message_id, sent.id);
    assert_eq!(started.queued[0].state, "queued");
    assert!(started.queued[0].awaits.is_none());
    assert_eq!(seen(&sent, &key, started), ordinary(&sent, started));
}

#[test]
fn queued_restart_standing_ignores_other_chats_and_non_restart_queue_notices() {
    let (key, mut chats) = chat();
    let sent = sent(&key, SendState::Taken);
    let waiting = chats.of(&key).unwrap();
    let other = (key.0.clone(), "another-session".into());
    assert_eq!(seen(&sent, &other, waiting), ordinary(&sent, waiting));

    let fixture: Value = serde_json::from_slice(RESTARTING).unwrap();
    let recorded = &fixture["result"]["queuedSends"][0];
    for (label, field, value) in [
        ("another message", "clientMessageId", json!("c-other")),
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
        assert_ordinary_notice(&mut chats, &key, &sent, vec![row], label);
    }
    for (field, value) in [("party", "caller"), ("reason", "future_reason")] {
        let mut row = recorded.clone();
        row["awaits"][field] = json!(value);
        assert_ordinary_notice(&mut chats, &key, &sent, vec![row], value);
    }
    assert_ordinary_notice(&mut chats, &key, &sent, vec![], "entry disappeared");
}

fn assert_ordinary_notice(
    chats: &mut Transcripts,
    key: &Key,
    sent: &Sent,
    rows: Vec<Value>,
    label: &str,
) {
    let bytes = serde_json::to_vec(&json!({"queuedSends": rows})).unwrap();
    let parsed = queued_notice(&bytes).unwrap();
    assert_eq!(
        parsed.len(),
        rows.len(),
        "the notice lost an entry: {label}"
    );
    chats.apply_test(key, Update::Queued(parsed));
    let chat = chats.of(key).unwrap();
    assert_eq!(seen(sent, key, chat), ordinary(sent, chat), "{label}");
}

#[test]
fn queued_restart_standing_preserves_promotion_steer_and_failure_feedback() {
    let (key, mut chats) = chat();
    chats.apply_test(&key, Update::Activity(Activity::Busy));
    let chat = chats.of(&key).unwrap();
    let mut sent = sent(&key, SendState::Taken);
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
        assert_eq!(
            seen(&sent, &key, chat),
            ordinary(&sent, chat),
            "{:?}",
            sent.promote
        );
    }
    sent.promote = Promote::Not;
    sent.steer = true;
    sent.into_turn = true;
    assert_eq!(seen(&sent, &key, chat).line, "Adding to this turn");
    sent.steer = false;
    sent.into_turn = false;
    for state in [
        SendState::NotSent("refused".into()),
        SendState::Unconfirmed,
        SendState::Held,
    ] {
        sent.state = state;
        assert_eq!(
            seen(&sent, &key, chat),
            ordinary(&sent, chat),
            "{:?}",
            sent.state
        );
    }
}
