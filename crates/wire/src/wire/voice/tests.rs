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
fn the_word_list_request_and_its_pack_read_as_colliculus_sends_them() {
    let full = sample(fixture!("desktop-voice-message-v1/context_full.json"));
    assert_eq!(
        full["request"]["method"],
        Op::ColliculusContextForAgent.name()
    );
    assert_eq!(full["request"]["params"], pack_params("example-agent"));
    let pack = pack(&body(&full)).unwrap();
    assert_eq!(pack.audio, Audio::MayLeave);
    // The terms go back to Colliculus as they came, in its order.
    assert_eq!(
        Value::Array(pack.terms.clone()),
        full["answer"]["result"]["terms"]
    );
    assert_eq!(pack.words(), ["example-agent", "example-colleague"]);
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
    });
    let mut expected = sample(request);
    // The sample offers an hour and 50 MB. Desktop stops at ten minutes,
    // which is 19,200,044 bytes including its WAV header.
    expected["params"]["caller_local"][0]["max_duration_ms"] = json!(600_000);
    expected["params"]["caller_local"][0]["max_input_bytes"] = json!(19_200_044);
    assert_eq!(sample(&actual), expected);
}

fn assert_desktop_remote_request(request: &str, input_bytes: usize) {
    assert_eq!(
        route_request(Wanted {
            input_bytes,
            length: Duration::from_secs(31),
            audio: Audio::MayLeave,
            bias: false,
            local: None,
        }),
        request,
    );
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
        })
    );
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
    });
    assert_eq!(
        remote_only["requirements"],
        json!({"bias": true, "input_bytes": 1_000_000})
    );
    assert!(remote_only.get("caller_local").is_none());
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
    // A limit is a wait, not a fault, and the recording stays for Try again.
    assert!(!card.is_failure());
    assert!(card.keeps_recording());
}

#[test]
fn dictation_ended_at_a_spending_limit_says_so() {
    let exchange: Value = serde_json::from_slice(&spend_sample("dictation-ended.json")).unwrap();
    let code = exchange["answer"]["failure"]["code"].as_str().unwrap();
    assert_eq!(
        crate::spend_pause::dictation_ended(code),
        Some("Dictation stopped: a spending limit was reached.")
    );
    assert_eq!(crate::spend_pause::dictation_ended("vendor_failed"), None);
}
