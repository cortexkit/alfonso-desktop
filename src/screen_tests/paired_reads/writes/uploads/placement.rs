//! Send again on a file Occipital refused to place in the chat's project
//! folder: one press makes only the refused call again, with the same
//! upload, and the message carries on only once it went through.

use super::*;
use alfonso_core::wire::outbox::Outbox;

/// When Occipital lets go of the uploads in these tests, and a time before.
const UNTIL: i64 = 1_800_000_000_000;
const NOW: i64 = UNTIL - 60_000;
const THAT_COMPUTER: &str = "That computer can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.";

/// `upload.begin`'s answer for upload `id`, headed for `destination`,
/// promising that later placements read the folder again.
fn checked_begin(id: &str, destination: &str, extra: Value) -> Vec<u8> {
    let mut result = json!({
        "chunk_bytes": 1_048_576,
        "destination": destination,
        "expires_at": UNTIL,
        "placement_checks_folder": true,
        "upload_id": id,
    });
    for (field, value) in extra.as_object().unwrap() {
        result[field] = value.clone();
    }
    bytes(&json!({ "result": result }))
}

fn not_permitted() -> &'static [u8] {
    include_bytes!(
        "../../../../../fixtures/phone-uploads-not-permitted-v1/02-finish-not-permitted.json"
    )
}

/// Occipital's refusal of a placement for `cause`, with `class` if given.
fn refused_for(cause: &str, class: Option<&str>) -> Vec<u8> {
    let mut body: Value = serde_json::from_slice(not_permitted()).unwrap();
    body["detail"]["cause"] = json!(cause);
    if let Some(class) = class {
        body["detail"]["class"] = json!(class);
    }
    bytes(&body)
}

fn placed(path: &str) -> Vec<u8> {
    bytes(&json!({"result": {"path": path, "size": 19}}))
}

fn staged(name: &str, mime: &str) -> Staged {
    Staged {
        name: name.into(),
        mime: mime.into(),
        bytes: vec![0; 19].into(),
    }
}

/// A chat on Workshop the messages go to, and a link to it.
struct Chat {
    workshop: Arc<Recorder>,
    key: Key,
    pending: Outbox,
}

impl Chat {
    fn new() -> Self {
        let key: Key = ("broca".into(), "s".into());
        Self {
            workshop: Recorder::new(),
            key,
            pending: Outbox::default(),
        }
    }

    fn link(&self) -> Write {
        Write::new(self.workshop.conn(WORKSHOP), Default::default())
    }

    /// Sends `text` with `files` once, and returns its id.
    async fn send(&mut self, text: &str, files: Vec<Staged>) -> String {
        let sent = outbox::new_sent("agent", &self.key, text.into(), files, 0, false, READY)
            .to_computer(Some(WORKSHOP), Some(1))
            .with_runner(Some("broca"));
        let id = sent.id.clone();
        self.pending.sent.push(sent.clone());
        let delivery = outbox::deliver(self.link(), sent, kept).await;
        self.pending.apply_delivery(&id, delivery);
        id
    }

    /// One press on Send again, and how it went.
    async fn press(&mut self, id: &str) -> outbox::Sent {
        let id = self
            .pending
            .resume_placement(id, (Some(WORKSHOP), Some(2)), &self.key, Some("broca"), NOW)
            .expect("Send again was offered");
        let delivery = outbox::deliver(self.link(), self.pending.get(&id).unwrap(), kept).await;
        let went_as = delivery.id.clone();
        self.pending.apply_delivery(&id, delivery);
        self.pending.get(&went_as).unwrap()
    }

    fn writes(&self, method: &str) -> Vec<Value> {
        writes(&self.workshop, method)
    }
}

#[tokio::test]
async fn send_again_makes_only_the_refused_finish_again_then_sends_under_the_first_id() {
    let mut chat = Chat::new();
    let upload = json!({"upload_id": "up-folder"});
    chat.workshop
        .reply(
            "upload.begin",
            checked_begin("up-folder", "folder", json!({})),
        )
        .reply_when(
            "upload.chunk",
            upload.clone(),
            bytes(&json!({"result":{"committed":19}})),
        )
        .refuse_when("upload.finish", upload.clone(), not_permitted());
    let id = chat.send(WORDS, vec![recording()]).await;
    let refused = chat.pending.get(&id).unwrap();
    assert_eq!(refused.state, SendState::NotSent(THAT_COMPUTER.into()));
    assert!(!refused.resends());
    let offer = refused.placement_offer(NOW).unwrap();
    assert_eq!((offer.upload.as_str(), offer.until), ("up-folder", UNTIL));

    // The computer still refuses: the same words, and the same offer.
    let again = chat.press(&id).await;
    assert_eq!(again.id, id);
    assert_eq!(again.state, SendState::NotSent(THAT_COMPUTER.into()));
    assert!(!again.resends());
    assert!(again.placement_offer(NOW).is_some());

    chat.workshop.replace_reply_when(
        "upload.finish",
        upload.clone(),
        include_bytes!(
            "../../../../../fixtures/phone-uploads-not-permitted-v1/03-finish-allowed.json"
        ),
    );
    chat.workshop.reply(SEND, TAKEN);
    let taken = chat.press(&id).await;
    assert_eq!(
        (taken.id.as_str(), &taken.state),
        (id.as_str(), &SendState::Taken)
    );
    assert_eq!(chat.writes("upload.begin").len(), 1);
    assert_eq!(chat.writes("upload.chunk").len(), 1);
    assert!(reads(&chat.workshop, "upload.status").is_empty());
    assert_eq!(
        chat.writes("upload.finish"),
        [upload.clone(), upload.clone(), upload]
    );
    let sends = chat.writes(SEND);
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0]["clientMessageId"], id);
    assert_eq!(
        sends[0]["text"],
        format!(
            "{WORDS}\n\nUploaded file: /path/to/project/.cortexkit/uploads/2026-01-01/recording.mov"
        )
    );
}

#[tokio::test]
async fn after_the_runner_turned_the_message_away_send_again_places_then_sends_a_new_message() {
    let mut chat = Chat::new();
    let upload = json!({"upload_id": "up-shot"});
    let turned_away = include_bytes!(
        "../../../../../fixtures/phone-uploads-prompt-v3/09-send-media_too_large.json"
    );
    chat.workshop
        .reply(
            "upload.begin",
            checked_begin("up-shot", "prompt", json!({"media_only": true})),
        )
        .reply_when("upload.chunk", upload.clone(), bytes(&json!({"result":{"committed":19}})))
        .reply_when(
            "upload.finish",
            upload.clone(),
            bytes(&json!({"result":{"attachment_id":"att-shot","expires_at":UNTIL,"size":19}})),
        )
        .refuse_when(
            SEND,
            json!({"parts": [{
                "type": "file", "mime": "image/png", "filename": "shot.png", "attachment_id": "att-shot",
            }]}),
            turned_away,
        )
        .refuse_when("upload.place", upload.clone(), not_permitted())
        .reply(SEND, TAKEN);
    let id = chat
        .send(WORDS, vec![staged("shot.png", "image/png")])
        .await;
    let refused = chat.pending.get(&id).unwrap();
    assert_eq!(refused.state, SendState::NotSent(THAT_COMPUTER.into()));
    let offer = refused.placement_offer(NOW).unwrap();
    assert_eq!(
        (offer.call, offer.then),
        (
            alfonso_core::wire::upload::Placing::Place,
            alfonso_core::wire::upload::Then::NewMessage
        )
    );
    assert_eq!(chat.writes(SEND).len(), 1);

    chat.workshop.replace_reply_when(
        "upload.place",
        upload.clone(),
        &placed("/path/to/project/shot.png"),
    );
    let taken = chat.press(&id).await;
    assert_eq!(taken.state, SendState::Taken);
    assert_ne!(
        taken.id, id,
        "the turned-away message went again under its id"
    );
    // The press never sends the turned-away message again: it places the
    // file with the same upload, then sends a new message naming it.
    let sends = chat.writes(SEND);
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[0]["clientMessageId"], id);
    assert_eq!(sends[1]["clientMessageId"], taken.id);
    assert!(sends[1].get("parts").is_none());
    assert!(
        sends[1]["text"]
            .as_str()
            .unwrap()
            .ends_with("Uploaded file: /path/to/project/shot.png")
    );
    assert_eq!(chat.writes("upload.place"), [upload.clone(), upload]);
    assert_eq!(chat.writes("upload.begin").len(), 1);
    assert_eq!(chat.writes("upload.chunk").len(), 1);
    assert_eq!(chat.writes("upload.finish").len(), 1);
    assert!(reads(&chat.workshop, "upload.status").is_empty());
}

/// The message leaves a second time under a new id, and the app closes before the
/// answer comes. The drafts file holds that id by then, so the next start knows
/// the message by the name it went under, and Send again can't bring it twice.
#[test]
fn a_message_that_goes_again_is_kept_under_its_new_id_before_it_leaves() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let upload = json!({"upload_id": "up-shot"});
    workshop
        .reply(
            "upload.begin",
            checked_begin("up-shot", "prompt", json!({"media_only": true})),
        )
        .reply_when("upload.chunk", upload.clone(), bytes(&json!({"result":{"committed":19}})))
        .reply_when(
            "upload.finish",
            upload.clone(),
            bytes(&json!({"result":{"attachment_id":"att-shot","expires_at":UNTIL,"size":19}})),
        )
        .refuse_when(
            SEND,
            json!({"parts": [{
                "type": "file", "mime": "image/png", "filename": "shot.png", "attachment_id": "att-shot",
            }]}),
            include_bytes!(
                "../../../../../fixtures/phone-uploads-prompt-v3/09-send-media_too_large.json"
            ),
        )
        .reply_when("upload.place", upload, placed("/path/to/project/shot.png"))
        .reply(SEND, TAKEN);
    let folder = std::env::temp_dir().join(format!("goes-again-{}", outbox::new_id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut w = linked(&workshop);
    let config = folder.clone();
    w.rt.update(move |s, _| *s.drafts = crate::drafts::DraftsFile::open(Some(&config)));
    draft(&mut w);
    w.rt.update(|s, _| {
        let files = s.composer_mut(&agent).unwrap().files_mut();
        files.staged.push(staged("shot.png", "image/png"));
    });
    w.until("the photo in the composer", |rt| {
        rect_of(rt, "staged-0").is_some()
    });
    workshop.hold_replies("upload.place");
    press(&mut w, "send");
    let kept = || {
        let file = crate::drafts::DraftsFile::open(Some(&folder));
        let sent = file.sent().get(&agent).cloned().unwrap_or_default();
        assert_eq!(sent.len(), 1, "the file holds the message once");
        serde_json::to_value(&sent[0]).unwrap()["id"].clone()
    };
    w.until("the photo refused and placed in the project", |_| {
        writes(&workshop, "upload.place").len() == 1
    });
    let first = writes(&workshop, SEND)[0]["clientMessageId"].clone();
    assert_eq!(kept(), first);
    workshop.hold_replies(SEND);
    workshop.release_replies("upload.place");
    w.until("the message on its way again", |_| {
        writes(&workshop, SEND).len() == 2
    });
    let again = writes(&workshop, SEND)[1]["clientMessageId"].clone();
    assert_ne!(again, first);
    assert_eq!(kept(), again, "closed now, the app knows only the first id");

    workshop.release_replies(SEND);
    w.until("the answer to the second", |rt| {
        let taken = |sent: &outbox::Sent| sent.state == SendState::Taken && sent.id == again;
        rt.state.data.outbox.for_agent(&agent).any(taken)
    });
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn a_terminal_receipt_ends_the_path_send_even_after_two_refused_placements() {
    // The photo stays in the prompt while the note waits for permission.
    // If the runner then refuses the photo, its placement can fail separately.
    let mut chat = Chat::new();
    let photo = json!({"upload_id":"photo"});
    let note = json!({"upload_id":"note"});
    for (name, id, destination) in [
        ("shot.png", "photo", "prompt"),
        ("notes.txt", "note", "folder"),
    ] {
        chat.workshop
            .reply_when(
                "upload.begin",
                json!({"name":name}),
                checked_begin(id, destination, json!({})),
            )
            .reply_when(
                "upload.chunk",
                json!({"upload_id":id}),
                bytes(&json!({"result":{"committed":19}})),
            );
    }
    chat.workshop
        .reply_when("upload.finish", photo.clone(), bytes(&json!({"result":{"attachment_id":"image","expires_at":UNTIL-1,"size":19}})))
        .refuse_when("upload.finish", note.clone(), not_permitted())
        .refuse_when(SEND, json!({"parts":[{"type":"file","mime":"image/png","filename":"shot.png","attachment_id":"image"}]}), include_bytes!("../../../../../fixtures/phone-uploads-prompt-v3/09-send-media_too_large.json"))
        .refuse_when("upload.place", photo.clone(), not_permitted())
        .reply(SEND, include_bytes!("../../../../../fixtures/phone-reader-send-not-delivered-v1/01-send-refused.json").as_slice());
    let id = chat
        .send(
            WORDS,
            vec![
                staged("shot.png", "image/png"),
                staged("notes.txt", "text/plain"),
            ],
        )
        .await;
    let first = chat.pending.get(&id).unwrap().placement_offer(NOW).unwrap();
    assert_eq!((first.upload.as_str(), first.until), ("note", UNTIL - 1));
    assert!(chat.writes(SEND).is_empty());

    chat.workshop
        .replace_reply_when("upload.finish", note.clone(), &placed("/project/notes.txt"));
    let second = chat.press(&id).await.placement_offer(NOW).unwrap();
    assert_eq!(second.upload, "photo");
    assert_eq!(chat.writes(SEND).len(), 1);
    chat.workshop
        .replace_reply_when("upload.place", photo.clone(), &placed("/project/shot.png"));
    let ended = chat.press(&id).await;
    assert!(matches!(ended.state, SendState::NotSent(_)));
    assert!(ended.placement_offer(NOW).is_none());
    assert!(!ended.resends());
    assert_eq!(chat.writes("upload.begin").len(), 2);
    assert_eq!(chat.writes("upload.chunk").len(), 2);
    assert_eq!(
        chat.writes("upload.finish"),
        [photo.clone(), note.clone(), note]
    );
    assert_eq!(chat.writes("upload.place"), [photo.clone(), photo]);
    let sends = chat.writes(SEND);
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[0]["clientMessageId"], id);
    assert_eq!(sends[1]["clientMessageId"], ended.id);
    assert_ne!(ended.id, id);
    assert_eq!(
        sends[1]["text"],
        format!("{WORDS}\n\nUploaded file: /project/shot.png\nUploaded file: /project/notes.txt")
    );
    assert!(sends[1].get("parts").is_none());

    // The final receipt says nothing arrived and that id cannot succeed.
    // A later explicit retry must be a new send, not a third placement.
    let fresh = chat.pending.retry(&ended.id).unwrap();
    assert_ne!(
        fresh, ended.id,
        "retried a terminal path send under its old id"
    );
    assert_ne!(fresh, id);
    assert!(
        chat.pending
            .get(&fresh)
            .unwrap()
            .uploads_for_test()
            .iter()
            .all(|u| matches!(u, Upload::NotDone))
    );
}

#[tokio::test]
async fn files_alone_keep_their_first_id_when_send_again_places_them() {
    let mut chat = Chat::new();
    let upload = json!({"upload_id": "up-shot"});
    chat.workshop
        .reply(
            "upload.begin",
            checked_begin("up-shot", "prompt", json!({"media_only": false})),
        )
        .reply_when(
            "upload.chunk",
            upload.clone(),
            bytes(&json!({"result":{"committed":19}})),
        )
        .reply_when(
            "upload.finish",
            upload.clone(),
            bytes(&json!({"result":{"attachment_id":"att-shot","expires_at":UNTIL,"size":19}})),
        )
        .refuse_when("upload.place", upload.clone(), not_permitted())
        .reply(SEND, TAKEN);
    let id = chat.send("", vec![staged("shot.png", "image/png")]).await;
    let refused = chat.pending.get(&id).unwrap();
    assert_eq!(
        refused.placement_offer(NOW).unwrap().then,
        alfonso_core::wire::upload::Then::Paths
    );
    assert!(chat.writes(SEND).is_empty());

    chat.workshop.replace_reply_when(
        "upload.place",
        upload.clone(),
        &placed("/path/to/project/shot.png"),
    );
    let taken = chat.press(&id).await;
    assert_eq!(
        (taken.id.as_str(), &taken.state),
        (id.as_str(), &SendState::Taken)
    );
    let sends = chat.writes(SEND);
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0]["clientMessageId"], id);
    assert_eq!(sends[0]["text"], "Uploaded file: /path/to/project/shot.png");
    assert_eq!(chat.writes("upload.place"), [upload.clone(), upload]);
    assert_eq!(chat.writes("upload.finish").len(), 1);
}

#[tokio::test]
async fn a_picture_over_the_models_limit_is_placed_again_until_its_finish_expires() {
    let mut chat = Chat::new();
    let upload = json!({"upload_id": "up-big"});
    let finish_until = UNTIL - 30_000;
    chat.workshop
        .reply(
            "upload.begin",
            checked_begin("up-big", "prompt", json!({"max_image_bytes": 1})),
        )
        .reply_when(
            "upload.chunk",
            upload.clone(),
            bytes(&json!({"result":{"committed":19}})),
        )
        .reply_when(
            "upload.finish",
            upload.clone(),
            bytes(
                &json!({"result":{"attachment_id":"att-big","expires_at":finish_until,"size":19}}),
            ),
        )
        .refuse_when("upload.place", upload.clone(), not_permitted())
        .reply(SEND, TAKEN);
    let id = chat.send(WORDS, vec![staged("big.png", "image/png")]).await;
    let refused = chat.pending.get(&id).unwrap();
    // The finish's own time, not the begin's, ends the offer.
    assert_eq!(refused.placement_offer(NOW).unwrap().until, finish_until);
    assert_eq!(refused.placement_offer(finish_until), None);

    chat.workshop.replace_reply_when(
        "upload.place",
        upload.clone(),
        &placed("/path/to/project/big.png"),
    );
    let taken = chat.press(&id).await;
    assert_eq!(
        (taken.id.as_str(), &taken.state),
        (id.as_str(), &SendState::Taken)
    );
    assert_eq!(chat.writes("upload.place"), [upload.clone(), upload]);
    assert_eq!(chat.writes("upload.finish").len(), 1);
    assert_eq!(chat.writes(SEND).len(), 1);
}

#[tokio::test]
async fn a_moved_folder_or_any_other_failure_ends_send_again_without_a_retry() {
    for (answer, words) in [
        (
            refused_for("project_folder_changed", Some("transient")),
            outbox::FOLDER_CHANGED,
        ),
        (
            bytes(
                &json!({"code":"provider_unavailable","detail":{"class":"transient"},"message":"entorhinal didn't answer"}),
            ),
            "this computer refused the file recording.mov",
        ),
    ] {
        let mut chat = Chat::new();
        let upload = json!({"upload_id": "up-folder"});
        chat.workshop
            .reply(
                "upload.begin",
                checked_begin("up-folder", "folder", json!({})),
            )
            .reply_when(
                "upload.chunk",
                upload.clone(),
                bytes(&json!({"result":{"committed":19}})),
            )
            .refuse_when("upload.finish", upload.clone(), not_permitted())
            .reply(SEND, TAKEN);
        let id = chat.send(WORDS, vec![recording()]).await;
        chat.workshop
            .replace_with_refusal("upload.finish", upload.clone(), &answer);
        let ended = chat.press(&id).await;
        assert_eq!(ended.state, SendState::NotSent(words.into()), "{words}");
        assert!(!ended.resends(), "{words}: it goes again by itself");
        assert_eq!(ended.placement_offer(NOW), None, "{words}");
        assert_eq!(chat.writes("upload.finish"), [upload.clone(), upload]);
        assert!(chat.writes(SEND).is_empty());
        assert!(reads(&chat.workshop, "upload.status").is_empty());
        assert_eq!(chat.writes("upload.begin").len(), 1);
        // Nothing else goes by itself, however long it waits.
        assert!(chat.pending.due_retries_at(1_000., NOW).due.is_empty());
    }
}

#[tokio::test]
async fn files_already_sent_stay_sent_and_later_ones_follow_in_order() {
    let mut chat = Chat::new();
    let names = ["notes.txt", "recording.mov", "late.txt"];
    for (at, name) in names.iter().enumerate() {
        let upload = json!({"upload_id": format!("up-{at}")});
        chat.workshop
            .reply_when(
                "upload.begin",
                json!({"name": name}),
                checked_begin(&format!("up-{at}"), "folder", json!({})),
            )
            .reply_when(
                "upload.chunk",
                upload.clone(),
                bytes(&json!({"result":{"committed":19}})),
            );
        if at == 1 {
            chat.workshop
                .refuse_when("upload.finish", upload, not_permitted());
        } else {
            chat.workshop.reply_when(
                "upload.finish",
                upload,
                placed(&format!("/path/to/project/{name}")),
            );
        }
    }
    chat.workshop.reply(SEND, TAKEN);
    let files = names
        .iter()
        .map(|name| staged(name, "text/plain"))
        .collect();
    let id = chat.send(WORDS, files).await;
    assert_eq!(chat.writes("upload.begin").len(), 2);
    chat.workshop.replace_reply_when(
        "upload.finish",
        json!({"upload_id": "up-1"}),
        &placed("/path/to/project/recording.mov"),
    );
    let taken = chat.press(&id).await;
    assert_eq!(
        (taken.id.as_str(), &taken.state),
        (id.as_str(), &SendState::Taken)
    );
    let begun: Vec<Value> = chat
        .writes("upload.begin")
        .iter()
        .map(|params| params["name"].clone())
        .collect();
    assert_eq!(
        begun,
        [
            json!("notes.txt"),
            json!("recording.mov"),
            json!("late.txt")
        ]
    );
    let finished: Vec<Value> = chat
        .writes("upload.finish")
        .iter()
        .map(|params| params["upload_id"].clone())
        .collect();
    assert_eq!(
        finished,
        [json!("up-0"), json!("up-1"), json!("up-1"), json!("up-2")]
    );
    let sends = chat.writes(SEND);
    assert_eq!(sends.len(), 1);
    assert_eq!(
        sends[0]["text"],
        format!(
            "{WORDS}\n\nUploaded file: /path/to/project/notes.txt\nUploaded file: /path/to/project/recording.mov\nUploaded file: /path/to/project/late.txt"
        )
    );
}

/// A window whose focused Alfonso lives on Workshop, its clock at [`NOW`],
/// with a message whose recording Workshop refused to place in the folder:
/// the window, Workshop, the message's id and the upload's params.
fn refused_in_window() -> (Paired, Arc<Recorder>, String, Value) {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let upload = json!({"upload_id": "up-folder"});
    workshop
        .reply(
            "upload.begin",
            checked_begin("up-folder", "folder", json!({})),
        )
        .reply_when(
            "upload.chunk",
            upload.clone(),
            bytes(&json!({"result":{"committed":19}})),
        )
        .refuse_when("upload.finish", upload.clone(), not_permitted());
    let mut w = linked(&workshop);
    w.rt.update(|s, _| s.clock.pin_sample_at(NOW));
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
    let refused = |rt: &Runtime<App>| {
        rt.state
            .data
            .outbox
            .for_agent(&agent)
            .find(|sent| matches!(sent.state, SendState::NotSent(_)))
            .map(|sent| sent.id.clone())
    };
    w.until("the refused placement's Send again", |rt| {
        refused(rt).is_some_and(|id| rect_of(rt, &format!("sent-retry-{id}")).is_some())
    });
    let id = refused(&w.rt).unwrap();
    crate::gate::take_authorized();
    (w, workshop, id, upload)
}

/// A change to the window made between drawing Send again and pressing it,
/// given the Alfonso and the message's id.
type Change = fn(&mut App, &str, &str);

/// Workshop now lets the folder be written, and takes the message.
fn allow(workshop: &Recorder, upload: &Value) {
    workshop.replace_reply_when(
        "upload.finish",
        upload.clone(),
        include_bytes!(
            "../../../../../fixtures/phone-uploads-not-permitted-v1/03-finish-allowed.json"
        ),
    );
    workshop.reply(SEND, TAKEN);
}

/// Nothing went: the message is as `before` and no computer was asked to
/// place or send anything more.
fn nothing_went(w: &mut Paired, workshop: &Recorder, before: &outbox::Sent) {
    w.idle();
    assert_eq!(
        w.rt.state.data.outbox.get(&before.id).as_ref(),
        Some(before)
    );
    assert_eq!(writes(workshop, "upload.finish").len(), 1);
    assert!(crate::gate::take_authorized().is_empty());
    for computer in [workshop, &*w.here] {
        assert!(writes(computer, SEND).is_empty());
    }
}

#[test]
fn one_press_on_send_again_beside_edit_and_delete_makes_the_finish_again_and_sends() {
    let (mut w, workshop, id, upload) = refused_in_window();
    for does in ["retry", "edit", "delete"] {
        assert!(
            rect_of(&w.rt, &format!("sent-{does}-{id}")).is_some(),
            "{does}"
        );
    }
    assert!(drawn(
        &w.rt,
        "Workshop can't write to this project's folder. Check the folder permissions"
    ));
    // At rest, the window still wakes by the time the offer ends.
    let wake = w.rt.next_wake().expect("a wake before the offer ends");
    assert!(wake.as_secs_f64() <= (UNTIL - NOW) as f64 / 1000. + 0.001);

    allow(&workshop, &upload);
    press(&mut w, &format!("sent-retry-{id}"));
    w.until("the message taken", |rt| {
        rt.state
            .data
            .outbox
            .get(&id)
            .is_some_and(|sent| sent.state == SendState::Taken)
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(writes(&workshop, "upload.begin").len(), 1);
    assert_eq!(writes(&workshop, "upload.chunk").len(), 1);
    assert!(reads(&workshop, "upload.status").is_empty());
    assert_eq!(writes(&workshop, "upload.finish"), [upload.clone(), upload]);
    let sends = assert_only_paired(&w, &workshop, SEND);
    assert_eq!(sends["clientMessageId"], id);
}

#[test]
fn the_offer_leaves_an_idle_chat_when_the_upload_expires() {
    let (mut w, workshop, id, _) = refused_in_window();
    let before = w.rt.state.data.outbox.get(&id).unwrap();
    let wait = (UNTIL - NOW) as f64 / 1000.;
    w.rt.update(|s, _| s.clock.pin_sample_at(UNTIL));
    w.rt.frame(wait);
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, &format!("sent-retry-{id}")).is_none());
    for does in ["edit", "delete"] {
        assert!(
            rect_of(&w.rt, &format!("sent-{does}-{id}")).is_some(),
            "{does}"
        );
    }
    nothing_went(&mut w, &workshop, &before);
}

#[test]
fn a_press_that_no_longer_matches_its_message_or_chat_sends_nothing() {
    let cases: [(&str, Change); 7] = [
        ("expired before it was let go", |s, _, _| {
            s.clock.pin_sample_at(UNTIL)
        }),
        ("another computer", |s, agent, _| {
            let shed = computer(&[agent]);
            place_elsewhere(
                s,
                agent,
                &[(SHED, SHED_BOX, Some(&shed))],
                (SHED_BOX, "Shed"),
            );
            s.data.decide_for_test(agent);
        }),
        ("another runner", |s, _, id| {
            let sent = s
                .data
                .outbox
                .sent
                .iter_mut()
                .find(|sent| sent.id == id)
                .unwrap();
            *sent = sent.clone().with_runner(Some("codex"));
        }),
        ("another session", |s, _, id| {
            let sent = s
                .data
                .outbox
                .sent
                .iter_mut()
                .find(|sent| sent.id == id)
                .unwrap();
            sent.session = "ses_elsewhere".into();
        }),
        ("another harness", |s, _, id| {
            let sent = s
                .data
                .outbox
                .sent
                .iter_mut()
                .find(|sent| sent.id == id)
                .unwrap();
            sent.harness = "codex".into();
        }),
        ("a chat that can't be read", |s, _, id| {
            let sent = s.data.outbox.get(id).unwrap();
            let key = (sent.harness, sent.session);
            let refusal = alfonso_chat::list::follow::Failure::Refused {
                code: transcript::NotReadable::CODE.into(),
                message: "the chat's owner has not allowed apps to read it".into(),
                detail: None,
            };
            s.data.refuse_chat_list(&key, refusal);
        }),
        (
            "an upload with no promise to check the folder",
            |s, _, id| {
                let sent = s
                    .data
                    .outbox
                    .sent
                    .iter_mut()
                    .find(|sent| sent.id == id)
                    .unwrap();
                let legacy = alfonso_core::wire::outbox::Upload::Begun(
                    alfonso_core::wire::upload::Started {
                        id: "up-folder".into(),
                        chunk: 1_048_576,
                        prompt: None,
                        checks_folder_until: None,
                        refused: Some(alfonso_core::wire::upload::Refused {
                            refusal: alfonso_core::wire::upload::Refusal::DestinationNotPermitted,
                            call: alfonso_core::wire::upload::Placing::Finish,
                            then: alfonso_core::wire::upload::Then::Uploads,
                        }),
                    },
                );
                *sent = sent.clone().with_uploads_for_test(vec![legacy]);
            },
        ),
    ];
    for (what, change) in cases {
        let (mut w, workshop, id, upload) = refused_in_window();
        allow(&workshop, &upload);
        let agent = w.agent.clone();
        let shown = w.rt.state.data.chat_at(&agent);
        let mut before = None;
        w.rt.update(|s, tx| {
            change(s, &agent, &id);
            before = s.data.outbox.get(&id);
            s.sent_act(
                2,
                &agent,
                &id,
                (crate::chat::items::Does::TryAgain, false, &shown),
                &format!("sent-retry-{id}"),
                tx,
            );
        });
        let before = before.unwrap();
        assert_eq!(
            w.rt.state.data.outbox.get(&id).as_ref(),
            Some(&before),
            "{what}: the press changed the message"
        );
        nothing_went(&mut w, &workshop, &before);
        // The watches may read the chat again meanwhile; every other change
        // stands, and Send again stays away while it does.
        if what != "a chat that can't be read" {
            assert!(
                rect_of(&w.rt, &format!("sent-retry-{id}")).is_none(),
                "{what}: Send again is still offered"
            );
        }
    }
}

#[test]
fn a_checked_send_again_goes_only_if_nothing_changed_before_its_confirmation() {
    let cases: [(&str, Option<Change>); 4] = [
        ("unchanged", None),
        (
            "expired while the check waited",
            Some(|s, _, _| s.clock.pin_sample_at(UNTIL)),
        ),
        (
            "replaced under the same id",
            Some(|s, _, id| {
                let sent = s
                    .data
                    .outbox
                    .sent
                    .iter_mut()
                    .find(|sent| sent.id == id)
                    .unwrap();
                *sent = sent
                    .clone()
                    .with_attachment_model(Some("Another model".into()));
            }),
        ),
        (
            "bound again to the same computer",
            Some(|s, agent, _| {
                s.data.places.by_agent.remove(agent);
                s.data.decide_for_test(agent);
            }),
        ),
    ];
    for (what, change) in cases {
        let (mut w, workshop, id, upload) = refused_in_window();
        allow(&workshop, &upload);
        let agent = w.agent.clone();
        w.rt.update(|s, _| {
            s.data.sign_ins_transport_epoch = Some(8);
            s.screen_reader.recorded = Some(Checks::new(8));
        });
        assert!(
            w.rt.accessibility_action(&format!("sent-retry-{id}"), Action::Click, None),
            "Send again is drawn"
        );
        w.rt.frame(0.);
        assert_eq!(checks(&mut w).asks.len(), 1, "{what}: no check was asked");
        let before = w.rt.state.data.outbox.get(&id).unwrap();
        assert_eq!(before.state, SendState::NotSent("Workshop can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.".into()));
        if let Some(change) = change {
            if what == "bound again to the same computer" {
                let first = w.rt.state.data.binding_number(&agent);
                w.rt.update(|s, _| change(s, &agent, &id));
                w.hold_elsewhere(
                    &agent,
                    &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
                    (WORKSHOP_BOX, "Workshop"),
                );
                w.until("a new binding to Workshop", |rt| {
                    let number = rt.state.data.binding_number(&agent);
                    number.is_some() && number != first
                });
            } else {
                w.rt.update(|s, _| change(s, &agent, &id));
            }
            let before = w.rt.state.data.outbox.get(&id).unwrap();
            confirm_check(&mut w);
            nothing_went(&mut w, &workshop, &before);
            assert!(checks(&mut w).admitted.is_empty(), "{what}");
            continue;
        }
        assert!(confirm_check(&mut w), "{what}: the check stopped waiting");
        w.until("the message taken", |rt| {
            rt.state
                .data
                .outbox
                .get(&id)
                .is_some_and(|sent| sent.state == SendState::Taken)
        });
        assert_eq!(writes(&workshop, "upload.finish"), [upload.clone(), upload]);
        assert!(reads(&workshop, "upload.status").is_empty());
        assert_eq!(
            assert_only_paired(&w, &workshop, SEND)["clientMessageId"],
            id
        );
    }
}

#[tokio::test]
async fn after_edit_the_words_and_files_go_as_a_new_message_uploaded_afresh() {
    let mut chat = Chat::new();
    let upload = json!({"upload_id": "up-folder"});
    chat.workshop
        .reply(
            "upload.begin",
            checked_begin("up-folder", "folder", json!({})),
        )
        .reply_when(
            "upload.chunk",
            upload.clone(),
            bytes(&json!({"result":{"committed":19}})),
        )
        .refuse_when("upload.finish", upload.clone(), not_permitted());
    let id = chat.send(WORDS, vec![recording()]).await;
    chat.pending.edit(&id);
    let [edited]: [outbox::Sent; 1] = chat.pending.take_editing("agent").try_into().unwrap();
    assert!(chat.pending.get(&id).is_none());
    // The message taken back to edit is offered no Send again.
    assert_eq!(
        chat.pending.resume_placement(
            &id,
            (Some(WORKSHOP), Some(2)),
            &chat.key,
            Some("broca"),
            NOW
        ),
        None
    );

    let fresh = json!({"upload_id": "up-fresh"});
    chat.workshop.replace_reply_when(
        "upload.begin",
        json!({}),
        &checked_begin("up-fresh", "folder", json!({})),
    );
    chat.workshop
        .reply_when(
            "upload.chunk",
            fresh.clone(),
            bytes(&json!({"result":{"committed":19}})),
        )
        .reply_when(
            "upload.finish",
            fresh.clone(),
            placed("/path/to/project/recording.mov"),
        )
        .reply(SEND, TAKEN);
    let new = chat.send(&edited.text, edited.files.clone()).await;
    assert_ne!(new, id);
    assert_eq!(chat.pending.get(&new).unwrap().state, SendState::Taken);
    // The refused upload is never finished or placed again.
    assert_eq!(chat.writes("upload.finish"), [upload, fresh]);
    assert!(chat.writes("upload.place").is_empty());
    assert_eq!(chat.writes("upload.begin").len(), 2);
    assert!(reads(&chat.workshop, "upload.status").is_empty());
}
