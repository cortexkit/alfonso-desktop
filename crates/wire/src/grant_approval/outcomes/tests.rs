use serde_json::json;

use super::*;
use crate::grant_approval::tests::{COMPUTER, Fixture, missing_keys, pairing};

#[test]
fn a_time_refusal_requires_a_fresh_read_and_a_new_press_only_for_the_matching_hour() {
    let suite: Value = serde_json::from_str(fixture!("grant-hour-v1/time-refusals.json")).unwrap();
    for reason in ["hour_over", "signed_before_card", "signed_ahead"] {
        let refused = &suite[reason]["refused"];
        let reply = &refused["reply"];
        let card = &reply["result"]["elicitation"];
        let (carrier, _) = crate::grant_review::GrantReview::inspect(card);
        let id = refused["params"]["elicitationId"].as_str().unwrap();
        let hour = refused["params"]["choiceId"].as_str().unwrap();
        let outcome = |response: &Value, pick| {
            fold(
                Ok(serde_json::to_vec(response).unwrap()),
                id,
                &carrier,
                (Decision::Allow, pick),
                Attribution::Here,
            )
            .fold
        };
        assert_eq!(outcome(reply, hour), Fold::RecheckTime, "{reason}");
        assert_eq!(outcome(reply, "approve"), Fold::Unknown);
        let mut changed = reply.clone();
        changed["result"]["elicitation"]["grant"]["hour"]["grant_id"] = json!("other");
        assert_eq!(outcome(&changed, hour), Fold::Unknown);
        let mut changed = reply.clone();
        changed["result"]["alreadyAnswered"] = json!(true);
        assert_eq!(outcome(&changed, hour), Fold::Unknown);
    }
}

type Object<'a> = BTreeMap<String, &'a RawValue>;

fn member<'a>(raw: &'a RawValue, path: &[&str]) -> &'a RawValue {
    path.iter().fold(raw, |parent, key| {
        serde_json::from_str::<Object<'_>>(parent.get()).unwrap()[*key]
    })
}

fn suite() -> Vec<&'static RawValue> {
    let suite: &RawValue = serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap();
    serde_json::from_str(member(suite, &["cases"]).get()).unwrap()
}

#[test]
fn all_eight_recorded_first_answers_and_conflicts_fold_by_bound_choice_and_device() {
    let mut registration = crate::approval_registration::Rules::new(missing_keys());
    registration.pair(pairing(1));
    let identity = registration.pairing_identity(COMPUTER).unwrap();
    let desktop = identity.device_fingerprint();
    let mut accepted = 0;
    let mut conflicts = 0;
    for raw_case in suite() {
        let case: Value = serde_json::from_str(raw_case.get()).unwrap();
        if case.get("operator_get_pending").is_none() {
            continue;
        }
        let pending = &case["operator_get_pending"]["reply"]["result"];
        let id = pending["elicitationId"].as_str().unwrap();
        let carrier = CarrierEvidence::from_outer(pending);
        let choice = match case["answer"]["params"]["choiceId"].as_str().unwrap() {
            "approve" => Decision::Allow,
            "decline" => Decision::Decline,
            _ => panic!("expected a recorded grant decision"),
        };
        let raw_reply = member(raw_case, &["answer", "reply"]).get();
        let attribution = if case["case"].as_str().unwrap().contains("-local-") {
            Attribution::Here
        } else {
            Attribution::Paired(Some(desktop))
        };
        let verify = |reply: &str, choice, attribution| {
            fold(
                Ok(reply.as_bytes().to_vec()),
                id,
                &carrier,
                (choice, "approve"),
                attribution,
            )
            .fold
        };
        let reply = if matches!(attribution, Attribution::Here) {
            raw_reply.to_owned()
        } else {
            assert_eq!(verify(raw_reply, choice, attribution), Fold::Unknown);
            assert_eq!(
                verify(raw_reply, choice, Attribution::Paired(None)),
                Fold::Unknown
            );
            // The producer uses a synthetic device. Rewrite only its attribution.
            let mut reply = case["answer"]["reply"].clone();
            let answered = &mut reply["result"]["elicitation"];
            assert_eq!(
                answered["answeredDevice"],
                "20000000000000000000000000000000"
            );
            answered["answeredDevice"] = json!(desktop);
            reply.to_string()
        };
        assert_eq!(
            verify(&reply, choice, attribution),
            Fold::Settled(AnswerOutcome::Accepted)
        );
        accepted += 1;

        for (field, attempted) in [
            ("conflict_decline_after_approve", Decision::Decline),
            ("conflict_approve_after_decline", Decision::Allow),
        ] {
            if case.get(field).is_some() {
                let reply = member(raw_case, &[field, "reply"]).get();
                assert_eq!(
                    verify(reply, attempted, attribution),
                    Fold::Settled(AnswerOutcome::Refused)
                );
                assert_eq!(
                    verify(reply, attempted, Attribution::Paired(None)),
                    Fold::Unknown
                );
                conflicts += 1;
            }
        }
    }
    assert_eq!((accepted, conflicts), (8, 8));
}

fn accepted_decline(fixture: &Fixture) -> Value {
    let mut record = fixture.record();
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!("decline");
    record["answeredSurface"] = json!("operator_app");
    json!({"result": {"ok": true, "alreadyAnswered": false, "elicitation": record}})
}

/// The client can send an answer again after an attempt that may have
/// arrived. An error that speaks only of the last attempt leaves the answer
/// unknown, so nothing frees the card for a second one.
#[test]
fn an_answer_is_unsent_only_with_proof_that_no_attempt_left() {
    let fixture = Fixture::new(0, false);
    let carrier = fixture.card().grant_carrier().unwrap();
    let folded = |error| {
        fold(
            Err(error),
            &fixture.id,
            carrier,
            (Decision::Allow, "approve"),
            Attribution::Here,
        )
        .fold
    };
    assert_eq!(
        folded(CallError::NotSent("the last attempt never left".into())),
        Fold::Unknown
    );
    assert_eq!(folded(crate::wire::no_link()), Fold::NotSent);
    assert_eq!(folded(crate::wire::no_paired_link()), Fold::NotSent);
}

#[test]
fn contradictions_missing_evidence_and_repeats_are_unknown() {
    let fixture = Fixture::new(0, false);
    let carrier = fixture.card().grant_carrier().unwrap();
    let good = accepted_decline(&fixture);
    let verify = |body: &str| {
        fold(
            Ok(body.as_bytes().to_vec()),
            &fixture.id,
            carrier,
            (Decision::Decline, "approve"),
            Attribution::Here,
        )
        .fold
    };
    assert_eq!(
        verify(&good.to_string()),
        Fold::Settled(AnswerOutcome::Accepted)
    );
    let mut unattributed = good.clone();
    unattributed["result"]["elicitation"]
        .as_object_mut()
        .unwrap()
        .remove("answeredSurface");
    let evidence = fold(
        Ok(serde_json::to_vec(&unattributed).unwrap()),
        &fixture.id,
        carrier,
        (Decision::Decline, "approve"),
        Attribution::Here,
    );
    assert_eq!(evidence.fold, Fold::Unknown);
    assert_eq!(evidence.deadline_ms, fixture.card().expires_at);

    for (field, value) in [
        ("answeredSurface", json!(null)),
        ("answeredDevice", json!(null)),
        ("answeredChoiceId", json!("approve")),
        ("elicitationId", json!("some-other-id")),
        ("round", json!(1)),
        ("kind", json!("consent")),
        ("state", json!("pending")),
        ("result", json!({})),
    ] {
        let mut reply = good.clone();
        reply["result"]["elicitation"][field] = value;
        assert_eq!(verify(&reply.to_string()), Fold::Unknown, "{field}");
    }
    for member in ["record_b64url", "payload_b64url"] {
        let mut reply = good.clone();
        reply["result"]["elicitation"]["grant"][member] = json!("YQ");
        assert_eq!(verify(&reply.to_string()), Fold::Unknown, "{member}");
        reply["result"]["elicitation"]["grant"]
            .as_object_mut()
            .unwrap()
            .remove(member);
        assert_eq!(
            verify(&reply.to_string()),
            Fold::Unknown,
            "missing {member}"
        );
    }
    let mut unreadable = good.clone();
    unreadable["result"]["elicitation"]["grant"]["card"] = json!({});
    assert_eq!(
        verify(&unreadable.to_string()),
        Fold::Settled(AnswerOutcome::Accepted)
    );

    let mut repeat = good.clone();
    repeat["result"]["alreadyAnswered"] = json!(true);
    assert_eq!(verify(&repeat.to_string()), Fold::Unknown);
    for choice in [json!(""), json!("unknown"), json!(true), json!("decline")] {
        let mut reply = good.clone();
        reply["result"]["ok"] = json!(false);
        reply["result"]["code"] = json!("conflict");
        reply["result"]["elicitation"]["answeredChoiceId"] = choice;
        assert_eq!(verify(&reply.to_string()), Fold::Unknown);
    }
    let mut conflict = good.clone();
    conflict["result"]["ok"] = json!(false);
    conflict["result"]["code"] = json!("conflict");
    conflict["result"]["alreadyAnswered"] = json!(true);
    conflict["result"]["elicitation"]["answeredChoiceId"] = json!("approve");
    assert_eq!(
        verify(&conflict.to_string()),
        Fold::Settled(AnswerOutcome::Refused)
    );
    conflict["result"]["elicitation"]["answeredDevice"] = json!("another device");
    assert_eq!(
        verify(&conflict.to_string()),
        Fold::Unknown,
        "the two attribution fields contradict each other"
    );
    let good = good.to_string();
    for (original, replacements) in [
        (
            "\"alreadyAnswered\":false",
            [
                "\"alreadyAnswered\":true,\"alreadyAnswered\":false",
                "\"alreadyAnswered\":false,\"alreadyAnswered\":true",
            ],
        ),
        (
            "\"answeredSurface\":\"operator_app\"",
            [
                "\"answeredSurface\":null,\"answeredSurface\":\"operator_app\"",
                "\"answeredSurface\":\"operator_app\",\"answeredSurface\":null",
            ],
        ),
        (
            "\"elicitation\":{",
            [
                "\"elicitation\":null,\"elicitation\":{",
                "\"elicitation\":{},\"elicitation\":{",
            ],
        ),
    ] {
        for replacement in replacements {
            let changed = good.replacen(original, replacement, 1);
            assert!(
                good != changed,
                "did not find duplicate insertion site {original}"
            );
            assert_eq!(verify(&changed), Fold::Unknown);
        }
    }
    let result = good.strip_prefix('{').unwrap().strip_suffix('}').unwrap();
    assert_eq!(
        verify(&format!("{{\"result\":{{}},{result}}}")),
        Fold::Unknown
    );
    assert_eq!(
        verify(&format!("{{{result},\"result\":{{}}}}")),
        Fold::Unknown
    );
    assert_eq!(
        verify(&format!(
            "{{{result},\"error\":{{\"code\":\"elicitation_invalid_answer\",\"message\":\"No\"}}}}"
        )),
        Fold::Unknown
    );
}

#[test]
fn only_unambiguous_standalone_named_refusals_release() {
    let verify = |body: &str| {
        fold(
            Ok(body.as_bytes().to_vec()),
            "test-id",
            &CarrierEvidence::default(),
            (Decision::Decline, "approve"),
            Attribution::Here,
        )
        .fold
    };
    for code in [
        "elicitation_invalid_answer",
        "elicitation_grant_card_required",
    ] {
        let body = json!({"error": {"code": code, "message": "Not filed"}});
        assert_eq!(verify(&body.to_string()), Fold::Refused);
        let error = serde_json::from_value(body["error"].clone()).unwrap();
        assert_eq!(
            fold(
                Err(CallError::Module(error)),
                "test-id",
                &CarrierEvidence::default(),
                (Decision::Decline, "approve"),
                Attribution::Here
            )
            .fold,
            Fold::Refused
        );
    }
    for body in [
        r#"{"error":{"code":"elicitation_not_found","message":"Missing"}}"#,
        r#"{"error":{"code":"conflict","message":"No","detail":{"elicitation":{"elicitationId":"test-id"}}}}"#,
        r#"{"error":{"code":"elicitation_invalid_answer","message":"No","detail":{"elicitation":{}}}}"#,
        r#"{"error":{"code":"elicitation_invalid_answer","message":"No","detail":{"reason":{"a":1,"a":2}}}}"#,
        r#"{"error":{"code":"elicitation_invalid_answer","code":"elicitation_not_found","message":"No"}}"#,
        r#"{"error":{"code":"elicitation_not_found","code":"elicitation_invalid_answer","message":"No"}}"#,
    ] {
        assert_eq!(verify(body), Fold::Unknown);
    }
}
