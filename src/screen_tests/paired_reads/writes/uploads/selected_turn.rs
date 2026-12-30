use super::*;
use alfonso_chat::list::shared::{Held, Taken};
use alfonso_core::wire::head_model::Selection;

const RETRY: &str = "session.retry_unsent";

/// A picture queued to guide the old model's reply. Chat Views must recover the
/// original file; the desktop cannot recreate it from its old upload id.
fn replacing() -> (outbox::Outbox, String) {
    let file = Staged {
        name: "diagram.png".into(),
        mime: "image/png".into(),
        bytes: vec![0; 23].into(),
    };
    let mut sent = outbox::new_sent(
        "agent",
        &("broca".into(), "s".into()),
        WORDS.into(),
        vec![file],
        1,
        true,
        READY,
    )
    .to_computer(Some(WORKSHOP), Some(1))
    .with_runner(Some("broca"))
    .with_uploads_for_test(vec![Upload::Held {
        attachment: "used".into(),
        upload: "old-upload".into(),
        media_only: Some(true),
        checks_folder_until: None,
        refused: None,
    }]);
    sent.id = "first".into();
    sent.state = SendState::Taken;
    let mut pending = outbox::Outbox::default();
    pending.sent.push(sent);
    let mut list = Held::new();
    let opening=serde_json::from_value(json!({
        "log":"sample", "asOf":1, "stretches":[{}], "entries":[{
            "id":"first","kind":"person","state":"refused","simple":true,"rev":1,"place":"~00001",
            "content":{"reason":"error","runnerCode":"account_limit_exhausted","retryAfterMs":900000}
        }]
    })).unwrap();
    assert_eq!(list.opened(&opening), Taken::Done);
    assert!(pending.settle_from_at("s", "broca", &list, 2).changed);
    let model = Selection {
        provider: "sample".into(),
        model: "green".into(),
        variant: Some("high".into()),
        service_tier: Some("fast".into()),
    };
    let id = pending
        .replace_quota(&pending.get("first").unwrap(), &model, 3)
        .unwrap();
    (pending, id)
}

#[tokio::test]
async fn a_lost_retry_receipt_reuses_both_ids_and_never_uses_an_ordinary_send() {
    let (mut pending, id) = replacing();
    for round in 0..2 {
        let target = Recorder::new();
        // A truncated answer gives the client no receipt. The replay asks
        // for the original under the same pair of ids.
        let receipt = if round == 0 {
            json!({})
        } else {
            json!({"result":{"ok":true,"duplicate":true,"clientMessageId":id}})
        };
        target.reply(RETRY, bytes(&receipt));
        let link = Write::new(target.conn(WORKSHOP), Default::default());
        let delivered = deliver_at_once(link, pending.get(&id).unwrap()).await;
        assert_eq!(target.asked().len(), 1, "no upload or ordinary send");
        assert_eq!(
            writes(&target, RETRY),
            [json!({
                "clientMessageId":id,"previousClientMessageId":"first","harness":"broca","session":"s"
            })]
        );
        pending.apply_delivery(&id, delivered);
        if round == 0 {
            assert!(matches!(
                pending.get(&id).unwrap().state,
                SendState::Unknown(_)
            ));
            assert_eq!(pending.retry(&id).as_deref(), Some(id.as_str()));
        } else {
            assert_eq!(pending.get(&id).unwrap().state, SendState::Taken);
            assert!(pending.begin_promote(&id).is_none());
        }
    }
}

#[tokio::test]
async fn a_caption_never_leaves_when_the_service_cannot_recover_the_picture() {
    let (pending, id) = replacing();
    let target = Recorder::new();
    target.refuse_when(
        RETRY,
        json!({"previousClientMessageId":"first","clientMessageId":id}),
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/chat-retry-unsent-v2/02-missing.json"
        )),
    );
    let link = Write::new(target.conn(WORKSHOP), Default::default());
    let delivered = deliver_at_once(link, pending.get(&id).unwrap()).await;
    assert!(matches!(delivered.state, SendState::NotSent(_)));
    assert_eq!(target.asked().len(), 1);
    assert_eq!(target.asked()[0].method, RETRY);
    assert_eq!(pending.get(&id).unwrap().files.len(), 1);
}

#[test]
fn a_listed_photo_retry_only_goes_to_its_paired_chat_with_the_offer() {
    let workshop = computer(&[&focus_agent()]);
    workshop.refuse_when(
        RETRY,
        json!({"previousClientMessageId":"phone-photo"}),
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/chat-retry-unsent-v2/02-missing.json"
        )),
    );
    let mut w = linked(&workshop);
    let agent = w.agent.clone();
    let folder = std::env::temp_dir().join(format!("listed-photo-{}", outbox::new_id()));
    std::fs::create_dir_all(&folder).unwrap();
    const BUTTON: &str = "sent-retry-phone-photo";
    let chat = remote_home(&agent);
    w.rt.update(|s, _| {
        *s.drafts = crate::drafts::DraftsFile::open(Some(&folder));
        s.data.scene_head(&agent, &chat);
        let mut details = s.data.details_of(&agent).cloned().unwrap_or_default();
        details.head = Some((chat.0.clone(), serde_json::from_value(json!({"provider":"sample", "model":"green"})).unwrap()));
        s.data.details.apply(agent.clone(), Ok((details, vec![])));
        let page = json!({"log":"remote-photo", "asOf":2, "stretches":[{}], "entries":[{
            "id":"chat", "kind":"chat", "simple":true, "rev":1, "place":"~",
            "content":{"sender":{"retryUnsent":false}, "activity":{"state":"idle"}}
        }, {
            "id":"phone-photo", "kind":"person", "state":"refused", "simple":true,
            "rev":2, "place":"~001797940800000", "content":{"state":"unsent", "reason":"error",
                "text":"Photo from the phone", "parts":[{"type":"file", "filename":"phone.png", "mime":"image/png",
                    "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}]}
        }]});
        s.data.hold_chat_as(&chat, &serde_json::from_value(page).unwrap(), s.app_clock_ms());
    });
    w.until("the paired phone photo", |rt| {
        drawn(rt, "Photo from the phone")
    });
    assert!(rect_of(&w.rt, BUTTON).is_none());
    w.rt.update(|s, _| {
        s.data
            .chat_stands_now(&chat, json!({"sender":{"retryUnsent":true}}));
    });
    w.until("the paired computer's Send again", |rt| {
        rect_of(rt, BUTTON).is_some()
    });
    press(&mut w, BUTTON);
    w.until("the guarded retry on Workshop", |_| {
        !writes(&workshop, RETRY).is_empty()
    });
    let request = assert_only_paired(&w, &workshop, RETRY);
    assert_eq!(
        request,
        json!({
            "harness": chat.0, "session": chat.1, "previousClientMessageId": "phone-photo",
            "clientMessageId": request["clientMessageId"],
        })
    );
    assert!(
        request["clientMessageId"]
            .as_str()
            .is_some_and(|id| id != "phone-photo" && !id.is_empty())
    );
    for method in [SEND, "upload.begin", "session.chat_take_back"] {
        assert!(writes(&workshop, method).is_empty());
        assert!(writes(&w.here, method).is_empty());
    }
    drop(w);
    std::fs::remove_dir_all(folder).unwrap();
}
