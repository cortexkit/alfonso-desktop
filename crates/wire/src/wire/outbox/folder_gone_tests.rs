//! A message refused because the folder its chat works in is gone: it says so
//! with the folder where the refusal names it, and goes again on a press.

use serde_json::json;

use super::*;
use crate::wire::transcript::QueuedSend;

fn refused(detail: Value) -> Result<Vec<u8>, CallError> {
    let mut body = subc_protocol::ErrorBody::new("runner_refused", "The folder is missing.");
    body.detail = Some(detail);
    Err(CallError::Module(body))
}

#[test]
fn a_project_root_refusal_is_not_proof_of_a_missing_folder_or_safe_retry() {
    let detail = json!({"class":"final", "runnerCode":"invalid_project_root"});
    let sent = Sent::for_test("Read the notes", SendState::Sending);
    let id = sent.id.clone();
    let answer = sent.recorded_delivery(refused(detail));
    let mut outbox = Outbox::default();
    outbox.sent.push(sent);
    outbox.apply_delivery(&id, answer);
    let held = outbox.get(&id).unwrap();
    assert_eq!(
        held.state,
        SendState::HostRefused(Some("This chat couldn’t use its project folder.".into()))
    );
    assert!(held.waiting.is_none());
    assert!(outbox.retry(&id).is_none());
    assert_ne!(
        outcome(refused(json!({"runnerCode":"invalid_project_root"}))),
        SendState::HostRefused(Some("This chat couldn’t use its project folder.".into()))
    );
}

#[test]
fn the_direct_and_queued_folder_refusals_do_not_automatically_retry() {
    let direct: Value =
        serde_json::from_str(fixture!("chat-list-folder-gone-v2/direct.json")).unwrap();
    assert_eq!(direct["code"], "runner_refused");
    let SendState::NotSent(words) = outcome(refused(direct["detail"].clone())) else {
        panic!("expected a folder refusal")
    };
    assert!(words.contains("/example/project-moved"));
    for recording in [
        fixture!("chat-list-folder-gone-v2/queued.json"),
        fixture!("chat-list-folder-gone-v2/without-path.json"),
        fixture!("chat-list-kept-ends-v2/folder-gone.json"),
    ] {
        let body: Value = serde_json::from_str(recording).unwrap();
        let raw = body["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "c-1")
            .unwrap();
        let entry = serde_json::from_value(raw.clone()).unwrap();
        let queued = QueuedSend::of_entry(&entry).unwrap();
        let mut sent = Sent::for_test("example", SendState::Taken);
        assert_eq!(end_queued(&mut sent, &queued, 5), None);
        let SendState::NotSent(words) = sent.state else {
            panic!("expected an unsent message")
        };
        assert!(words.contains("folder"), "{words}");
        assert!(words.contains("Put it back, then send again."));
        assert!(sent.waiting.is_none());
        assert!(sent.renew);
        match raw["content"]["path"].as_str() {
            Some(path) => assert!(words.contains(path), "{words}"),
            None => assert!(!words.contains('/'), "{words}"),
        }
    }
}

#[test]
fn a_message_to_a_chat_whose_folder_is_gone_says_which_and_goes_again() {
    let gone = |path: Value| {
        refused(json!({"class": "final", "runnerCode": "invalid_params",
            "cause": "workdir_missing", "path": path}))
    };
    for (path, words) in [
        (
            json!("/home/ada/orchard"),
            "this chat works in /home/ada/orchard, and that folder isn\u{2019}t there any more. \
             Put it back, then send again.",
        ),
        (
            json!(null),
            "this chat\u{2019}s folder isn\u{2019}t there any more. Put it back, then send again.",
        ),
    ] {
        let mut outbox = Outbox::default();
        let sent = Sent::for_test("Look at the doc", SendState::Sending);
        let id = sent.id.clone();
        let delivery = sent.recorded_delivery(gone(path));
        outbox.sent.push(sent);
        outbox.apply_delivery(&id, delivery);
        let held = outbox.get(&id).unwrap();
        assert_eq!(held.state, SendState::NotSent(words.into()));
        assert!(held.waiting.is_none(), "the app sends it no more by itself");
        let again = outbox.retry(&id).expect("Send again");
        assert_eq!(outbox.get(&again).unwrap().text, "Look at the doc");
    }
    // Another final refusal of the same runner names no folder.
    let other = refused(json!({"class": "final", "runnerCode": "invalid_params"}));
    assert!(matches!(outcome(other), SendState::HostRefused(_)));
}

/// One that Chat Views kept while the runner was off comes back in the chat's
/// list, which may omit the folder.
#[test]
fn a_kept_message_that_ends_on_a_missing_folder_says_so() {
    let entry: QueuedSend = serde_json::from_value(json!({
        "clientMessageId": "client-1", "state": "unsent", "reason": "runner_refused",
        "runnerCode": "invalid_params", "cause": "workdir_missing", "endedAtMs": 5}))
    .unwrap();
    let mut outbox = Outbox::default();
    outbox.sent.push(Sent::for_test("hi", SendState::Taken));
    let id = outbox.sent[0].id.clone();
    assert_eq!(outbox.apply_queue_entry(&id, &entry, 10), None);
    assert_eq!(
        outbox.sent[0].state,
        SendState::NotSent(
            "this chat\u{2019}s folder isn\u{2019}t there any more. Put it back, then send again."
                .into()
        )
    );
    assert!(outbox.retry(&id).is_some(), "Send again");
}

/// Each recorded end of a message that Chat Views kept and couldn't deliver
/// says why, and the person can send it again.
#[test]
fn every_recorded_end_of_a_kept_message_says_what_kept_it() {
    for (recorded, words) in [
        (
            fixture!("chat-list-kept-ends-v1-pretag/moving.json"),
            "this Fonso was still moving or changing its program",
        ),
        (
            fixture!("chat-list-kept-ends-v1-pretag/folder-gone.json"),
            "this chat\u{2019}s folder isn\u{2019}t there any more. Put it back, then send again.",
        ),
    ] {
        let recorded: serde_json::Value = serde_json::from_str(recorded).unwrap();
        let entry = serde_json::from_value(recorded["entries"][0].clone()).unwrap();
        let end = QueuedSend::of_entry(&entry).unwrap();
        let mut outbox = Outbox::default();
        let mut sent = Sent::for_test("hi", SendState::Taken);
        sent.id.clone_from(&end.client_message_id);
        let id = sent.id.clone();
        outbox.sent.push(sent);
        assert_eq!(outbox.apply_queue_entry(&id, &end, 10), None);
        assert_eq!(outbox.sent[0].state, SendState::NotSent(words.into()));
        assert!(outbox.retry(&id).is_some(), "Send again");
    }
}
