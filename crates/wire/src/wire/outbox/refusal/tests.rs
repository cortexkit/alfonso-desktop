use super::super::{Outbox, SendState, Sent, delivered};
use super::*;
use crate::doctor::from_file;
use crate::wire::transcript;
use subc_client_rs::CallError;

const RECEIVED: i64 = 1_794_850_060_000;

fn immediate(sent: &Sent) -> super::super::Delivery {
    let result =
        Ok(fixture_bytes!("phone-reader-send-host-refused-v1/01-send-refused.json").to_vec());
    delivered(result, sent, RECEIVED, Vec::new(), sent.id.clone())
}

#[test]
fn outbox_refusal_uses_the_recorded_runner_and_the_receipt_facts() {
    for (harness, runner, module) in [
        ("broca", None, "broca"),
        ("opencode", Some("broca"), "broca"),
        ("opencode", Some("thalamus-harness"), "thalamus-harness"),
        ("pi", Some("thalamus-pi"), "thalamus-harness"),
        ("thalamus-pi", None, "thalamus-harness"),
        ("opencode", Some("unknown-host"), "occipital"),
        ("opencode", None, "occipital"),
        ("", None, "occipital"),
    ] {
        let mut sent = Sent::for_test("hello", SendState::Sending).with_runner(runner);
        sent.harness = harness.into();
        let reply = immediate(&sent);
        assert!(reply.renew);
        let mut outbox = Outbox {
            sent: vec![sent],
            ..Outbox::default()
        };
        outbox.apply_delivery("client-1", reply);
        let sent = &outbox.sent[0];
        assert_eq!(sent.state, SendState::HostRefused(None));
        assert_eq!(
            sent.refusal().unwrap().context(),
            FromContext {
                module,
                operation: Some("session.enqueue_user_message"),
                code: "not_delivered",
                class: Some("terminal"),
                message: Some("host_refused"),
                at_ms: RECEIVED as u64,
                session: Some("ses_a"),
            }
        );
    }
}

#[test]
fn outbox_refusal_of_a_queued_send_keeps_its_own_time_and_reason() {
    let page = transcript::page(fixture_bytes!(
        "phone-reader-send-host-refused-v1/02-newest-page.json"
    ))
    .unwrap();
    let entry = &page.queued[0];
    let mut sent = Sent::for_test("hello", SendState::Taken).with_runner(Some("thalamus-pi"));
    sent.id = entry.client_message_id.clone();
    let mut outbox = Outbox {
        sent: vec![sent],
        ..Outbox::default()
    };
    outbox.apply_queue_entry(&entry.client_message_id, entry, RECEIVED);
    assert_eq!(
        outbox.sent[0].refusal().unwrap().context(),
        FromContext {
            module: "thalamus-harness",
            operation: Some("session.enqueue_user_message"),
            code: "host_refused",
            class: None,
            message: Some("provider_error: attachment_unreadable"),
            at_ms: 1_794_850_000_000,
            session: Some("ses_a"),
        }
    );
    for (runner_code, cause, message) in [
        (
            None,
            Some("attachment_unreadable"),
            Some("attachment_unreadable"),
        ),
        (Some("provider_error"), None, Some("provider_error")),
        (None, None, None),
    ] {
        let entry = QueuedSend {
            runner_code: runner_code.map(str::to_owned),
            cause: cause.map(str::to_owned),
            ended_at_ms: None,
            ..entry.clone()
        };
        let refusal = Refusal::queued(&entry, &outbox.sent[0], RECEIVED).unwrap();
        assert_eq!(refusal.context().message, message);
        assert_eq!(refusal.context().at_ms, RECEIVED as u64);
    }
}

#[test]
fn outbox_refusal_of_a_module_error_uses_the_envelope_and_bounds_the_file() {
    let sent = Sent::for_test("hello", SendState::Sending).with_runner(Some("broca"));
    let envelope: subc_protocol::ErrorBody = serde_json::from_slice(fixture_bytes!(
        "phone-uploads-files-need-text-v1/05-send-malformed-control.json"
    ))
    .unwrap();
    let reply = |body| {
        delivered(
            Err(CallError::Module(body)),
            &sent,
            RECEIVED,
            Vec::new(),
            sent.id.clone(),
        )
    };
    let expected = FromContext {
        module: "occipital",
        operation: Some("session.enqueue_user_message"),
        code: "invalid_request",
        class: None,
        message: Some("each part must be {type: \"file\", attachment_id} naming a finished upload"),
        at_ms: RECEIVED as u64,
        session: Some("ses_a"),
    };
    assert_eq!(reply(envelope.clone()).refusal.unwrap().context(), expected);

    // JSON escapes the nulls; the multibyte characters cannot be cut in half.
    let message = "\0😀".repeat(2_000);
    let mut long = envelope;
    long.message = message.clone();
    long.detail = Some(serde_json::json!({"class":"permanent"}));
    let refusal = reply(long).refusal.unwrap();
    assert_eq!(
        refusal.context(),
        FromContext {
            class: Some("permanent"),
            message: Some(&message),
            ..expected
        }
    );
    let encoded = from_file(refusal.context()).unwrap();
    assert!(encoded.truncated);
    assert!(
        encoded.json.len() < 16 * 1024,
        "{} bytes",
        encoded.json.len()
    );
    let decoded: serde_json::Value = serde_json::from_slice(&encoded.json).unwrap();
    let kept = decoded["message"].as_str().unwrap();
    assert!(!kept.is_empty() && kept.len() < message.len() && message.starts_with(kept));
    assert_eq!(
        decoded,
        serde_json::json!({
            "schema": "ck.doctor.from/v1",
            "module": "occipital",
            "operation": "session.enqueue_user_message",
            "code": "invalid_request",
            "class": "permanent",
            "message": kept,
            "at_ms": RECEIVED,
            "session": "ses_a",
        })
    );
}

#[test]
fn outbox_refusal_is_dropped_when_the_message_leaves_the_outbox() {
    let sent = Sent::for_test("hello", SendState::Sending);
    let mut outbox = Outbox {
        sent: vec![sent.clone()],
        ..Outbox::default()
    };
    let refused = immediate(&sent);
    for remove in [
        Outbox::edit,
        Outbox::discard,
        |outbox: &mut Outbox, id: &str| outbox.drop_ids(&[id.into()]),
    ] {
        outbox.apply_delivery("client-1", refused.clone());
        assert!(outbox.sent[0].refusal().is_some());
        remove(&mut outbox, "client-1");
        assert!(outbox.sent.is_empty());
        assert!(outbox.editing.iter().all(|sent| sent.refusal().is_none()));
        outbox.sent.push(sent.clone());
    }
}
