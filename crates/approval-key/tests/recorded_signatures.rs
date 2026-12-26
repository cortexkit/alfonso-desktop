use alfonso_approval_key::{ApprovalPublic, KeyForm};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde_json::Value;

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $name
        ))
    };
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().unwrap()
}

#[test]
fn windows_rsa_spki_verifies_both_recorded_presence_statements() {
    let v20: Value =
        serde_json::from_slice(fixture!("callosum-desktop-approver-v2/cases.json")).unwrap();
    let v26: Value =
        serde_json::from_slice(fixture!("callosum-desktop-approver-v2.6/cases.json")).unwrap();
    let confirm: Value =
        serde_json::from_str(text(&v26["approval_key_confirm"]["rsa"], "request")).unwrap();
    let spki = STANDARD
        .decode(text(&confirm["params"], "approval_key"))
        .unwrap();
    assert_eq!(spki.len(), 294);
    assert_eq!(
        STANDARD.encode(&spki),
        text(&v20["target"]["vouch"], "approval_key")
    );
    let key = ApprovalPublic::from_spki(spki).unwrap();
    assert_eq!(key.form(), KeyForm::Rsa2048);
    assert_eq!(
        hex::encode(key.fingerprint()),
        v20["target"]["result"]["fingerprint"]
    );

    let answer: Value =
        serde_json::from_str(text(&v26["presence_answer"]["rsa"], "request")).unwrap();
    for fields in [&v20["presence"]["verified"]["answer"], &answer["params"]] {
        let statement = text(fields, "statement").as_bytes();
        let signature = STANDARD.decode(text(fields, "signature")).unwrap();
        assert_eq!(signature.len(), 256);
        assert!(
            key.verify(statement, &signature),
            "recorded presence answer must verify"
        );
        let mut changed = statement.to_vec();
        changed.push(b' ');
        assert!(!key.verify(&changed, &signature));
    }
    let wrong = &v20["presence"]["wrong_key"]["answer"];
    let signature = STANDARD.decode(text(wrong, "signature")).unwrap();
    assert!(!key.verify(text(wrong, "statement").as_bytes(), &signature));
}

#[test]
fn vault_rsa_spki_verifies_only_the_rsa_signatures_on_the_recorded_envelopes() {
    let pin: Value =
        serde_json::from_slice(fixture!("claustrum-vault-app-approval-v2/cases.json")).unwrap();
    let spki = fixture!("claustrum-vault-app-approval-v2/public.spki");
    let key = ApprovalPublic::from_spki(spki.to_vec()).unwrap();
    let facts = &pin["callosum_paired_devices_read_fixtures"]["matching"]["devices"][0];
    assert_eq!(
        hex::encode(key.fingerprint()),
        facts["approval_key_fingerprint"]
    );
    for (name, works) in [
        ("p256_signature_against_rsa_key", false),
        ("rsa_app_secret_approval", true),
        ("rsa_app_access_approval", true),
    ] {
        let row = pin["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap();
        let params = &row["params"];
        let envelope = URL_SAFE_NO_PAD
            .decode(text(params, "envelope_b64url"))
            .unwrap();
        let signature = URL_SAFE_NO_PAD
            .decode(text(params, "signature_b64url"))
            .unwrap();
        assert_eq!(key.verify(&envelope, &signature), works, "{name}");
    }
}
