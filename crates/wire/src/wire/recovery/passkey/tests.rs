use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;
use crate::wire::recovery::VAULT;

macro_rules! wire {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../../../fixtures/recovery-passkey-desktop-v1/",
                $name
            )),
        )
    };
}

macro_rules! file {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../../../fixtures/recovery-passkey-file-v1/",
                $name
            )),
        )
    };
}

type Sample = (&'static str, &'static str);

const WIRE_SUMS: &str =
    include_str!("../../../../../../fixtures/recovery-passkey-desktop-v1/SHA256SUMS");
const FILE_SUMS: &str =
    include_str!("../../../../../../fixtures/recovery-passkey-file-v1/SHA256SUMS");

const WIRE: &[Sample] = &[
    wire!("prepare.invalid_params.json"),
    wire!("prepare.no_recovery_key.json"),
    wire!("prepare.not_found.json"),
    wire!("prepare.operator_carrier_required.json"),
    wire!("prepare.recovery_change_unfinished.json"),
    wire!("prepare.recovery_key_unreadable.json"),
    wire!("prepare.request.json"),
    wire!("prepare.store_error.json"),
    wire!("prepare.success.json"),
    wire!("seal.approval_declined.json"),
    wire!("seal.approval_unavailable.json"),
    wire!("seal.invalid_params.json"),
    wire!("seal.no_recovery_key.json"),
    wire!("seal.not_found.json"),
    wire!("seal.operator_carrier_required.json"),
    wire!("seal.recovery_change_unfinished.json"),
    wire!("seal.recovery_key_changed.json"),
    wire!("seal.recovery_key_unreadable.json"),
    wire!("seal.request.json"),
    wire!("seal.request_unknown.json"),
    wire!("seal.store_error.json"),
    wire!("seal.success.json"),
];

const FILE: &[Sample] = &[file!("README.md"), file!("vectors.json")];

fn sample(name: &str) -> &'static str {
    WIRE.iter()
        .find(|(file, _)| *file == name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .1
}

fn check_sums(sums: &str, set: &[Sample]) {
    let listed: Vec<&str> = sums
        .lines()
        .map(|line| line.split_once("  ").expect("a sum and a name").1)
        .collect();
    let pinned: Vec<&str> = set.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        listed, pinned,
        "every listed sample is pinned and decoded here"
    );
    for (name, bytes) in set {
        let sum = sums
            .lines()
            .find_map(|line| line.split_once("  ").filter(|(_, file)| file == name))
            .map(|(sum, _)| sum);
        assert_eq!(
            Some(hex::encode(Sha256::digest(bytes)).as_str()),
            sum,
            "checksum of {name}"
        );
    }
}

/// The file format's public test vector: one hex field of `inputs` or
/// `outputs`, as bytes.
fn vector(group: &str, field: &str) -> Vec<u8> {
    let vectors: Value = serde_json::from_str(FILE[1].1).unwrap();
    hex::decode(vectors[group][field].as_str().unwrap()).unwrap()
}

fn decode(name: &str) -> Result<Prepared, Failure> {
    decode_prepare(Ok(sample(name).as_bytes()))
}

fn seal(name: &str) -> Result<Sealed, Failure> {
    decode_seal(Ok(sample(name).as_bytes()))
}

fn public_output() -> PrfOutput {
    PrfOutput::new(Zeroizing::new(vector("inputs", "prf_output_hex"))).unwrap()
}

#[test]
fn pinned_passkey_samples_match_their_sha256sums() {
    check_sums(WIRE_SUMS, WIRE);
    check_sums(FILE_SUMS, FILE);
}

#[test]
fn the_requests_are_the_samples_bytes() {
    let (_, _, body) = prepare_request();
    assert_eq!(
        String::from_utf8(body).unwrap(),
        sample("prepare.request.json")
    );
    let prepared = decode("prepare.success.json").unwrap();
    let (target, _, body) = seal_request(
        &prepared.request_id,
        &vector("inputs", "credential_id_hex"),
        &public_output(),
    );
    assert_eq!(
        std::str::from_utf8(body.as_ref()).unwrap(),
        sample("seal.request.json")
    );
    assert_eq!(crate::wire::target_module(&target), VAULT);
    let (target, _, _) = prepare_request();
    assert_eq!(crate::wire::target_module(&target), VAULT);
    for op in [
        Op::VaultRecoveryPasskeyPrepare,
        Op::VaultRecoveryPasskeySeal,
    ] {
        assert_eq!(op.module(), VAULT, "{op:?}");
    }
}

#[test]
fn the_prepared_request_is_the_public_vectors_input() {
    assert_eq!(
        decode("prepare.success.json"),
        Ok(Prepared {
            request_id: "00000000000000000000000000000001".into(),
            recovery_key_id: "98eb754175c8f03265af4994858466a0".into(),
            prf_input: vector("inputs", "prf_input_hex"),
            expires_at_ms: 1_800_000_600_000,
        })
    );
}

#[test]
fn the_sealed_file_is_the_public_vectors_file() {
    let sealed = seal("seal.success.json").unwrap();
    assert_eq!(sealed.file, vector("outputs", "file_hex"));
    assert_eq!(
        sealed.file_name,
        "cortexkit-recovery-98eb7541-a03e290b.ckrec"
    );
    assert_eq!(sealed.recovery_key_id, "98eb754175c8f03265af4994858466a0");
    assert_eq!(
        format!("{sealed:?}"),
        "Sealed { file: 150 bytes, file_name: \"cortexkit-recovery-98eb7541-a03e290b.ckrec\", \
         recovery_key_id: \"98eb754175c8f03265af4994858466a0\" }"
    );
}

fn refused(code: &str, transient: bool, reason: Option<&str>) -> Failure {
    Failure::Refused {
        code: code.into(),
        transient,
        reason: reason.map(str::to_owned),
        retry_after_ms: None,
    }
}

/// The route error the daemon answers for a route it doesn't trust as this
/// app's, as the client hands it over.
fn route_error(name: &str) -> CallError {
    CallError::Module(serde_json::from_str(sample(name)).unwrap())
}

#[test]
fn every_refusal_sample_decodes_to_its_refusal() {
    for (name, failure) in [
        ("invalid_params", refused("invalid_params", false, None)),
        ("no_recovery_key", refused("no_recovery_key", false, None)),
        ("not_found", refused("not_found", false, None)),
        (
            "recovery_change_unfinished",
            refused("recovery_change_unfinished", true, None),
        ),
        (
            "recovery_key_unreadable",
            refused("recovery_key_unreadable", false, None),
        ),
        ("store_error", refused("store_error", true, None)),
    ] {
        assert_eq!(
            decode(&format!("prepare.{name}.json")),
            Err(failure.clone()),
            "prepare {name}"
        );
        assert_eq!(
            seal(&format!("seal.{name}.json")),
            Err(failure),
            "seal {name}"
        );
    }
    for (name, failure) in [
        (
            "seal.approval_declined.json",
            refused("approval_declined", false, Some("person")),
        ),
        (
            "seal.approval_unavailable.json",
            refused("approval_unavailable", true, Some("no_presence")),
        ),
        (
            "seal.recovery_key_changed.json",
            refused("recovery_key_changed", false, None),
        ),
        (
            "seal.request_unknown.json",
            refused("request_unknown", false, None),
        ),
    ] {
        assert_eq!(seal(name), Err(failure), "{name}");
    }
    let route = Failure::Route("operator_carrier_required".into());
    assert_eq!(
        decode_prepare(Err(&route_error("prepare.operator_carrier_required.json"))),
        Err(route.clone())
    );
    assert_eq!(
        decode_seal(Err(&route_error("seal.operator_carrier_required.json"))),
        Err(route)
    );
}

/// A prepare the app's passkey couldn't serve is unreadable, not a request
/// to make a passkey for.
#[test]
fn a_prepare_for_another_relying_party_or_input_is_unreadable() {
    let with = |field: &str, value: Value| {
        let mut body: Value = serde_json::from_str(sample("prepare.success.json")).unwrap();
        body["result"][field] = value;
        decode_prepare(Ok(&serde_json::to_vec(&body).unwrap()))
    };
    assert_eq!(
        with("rp_id", "cortexkit.io".into()),
        Err(Failure::Unreadable)
    );
    assert_eq!(
        with(
            "prf_input_b64url",
            "QEFCQ0RFRkdISUpLTE1OT1BRUlNUVVZXWFlaW1xdXg".into()
        ),
        Err(Failure::Unreadable),
        "31 bytes"
    );
    assert_eq!(
        with("prf_input_b64url", "QEFC+0RF".into()),
        Err(Failure::Unreadable)
    );
    assert_eq!(
        with("recovery_key_id", "../98eb7541".into()),
        Err(Failure::Unreadable)
    );
    assert_eq!(with("request_id", "".into()), Err(Failure::Unreadable));
    let mut bare: Value = serde_json::from_str(sample("prepare.success.json")).unwrap();
    bare = bare["result"].take();
    assert_eq!(
        decode_prepare(Ok(&serde_json::to_vec(&bare).unwrap())),
        Err(Failure::Unreadable),
        "the vault's answers are wrapped in result"
    );
}

#[test]
fn a_seal_without_a_file_is_unreadable() {
    let with = |field: &str, value: Value| {
        let mut body: Value = serde_json::from_str(sample("seal.success.json")).unwrap();
        body["result"][field] = value;
        decode_seal(Ok(&serde_json::to_vec(&body).unwrap()))
    };
    assert_eq!(with("file_b64url", "".into()), Err(Failure::Unreadable));
    assert_eq!(
        with("file_b64url", "Y2st=".into()),
        Err(Failure::Unreadable)
    );
    assert_eq!(
        with("recovery_key_id", Value::Null),
        Err(Failure::Unreadable)
    );
}

#[test]
fn the_prf_output_is_never_printed() {
    assert!(PrfOutput::new(Zeroizing::new(vec![7; PRF_BYTES - 1])).is_none());
    let output = public_output();
    assert_eq!(format!("{output:?}"), "PrfOutput([redacted])");
    let request = seal_request("00000000000000000000000000000001", &[1, 2], &output);
    let printed = format!("{request:?}");
    assert!(!printed.contains("ICEiIyQl"), "{printed}");
}
