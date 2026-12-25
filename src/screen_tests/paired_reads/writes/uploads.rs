//! Replay a text file and a photo through the same writer as a paired chat.

use super::*;
use alfonso_core::attachments::Staged;
use alfonso_core::wire::{conn::Write, outbox, outbox::Upload, transcript::Transcripts};

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../fixtures/phone-uploads-held-v1/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

#[tokio::test]
async fn a_held_photo_and_notes_stay_together_until_a_person_retries_the_refused_message() {
    let request: Value = serde_json::from_slice(sample!("08-send-mixed-held.request")).unwrap();
    let original = &request["params"];
    let workshop = Recorder::new();
    let link = || Write::new(workshop.conn(WORKSHOP), Default::default());
    let key = ("broca".into(), "s".into());
    let mut chat = Transcripts::default();
    chat.apply_test(&key, Update::Readable(Readable::Ready));
    let mut files = Vec::new();
    // The sample set omits the chunks and the second photo's upload.
    // Use one stand-in piece per file and the ids from the mixed send.
    for (part, size) in original["parts"].as_array().unwrap().iter().zip([23, 15]) {
        let id = &part["attachment_id"];
        files.push(Staged {
            name: part["filename"].as_str().unwrap().into(),
            mime: part["mime"].as_str().unwrap().into(),
            bytes: vec![0; size].into(),
        });
        let mut begin: Value =
            serde_json::from_slice(sample!("07-begin-notes-nothing-held")).unwrap();
        begin["result"]["upload_id"] = id.clone();
        let upload = json!({"upload_id": id});
        workshop
            .reply_when(
                "upload.begin",
                json!({"name": part["filename"]}),
                bytes(&begin),
            )
            .reply_when(
                "upload.chunk",
                upload.clone(),
                bytes(&json!({"result":{"committed":size}})),
            )
            .reply_when(
                "upload.finish",
                upload,
                bytes(&json!({"result":{"attachment_id":id,"size":size}})),
            );
    }
    let mut sent = outbox::new_sent(
        "agent",
        &key,
        "The notes and the photo".into(),
        files,
        0,
        false,
        &chat,
    );
    sent.id = original["clientMessageId"].as_str().unwrap().to_owned();
    let id = sent.id.clone();
    let mut pending = outbox::Outbox::default();
    pending.sent.push(sent.clone());
    let prompt = json!({"parts": original["parts"]});
    workshop.reply_when(SEND, prompt.clone(), sample!("08-send-mixed-held"));
    pending.apply_delivery(&id, outbox::deliver(link(), sent).await);
    assert_eq!(pending.get(&id).unwrap().state, SendState::Held);
    assert_eq!(writes(&workshop, SEND), std::slice::from_ref(original));
    assert!(pending.retry(&id).is_none());

    let status: Value = serde_json::from_slice(sample!("09-details-unsent")).unwrap();
    let rows = transcript::queued_notice(&bytes(&status["result"])).unwrap();
    chat.apply_test(&key, Update::Queued(rows));
    let [(message, entry)]: [_; 1] = pending.queue_updates(&chat).try_into().unwrap();
    assert_eq!(message, id);
    assert_eq!(pending.apply_queue_entry(&message, &entry, 0), None);
    assert!(!pending.get(&id).unwrap().resends());
    assert!(writes(&workshop, "upload.place").is_empty());
    assert_eq!(writes(&workshop, SEND).len(), 1);

    // On retry, upload.begin can still return destination: prompt. Only
    // the send's immediate refusal then places both files, in order.
    workshop.replace_with_refusal(SEND, prompt, sample!("13-send-refused-at-once"));
    let mut placements = Vec::new();
    for (request, reply) in [
        (sample!("10-place-notes.request"), sample!("10-place-notes")),
        (sample!("11-place-photo.request"), sample!("11-place-photo")),
    ] {
        let body: Value = serde_json::from_slice(request).unwrap();
        workshop.reply_when("upload.place", body["params"].clone(), reply);
        placements.push(body["params"].clone());
    }
    workshop.reply(SEND, sample!("12-send-paths"));
    let retry = pending.retry(&id).unwrap();
    assert_ne!(retry, id);
    let result = outbox::deliver(link(), pending.get(&retry).unwrap()).await;
    assert_eq!(result.state, SendState::Taken);
    assert_ne!(result.id, id);
    assert_ne!(result.id, retry);
    let mut expected: Value = serde_json::from_slice(sample!("12-send-paths.request")).unwrap();
    expected["params"]["clientMessageId"] = json!(result.id);
    let mut second = original.clone();
    second["clientMessageId"] = json!(retry);
    assert_eq!(
        writes(&workshop, SEND),
        [original.clone(), second, expected["params"].clone()]
    );
    assert_eq!(writes(&workshop, "upload.place"), placements);
}

macro_rules! permission_sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../fixtures/phone-uploads-not-permitted-v1/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

fn recording() -> Staged {
    let request: Value = serde_json::from_slice(permission_sample!("01-begin.request")).unwrap();
    let params = &request["params"];
    Staged {
        name: params["name"].as_str().unwrap().into(),
        mime: params["mime"].as_str().unwrap().into(),
        // The published samples omit the bytes. Keep their size and replay a
        // stand-in piece; the recorder does not check the file's digest.
        bytes: vec![0; params["size"].as_u64().unwrap() as usize].into(),
    }
}

fn refuse_folder_write(computer: &Recorder) -> Value {
    let finish: Value =
        serde_json::from_slice(permission_sample!("02-finish-not-permitted.request")).unwrap();
    let upload = finish["params"].clone();
    let full = bytes(&json!({"result":{"committed":recording().bytes.len()}}));
    computer
        .reply("upload.begin", permission_sample!("01-begin"))
        .reply_when("upload.chunk", upload.clone(), full.as_slice())
        .reply_when("upload.status", upload.clone(), full)
        .refuse_when(
            "upload.finish",
            upload.clone(),
            permission_sample!("02-finish-not-permitted"),
        );
    upload
}

/// Every read of `method` the computer was asked, by its params.
fn reads(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (!asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

const THAT_COMPUTER_WORDS: &str = "That computer can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.";

/// The choices under `sent` and its reason line, read at Unix millisecond 0.
fn offered(sent: &outbox::Sent) -> (Vec<outbox::Choice>, Option<String>) {
    let shown = outbox::standing(
        sent,
        None,
        || None,
        || None,
        |_| String::new(),
        (0, || 0),
        alfonso_core::clock::Zone::Utc,
    );
    (shown.choices().collect(), shown.reason)
}

/// A file whose `upload.begin` made no promise to read the project folder
/// again keeps the refusal's words, exactly as made, and offers only Edit
/// and Delete: Send again is never offered for it, and a press is declined.
#[tokio::test]
async fn an_unflagged_upload_refused_for_the_folder_offers_only_edit_and_delete() {
    let workshop = Recorder::new();
    let link = || Write::new(workshop.conn(WORKSHOP), Default::default());
    let upload = refuse_folder_write(&workshop);
    let key = ("broca".into(), "s".into());
    let mut chat = Transcripts::default();
    chat.apply_test(&key, Update::Readable(Readable::Ready));
    let sent = outbox::new_sent(
        "agent",
        &key,
        WORDS.into(),
        vec![recording()],
        0,
        false,
        &chat,
    )
    .to_computer(Some(WORKSHOP), Some(1))
    .with_runner(Some("broca"));
    let mut pending = outbox::Outbox::default();
    let id = sent.id.clone();
    pending.sent.push(sent.clone());
    let delivery = outbox::deliver(link(), sent).await;
    assert!(
        matches!(delivery.uploads.as_slice(), [Upload::Begun(started)] if started.id == upload["upload_id"])
    );
    pending.apply_delivery(&id, delivery);

    let refused = pending.get(&id).unwrap();
    assert_eq!(
        refused.state,
        SendState::NotSent(THAT_COMPUTER_WORDS.into())
    );
    assert!(!refused.resends());
    assert_eq!(refused.files, [recording()]);
    assert_eq!(
        refused.placement_refusal(),
        Some(alfonso_core::wire::upload::Refusal::DestinationNotPermitted)
    );
    assert_eq!(refused.placement_offer(0), None);
    assert_eq!(
        offered(&refused),
        (
            vec![outbox::Choice::Edit, outbox::Choice::Delete],
            Some(THAT_COMPUTER_WORDS.into())
        )
    );
    assert_eq!(
        pending.resume_placement(&id, (Some(WORKSHOP), Some(1)), &key, Some("broca"), 0),
        None
    );
    assert_eq!(pending.get(&id).unwrap(), refused);
    assert_eq!(
        writes(&workshop, "upload.finish"),
        std::slice::from_ref(&upload)
    );
    assert_eq!(writes(&workshop, "upload.chunk").len(), 1);
    assert!(reads(&workshop, "upload.status").is_empty());
    assert!(writes(&workshop, SEND).is_empty());
}

/// The same for a file held for the prompt whose `upload.place` was
/// refused because the computer can't write in the folder.
#[tokio::test]
async fn an_unflagged_held_file_refused_at_placing_offers_only_edit_and_delete() {
    let workshop = Recorder::new();
    let link = || Write::new(workshop.conn(WORKSHOP), Default::default());
    let upload = json!({"upload_id": "up-shot"});
    workshop
        .reply(
            "upload.begin",
            bytes(&json!({"result": {
                "chunk_bytes": 1_048_576, "destination": "prompt", "media_only": false,
                "expires_at": 1_767_312_000_000_u64, "upload_id": "up-shot",
            }})),
        )
        .reply_when(
            "upload.chunk",
            upload.clone(),
            bytes(&json!({"result":{"committed":19}})),
        )
        .reply_when(
            "upload.finish",
            upload.clone(),
            bytes(&json!({"result":{"attachment_id":"att-shot","expires_at":1_767_312_000_000_u64,"size":19}})),
        )
        .refuse_when(
            "upload.place",
            upload.clone(),
            permission_sample!("02-finish-not-permitted"),
        );
    let key = ("broca".into(), "s".into());
    let mut chat = Transcripts::default();
    chat.apply_test(&key, Update::Readable(Readable::Ready));
    let shot = Staged {
        name: "shot.png".into(),
        mime: "image/png".into(),
        bytes: vec![0; 19].into(),
    };
    // No words: the runner takes no files alone, so the file is placed.
    let sent = outbox::new_sent("agent", &key, String::new(), vec![shot], 0, false, &chat)
        .to_computer(Some(WORKSHOP), Some(1))
        .with_runner(Some("broca"));
    let mut pending = outbox::Outbox::default();
    let id = sent.id.clone();
    pending.sent.push(sent.clone());
    pending.apply_delivery(&id, outbox::deliver(link(), sent).await);

    let refused = pending.get(&id).unwrap();
    assert_eq!(
        refused.state,
        SendState::NotSent(THAT_COMPUTER_WORDS.into())
    );
    assert!(!refused.resends());
    assert_eq!(
        refused.placement_refusal(),
        Some(alfonso_core::wire::upload::Refusal::DestinationNotPermitted)
    );
    assert_eq!(refused.placement_offer(0), None);
    assert_eq!(
        offered(&refused),
        (
            vec![outbox::Choice::Edit, outbox::Choice::Delete],
            Some(THAT_COMPUTER_WORDS.into())
        )
    );
    assert_eq!(
        pending.resume_placement(&id, (Some(WORKSHOP), Some(1)), &key, Some("broca"), 0),
        None
    );
    assert_eq!(writes(&workshop, "upload.place"), [upload]);
    assert_eq!(writes(&workshop, "upload.finish").len(), 1);
    assert!(reads(&workshop, "upload.status").is_empty());
    assert!(writes(&workshop, SEND).is_empty());
}

#[test]
fn upload_finish_permission_words_stay_with_the_attempt_after_the_chat_moves() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let shed = computer(&[&agent]);
    let upload = refuse_folder_write(&workshop);
    let finish = workshop.pause_reply("upload.finish");
    let mut w = linked(&workshop);
    draft(&mut w);
    w.rt.update(|s, _| {
        s.composer_mut(&agent)
            .unwrap()
            .files
            .staged
            .push(recording());
    });
    w.until("the recording in the composer", |rt| {
        rect_of(rt, "staged-0").is_some()
    });
    press(&mut w, "send");
    w.until("the upload finishing on Workshop", |_| {
        writes(&workshop, "upload.finish").as_slice() == std::slice::from_ref(&upload)
    });
    let id =
        w.rt.state
            .data
            .outbox
            .for_agent(&agent)
            .next()
            .unwrap()
            .id
            .clone();

    w.rt.update(|s, _| {
        place_elsewhere(
            s,
            &agent,
            &[
                (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
                (SHED, SHED_BOX, Some(&shed)),
            ],
            (SHED_BOX, "Shed"),
        );
    });
    w.until("the chat's new destination", |rt| {
        rt.state.data.write_place(&agent).fingerprint() == Some(SHED)
    });
    finish.send(()).unwrap();
    w.until("the original attempt's refusal", |rt| {
        rt.state
            .data
            .outbox
            .get(&id)
            .is_some_and(|sent| matches!(sent.state, SendState::NotSent(_)))
    });

    let refused = w.rt.state.data.outbox.get(&id).unwrap();
    assert_eq!(refused.state, SendState::NotSent("Workshop can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.".into()));
    assert!(!refused.resends());
    for computer in [&w.here, &workshop, &shed] {
        assert!(writes(computer, SEND).is_empty());
    }
}

mod placement;
