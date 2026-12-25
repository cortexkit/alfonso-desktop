use super::*;

fn samples() -> Value {
    cases(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/callosum-presence-any-v1/cases.json"
    )))
}

fn open(raw: &Value) -> PresenceRequest {
    let Notice::Request(open) = decode_notice(&bytes(raw)).unwrap() else {
        panic!("expected a request")
    };
    open
}

#[test]
fn the_recorded_desktop_key_verifies_only_the_broadcast_statement() {
    let all = samples();
    let sample = &all["rsa_approve"];
    let mut request = open(&sample["desktop_notices"][0]);
    let spki = hex::decode(text(&all, "desktop_rsa_public_key_spki_hex")).unwrap();
    let key = crate::approval_registration::ApprovalKey::from_public(ApprovalPublicKey::Rsa(&spki))
        .unwrap();
    let signature = STANDARD
        .decode(text(&sample["answer"]["request"]["params"], "signature"))
        .unwrap();
    assert!(key.verify(presence_statement(&request).unwrap().as_bytes(), &signature));
    request.audience = Audience::Targeted;
    assert!(!key.verify(presence_statement(&request).unwrap().as_bytes(), &signature));
}

#[test]
fn the_subscription_requests_both_kinds_of_notice() {
    let all = samples();
    let example = &all["opt_in_and_approve"];
    let plan = presence_watch(FINGERPRINT);
    assert_eq!(example["legacy_phone_watch"]["notices"], json!([]));
    assert_ne!(plan.params, example["legacy_phone_watch"]["params"]);
    assert_eq!(plan.params, example["desktop_watch"]["params"]);
    assert_eq!(plan.params, json!({"any_device":true}));
}

#[test]
fn the_statement_has_the_purpose_of_the_recorded_notice_and_that_devices_binding() {
    let all = samples();
    let example = &all["opt_in_and_approve"];
    for (notices, answer) in [
        (&example["phone_watch"]["notices"], &example["approve"]),
        (
            &example["desktop_watch"]["notices"],
            &example["late_approve"],
        ),
        (
            &all["rsa_approve"]["desktop_notices"],
            &all["rsa_approve"]["answer"],
        ),
    ] {
        let request = open(&notices[0]);
        let expected = &answer["request"]["params"];
        let statement = presence_statement(&request).unwrap();
        assert_eq!(statement, expected["statement"]);
        let signature = STANDARD.decode(text(expected, "signature")).unwrap();
        let plan = presence_approve(FINGERPRINT, &request.request_id, &statement, &signature);
        assert_eq!(plan.params, *expected);
        assert_eq!(plan.op.name(), answer["request"]["method"]);
    }
    for (kind, key) in [("group", "desktop_notice"), ("targeted", "notice")] {
        let sample = &all["purpose_mismatch"][kind];
        let correct = presence_statement(&open(&sample[key])).unwrap();
        let mut wrong = cases(text(&sample["params"], "statement").as_bytes());
        assert_ne!(wrong["v"], cases(correct.as_bytes())["v"]);
        wrong["v"] = cases(correct.as_bytes())["v"].clone();
        assert_eq!(wrong, cases(correct.as_bytes()));
        assert_eq!(
            decode_answer(&bytes(&sample["error"])),
            Err(ReplyError::Refused(AnswerRefusal::BadStatement(
                BadStatement::Value
            )))
        );
    }
}

#[test]
fn an_ambiguous_purpose_or_missing_computer_name_is_not_a_request() {
    let example = &samples()["cancel_and_reconnect"]["desktop_notices"][0];
    for field in ["any_device", "computer_name"] {
        let mut missing = example.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert_eq!(decode_notice(&bytes(&missing)), Err(MalformedNotice));
        for value in [json!(false), json!(null), json!(1), json!("   ")] {
            let mut changed = example.clone();
            changed[field] = value;
            assert_eq!(decode_notice(&bytes(&changed)), Err(MalformedNotice));
        }
    }
}

#[test]
fn only_the_open_group_is_replayed_and_only_a_decline_sends_the_decline_request() {
    let all = samples();
    let cancel = &all["cancel_and_reconnect"];
    assert_eq!(cancel["replayed"], json!([cancel["phone_notices"][0]]));
    let decline = &all["decline"];
    let id = open(&decline["desktop_notices"][0]).request_id;
    let plan = presence_decline(FINGERPRINT, &id);
    assert_eq!(plan.params, decline["answer"]["request"]["params"]);
    assert_eq!(decode_answer(&bytes(&decline["answer"]["reply"])), Ok(()));
    for (key, ended) in [
        ("decline", EndReason::Answered),
        ("expiry", EndReason::Expired),
        ("cancel_and_reconnect", EndReason::Withdrawn),
    ] {
        let events = &all[key]["desktop_notices"];
        let request_id = open(&events[0]).request_id;
        assert_eq!(
            decode_notice(&bytes(&events[1])),
            Ok(Notice::Ended {
                request_id,
                reason: ended
            })
        );
    }
    assert_eq!(
        decode_answer(&bytes(&all["expiry"]["late_error"])),
        Err(ReplyError::Refused(AnswerRefusal::Expired))
    );
}
