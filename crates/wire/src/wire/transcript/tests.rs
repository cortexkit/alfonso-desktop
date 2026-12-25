use super::*;
use crate::wire::request;
use alfonso_chat::follow::moved_away;
use alfonso_chat::transcript::through::take_notice;

/// Occipital's `say` samples (`phone-reader-say-v1`): an answered `say`
/// reads as a message with its whole text, a failed one stays a tool
/// call, and a row whose only part is a `say` still being written has no
/// parts. The details read asks for the message tool beside the
/// attachment limits, and the chat offers `say` only where the details
/// name it.
#[test]
fn the_say_samples_read_as_messages_and_the_details_name_the_tool() {
    for body in [
        fixture_bytes!("phone-reader-say-v1/01-newest-page.json").as_slice(),
        fixture_bytes!("phone-reader-say-v1/02-exact-read.json").as_slice(),
    ] {
        let page = page(body).unwrap();
        assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
        let m2 = page.messages.iter().find(|m| m.message_id == "m2").unwrap();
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
    let page = page(fixture_bytes!("phone-reader-say-v1/01-newest-page.json")).unwrap();
    let parts = |id: &str| {
        &page
            .messages
            .iter()
            .find(|m| m.message_id == id)
            .unwrap()
            .parts
    };
    assert!(
        matches!(parts("m5")[..], [Part::Tool { .. }]),
        "a failed say"
    );
    assert!(parts("m7").is_empty(), "a say still being written");
    let without = super::page(fixture_bytes!(
        "phone-reader-say-v1/04-newest-page-without-say.json"
    ))
    .unwrap();
    assert!(
        without
            .messages
            .iter()
            .all(|m| m.parts.iter().all(|p| !matches!(p, Part::Message(_)))),
        "a plan without say has no messages"
    );

    let key = ("broca".to_string(), "alfonso:head".to_string());
    let (_, _, body) = request(
        Op::OccipitalSessionDetails,
        &attachment_details_params(&key),
    );
    let mut expected: Value =
        serde_json::from_str(fixture!("phone-reader-say-v1/03-details.request.json")).unwrap();
    expected["params"]["attachmentLimits"] = true.into();
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
    let says = chat_details(fixture_bytes!("phone-reader-say-v1/03-details.json")).unwrap();
    assert_eq!(says.message_tool.as_deref(), Some("say"));
    let silent = chat_details(fixture_bytes!(
        "phone-reader-say-v1/05-details-without-say.json"
    ))
    .unwrap();
    assert_eq!(silent.message_tool, None);
}

/// A read refused because the chat's agent now lives on another computer
/// (`phone-reader-read-moved-v1`), with or without the new computer
/// named, says so in words and counts as moved away, so it isn't asked
/// again soon. Any other refusal doesn't.
#[test]
fn a_read_of_a_chat_whose_agent_moved_away_says_so() {
    let refusal = |body: &[u8]| CallError::Module(serde_json::from_slice(body).unwrap());
    for body in [
        fixture_bytes!("phone-reader-read-moved-v1/01-page-runner-moved.json").as_slice(),
        fixture_bytes!("phone-reader-read-moved-v1/02-details-runner-moved.json").as_slice(),
        fixture_bytes!("phone-reader-read-moved-v1/03-page-runner-moved-holder.json").as_slice(),
    ] {
        let error = refusal(body);
        assert!(moved_away(&refusal_of(&error)));
        assert_eq!(
            describe(&error, true),
            "This Fonso now lives on another computer, and this app can\u{2019}t read its chat there yet."
        );
    }
    let other = refusal(br#"{"code":"provider_unavailable","message":"not now"}"#);
    assert!(!moved_away(&refusal_of(&other)));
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
fn a_run_held_on_a_tool_result_is_offered_for_stop_as_occipital_recorded() {
    let body =
        |raw: &str| -> Value { serde_json::from_str::<Value>(raw).unwrap()["result"].clone() };
    let details = |raw: &str| -> (LastRun, Sender) {
        let body = body(raw);
        (
            serde_json::from_value(body["lastRun"].clone()).unwrap(),
            serde_json::from_value(body["sender"].clone()).unwrap(),
        )
    };
    let (held_run, sender) = details(fixture!("phone-reader-stop-held-v1/60-held-details.json"));
    assert_eq!(
        (held_run.state.as_str(), held_run.reason.as_deref()),
        ("paused", Some("tool_held"))
    );
    let chat = ("broca".into(), "held".into());
    let mut all = Transcripts::default();
    all.apply_test(&chat, Update::Sender(sender));
    all.apply_test(&chat, Update::Run(held_run.clone()));
    assert_eq!(
        all.of(&chat).unwrap().stoppable(),
        Some(held_run.run_id.as_str())
    );
    assert_eq!(held_run.ending(0, crate::clock::Zone::Local), None);
    let request = body(&format!(
        "{{\"result\": {}}}",
        fixture!("phone-reader-stop-held-v1/61-held-stop.request.json")
    ));
    let text = |key: &str| request[key].as_str().unwrap().to_string();
    let key: Key = (text("harness"), text("session"));
    assert_eq!(text("runId"), held_run.run_id);
    assert_eq!(
        stop_params(&key, &text("runId"), &text("clientRequestId")),
        request
    );
    assert_eq!(
        stop_outcome(Ok(fixture!("phone-reader-stop-held-v1/61-held-stop.json")
            .as_bytes()
            .to_vec())),
        Ok(Stopped::Stopped)
    );
    let (next, _) = details(fixture!(
        "phone-reader-stop-held-v1/62-held-details-after.json"
    ));
    all.apply_test(&chat, Update::Run(next.clone()));
    assert_eq!(next.state, "active");
    assert_eq!(
        all.of(&chat).unwrap().stoppable(),
        Some(next.run_id.as_str())
    );
    all.apply_test(
        &chat,
        Update::Run(LastRun {
            reason: Some("account_limit".into()),
            state: "paused".into(),
            ..next
        }),
    );
    assert_eq!(all.of(&chat).unwrap().stoppable(), None);
}

/// A chat whose history the runner is still taking in says so on its
/// newest page, as Occipital recorded it, and loses the mark when the
/// intake ends. Such a chat isn't saved to disk or resumed from a
/// claim until the replacement page arrives.
#[test]
fn a_chat_still_taking_in_its_history_says_so_and_is_read_whole_after() {
    let running = page(fixture_bytes!(
        "phone-reader-history-intake-v1/02-newest-page-intake-running.json"
    ))
    .unwrap();
    let done = page(fixture_bytes!(
        "phone-reader-history-intake-v1/03-newest-page-intake-done.json"
    ))
    .unwrap();
    assert!(running.history_intake && !done.history_intake);
    assert_eq!(
        running.version, done.version,
        "the rest of the history went in under the same version"
    );
    let key: Key = ("opencode2".into(), "ses_moved".into());
    let mut all = Transcripts::default();
    let mut held = Held::from_page(&running).unwrap();
    all.apply_test(&key, Update::Page(running));
    assert!(all.of(&key).unwrap().intake);

    // Every verdict reports intake, independently of activity.
    let answer = |facts: bool, mark: bool| {
        let mut body = serde_json::json!({
            "claim": "matched", "vouchedFromMessageId": "m1", "newTurns": [],
        });
        if facts {
            body["activity"] = "idle".into();
        }
        if mark {
            body["historyIntake"] = "running".into();
        }
        notice(&serde_json::to_vec(&body).unwrap()).unwrap()
    };
    assert!(!answer(false, false).history_intake);
    assert!(answer(true, true).history_intake);
    assert!(!answer(true, false).history_intake);
    let mut intake = true;
    assert!(intake_ended(&mut intake, &answer(false, false)));
    assert!(!intake_ended(&mut intake, &answer(true, true)));
    assert!(
        intake_ended(&mut intake, &answer(true, false)),
        "the end wasn't seen"
    );
    assert!(
        !intake_ended(&mut intake, &answer(true, false)),
        "it ends once"
    );

    // Not saved while it runs, and taken up again from its newest page.
    all.apply_test(&key, Update::Held(Some(held.clone())));
    assert!(cache::take_changed(&mut all).is_empty());
    all.release(&key);
    assert_eq!(
        all.acquire(&key, true),
        Some(None),
        "it read on from its claim"
    );
    // The watch can finish indexing before the newest page arrives.
    // A cache write between the two must not preserve the old tail.
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut intake = true;
    let end = serde_json::json!({"claim":"matched", "activity":"idle",
        "vouchedFromMessageId":held.floor(), "newTurns":[]});
    assert_eq!(
        take_notice(
            &mut held,
            &mut intake,
            &key.1,
            &serde_json::to_vec(&end).unwrap(),
            &tx
        ),
        Watch::Read
    );
    assert!(!intake);
    while let Ok(update) = rx.try_recv() {
        all.apply_test(&key, update);
    }
    assert_eq!(
        all.of(&key).unwrap().messages.last().unwrap().message_id,
        "msg_02"
    );
    assert!(
        cache::take_changed(&mut all).is_empty(),
        "the partial page escaped to disk before its replacement"
    );
    assert!(all.of(&key).unwrap().intake);
    let newest = Held::from_page(&done).unwrap();
    all.apply_test(&key, Update::Page(done));
    all.apply_test(&key, Update::Held(Some(newest)));
    assert_eq!(
        all.of(&key).unwrap().messages.last().unwrap().message_id,
        "msg_04"
    );
    assert!(!all.of(&key).unwrap().intake);
    assert_eq!(
        cache::take_changed(&mut all).len(),
        1,
        "the whole chat is saved once the intake ends"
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
fn a_session_moves_only_on_a_definite_answer_naming_another_host() {
    assert_eq!(
        moved_to(Readable::Unrecorded, Ok(Readable::Ready)),
        Some(Readable::Ready)
    );
    assert_eq!(
        moved_to(Readable::Unrecorded, Ok(Readable::Unrecorded)),
        None
    );
    assert_eq!(
        moved_to(Readable::Ready, Err("entorhinal is restarting".into())),
        None,
        "a failed lookup moved the session"
    );
}
