use super::*;
use crate::fleet_secret_card::samples::{DAY, day_record, recording};

#[test]
fn the_recorded_day_card_can_be_answered_late_but_never_at_its_end() {
    let _on = allow_for_tests();
    let samples = recording(DAY, "cases.json");
    let cases = samples["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    for sample in cases {
        let name = &sample["case"];
        let record = day_record(sample);
        let filed = sample["filing"]["at_ms"].as_i64().unwrap();
        let end = sample["statement"]["request_expires_at_ms"]
            .as_i64()
            .unwrap();
        let answer = &sample["answer"];
        let yes = answer["at_ms"].as_i64().unwrap();
        let permission_end = sample["permission_expires_at_ms"].as_i64().unwrap();
        let duration = Duration::parse(answer["envelope"]["duration"].as_str().unwrap()).unwrap();
        let case = Case::on(&record, "0000000000000000000000000000000a", 31, filed);
        let facts = Facts {
            duration,
            ..case.facts()
        };
        assert_eq!(end - filed, 86_400_000, "{name}");
        assert_eq!(case.card.expires_at, Some(end), "{name}");
        assert_eq!(
            sample["first_use"]["reply"], sample["repeat"]["reply"],
            "{name}"
        );
        assert_eq!(sample["repeat"]["reply"]["expires_at_ms"], end);
        assert_eq!(sample["last_use"]["at_ms"], permission_end - 1);
        let drawn = review(&case.card, &facts, filed).unwrap();
        let last = review(&case.card, &facts, end - 1).unwrap();
        assert!(matches!(
            review(&case.card, &facts, end),
            Err(Refusal::Deadline)
        ));

        let item = &record["secretUse"]["items"][0];
        let original = envelope::Envelope::issue(
            &[(
                item["request_id"].as_str().unwrap(),
                item["statement_b64url"].as_str().unwrap(),
            )],
            duration,
            answer["envelope"]["device_fingerprint"].as_str().unwrap(),
            yes,
        )
        .unwrap();
        assert_eq!(
            BASE64.encode(original.bytes()),
            answer["envelope_b64url"],
            "{name}"
        );

        let activate = |at| drawn.clone().activate(Some(&last), true, at, |_| true);
        let issue = activate(yes).unwrap();
        let signature = sign(&case.signer, issue.bytes_to_sign());
        let signed = issue.verify(Some(&last), &signature, yes).unwrap();
        let (op, params, _) = signed.handoff(Some(&last), &case.live, yes).unwrap();
        assert_eq!(op, Op::ConsentAnswer);
        let sent = decode(&params["envelope_b64url"]);
        assert_eq!(sent["issued_at_ms"], yes);
        assert_eq!(sent["grant_expires_at_ms"], permission_end);

        let issue = activate(end - 1).unwrap();
        let signature = sign(&case.signer, issue.bytes_to_sign());
        assert!(matches!(
            issue.verify(Some(&last), &signature, end),
            Err(ActivationError::Review(Refusal::Deadline))
        ));
        let issue = activate(end - 1).unwrap();
        let signed = issue.verify(Some(&last), &signature, end - 1).unwrap();
        assert!(matches!(
            signed.handoff(Some(&last), &case.live, end),
            Err(ActivationError::Review(Refusal::Deadline))
        ));
        assert!(matches!(
            activate(end),
            Err(ActivationError::Review(Refusal::Deadline))
        ));
    }
}
