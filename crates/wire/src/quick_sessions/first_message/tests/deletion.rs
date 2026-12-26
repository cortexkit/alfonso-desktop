use super::*;

fn start(s: &mut Setup, rows: &[Value]) -> WatchId {
    let (_, watch, ticket) = start_rail(s, None);
    page(&mut s.sessions, &ticket, rows, None).unwrap();
    watch
}

fn send(sessions: &mut Sessions, row: &RowKey, key: &str) -> (DeleteTicket, Request) {
    let press = sessions.review_delete(row).unwrap();
    sessions.press_delete(&press, key).unwrap()
}

const POSITIVE: &[u8] = br#"{"result":{"deleted":true}}"#;
const POSITIONAL: &[u8] = br#"{"result":[true]}"#;

#[test]
fn held_delete_does_not_authorize_a_replacement_connection() {
    let mut s = Setup::chat();
    let row = chat_row();
    let key = row_key(&row);
    start(&mut s, &[row]);
    let held = s.sessions.review_delete(&key).unwrap();
    s.sessions.connect(&s.input.owner, generation(2));
    assert_eq!(
        s.sessions.press_delete(&held, "fresh"),
        Err(DeleteBlock::StalePress)
    );
    assert_eq!(s.sessions.delete_state(&key), None);
    let (fresh, request) = send(&mut s.sessions, &key, "fresh");
    assert_eq!(fresh.generation(), generation(2));
    assert_eq!(
        request.params(),
        &json!({"id":"qs_chat","request_key":"fresh"})
    );
}

#[test]
fn held_retry_needs_a_fresh_press_after_reconnect_but_keeps_the_request() {
    let mut s = Setup::chat();
    let row = chat_row();
    let key = row_key(&row);
    start(&mut s, &[row]);
    let (first, original) = send(&mut s.sessions, &key, "same");
    s.sessions.delete_reply(&first, Err(&uncertain()));
    let held = s.sessions.review_delete_retry(&key).unwrap();
    s.lose();
    s.sessions.connect(&s.input.owner, generation(2));
    assert_eq!(
        s.sessions.press_delete_retry(&held),
        Err(DeleteBlock::StalePress)
    );
    assert_eq!(s.sessions.delete_state(&key), Some(DeleteState::Ambiguous));
    let fresh = s.sessions.review_delete_retry(&key).unwrap();
    let (retry, request) = s.sessions.press_delete_retry(&fresh).unwrap();
    assert_eq!(retry.generation(), generation(2));
    assert_eq!(request, original);
    assert_eq!(
        s.sessions.delete_reply(&first, Ok(POSITIVE)),
        Some(DeleteOutcome::Received)
    );
    assert_eq!(s.sessions.delete_reply(&retry, Ok(POSITIVE)), None);
    assert_eq!(s.sessions.take_retired().len(), 1);
}

#[test]
fn held_delete_survives_a_replacement_watch_and_another_owners_reconnect() {
    let mut s = Setup::chat();
    let row = chat_row();
    let key = row_key(&row);
    let epoch = start(&mut s, &[row]);
    let other = OwnerKey::new("other-computer");
    s.sessions.connect(&other, generation(1));
    let held = s.sessions.review_delete(&key).unwrap();

    s.sessions.connect(&other, generation(2));
    s.sessions.watch_ended(&epoch);
    let replacement = watch(&mut s.sessions);
    assert_ne!(replacement, epoch);
    assert_eq!(replacement.generation(), generation(1));
    baseline(&mut s.sessions, &replacement);

    let (ticket, request) = s.sessions.press_delete(&held, "fresh").unwrap();
    assert_eq!(ticket.row(), &key);
    assert_eq!(ticket.generation(), generation(1));
    assert_eq!(
        request.params(),
        &json!({"id":"qs_chat","request_key":"fresh"})
    );
    assert_eq!(s.sessions.delete_state(&key), Some(DeleteState::Sending));
}

#[test]
fn positive_delete_receipt_retires_exactly_once_and_keeps_draft() {
    let mut s = Setup::chat();
    let row = chat_row();
    start(&mut s, std::slice::from_ref(&row));
    let key = row_key(&row);
    let (ticket, write) = send(&mut s.sessions, &key, "remove");
    assert_eq!(write.op(), Op::CoreSessionDelete);
    assert_eq!(
        write.params(),
        &json!({"id":"qs_chat","request_key":"remove"})
    );
    assert_eq!(ticket.row(), &key);
    assert_eq!(s.sessions.review_delete(&key), Err(DeleteBlock::Pending));
    assert_eq!(
        s.sessions.delete_reply(&ticket, Ok(POSITIVE)),
        Some(DeleteOutcome::Received)
    );
    assert_eq!(s.sessions.delete_reply(&ticket, Ok(POSITIVE)), None);
    assert_eq!(
        s.sessions.take_retired(),
        [Retired {
            key: key.clone(),
            cause: RetirementCause::DeleteReceipt
        }]
    );
    assert!(s.sessions.row(&key).is_none());
    assert_eq!(s.sessions.delete_state(&key), None);
    assert_eq!(
        s.sessions.review_delete(&key),
        Err(DeleteBlock::RowUnavailable)
    );
    assert_eq!(s.text(), HELLO);
}

#[test]
fn delete_refusal_spends_the_key_without_retiring_the_row() {
    let mut s = Setup::chat();
    let row = chat_row();
    start(&mut s, std::slice::from_ref(&row));
    let key = row_key(&row);
    let (ticket, _) = send(&mut s.sessions, &key, "spent");
    assert!(matches!(
        s.sessions.delete_reply(&ticket, Err(&refused())),
        Some(DeleteOutcome::Refused(_))
    ));
    assert_eq!(s.sessions.delete_state(&key), None);
    assert!(s.sessions.row(&key).is_some());
    let press = s.sessions.review_delete(&key).unwrap();
    assert_eq!(
        s.sessions.press_delete(&press, "spent"),
        Err(DeleteBlock::KeyUsed)
    );
    assert_eq!(
        s.sessions.press_delete(&press, "fresh"),
        Err(DeleteBlock::StalePress)
    );
    let (new, _) = send(&mut s.sessions, &key, "fresh");
    assert_eq!(s.sessions.delete_reply(&ticket, Ok(POSITIVE)), None);
    assert_eq!(s.sessions.delete_state(&key), Some(DeleteState::Sending));
    assert!(s.sessions.take_retired().is_empty());
    assert_eq!(
        s.sessions.delete_reply(&new, Ok(POSITIVE)),
        Some(DeleteOutcome::Received)
    );
}

#[test]
fn negative_and_positional_receipts_are_ambiguous_and_each_retry_press_is_single_use() {
    let mut s = Setup::chat();
    let row = chat_row();
    let key = row_key(&row);
    start(&mut s, &[row]);
    let (initial, write) = send(&mut s.sessions, &key, "same-key");
    assert_eq!(
        s.sessions.delete_reply(&initial, Err(&not_sent())),
        Some(DeleteOutcome::Retryable(DeleteState::NotSent))
    );
    let retry = s.sessions.review_delete_retry(&key).unwrap();
    let (second, repeated) = s.sessions.press_delete_retry(&retry).unwrap();
    assert_eq!(body(write.params()), body(repeated.params()));
    assert_ne!(initial, second);
    assert_eq!(
        s.sessions.delete_reply(&second, Ok(POSITIONAL)),
        Some(DeleteOutcome::Retryable(DeleteState::Ambiguous))
    );
    assert_eq!(
        s.sessions.press_delete_retry(&retry),
        Err(DeleteBlock::StalePress)
    );
    let fresh = s.sessions.review_delete_retry(&key).unwrap();
    assert_eq!(
        s.sessions.press_delete_retry(&retry),
        Err(DeleteBlock::StalePress)
    );
    let (third, _) = s.sessions.press_delete_retry(&fresh).unwrap();
    assert_eq!(s.sessions.delete_reply(&second, Err(&not_sent())), None);
    assert_eq!(s.sessions.delete_state(&key), Some(DeleteState::Sending));
    assert_eq!(
        s.sessions
            .delete_reply(&third, Ok(br#"{"result":{"deleted":false}}"#)),
        Some(DeleteOutcome::Retryable(DeleteState::Ambiguous))
    );
    assert!(s.sessions.row(&key).is_some());
    assert!(s.sessions.take_retired().is_empty());
}

#[test]
fn delete_retry_on_new_link_reuses_key_without_accepting_stale_positional_receipt() {
    let mut s = Setup::chat();
    let row = chat_row();
    let key = row_key(&row);
    start(&mut s, &[row]);
    let (old, write) = send(&mut s.sessions, &key, "same-key");
    s.lose();
    assert_eq!(s.sessions.delete_state(&key), Some(DeleteState::Ambiguous));
    assert_eq!(s.sessions.delete_reply(&old, Ok(POSITIONAL)), None);
    assert_eq!(
        s.sessions.review_delete_retry(&key),
        Err(DeleteBlock::LinkUnavailable)
    );
    s.sessions.connect(&s.input.owner, generation(2));
    let retry = s.sessions.review_delete_retry(&key).unwrap();
    let (new, repeated) = s.sessions.press_delete_retry(&retry).unwrap();
    assert_eq!(repeated, write);
    assert_eq!(new.generation(), generation(2));
    assert_eq!(s.sessions.delete_reply(&old, Ok(POSITIONAL)), None);
    assert_eq!(s.sessions.delete_state(&key), Some(DeleteState::Sending));
    assert!(s.sessions.take_retired().is_empty());
    assert_eq!(
        s.sessions.delete_reply(&old, Ok(POSITIVE)),
        Some(DeleteOutcome::Received)
    );
    assert_eq!(s.sessions.delete_reply(&new, Ok(POSITIVE)), None);
    assert_eq!(s.sessions.take_retired().len(), 1);
}

#[test]
fn a_retired_row_cannot_retry_not_sent_or_ambiguous_deletion() {
    for outcome in [not_sent(), uncertain()] {
        let mut s = Setup::chat();
        let row = chat_row();
        let key = row_key(&row);
        let watch = start(&mut s, &[row]);
        let (ticket, _) = send(&mut s.sessions, &key, "key");
        assert!(matches!(
            s.sessions.delete_reply(&ticket, Err(&outcome)),
            Some(DeleteOutcome::Retryable(_))
        ));
        let retry = s.sessions.review_delete_retry(&key).unwrap();
        s.sessions
            .watch_notice(&watch, br#"{"version":1,"deleted":["qs_chat"]}"#);
        assert_eq!(
            s.sessions.press_delete_retry(&retry),
            Err(DeleteBlock::StalePress)
        );
        assert_eq!(
            s.sessions.review_delete_retry(&key),
            Err(DeleteBlock::RowUnavailable)
        );
        assert_eq!(s.sessions.delete_state(&key), None);
        assert_eq!(s.sessions.delete_reply(&ticket, Ok(POSITIVE)), None);
        assert_eq!(
            s.sessions.take_retired(),
            [Retired {
                key,
                cause: RetirementCause::WatchDeletion
            }]
        );
    }
}

#[test]
fn an_old_positive_receipt_never_releases_another_rows_ticket() {
    let mut s = Setup::chat();
    let a = chat_row();
    let mut b = a.clone();
    b["id"] = json!("row-b");
    b["open_request_key"] = json!("another-key");
    let a_key = row_key(&a);
    let b_key = row_key(&b);
    start(&mut s, &[a, b]);
    let (old, _) = send(&mut s.sessions, &a_key, "delete-a");
    let review_b = s.sessions.review_delete(&b_key).unwrap();
    assert_eq!(
        s.sessions.press_delete(&review_b, "delete-a"),
        Err(DeleteBlock::KeyUsed)
    );
    assert_eq!(s.sessions.delete_state(&a_key), Some(DeleteState::Sending));
    let other = OwnerKey::new("other-computer");
    s.sessions.connect(&other, generation(1));
    assert_eq!(
        s.sessions.review_delete(&RowKey {
            owner: other,
            id: a_key.id.clone()
        }),
        Err(DeleteBlock::RowUnavailable)
    );
    s.lose();
    s.sessions.connect(&s.input.owner, generation(2));
    let (current, _) = send(&mut s.sessions, &b_key, "delete-b");
    assert_eq!(
        s.sessions.delete_reply(&old, Ok(POSITIVE)),
        Some(DeleteOutcome::Received)
    );
    assert_eq!(
        s.sessions.take_retired(),
        [Retired {
            key: a_key,
            cause: RetirementCause::DeleteReceipt
        }]
    );
    assert_eq!(s.sessions.delete_state(&b_key), Some(DeleteState::Sending));
    assert!(s.sessions.row(&b_key).is_some());
    assert_eq!(
        s.sessions.delete_reply(&current, Err(&not_sent())),
        Some(DeleteOutcome::Retryable(DeleteState::NotSent))
    );
}

/// A computer that couldn't write may have begun the delete, so the same key
/// goes again. One that finishes it by itself is never asked twice.
#[test]
fn a_store_that_failed_keeps_the_key_and_a_waiting_delete_takes_no_press() {
    let refused = |code: &str| CallError::Module(subc_protocol::ErrorBody::new(code, "no"));
    let mut s = Setup::chat();
    let row = chat_row();
    let key = row_key(&row);
    start(&mut s, &[row]);
    let (first, write) = send(&mut s.sessions, &key, "one-key");
    assert_eq!(
        s.sessions
            .delete_reply(&first, Err(&refused("session_store_unavailable"))),
        Some(DeleteOutcome::Retryable(DeleteState::Ambiguous))
    );
    let retry = s.sessions.review_delete_retry(&key).unwrap();
    let (second, again) = s.sessions.press_delete_retry(&retry).unwrap();
    assert_eq!(body(write.params()), body(again.params()));
    assert_eq!(
        s.sessions
            .delete_reply(&second, Err(&refused("session_delete_waiting"))),
        Some(DeleteOutcome::Continues)
    );
    assert_eq!(s.sessions.delete_state(&key), Some(DeleteState::Continues));
    assert_eq!(
        s.sessions.review_delete_retry(&key),
        Err(DeleteBlock::NotRetryable)
    );
    assert_eq!(s.sessions.review_delete(&key), Err(DeleteBlock::Pending));
}
