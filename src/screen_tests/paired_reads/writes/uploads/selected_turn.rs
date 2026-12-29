use super::*;
use alfonso_chat::list::shared::{Held, Taken};
use alfonso_core::wire::head_model::Selection;

const RETRY: &str = "session.retry_unsent";

/// A picture queued as a steer on the old model. Its first upload was
/// consumed before the quota refusal. Reusing the attachment id cannot work.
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
    for (round, upload) in ["fresh", "another"].iter().enumerate() {
        let target = Recorder::new();
        target.reply("upload.begin",bytes(&json!({"result":{"chunk_bytes":100,"destination":"prompt","upload_id":upload}})))
            .reply("upload.chunk",bytes(&json!({"result":{"committed":23}})))
            .reply("upload.finish",bytes(&json!({"result":{"attachment_id":upload}})));
        // A truncated answer gives the client no receipt. The replay has
        // a fresh file reference for the same bytes and the same intent.
        let receipt = if round == 0 {
            json!({})
        } else {
            json!({"result":{"ok":true,"duplicate":true,"clientMessageId":id}})
        };
        target.reply(RETRY, bytes(&receipt));
        let link = Write::new(target.conn(WORKSHOP), Default::default());
        let delivered = deliver_at_once(link, pending.get(&id).unwrap()).await;
        assert_eq!(
            writes(&target, RETRY),
            [json!({
                "clientMessageId":id,"previousClientMessageId":"first","harness":"broca","session":"s","text":WORDS,
                "parts":[{"type":"file","filename":"diagram.png","mime":"image/png","attachment_id":upload}],
                "model":{"provider":"sample","model":"green","serviceTier":"fast","variant":"high"}
            })]
        );
        for forbidden in [SEND, PROMOTE, "session.chat_take_back", "upload.place"] {
            assert!(writes(&target, forbidden).is_empty());
        }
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
async fn a_retry_that_cannot_attach_the_picture_does_not_place_it_in_the_project() {
    let (pending, id) = replacing();
    let target = Recorder::new();
    target.reply(
        "upload.begin",
        bytes(&json!({"result":{"chunk_bytes":100,"destination":"folder","upload_id":"folder"}})),
    );
    let link = Write::new(target.conn(WORKSHOP), Default::default());
    let delivered = deliver_at_once(link, pending.get(&id).unwrap()).await;
    assert!(matches!(delivered.state, SendState::NotSent(_)));
    assert_eq!(target.asked().len(), 1);
    assert_eq!(target.asked()[0].method, "upload.begin");
}
