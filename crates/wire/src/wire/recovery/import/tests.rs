use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;
use crate::wire::recovery::VAULT;

macro_rules! sample {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../../../fixtures/recovery-import-desktop-v1/",
                $name
            )),
        )
    };
}

type Sample = (&'static str, &'static str);

const SUMS: &str = include_str!("../../../../../../fixtures/recovery-import-desktop-v1/SHA256SUMS");
const VECTORS: &str =
    include_str!("../../../../../../fixtures/recovery-passkey-file-v1/vectors.json");

/// Every pinned file, in the order the vault's `SHA256SUMS` lists them.
const SAMPLES: &[Sample] = &[
    sample!("already-kept.reply.json"),
    sample!("already-kept.request.json"),
    sample!("approval_declined.reply.json"),
    sample!("approval_declined.request.json"),
    sample!("approval_unavailable.reply.json"),
    sample!("approval_unavailable.request.json"),
    sample!("invalid_params.reply.json"),
    sample!("invalid_params.request.json"),
    sample!("not_found.reply.json"),
    sample!("not_found.request.json"),
    sample!("operator_carrier_required.reply.json"),
    sample!("operator_carrier_required.request.json"),
    sample!("passkey-file.reply.json"),
    sample!("passkey-file.request.json"),
    sample!("password-file.reply.json"),
    sample!("password-file.request.json"),
    sample!("recovery_busy.reply.json"),
    sample!("recovery_busy.request.json"),
    sample!("recovery_change_unfinished.reply.json"),
    sample!("recovery_change_unfinished.request.json"),
    sample!("recovery_file_invalid.not-a-recovery-file.reply.json"),
    sample!("recovery_file_invalid.not-a-recovery-file.request.json"),
    sample!("recovery_file_invalid.truncated.reply.json"),
    sample!("recovery_file_invalid.truncated.request.json"),
    sample!("recovery_input_invalid.bad-password.reply.json"),
    sample!("recovery_input_invalid.bad-password.request.json"),
    sample!("recovery_input_invalid.bad-prf.reply.json"),
    sample!("recovery_input_invalid.bad-prf.request.json"),
    sample!("recovery_input_invalid.bad-words.reply.json"),
    sample!("recovery_input_invalid.bad-words.request.json"),
    sample!("recovery_key_changed.reply.json"),
    sample!("recovery_key_changed.request.json"),
    sample!("recovery_key_mismatch.reply.json"),
    sample!("recovery_key_mismatch.request.json"),
    sample!("store_error.reply.json"),
    sample!("store_error.request.json"),
    sample!("words-joining.reply.json"),
    sample!("words-joining.request.json"),
    sample!("words-replace.reply.json"),
    sample!("words-replace.request.json"),
    sample!("words-unreadable.reply.json"),
    sample!("words-unreadable.request.json"),
];

/// The id of the key in the vault's public test vectors, which every
/// sample but the mismatch expects.
const KEY_ID: &str = "98eb754175c8f03265af4994858466a0";

fn sample(name: &str) -> &'static str {
    SAMPLES
        .iter()
        .find(|(file, _)| *file == name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .1
}

fn decode(case: &str) -> Result<Status, Failure> {
    let reply = sample(&format!("{case}.reply.json"));
    if case == "operator_carrier_required" {
        let error = CallError::Module(serde_json::from_str(reply).unwrap());
        return decode_import(Err(&error));
    }
    decode_import(Ok(reply.as_bytes()))
}

fn params(case: &str) -> Value {
    let request: Value = serde_json::from_str(sample(&format!("{case}.request.json"))).unwrap();
    assert_eq!(request["method"], "recovery.key_import", "{case}");
    request["params"].clone()
}

fn bytes(params: &Value, field: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD
        .decode(params[field].as_str().unwrap())
        .unwrap()
}

/// The request the app builds from `case`'s own params, as sent.
fn rebuilt(case: &str) -> String {
    let params = params(case);
    let expect_id = params["expect_id"].as_str().unwrap();
    let (target, _, body) = if let Some(words) = params["words"].as_str() {
        words_request(expect_id, &RecoveryWords::from_fields(words.split(' ')))
    } else if let Some(password) = params["password"].as_str() {
        password_file_request(expect_id, &bytes(&params, "password_file_b64url"), password)
    } else {
        let output = PrfOutput::new(bytes(&params, "prf_output_b64url")).unwrap();
        passkey_file_request(expect_id, &bytes(&params, "passkey_file_b64url"), &output)
    };
    assert_eq!(crate::wire::target_module(&target), VAULT);
    String::from_utf8(body.as_ref().to_vec()).unwrap()
}

/// What every success sample answers: the key kept, agreeing with the
/// other computers.
fn kept() -> Status {
    Status {
        recovery_key_id: Some(KEY_ID.into()),
        kept_at_ms: Some(1_800_000_000_001),
        recovery_change_pending: false,
        recovery_key_unreadable: false,
        fleet_recovery_key_conflict: false,
        fleet_recovery_key_id: Some(KEY_ID.into()),
        vault_opened_at_ms: 1_800_000_000_000,
        passkey_file_made_at_ms: crate::wire::recovery::FileMade::None,
        passkey_file_older_key: false,
        password_file_made_at_ms: crate::wire::recovery::FileMade::None,
        recovery_opens_with: None,
        recovery_lock: None,
        recovery_lock_waiting: None,
    }
}

fn refused(code: &str, transient: bool, reason: Option<&str>) -> Result<Status, Failure> {
    Err(Failure::Refused {
        code: code.into(),
        transient,
        reason: reason.map(Into::into),
        retry_after_ms: None,
    })
}

fn vector(group: &str, field: &str) -> Vec<u8> {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    hex::decode(vectors[group][field].as_str().unwrap()).unwrap()
}

#[test]
fn pinned_import_samples_match_their_sha256sums() {
    let listed: Vec<&str> = SUMS
        .lines()
        .map(|line| line.split_once("  ").expect("a sum and a name").1)
        .collect();
    let pinned: Vec<&str> = SAMPLES.iter().map(|(name, _)| *name).collect();
    assert_eq!(listed, pinned, "every listed sample is pinned here");
    for (name, body) in SAMPLES {
        let sum = SUMS
            .lines()
            .find_map(|line| line.split_once("  ").filter(|(_, file)| file == name))
            .map(|(sum, _)| sum);
        assert_eq!(
            Some(hex::encode(Sha256::digest(body)).as_str()),
            sum,
            "checksum of {name}"
        );
    }
}

#[test]
fn all_twenty_one_import_replies_decode() {
    let cases = [
        ("already-kept", Ok(kept())),
        ("words-joining", Ok(kept())),
        ("words-replace", Ok(kept())),
        ("words-unreadable", Ok(kept())),
        ("password-file", Ok(kept())),
        ("passkey-file", Ok(kept())),
        (
            "approval_declined",
            refused("approval_declined", false, Some("person")),
        ),
        (
            "approval_unavailable",
            refused("approval_unavailable", true, Some("no_presence")),
        ),
        ("invalid_params", refused("invalid_params", false, None)),
        ("not_found", refused("not_found", false, None)),
        (
            "operator_carrier_required",
            Err(Failure::Route("operator_carrier_required".into())),
        ),
        ("recovery_busy", refused("recovery_busy", true, None)),
        (
            "recovery_change_unfinished",
            refused("recovery_change_unfinished", true, None),
        ),
        (
            "recovery_file_invalid.not-a-recovery-file",
            refused("recovery_file_invalid", false, None),
        ),
        (
            "recovery_file_invalid.truncated",
            refused("recovery_file_invalid", false, None),
        ),
        (
            "recovery_input_invalid.bad-password",
            refused("recovery_input_invalid", false, None),
        ),
        (
            "recovery_input_invalid.bad-prf",
            refused("recovery_input_invalid", false, None),
        ),
        (
            "recovery_input_invalid.bad-words",
            refused("recovery_input_invalid", false, None),
        ),
        (
            "recovery_key_changed",
            refused("recovery_key_changed", false, None),
        ),
        (
            "recovery_key_mismatch",
            refused("recovery_key_mismatch", false, None),
        ),
        ("store_error", refused("store_error", true, None)),
    ];
    assert_eq!(cases.len(), 21);
    assert_eq!(SAMPLES.len(), 2 * cases.len(), "a request and a reply each");
    for (case, expected) in cases {
        assert_eq!(decode(case), expected, "{case}");
    }
}

/// Every request the app can send is the vault's sample byte for byte. The
/// two the app never makes are left out: one with no source, and one
/// carrying a member only a phone's route sends.
#[test]
fn the_import_requests_are_the_samples_bytes() {
    for case in [
        "already-kept",
        "approval_declined",
        "approval_unavailable",
        "passkey-file",
        "password-file",
        "recovery_busy",
        "recovery_change_unfinished",
        "recovery_file_invalid.not-a-recovery-file",
        "recovery_file_invalid.truncated",
        "recovery_input_invalid.bad-password",
        "recovery_input_invalid.bad-prf",
        "recovery_input_invalid.bad-words",
        "recovery_key_changed",
        "recovery_key_mismatch",
        "store_error",
        "words-joining",
        "words-replace",
        "words-unreadable",
    ] {
        assert_eq!(
            rebuilt(case),
            sample(&format!("{case}.request.json")),
            "{case}"
        );
    }
    assert_eq!(Op::VaultRecoveryImport.name(), "recovery.key_import");
    assert_eq!(Op::VaultRecoveryImport.module(), VAULT);
}

/// Words typed one to a field, or pasted with stray spaces, go out as the
/// one phrase the vault's sample sends.
#[test]
fn typed_words_go_out_joined_by_single_spaces() {
    let phrase = params("words-joining")["words"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut fields: Vec<String> = phrase.split(' ').map(str::to_owned).collect();
    fields[0] = format!("  {}\t", fields[0]);
    let (_, _, body) = words_request(
        KEY_ID,
        &RecoveryWords::from_fields(fields.iter().map(String::as_str)),
    );
    assert_eq!(
        std::str::from_utf8(body.as_ref()).unwrap(),
        sample("words-joining.request.json")
    );
}

#[test]
fn a_file_is_read_whole_up_to_the_vaults_limit_and_no_further() {
    let at_limit = vec![7; FILE_LIMIT];
    let read = FileBytes::read(at_limit.as_slice()).unwrap().unwrap();
    assert_eq!(read.bytes(), at_limit.as_slice());
    assert_eq!(
        format!("{read:?}"),
        format!("FileBytes({FILE_LIMIT} bytes)")
    );
    let over = vec![7; FILE_LIMIT + 1];
    assert!(FileBytes::read(over.as_slice()).unwrap().is_none());
    assert!(
        FileBytes::read(&b""[..])
            .unwrap()
            .unwrap()
            .bytes()
            .is_empty()
    );
}

#[test]
fn the_passkey_file_sample_has_the_vectors_header() {
    let file = bytes(&params("passkey-file"), "passkey_file_b64url");
    assert_eq!(file, vector("outputs", "file_hex"));
    assert_eq!(
        PasskeyFile::read(&file),
        Some(PasskeyFile {
            credential_id: vector("inputs", "credential_id_hex"),
            prf_input: vector("inputs", "prf_input_hex"),
            recovery_key_id: KEY_ID.into(),
        })
    );
    assert_eq!(
        bytes(&params("passkey-file"), "prf_output_b64url"),
        vector("inputs", "prf_output_hex")
    );
}

/// The vault's own reader cases: a file it refuses as not a recovery file
/// has no header here either, and one it opens, or refuses only for its
/// PRF output or its key, does.
#[test]
fn passkey_file_headers_read_as_the_vaults_reader_cases() {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    let cases = vectors["reader_cases"].as_object().unwrap();
    assert!(cases.len() >= 10);
    for (name, case) in cases {
        let file = hex::decode(case["file_hex"].as_str().unwrap()).unwrap();
        let header = PasskeyFile::read(&file);
        match case["outcome"].as_str().unwrap() {
            "recovery_file_invalid" => assert_eq!(header, None, "{name}"),
            "opened" | "recovery_input_invalid" => assert!(header.is_some(), "{name}"),
            other => panic!("{name}: unknown outcome {other}"),
        }
    }
    for case in [
        "recovery_file_invalid.not-a-recovery-file",
        "recovery_file_invalid.truncated",
    ] {
        let params = params(case);
        assert_eq!(
            PasskeyFile::read(&bytes(&params, "password_file_b64url")),
            None,
            "{case}"
        );
    }
}
