use super::*;
use crate::wire::paired_approval::PairingFacts;

fn record(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn paired_statements_match_both_registered_desktops() {
    let proof = record("config-consent-v7.0/statements.json");
    for form in ["p256", "rsa2048"] {
        let name = format!("desktop_{form}");
        let case = proof["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap();
        assert_eq!(case["verdict"], "accepted");
        let device = &case["answering_device"];
        let registration = key(&device["registered_key"]);
        let pairing = PairingFacts {
            computer: proof["computer"].as_str().unwrap().into(),
            pairing_id: device["pairing_id"].as_str().unwrap().into(),
            device_fingerprint: device["device_fingerprint"].as_str().unwrap().into(),
        };
        let response = |which: &str| record(&format!("config-plan-v5/desktop-{form}-{which}.json"));
        let listed = read(&response("list-reply")["result"]["records"][0]);
        assert!(listed == read(&response("get-reply")["result"]));
        assert!(listed == read(&response("watch-item")["card"]));
        let statement = paired::statement(&listed, &pairing, NOW).unwrap();
        assert_eq!(statement.as_bytes(), bytes(&case["statement_b64url"]));
        let recorded = response("answer-request");
        assert_eq!(recorded["params"]["statement"], case["statement_b64url"]);
        assert_eq!(
            recorded["params"]["signature_b64url"],
            case["signature_b64url"]
        );
        // The system key store normalizes the S component of a P-256
        // signature to its lower value. Only the later recording does so.
        let signature = if form == "p256" {
            let low = record("config-consent-v7.1/statements.json");
            let low = &low["cases"][0];
            assert_eq!(low["name"], "desktop_p256_low_s");
            assert_eq!(low["answering_device"], *device);
            assert_eq!(low["statement_b64url"], case["statement_b64url"]);
            assert!(!registration.verify(statement.as_bytes(), &bytes(&case["signature_b64url"])));
            bytes(&low["signature_b64url"])
        } else {
            bytes(&case["signature_b64url"])
        };
        assert!(
            registration.verify(statement.as_bytes(), &signature),
            "{form}"
        );
        let signature = URL_SAFE_NO_PAD.encode(signature);
        let answer = AnswerRequest::signed_settings(
            &listed,
            &URL_SAFE_NO_PAD.encode(statement),
            &signature,
            Arc::new(()),
        );
        let mut expected = recorded["params"].clone();
        expected["signature_b64url"] = signature.into();
        // The recorded answer predates the `config-plan-files` feature and
        // the `expectedRound` parameter. Both are required on today's answer.
        expected["clientFeatures"] = json!(["config-plan", "config-plan-files"]);
        expected["expectedRound"] = json!(0);
        assert_eq!(params(&answer), expected);
    }
}
