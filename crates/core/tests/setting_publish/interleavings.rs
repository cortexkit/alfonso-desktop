use alfonso_core::panes::settings::shared::admit_with_pair;

use super::{
    Attempt, Edit, EditAction, HELD_DIGEST, MACHINE, OTHER_DIGEST, Press, REVISION, Resend,
    StatusPhase, decode_schema, encode, held, json, predecessor, receipt_reply, row, schema,
    show_pair, unrelated_operation,
};

#[test]
fn late_offline_reply_leaves_the_new_dispatch_answerable() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    let retry = a.complete_with_predecessor(&read).unwrap();
    let first = &a.transport.sends[0].0;
    assert!(
        a.review
            .publish_finished(first, Ok(&receipt_reply("hub_unavailable")))
            .is_none()
    );
    a.unknown(Resend::Held, 2);
    assert!(a.retry().is_none(), "the newer dispatch is still in flight");
    assert!(
        a.review
            .publish_finished(&retry, Ok(&receipt_reply("daemon-plan-published")))
            .is_none()
    );
    a.published(2);
}

#[test]
fn old_publication_settles_before_the_new_dispatch_or_observe_answers() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    let retry = a.complete_with_predecessor(&read).unwrap();
    let observe = a.review.observe(&a.rules, Some(MACHINE)).unwrap();
    let first = &a.transport.sends[0].0;
    assert!(
        a.review
            .publish_finished(first, Ok(&receipt_reply("daemon-plan-published")))
            .is_none()
    );
    a.published(2);
    assert!(a.review.publish_unanswered(&retry).is_none());
    assert!(
        a.review
            .publish_finished(&retry, Ok(&receipt_reply("daemon-plan-stale")))
            .is_none()
    );
    a.review.observe_finished(
        &observe,
        None,
        Some(&row(held(OTHER_DIGEST))),
        &a.rules,
        Some(MACHINE),
    );
    a.published(2);
    assert!(a.retry().is_none());
    assert!(a.review.observe(&a.rules, Some(MACHINE)).is_none());
}

#[test]
fn timed_out_retry_read_cannot_use_proof_or_spend_the_new_press() {
    let mut a = Attempt::lost();
    let old = a.retry_read();
    assert!(a.post_loss(&old, None).is_none());
    let current = a.retry_read();
    assert_ne!(old, current);

    for late_rows in [predecessor(), held(HELD_DIGEST), held(OTHER_DIGEST)] {
        assert!(a.post_loss(&old, Some(&row(late_rows))).is_none());
        a.unknown(Resend::Held, 1);
    }
    assert!(a.complete_with_predecessor(&current).is_some());
    assert!(a.complete_with_predecessor(&current).is_none());
    a.unknown(Resend::Held, 2);
}

#[test]
fn a_proof_only_retry_read_and_an_observe_read_retire_independently() {
    let mut a = Attempt::lost();
    let observe = a.review.observe(&a.rules, Some(MACHINE)).unwrap();
    assert_eq!(observe.phase(), StatusPhase::Observe);
    let old = a.retry_read();
    a.review.cancel_retry_press();
    let other = unrelated_operation();
    a.gate
        .authorize(other.clone(), Press::Direct, a.now)
        .unwrap();

    assert!(a.retry().is_none(), "a proof-only read is still live");
    assert!(a.complete_with_predecessor(&observe).is_none());
    assert!(a.post_loss(&old, None).is_none());
    assert!(a.gate.consume(&other, a.now).is_ok());
    assert!(a.gate.consume(&other, a.now).is_err());
    assert!(a.review.observe(&a.rules, Some(MACHINE)).is_none());

    let fresh = a.retry_read();
    assert!(a.post_loss(&old, Some(&row(held(HELD_DIGEST)))).is_none());
    assert!(a.complete_with_predecessor(&fresh).is_some());
    a.unknown(Resend::Held, 2);
    a.review.observe_finished(
        &observe,
        None,
        Some(&row(held(HELD_DIGEST))),
        &a.rules,
        Some(MACHINE),
    );
    a.published(2);
}

#[test]
fn a_pair_timeout_needs_a_new_clean_pair_and_never_revives_the_old_press() {
    let mut a = Attempt::lost();
    let cancelled = a.retry_read();
    let timed_out = a.refresh();
    a.review
        .pair_finished(&timed_out, None, &a.rules, Some(MACHINE));
    a.unknown(Resend::Held, 1);

    let declaration = schema(true);
    let pair = show_pair(11, 3, false);
    a.complete_pair(&timed_out, &declaration, &pair);
    assert!(a.retry().is_none());
    assert!(a.complete_with_predecessor(&cancelled).is_none());
    assert!(a.retry().is_none(), "a retired refresh is not current");
    a.unknown(Resend::Held, 1);

    let clean = a.refresh();
    a.complete_pair(&clean, &declaration, &pair);
    let fresh = a.retry_read();
    assert!(a.complete_with_predecessor(&cancelled).is_none());
    assert!(a.complete_with_predecessor(&fresh).is_some());
    assert!(a.complete_with_predecessor(&fresh).is_none());
    a.unknown(Resend::Held, 2);
}

#[test]
fn a_clean_pair_does_not_restore_authority_to_a_still_live_retry_read() {
    for (reply, reconciles) in [(predecessor(), false), (held(HELD_DIGEST), true)] {
        let mut a = Attempt::lost();
        let cancelled = a.retry_read();
        let timed_out = a.refresh();
        a.review
            .pair_finished(&timed_out, None, &a.rules, Some(MACHINE));

        let clean = a.refresh();
        a.complete_pair(&clean, &schema(true), &show_pair(11, 3, false));
        assert!(a.retry().is_none(), "the cancelled read is still live");
        assert!(a.post_loss(&cancelled, Some(&row(reply))).is_none());
        if reconciles {
            a.published(1);
        } else {
            a.unknown(Resend::Held, 1);
            let fresh = a.retry_read();
            assert!(a.complete_with_predecessor(&fresh).is_some());
            a.unknown(Resend::Held, 2);
        }
    }
}

#[test]
fn a_changed_declaration_revokes_even_with_identical_shows_and_schema_digest() {
    let integer = decode_schema(&encode(&json!({
        "module_id":"spend", "schema_digest":"test", "schema":{
            "properties":{"limit":{"type":"integer", "x-ck-fleet":true}}
        }
    })))
    .unwrap();
    let original = schema(true);
    let pair = show_pair(11, 3, false);
    let edit = Edit {
        module_id: "spend".into(),
        path: "/limit".into(),
        layer: "fleet".into(),
        project_id: None,
        workspace_id: None,
        action: EditAction::Set(json!(12)),
    };
    assert_eq!(integer.schema_digest, original.schema_digest);
    assert!(admit_with_pair(&integer, &edit, &pair).is_some());

    for changed in [integer, schema(false)] {
        let mut a = Attempt::lost();
        let refresh = a.refresh();
        a.complete_pair(&refresh, &changed, &pair);
        a.unknown(Resend::Revoked, 1);

        let restored = a.refresh();
        a.complete_pair(&restored, &original, &pair);
        assert!(a.retry().is_none());
        a.unknown(Resend::Revoked, 1);
        a.prove_publication();
        a.published(1);
    }
}

#[test]
fn editing_before_or_during_retry_leaves_the_next_gate_reservation_usable() {
    for (post_loss, reconciles_in_read) in [
        (None, false),
        (Some(predecessor()), false),
        (Some(held(HELD_DIGEST)), true),
    ] {
        let mut a = Attempt::lost();
        let read = post_loss.as_ref().map(|_| a.retry_read());
        a.review.edited(REVISION + 1);
        a.unknown(Resend::Revoked, 1);

        // Editing must already have cancelled the old press. A mismatched
        // consume would discard the reservation for the next operation.
        let other = unrelated_operation();
        a.gate
            .authorize(other.clone(), Press::Direct, a.now)
            .unwrap();
        if let Some((ticket, rows)) = read.zip(post_loss) {
            assert!(a.post_loss(&ticket, Some(&row(rows))).is_none());
        }
        assert!(a.retry().is_none());
        assert!(a.gate.consume(&other, a.now).is_ok());
        assert!(a.gate.consume(&other, a.now).is_err());

        if !reconciles_in_read {
            a.unknown(Resend::Revoked, 1);
            a.prove_publication();
        }
        a.published(1); // The key belongs to the dispatched revision, not the edit.
    }
}

#[test]
fn a_replaced_review_cannot_use_its_late_read_in_the_same_window() {
    let mut previous = Attempt::lost();
    let old = previous.retry_read();
    previous.review.cancel_retry_press();
    drop(previous.review);

    let mut current = Attempt {
        gate: previous.gate,
        now: previous.now,
        ..Attempt::lost()
    };
    let read = current.retry_read();
    assert_eq!(old.id().epoch, read.id().epoch);
    assert_ne!(old.id().review, read.id().review);
    assert!(current.complete_with_predecessor(&old).is_none());
    assert!(
        current
            .post_loss(&old, Some(&row(held(HELD_DIGEST))))
            .is_none()
    );
    current.unknown(Resend::Held, 1);
    assert!(current.complete_with_predecessor(&read).is_some());
    assert!(current.complete_with_predecessor(&read).is_none());
    current.unknown(Resend::Held, 2);
}
