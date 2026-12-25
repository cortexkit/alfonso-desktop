//! The app's own limits on what it reads: a script's range before and after
//! base64 decoding, a source reply, a comparison, and the service's
//! handles. Each limit is met exactly by a reply that is read, and passed by
//! one byte by a reply that is refused as too large.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::*;

fn chunk_reply(encoded: &str, language: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"result": {
        "bytes": encoded, "expires_at_ms": 600100, "language": language,
        "offset": 0, "sha256": "0".repeat(64), "total": 20_033,
    }}))
    .unwrap()
}

fn chunk_of(reply: Vec<u8>) -> Reply<Chunk> {
    source_reply(Ok(reply))
}

#[test]
fn a_range_holds_at_most_16384_bytes_from_at_most_21848_characters() {
    assert_eq!((CHUNK_MAX, ENCODED_CHUNK_MAX), (16_384, 21_848));
    // A full range encodes to exactly the encoded limit, and reads.
    let full = STANDARD.encode(vec![7u8; CHUNK_MAX]);
    assert_eq!(full.len(), ENCODED_CHUNK_MAX);
    let full_range = read("full", chunk_of(chunk_reply(&full, "javascript")));
    assert_eq!(full_range.bytes, vec![7u8; CHUNK_MAX]);

    // Text within the encoded limit can still decode past the range's
    // limit: unpadded, 21,848 characters are 16,386 bytes.
    let over_decoded = "A".repeat(ENCODED_CHUNK_MAX);
    assert_eq!(STANDARD.decode(&over_decoded).unwrap().len(), CHUNK_MAX + 2);
    assert!(matches!(
        chunk_of(chunk_reply(&over_decoded, "javascript")),
        Reply::Unreadable(Failure::TooLarge)
    ));

    // Past the encoded limit by one group of four characters.
    let over_encoded = "A".repeat(ENCODED_CHUNK_MAX + 4);
    assert!(matches!(
        chunk_of(chunk_reply(&over_encoded, "javascript")),
        Reply::Unreadable(Failure::TooLarge)
    ));

    // Text that isn't base64 is malformed, not short.
    assert!(matches!(
        chunk_of(chunk_reply("not base64!", "javascript")),
        Reply::Unreadable(Failure::Malformed(_))
    ));
}

#[test]
fn a_source_reply_past_its_limit_is_refused_before_it_is_parsed() {
    // A reply of exactly the limit reads; one byte more doesn't. The
    // language is the padding, so the encoded text stays a valid range.
    let base = chunk_reply("AAAA", "").len();
    let at_limit = chunk_reply("AAAA", &"x".repeat(SOURCE_REPLY_MAX - base));
    assert_eq!(at_limit.len(), SOURCE_REPLY_MAX);
    assert!(matches!(chunk_of(at_limit), Reply::Read(_)));
    let past = chunk_reply("AAAA", &"x".repeat(SOURCE_REPLY_MAX - base + 1));
    assert!(matches!(
        chunk_of(past),
        Reply::Unreadable(Failure::TooLarge)
    ));
    // A reply that isn't even JSON, past the limit, is too large, not
    // malformed: nothing of it is parsed.
    assert!(matches!(
        chunk_of(vec![b'{'; SOURCE_REPLY_MAX + 1]),
        Reply::Unreadable(Failure::TooLarge)
    ));
}

#[test]
fn a_comparison_holds_at_most_8_mib() {
    assert_eq!(COMPARE_REPLY_MAX, 8 * 1024 * 1024);
    let reply = br#"{"result":{"diff":[],"diff_sha256":"d","truncated":false,"used_by":[],"used_by_total":0}}"#;
    // JSON allows trailing space, so the same reply padded to the limit
    // reads, and one byte more doesn't.
    let padded = |len: usize| {
        let mut bytes = reply.to_vec();
        bytes.resize(len, b' ');
        bytes
    };
    let at_limit = read("at limit", compare_reply(Ok(padded(COMPARE_REPLY_MAX))));
    assert!(at_limit.diff.is_empty());
    assert!(matches!(
        compare_reply(Ok(padded(COMPARE_REPLY_MAX + 1))),
        Reply::Unreadable(Failure::TooLarge)
    ));
    assert!(matches!(
        compare_reply(Ok(vec![b'['; COMPARE_REPLY_MAX + 1])),
        Reply::Unreadable(Failure::TooLarge)
    ));
}

#[test]
fn handles_are_any_text_of_1_to_256_bytes() {
    for text in ["<review-1>", "<source-1>", "<review-digest-1>", "x"] {
        assert_eq!(ReviewId::try_from(text.to_owned()).unwrap().as_str(), text);
        assert_eq!(SourceRef::try_from(text.to_owned()).unwrap().as_str(), text);
        assert_eq!(
            ReviewDigest::try_from(text.to_owned()).unwrap().as_str(),
            text
        );
    }
    let longest = "r".repeat(MAX_HANDLE_BYTES);
    assert!(ReviewId::try_from(longest.clone()).is_ok());
    assert!(ReviewId::try_from(longest + "r").is_err());
    assert!(SourceRef::try_from("s".repeat(MAX_HANDLE_BYTES + 1)).is_err());
    assert!(ReviewDigest::try_from(String::new()).is_err());

    // A reply naming a handle past the limit is malformed.
    let rows: Value = serde_json::from_str(fixture!("catalog-review-v2/plain-skill.json")).unwrap();
    let mut reply: Value = serde_json::from_str(rows[0]["reply_bytes"].as_str().unwrap()).unwrap();
    reply["result"]["review_id"] = Value::from("r".repeat(MAX_HANDLE_BYTES + 1));
    assert!(matches!(
        review_reply(
            Op::CatalogReviewGet,
            Ok(serde_json::to_vec(&reply).unwrap())
        ),
        Reply::Unreadable(Failure::Malformed(_))
    ));
    let replaced = subc_protocol::ErrorBody {
        detail: Some(serde_json::json!({"review_id": ""})),
        ..subc_protocol::ErrorBody::new("review_replaced", "replaced")
    };
    assert!(matches!(
        Refusal::read(&replaced),
        Refusal::ReviewReplaced(Err(Failure::Malformed(_)))
    ));
}
