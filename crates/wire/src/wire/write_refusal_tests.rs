use super::*;
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

const CODE: &str = "zz_unknown_code";
const MESSAGE: &str = "SENTINEL module text";
#[test]
fn chat_runner_refusals_follow_the_class_and_hold_only_the_named_time() {
    use outbox::{SendState, Sent, Tone, standing};
    let choices = |change: &Value, code: &str, not_before, now| {
        let mut body = ErrorBody::new(code, MESSAGE);
        body.detail = Some(change.clone());
        let reply = Err(CallError::Module(body));
        let hold = outbox::account_wait(&reply).map(|wait| wait.as_millis() as i64);
        assert_eq!(
            hold, not_before,
            "the retry hold must use just retryAfterMs"
        );
        let state = outbox::outcome(reply);
        let mut sent = Sent::for_test("a message", state);
        sent.not_before = not_before;
        standing(
            &sent,
            None,
            || None,
            || None,
            |at| {
                assert_eq!(Some(at), not_before);
                "16:12".into()
            },
            (now, || now),
            crate::clock::Zone::Local,
        )
    };
    let busy = "Not sent: a service on this computer is starting or busy";
    for (code, detail, until, now, line, tone, retry, edit, discard, reason) in [
        (
            "runner_refused",
            json!({"class":"transient","runnerCode":CODE}),
            None,
            0,
            busy,
            Tone::Temporary,
            true,
            false,
            true,
            None,
        ),
        (
            "runner_refused",
            json!({"class":"transient","retryAfterMs":5}),
            Some(5),
            0,
            "Not sent: a service on this computer is starting or busy. Send again from 16:12",
            Tone::Temporary,
            false,
            false,
            true,
            None,
        ),
        (
            "runner_refused",
            json!({"class":"transient","retryAfterMs":5}),
            Some(5),
            5,
            busy,
            Tone::Temporary,
            true,
            false,
            true,
            None,
        ),
        (
            "runner_refused",
            json!({"class":"anything_new","runnerCode":CODE}),
            None,
            0,
            "Couldn’t be sent",
            Tone::Danger,
            false,
            true,
            false,
            Some("This Fonso’s runner refused the message."),
        ),
        (
            "runner_refused",
            json!({"runnerCode":CODE}),
            None,
            0,
            "Couldn’t be sent",
            Tone::Danger,
            false,
            true,
            false,
            Some(outbox::UNKNOWN_REFUSAL),
        ),
        (
            CODE,
            json!({"class":"transient"}),
            None,
            0,
            "Couldn’t be sent",
            Tone::Danger,
            false,
            true,
            false,
            Some(outbox::UNKNOWN_REFUSAL),
        ),
    ] {
        let shown = choices(&detail, code, until, now);
        assert_eq!(shown.line, line, "{code} {detail} at {now}");
        assert_eq!(
            (
                shown.tone,
                shown.try_again,
                shown.edit,
                shown.discard,
                shown.reason.as_deref()
            ),
            (tone, retry, edit, discard, reason),
            "{code} {detail} at {now}"
        );
    }
    let receipt = outbox::outcome(Ok(
        br#"{"result":{"ok":false,"code":"zz_unknown_code"}}"#.to_vec()
    ));
    assert_eq!(
        receipt,
        SendState::HostRefused(Some(outbox::UNKNOWN_REFUSAL.into()))
    );
    let malformed = outbox::outcome(Ok(b"unreadable".to_vec()));
    assert_eq!(
        malformed,
        SendState::Unknown("the answer could not be read".into())
    );
}

#[test]
fn the_actual_send_outcome_logs_all_raw_refusal_fields_once() {
    let mut body = ErrorBody::new("runner_refused", MESSAGE);
    body.detail = Some(json!({"class":"transient","runnerCode":CODE}));
    let lines = crate::log::capture(|| {
        let _ = outbox::outcome(Err(CallError::Module(body)));
    });
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].ends_with("occipital session.enqueue_user_message refused: code=\"runner_refused\" class=Some(\"transient\") runnerCode=Some(\"zz_unknown_code\") message=\"SENTINEL module text\"\n"), "{lines:?}");
}
