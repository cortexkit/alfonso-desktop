//! Permission eligibility beside a paired status (`config-consent-v6.1`), and
//! a same-key confirmation that leaves it unchanged
//! (`desktop-approver-v2.3`). Tests marked constructed edit a copy of a
//! recorded reply in memory; the recorded files are never changed.

use super::*;

fn key_operations(version: &str) -> Value {
    let bytes = match version {
        "6" => fixture!("config-consent-v6/key-operations.json"),
        _ => fixture!("config-consent-v6.1/key-operations.json"),
    };
    cases(bytes.as_bytes())
}

fn operation<'a>(sample: &'a Value, name: &str) -> &'a Value {
    sample["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no recorded case {name}"))
}

fn observe(reply: &Value) -> Result<StatusObservation, ReplyError<StatusRefusal>> {
    decode_status_observation(&bytes(reply))
}

/// Constructed: the recorded eligible desktop status with its two fleet
/// members replaced, `None` leaving a member out.
fn fleet_shape(records: Option<Value>, since: Option<Value>) -> Eligibility {
    let sample = key_operations("6.1");
    let recorded = &operation(&sample, "desktop_status_vouched")["reply"];
    let mut reply = recorded.clone();
    let members = reply.as_object_mut().unwrap();
    for (key, value) in [("fleet_records", records), ("fleet_since_ms", since)] {
        match value {
            Some(value) => members.insert(key.into(), value),
            None => members.remove(key),
        };
    }
    let observation = observe(&reply).expect("no fleet shape makes a registration malformed");
    assert_eq!(
        observation.reply,
        StatusReply::Registered(registered_facts(recorded)),
        "the registration stands for other approvals whatever the fleet members say"
    );
    observation.eligibility
}

#[test]
fn fleet_absent_proves_nothing_about_permissions() {
    assert_eq!(fleet_shape(None, None), Eligibility::Unverified);
    assert_eq!(fleet_shape(None, Some(json!(300))), Eligibility::Unverified);
}

#[test]
fn fleet_true_with_a_time_is_eligible() {
    assert_eq!(
        fleet_shape(Some(json!(true)), Some(json!(300))),
        Eligibility::Eligible { since_ms: 300 }
    );
}

#[test]
fn fleet_true_with_a_null_time_proves_nothing() {
    assert_eq!(
        fleet_shape(Some(json!(true)), Some(Value::Null)),
        Eligibility::Unverified
    );
}

#[test]
fn fleet_true_without_a_time_proves_nothing() {
    assert_eq!(
        fleet_shape(Some(json!(true)), None),
        Eligibility::Unverified
    );
}

#[test]
fn fleet_false_with_a_null_time_is_lost() {
    assert_eq!(
        fleet_shape(Some(json!(false)), Some(Value::Null)),
        Eligibility::Lost
    );
}

#[test]
fn fleet_false_with_a_time_proves_nothing() {
    assert_eq!(
        fleet_shape(Some(json!(false)), Some(json!(300))),
        Eligibility::Unverified
    );
}

#[test]
fn fleet_false_without_a_time_proves_nothing() {
    assert_eq!(
        fleet_shape(Some(json!(false)), None),
        Eligibility::Unverified
    );
}

#[test]
fn fleet_members_of_the_wrong_type_prove_nothing() {
    for (records, since) in [
        (json!("true"), json!(300)),
        (json!(1), json!(300)),
        (json!({}), json!(300)),
        (json!(true), json!("300")),
        (json!(true), json!(true)),
        (json!(true), json!([300])),
        (json!("false"), Value::Null),
        (json!(0), Value::Null),
    ] {
        assert_eq!(
            fleet_shape(Some(records.clone()), Some(since.clone())),
            Eligibility::Unverified,
            "{records} with {since}"
        );
    }
}

#[test]
fn fleet_times_are_whole_numbers_up_to_two_to_the_53_minus_one() {
    let sample = key_operations("6.1");
    let recorded =
        serde_json::to_string(&operation(&sample, "desktop_status_vouched")["reply"]).unwrap();
    assert!(recorded.contains(r#""fleet_since_ms":300"#));
    for (time, expected) in [
        ("0", Eligibility::Eligible { since_ms: 0 }),
        (
            "9007199254740991",
            Eligibility::Eligible {
                since_ms: 9_007_199_254_740_991,
            },
        ),
        ("9007199254740992", Eligibility::Unverified),
        ("-1", Eligibility::Unverified),
        ("1.5", Eligibility::Unverified),
    ] {
        let reply = recorded.replace(
            r#""fleet_since_ms":300"#,
            &format!(r#""fleet_since_ms":{time}"#),
        );
        let observation = decode_status_observation(reply.as_bytes())
            .unwrap_or_else(|error| panic!("{time} made the reply unreadable: {error:?}"));
        assert_eq!(observation.eligibility, expected, "{time}");
    }
}

/// The five desktop reads Connected Devices recorded: each is the status
/// request this desktop sends over the pairing, and none names a `source`.
#[test]
fn desktop_status_v61_reads_the_five_desktop_cases() {
    let sample = key_operations("6.1");
    let plan = consent_key_status(FINGERPRINT);
    assert!(
        plan.for_test_connection(None).is_err(),
        "never this computer"
    );
    let (op, params) = plan.for_connection(&paired(FINGERPRINT)).unwrap();
    for (name, eligibility) in [
        ("desktop_status_none", Eligibility::Unverified),
        (
            "desktop_status_vouched",
            Eligibility::Eligible { since_ms: 300 },
        ),
        ("desktop_status_unvouched", Eligibility::Lost),
        (
            "desktop_status_revouched",
            Eligibility::Eligible { since_ms: 400 },
        ),
        // Vouched with no recorded voucher reads like a lost voucher.
        ("desktop_status_no_voucher", Eligibility::Lost),
    ] {
        let case = operation(&sample, name);
        assert_eq!(request_value(op, params), case["request"], "{name}");
        let reply = &case["reply"];
        assert!(reply.get("source").is_none(), "{name}");
        let expected = if name == "desktop_status_none" {
            StatusReply::None(pairing_facts(reply))
        } else {
            StatusReply::Registered(registered_facts(reply))
        };
        assert_eq!(decode_status(&bytes(reply)), Ok(expected.clone()), "{name}");
        assert_eq!(
            observe(reply),
            Ok(StatusObservation {
                reply: expected,
                eligibility,
            }),
            "{name}"
        );
    }
}

/// The voucher losing its permission, then the same key vouched for again:
/// two successive reads of one registration, with no write between them on
/// this desktop's side.
#[test]
fn lost_eligibility_returns_with_the_later_revouched_read() {
    let sample = key_operations("6.1");
    let lost = observe(&operation(&sample, "desktop_status_unvouched")["reply"]).unwrap();
    let restored = observe(&operation(&sample, "desktop_status_revouched")["reply"]).unwrap();
    assert_eq!(
        lost.reply, restored.reply,
        "the same key on the same pairing"
    );
    assert_eq!(lost.eligibility, Eligibility::Lost);
    assert_eq!(
        restored.eligibility,
        Eligibility::Eligible { since_ms: 400 }
    );
}

/// The phone's own reads and registrations from version 6, kept byte for
/// byte in 6.1: the same status reader takes them, and the registration
/// replies have the shape of a desktop's confirmation.
#[test]
fn phone_cases_v6_stay_readable() {
    let earlier = key_operations("6");
    let later = key_operations("6.1");
    let earlier_cases = earlier["cases"].as_array().unwrap();
    assert_eq!(earlier_cases.len(), 8);
    assert_eq!(
        &later["cases"].as_array().unwrap()[..8],
        earlier_cases.as_slice()
    );
    let plan = consent_key_status(FINGERPRINT);
    let (op, params) = plan.for_connection(&paired(FINGERPRINT)).unwrap();
    for case in earlier_cases {
        let name = text(case, "name");
        let reply = &case["reply"];
        if text(&case["request"], "method") == "callosum.consent_key_status" {
            assert_eq!(request_value(op, params), case["request"], "{name}");
        }
        match name {
            "status_none" | "status_after_repair" => assert_eq!(
                observe(reply),
                Ok(StatusObservation {
                    reply: StatusReply::None(pairing_facts(reply)),
                    eligibility: Eligibility::Unverified,
                }),
                "{name}"
            ),
            "status_registered" | "status_reregistered" => assert_eq!(
                observe(reply),
                Ok(StatusObservation {
                    reply: StatusReply::Registered(registered_facts(reply)),
                    eligibility: Eligibility::Eligible {
                        since_ms: if name == "status_registered" {
                            100
                        } else {
                            200
                        },
                    },
                }),
                "{name}"
            ),
            "register" | "register_after_repair" => assert_eq!(
                decode_confirm(&bytes(reply)),
                Ok(ConfirmReply::Registered(registered_facts(reply))),
                "{name}"
            ),
            "register_same_key" => assert_eq!(
                decode_confirm(&bytes(reply)),
                Ok(ConfirmReply::AlreadyRegistered(registered_facts(reply)))
            ),
            "register_replacement" => assert_eq!(
                decode_confirm(&bytes(reply)),
                Ok(ConfirmReply::Replaced(registered_facts(reply)))
            ),
            other => panic!("new phone case {other}"),
        }
    }
}

/// Confirming the key the paired computer already holds, untyped and typed,
/// answers `already_registered`, and the paired computer's status reads the
/// same before and after: the confirmation is idempotent. It proves no
/// return from lost eligibility; the 6.1 reads above do that.
#[test]
fn revouch_v23_same_key_confirmation_is_idempotent() {
    let sample = cases(fixture!("callosum-desktop-approver-v2.3/cases.json").as_bytes());
    let earlier = cases(fixture!("callosum-desktop-approver-v2.2/cases.json").as_bytes());
    // Every 2.2 entry is kept byte for byte, so the 2.2 tests cover them here.
    for group in ["app", "phone"] {
        assert_eq!(sample[group], earlier[group], "{group}");
    }
    let revouch = &sample["revouch"];
    let same_key = &revouch["confirm_same_key"];
    let request = cases(text(same_key, "request").as_bytes());
    let params = &request["params"];
    let computer = text(params, "computer");
    let device = hex_bytes(params, "device_key");
    let public: [u8; 65] = STANDARD
        .decode(text(params, "approval_key"))
        .unwrap()
        .try_into()
        .unwrap();
    let build =
        |token| approval_key_confirm(computer, &device, ApprovalPublicKey::P256(&public), token);
    let sent = |plan: Result<Plan, BuildError>| {
        let plan = plan.unwrap();
        let (op, params) = plan.for_test_connection(None).unwrap();
        request_value(op, params)
    };

    assert_eq!(sent(build(None)), request);
    let reply = cases(text(same_key, "reply").as_bytes());
    let facts = registered_facts(&reply);
    assert_eq!(
        decode_confirm(text(same_key, "reply").as_bytes()),
        Ok(ConfirmReply::AlreadyRegistered(facts.clone()))
    );
    assert_eq!(
        hex::encode(<sha2::Sha256 as sha2::Digest>::digest(public)),
        facts.approval_key_fingerprint
    );
    let vouch = &revouch["vouch_result"];
    assert_eq!(text(vouch, "outcome"), "already_registered");
    assert_eq!(text(vouch, "fingerprint"), facts.approval_key_fingerprint);

    let challenge = &revouch["typed"]["challenge"];
    assert_eq!(
        sent(build(None)),
        cases(text(challenge, "request").as_bytes())
    );
    let Err(ReplyError::Refused(ConfirmRefusal::TypedConfirmationRequired { summary, token })) =
        decode_confirm(text(challenge, "reply").as_bytes())
    else {
        panic!("the typed path must answer with a challenge");
    };
    assert_eq!(
        summary,
        "Let Alfonso Desktop on this computer answer approvals from \"Test VM\"?"
    );
    let retry = &revouch["typed"]["retry"];
    assert_eq!(
        sent(build(Some(&token))),
        cases(text(retry, "request").as_bytes())
    );
    assert_eq!(
        decode_confirm(text(retry, "reply").as_bytes()),
        Ok(ConfirmReply::AlreadyRegistered(facts.clone()))
    );

    let eligible = StatusObservation {
        reply: StatusReply::Registered(facts),
        eligibility: Eligibility::Eligible { since_ms: 100 },
    };
    assert_eq!(observe(&revouch["status_before"]), Ok(eligible.clone()));
    assert_eq!(observe(&revouch["status_after"]), Ok(eligible));
}
