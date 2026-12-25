use super::super::{Authority, CONFIRMING, naming};
use super::*;
use crate::wire::paired_approval::{PairingFacts, registration, signature};
use p256::ecdsa::{
    Signature, SigningKey, VerifyingKey,
    signature::{Signer as _, Verifier as _},
};

/// Has a fingerprint's shape but names no device. The vault's oldest
/// recordings carry it.
const ZEROS: &str = "00000000000000000000000000000000";

fn read(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("owner fixture JSON")
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().expect("field in owner fixture")
}

fn decode(encoded: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(encoded).expect("owner base64url")
}

fn statement(value: &Value) -> Statement {
    Statement {
        request_id: text(value, "request_id").into(),
        statement_b64url: text(value, "statement_b64url").into(),
    }
}

fn encoded_statement(encoded: &str) -> Statement {
    Statement {
        request_id: text(&read(&decode(encoded)), "request_id").into(),
        statement_b64url: encoded.into(),
    }
}

fn fixture_facts(fingerprint: &str) -> RegisteredFacts {
    // The vault vectors supply the device id but not a Callosum reply; their
    // other pairing fields are not inputs to a vault envelope.
    RegisteredFacts {
        pairing: PairingFacts {
            computer: "sample computer".into(),
            device_fingerprint: fingerprint.into(),
            pairing_id: "sample pairing".into(),
        },
        approval_key_fingerprint: "sample approval key".into(),
    }
}

fn recorded_signature(label: &str, bytes: &[u8], key: &VerifyingKey, der: &[u8]) {
    // The owners include high-S ECDSA signatures. Replay their original DER;
    // the desktop's own signatures must pass the stricter low-S verifier.
    let sig = Signature::from_der(der).expect("owner DER signature");
    assert!(
        key.verify(bytes, &sig).is_ok(),
        "{label}: owner signature did not verify"
    );
}

fn secret_sample_key() -> VerifyingKey {
    VerifyingKey::from_sec1_bytes(fixture_bytes!(
        "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/approval-public.sec1.bin"
    ))
    .unwrap()
}

fn synthetic_sign(envelope: &Envelope) -> Vec<u8> {
    let key = SigningKey::from_slice(&[42; 32]).expect("synthetic test key");
    let signature: Signature = key.sign(envelope.bytes());
    let signature = signature.normalize_s().unwrap_or(signature).to_der();
    let public = key.verifying_key().to_encoded_point(false);
    assert!(
        signature::verify_p256(
            public.as_bytes().try_into().unwrap(),
            envelope.bytes(),
            signature.as_bytes()
        ),
        "synthetic signature must self-verify"
    );
    signature.as_bytes().to_vec()
}

fn compare_envelope(label: &str, envelope: &Envelope, sample: &[u8]) {
    assert!(
        envelope.bytes() == sample,
        "{label}: owner envelope bytes differ"
    );
}

fn request_value(case: &Value) -> Value {
    json!({"method": case["method"], "params": case["params"]})
}

fn compare_request(
    label: &str,
    envelope: &Envelope,
    sample: &Value,
    key: &VerifyingKey,
    build: impl Fn(&[u8]) -> Option<Value>,
) {
    let params = &sample["params"];
    compare_envelope(label, envelope, &decode(text(params, "envelope_b64url")));
    let signature = decode(text(params, "signature_b64url"));
    recorded_signature(label, envelope.bytes(), key, &signature);
    assert!(
        build(&signature).as_ref() == Some(sample),
        "{label}: signed request replay differs"
    );

    let der = synthetic_sign(envelope);
    let mut synthetic = build(&der).expect("synthetic signed request");
    assert!(synthetic["params"]["signature_b64url"] == URL_SAFE_NO_PAD.encode(der));
    assert!(synthetic["params"]["signature_b64url"] != params["signature_b64url"]);
    synthetic["params"]["signature_b64url"] = params["signature_b64url"].clone();
    assert!(
        &synthetic == sample,
        "{label}: synthetic request differs outside the signature"
    );
}

fn case<'a>(sample: &'a Value, name: &str) -> &'a Value {
    sample["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .expect("named owner sample")
}

#[test]
fn paired_app_secret_and_access_signed_requests_match_the_owner() {
    let sample = read(fixture_bytes!("claustrum-vault-app-approval-v1/cases.json"));
    let key = VerifyingKey::from_sec1_bytes(
        &hex::decode(text(
            &case(&sample, "register_app_keys")["params"],
            "approval_pub",
        ))
        .unwrap(),
    )
    .unwrap();
    let facts = fixture_facts("11223344556677889900112233445566");
    let at = sample["at_ms"].as_i64().unwrap();
    let secret = encoded_statement(text(&sample["statement_b64url"], "secret"));
    let access = encoded_statement(text(&sample["statement_b64url"], "access"));
    for (name, form) in [
        (
            "app_secret_approval",
            Form::SecretUse {
                statements: &[secret],
                duration: Duration::Permanent,
            },
        ),
        ("app_access_approval", Form::Access(&access)),
    ] {
        let envelope = prepare(form, &facts, at).unwrap();
        compare_request(
            name,
            &envelope,
            &request_value(case(&sample, name)),
            &key,
            |sig| envelope.request(sig),
        );
    }
}

/// v1.1's four signed paired requests: the one-hour secret grant is built
/// byte for byte, envelope and request; the flow install's two secrets, the
/// manifest binding and the broker action are built to the same envelope
/// bytes, which the owner's signature verifies. Which cards may sign them
/// is not decided here: only an access card does today.
#[test]
fn paired_hour_flow_manifest_and_broker_requests_match_the_owner() {
    let sample = read(fixture_bytes!("claustrum-vault-app-approval-v1/cases.json"));
    let key = VerifyingKey::from_sec1_bytes(
        &hex::decode(text(
            &case(&sample, "register_app_keys")["params"],
            "approval_pub",
        ))
        .unwrap(),
    )
    .unwrap();
    let facts = fixture_facts("11223344556677889900112233445566");
    let statement = |name: &str| {
        let encoded = text(&sample["statement_b64url"], name);
        let fields = read(&decode(encoded));
        // A manifest binding names its request as a proposal.
        let id = fields["request_id"]
            .as_str()
            .or(fields["proposal_id"].as_str())
            .expect("the statement's id");
        Statement {
            request_id: id.into(),
            statement_b64url: encoded.into(),
        }
    };
    let at = |name: &str| case(&sample, name)["at_ms"].as_i64().unwrap();
    let hour = [statement("secret_hour")];
    let flow = [statement("flow_api_key"), statement("flow_site_login")];
    let name = "app_secret_hour_approval";
    let envelope = prepare(
        Form::SecretUse {
            statements: &hour,
            duration: Duration::Hour,
        },
        &facts,
        at(name),
    )
    .unwrap();
    compare_request(
        name,
        &envelope,
        &request_value(case(&sample, name)),
        &key,
        |sig| envelope.request(sig),
    );
    let manifest = statement("manifest");
    let broker = statement("broker_action");
    for (name, form) in [
        (
            "app_flow_secret_approval",
            Form::SecretUse {
                statements: &flow,
                duration: Duration::Version,
            },
        ),
        ("app_manifest_approval", Form::Manifest(&manifest)),
        ("app_broker_action_approval", Form::BrokerAction(&broker)),
    ] {
        let envelope = prepare(form, &facts, at(name)).unwrap();
        let params = &case(&sample, name)["params"];
        compare_envelope(name, &envelope, &decode(text(params, "envelope_b64url")));
        recorded_signature(
            name,
            envelope.bytes(),
            &key,
            &decode(text(params, "signature_b64url")),
        );
    }
}

#[test]
fn paired_access_grant_and_enrollment_signed_requests_match_the_owner() {
    let sample = read(fixture_bytes!(
        "claustrum-vault-access-approval-v1/cases.json"
    ));
    let key = VerifyingKey::from_sec1_bytes(
        &hex::decode(text(&sample, "phone_approval_pub_sec1_hex")).unwrap(),
    )
    .unwrap();
    let facts = fixture_facts(text(&sample, "phone_fingerprint"));
    for (name, request) in [
        ("grant_with_computer", Some("approve_phone_allow")),
        ("enroll_zero_grants", Some("approve_enroll_zero_grants")),
        ("enroll_four_grants", Some("approve_enroll_four_grants")),
        ("grant_unusual_strings", None),
        ("grant_without_computer", None),
    ] {
        let vector = sample["statements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|vector| vector["name"] == name)
            .expect("named owner statement");
        let statement = encoded_statement(text(vector, "statement_b64url"));
        let at = sample["now_ms"].as_i64().unwrap();
        if let Some(request) = request {
            let envelope = prepare(Form::Access(&statement), &facts, at).unwrap();
            let expected = decode(text(vector, "envelope_b64url"));
            compare_envelope(name, &envelope, &expected);
            assert!(envelope.bytes() == text(vector, "envelope_utf8").as_bytes());
            recorded_signature(
                name,
                envelope.bytes(),
                &key,
                &decode(text(vector, "signature_der_b64url")),
            );
            compare_request(
                name,
                &envelope,
                &request_value(case(&sample, request)),
                &key,
                |sig| envelope.request(sig),
            );
        } else {
            let local = super::super::access_envelope(
                &statement.request_id,
                &statement.statement_b64url,
                at,
                &Authority::Confirm(CONFIRMING.into()),
            )
            .unwrap();
            assert!(
                naming(&local, ZEROS) == text(vector, "envelope_b64url"),
                "{name}: owner unsigned access envelope bytes"
            );
        }
    }
}

#[test]
fn paired_recovery_signed_request_matches_the_owner() {
    let sample = read(fixture_bytes!(
        "claustrum-recovery-passkey-phone-v2/seal.request.json"
    ));
    let recorded = fixture_bytes!("claustrum-recovery-passkey-phone-v2/envelope.json");
    let fields = read(recorded);
    let key = secret_sample_key();
    let card = read(fixture_bytes!(
        "claustrum-recovery-passkey-phone-v2/card.filing.json"
    ));
    let statement = encoded_statement(text(&card["vault_recovery_passkey"], "statement_b64url"));
    let envelope = prepare(
        Form::RecoveryPasskey {
            statement: &statement,
            payload_sha256: text(&fields, "payload_sha256"),
        },
        &fixture_facts(text(&fields, "device_fingerprint")),
        fields["issued_at_ms"].as_i64().unwrap(),
    )
    .unwrap();
    compare_envelope("recovery", &envelope, recorded);
    let params = &sample["params"];
    let transport = PasskeyTransport {
        credential_id_b64url: text(params, "credential_id_b64url"),
        kem_ciphertext_b64url: text(params, "kem_ciphertext_b64url"),
        sealed_prf_b64url: text(params, "sealed_prf_b64url"),
    };
    compare_request("recovery", &envelope, &sample, &key, |sig| {
        envelope.passkey_request(sig, &transport)
    });
}

fn named_use(
    label: &str,
    vector: &Value,
    statements: &[Statement],
    form: impl FnOnce(&[Statement]) -> Form<'_>,
    owner_key: &VerifyingKey,
) {
    let sample = decode(text(vector, "envelope_b64url"));
    let fields = read(&sample);
    let envelope = prepare(
        form(statements),
        &fixture_facts("11111111111111111111111111111111"),
        fields["issued_at_ms"].as_i64().unwrap(),
    )
    .unwrap();
    compare_envelope(label, &envelope, &sample);
    assert!(hex::encode(envelope.sha256()) == text(vector, "envelope_sha256"));
    recorded_signature(
        label,
        envelope.bytes(),
        owner_key,
        &decode(text(vector, "signature_b64url")),
    );
    // Synthetic signing stops at envelope verification; no request is sampled.
    synthetic_sign(&envelope);
}

#[test]
fn paired_secret_use_delete_and_flow_signed_envelopes_match_the_owner() {
    let secret = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/secret-approval-v1.json"
    ));
    let flow = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/secret-flow-approval-v1.json"
    ));
    let owner = secret_sample_key();
    for (sample, names) in [
        (&secret, &["approval", "delete", "batch-omitted"][..]),
        (&flow, &["flow-version", "mixed-version", "mixed-hour"][..]),
    ] {
        for &name in names {
            let vector = sample["vectors"]
                .as_array()
                .unwrap()
                .iter()
                .find(|vector| vector["case"] == name)
                .expect("named secret vector");
            let mut statements: Vec<_> = vector["statements"]
                .as_array()
                .unwrap()
                .iter()
                .map(statement)
                .collect();
            if name == "batch-omitted" {
                statements.truncate(1);
            }
            named_use(
                name,
                vector,
                &statements,
                |statements| match name {
                    "delete" => Form::SecretDelete(statements),
                    "flow-version" | "mixed-version" => Form::SecretUse {
                        statements,
                        duration: Duration::Version,
                    },
                    _ => Form::SecretUse {
                        statements,
                        duration: Duration::Hour,
                    },
                },
                &owner,
            );
        }
    }
}

#[test]
fn paired_secret_resend_signed_envelopes_match_the_owner() {
    let sample = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/secret-approval-resend-v1.json"
    ));
    let owner = secret_sample_key();
    let statements = [statement(&sample["statement"])];
    for name in ["first_send", "new_envelope_for_consumed_request"] {
        named_use(
            name,
            &sample[name],
            &statements,
            |statements| Form::SecretUse {
                statements,
                duration: Duration::Hour,
            },
            &owner,
        );
    }
}

#[test]
fn malformed_secret_envelopes_are_canonical_and_signed_but_not_builder_forms() {
    let owner = secret_sample_key();
    for (sample, name) in [
        (
            read(fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-approval-v1.json"
            )),
            "batch-unknown",
        ),
        (
            read(fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-flow-approval-v1.json"
            )),
            "item-duration",
        ),
    ] {
        let vector = sample["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|vector| vector["case"] == name)
            .expect("named owner refusal vector");
        let recorded = decode(text(vector, "envelope_b64url"));
        let canonical = canonical::encode(&read(&recorded)).unwrap();
        assert!(
            canonical.as_bytes() == recorded,
            "{name}: exact refusal bytes"
        );
        recorded_signature(
            name,
            canonical.as_bytes(),
            &owner,
            &decode(text(vector, "signature_b64url")),
        );
    }
}

#[test]
fn paired_basic_sign_in_signed_envelopes_match_the_owner() {
    let public = secret_sample_key();
    for (input, recorded, signature) in [
        (
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/named.approval-required.json"
            )[..],
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/named.envelope.json"
            )[..],
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/named.signature.der"
            )[..],
        ),
        (
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/nameless.approval-required.json"
            )[..],
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/nameless.envelope.json"
            )[..],
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/nameless.signature.der"
            )[..],
        ),
    ] {
        let statements = [statement(&read(input))];
        let envelope = prepare(
            Form::SecretUse {
                statements: &statements,
                duration: Duration::Hour,
            },
            &fixture_facts("11111111111111111111111111111111"),
            1_700_000_000_000,
        )
        .unwrap();
        compare_envelope("Basic sign-in", &envelope, recorded);
        recorded_signature("Basic sign-in", envelope.bytes(), &public, signature);
        synthetic_sign(&envelope);
    }
}

#[test]
fn paired_local_use_signed_envelopes_match_the_owner() {
    for sample in [
        read(fixture_bytes!(
            "claustrum-secret-envelopes-v1/secret-local-use-vectors-v1/vectors.json"
        )),
        read(fixture_bytes!(
            "claustrum-secret-envelopes-v1/secret-local-use-vectors-v1.2/vectors.json"
        )),
    ] {
        let public =
            VerifyingKey::from_sec1_bytes(&decode(text(&sample, "approval_public_sec1_b64url")))
                .unwrap();
        for (name, duration) in [
            ("sudo_password-local", Duration::Once),
            ("sudo_password-forwarded", Duration::Once),
            ("ssh_sign-local", Duration::Hour),
            ("ssh_sign-forwarded", Duration::Session),
        ] {
            let row = sample["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["case"] == name)
                .expect("named local-use vector");
            let approval = &row["approval"];
            let statements = [encoded_statement(text(&row["statement"], "b64url"))];
            let envelope = prepare(
                Form::SecretUse {
                    statements: &statements,
                    duration,
                },
                &fixture_facts("11111111111111111111111111111111"),
                1_700_000_000_000,
            )
            .unwrap();
            compare_envelope(
                name,
                &envelope,
                &decode(text(&approval["envelope"], "b64url")),
            );
            recorded_signature(
                name,
                envelope.bytes(),
                &public,
                &decode(text(approval, "signature_der_b64url")),
            );
            synthetic_sign(&envelope);
        }
    }
}

#[test]
fn vault_unsigned_flow_sample_proves_an_envelope_but_not_its_batch_request() {
    let sample = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/desktop-dev-approval-vectors-v2/flow.json"
    ));
    let statements = [statement(&sample["statement"])];
    let local = super::super::use_envelope(
        &statements,
        Duration::Version,
        sample["now_ms"].as_i64().unwrap(),
        &Authority::Confirm(CONFIRMING.into()),
    )
    .unwrap();
    assert!(
        naming(&local, ZEROS) == text(&sample["request"]["params"], "envelope_b64url"),
        "owner unsigned flow envelope bytes"
    );
}

#[test]
fn vault_manifest_and_broker_action_match_envelope_only_samples() {
    let manifest = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/desktop-dev-approval-vectors-v2/manifest.json"
    ));
    let fields = &manifest["envelope"];
    // The sample names 32 zeros, which the paired builder refuses, so this
    // computer's own builder must produce its other bytes.
    let local = super::super::binding_envelope(
        text(fields, "proposal_id"),
        text(&manifest, "statement_b64url"),
        manifest["now_ms"].as_i64().unwrap(),
        &Authority::Confirm(CONFIRMING.into()),
    )
    .unwrap();
    assert!(
        naming(&local, ZEROS) == text(&manifest["request"]["params"], "envelope_b64url"),
        "owner manifest envelope bytes"
    );

    let broker = read(fixture_bytes!("claustrum-broker-action-v1/cases.json"));
    let allow = &broker["cases"]["allow"];
    let card = &allow["reply"]["result"]["elicitation"];
    let statement = statement(&card["brokerAction"]);
    let paired = prepare(
        Form::BrokerAction(&statement),
        &fixture_facts(text(card, "answeredDevice")),
        card["answeredAtMs"].as_i64().unwrap(),
    )
    .unwrap();
    compare_envelope(
        "broker action",
        &paired,
        &decode(text(&allow["params"], "envelope_b64url")),
    );
}

#[test]
fn paired_envelope_only_names_the_registered_device() {
    let sample = read(fixture_bytes!("callosum-desktop-approver-v1.1/cases.json"));
    let reply = sample["local_replies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|reply| reply["state"] == "registered")
        .expect("owner confirmation reply");
    let registration::ConfirmReply::Registered(mut facts) =
        registration::decode_confirm(&serde_json::to_vec(reply).unwrap()).unwrap()
    else {
        panic!("the sample must register a device");
    };
    let statement = Statement {
        request_id: "synthetic-request".into(),
        statement_b64url: "e30".into(),
    };
    let envelope = prepare(Form::Access(&statement), &facts, 0).unwrap();
    let fields = read(envelope.bytes());
    let expected = text(reply, "device_fingerprint");
    assert!(fields["device_fingerprint"] == expected);
    for other in [
        facts.pairing.computer.as_str(),
        facts.approval_key_fingerprint.as_str(),
        ZEROS,
    ] {
        assert!(fields["device_fingerprint"] != other);
    }

    let mut signer_calls = 0;
    for invalid in [
        "not a fingerprint",
        facts.approval_key_fingerprint.as_str(),
        ZEROS,
    ] {
        facts.pairing.device_fingerprint = invalid.into();
        let attempt = prepare(Form::Access(&statement), &facts, 0).map(|_| signer_calls += 1);
        assert_eq!(attempt, Err(PrepareError::InvalidDeviceFingerprint));
    }
    assert_eq!(signer_calls, 0);
}
