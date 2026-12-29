//! A message that ended because its Fonso's model can't answer any more: it
//! stays with its words, offers the list of models, and goes again only on a
//! press, under a new id.
//!
//! The named replies model the refusals that Agent Coordination and Chat Views
//! pass on from the runner. Chat Views also records queued ends without names.

use serde_json::json;

use super::*;
use crate::wire::transcript::{ModelEnd, Naming};

const PROVIDER: &str = "openai-platform";
const MODEL: &str = "gpt-6-luna";

/// Each code with the sentence that names what is gone, and the one without.
fn cases() -> [(&'static str, ModelEnd, &'static str, &'static str); 2] {
    [
        (
            "provider_not_signed_in",
            ModelEnd::NotSignedIn,
            "No key or sign-in for OpenAI Platform is left on Studio.",
            "No key or sign-in is left for this Fonso\u{2019}s model.",
        ),
        (
            "model_unknown",
            ModelEnd::Unknown,
            "GPT-6 Luna isn\u{2019}t available on Studio any more.",
            "This Fonso\u{2019}s model isn\u{2019}t available any more.",
        ),
    ]
}

fn stands(sent: &Sent) -> Standing {
    standing_behind(
        sent,
        (None, None),
        "Abel",
        Computers {
            moved_to: || None,
            serving: Some("Studio"),
            naming: Naming {
                computer: Some("Studio"),
                models: None,
            },
        },
        |_| "9:41".into(),
        (0, || 0),
        Zone::Local,
    )
}

#[test]
fn a_refused_send_says_why_and_offers_another_model() {
    for (code, end, words, _) in cases() {
        let refusal = || {
            Err(CallError::Module(
                serde_json::from_value(json!({
                    "code": "runner_refused",
                    "message": "for the log",
                    "detail": {
                        "runnerCode": code, "class": "permanent",
                        "provider": PROVIDER, "model": MODEL,
                    },
                }))
                .unwrap(),
            ))
        };
        let mut outbox = Outbox::default();
        let sent = Sent::for_test("Look at the doc", SendState::Sending);
        let id = sent.id.clone();
        let delivery = sent.recorded_delivery(refusal());
        outbox.sent.push(sent);
        outbox.apply_delivery(&id, delivery);
        let held = outbox.get(&id).unwrap();
        let SendState::ModelGone(gone) = &held.state else {
            panic!("{code}: {:?}", held.state);
        };
        assert_eq!(gone.end, end);
        assert!(gone.is_about(PROVIDER, MODEL));
        assert!(held.waiting.is_none(), "the app sends it no more by itself");

        let shown = stands(&held);
        assert_eq!(shown.line, "Couldn\u{2019}t be sent");
        assert_eq!(shown.reason.as_deref(), Some(words));
        let choices: Vec<_> = shown.choices().map(Choice::label).collect();
        assert_eq!(
            choices,
            ["Send again", "Choose a model\u{2026}", "Edit", "Delete"]
        );

        // The drafts file keeps it as it stands.
        let file = serde_json::to_vec(&outbox.kept()).unwrap();
        let saved: std::collections::BTreeMap<String, Vec<SavedMessage>> =
            serde_json::from_slice(&file).unwrap();
        let mut opened = Outbox::default();
        opened.restore_kept("a", &saved["a"], "Alfonso closed");
        assert_eq!(opened.get(&id).unwrap().state, held.state);

        let again = opened.retry(&id).unwrap();
        assert_ne!(again, id, "the runner refused the first id for good");
        assert_eq!(opened.retry(&again), None, "one press, one message");
    }
}

#[test]
fn a_message_that_waited_can_end_the_same_way() {
    for (code, end, words, nameless) in cases() {
        let ended = |detail: Value| {
            let entry: QueuedSend = serde_json::from_value(json!({
                "clientMessageId": "client-1", "state": "unsent", "reason": "error",
                "runnerCode": code, "detail": detail,
            }))
            .unwrap();
            let mut sent = Sent::for_test("Look at the doc", SendState::Taken);
            assert_eq!(end_queued(&mut sent, &entry, 5), None);
            sent
        };
        let sent = ended(json!({"provider": PROVIDER, "model": MODEL}));
        let SendState::ModelGone(gone) = &sent.state else {
            panic!("{code}: {:?}", sent.state);
        };
        assert!(gone.end == end && gone.is_about(PROVIDER, MODEL));
        assert_eq!(stands(&sent).reason.as_deref(), Some(words));

        // Nothing is made up for an end that names only its code.
        let sent = ended(json!({"class": "permanent"}));
        assert_eq!(stands(&sent).reason.as_deref(), Some(nameless));
    }
}

/// A kept message can fail before the runner starts. Chat Views gives only
/// its code in this case, not even a detail object to read names from.
#[test]
fn a_recorded_start_refusal_keeps_its_reason_without_any_detail() {
    for (recording, expected) in [
        (
            fixture!("chat-list-queued-refusals-v1-pretag/provider-not-signed-in.json"),
            ModelEnd::NotSignedIn,
        ),
        (
            fixture!("chat-list-queued-refusals-v1-pretag/model-unknown.json"),
            ModelEnd::Unknown,
        ),
    ] {
        let entry = serde_json::from_str(recording).unwrap();
        let queued = QueuedSend::of_entry(&entry).unwrap();
        let mut sent = Sent::for_test("hello", SendState::Taken);
        assert_eq!(end_queued(&mut sent, &queued, 5), None);
        let SendState::ModelGone(gone) = &sent.state else {
            panic!("{:?}", sent.state);
        };
        assert_eq!(gone.end, expected);
        let (_, _, _, words) = cases().into_iter().find(|case| case.1 == expected).unwrap();
        assert_eq!(stands(&sent).reason.as_deref(), Some(words));
        assert!(sent.waiting.is_none());
    }
}
