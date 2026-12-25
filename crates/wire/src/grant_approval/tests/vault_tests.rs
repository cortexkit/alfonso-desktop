//! What the Credential Vault is handed when it signs a card with the key it
//! keeps. It signs only a text whose every part came with it, so each call is
//! checked here as the vault checks one, and the vault's own recorded calls
//! pass the same check.

use sha2::{Digest as _, Sha256};

use super::signing_tests::{TestSigner, software_p256};
use super::*;
use crate::wire::Op;

fn b64(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

fn parts(value: &Value) -> Vec<Vec<u8>> {
    let parts = value.as_array().unwrap().iter();
    parts.map(b64).collect()
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Whether `statements` are the ones the envelope in `bytes` names, in its
/// order.
fn covers(bytes: &[u8], statements: &[Vec<u8>]) -> bool {
    let envelope: Value = serde_json::from_slice(bytes).unwrap();
    let named = envelope["items"].as_array().unwrap().iter();
    let named: Vec<_> = named.map(|one| one["statement_sha256"].clone()).collect();
    let given: Vec<_> = statements.iter().map(|one| json!(digest(one))).collect();
    !given.is_empty() && named == given
}

/// The vault's own reading of `params`: how many records and connections its
/// text covers. Panics when a part is missing, foreign or out of place.
#[track_caller]
fn read(params: &Value) -> (usize, usize) {
    let input = b64(&params["input_b64url"]);
    let text: Value = serde_json::from_slice(&input).unwrap();
    let statements = parts(&params["statements_b64url"]);
    if text["v"] == "ck-secret-use-envelope/v1" {
        assert!(params.get("payloads_b64url").is_none() && params.get("envelope").is_none());
        assert!(covers(&input, &statements));
        return (0, statements.len());
    }
    let payloads = parts(&params["payloads_b64url"]);
    assert_eq!(payloads.len(), statements.len());
    for (record, payload) in statements.iter().zip(&payloads) {
        let record: Value = serde_json::from_slice(record).unwrap();
        assert_eq!(record["payload_digest"], digest(payload), "its own payload");
    }
    let records: Vec<_> = statements.iter().map(|one| digest(one)).collect();
    if text["kind"] == "fleet-signature/v1" {
        assert!(params.get("envelope").is_none());
        assert_eq!(json!([text["record_digest"]]), json!(records));
        return (1, 0);
    }
    assert_eq!(text["kind"], "signature-list/v1");
    let mut digests = records.clone();
    let mut connections = 0;
    if let Some(envelope) = params.get("envelope") {
        let bytes = b64(&envelope["envelope_b64url"]);
        let of = parts(&envelope["statements_b64url"]);
        assert!(covers(&bytes, &of));
        connections = of.len();
        digests.push(digest(&bytes));
    }
    digests.sort_unstable();
    assert_eq!(text["digests"], json!(digests));
    (records.len(), connections)
}

fn samples() -> Value {
    serde_json::from_str(fixture!("approver-key-v1/samples.json")).unwrap()
}

#[test]
fn the_vaults_recorded_calls_pass_this_check() {
    let samples = samples();
    let recorded = |name: &str| {
        let mut cases = samples["cases"].as_array().unwrap().iter();
        let case = cases.find(|case| case["case"] == name).unwrap();
        read(&case["request"]["params"])
    };
    assert_eq!(recorded("sign-permission-bot"), (1, 0));
    assert_eq!(recorded("sign-card-six-records"), (6, 0));
    assert_eq!(recorded("sign-card-keys-and-connection"), (3, 1));
    assert_eq!(recorded("sign-automation-three-items"), (0, 3));
}

fn vaults() -> ApprovalKey {
    let point = b64(&samples()["public_key_b64url"]);
    let point = point.as_slice().try_into().unwrap();
    ApprovalKey::from_public(ApprovalPublicKey::P256(point)).unwrap()
}

fn listed(record: Value) -> Fixture {
    let mut fixture = Fixture::new(0, false);
    fixture.id = record["elicitationId"].as_str().unwrap().into();
    fixture.list_record(record);
    fixture
}

#[test]
fn every_card_gives_the_vault_its_text_and_all_of_its_parts() {
    let reply = |text: &str| {
        let mut book: Value = serde_json::from_str(text).unwrap();
        book["get"]["reply"].take()
    };
    let mut connections: Value =
        serde_json::from_str(fixture!("flow-install-grants-v1.6/fleet-connect-only.json")).unwrap();
    let connections = connections["routes"]["local-desktop"]["get"]["reply"]["result"].take();
    for (name, record, covered) in [
        ("one record", Fixture::new(0, false).record(), (1, 0)),
        (
            "six records",
            reply(fixture!("grant-card-batch-v2/six-records.json")),
            (6, 0),
        ),
        (
            "two keys",
            reply(fixture!("flow-install-grants-v2.1-pretag/two-keys.json")),
            (2, 0),
        ),
        (
            "two keys and a connection",
            reply(fixture!(
                "flow-install-grants-v2.1-pretag/two-keys-and-connection.json"
            )),
            (2, 1),
        ),
        ("a connection", connections, (0, 1)),
    ] {
        let fixture = listed(record);
        let review = fixture.card().signable().expect(name);
        let unsigned = review.unsigned(&vaults(), NOW).expect(name);
        let call = review.vault_call(&unsigned).expect(name);
        assert_eq!(call.options().timeout, Duration::from_secs(300), "{name}");
        assert!(
            call.for_test_connection(Some("paired")).is_err(),
            "{name}: never over a paired link"
        );
        let (op, params) = call.for_test_connection(None).unwrap();
        assert_eq!(op, Op::VaultApproverSign, "{name}");
        assert_eq!(b64(&params["input_b64url"]), unsigned.text, "{name}");
        assert_eq!(read(params), covered, "{name}");
    }
}

/// The system's own key signs with the system's store: its job gives no call
/// to the vault at all.
#[test]
fn a_key_of_the_systems_store_never_reaches_the_vault() {
    let mut fixture = Fixture::new(0, false);
    let _ = software_p256(&mut fixture);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let current = fixture.current();
    let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    let Started::Sign(job) = rules.start(&current, &mut gate, now, intent).unwrap() else {
        panic!("this Allow is signed");
    };
    let asked = std::cell::Cell::new(false);
    drop(job.run(&TestSigner(|input: SigningInput<'_>| {
        asked.set(true);
        assert!(input.vault_call().is_none());
        Err(SignError::Cancelled)
    })));
    assert!(asked.get());
}
