use super::super::{Authority, CONFIRMING, access_envelope, delete_envelope, naming, use_envelope};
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
    build: impl Fn(&[u8]) -> Value,
) {
    let params = &sample["params"];
    compare_envelope(label, envelope, &decode(text(params, "envelope_b64url")));
    let signature = decode(text(params, "signature_b64url"));
    recorded_signature(label, envelope.bytes(), key, &signature);
    assert!(
        &build(&signature) == sample,
        "{label}: signed request replay differs"
    );

    let der = synthetic_sign(envelope);
    let mut synthetic = build(&der);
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
fn a_paired_access_request_matches_the_owner() {
    let sample = read(fixture_bytes!("claustrum-vault-app-approval-v1/cases.json"));
    let key = VerifyingKey::from_sec1_bytes(
        &hex::decode(text(
            &case(&sample, "register_app_keys")["params"],
            "approval_pub",
        ))
        .unwrap(),
    )
    .unwrap();
    let access = encoded_statement(text(&sample["statement_b64url"], "access"));
    let envelope = prepare(
        &access,
        &fixture_facts("11223344556677889900112233445566"),
        sample["at_ms"].as_i64().unwrap(),
    )
    .unwrap();
    let name = "app_access_approval";
    compare_request(
        name,
        &envelope,
        &request_value(case(&sample, name)),
        &key,
        |sig| envelope.request(sig),
    );
}

/// The same set's secrets, against the envelopes this computer builds for
/// its own vault. Statements for kinds this app no longer asks for are passed
/// over, since this computer's vault no longer takes them from here.
#[test]
fn this_computers_other_approvals_match_the_owner_but_for_the_device() {
    let sample = read(fixture_bytes!("claustrum-vault-app-approval-v1/cases.json"));
    let statement = |name: &str| {
        let encoded = text(&sample["statement_b64url"], name);
        Statement {
            request_id: text(&read(&decode(encoded)), "request_id").into(),
            statement_b64url: encoded.into(),
        }
    };
    let compare = |name: &str, built: &dyn Fn(i64) -> Result<String, String>| {
        let recorded = text(&case(&sample, name)["params"], "envelope_b64url");
        let fields = read(&decode(recorded));
        let ours = built(fields["issued_at_ms"].as_i64().unwrap()).unwrap();
        assert!(
            naming(&ours, text(&fields, "device_fingerprint")) == recorded,
            "{name}: owner envelope bytes differ"
        );
    };
    let here = Authority::Confirm(CONFIRMING.into());
    for (name, statements, duration) in [
        ("app_secret_approval", &["secret"][..], Duration::Permanent),
        (
            "app_secret_hour_approval",
            &["secret_hour"][..],
            Duration::Hour,
        ),
        (
            "app_flow_secret_approval",
            &["flow_api_key", "flow_site_login"][..],
            Duration::Version,
        ),
    ] {
        let statements: Vec<_> = statements.iter().map(|name| statement(name)).collect();
        compare(name, &|at| use_envelope(&statements, duration, at, &here));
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
            let envelope = prepare(&statement, &facts, at).unwrap();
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
            let local = access_envelope(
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

/// The envelope this computer builds for `statements` holds the recorded one's
/// bytes, but for the device it names. No duration stands for a deletion.
fn compare_here(
    label: &str,
    recorded_b64url: &str,
    statements: &[Statement],
    duration: Option<Duration>,
) {
    let fields = read(&decode(recorded_b64url));
    let issued = fields["issued_at_ms"].as_i64().unwrap();
    let here = Authority::Confirm(CONFIRMING.into());
    let ours = match duration {
        Some(duration) => use_envelope(statements, duration, issued, &here),
        None => delete_envelope(statements, issued, &here),
    }
    .unwrap();
    assert!(
        naming(&ours, text(&fields, "device_fingerprint")) == recorded_b64url,
        "{label}: owner envelope bytes differ"
    );
}

#[test]
fn secret_use_delete_and_flow_envelopes_match_the_owner() {
    let secret = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/secret-approval-v1.json"
    ));
    let flow = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/secret-flow-approval-v1.json"
    ));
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
            let duration = match name {
                "delete" => None,
                "flow-version" | "mixed-version" => Some(Duration::Version),
                _ => Some(Duration::Hour),
            };
            compare_here(name, text(vector, "envelope_b64url"), &statements, duration);
        }
    }
}

#[test]
fn secret_resend_envelopes_match_the_owner() {
    let sample = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/secret-approval-resend-v1.json"
    ));
    let statements = [statement(&sample["statement"])];
    for name in ["first_send", "new_envelope_for_consumed_request"] {
        let recorded = text(&sample[name], "envelope_b64url");
        compare_here(name, recorded, &statements, Some(Duration::Hour));
    }
}

#[test]
fn malformed_secret_envelopes_are_canonical_and_signed() {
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
fn basic_sign_in_envelopes_match_the_owner() {
    for (input, recorded) in [
        (
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/named.approval-required.json"
            )[..],
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/named.envelope.json"
            )[..],
        ),
        (
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/nameless.approval-required.json"
            )[..],
            &fixture_bytes!(
                "claustrum-secret-envelopes-v1/secret-basic-auth-vectors-v1/nameless.envelope.json"
            )[..],
        ),
    ] {
        let statements = [statement(&read(input))];
        compare_here(
            "Basic sign-in",
            &URL_SAFE_NO_PAD.encode(recorded),
            &statements,
            Some(Duration::Hour),
        );
    }
}

#[test]
fn local_use_envelopes_match_the_owner() {
    for sample in [
        read(fixture_bytes!(
            "claustrum-secret-envelopes-v1/secret-local-use-vectors-v1/vectors.json"
        )),
        read(fixture_bytes!(
            "claustrum-secret-envelopes-v1/secret-local-use-vectors-v1.2/vectors.json"
        )),
    ] {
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
            let statements = [encoded_statement(text(&row["statement"], "b64url"))];
            let recorded = text(&row["approval"]["envelope"], "b64url");
            compare_here(name, recorded, &statements, Some(duration));
        }
    }
}

#[test]
fn vault_unsigned_flow_sample_proves_an_envelope_but_not_its_batch_request() {
    let sample = read(fixture_bytes!(
        "claustrum-secret-envelopes-v1/desktop-dev-approval-vectors-v2/flow.json"
    ));
    let statements = [statement(&sample["statement"])];
    let local = use_envelope(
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
    let envelope = prepare(&statement, &facts, 0).unwrap();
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
        let attempt = prepare(&statement, &facts, 0).map(|_| signer_calls += 1);
        assert_eq!(attempt, Err(PrepareError::InvalidDeviceFingerprint));
    }
    assert_eq!(signer_calls, 0);
}
