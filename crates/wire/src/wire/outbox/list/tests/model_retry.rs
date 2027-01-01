use super::*;
use crate::wire::head_model::{Changed, Selection};

fn home(key: &Key) -> Home<'_> {
    Home {
        agent: "a",
        chat: key,
        runner: Some("runner"),
        computer: None,
        binding: None,
    }
}

fn receipt(id: &str, state: &str, code: &str, rev: u64) -> Value {
    person(
        id,
        rev,
        state,
        json!({"reason":"error","runnerCode":code,"endedAtMs":T0,"retryAfterMs":900_000}),
    )
}

fn quota(id: &str, rev: u64) -> Value {
    receipt(id, "refused", "account_limit_exhausted", rev)
}

fn older_chat(rows: Vec<Value>) -> Held {
    let mut entries = rows;
    entries.push(json!({"id":"chat","kind":"chat","place":"~~","simple":true,"rev":5,"content":{"sender":{"steer":true}}}));
    whole(entries)
}

fn before() -> Selection {
    Selection::plain("provider-a", "model-a")
}
fn after() -> Selection {
    Selection::plain("provider-b", "model-b")
}

fn review(outbox: &Outbox, list: &Held) -> Option<QuotaRetry> {
    QuotaRetry::reviewed(
        outbox,
        &home(&(HARNESS.into(), SESSION.into())),
        list,
        &before(),
        &after(),
    )
}

fn sequence() -> (Outbox, Vec<String>) {
    let mut pending = with(
        ["b", "a", "z"]
            .into_iter()
            .map(|id| message(id, SendState::Taken).with_runner(Some("runner")))
            .collect(),
    );
    let mut z = quota("z", 2);
    z["place"] = "~001797940799999".into();
    let list = whole(vec![
        z,
        quota("a", 4),
        quota("b", 3),
        json!({"id":"chat","kind":"chat","place":"~~","simple":true,"rev":5,"content":{"sender":{"retryUnsent":true}}}),
    ]);
    settle(&mut pending, &list);
    let change = review(&pending, &list).unwrap();
    assert_eq!(
        change
            .messages()
            .map(|sent| sent.id.as_str())
            .collect::<Vec<_>>(),
        ["z", "a", "b"]
    );
    let head = pending.replace_in_order(&change, &after(), T0).unwrap();
    let sequence = ["z", "a", "b"]
        .into_iter()
        .map(|id| {
            pending
                .sent
                .iter()
                .find(|sent| sent.replacing() == Some(id))
                .unwrap()
                .id
                .clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(head, sequence[0]);
    pending.ready(&head);
    assert_eq!(go(&mut pending), sequence[..1]);
    (pending, sequence)
}

fn accepted(pending: &mut Outbox, id: &str) {
    let receipt = json!({"result":{"ok":true,"clientMessageId":id,"held":true}});
    let delivery = pending
        .get(id)
        .unwrap()
        .recorded_delivery(Ok(serde_json::to_vec(&receipt).unwrap()));
    assert_eq!(delivery.state, SendState::Held);
    pending.apply_delivery_at(id, delivery, T0 + 1);
}

#[test]
fn a_stale_or_claimed_answer_cannot_undo_an_earlier_lost_receipt() {
    for raw in [
        fixture!("chat-retry-unsent-v1/04-stale.json"),
        fixture!("chat-retry-unsent-v1/06-claimed.json"),
    ] {
        let (mut pending, ids) = sequence();
        let first = &ids[0];
        let lost = pending
            .get(first)
            .unwrap()
            .recorded_delivery(Ok(Vec::new()));
        assert!(matches!(lost.state, SendState::Unknown(_)));
        pending.apply_delivery_at(first, lost, T0 + 1);
        for restart in [false, true] {
            if restart {
                pending = reopened(&pending);
            }
            assert_eq!(pending.retry(first).as_ref(), Some(first));
            pending.ready(first);
            assert_eq!(go(&mut pending), ids[..1]);
            let reply = Err(CallError::Module(serde_json::from_str(raw).unwrap()));
            let later = pending.get(first).unwrap().recorded_delivery(reply);
            pending.apply_delivery_at(first, later, T0 + 2);
            assert_eq!(pending.get(first).unwrap().replacing(), Some("z"));
            assert!(pending.retry(&ids[1]).is_none());
            assert!(go(&mut pending).is_empty());
        }
        accepted(&mut pending, first);
        assert_eq!(go(&mut pending), ids[1..2]);
    }
}

#[test]
fn a_matching_id_without_acceptance_proof_never_releases_the_next_retry() {
    for mut body in [
        json!({}),
        json!({"held":false}),
        json!({"duplicate":false}),
        json!({"held":false,"duplicate":false}),
    ] {
        let (mut pending, ids) = sequence();
        let first = pending.get(&ids[0]).unwrap();
        body["ok"] = true.into();
        body["clientMessageId"] = ids[0].clone().into();
        let delivery =
            first.recorded_delivery(Ok(serde_json::to_vec(&json!({"result":body})).unwrap()));
        assert!(matches!(delivery.state, SendState::Unknown(_)), "{body}");
        pending.apply_delivery_at(&first.id, delivery, T0 + 1);
        assert!(go(&mut pending).is_empty());
        assert_eq!(pending.retry(&first.id), Some(first.id.clone()));
        pending.ready(&first.id);
        assert_eq!(go(&mut pending), ids[..1]);
        accepted(&mut pending, &first.id);
        assert_eq!(go(&mut pending), ids[1..2]);
    }
}

#[test]
fn a_receipt_for_a_different_id_never_releases_the_next_retry() {
    let (mut pending, ids) = sequence();
    let first = pending.get(&ids[0]).unwrap();
    let wrong = json!({"result":{"ok":true,"clientMessageId":ids[1],"held":true}});
    let delivery = first.recorded_delivery(Ok(serde_json::to_vec(&wrong).unwrap()));
    assert!(matches!(delivery.state, SendState::Unknown(_)));
    pending.apply_delivery_at(&first.id, delivery, T0 + 1);
    assert!(go(&mut pending).is_empty());
    assert_eq!(pending.retry(&first.id), Some(first.id.clone()));
    pending.ready(&first.id);
    assert_eq!(go(&mut pending), ids[..1]);
    accepted(&mut pending, &first.id);
    assert_eq!(go(&mut pending), ids[1..2]);
}

#[test]
fn failing_to_save_the_first_retry_leaves_no_later_request_in_flight() {
    let (mut pending, ids) = sequence();
    let failed = pending.get(&ids[0]).unwrap().unsaved_replacement();
    pending.apply_delivery_at(&ids[0], failed, T0 + 1);
    assert!(go(&mut pending).is_empty());
    for id in ["a", "b"] {
        let unsent = pending.get(id).unwrap();
        assert_eq!(unsent.text, "Ship it");
        assert!(unsent.replacing().is_none());
        assert!(unsent.goes_as_new());
    }
    assert_eq!(pending.retry(&ids[0]), Some(ids[0].clone()));
}

#[test]
fn replacements_follow_chat_order_one_receipt_at_a_time_even_on_equal_clocks() {
    let (mut pending, ids) = sequence();
    assert!(go(&mut pending).is_empty());
    accepted(&mut pending, &ids[0]);
    assert_eq!(go(&mut pending), ids[1..2]);
    accepted(&mut pending, &ids[0]);
    assert!(go(&mut pending).is_empty());
    accepted(&mut pending, &ids[1]);
    assert_eq!(go(&mut pending), ids[2..]);
    assert!(go(&mut pending).is_empty());
}

#[test]
fn losing_the_first_reply_never_lets_a_later_replacement_overtake_it() {
    let (pending, ids) = sequence();
    let mut pending = reopened(&pending);
    let empty = whole(vec![]);
    let requested = asks(&pending, &empty);
    assert_eq!(requested, ids[..1]);
    pending.asked(&requested);
    pending.never_seen(&requested);
    assert!(go(&mut pending).is_empty());
    assert!(pending.retry(&ids[1]).is_none());
    assert_eq!(pending.retry(&ids[0]).as_deref(), Some(ids[0].as_str()));
    pending.ready(&ids[0]);
    assert_eq!(go(&mut pending), ids[..1]);
    accepted(&mut pending, &ids[0]);
    assert_eq!(go(&mut pending), ids[1..2]);
}

#[test]
fn a_chat_observation_can_confirm_a_lost_receipt_but_discard_cannot() {
    let (pending, ids) = sequence();
    let mut after = reopened(&pending);
    let settled = after.settle_from_at(
        SESSION,
        HARNESS,
        &whole(vec![read(&ids[0], 1, "message-1")]),
        T0 + 1,
    );
    assert_eq!(settled.arrived.len(), 1);
    assert_eq!(go(&mut after), ids[1..2]);
    let mut stopped = reopened(&pending);
    stopped.discard(&ids[0]);
    assert!(go(&mut stopped).is_empty());
    for id in ["a", "b"] {
        let unsent = stopped.get(id).unwrap();
        assert_eq!(unsent.text, "Ship it");
        assert!(unsent.replacing().is_none());
    }
}

#[test]
fn the_current_sender_must_explicitly_offer_a_retry() {
    let opening = serde_json::from_str(fixture!("chat-list-retry-unsent-v1/opening.json")).unwrap();
    let notice = serde_json::from_str(fixture!("chat-list-retry-unsent-v1/changed.json")).unwrap();
    let mut chat = Held::new();
    assert_eq!(chat.opened(&opening), Taken::Done);
    assert!(QuotaRetry::supported(&chat));
    assert_eq!(chat.noticed(&notice), Taken::Done);
    assert!(!QuotaRetry::supported(&chat));
}

#[test]
fn withdrawing_a_retry_is_not_the_same_as_an_older_chat_service() {
    let opening = serde_json::from_str(fixture!("chat-list-retry-unsent-v3/opening.json")).unwrap();
    let notice = serde_json::from_str(fixture!("chat-list-retry-unsent-v3/changed.json")).unwrap();
    let older = serde_json::from_str(fixture!("chat-list-retry-unsent-v3/older.json")).unwrap();
    let mut chat = Held::new();
    assert!(!QuotaRetry::older_sender(&chat));
    assert_eq!(chat.opened(&opening), Taken::Done);
    assert!(QuotaRetry::supported(&chat));
    assert!(!QuotaRetry::older_sender(&chat));
    assert_eq!(chat.noticed(&notice), Taken::Done);
    assert!(!QuotaRetry::supported(&chat));
    assert!(!QuotaRetry::older_sender(&chat));
    let mut old = Held::new();
    assert_eq!(old.opened(&older), Taken::Done);
    assert!(!QuotaRetry::supported(&old));
    assert!(QuotaRetry::older_sender(&old));
}

#[test]
fn a_model_change_keeps_the_user_message_and_picture_on_a_fifteen_minute_quota_refusal() {
    let mut outbox = outbox(SendState::Taken);
    let sent = &mut outbox.sent[0];
    sent.runner = Some("runner".into());
    sent.steer = true;
    sent.files.push(Staged {
        name: "example.jpg".into(),
        mime: "image/jpeg".into(),
        bytes: Arc::from([1, 2, 3]),
    });
    let list = older_chat(vec![quota("c-1", 1)]);
    settle(&mut outbox, &list);
    assert_eq!(outbox.sent[0].not_before, Some(T0 + 900_000));
    assert!(
        outbox.wait_for_accounts().is_empty(),
        "not an outstanding send"
    );
    let key = (HARNESS.into(), SESSION.into());
    let reply = Changed {
        agent_id: Some("a".into()),
        model: after(),
        changed: true,
        refresh: None,
        model_from: None,
    };
    let change = review(&outbox, &list).unwrap();
    let accepted = change
        .clone()
        .confirmed(&reply, &outbox, &home(&key), &list)
        .unwrap();
    let original = accepted.messages().next().unwrap();
    assert_eq!(original.text, "Ship it");
    assert_eq!(&*original.files[0].bytes, &[1, 2, 3]);
    assert_eq!(original.id, "c-1");
    assert!(Arc::ptr_eq(
        &original.files[0].bytes,
        &outbox.sent[0].files[0].bytes
    ));
    assert!(
        change
            .clone()
            .confirmed(
                &Changed {
                    changed: false,
                    ..reply.clone()
                },
                &outbox,
                &home(&key),
                &list
            )
            .is_none()
    );
    assert!(
        change
            .clone()
            .confirmed(
                &Changed {
                    model: before(),
                    ..reply.clone()
                },
                &outbox,
                &home(&key),
                &list
            )
            .is_none()
    );
    for replacement in [
        read("c-1", 2, "arrived"),
        withdrawn("c-1", 2),
        quota("c-1", 2),
        person("c-1", 2, "unknown", json!({})),
    ] {
        assert!(
            change
                .clone()
                .confirmed(&reply, &outbox, &home(&key), &older_chat(vec![replacement]))
                .is_none()
        );
    }
    outbox.sent[0].files[0].bytes = Arc::from([1, 2, 4]);
    assert!(
        change
            .confirmed(&reply, &outbox, &home(&key), &list)
            .is_none()
    );
    assert!(go(&mut outbox).is_empty());
}

#[test]
fn a_different_chat_or_a_different_reason_cannot_receive_an_automatic_retry() {
    let key = (HARNESS.into(), SESSION.into());
    let list = older_chat(vec![quota("c-1", 1)]);
    let mut eligible = outbox(SendState::Taken);
    eligible.sent[0].runner = Some("runner".into());
    settle(&mut eligible, &list);
    assert!(review(&eligible, &list).is_some());
    let mut effort = before();
    effort.variant = Some("high".into());
    assert!(QuotaRetry::reviewed(&eligible, &home(&key), &list, &before(), &effort).is_none());
    let other = (HARNESS.into(), "ses_b".into());
    for moved in [
        home(&other),
        Home {
            agent: "b",
            ..home(&key)
        },
        Home {
            runner: Some("other"),
            ..home(&key)
        },
        Home {
            computer: Some("peer"),
            binding: Some(2),
            ..home(&key)
        },
    ] {
        assert!(QuotaRetry::reviewed(&eligible, &moved, &list, &before(), &after()).is_none());
    }
    for row in [
        receipt("c-1", "unknown", "account_limit_exhausted", 1),
        receipt("c-1", "refused", "concurrency_full", 1),
        receipt("c-1", "refused", "account_selection_refused", 1),
        read("c-1", 1, "arrived"),
        person("c-1", 1, "waiting", json!({})),
    ] {
        let mut no = outbox(SendState::Taken);
        no.sent[0].runner = Some("runner".into());
        let held = older_chat(vec![row]);
        settle(&mut no, &held);
        assert!(review(&no, &held).is_none());
    }
}
