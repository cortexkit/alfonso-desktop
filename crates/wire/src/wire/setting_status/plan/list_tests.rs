use super::*;
use crate::approval_registration::ApprovalKey;
use crate::signable::sorted_signing_list;
use crate::wire::paired_approval::registration::ApprovalPublicKey;
use crate::wire::setting_status::{PublishCause, PublishDisposition, decode_publish_reply};
use subc_client_rs::CallError;

fn b64(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

#[test]
fn fleet_setting_list_recordings_match_signing_bytes_and_independent_publications() {
    let vectors: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/fleet-setting-list-v1/cases.json"
    )))
    .unwrap();
    let cases = vectors["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 10);
    for (device, sample) in vectors["signing"].as_object().unwrap() {
        let public = b64(&sample["public_key_b64url"]);
        let key = ApprovalKey::from_public(match device.as_str() {
            "phone" => ApprovalPublicKey::P256(public.as_slice().try_into().unwrap()),
            "windows_desktop" => ApprovalPublicKey::Rsa(&public),
            _ => panic!("unrecognized key: {device}"),
        })
        .unwrap();
        let fingerprint = hex::encode(key.fingerprint());
        let signer = Signer::Device {
            fingerprint: fingerprint.clone(),
        };
        let rows = sample["digests"].as_array().unwrap();
        let digests = rows
            .iter()
            .rev()
            .map(|row| {
                let name = format!("{device}/{}", row["of"].as_str().unwrap());
                let case = cases.iter().find(|case| case["name"] == name).unwrap();
                let digest = sha256(&b64(&case["request"]["params"]["record_b64url"]));
                assert_eq!(row["digest"], digest, "{name}");
                digest
            })
            .collect();
        let (digests, text) = sorted_signing_list(digests, &signer).unwrap();
        assert_eq!(text, b64(&sample["text_b64url"]), "{device}");
        let signature = b64(&sample["signature_b64url"]);
        assert!(key.verify(&text, &signature), "{device}");
        for case in cases.iter().filter(|case| {
            case["name"]
                .as_str()
                .unwrap()
                .split_once('/')
                .is_some_and(|(prefix, _)| prefix == device)
        }) {
            let params = &case["request"]["params"];
            let bytes = b64(&params["record_b64url"]);
            let record = Record::decode(&bytes).unwrap();
            let plan = ValidatedPlan::unsigned(
                ConfigFleetPlan::new(
                    serde_json::to_value(&record).unwrap(),
                    params["record_b64url"].as_str().unwrap().into(),
                    params["payload_b64url"].as_str().unwrap().into(),
                    String::new(),
                ),
                &record,
                &bytes,
                &fingerprint,
            )
            .unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(
                    &plan
                        .publication_with_digests(&fingerprint, &signature, Some(&digests))
                        .2
                )
                .unwrap(),
                case["request"],
                "{}",
                case["name"]
            );
            let reply = serde_json::to_vec(&case["reply"]).unwrap();
            let outcome = decode_publish_reply(plan.record_key().id(), Ok(&reply)).disposition();
            if let Some(write) = case.get("write") {
                assert!(matches!(outcome, PublishDisposition::Published));
                // Approvals builds the stored container with the whole list,
                // so a computer can check the record without its siblings.
                let container: Value =
                    serde_json::from_slice(&b64(&write["value_b64url"])).unwrap();
                assert_eq!(container["digests"], params["digests"]);
                assert_eq!(container["signature"], params["signature_b64url"]);
                assert_eq!(container["signer"]["fingerprint"], params["signer"]);
                assert_eq!(container["record"], serde_json::to_value(&record).unwrap());
                assert_eq!(container["payload"], params["payload_b64url"]);
            } else {
                assert!(matches!(
                    outcome,
                    PublishDisposition::NotApprovable {
                        cause: PublishCause::Stale
                    }
                ));
            }
        }
    }
    for case in cases
        .iter()
        .filter(|case| case["reply"].get("error").is_some())
    {
        let params = &case["request"]["params"];
        let record_bytes = b64(&params["record_b64url"]);
        let Record::Setting(record) = Record::decode(&record_bytes).unwrap() else {
            panic!("a setting")
        };
        let digests: Vec<String> = serde_json::from_value(params["digests"].clone()).unwrap();
        match case["name"].as_str().unwrap() {
            "own_digest_missing" => assert!(!digests.contains(&sha256(&record_bytes))),
            "not_ascending" | "repeated_digest" => {
                assert!(digests.windows(2).any(|pair| pair[0] >= pair[1]))
            }
            "one_digest" => assert_eq!(digests.len(), 1),
            name => panic!("unrecognized refusal: {name}"),
        }
        let error =
            CallError::Module(serde_json::from_value(case["reply"]["error"].clone()).unwrap());
        assert!(matches!(
            decode_publish_reply(&record.id, Err(&error)).disposition(),
            PublishDisposition::NotApprovable {
                cause: PublishCause::InvalidRequest
            }
        ));
    }
}
