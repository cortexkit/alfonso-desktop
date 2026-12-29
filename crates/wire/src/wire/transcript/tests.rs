use super::*;
use crate::wire::conn::Conn;
use crate::wire::session_facts;
use alfonso_chat::refusal::moved_away;

/// Occipital's `say` samples (`phone-reader-say-v1`): an answered `say`
/// reads as a message with its whole text, a failed one stays a tool
/// call, and a row whose only part is a `say` still being written has no
/// parts.
#[test]
fn the_say_samples_read_as_messages() {
    for body in [
        fixture_bytes!("phone-reader-say-v1/01-newest-page.json").as_slice(),
        fixture_bytes!("phone-reader-say-v1/02-exact-read.json").as_slice(),
    ] {
        let page = page_messages(body);
        let m2 = page.iter().find(|m| m.message_id == "m2").unwrap();
        let Some(Part::Message(said)) = m2.parts.last() else {
            panic!("m2 ends with no message: {:?}", m2.parts);
        };
        assert_eq!(
            said.text,
            "Build passed. <Badge tone=\"success\">1,651 tests</Badge>"
        );
        assert_eq!(said.level.as_deref(), Some("chat"));
        assert_eq!(said.part_key.as_deref(), Some("2"));
        assert!(m2.rich_ui.is_some(), "its text draws with the row's stamp");
    }
    let page = page_messages(fixture_bytes!("phone-reader-say-v1/01-newest-page.json"));
    let parts = |id: &str| &page.iter().find(|m| m.message_id == id).unwrap().parts;
    assert!(
        matches!(parts("m5")[..], [Part::Tool { .. }]),
        "a failed say"
    );
    assert!(parts("m7").is_empty(), "a say still being written");
    let without = page_messages(fixture_bytes!(
        "phone-reader-say-v1/04-newest-page-without-say.json"
    ));
    assert!(
        without
            .iter()
            .all(|m| m.parts.iter().all(|p| !matches!(p, Part::Message(_)))),
        "a plan without say has no messages"
    );
}

/// A read refused because the chat's agent now lives on another computer
/// (`phone-reader-read-moved-v1`), with or without the new computer
/// named, counts as moved away. Any other refusal doesn't.
#[test]
fn a_read_of_a_chat_whose_agent_moved_away_is_told_apart() {
    let refusal = |body: &[u8]| Refusal::Module(serde_json::from_slice(body).unwrap());
    for body in [
        fixture_bytes!("phone-reader-read-moved-v1/01-page-runner-moved.json").as_slice(),
        fixture_bytes!("phone-reader-read-moved-v1/02-details-runner-moved.json").as_slice(),
        fixture_bytes!("phone-reader-read-moved-v1/03-page-runner-moved-holder.json").as_slice(),
    ] {
        assert!(moved_away(&refusal(body)));
    }
    let other = refusal(br#"{"code":"provider_unavailable","message":"not now"}"#);
    assert!(!moved_away(&other));
}

/// One of the phone's Stop samples, as text.
fn stop_sample(name: &str) -> &'static str {
    match name {
        "53-stop" => fixture!("phone-reader-stop-v1/53-stop.json"),
        "53-stop.request" => {
            fixture!("phone-reader-stop-v1/53-stop.request.json")
        }
        "54-stop-repeat" => {
            fixture!("phone-reader-stop-v1/54-stop-repeat.json")
        }
        "55-stop-unknown-run" => {
            fixture!("phone-reader-stop-v1/55-stop-unknown-run.json")
        }
        "56-stop-broca.refusal" => {
            fixture!("phone-reader-stop-v1/56-stop-broca.refusal.json")
        }
        "57-stop-newest-page-after" => {
            fixture!("phone-reader-stop-v1/57-stop-newest-page-after.json")
        }
        other => panic!("no sample {other}"),
    }
}

#[test]
fn a_stop_names_the_run_as_the_phone_recorded_and_reads_every_answer() {
    let request: Value = serde_json::from_str(stop_sample("53-stop.request")).unwrap();
    let text = |key: &str| request[key].as_str().unwrap().to_string();
    let key: Key = (text("harness"), text("session"));
    assert_eq!(
        stop_params(&key, &text("runId"), &text("clientRequestId")),
        request
    );
    assert_eq!(
        (Op::OccipitalStop.module(), Op::OccipitalStop.name()),
        ("occipital", "session.stop")
    );
    let answer = |name: &str| stop_outcome(Ok(stop_sample(name).as_bytes().to_vec()));
    assert_eq!(answer("53-stop"), Ok(Stopped::Stopped));
    assert_eq!(
        answer("54-stop-repeat"),
        Ok(Stopped::Stopped),
        "a repeat gets the first answer"
    );
    assert_eq!(answer("55-stop-unknown-run"), Ok(Stopped::NotActive));
    let refusal: Value = serde_json::from_str(stop_sample("56-stop-broca.refusal")).unwrap();
    let body = subc_protocol::ErrorBody::new(
        refusal["code"].as_str().unwrap(),
        refusal["message"].as_str().unwrap(),
    );
    assert_eq!(
        stop_outcome(Err(CallError::Module(body))),
        Err(StopFailed {
            reason: "this session\u{2019}s runner doesn\u{2019}t let the app stop its turn".into(),
            maybe_sent: false,
        })
    );
    // A stop that left with no answer may have arrived; one that never
    // left did not.
    let lost = stop_outcome(Err(CallError::OutcomeUnknown("connection reset".into())));
    assert!(matches!(
        lost,
        Err(StopFailed {
            maybe_sent: true,
            ..
        })
    ));
    let never = stop_outcome(Err(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    }
    .into()));
    assert!(matches!(
        never,
        Err(StopFailed {
            maybe_sent: false,
            ..
        })
    ));
}

#[test]
fn a_run_held_on_a_tool_result_is_stopped_as_occipital_recorded() {
    let body =
        |raw: &str| -> Value { serde_json::from_str::<Value>(raw).unwrap()["result"].clone() };
    let details =
        |raw: &str| -> LastRun { serde_json::from_value(body(raw)["lastRun"].clone()).unwrap() };
    let held_run = details(fixture!("phone-reader-stop-held-v2/60-held-details.json"));
    assert_eq!(
        (held_run.state.as_str(), held_run.reason.as_deref()),
        ("paused", Some("tool_held"))
    );
    assert_eq!(
        held_run.ending(0, crate::clock::Zone::Local, sentences::Language::English),
        None
    );
    let request = body(&format!(
        "{{\"result\": {}}}",
        fixture!("phone-reader-stop-held-v2/61-held-stop.request.json")
    ));
    let text = |key: &str| request[key].as_str().unwrap().to_string();
    let key: Key = (text("harness"), text("session"));
    assert_eq!(text("runId"), held_run.run_id);
    let after = details(fixture!(
        "phone-reader-stop-held-v2/62-held-details-after.json"
    ));
    assert_eq!(after.state, "active");
    assert_ne!(after.run_id, held_run.run_id);
    assert_eq!(
        stop_params(&key, &text("runId"), &text("clientRequestId")),
        request
    );
    assert_eq!(
        stop_outcome(Ok(fixture!("phone-reader-stop-held-v2/61-held-stop.json")
            .as_bytes()
            .to_vec())),
        Ok(Stopped::Stopped)
    );
}

#[test]
fn a_session_is_read_through_occipital_when_its_runner_is_thalamus_or_broca() {
    let records: Vec<Value> =
        serde_json::from_str(fixture!("agent-sessions-v1/session-for-harness.json")).unwrap();
    let host_of = |record: &Value| {
        let reply = serde_json::to_vec(&record["reply"]).unwrap();
        readable_for(
            "opencode",
            super::super::decode::<Binding>(&reply)
                .unwrap()
                .runner
                .as_deref(),
        )
    };
    // A Broca worker, then a head registered without a runner.
    assert_eq!(records[0]["reply"]["result"]["runner"], "broca");
    assert_eq!(host_of(&records[0]), Readable::Ready);
    assert!(records[1]["reply"]["result"]["runner"].is_null());
    assert_eq!(host_of(&records[1]), Readable::Unrecorded);
    assert_eq!(
        readable_for("opencode", Some("thalamus-harness")),
        Readable::Ready
    );
    assert_eq!(
        readable_for("opencode", Some("thalamus-pi")),
        Readable::Ready
    );
}

#[test]
fn a_reader_that_recovers_reports_no_successful_stop() {
    let refusal = fixture_bytes!("phone-reader-recovery-v2/02-stop-status-unavailable.json");
    let refusal = CallError::Module(serde_json::from_slice(refusal).unwrap());
    let failed = stop_outcome(Err(refusal)).unwrap_err();
    assert_eq!(failed.reason, "this computer refused");
    assert!(!failed.maybe_sent);
}

/// The way to a computer that refuses every read with this body.
fn refuses(body: &[u8]) -> Conn {
    use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
    use std::{sync::Arc, time::Duration};

    struct Refuses(subc_protocol::ErrorBody);

    impl PairedLink for Refuses {
        fn call(
            &self,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            let refusal = PairedError::Refused {
                code: self.0.code.clone(),
                message: self.0.message.clone(),
                detail: self.0.detail.clone(),
            };
            Box::pin(async move { Err(refusal) })
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            Box::pin(std::future::pending())
        }
    }

    Conn::Paired {
        fingerprint: "workshop".into(),
        name: None,
        link: Arc::new(Refuses(serde_json::from_slice(body).unwrap())),
    }
}

#[tokio::test]
async fn a_sessions_details_keep_why_they_were_refused() {
    let key = ("broca".into(), "chat".into());
    let details = refuses(fixture_bytes!(
        "phone-reader-read-cause-v1/02-details-key-unavailable.json"
    ));
    let read = session_facts::read(&details, &key).await;
    assert!(
        matches!(
            read,
            Err(ReadError::Failed(session_facts::Failure::Unlocking {
                cause: Unlocking::KeyUnavailable,
                ..
            }))
        ),
        "{read:?}"
    );
    let gone = refuses(
        br#"{
        "code":"unknown_session",
        "message":"broca: module error unknown_session: session does not exist (session_unknown)"
    }"#,
    );
    let read = session_facts::read(&gone, &key).await;
    assert!(matches!(read,
        Err(ReadError::Failed(session_facts::Failure::Other(words)))
            if words == "This chat is no longer kept."
    ));
}
