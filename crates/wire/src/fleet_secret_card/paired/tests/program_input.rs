use super::*;

#[test]
fn program_input_paired_allow_keeps_the_recorded_envelope_and_feature() {
    let _on = allow_for_tests();
    let routes = parse(fixture!("secret-program-input-v1/routes.json"));
    for route in ["paired-desktop", "paired-phone"] {
        let recording = &routes[route];
        let case = Case::of(&recording["get"]["reply"]["result"]);
        let facts = Facts {
            duration: Duration::Once,
            ..case.facts()
        };
        let review = review(&case.card, &facts, NOW).unwrap();
        let expected = &recording["answer"]["params"];
        let recorded = decode(&expected["envelope_b64url"]);
        let item = &recording["get"]["reply"]["result"]["secretUse"]["items"][0];
        let envelope = envelope::Envelope::issue(
            &[(
                item["request_id"].as_str().unwrap(),
                item["statement_b64url"].as_str().unwrap(),
            )],
            Duration::Once,
            recorded["device_fingerprint"].as_str().unwrap(),
            NOW,
        )
        .unwrap();
        let (params, _) = allow::answer_params(
            &review,
            &envelope,
            expected["signature_b64url"].as_str().unwrap(),
        );
        assert_eq!(&params, expected, "{route}");
        assert_eq!(recorded["grant_expires_at_ms"], END);
        assert_eq!(
            recording["requesterGet"]["reply"]["result"]["state"],
            "answered"
        );
    }
}
