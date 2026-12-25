use std::fs;
use std::path::Path;

use sha2::{Digest as _, Sha256};

#[test]
fn operator_review_vectors_daemon_match_published_checksums() {
    assert_checksums(
        "operator-review-v1",
        "370158b19aadeb8bd8a6213282f39ca7e13cdd1b2600b8bac1de5a2f81171411",
    );
}

#[test]
fn operator_review_vectors_device_match_published_checksums() {
    assert_checksums(
        "presence-review-vectors-v1.0",
        "b479a8d4808e1ba0de3f3a6fa8923f5b6b4454c1e9becf1c01b2e6066aec9278",
    );
}

fn assert_checksums(directory: &str, manifest_digest: &str) {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(directory);
    let manifest = read_checked(&directory.join("SHA256SUMS"), manifest_digest);
    for line in std::str::from_utf8(&manifest).unwrap().lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        read_checked(&directory.join(name), digest);
    }
}

fn read_checked(path: &Path, expected: &str) -> Vec<u8> {
    let bytes = fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    assert_eq!(
        hex::encode(Sha256::digest(&bytes)),
        expected,
        "{}",
        path.display()
    );
    bytes
}
