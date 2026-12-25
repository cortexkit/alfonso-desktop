//! Compare the daemon's plan with the recorded requests to publish a setting,
//! retry it and refuse a stale plan. Verification uses the example public key.

use alfonso_approval_key::ApprovalPublic;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier as _};
use p256::pkcs8::DecodePublicKey;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[test]
fn the_daemon_plan_and_approval_examples_use_the_same_bytes() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../fixtures/fleet-setting-publish-v1.3/cases.json"
    ))
    .unwrap();
    let settings: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/fleet-plan.json"
    ))
    .unwrap();
    let public = URL_SAFE_NO_PAD
        .decode(
            include_str!(
                "../../../fixtures/fleet-setting-publish-v1.3/test-approval-key-spki.b64url"
            )
            .trim(),
        )
        .unwrap();
    let key = VerifyingKey::from_public_key_der(&public).unwrap();
    let verifier =
        ApprovalPublic::from_sec1(key.to_encoded_point(false).as_bytes().try_into().unwrap())
            .unwrap();
    let rows = vectors["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 16);
    let plan = &settings["reply"];
    let bytes = |s: &Value| URL_SAFE_NO_PAD.decode(s.as_str().unwrap()).unwrap();
    let record = bytes(&plan["record_b64url"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&record).unwrap(),
        plan["record"]
    );
    assert_eq!(
        hex::encode(Sha256::digest(bytes(&plan["payload_b64url"]))),
        plan["record"]["value_digest"]
    );
    let fingerprint = hex::encode(verifier.fingerprint());
    // The sample's signing input has only ASCII string fields, in canonical order.
    // Check the independently computed digest as well as the signature.
    let message = serde_json::to_vec(&json!({
        "kind":"fleet-signature/v1", "record_digest":hex::encode(Sha256::digest(&record)),
        "signer":{"fingerprint":fingerprint, "key":"device"}
    }))
    .unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&message)),
        "685dbd8a88cddadd92ef723d62d50b2fadb19d1d411f8698dc67152e33f94187"
    );
    for (n, name) in [
        "daemon-plan-published",
        "daemon-plan-identical-retry",
        "daemon-plan-stale",
    ]
    .into_iter()
    .enumerate()
    {
        let row = &rows[13 + n];
        assert_eq!(row["name"], name);
        assert_eq!(row["request"], rows[13]["request"]);
        assert_eq!(row["request"]["method"], "fleet.setting_publish");
        let p = &row["request"]["params"];
        assert_eq!(p["signer"], fingerprint);
        assert_eq!(p["record_b64url"], plan["record_b64url"]);
        assert_eq!(p["payload_b64url"], plan["payload_b64url"]);
        assert_eq!(row.get("write").is_some(), n == 0);
        assert_eq!(
            row["reply"]["result"],
            if n == 2 {
                json!({"outcome":"stale"})
            } else {
                json!({"outcome":"published","record_id":plan["record"]["id"]})
            }
        );
        let der = bytes(&p["signature_b64url"]);
        let sig = Signature::from_der(&der).unwrap();
        key.verify(&message, &sig).unwrap();
        assert!(sig.normalize_s().is_none(), "{name}: expected low S");
        assert!(
            verifier.verify(&message, &der),
            "{name}: valid P-256 but rejected by Desktop; high S: {}",
            sig.normalize_s().is_some()
        );
    }
}
