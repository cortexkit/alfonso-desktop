//! Tests of `crate::wire::outbox` that need a page: its words, rows or controls.

use crate::wire::outbox::turned_away;
use crate::wire::outbox::*;
use subc_client_rs::CallError;

#[test]
fn attachments_size_refusal_restores_the_message_with_the_served_limit() {
    use crate::panes::chat_files::ChatFiles;

    let body = fixture!("phone-attachments-v3/refusal-files_too_large.json");
    let mut refusal: subc_protocol::ErrorBody = serde_json::from_str(body).unwrap();
    // The recorded total and limit both round to 50 MB. Separate them to
    // check that the note names the limit rather than the size sent.
    refusal.detail.as_mut().unwrap()["bytes"] = 60_000_000.into();
    let result = Err(CallError::Module(refusal));
    assert!(
        !turned_away(&result),
        "a size refusal must not send by path"
    );
    let mut outbox = Outbox::default();
    let mut sent = Sent::for_test("keep this", SendState::Sending)
        .with_attachment_model(Some("GPT-6.2 Sol".into()));
    sent.files = vec![crate::attachments::stage("paper.pdf", vec![1]).unwrap()];
    let id = sent.id.clone();
    let delivery = sent.recorded_delivery(result);
    outbox.sent.push(sent);
    outbox.apply_delivery(&id, delivery);
    assert!(
        outbox.retry(&id).is_none(),
        "the draft needs editing, not a retry"
    );
    let mut draft = ChatFiles::default();
    assert_eq!(
        draft
            .restore_refused("next words", &outbox.get(&id).unwrap())
            .as_deref(),
        Some("keep this\n\nnext words"),
        "the size refusal must restore the draft",
    );
    assert_eq!(draft.staged[0].name, "paper.pdf");
    assert_eq!(
        draft.note.as_deref(),
        Some(
            "These files are more than GPT-6.2 Sol can take in one message (50 MB together). Send them in separate messages."
        ),
    );
}
