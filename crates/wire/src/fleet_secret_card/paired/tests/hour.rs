use super::*;
use crate::fleet_secret_card::samples::{HOUR, recording};

fn answer_bytes(params: &Value) -> Vec<u8> {
    let mut params = params.clone();
    assert!(params["signature_b64url"].is_string());
    params["signature_b64url"] = Value::Null;
    crate::wire::request(Op::ConsentAnswer, &params).2
}

#[test]
fn the_recorded_paired_hours_use_the_exact_envelope_and_answer() {
    let _on = allow_for_tests();
    for file in ["main-agent-card.json", "worker-card.json"] {
        let recording = recording(HOUR, file);
        for route in ["paired-desktop", "paired-phone"] {
            let exchange = &recording[route];
            let case = Case::of(&exchange["get"]["reply"]["result"]);
            let facts = Facts {
                duration: Duration::Hour,
                ..case.facts()
            };
            let drawn = review(&case.card, &facts, NOW).unwrap();
            let expected = &exchange["answer"]["params"];
            let envelope = decode(&expected["envelope_b64url"]);
            // Compare with the recorded key fingerprint in the envelope.
            // The handoff below signs with the test pairing's own key.
            let statement = case.card.vault.as_ref().unwrap().as_ref().unwrap();
            let crate::wire::vault_cards::VaultCard::FleetSecretUse(fleet) = statement else {
                panic!("{file} {route}: no fleet statement");
            };
            let item = &fleet.item;
            let original = envelope::Envelope::issue(
                &[(&item.request_id, &item.statement_b64url)],
                facts.duration,
                envelope["device_fingerprint"].as_str().unwrap(),
                NOW,
            )
            .unwrap();
            let (params, _) = allow::answer_params(&drawn, &original, "test signature");
            assert_eq!(
                answer_bytes(&params),
                answer_bytes(expected),
                "{file} {route}"
            );

            let issued = issued(&drawn);
            let signature = sign(&case.signer, issued.bytes_to_sign());
            let signed = issued.verify(Some(&drawn), &signature, NOW).unwrap();
            let (op, params, sent) = signed.handoff(Some(&drawn), &case.live, NOW).unwrap();
            assert_eq!(op, Op::ConsentAnswer);
            assert_eq!(params["clientFeatures"], expected["clientFeatures"]);
            let envelope = decode(&params["envelope_b64url"]);
            assert_eq!(envelope["duration"], "hour");
            assert_eq!(envelope["issued_at_ms"], NOW);
            assert_eq!(envelope["grant_expires_at_ms"], NOW + 3_600_000);

            let refused = &exchange["app_without_the_feature"];
            let declared = refused["params"]["clientFeatures"].as_array().unwrap();
            let mut features = params["clientFeatures"].as_array().unwrap().clone();
            assert_eq!(features.pop().unwrap(), "secret-hour");
            assert_eq!(&features, declared);
            assert_eq!(
                refused["reply"]["error"]["code"],
                "elicitation_invalid_choice"
            );
            let returned = |reply: &Value| sent.returned(&Ok(serde_json::to_vec(reply).unwrap()));
            assert!(matches!(returned(&refused["reply"]), Allowed::Refused(_)));

            let mut reply = exchange["answer"]["reply"].clone();
            let device = case.rules.pairing_identity(F).unwrap();
            let record = &mut reply["result"]["elicitation"];
            record["answeredDevice"] = json!(device.device_fingerprint());
            if let Some(answer) = record.get_mut("secretUseAnswer") {
                set_envelope(
                    answer,
                    params["envelope_b64url"].as_str().unwrap(),
                    &signature,
                );
            }
            assert_eq!(returned(&reply), Allowed::Taken, "{file} {route}");
            if file == "worker-card.json" {
                for span in [3_599_999, 3_600_001] {
                    let mut wrong = envelope.clone();
                    wrong["grant_expires_at_ms"] = json!(NOW + span);
                    let wrong = serde_json::to_vec(&wrong).unwrap();
                    let signature = sign(&case.signer, &wrong);
                    let mut changed = reply.clone();
                    set_envelope(
                        &mut changed["result"]["elicitation"]["secretUseAnswer"],
                        &BASE64.encode(wrong),
                        &signature,
                    );
                    assert_eq!(returned(&changed), Allowed::Unproven, "{route} {span}");
                }
            }
            assert_eq!(
                exchange["requester_get"]["reply"]["result"]["state"],
                "answered"
            );
        }
    }
}

fn set_envelope(answer: &mut Value, encoded: &str, signature: &[u8]) {
    answer["envelope_b64url"] = json!(encoded);
    answer["envelope_sha256"] = json!(hex::encode(Sha256::digest(BASE64.decode(encoded).unwrap())));
    answer["signature_b64url"] = json!(BASE64.encode(signature));
}
