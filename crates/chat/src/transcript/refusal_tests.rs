use super::*;
use sha2::{Digest, Sha256};
use subc_protocol::ErrorBody;

const KEY_PAGE: &[u8] = fixture_bytes!("phone-reader-read-cause-v1/01-page-key-unavailable.json");

#[test]
fn chat_not_readable_fixtures_match_the_published_checksums() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-chat-not-readable-v1");
    let manifest = std::fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "68e8e05136d73ac9fc511f0ed3bfcf701bd60cad8b601865944689af4fed42a4"
    );
    assert_eq!(manifest.lines().count(), 10);
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        let bytes = std::fs::read(dir.join(name)).unwrap();
        assert_eq!(hex::encode(Sha256::digest(bytes)), digest, "{name}");
    }
}

#[test]
fn chat_unlocking_ignores_unknown_causes_and_never_uses_the_message_as_a_code() {
    let mut body: ErrorBody = serde_json::from_slice(KEY_PAGE).unwrap();
    body.detail = Some(serde_json::json!({"cause": "another_reason"}));
    assert_eq!(Unlocking::from_refusal(&body), None);
    body.detail = None;
    assert_eq!(Unlocking::from_refusal(&body), None);
    body.detail = Some(serde_json::json!({"cause": "key_unavailable"}));
    body.code = "session_unknown".into();
    assert_eq!(Unlocking::from_refusal(&body), None);
}
