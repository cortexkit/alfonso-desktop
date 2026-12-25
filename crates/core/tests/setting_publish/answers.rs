use std::collections::BTreeMap;

use alfonso_core::wire::setting_status::{PublishCause, PublishDisposition, decode_publish_reply};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::{ErrorBody, FrameBuildError};

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Published,
    Stale,
    RecordConflict,
    InvalidRequest,
    OperatorRequired,
    HubUnavailable,
    NotSent,
    Unknown,
}

fn classify(expected_id: &str, reply: Result<&[u8], &CallError>) -> Answer {
    match decode_publish_reply(expected_id, reply).disposition() {
        PublishDisposition::Published => Answer::Published,
        PublishDisposition::Unknown => Answer::Unknown,
        PublishDisposition::NotApprovable { cause } => match cause {
            PublishCause::Stale => Answer::Stale,
            PublishCause::RecordConflict => Answer::RecordConflict,
            PublishCause::InvalidRequest => Answer::InvalidRequest,
            PublishCause::OperatorRequired => Answer::OperatorRequired,
            PublishCause::HubUnavailable => Answer::HubUnavailable,
            PublishCause::NotSent(_) => Answer::NotSent,
        },
    }
}

fn fixtures() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../fixtures/fleet-setting-publish-v1.3/cases.json"
    ))
    .unwrap()
}

fn request_id(case: &Value) -> String {
    let record = URL_SAFE_NO_PAD
        .decode(case["request"]["params"]["record_b64url"].as_str().unwrap())
        .unwrap();
    serde_json::from_slice::<Value>(&record).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn every_recorded_answer_has_its_first_attempt_disposition() {
    use Answer::*;
    let mut expected = BTreeMap::from([
        ("module_refused", OperatorRequired),
        ("plain_direct_refused", OperatorRequired),
        ("wrong_record_kind", InvalidRequest),
        ("wrong_payload_digest", InvalidRequest),
        ("bad_payload_shape", InvalidRequest),
        ("bad_signature_encoding", InvalidRequest),
        ("absent_predecessor", Stale),
        ("publish_set", Published),
        ("identical_republish", Published),
        ("record_conflict", RecordConflict),
        ("publish_clear", Published),
        ("newer_record_already_present", Stale),
        ("hub_unavailable", HubUnavailable),
        ("daemon-plan-published", Published),
        ("daemon-plan-identical-retry", Published),
        ("daemon-plan-stale", Stale),
    ]);
    let fixtures = fixtures();
    let cases = fixtures["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 16);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let id = request_id(case);
        let reply = &case["reply"];
        let actual = if let Some(error) = reply.get("error") {
            assert!(reply.get("result").is_none(), "{name}");
            let error = CallError::Module(ErrorBody::new(
                error["code"].as_str().unwrap(),
                error["message"].as_str().unwrap(),
            ));
            classify(&id, Err(&error))
        } else {
            classify(&id, Ok(&serde_json::to_vec(reply).unwrap()))
        };
        assert_eq!(
            actual,
            expected
                .remove(name)
                .unwrap_or_else(|| panic!("unexpected or duplicate case {name}")),
            "{name}"
        );
    }
    assert!(expected.is_empty(), "missing cases: {expected:?}");
}

#[test]
fn a_record_id_from_another_request_does_not_settle_this_dispatch() {
    let fixtures = fixtures();
    let cases = fixtures["cases"].as_array().unwrap();
    let case = |name| cases.iter().find(|case| case["name"] == name).unwrap();
    let set = case("publish_set");
    let clear = case("publish_clear");
    let set_id = request_id(set);
    let clear_id = request_id(clear);
    let clear_reply = serde_json::to_vec(&clear["reply"]).unwrap();
    assert_ne!(set_id, clear_id);
    assert_eq!(classify(&clear_id, Ok(&clear_reply)), Answer::Published);
    assert_eq!(classify(&set_id, Ok(&clear_reply)), Answer::Unknown);

    let wrong = json!({"result": {"outcome": "published", "record_id": "0123456789abcdef0123456789abcdef"}});
    assert_eq!(
        classify(&set_id, Ok(&serde_json::to_vec(&wrong).unwrap())),
        Answer::Unknown
    );
}

#[test]
fn publication_bodies_require_one_wrapper_and_exact_string_members() {
    const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let unknown: &[(&str, &[u8])] = &[
        ("bare success", br#"{"outcome":"published","record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#),
        ("extra outer member", br#"{"result":{"outcome":"published","record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"meta":{}}"#),
        ("second wrapper", br#"{"result":{"result":{"outcome":"stale"}}}"#),
        ("conflicting result and error", br#"{"result":{"outcome":"stale"},"error":{"code":"elicitation_invalid_request"}}"#),
        ("error envelope is not a module error", br#"{"error":{"code":"elicitation_invalid_request","message":"refused"}}"#),
        ("duplicate outer field", br#"{"result":{"outcome":"stale"},"result":{"outcome":"stale"}}"#),
        ("duplicate outcome", br#"{"result":{"outcome":"stale","outcome":"stale"}}"#),
        ("duplicate id", br#"{"result":{"outcome":"published","record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}"#),
        ("duplicate code", br#"{"result":{"outcome":"refused","code":"record_conflict","code":"record_conflict"}}"#),
        ("published missing id", br#"{"result":{"outcome":"published"}}"#),
        ("published extra member", br#"{"result":{"outcome":"published","record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","code":"record_conflict"}}"#),
        ("published wrong id type", br#"{"result":{"outcome":"published","record_id":32}}"#),
        ("refused missing code", br#"{"result":{"outcome":"refused"}}"#),
        ("refused extra member", br#"{"result":{"outcome":"refused","code":"record_conflict","detail":"refused"}}"#),
        ("refused wrong code type", br#"{"result":{"outcome":"refused","code":null}}"#),
        ("unknown refusal code", br#"{"result":{"outcome":"refused","code":"elicitation_invalid_request"}}"#),
        ("no outcome for stale", br#"{"result":{}}"#),
        ("stale extra member", br#"{"result":{"outcome":"stale","code":"record_conflict"}}"#),
        ("no outcome for hub_unavailable", br#"{"result":{"status":"hub_unavailable"}}"#),
        ("hub_unavailable extra member", br#"{"result":{"outcome":"hub_unavailable","detail":"not reached"}}"#),
        ("unknown outcome", br#"{"result":{"outcome":"ready"}}"#),
        ("wrong outcome type", br#"{"result":{"outcome":true}}"#),
        ("wrong result type", br#"{"result":["stale"]}"#),
        ("missing result", br#"{}"#),
        ("truncated body", br#"{"result":{"outcome":"stale"}"#),
        ("trailing body", br#"{"result":{"outcome":"stale"}} {}"#),
        ("malformed bytes", b"\xff"),
    ];
    let wrapped =
        br#"{"result":{"outcome":"published","record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}"#;
    assert_eq!(classify(ID, Ok(wrapped)), Answer::Published);
    for &(name, body) in unknown {
        assert_eq!(classify(ID, Ok(body)), Answer::Unknown, "{name}");
    }
}

#[test]
fn only_known_module_errors_or_proven_non_delivery_are_definite() {
    const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let before_queue = CallError::from(FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    });
    assert_eq!(before_queue.never_forwarded(), Some(true));
    let unrouted = alfonso_core::wire::setting_status::publication_not_sent();
    assert_eq!(classify(ID, Err(&unrouted)), Answer::NotSent);
    assert!(matches!(
        decode_publish_reply(ID, Err(&before_queue)).disposition(),
        PublishDisposition::NotApprovable { cause: PublishCause::NotSent(error) }
            if std::ptr::eq(error, &before_queue)
    ));

    for error in [
        CallError::Module(ErrorBody::new("record_conflict", "unknown module code")),
        CallError::NotSent("reply channel closed".into()),
        CallError::NotSent(
            std::io::Error::other("the shared setting's connection changed before dispatch").into(),
        ),
        CallError::RouteDead(Box::new(ErrorBody::new("unknown_channel", "route closed"))),
    ] {
        assert_eq!(classify(ID, Err(&error)), Answer::Unknown, "{error:?}");
    }
}
