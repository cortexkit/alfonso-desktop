//! The published Spending Tracker samples the media tests read. Each is
//! checked against its set's manifest (`SHA256SUMS`), and the manifest
//! against the digest the set's `PROVENANCE.md` gives, before a test uses
//! it; the files themselves are never changed.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// A tagged set of samples and the SHA-256 of its `SHA256SUMS`.
pub(super) type Set = (&'static str, &'static str);

pub(super) const MEDIA: Set = (
    "budget-media-v1.2",
    "b5fe3ef2a8f0a228afc7abb7b5f2c804bf1c390a06bf8ba028427f96a9b3e837",
);
pub(super) const MEDIA_WITH_START: Set = (
    "budget-media-v1.5",
    "02c57ce0bd9d9eb784c39397ac386887b35f4fa31237a7d1cd932a7546031c35",
);
pub(super) const OWNER: Set = (
    "budget-owner-v1.4",
    "51f9654b3e4040345289f10e2acf1516029c385bcf64b4e88c99410ce332de73",
);
pub(super) const FLEET: Set = (
    "budget-fleet-v1.2",
    "09d6d0663d96eea8f11f889af01d41b9f06a651905eb5650666abbe6b81be5ab",
);

fn file(set: &str, name: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    std::fs::read(dir.join(set).join(name)).unwrap()
}

/// One sample's bytes, once its set's manifest matches the pinned digest
/// and the sample matches its line in the manifest.
pub(super) fn published((set, sum): Set, name: &str) -> Vec<u8> {
    let manifest = String::from_utf8(file(set, "SHA256SUMS")).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&manifest)), sum, "{set}");
    let digest = manifest
        .lines()
        .find_map(|line| {
            let (digest, listed) = line.split_once("  ")?;
            (listed == name).then_some(digest)
        })
        .unwrap_or_else(|| panic!("{set}/{name} is not in its manifest"));
    let bytes = file(set, name);
    assert_eq!(hex::encode(Sha256::digest(&bytes)), digest, "{set}/{name}");
    bytes
}

/// A media sample, which is an operation body, parsed.
pub(super) fn media_body(name: &str) -> Value {
    serde_json::from_slice(&published(MEDIA, name)).unwrap()
}

/// An operation body wrapped as the daemon sends a module's reply.
pub(super) fn wrapped(body: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": body })).unwrap()
}
