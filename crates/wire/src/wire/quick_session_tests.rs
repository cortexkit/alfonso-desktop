//! A quick session can accept messages without an agent or a command subject.
//! The first page identifies what this chat permits.

use super::{Op, commands, outbox, transcript};
use serde_json::Value;
use subc_client_rs::CallError;

fn frame(host: &str, name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "../../fixtures/phone-reader-quick-session-v1/{host}-{name}.json"
    ))
    .unwrap()
}

fn request(host: &str, name: &str, op: Op) -> Value {
    let envelope: Value = serde_json::from_slice(&frame(host, &format!("{name}.request"))).unwrap();
    assert_eq!(envelope["method"], op.name());
    envelope["params"].clone()
}

#[test]
fn both_runners_grant_a_sender_without_an_alfonso() {
    for (host, harness, system, promotes) in [
        ("model-runner", "broca", "turn_system", false),
        ("opencode2", "opencode2", "turn_system_cleared", true),
    ] {
        let page = frame(host, "01-page");
        let messages = transcript::page_messages(&page);
        let input = request(host, "01-page", Op::OccipitalTranscriptPage);
        assert_eq!(input["harness"], harness);
        assert_eq!(messages.len(), 2);
        let answer = if promotes {
            "PROBE_DONE"
        } else {
            "The sample shelf is ready."
        };
        assert_eq!(messages[1].parts, [transcript::Part::Text(answer.into())]);
        let body = frame(host, "02-details");
        assert_eq!(
            request(host, "02-details", Op::OccipitalSessionDetails),
            commands::details_request(input["session"].as_str().unwrap(), harness)
        );
        assert!(commands::decode_subject(&body).unwrap().is_none());
        let detail: Value = serde_json::from_slice(&body).unwrap();
        let sender: transcript::Sender =
            serde_json::from_value(detail["result"]["sender"].clone()).unwrap();
        let page: Value = serde_json::from_slice(&page).unwrap();
        assert_eq!(page["result"]["sender"], detail["result"]["sender"]);
        assert!(sender.interrupt && sender.steers());
        assert_eq!(sender.promote, promotes);
        assert!(sender.modes.iter().any(|mode| mode == "idle_start"));
        assert!(sender.modes.iter().any(|mode| mode == system));
        let sent = request(host, "03-send", Op::OccipitalSendMessage);
        let stop = request(host, "04-stop", Op::OccipitalStop);
        for operation in [&sent, &stop] {
            assert_eq!(operation["harness"], harness);
            assert_eq!(operation["session"], input["session"]);
        }
        assert_eq!(
            outbox::outcome(Ok(frame(host, "03-send"))),
            outbox::SendState::Taken
        );
        assert_eq!(
            transcript::stop_outcome(Ok(frame(host, "04-stop"))).unwrap(),
            transcript::Stopped::Stopped
        );
        let refusal = serde_json::from_slice(&frame(host, "05-send-not-granted")).unwrap();
        assert!(matches!(
            outbox::outcome(Err(CallError::Module(refusal))),
            outbox::SendState::HostRefused(_)
        ));
    }
}

#[test]
fn released_empty_and_missing_quick_sessions_stay_distinct() {
    let released = transcript::page_messages(&frame("opencode2", "06-page-released"));
    assert!(!released.is_empty());
    assert!(transcript::page_messages(&frame("opencode2", "07-page-never-held")).is_empty());
    for name in ["07-page-never-held", "08-page-deleted", "09-page-ambiguous"] {
        let bytes = frame("model-runner", name);
        let refusal: subc_protocol::ErrorBody = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(refusal.code, "session_unknown");
    }
}

#[test]
fn a_picture_goes_to_a_quick_session_and_stands_in_its_turn() {
    use transcript::{Part, ReadError};

    for (host, harness, answer, size) in [
        (
            "model-runner",
            "broca",
            "The shelf has one sample detail.",
            3592,
        ),
        ("opencode2", "opencode2", "PROBE_DONE", 70),
    ] {
        let body = |name: &str| {
            std::fs::read(format!(
                "../../fixtures/phone-reader-quick-session-v2/{host}-{name}.json"
            ))
            .unwrap()
        };
        let params = |name: &str, op: Op| {
            let envelope: Value =
                serde_json::from_slice(&body(&format!("{name}.request"))).unwrap();
            assert_eq!(envelope["method"], op.name());
            let p = &envelope["params"];
            assert_eq!(p["harness"], harness);
            assert_eq!(p["session"], "quick-session");
            p.clone()
        };
        assert_eq!(transcript::page_messages(&body("01-page")).len(), 2);
        let details = body("02-details");
        assert_eq!(commands::decode_subject(&details).unwrap(), None);
        let subject = commands::decode_subject(&body("11-details-recorded"))
            .unwrap()
            .unwrap();
        assert_eq!(subject.harness, harness);
        assert_eq!(subject.session, "quick-session");

        let turns = body("04-claim");
        let turns: Value = serde_json::from_slice(&turns).unwrap();
        let turns: Vec<transcript::Message> =
            serde_json::from_value(turns["result"]["newTurns"].clone()).unwrap();
        let files = turns
            .iter()
            .flat_map(|m| &m.parts)
            .filter_map(|part| match part {
                Part::File {
                    mime,
                    bytes,
                    sha256,
                    ..
                } => Some((mime.as_deref(), *bytes, sha256.as_deref())),
                _ => None,
            })
            .collect::<Vec<_>>();
        let begin = params("06-upload-begin", Op::OccipitalUploadBegin);
        let hash = begin["sha256"].as_str().unwrap();
        assert_eq!(files, [(Some("image/png"), Some(size), Some(hash))]);
        assert_eq!(begin["prompt"], true);
        assert_eq!(begin["size"], size);
        let said = turns.iter().flat_map(|m| &m.parts);
        assert!(
            said.into_iter()
                .any(|part| *part == Part::Text(answer.into()))
        );
        let sent = params("09-send-picture", Op::OccipitalSendMessage);
        assert_eq!(sent["parts"][0]["type"], "file");
        assert_eq!(
            outbox::outcome(Ok(body("09-send-picture"))),
            outbox::SendState::Taken
        );
        let refusal: subc_protocol::ErrorBody =
            serde_json::from_slice(&body("10-page-lookup-failed")).unwrap();
        assert_eq!(refusal.code, "provider_unavailable");
        let failure = super::transcript::read_error(
            Op::OccipitalTranscriptPage,
            &CallError::Module(refusal),
            || (),
        );
        assert!(matches!(failure, ReadError::Failed(())));
    }
}
