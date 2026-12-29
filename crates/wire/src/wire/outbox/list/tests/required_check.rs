use super::*;

const CODE: &str = "pre_user_unavailable";

fn direct(class: &str) -> Result<Vec<u8>, CallError> {
    let mut error = subc_protocol::ErrorBody::new("runner_refused", "required check unavailable");
    error.detail = Some(json!({"class":class, "runnerCode":CODE}));
    Err(CallError::Module(error))
}

fn receipt(terminal: bool) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({"result":{
        "ok":false,"terminal":terminal,"code":"not_delivered","runnerCode":CODE
    }}))
    .unwrap())
}

fn finish(answer: Result<Vec<u8>, CallError>, uncertain: bool) -> Outbox {
    let mut pending = outbox(SendState::Sending);
    pending.sent[0].uncertain = uncertain;
    let delivery = pending.sent[0].recorded_delivery(answer);
    pending.apply_delivery_at("c-1", delivery, T0);
    pending
}

fn offers(pending: &Outbox) -> bool {
    let sent = &pending.sent[0];
    let row = crate::wire::outbox::standing(
        sent,
        None,
        || Some("Abel"),
        || None,
        |_| "9:41".into(),
        (T0, || T0),
        Zone::Local,
    );
    if row.try_again {
        assert_eq!(
            row.reason.as_deref(),
            Some("A part of CortexKit couldn’t check your message.")
        );
    }
    assert!(!sent.resends());
    row.try_again
}

#[test]
fn manual_retry_requires_a_definitive_answer_and_respects_the_original_id() {
    let pending = finish(direct("final"), false);
    assert!(offers(&pending));
    let mut pending = reopened(&pending);
    assert!(offers(&pending));
    assert!(go(&mut pending).is_empty());
    let retry = pending.retry("c-1").unwrap();
    assert_eq!(retry, "c-1");
    assert_eq!(pending.get(&retry).unwrap().text, "Ship it");
}

#[test]
fn uncertain_earlier_attempts_and_incomplete_answers_offer_no_retry() {
    for (answer, uncertain) in [
        (direct("final"), true),
        (receipt(true), true),
        (receipt(true), false),
        (Ok(serde_json::to_vec(&json!({"result":{"ok":false,"terminal":true,"code":"not_delivered","reason":"error","runnerCode":CODE}})).unwrap()), false),
        (Ok(serde_json::to_vec(&json!({"result":{"ok":false,"terminal":true,"code":"not_delivered","reason":CODE}})).unwrap()), false),
        (direct("transient"), false),
        (receipt(false), false),
    ] {
        let mut pending = finish(answer, uncertain);
        assert!(!offers(&pending));
        assert!(pending.retry("c-1").is_none());
        let mut pending = reopened(&pending);
        assert!(!offers(&pending));
        assert!(pending.retry("c-1").is_none());
        assert!(go(&mut pending).is_empty());
    }
}

#[test]
fn a_listed_refusal_cannot_say_whether_the_turn_started() {
    for reason in ["start_refused", "routing_refused", "error"] {
        let mut pending = outbox(SendState::Taken);
        let held = whole(vec![person(
            "c-1",
            1,
            "refused",
            json!({
                "reason":reason, "runnerCode":CODE, "text":"Ship it"
            }),
        )]);
        assert!(pending.settle_from_at(SESSION, HARNESS, &held, T0).changed);
        assert!(!offers(&pending));
        assert!(pending.retry("c-1").is_none());
        assert!(go(&mut pending).is_empty());
    }
}
