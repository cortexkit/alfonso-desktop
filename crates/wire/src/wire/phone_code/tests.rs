//! Every sample Callosum recorded of a code's window goes through the
//! writers and readers here.

use std::cell::RefCell;
use std::time::Duration;

use subc_protocol::ErrorBody;

use super::*;

const ADDED_BEFORE: &str = "4bb06f8e4e3a7715d201d573d0aa4237";

fn cases(text: &str) -> Vec<Value> {
    let set: Value = serde_json::from_str(text).unwrap();
    set["cases"].as_array().unwrap().clone()
}

fn module(code: &str, message: &str, detail: Option<Value>) -> CallError {
    let mut body = ErrorBody::new(code, message);
    body.detail = detail;
    CallError::Module(body)
}

#[test]
fn the_recorded_open_refusals_choose_their_own_remedies() {
    let vectors = cases(fixture!("pairing-qr-open-refusals-v1-pretag/cases.json"));
    assert_eq!(vectors.len(), 5);
    for case in vectors {
        let id = case["id"].as_str().unwrap();
        let write = Write::Open(Purpose::Add);
        assert_eq!(case["request"]["method"], write.op().name());
        assert_eq!(case["request"]["params"], write.params());
        let error =
            CallError::Module(serde_json::from_value(case["outcome"]["error"].clone()).unwrap());
        let expected = match id {
            "not-in-account" => OpenRefusal::NotInAccount,
            "device-list-missing" => OpenRefusal::DeviceListMissing,
            "nobody-can-connect" => OpenRefusal::NobodyCanConnect,
            "any-other-failure" => OpenRefusal::Failed(None),
            "still-starting" => OpenRefusal::NotReady,
            _ => panic!("a sample nobody reads: {id}"),
        };
        assert_eq!(
            Refusal::of(&error, write.op()),
            Refusal::Open(expected),
            "{id}"
        );
    }
}

#[test]
fn an_unrecognized_first_cause_never_repeats_a_write() {
    let vectors = cases(fixture!("pairing-qr-open-refusals-v1-pretag/cases.json"));
    let mut error = vectors[0]["outcome"]["error"].clone();
    let causes = error["detail"]["causes"].as_array_mut().unwrap();
    let mut first = causes[0].clone();
    first["code"] = "a-new-cause".into();
    causes.insert(0, first);
    for code in ["fed_target_unavailable", "fed_not_ready"] {
        error["code"] = code.into();
        let refusal = Refusal::of(
            &CallError::Module(serde_json::from_value(error.clone()).unwrap()),
            Op::CallosumPhoneCodeOpen,
        );
        assert_eq!(
            refusal,
            Refusal::Open(OpenRefusal::Failed(
                error["message"].as_str().map(str::to_owned),
            ))
        );
    }
}

fn words() -> Write {
    Write::Confirm {
        window: 42,
        words: Secret::new("river apple cloud lamp"),
    }
}

async fn answer(write: &Write, answer: Result<Vec<u8>, CallError>) -> Result<Reply, Refusal> {
    send_using(write, async |_, _, _| answer).await
}

#[tokio::test]
async fn each_recorded_open_and_cancel_is_what_the_app_sends_and_reads() {
    let cases = cases(fixture!("pairing-qr-ops-v2/ops.json"));
    let mut sent = Vec::new();
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let window = case["request"]["params"]["window_id"].as_u64();
        let write = match window {
            Some(window) => Write::Cancel { window },
            None => Write::Open(Purpose::Add),
        };
        // The app opens no window for a permission group or another kind of
        // device, and sends no field of its own.
        if case["request"]["params"] == write.params() {
            assert_eq!(case["request"]["method"], write.op().name(), "{id}");
            sent.push(id);
        }
        let recorded = match case["outcome"].get("error") {
            Some(error) => Err(CallError::Module(
                serde_json::from_value(error.clone()).unwrap(),
            )),
            None => Ok(serde_json::to_vec(&case["outcome"]["response"]).unwrap()),
        };
        let expected = match id {
            "without-group" | "named-group" => Ok(Reply::Opened(Opened {
                window: 42,
                code: Secret::new("<exact QR text>"),
                expires_at: 1_792_500_300_000,
            })),
            "cancel-open" | "cancel-pending" => Ok(Reply::Cancelled),
            "cancel-already-ended" | "cancel-unknown-window" => Err(Refusal::Ended),
            "unknown-group" => Err(Refusal::Open(OpenRefusal::Failed(Some(
                "unknown expose profile \"missing\"".into(),
            )))),
            "cancel-unknown-field" | "cancel-non-direct-caller" => Err(Refusal::Refused),
            other => panic!("a sample nobody reads: {other}"),
        };
        assert_eq!(answer(&write, recorded).await, expected, "{id}");
    }
    assert_eq!(
        sent,
        [
            "without-group",
            "cancel-open",
            "cancel-already-ended",
            "cancel-pending",
            "cancel-unknown-window",
            "cancel-non-direct-caller"
        ]
    );
}

#[test]
fn a_phone_that_proves_itself_again_is_named_in_place_of_a_kind() {
    let write = Write::Open(Purpose::Check(ADDED_BEFORE.into()));
    assert_eq!(write.op(), Op::CallosumPhoneCodeOpen);
    assert_eq!(write.params(), json!({ "attest": ADDED_BEFORE }));
}

#[tokio::test]
async fn the_words_go_with_their_window_and_wait_for_the_systems_question() {
    let seen = RefCell::new(None);
    let reply = send_using(&words(), async |op, params, options: CallOptions| {
        *seen.borrow_mut() = Some((op, params, options.timeout));
        Ok(br#"{"result":"granted"}"#.to_vec())
    })
    .await;
    assert_eq!(reply, Ok(Reply::Granted { proof: None }));
    assert_eq!(
        seen.into_inner(),
        Some((
            Op::CallosumPhoneCodeConfirm,
            json!({ "window_id": 42, "words": "river apple cloud lamp" }),
            Duration::from_secs(300)
        ))
    );
    let proven = answer(
        &words(),
        Ok(br#"{"result":"mismatch","proof":{"state":"refused","reason":"unlocked"}}"#.to_vec()),
    )
    .await;
    assert_eq!(
        proven,
        Ok(Reply::Mismatch {
            proof: Some(Proof {
                state: "refused".into(),
                reason: Some("unlocked".into())
            }),
            reason: None,
        })
    );
    for unread in [&b"{}"[..], br#"{"result":"later"}"#, b"[]", b"not json"] {
        assert_eq!(
            answer(&words(), Ok(unread.to_vec())).await,
            Err(Refusal::Unanswered)
        );
    }
}

#[tokio::test]
async fn every_refusal_of_the_words_is_told_apart() {
    for refusal in confirmation::samples::refusals("Nothing was added.") {
        let sentence = refusal.message.clone();
        assert_eq!(
            answer(&words(), Err(CallError::Module(refusal.clone()))).await,
            Err(Refusal::Said(sentence))
        );
        let older = confirmation::samples::older(&refusal);
        let read = answer(&words(), Err(CallError::Module(older.clone()))).await;
        let expected = match older.code.as_str() {
            confirmation::BACKOFF => Refusal::Wait(
                older
                    .detail
                    .and_then(|detail| detail["retry_after_ms"].as_u64()),
            ),
            _ => Refusal::Declined,
        };
        assert_eq!(read, Err(expected));
    }
    for (code, expected) in [
        ("fed_operator_app_only", Refusal::AppOnly),
        ("fed_pairing_busy", Refusal::Busy),
        ("fed_pairing_not_pending", Refusal::Ended),
        ("fed_pairing_not_found", Refusal::Ended),
        ("fed_not_ready", Refusal::Refused),
        ("fed_target_unavailable", Refusal::Refused),
        ("fed_not_authorized", Refusal::Refused),
        ("fed_later", Refusal::Refused),
    ] {
        assert_eq!(
            answer(&words(), Err(module(code, "why", None))).await,
            Err(expected),
            "{code}"
        );
    }
    let lost = CallError::OutcomeUnknown("lost".into());
    assert_eq!(answer(&words(), Err(lost)).await, Err(Refusal::Unanswered));
}

#[test]
fn every_recorded_confirm_reply_is_read() {
    let set: Value = serde_json::from_str(fixture!("pairing-qr-watch-v3/confirm.json")).unwrap();
    let cases = set["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let expected = match id {
            "granted" => Reply::Granted { proof: None },
            "wrong_words" => Reply::Mismatch {
                proof: None,
                reason: None,
            },
            "device_not_available"
            | "device_changed"
            | "paired_otherwise"
            | "not_a_verified_phone"
            | "no_proof" => Reply::Mismatch {
                proof: None,
                reason: Some(id.to_owned()),
            },
            other => panic!("a recorded reply nobody listed: {other}"),
        };
        assert_eq!(
            reply(&words(), case["reply_json"].as_str().unwrap().as_bytes()),
            Some(expected),
            "{id}"
        );
    }

    // Shapes `confirm.json` doesn't hold, written by hand: a `reason` beside
    // `proof` or from a later Connected Devices, a null `reason`, and a
    // `reason` on `granted` (only a mismatch's `reason` is read).
    let with_proof = serde_json::to_vec(&json!({
        "result": "mismatch",
        "reason": "device_changed",
        "proof": { "state": "refused", "reason": "unlocked" },
    }))
    .unwrap();
    assert_eq!(
        reply(&words(), &with_proof),
        Some(Reply::Mismatch {
            proof: Some(Proof {
                state: "refused".into(),
                reason: Some("unlocked".into()),
            }),
            reason: Some("device_changed".to_owned()),
        })
    );
    assert_eq!(
        reply(
            &words(),
            br#"{"result":"mismatch","reason":"a_reason_from_later"}"#
        ),
        Some(Reply::Mismatch {
            proof: None,
            reason: Some("a_reason_from_later".to_owned()),
        })
    );
    assert_eq!(
        reply(&words(), br#"{"result":"mismatch","reason":null}"#),
        Some(Reply::Mismatch {
            proof: None,
            reason: None
        })
    );
    assert_eq!(
        reply(
            &words(),
            br#"{"result":"granted","reason":"device_changed"}"#
        ),
        Some(Reply::Granted { proof: None })
    );
}

#[test]
fn each_recorded_state_is_read_and_a_later_one_is_skipped() {
    let phone = |name: Option<&str>, already_paired: bool| Notice::Claimed {
        name: name.map(str::to_owned),
        fingerprint: ADDED_BEFORE.into(),
        already_paired,
    };
    for case in cases(fixture!("pairing-qr-watch-v3/events.json")) {
        let id = case["id"].as_str().unwrap();
        let expected = match id {
            "open" => Notice::Open,
            "granted" => Notice::Granted,
            "declined" => Notice::Declined,
            "expired" => Notice::Expired,
            "foreign_attempt" | "foreign_attempt_ipv6" | "foreign_attempt_relay" => {
                Notice::Stranger
            }
            "claimed_name_null" => phone(None, false),
            "claimed_name_present" | "claimed_ipv6" | "claimed_relay" => {
                phone(Some("iPhone"), false)
            }
            "claimed_display_safe" => phone(Some("iPhone[31m \"\\"), false),
            "claimed_already_paired" => phone(Some("iPhone"), true),
            other => panic!("a sample nobody reads: {other}"),
        };
        let event = case["event_json"].as_str().unwrap().as_bytes();
        assert_eq!(notice(event), Ok(Some(expected)), "{id}");
    }
    assert_eq!(notice(br#"{"state":"later","more":1}"#), Ok(None));
    assert!(notice(br#"{"state":"claimed","device_name":null}"#).is_err());
    // `already_paired` is true only when it is sent as `true`.
    for extra in ["", ",\"already_paired\":false", ",\"already_paired\":null"] {
        let bytes = format!("{{\"state\":\"claimed\",\"fingerprint\":\"{ADDED_BEFORE}\"{extra}}}");
        assert_eq!(notice(bytes.as_bytes()), Ok(Some(phone(None, false))));
    }
}

/// The states of one window, as a stand-in Callosum sends them, and how
/// often it was asked.
async fn followed(events: &[&[u8]], end: Result<(), CallError>) -> (Vec<Notice>, u32) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let asked = RefCell::new(0);
    let mut end = Some(end);
    watch_using(
        42,
        tx,
        |op, params| {
            assert_eq!(op, Op::CallosumPhoneCodeWatch);
            assert_eq!(params, json!({ "window_id": 42 }));
            *asked.borrow_mut() += 1;
            std::future::ready(Ok(events
                .iter()
                .map(|event| event.to_vec())
                .rev()
                .collect()))
        },
        async |left: &mut Vec<Vec<u8>>| left.pop(),
        async |_| end.take().unwrap(),
    )
    .await;
    let mut heard = Vec::new();
    while let Ok(notice) = rx.try_recv() {
        heard.push(notice);
    }
    (heard, asked.into_inner())
}

#[tokio::test]
async fn a_window_is_followed_once_and_to_its_last_state() {
    let (heard, asked) = followed(
        &[
            br#"{"state":"open"}"#,
            br#"{"state":"later"}"#,
            b"not json",
            br#"{"state":"granted"}"#,
            br#"{"state":"open"}"#,
        ],
        Ok(()),
    )
    .await;
    assert_eq!((heard, asked), (vec![Notice::Open, Notice::Granted], 1));
    // One that breaks off is not opened again.
    let broken = Err(CallError::OutcomeUnknown("lost".into()));
    let (heard, asked) = followed(&[br#"{"state":"open"}"#], broken).await;
    assert_eq!((heard, asked), (vec![Notice::Open], 1));
}

#[tokio::test]
async fn the_devices_are_read_with_how_each_phone_proved_itself() {
    let rows: serde_json::Map<String, Value> =
        serde_json::from_str(fixture!("android-proof-v1/devices-rows.json")).unwrap();
    assert_eq!(rows.len(), 4);
    for (state, row) in rows {
        let read = look_using(async |op, params| {
            assert_eq!((op, params), (Op::CallosumDevicesRead, json!({})));
            Ok(serde_json::to_vec(&json!({ "devices": [row] })).unwrap())
        })
        .await
        .unwrap();
        let proof = read.devices[0].proof.clone().unwrap();
        assert_eq!(proof.state, state);
        assert_eq!(proof.reason.is_none(), state == "accepted");
    }
    let refused = look_using(async |_, _| Err(module("fed_not_ready", "not yet", None))).await;
    assert!(refused.is_none());
}

/// Neither the code's text nor the words can reach a log line or a debug
/// print through these types, even when an answer can't be read.
#[test]
fn neither_the_code_nor_the_words_can_be_printed() {
    let opened = reply(
        &Write::Open(Purpose::Add),
        br#"{"window_id":42,"qr_payload":"SECRETCODE","expires_at_ms":1}"#,
    );
    let printed = format!("{:?} {opened:?}", words());
    for secret in ["SECRETCODE", "river", "lamp"] {
        assert!(!printed.contains(secret), "{printed}");
    }
    assert!(printed.contains("42"));
}
