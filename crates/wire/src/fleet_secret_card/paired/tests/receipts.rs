//! What Approvals' reply to a paired fleet card's signed Allow proves
//! ([`Sent::returned`]), and the one Decline a refusal of it may leave
//! ([`Attempts::observe`]).
//!
//! The Desktop recordings (`paired-desktop-v4-allow.json`, answered by
//! device `5555…`, and the error-wrapped `v4-unsigned-answer.json`) are the
//! shape of Approvals' replies only. A receipt that settles an Allow here
//! is synthetic: the recorded reply's shape around this harness's own
//! answering device and the very envelope, digest and signature it sent.

use subc_client_rs::CallError;

use super::*;
use crate::wire::consent::{EXPIRED_FIRST, WITHDRAWN_FIRST, answer_refusal_words};

const UNSIGNED: &str = fixture!("secret-use-fleet-statements-v1.9/v4-unsigned-answer.json");
const PHONE_DECLINE: &str =
    fixture!("secret-use-fleet-statements-v1.9/paired-phone-v4-decline.json");
const DESKTOP_DECLINE: &str =
    fixture!("secret-use-fleet-statements-v1.9/paired-desktop-v4-decline.json");
const FLAT_HOST: &str = fixture!("secret-use-fleet-statements-v1.9/v4-flat-host-get.json");

/// The served card's signed Allow, handed on: what went over the link, and
/// what a record of it must show.
fn sent(case: &Case) -> (Value, Sent) {
    let drawn = case.review();
    let issued = issued(&drawn);
    let signature = sign(&case.signer, issued.bytes_to_sign());
    let signed = issued.verify(Some(&drawn), &signature, NOW).unwrap();
    let (_, params, sent) = signed.handoff(Some(&drawn), &case.live, NOW).unwrap();
    (params, sent)
}

/// The device this desktop answers as on its pairing with the card's
/// computer: never the serving fingerprint, the machine id or the
/// approval key's fingerprint.
fn device(case: &Case) -> String {
    case.rules
        .pairing_identity(F)
        .unwrap()
        .device_fingerprint()
        .to_owned()
}

/// A synthetic receipt, never a recording: the served filing answered
/// `allow` by `device`, carrying exactly what `params` sent, in the shape
/// of Approvals' recorded reply.
fn synthetic(params: &Value, device: &str) -> Value {
    let mut record = parse(GET)["reply"]["result"].take();
    let envelope = BASE64
        .decode(params["envelope_b64url"].as_str().unwrap())
        .unwrap();
    let request = record["secretUse"]["items"][0]["request_id"].clone();
    record["state"] = json!("answered");
    record["answeredAtMs"] = json!(NOW);
    record["answeredChoiceId"] = json!("allow");
    record["answeredDevice"] = json!(device);
    record["secretUseAnswer"] = json!({
        "decision": "allow",
        "duration": "session",
        "envelope_b64url": params["envelope_b64url"],
        "envelope_sha256": hex::encode(Sha256::digest(&envelope)),
        "items": [{"decision": "allow", "request_id": request}],
        "signature_b64url": params["signature_b64url"],
    });
    json!({"result": {"alreadyAnswered": false, "elicitation": record, "ok": true}})
}

fn bytes(reply: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(reply).unwrap())
}

/// The synthetic receipt has the recorded Desktop reply's shape, member for
/// member, and differs from it only in the answering device and the
/// envelope, digest and signature: what this harness sent.
#[test]
fn the_synthetic_receipt_keeps_the_recorded_replys_shape() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let (params, _) = sent(&case);
    let ours = synthetic(&params, &device(&case));
    let recorded = parse(ALLOW)["reply"].take();
    let keys = |value: &Value| {
        let mut keys = value
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort();
        keys
    };
    assert_eq!(keys(&ours["result"]), keys(&recorded["result"]));
    let (mine, theirs) = (
        &ours["result"]["elicitation"],
        &recorded["result"]["elicitation"],
    );
    assert_eq!(keys(mine), keys(theirs));
    for key in keys(theirs) {
        match key.as_str() {
            "answeredDevice" => {
                assert_eq!(theirs[&key], "55555555555555555555555555555555");
                assert_ne!(mine[&key], theirs[&key]);
            }
            "secretUseAnswer" => {
                assert_eq!(keys(&mine[&key]), keys(&theirs[&key]));
                for same in ["decision", "duration", "items"] {
                    assert_eq!(mine[&key][same], theirs[&key][same], "{same}");
                }
            }
            _ => assert_eq!(mine[&key], theirs[&key], "{key}"),
        }
    }
}

/// Only a record of the very filing, answered `allow` by this desktop's
/// device on its pairing with exactly the signed answer sent, settles the
/// Allow. The recorded Desktop replies, answered by another device and
/// carrying another envelope, settle nothing here.
#[test]
fn only_a_receipt_of_the_signed_answer_sent_settles_the_allow() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let (params, sent) = sent(&case);
    let device = device(&case);
    assert_eq!(device.len(), 32);
    let approval = hex::encode(case.key.fingerprint());
    for other in [F, M, approval.as_str()] {
        assert_ne!(device, other, "the answering device is its own value");
    }
    assert_eq!(
        sent.returned(&bytes(&synthetic(&params, &device))),
        Allowed::Taken
    );
    // Bare, without the `result` around it, it says the same.
    let bare = synthetic(&params, &device)["result"].clone();
    assert_eq!(sent.returned(&bytes(&bare)), Allowed::Taken);
    for recorded in [ALLOW, OLD_ALLOW] {
        assert_eq!(
            sent.returned(&bytes(&parse(recorded)["reply"])),
            Allowed::Unproven
        );
    }
}

/// Each negative control leaves the Allow unproven: nothing it says is a
/// record of this desktop's answer, as sent, of this filing.
#[test]
fn no_negative_control_confirms_the_signed_allow() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let (params, sent) = sent(&case);
    let device = device(&case);
    let good = synthetic(&params, &device);
    let edit = |change: &dyn Fn(&mut Value)| {
        let mut reply = good.clone();
        change(&mut reply["result"]["elicitation"]);
        reply
    };
    let answer =
        |change: &dyn Fn(&mut Value)| edit(&|record| change(&mut record["secretUseAnswer"]));
    let approval = hex::encode(case.key.fingerprint());
    let cases: Vec<(&str, Value)> = vec![
        (
            "the paired phone's decline",
            parse(PHONE_DECLINE)["answer"]["reply"].take(),
        ),
        (
            "the recorded desktop decline",
            parse(DESKTOP_DECLINE)["answer"]["reply"].take(),
        ),
        ("a bare ok", json!({"result": {"ok": true}})),
        ("a bare ok, unwrapped", json!({"ok": true})),
        (
            "already answered, no record",
            json!({"result": {"ok": true, "alreadyAnswered": true}}),
        ),
        (
            "another card",
            edit(&|record| record["elicitationId"] = json!("el_2")),
        ),
        (
            "an explicit zero round",
            edit(&|record| record["round"] = json!(0)),
        ),
        ("a later round", edit(&|record| record["round"] = json!(1))),
        (
            "already answered with Decline",
            json!({"result": {"ok": true, "alreadyAnswered": true, "elicitation": edit(&|record| {
                record["answeredChoiceId"] = json!("decline");
            })["result"]["elicitation"]}}),
        ),
        (
            "already answered with another envelope",
            json!({"result": {"ok": true, "alreadyAnswered": true, "elicitation": answer(&|answer| {
                answer["envelope_b64url"] = parse(ALLOW)["params"]["envelope_b64url"].take();
            })["result"]["elicitation"]}}),
        ),
        (
            "already answered for another filing",
            json!({"result": {"ok": true, "alreadyAnswered": true, "elicitation": edit(&|record| {
                record["noAnswer"] = json!("Declined when nobody answers.");
            })["result"]["elicitation"]}}),
        ),
        (
            "this computer's operator app as well",
            edit(&|record| record["answeredSurface"] = json!("operator_app")),
        ),
        (
            "no device",
            edit(&|record| {
                record.as_object_mut().unwrap().remove("answeredDevice");
            }),
        ),
        (
            "the recorded device",
            edit(&|record| record["answeredDevice"] = json!("55555555555555555555555555555555")),
        ),
        (
            "the serving fingerprint as device",
            edit(&|record| record["answeredDevice"] = json!(F)),
        ),
        (
            "the machine id as device",
            edit(&|record| record["answeredDevice"] = json!(M)),
        ),
        (
            "the approval key's fingerprint as device",
            edit(&|record| record["answeredDevice"] = json!(approval)),
        ),
        (
            "the device in capitals",
            edit(&|record| record["answeredDevice"] = json!(device.to_uppercase())),
        ),
        (
            "still pending",
            edit(&|record| record["state"] = json!("pending")),
        ),
        (
            "another duration",
            answer(&|answer| answer["duration"] = json!("once")),
        ),
        (
            "another decision",
            answer(&|answer| answer["decision"] = json!("decline")),
        ),
        (
            "one item declined",
            answer(&|answer| answer["items"][0]["decision"] = json!("decline")),
        ),
        (
            "another request id",
            answer(&|answer| {
                answer["items"][0]["request_id"] = json!("01HF7YAT000000000000000009")
            }),
        ),
        ("no item row", answer(&|answer| answer["items"] = json!([]))),
        (
            "an extra item row",
            answer(&|answer| {
                let row = answer["items"][0].clone();
                answer["items"].as_array_mut().unwrap().push(row);
            }),
        ),
        (
            "another digest",
            answer(&|answer| answer["envelope_sha256"] = json!("00".repeat(32))),
        ),
        (
            "another signature",
            answer(&|answer| {
                answer["signature_b64url"] = parse(ALLOW)["params"]["signature_b64url"].take()
            }),
        ),
        (
            "no secret-use answer",
            edit(&|record| {
                record.as_object_mut().unwrap().remove("secretUseAnswer");
            }),
        ),
        (
            "a signature beside the record",
            edit(&|record| record["signature_b64url"] = params["signature_b64url"].clone()),
        ),
        ("an error mixed with the record", {
            let mut reply = good.clone();
            reply["result"]["error"] = json!({"code": "elicitation_invalid_answer"});
            reply
        }),
        ("an error beside the result", {
            let mut reply = good.clone();
            reply["error"] = json!({"code": "elicitation_invalid_answer"});
            reply
        }),
        (
            "a refusal carrying the record",
            json!({"ok": false, "code": "elicitation_invalid_answer",
                "elicitation": good["result"]["elicitation"]}),
        ),
    ];
    for (why, reply) in cases {
        assert_eq!(sent.returned(&bytes(&reply)), Allowed::Unproven, "{why}");
    }
    // A member repeated anywhere, or no reply at all, proves nothing.
    let text = serde_json::to_string(&good).unwrap();
    let repeated = text.replacen(r#""ok":true"#, r#""ok":true,"ok":true"#, 1);
    assert_ne!(text, repeated);
    for body in [repeated.into_bytes(), b"not json".to_vec(), Vec::new()] {
        assert_eq!(sent.returned(&Ok(body)), Allowed::Unproven);
    }
    assert_eq!(
        sent.returned(&Err(CallError::OutcomeUnknown("lost".into()))),
        Allowed::Unproven
    );
}

/// A refusal alone in its reply says why and what became of the card: the
/// recorded error-wrapped refusal of the unsigned answer, and the same
/// code inside `result`, flat or as the transport's typed refusal, are
/// invalid answers; the card's end says how it ended; another code is a
/// refusal of its own; a transport that proved nothing left says so.
#[test]
fn a_refusal_alone_says_why_and_how_the_card_ended() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let (_, sent) = sent(&case);
    let not_taken = answer_refusal_words("elicitation_invalid_answer", None);
    let recorded = parse(UNSIGNED)["reply"].take();
    assert!(recorded.get("result").is_none(), "the error-wrapped shape");
    let module = |code: &str| {
        Err(CallError::Module(subc_protocol::ErrorBody::new(
            code, "refused",
        )))
    };
    let invalid = Allowed::Invalid(not_taken.clone());
    assert_eq!(sent.returned(&bytes(&recorded)), invalid);
    assert_eq!(
        sent.returned(&bytes(&json!({"result": recorded.clone()}))),
        invalid
    );
    assert_eq!(
        sent.returned(&bytes(
            &json!({"ok": false, "code": "elicitation_invalid_answer", "message": "no"})
        )),
        invalid
    );
    assert_eq!(
        sent.returned(&module("elicitation_invalid_answer")),
        invalid
    );
    assert_eq!(
        sent.returned(&module("elicitation_operator_required")),
        Allowed::Refused(answer_refusal_words("elicitation_operator_required", None))
    );
    assert_eq!(
        sent.returned(&module("elicitation_expired")),
        Allowed::Ended(EXPIRED_FIRST.into())
    );
    assert_eq!(
        sent.returned(&module("not_found")),
        Allowed::Ended(answer_refusal_words("not_found", None))
    );
    let mut record = parse(GET)["reply"]["result"].take();
    let conflict = |record: &Value| json!({"ok": false, "code": "conflict", "elicitation": record});
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!("decline");
    assert_eq!(
        sent.returned(&bytes(&conflict(&record))),
        Allowed::Ended(crate::wire::consent::answered_first(Some("Decline")))
    );
    record["state"] = json!("expired");
    assert_eq!(
        sent.returned(&bytes(&conflict(&record))),
        Allowed::Ended(EXPIRED_FIRST.into())
    );
    record["state"] = json!("withdrawn");
    assert_eq!(
        sent.returned(&bytes(&conflict(&record))),
        Allowed::Ended(WITHDRAWN_FIRST.into())
    );
    // A conflict over another filing, or with none, proves nothing.
    record["noAnswer"] = json!("Declined when nobody answers.");
    assert_eq!(sent.returned(&bytes(&conflict(&record))), Allowed::Unproven);
    assert_eq!(
        sent.returned(&bytes(&json!({"ok": false, "code": "conflict"}))),
        Allowed::Unproven
    );
    assert_eq!(
        sent.returned(&Err(CallError::NotSent("no link".into()))),
        Allowed::NotSent
    );
}

/// A capture of `card` over `live`, at observation `observation`.
fn captured(card: &Value, live: &LiveRoute, observation: u64) -> Served {
    Served::from_watch(
        &crate::wire::consent::card(card).unwrap(),
        live,
        observation,
    )
    .unwrap()
}

/// An Allow Approvals refused as invalid stays spent; its filing's one
/// Decline is free only while a delivery over the same link, received
/// strictly after the refusal, shows the very filing waiting: not the
/// delivery held when the refusal came, not one received before it, not
/// another link's, not a changed filing, and not once that link is gone.
#[test]
fn a_refused_allow_frees_only_the_one_decline_a_later_delivery_shows() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let (_, sent) = sent(&case);
    let key = sent.key().clone();
    let owner = sent.owner();
    let undecided = AttemptKey::new(F, None, "el_1", None);
    let mut held = Attempts::default();
    assert!(held.reserve(&key, owner));
    assert!(held.hand_on(&key, owner));
    const REFUSED_AT: u64 = 7;
    assert!(held.refused(sent, REFUSED_AT));
    assert_eq!(held.refusals().collect::<Vec<_>>(), [&key]);
    let shown = |held: &mut Attempts, served: &Served, mark: u64, live: Option<&LiveRoute>| {
        held.observe("el_1", Some((served, mark)), live);
        held.declines(&key) && held.declines(&undecided)
    };
    let same = &case.served;
    let other_link = route();
    let elsewhere = captured(&parse(GET)["reply"]["result"], &other_link, 2);
    let mut flat = parse(FLAT_HOST)["reply"]["result"].take();
    flat["elicitationId"] = json!("el_1");
    let changed = captured(&flat, &case.live, 3);
    assert!(!held.declines(&key), "before any delivery");
    assert!(
        !shown(&mut held, same, REFUSED_AT, Some(&case.live)),
        "the held delivery"
    );
    assert!(
        !shown(&mut held, same, REFUSED_AT - 1, Some(&case.live)),
        "an earlier one"
    );
    assert!(
        !shown(&mut held, &elsewhere, REFUSED_AT + 1, Some(&case.live)),
        "another link's"
    );
    assert!(
        !shown(&mut held, &elsewhere, REFUSED_AT + 1, Some(&other_link)),
        "on the other link"
    );
    assert!(
        !shown(&mut held, &changed, REFUSED_AT + 1, Some(&case.live)),
        "a changed filing"
    );
    assert!(!shown(&mut held, same, REFUSED_AT + 1, None), "no link now");
    assert!(
        !shown(&mut held, same, REFUSED_AT + 1, Some(&other_link)),
        "a replaced link"
    );
    assert!(
        !held.observe("el_1", None, Some(&case.live)),
        "nothing changed"
    );
    assert!(
        shown(&mut held, same, REFUSED_AT + 1, Some(&case.live)),
        "shown again"
    );
    assert!(!held.allows(&key), "the Allow stays spent");
    assert!(!held.reserve(&key, owner));
    // A changed filing, shown after the refusal, frees the Decline no more;
    // the original filing shown again later frees it again.
    assert!(!shown(
        &mut held,
        &changed,
        REFUSED_AT + 2,
        Some(&case.live)
    ));
    assert!(shown(&mut held, same, REFUSED_AT + 3, Some(&case.live)));
    // Once, for the whole app.
    assert!(held.decline(&undecided));
    assert!(!held.declines(&key) && !held.allows(&key));
    assert!(!shown(&mut held, same, REFUSED_AT + 4, Some(&case.live)));
}

/// An Allow the transport proved never left lets go of its filing, but
/// only for a new press; a refused one, or one another press holds, it
/// leaves alone.
#[test]
fn an_allow_proved_never_sent_frees_its_filing_for_a_new_press_only() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let (_, sent) = sent(&case);
    let key = sent.key().clone();
    let owner = sent.owner();
    let mut held = Attempts::default();
    assert!(!held.not_sent(&sent), "nothing held");
    assert!(held.reserve(&key, owner));
    assert!(!held.not_sent(&sent), "not handed on yet");
    assert!(held.hand_on(&key, owner));
    assert!(!held.allows(&key));
    assert!(held.not_sent(&sent));
    assert!(held.allows(&key) && held.declines(&key));
    assert!(
        !held.holds(&key, owner),
        "nothing carried over to the new press"
    );
    // Refused, it stays spent whatever the transport says later.
    let (_, again) = self::sent(&case);
    assert!(held.reserve(&key, owner) && held.hand_on(&key, owner));
    let (_, refused) = self::sent(&case);
    assert!(held.refused(refused, 1));
    assert!(!held.not_sent(&again));
    assert!(!held.allows(&key));
}
