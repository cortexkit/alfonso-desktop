use super::*;

const RECORDING: &str = fixture!("chat-restore-unknown/thal-restore-ee2fbfe6.json");
const WAITERS: &str = fixture!("chat-restore-waiters-v1.2/thal-waiters-v1.2-468628ae.json");
const WORDS: &str = "words";
const LINE: &str = "May not have arrived";

fn replay(mut check: impl FnMut(&str, &Value)) {
    let recording: Value = serde_json::from_str(RECORDING).unwrap();
    for (phase, names) in [
        (
            "restore",
            &["fonso", "held", "queued", "quick", "worker"][..],
        ),
        (
            "undo",
            &["carried", "fonso", "held", "queued", "quick", "worker"][..],
        ),
    ] {
        let cases = recording[phase].as_object().unwrap();
        assert_eq!(cases.len(), names.len(), "{phase}");
        for name in names {
            check(&format!("{phase}/{name}"), &cases[*name]);
        }
    }
}

fn outgoing(id: &str, state: SendState) -> Sent {
    let mut sent = message(id, state);
    sent.text = WORDS.into();
    sent
}

fn assert_no_send(pending: &mut Outbox, id: &str, case: &str) {
    assert_eq!(
        pending.offers_at(id, T0),
        [Choice::Delete],
        "{case}: offers"
    );
    assert!(pending.retry(id).is_none(), "{case}: manually retryable");
    assert!(go(pending).is_empty(), "{case}: sent without a press");
    assert!(
        pending.due_retries_at(1e6, T0 + 86_400_000).due.is_empty(),
        "{case}: scheduled a retry"
    );
}

fn assert_unconfirmed(pending: &mut Outbox, id: &str, case: &str) {
    assert_no_send(pending, id, case);
    let sent = pending.get(id).expect("message is kept");
    assert_eq!(sent.state, SendState::Unconfirmed, "{case}");
    assert_eq!(sent.text, WORDS, "{case}");
    let standing = super::super::super::standing(
        &sent,
        None,
        || None,
        || None,
        |_| String::new(),
        (T0, || T0),
        Zone::Utc,
    );
    assert_eq!(standing.line, LINE, "{case}");
}

#[test]
fn recorded_direct_refusals_never_send_again_after_a_new_watch_or_restart() {
    replay(|case, replies| {
        let id = "first";
        let mut pending = with(vec![outgoing(id, SendState::Sending)]);
        pending.ready(id);
        assert_eq!(go(&mut pending), [id], "{case}: initial send");
        let error = serde_json::from_value(replies["direct"].clone()).unwrap();
        let delivery = pending
            .get(id)
            .unwrap()
            .recorded_delivery(Err(CallError::Module(error)));
        pending.apply_delivery_at(id, delivery, T0);

        for (when, mut pending) in [
            ("new watch", pending.clone_for_test()),
            ("restart", reopened(&pending)),
        ] {
            let case = format!("{case}/direct ({when})");
            assert_unconfirmed(&mut pending, id, &case);
            // A new watch that has no entry cannot make the outbox resend.
            let missing = whole(vec![]);
            settle(&mut pending, &missing);
            assert!(asks(&pending, &missing).is_empty(), "{case}: asked again");
            assert!(
                !pending.never_seen(&ids(&[id])),
                "{case}: missing entry changed the send"
            );
            assert_unconfirmed(&mut pending, id, &case);

            pending.enqueue(outgoing("later", SendState::Sending));
            pending.ready("later");
            assert_eq!(go(&mut pending), ["later"], "{case}: subsequent send");
            assert_unconfirmed(&mut pending, id, &case);
        }
    });
}

fn replay_list(form: &str, state: SendState) {
    replay(|case, replies| {
        let case = format!("{case}/{form}");
        let rows = replies[form]["entries"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{case}");
        let held = whole(rows.clone());

        // A second device only has the chat entry, not an outbox message.
        let entry = held.entry(form).unwrap_or_else(|| panic!("{case}: no row"));
        let listed =
            QueuedSend::of_entry(entry).unwrap_or_else(|| panic!("{case}: not a queued send"));
        assert!(
            listed.unconfirmed(),
            "{case}: chat entry is not unconfirmed"
        );
        assert_eq!(listed.client_message_id, form, "{case}");

        let mut pending = with(vec![outgoing(form, state.clone())]);
        let changed = settle(&mut pending, &held);
        assert!(changed.changed && changed.arrived.is_empty(), "{case}");
        assert_unconfirmed(&mut pending, form, &case);
    });
}

#[test]
fn recorded_queued_entries_end_the_send_without_a_retry() {
    replay_list("queued", SendState::Taken);
}

#[test]
fn recorded_held_entries_end_the_send_without_a_retry() {
    replay_list("held", SendState::Held);
}

#[test]
fn restored_waiters_stay_unconfirmed_until_the_undo_list_has_their_id() {
    let waiters: Value = serde_json::from_str(WAITERS).unwrap();
    let refusals: Value = serde_json::from_str(RECORDING).unwrap();
    for form in ["held", "queued"] {
        let id = format!("app-{form}-waiting-at-backup");
        let words = format!("Sample {form}: waiting-at-backup");
        for view in ["full", "simple"] {
            let case = format!("{form}/{view}");
            let restore = recorded_list(&waiters[form]["restore"][view]);
            let undo = recorded_list(&waiters[form]["undo"][view]);
            assert!(restore.entry(&id).is_none(), "{case}");
            let entry = undo.entry(&id).expect("undo lists the waiter by its id");
            assert_eq!(entry.text(), Some(words.as_str()), "{case}");

            let mut sent = message(&id, SendState::Sending);
            sent.text = words.clone();
            let error = serde_json::from_value(refusals["restore"][form]["direct"].clone())
                .expect("a Chat Views refusal");
            let delivery = sent.recorded_delivery(Err(CallError::Module(error)));
            let mut pending = with(vec![sent]);
            pending.apply_delivery_at(&id, delivery, T0);

            for mut pending in [pending.clone_for_test(), reopened(&pending)] {
                assert_eq!(settle(&mut pending, &restore), Settled::default(), "{case}");
                assert_eq!(pending.get(&id).unwrap().state, SendState::Unconfirmed);
                assert!(asks(&pending, &restore).is_empty(), "{case}");
                assert_no_send(&mut pending, &id, &case);

                let arrived = settle(&mut pending, &undo).arrived;
                assert_eq!(
                    arrived,
                    [Arrived {
                        id: id.clone(),
                        message: entry.message.clone(),
                    }],
                    "{case}"
                );
                pending.drop_ids(std::slice::from_ref(&id));
                assert!(pending.get(&id).is_none(), "{case}");
                assert!(settle(&mut pending, &undo).arrived.is_empty(), "{case}");
            }
        }
    }
}

fn recorded_list(value: &Value) -> Held {
    let mut list = Held::new();
    assert_eq!(list.opened(&answer(value.clone())), Taken::Done);
    list
}
