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
        let page = transcript::page(&frame(host, "01-page")).unwrap();
        let input = request(host, "01-page", Op::OccipitalTranscriptPage);
        assert_eq!(input["harness"], harness);
        assert_eq!(page.messages.len(), 2);
        assert!(page.unreadable.is_empty());
        assert_eq!(
            page.messages[1].prose().0,
            if promotes {
                "PROBE_DONE"
            } else {
                "The sample shelf is ready."
            }
        );
        let body = frame(host, "02-details");
        assert_eq!(
            request(host, "02-details", Op::OccipitalSessionDetails),
            commands::details_request(input["session"].as_str().unwrap(), harness)
        );
        assert!(commands::decode_subject(&body).unwrap().is_none());
        assert!(
            transcript::chat_details(&body)
                .unwrap()
                .message_tool
                .is_none()
        );
        let detail: Value = serde_json::from_slice(&body).unwrap();
        let sender: transcript::Sender =
            serde_json::from_value(detail["result"]["sender"].clone()).unwrap();
        assert_eq!(page.sender.as_ref(), Some(&sender));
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
    let released = transcript::page(&frame("opencode2", "06-page-released")).unwrap();
    assert!(!released.messages.is_empty());
    assert!(released.unreadable.is_empty());
    let empty = transcript::page(&frame("opencode2", "07-page-never-held")).unwrap();
    assert!(empty.messages.is_empty());
    assert!(empty.sender.is_none());
    for name in ["07-page-never-held", "08-page-deleted", "09-page-ambiguous"] {
        let bytes = frame("model-runner", name);
        let refusal: subc_protocol::ErrorBody = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(refusal.code, "session_unknown");
        assert!(transcript::page(&bytes).is_err());
    }
}

#[test]
fn quick_session_watches_and_reconnect_agree_on_the_picture_turn() {
    use transcript::{Display, Frame, Outcome, Part, ReadError};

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
        let page = transcript::page(&body("01-page")).unwrap();
        assert_eq!(page.messages.len(), 2);
        let details = body("02-details");
        let limits = transcript::attachment_details(&details).unwrap().unwrap();
        assert_eq!((limits.max_images, limits.max_files), (4, 4));
        assert_eq!(commands::decode_subject(&details).unwrap(), None);
        let subject = commands::decode_subject(&body("11-details-recorded"))
            .unwrap()
            .unwrap();
        assert_eq!(subject.harness, harness);
        assert_eq!(subject.session, "quick-session");

        let watch = params("03-watch-transcript-00", Op::OccipitalTranscriptWatch);
        assert_eq!(watch["claim"]["heldVersion"], page.version.unwrap());
        assert_eq!(
            watch["claim"]["heldFloorMessageId"],
            page.messages[0].message_id
        );
        assert_eq!(
            watch["claim"]["sinceMessageId"],
            page.messages[1].message_id
        );
        assert_eq!(
            params("04-claim", Op::OccipitalTranscriptPage)["claim"],
            watch["claim"]
        );
        let first = transcript::notice(&body("03-watch-transcript-00")).unwrap();
        assert_eq!(first.outcome, Outcome::Matched);
        assert!(first.new_turns.is_empty() && first.unreadable.is_empty());
        let update = transcript::notice(&body("03-watch-transcript-01")).unwrap();
        let resumed = transcript::claim_reply(&body("04-claim")).unwrap();
        assert_eq!(update.outcome, Outcome::Matched);
        assert_eq!(resumed.outcome, Outcome::Matched);
        assert!(update.unreadable.is_empty() && resumed.unreadable.is_empty());
        assert_eq!(update.new_turns, resumed.new_turns);
        let files = update
            .new_turns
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
        assert!(matches!(
            transcript::display(&body("05-watch-display-00")).unwrap(),
            Display::Baseline(baseline) if baseline.frame == Frame::Gap
        ));
        let Display::Frames(frames) = transcript::display(&body("05-watch-display-01")).unwrap()
        else {
            panic!("expected a display batch")
        };
        assert!(frames.frames.iter().any(|entry| entry.frame == Frame::End));
        let text = frames
            .frames
            .iter()
            .filter_map(|f| match &f.frame {
                Frame::Text {
                    message_id,
                    reasoning: false,
                    chunk,
                    ..
                } => Some((message_id, chunk)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(text.len(), 1);
        let (id, chunk) = text[0];
        assert_eq!(chunk, answer);
        let saved = resumed
            .new_turns
            .iter()
            .find(|m| &m.message_id == id)
            .unwrap();
        assert_eq!(saved.prose().0, answer);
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
