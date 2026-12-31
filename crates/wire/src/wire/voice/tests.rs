//! Desktop voice-message samples from Voice & Media and routing: requests
//! are built as the app sends them, and replies are read as the app reads them.

use base64::Engine as _;
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::voice::engine::{Audio, Decision, Routed};
use crate::voice::{End, Outcome};

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// A sample's answer as the wire body the app reads: a response's
/// `{"result": …}` as it stands.
fn body(exchange: &Value) -> Vec<u8> {
    assert_eq!(exchange["frame"], "response");
    serde_json::to_vec(&exchange["answer"]).unwrap()
}

/// A sample's error frame as the refusal the client hands the app.
fn refusal(exchange: &Value) -> CallError {
    assert_eq!(exchange["frame"], "error");
    CallError::Module(serde_json::from_value::<ErrorBody>(exchange["answer"].clone()).unwrap())
}

/// The 52-byte WAV every upload sample carries.
fn recording() -> Vec<u8> {
    let framed = sample(fixture!(
        "desktop-voice-message-v1/upload_append_framed.json"
    ));
    base64::engine::general_purpose::STANDARD
        .decode(framed["request"]["payload_b64"].as_str().unwrap())
        .unwrap()
}

fn pack_sample() -> Pack {
    let full = sample(fixture!("desktop-voice-message-v1/context_full.json"));
    pack(&body(&full)).unwrap()
}

#[test]
fn the_signal_that_a_recording_began_says_only_its_kind() {
    assert_eq!(
        Op::ColliculusPrepare.module(),
        Op::ColliculusSubmit.module()
    );
    let (_, _, body) = super::super::request(Op::ColliculusPrepare, &prepare_params());
    let body: Value = serde_json::from_slice(&body).unwrap();
    // A member that the contract doesn't name is refused as malformed.
    let recorded = sample(fixture!("media-prepare-v1/prepare.json"));
    assert_eq!(body["method"], recorded["operation"]);
    assert_eq!(body["params"], recorded["requests"][0]);
}

#[test]
fn the_word_list_request_and_its_pack_read_as_colliculus_sends_them() {
    let full = sample(fixture!("desktop-voice-message-v1/context_full.json"));
    assert_eq!(
        full["request"]["method"],
        Op::ColliculusContextForAgent.name()
    );
    assert_eq!(full["request"]["params"], pack_params("example-agent"));
    let pack = pack(&body(&full)).unwrap();
    assert_eq!(pack.audio, Audio::MayLeave);
    // The cache keeps the service's order; any ranking is for one recording.
    assert_eq!(
        Value::Array(pack.terms.clone()),
        full["answer"]["result"]["terms"]
    );
    assert!(pack.bias_remote);
    assert_eq!(
        pack.version.as_deref(),
        full["answer"]["result"]["version"].as_str()
    );
}

#[test]
fn a_short_spelling_reply_can_only_confirm_the_same_terms_and_privacy() {
    let full = sample(fixture!(
        "spelling-hints-v1-pretag/desktop-voice-message-context_full.json"
    ));
    let unchanged = sample(fixture!(
        "spelling-hints-v1-pretag/phone-voice-message-context_unchanged.json"
    ));
    let previous = refreshed(&body(&full), None).unwrap();
    assert_eq!(previous.terms[0]["text"], "Fonso");
    assert!(previous.bias_remote);
    assert_eq!(
        refresh_params("example-agent", Some(&previous)),
        unchanged["request"]["params"]
    );
    assert_eq!(
        refreshed(&body(&unchanged), Some(previous.clone())),
        Some(previous.clone())
    );
    assert_eq!(refreshed(&body(&unchanged), Some(pack_sample())), None);
    assert_eq!(refreshed(&body(&unchanged), None), None);

    let mut changed = sample(fixture!(
        "spelling-hints-v1-pretag/local-speech-v1-context_for_agent_online_first.json"
    ));
    changed["answer"]["result"]["privacy"]["transcribe"]
        .as_object_mut()
        .unwrap()
        .remove("bias_remote");
    let changed = refreshed(&body(&changed), Some(previous.clone())).unwrap();
    assert!(
        !changed.bias_remote,
        "omitting permission cannot authorize online hints"
    );
    assert_ne!(changed.version, previous.version);
}

#[test]
fn a_pack_that_keeps_audio_here_reads_so_and_an_unknown_privacy_keeps_it_here_too() {
    let mut full = sample(fixture!("desktop-voice-message-v1/context_full.json"));
    full["answer"]["result"]["privacy"]["transcribe"]["media"] = json!("local_only");
    assert_eq!(pack(&body(&full)).unwrap().audio, Audio::StaysHere);
    full["answer"]["result"]["privacy"]["transcribe"]["media"] = json!("a_later_value");
    assert_eq!(pack(&body(&full)).unwrap().audio, Audio::StaysHere);
}

#[test]
fn the_same_request_without_the_desktop_apps_mark_is_refused() {
    let full = sample(fixture!("desktop-voice-message-v1/context_full.json"));
    let refused = sample(fixture!(
        "desktop-voice-message-v1/context_refused_plain_direct.json"
    ));
    assert_eq!(refused["request"], full["request"]);
    let CallError::Module(body) = refusal(&refused) else {
        unreachable!()
    };
    assert_eq!(body.code, "unknown_agent");
}

#[test]
fn an_upload_begins_with_the_recordings_size_type_and_digest() {
    let begin = sample(fixture!("desktop-voice-message-v1/upload_begin.json"));
    assert_eq!(begin["request"]["method"], Op::ColliculusUploadBegin.name());
    assert_eq!(begin["request"]["params"], begin_params(&recording()));
    let began: Began = decode(&body(&begin)).unwrap();
    assert_eq!(began.upload_id, "example-upload-voice");
}

#[test]
fn a_piece_goes_framed_with_its_offset_and_the_bytes_as_payload() {
    let framed = sample(fixture!(
        "desktop-voice-message-v1/upload_append_framed.json"
    ));
    let head = &framed["request"]["head"];
    assert_eq!(head["method"], Op::ColliculusUploadAppend.name());
    assert_eq!(head["params"], append_params("example-upload-voice", 0));
    // The head has no `data`: the bytes are the frame's payload.
    assert!(head["params"].get("data").is_none());
    let encoded = subc_protocol::framed_body::encode(head, &recording()).unwrap();
    let (decoded, payload) = subc_protocol::framed_body::decode(&encoded).unwrap();
    assert_eq!((&decoded, payload), (head, &recording()[..]));
    let received: Received = decode(&body(&framed)).unwrap();
    assert_eq!(received.received, 52);
}

#[test]
fn the_json_append_carries_the_same_recording_and_answers_alike() {
    let plain = sample(fixture!("desktop-voice-message-v1/upload_append_json.json"));
    let framed = sample(fixture!(
        "desktop-voice-message-v1/upload_append_framed.json"
    ));
    assert_eq!(
        plain["request"]["params"]["data"],
        framed["request"]["payload_b64"]
    );
    let received: Received = decode(&body(&plain)).unwrap();
    assert_eq!(received.received, 52);
}

#[test]
fn an_open_uploads_state_and_its_commit_read() {
    let status = sample(fixture!("desktop-voice-message-v1/upload_status.json"));
    assert_eq!(
        status["request"]["params"],
        upload_params("example-upload-voice")
    );
    let state: UploadState = decode(&body(&status)).unwrap();
    assert_eq!((state.received, state.state.as_str()), (52, "open"));

    let commit = sample(fixture!("desktop-voice-message-v1/upload_commit.json"));
    assert_eq!(
        commit["request"]["method"],
        Op::ColliculusUploadCommit.name()
    );
    assert_eq!(
        commit["request"]["params"],
        upload_params("example-upload-voice")
    );
    let committed: Committed = decode(&body(&commit)).unwrap();
    assert_eq!(committed.bytes, 52);
    assert_eq!(committed.sha256, sha256(&recording()));
    assert_eq!(committed.state, "committed");
}

fn decision(id: &str) -> Decision {
    Decision {
        decision_id: id.into(),
        model: "gpt-transcribe".into(),
        module: Some("colliculus".into()),
        runs_here: None,
    }
}

#[test]
fn a_submit_names_the_alfonso_the_decision_and_copies_the_word_list_as_is() {
    let submit = sample(fixture!("desktop-voice-message-v1/submit_accepted.json"));
    assert_eq!(submit["request"]["method"], Op::ColliculusSubmit.name());
    let wav = recording();
    let digest = sha256(&wav);
    let terms = pack_sample().terms;
    let decision = decision("example-decision-voice");
    let params = submit_params(&Job {
        agent: Some("example-agent"),
        client_job_id: "example-desktop-message",
        decision: &decision,
        object_id: "example-upload-voice",
        bytes: wav.len(),
        sha256: &digest,
        terms: &terms,
        bias_required: true,
        bias_remote: true,
    });
    assert_eq!(params, submit["request"]["params"]);
    let submitted: Submitted = decode(&body(&submit)).unwrap();
    assert_eq!(submitted.job_id, "example-job-voice");
}

#[test]
fn a_submit_without_an_alfonso_or_a_word_list_leaves_both_out() {
    let large = sample(fixture!(
        "desktop-voice-message-v1/submit_input_too_large.json"
    ));
    let audio = &large["request"]["params"]["input"]["audio"];
    let decision = decision("example-decision-voice");
    let params = submit_params(&Job {
        agent: None,
        client_job_id: "example-desktop-too-large",
        decision: &decision,
        object_id: "example-upload-long-recording",
        bytes: 53,
        sha256: audio["sha256"].as_str().unwrap(),
        terms: &[],
        bias_required: false,
        bias_remote: false,
    });
    assert_eq!(params, large["request"]["params"]);
}

#[test]
fn refused_submits_say_whether_any_engine_could_take_the_recording() {
    let large = sample(fixture!(
        "desktop-voice-message-v1/submit_input_too_large.json"
    ));
    let missing = sample(fixture!(
        "desktop-voice-message-v1/submit_missing_decision.json"
    ));
    let unknown = sample(fixture!(
        "desktop-voice-message-v1/submit_routing_refused.json"
    ));
    let code = |exchange: &Value| match refusal(exchange) {
        CallError::Module(body) => submit_refused(&body),
        _ => unreachable!(),
    };
    assert_eq!(code(&large), End::NoEngine);
    assert_eq!(code(&missing), End::Failed);
    assert_eq!(code(&unknown), End::Failed);
    // The app never submits without routing's decision.
    assert!(missing["request"]["params"].get("decision_id").is_none());
    let decision = decision("example-unknown-decision");
    let params = submit_params(&Job {
        agent: None,
        client_job_id: "example-desktop-unknown-decision",
        decision: &decision,
        object_id: "example-upload-voice",
        bytes: 52,
        sha256: &sha256(&recording()),
        terms: &[],
        bias_required: false,
        bias_remote: false,
    });
    assert_eq!(params, unknown["request"]["params"]);
}

#[test]
fn a_jobs_states_say_whether_to_wait_read_or_give_up() {
    let read = |text: &str| -> (Value, JobState) {
        let exchange = sample(text);
        let state = decode(&body(&exchange)).unwrap();
        (exchange["request"]["params"].clone(), state)
    };
    let (params, queued) = read(fixture!("desktop-voice-message-v1/status_queued.json"));
    assert_eq!(params, job_params("example-job-voice"));
    assert_eq!(next(&queued), Next::Wait);
    let (_, running) = read(fixture!("desktop-voice-message-v1/status_running.json"));
    assert_eq!(next(&running), Next::Wait);
    let (_, done) = read(fixture!("desktop-voice-message-v1/status_done.json"));
    assert_eq!(next(&done), Next::Read);
    let (_, failed) = read(fixture!("desktop-voice-message-v1/status_failed.json"));
    assert_eq!(next(&failed), Next::Failed);
    assert_eq!(failed.failure.unwrap()["code"], "engine_empty_result");
    assert_eq!(
        next(&JobState {
            status: "a_later_state".into(),
            failure: None
        }),
        Next::Failed
    );
}

#[test]
fn a_result_is_the_text_or_no_speech_and_an_early_read_is_not_done() {
    let done = sample(fixture!("desktop-voice-message-v1/result_done_bias.json"));
    assert_eq!(done["request"]["method"], Op::ColliculusResult.name());
    assert_eq!(done["request"]["params"], job_params("example-job-voice"));
    let result: JobResult = decode(&body(&done)).unwrap();
    assert_eq!(
        outcome(result),
        Outcome::Text("Please open the example project.".into())
    );

    let silent = sample(fixture!("desktop-voice-message-v1/result_no_speech.json"));
    let result: JobResult = decode(&body(&silent)).unwrap();
    assert_eq!(outcome(result), Outcome::Ended(End::NoSpeech));

    let early = sample(fixture!(
        "desktop-voice-message-v1/result_job_not_done.json"
    ));
    assert!(not_done(&refusal(&early)));
    assert!(!not_done(&refusal(&sample(fixture!(
        "desktop-voice-message-v1/submit_routing_refused.json"
    )))));
}

/// Split the capture's wrapper without reserializing either body.
fn route_exchange(exchange: &str) -> (&str, &str) {
    exchange
        .strip_prefix(r#"{"request":"#)
        .unwrap()
        .strip_suffix('}')
        .unwrap()
        .split_once(r#","reply":"#)
        .unwrap()
}

fn route_sample_reply(reply: &str) -> Routed {
    if sample(reply).get("result").is_some() {
        routed(Ok(reply.as_bytes().to_vec()))
    } else {
        routed(Err(CallError::Module(serde_json::from_str(reply).unwrap())))
    }
}

fn route_request(wanted: Wanted<'_>) -> String {
    let (_, _, bytes) = super::super::request(Op::RoutingSelect, &route_params(&wanted));
    String::from_utf8(bytes).unwrap()
}

fn assert_desktop_local_request(request: &str) {
    let local = LocalCandidate {
        provider: "apple",
        model: "mac-transcriber",
        languages: vec!["en-US".into()],
        bias_phrases: None,
    };
    let actual = route_request(Wanted {
        input_bytes: 19_200_000,
        length: Duration::from_secs(600),
        audio: Audio::StaysHere,
        bias: false,
        local: Some(&local),
        without: None,
    });
    let mut expected = sample(request);
    // The sample offers an hour and 50 MB. Desktop stops at ten minutes,
    // which is 19,200,044 bytes including its WAV header.
    expected["params"]["caller_local"][0]["max_duration_ms"] = json!(600_000);
    expected["params"]["caller_local"][0]["max_input_bytes"] = json!(19_200_044);
    assert_eq!(sample(&actual), expected);
}

fn assert_desktop_remote_request(request: &str, input_bytes: usize) {
    // These captures predate duration and format on requests without a
    // system recognizer. Require both additions and match every other byte.
    let expected = request.replace(
        r#""requirements":{"input_bytes":"#,
        r#""requirements":{"duration_ms":31000,"format":"audio/wav","input_bytes":"#,
    );
    assert_ne!(expected, request);
    assert_eq!(
        route_request(Wanted {
            input_bytes,
            length: Duration::from_secs(31),
            audio: Audio::MayLeave,
            bias: false,
            local: None,
            without: None,
        }),
        expected,
    );
}

#[test]
fn a_recording_without_a_system_recognizer_still_names_the_format_and_duration() {
    for (audio, privacy) in [
        (Audio::StaysHere, "local_only"),
        (Audio::MayLeave, "remote_allowed"),
    ] {
        for without in [None, Some("local/example")] {
            let params = route_params(&Wanted {
                input_bytes: 960_044,
                length: Duration::from_secs(30),
                audio,
                bias: false,
                local: None,
                without,
            });
            assert_eq!(
                params["requirements"],
                json!({
                    "format": "audio/wav", "duration_ms": 30_000, "input_bytes": 960_044
                })
            );
            assert_eq!(params["privacy"], privacy);
            assert!(params.get("caller_local").is_none());
            assert_eq!(
                params.get("exclude").cloned(),
                without.map(|id| json!([id]))
            );
        }
    }
}

#[test]
fn desktop_local_only_routes_to_this_computer() {
    let (request, reply) = route_exchange(fixture!(
        "route-select-desktop-voice-v1/desktop-local-wins.json"
    ));
    assert_desktop_local_request(request);
    assert_eq!(route_sample_reply(reply), Routed::Local);
}

#[test]
fn desktop_small_remote_request_matches_bytes_and_routes_to_hydrogen() {
    let (request, reply) = route_exchange(fixture!(
        "route-select-desktop-voice-v1/desktop-remote-small.json"
    ));
    assert_desktop_remote_request(request, 1_000_000);
    assert_eq!(
        route_sample_reply(reply),
        Routed::Remote(Decision {
            decision_id: "dec_000000000001".into(),
            model: "gemini-4-hydrogen".into(),
            module: Some("colliculus".into()),
            runs_here: None,
        })
    );
}

/// A recording goes to Voice & Media alone, so a model that another module
/// runs is no engine for it.
#[test]
fn an_engine_of_another_module_counts_as_none() {
    let (_, reply) = route_exchange(fixture!(
        "route-select-desktop-voice-v1/desktop-remote-small.json"
    ));
    let elsewhere = reply.replace("\"module\":\"colliculus\"", "\"module\":\"synapse\"");
    assert_ne!(elsewhere, reply);
    assert_eq!(route_sample_reply(&elsewhere), Routed::NoRoute);
}

#[test]
fn desktop_large_remote_request_skips_hydrogen() {
    let (request, reply) = route_exchange(fixture!(
        "route-select-desktop-voice-v1/desktop-remote-large.json"
    ));
    assert_desktop_remote_request(request, 19_200_000);
    assert_eq!(
        route_sample_reply(reply),
        Routed::Remote(Decision {
            decision_id: "dec_000000000002".into(),
            model: "gpt-transcribe".into(),
            module: Some("colliculus".into()),
            runs_here: None,
        })
    );
}

#[test]
fn desktop_remote_recording_too_large_has_no_route() {
    let (request, reply) = route_exchange(fixture!(
        "route-select-desktop-voice-v1/desktop-too-large.json"
    ));
    assert_desktop_remote_request(request, 80_000_000);
    assert_eq!(route_sample_reply(reply), Routed::NoRoute);
}

#[test]
fn desktop_unstamped_caller_does_not_own_the_voice_consumer() {
    let (request, reply) = route_exchange(fixture!(
        "route-select-desktop-voice-v1/desktop-unstamped.json"
    ));
    assert_desktop_local_request(request);
    assert_eq!(route_sample_reply(reply), Routed::NotOwned);
}

#[test]
fn routing_distinguishes_a_missing_capability_from_an_unexpected_answer() {
    assert_eq!(
        routed(Err(CallError::CapabilityUnprovided {
            capability: super::super::ROUTING_CAPABILITY.into()
        })),
        Routed::NotOwned
    );
    assert_eq!(
        routed(Err(CallError::Module(ErrorBody {
            code: "internal".into(),
            message: "internal".into(),
            detail: None,
        }))),
        Routed::Unreachable
    );
    assert_eq!(routed(Ok(b"{\"result\":{}}".to_vec())), Routed::Unreachable);
}

/// Routing without a current list of the vault's keys says when to ask again, and
/// is asked again a few times before the person hears of it.
#[tokio::test(start_paused = true)]
async fn routing_that_isnt_ready_is_asked_again_when_it_says() {
    use std::cell::Cell;
    let refusal = |code: &str, detail: Option<Value>| {
        Err(CallError::Module(ErrorBody {
            code: code.into(),
            message: code.into(),
            detail,
        }))
    };
    let again = json!({"retryable": true, "retry_after_ms": 1000});
    let ran = |ready_at: usize, code: &'static str, detail: Option<Value>| async move {
        let tries = Cell::new(0);
        let began = tokio::time::Instant::now();
        let answer = super::select_with(|| {
            tries.set(tries.get() + 1);
            std::future::ready(if tries.get() == ready_at {
                Ok(b"{}".to_vec())
            } else {
                refusal(code, detail.clone())
            })
        })
        .await;
        (answer.is_ok(), tries.get(), began.elapsed().as_millis())
    };
    let not_ready = "routing_not_ready";
    assert_eq!(
        ran(3, not_ready, Some(again.clone())).await,
        (true, 3, 2000)
    );
    assert_eq!(
        ran(9, not_ready, Some(again.clone())).await,
        (false, 4, 3000)
    );
    let long = json!({"retryable": true, "retry_after_ms": 90_000});
    assert_eq!(ran(2, not_ready, Some(long)).await, (true, 2, 5000));
    // Without a time, or with another refusal, one answer is the answer.
    assert_eq!(ran(2, not_ready, None).await, (false, 1, 0));
    assert_eq!(ran(2, "no_route", Some(again)).await, (false, 1, 0));
}

#[test]
fn a_route_request_with_a_word_list_offers_local_bias_even_when_audio_may_leave() {
    let local = LocalCandidate {
        provider: "apple",
        model: "mac-transcriber",
        languages: vec!["en-US".into()],
        bias_phrases: Some(100),
    };
    let params = route_params(&Wanted {
        input_bytes: 19_200_044,
        length: std::time::Duration::from_secs(600),
        audio: Audio::MayLeave,
        bias: true,
        local: Some(&local),
        without: None,
    });
    assert_eq!(
        params,
        json!({
            "consumer": "colliculus.voice_message",
            "kind": "transcribe",
            "privacy": "remote_allowed",
            "requirements": {
                "bias": true,
                "duration_ms": 600_000,
                "format": "audio/wav",
                "input_bytes": 19_200_044,
                "language": "en-US",
            },
            "caller_local": [{
                "bias_limit": {"max": 100, "unit": "phrases"},
                "formats": ["audio/wav"],
                "kind": "transcribe",
                "languages": ["en-US"],
                "latency_class": "interactive",
                "local": true,
                "max_duration_ms": 600_000,
                "max_input_bytes": 19_200_044,
                "model": "mac-transcriber",
                "provider": "apple",
            }],
        })
    );
    let remote_only = route_params(&Wanted {
        input_bytes: 1_000_000,
        length: std::time::Duration::from_secs(31),
        audio: Audio::MayLeave,
        bias: true,
        local: None,
        without: None,
    });
    assert_eq!(
        remote_only["requirements"],
        json!({"bias": true, "input_bytes": 1_000_000, "duration_ms": 31_000, "format": "audio/wav"})
    );
    assert!(remote_only.get("caller_local").is_none());
}

/// A speech model on this computer comes first. When it can't take the
/// recording, routing is asked once more without it, within what the person
/// allows.
#[test]
fn a_recording_a_model_on_this_computer_couldnt_take_goes_to_the_next_engine_allowed() {
    let phone = LocalCandidate {
        provider: "example-phone",
        model: "phone-transcriber",
        languages: vec!["en".into()],
        bias_phrases: None,
    };
    let picked = |recorded: &str| {
        let recorded = sample(recorded);
        let reply = &recorded["reply"];
        let answer = if reply.get("result").is_some() {
            Ok(serde_json::to_vec(reply).unwrap())
        } else {
            Err(CallError::Module(
                serde_json::from_value(reply.clone()).unwrap(),
            ))
        };
        (recorded["request"]["params"].clone(), routed(answer))
    };
    let first = picked(fixture!(
        "route-select-media-preferred-v1/on-this-computer-first.json"
    ));
    let Routed::Remote(here) = &first.1 else {
        panic!("Voice and Media serves the model: {:?}", first.1)
    };
    assert_eq!(here.runs_here.as_deref(), Some("local/qwen3-asr-1.7b"));

    // Only a failure asks again, and only once: the engine named the second
    // time runs somewhere else.
    for failed in [End::Failed, End::NoEngine] {
        assert_eq!(
            here.next_without(&Outcome::Ended(failed)),
            Some("local/qwen3-asr-1.7b")
        );
    }
    assert_eq!(here.next_without(&Outcome::Ended(End::NoSpeech)), None);
    assert_eq!(here.next_without(&Outcome::Text("Hello.".into())), None);
    let (asked, second) = picked(fixture!(
        "route-select-media-preferred-v1/again-without-it.json"
    ));
    let Routed::Remote(online) = &second else {
        panic!("the online engine: {second:?}")
    };
    assert_eq!(online.runs_here, None);
    assert_eq!(online.next_without(&Outcome::Ended(End::Failed)), None);

    // The second request is the first one with the engine left out.
    let wanted = Wanted {
        input_bytes: 960_044,
        length: Duration::from_secs(30),
        audio: Audio::MayLeave,
        bias: true,
        local: Some(&phone),
        without: here.next_without(&Outcome::Ended(End::Failed)),
    };
    let sent = route_params(&wanted);
    assert_eq!(sent["exclude"], asked["exclude"]);
    let mut first_sent = sent.clone();
    first_sent.as_object_mut().unwrap().remove("exclude");
    let without_exclude = Wanted {
        without: None,
        ..wanted
    };
    assert_eq!(first_sent, route_params(&without_exclude));

    // It is the same recording and hint list. Only the engine and its
    // permission to receive the hints can change on the second try.
    let terms = [json!({"text":"Occipital","weight":1.0})];
    let first_job = Job {
        agent: Some("example-agent"),
        client_job_id: "first-job",
        decision: here,
        object_id: "first-upload",
        bytes: wanted.input_bytes,
        sha256: "example-digest",
        terms: &terms,
        bias_required: wanted.bias,
        bias_remote: false,
    };
    let again = Job {
        decision: online,
        ..first_job
    };
    let first_params = submit_params(&first_job);
    assert_eq!(first_params["input"]["bias"]["terms"], json!(terms));
    assert!(submit_params(&again)["input"].get("bias").is_none());
    let allowed = Job {
        bias_remote: true,
        ..again
    };
    let second_params = submit_params(&allowed);
    assert_eq!(
        second_params["input"]["bias"],
        first_params["input"]["bias"]
    );
    assert_eq!(
        second_params["input"]["audio"],
        first_params["input"]["audio"]
    );
    let unstamped = Decision {
        module: None,
        ..online.clone()
    };
    for unknown in [
        Job {
            decision: &unstamped,
            ..allowed
        },
        Job {
            bias_required: false,
            ..allowed
        },
    ] {
        assert!(submit_params(&unknown)["input"].get("bias").is_none());
    }

    // Kept on the person's own devices, nothing else is asked for.
    let (kept, only) = picked(fixture!(
        "route-select-media-preferred-v1/keep-on-my-devices.json"
    ));
    assert_eq!(kept["privacy"], Audio::StaysHere.wire());
    assert!(matches!(only, Routed::Remote(only) if only.runs_here.is_some()));
    let (_, nothing) = picked(fixture!(
        "route-select-media-preferred-v1/keep-on-my-devices-nothing-left.json"
    ));
    assert_eq!(nothing, Routed::NoRoute);
}

fn spend_sample(name: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/colliculus-own-spend-limit-v1");
    std::fs::read(dir.join(name)).unwrap()
}

#[test]
fn colliculus_spend_limit_samples_are_the_tagged_bytes() {
    use sha2::{Digest, Sha256};

    let manifest = String::from_utf8(spend_sample("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "46c1ed76545bb216f0e070fe5a7b5c6c5a1114eae668b57cd91ec9379bbdcaf2"
    );
    assert_eq!(manifest.lines().count(), 15);
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        assert_eq!(
            hex::encode(Sha256::digest(spend_sample(name))),
            digest,
            "{name}"
        );
    }
}

#[test]
fn a_voice_message_refused_at_a_spending_limit_says_so_and_keeps_the_recording() {
    let refused = |name: &str| {
        let exchange: Value = serde_json::from_slice(&spend_sample(name)).unwrap();
        assert_eq!(exchange["request"]["method"], "media.submit");
        match refusal(&exchange) {
            CallError::Module(body) => submit_refused(&body),
            _ => unreachable!(),
        }
    };
    let plain = refused("voice-message-refused.json");
    assert_eq!(plain, End::SpendLimit { card: false });
    assert_eq!(
        plain.words(true),
        "Not turned into text: a spending limit was reached."
    );
    let card = refused("voice-message-card.json");
    assert_eq!(card, End::SpendLimit { card: true });
    assert_eq!(
        card.words(false),
        "Not turned into text: a spending limit was reached. Approve the card, then try again."
    );
    // Without a limit reached, nobody may say so. The recorded refusal with
    // the reason that the Spending Tracker's contract names for it.
    let held = |reason: &str| {
        let mut exchange: Value =
            serde_json::from_slice(&spend_sample("voice-message-refused.json")).unwrap();
        let mut body = match refusal(&exchange) {
            CallError::Module(body) => body,
            _ => unreachable!(),
        };
        exchange.take();
        let detail = body.detail.get_or_insert_with(|| serde_json::json!({}));
        detail["limit"]["reason"] = reason.into();
        submit_refused(&body)
    };
    let unseen = held("totals_unsynced");
    assert_eq!(
        unseen.words(true),
        "Not turned into text: what your other computers have spent can\u{2019}t be checked right now."
    );
    assert!(unseen.keeps_recording() && !unseen.is_failure());
    assert_eq!(
        held("something_new").words(true),
        "Not turned into text: a spending limit holds it back for now."
    );
    assert_eq!(held("limit_reached"), plain);
    // A limit is a wait, not a fault, and the recording stays for Try again.
    assert!(!card.is_failure());
    assert!(card.keeps_recording());
}

#[test]
fn dictation_ended_at_a_spending_limit_says_so() {
    let exchange: Value = serde_json::from_slice(&spend_sample("dictation-ended.json")).unwrap();
    let code = exchange["answer"]["failure"]["code"].as_str().unwrap();
    assert_eq!(
        crate::spend_pause::dictation_ended(code, None, sentences::Language::English).as_deref(),
        Some("Dictation stopped: a spending limit holds it back for now."),
        "the recorded ending carries no reason"
    );
    assert_eq!(
        crate::spend_pause::dictation_ended(
            code,
            Some("limit_reached"),
            sentences::Language::English
        )
        .as_deref(),
        Some("Dictation stopped: a spending limit was reached.")
    );
    assert_eq!(
        crate::spend_pause::dictation_ended("vendor_failed", None, sentences::Language::English)
            .as_deref(),
        None
    );
}

#[test]
fn a_reason_of_the_spending_tracker_is_read_from_every_recorded_ending() {
    let sample = |name: &str| -> Value {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/spend-limit-v1.1-pretag");
        serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
    };
    let refused = |name: &str| match refusal(&sample(name)) {
        CallError::Module(body) => submit_refused(&body),
        _ => unreachable!(),
    };
    assert_eq!(
        refused("voice-message-refused.json"),
        End::SpendLimit { card: false }
    );
    assert_eq!(
        refused("voice-message-card.json"),
        End::SpendLimit { card: true }
    );
    assert_eq!(
        refused("voice-message-refused-unsynced.json").words(false),
        "Not turned into text: what your other computers have spent can\u{2019}t be checked right now."
    );

    // Taken first, and ended before it was sent: the state of its job says so.
    let state: JobState =
        serde_json::from_value(sample("voice-message-key-limit.json")["answer"].clone()).unwrap();
    assert_eq!(next(&state), Next::Failed);
    let ended = job_failed(state.failure.as_ref());
    assert_eq!(
        ended.words(false),
        "Not turned into text: the key that would pay for it has reached its spending limit."
    );
    assert!(ended.keeps_recording() && !ended.is_failure());
    assert_eq!(job_failed(None), End::Failed);
    assert_eq!(
        job_failed(Some(&serde_json::json!({"code": "vendor_failed"}))),
        End::Failed
    );
    // A Voice and Media before these recordings leaves the reason out.
    assert_eq!(
        job_failed(Some(&serde_json::json!({"code": "spend_limit_reached"}))).words(false),
        "Not turned into text: a spending limit holds it back for now."
    );

    for (name, words) in [
        (
            "dictation-ended.json",
            "Dictation stopped: a spending limit was reached.",
        ),
        (
            "dictation-ended-unsynced.json",
            "Dictation stopped: what your other computers have spent can\u{2019}t be checked right now.",
        ),
    ] {
        let failure = &sample(name)["answer"]["failure"];
        assert_eq!(
            crate::spend_pause::dictation_ended(
                failure["code"].as_str().unwrap(),
                failure["detail"]["reason"].as_str(),
                sentences::Language::English,
            )
            .as_deref(),
            Some(words),
            "{name}"
        );
    }
}
