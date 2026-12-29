//! Offline compatibility check for a permission issued at the press.
//! The old form has an end time in the record. The new form can't be signed
//! by signing that old record, even if the labels are the same.

use super::*;
use crate::approval_registration::ApprovalKey;
use crate::signable::SignedRecord;
use crate::wire::paired_approval::registration::ApprovalPublicKey;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};

fn served(case: &Value) -> &Value {
    &case["get"]["reply"]["result"]
}

/// Build the record without sending it or requiring an approval key.
fn issue(outer: &Value, at: i64) -> Option<(String, SignedRecord)> {
    let id = outer["grant"]["hour"]["grant_id"].as_str()?;
    let review = GrantReview::decode(outer).ok()?;
    let picked = review.choices()?.record(id)?.signable();
    let issued = picked.issue_hour(at, "00".repeat(32))?.hour?;
    Some((id.into(), issued.record))
}

#[test]
fn the_signed_hour_and_retry_match_the_recorded_answers_on_both_routes() {
    for data in [
        fixture!("grant-hour-v1/key-card.json"),
        fixture!("grant-hour-v1/login-card-in-its-last-hour.json"),
    ] {
        let suite: Value = serde_json::from_str(data).unwrap();
        // The paired device matches the saved-login vectors, not the older
        // permission choices where each desktop had a key of its own.
        for (route, example_key) in [("local-desktop", 8), ("paired-desktop", 7)] {
            let case = &suite[route];
            let outer = served(case);
            let at = outer["servedAtMs"].as_i64().unwrap();
            let (id, issued) = issue(outer, at).unwrap();
            let built = RecordBytes::of(&case["built"]);
            assert_eq!(issued.bytes(), built.record.unwrap());
            assert_eq!(issued.payload(), built.payload.unwrap());
            // These fixed test keys let us compare the signature byte for byte.
            let signer = SigningKey::from_slice(&[example_key; 32]).unwrap();
            let public = signer.verifying_key().to_encoded_point(false);
            let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
                public.as_bytes().try_into().unwrap(),
            ))
            .unwrap();
            let review = GrantReview::decode(outer).unwrap();
            let choices = review.choices().unwrap();
            let duration = &choices.asks().records[0];
            assert_eq!(duration.grant_id, id);
            assert_eq!(duration.duration, Hour);
            assert!(!duration.workers);
            assert_eq!(duration.computers.len(), 1);
            let picked = choices.record(&id).unwrap().signable();
            assert!(
                picked.unsigned(&key, at).is_none(),
                "never sign the lasting source"
            );
            let unsigned = picked
                .issue_hour(at, hex::encode(key.fingerprint()))
                .unwrap();
            let signed = unsigned.hour.as_ref().unwrap();
            assert_eq!(signed.record, issued);
            assert_eq!(signed.at, at);
            assert!(picked.vault_call(&unsigned).is_some());
            let signature: Signature = signer.sign(&unsigned.text);
            let der = signature.normalize_s().unwrap_or(signature).to_der();
            assert!(key.verify(&unsigned.text, der.as_bytes()));
            let features = crate::wire::consent::issued_hour_features(
                crate::wire::consent::grants_sign_in(&outer["grant"]),
            );
            let answer = json!({"elicitationId":outer["elicitationId"],"choiceId":format!("grant:{id}"),"clientFeatures":features,"issuedAtMs":at,"grantSignatures":[{"grant_id":id,"signer":unsigned.fingerprint,"signature_b64url":URL_SAFE_NO_PAD.encode(der.as_bytes())}]});
            assert_eq!(answer, case["answer"]["params"]);
            assert_eq!(answer, case["the_same_again"]["params"]);
            assert_ne!(answer, case["another_time"]["params"]);
            assert!(issue(outer, outer["createdAtMs"].as_i64().unwrap() - 1).is_none());
            assert!(issue(outer, outer["expiresAtMs"].as_i64().unwrap()).is_none());
        }
    }
}

#[test]
fn the_hour_must_belong_to_a_single_non_worker_choice_on_this_card() {
    let suite: Value = serde_json::from_str(fixture!("grant-hour-v1/key-card.json")).unwrap();
    let original = served(&suite["local-desktop"]);
    let at = original["servedAtMs"].as_i64().unwrap();
    assert!(issue(original, at).is_some());
    for (field, wrong) in [
        (
            "/grant/hour/from",
            json!("42424242424242424242424242424242"),
        ),
        (
            "/grant/hour/grant_id",
            original["grant"]["hour"]["from"].clone(),
        ),
        ("/options/2/duration", json!("lasting")),
        ("/options/2/workers", json!(true)),
        ("/options/2/grant_id", json!("other")),
        ("/options/2/effect", json!("decline")),
    ] {
        let mut changed = original.clone();
        *changed.pointer_mut(field).unwrap() = wrong;
        assert!(issue(&changed, at).is_none(), "{field}");
    }
    let mut workers = original.clone();
    workers["grant"]["hour"]["from"] = original["options"][4]["grant_id"].clone();
    assert_eq!(original["options"][4]["workers"], true);
    assert!(issue(&workers, at).is_none());
}
