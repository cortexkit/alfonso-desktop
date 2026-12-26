//! The offer of an update on the Catalog side. The update itself is
//! reviewed and approved as an install is (`review`).

use super::*;
use crate::wire::cloud_catalog::browse::Kind;

/// The side says the version the service offers, never the public list's
/// latest, and gives the list's publication day only when the list's row is
/// that same release. It no longer compares versions itself: the service
/// already chose a release every dependent's range allows.
#[test]
fn the_side_says_the_offered_version_and_its_day_only_from_the_same_public_release() {
    let package = |version: &str| -> Package {
        serde_json::from_value(serde_json::json!({
            "name": "@cortexkit/skill-flows", "kind": "skill", "latest_version": version,
            "summary": "A skill.", "first_party": true, "published_at": "2026-12-06T09:00:00Z",
        }))
        .unwrap()
    };
    let choice = |name: &str, to: &str| service::Choice {
        package: name.into(),
        kind: Kind::Skill,
        from: "1.0.0".into(),
        to: to.into(),
        approval_here: None,
        stamp: service::DiscoveryStamp {
            generation: 1,
            target: "local:1".into(),
            accepted_read: 1,
        },
    };
    let name = "@cortexkit/skill-flows";
    assert_eq!(
        offer(&package("1.1.0"), &choice(name, "1.1.0"), 2026),
        "1.1.0 is out, published 6 Dec."
    );
    assert_eq!(
        offer(&package("1.1.0"), &choice(name, "1.1.0"), 2025),
        "1.1.0 is out, published 6 Dec 2026."
    );
    // A parent's range holds the package at a patch of its own line: the
    // public list's 2.0.0 and its day say nothing of 1.0.1.
    assert_eq!(
        offer(&package("2.0.0"), &choice(name, "1.0.1"), 2026),
        "1.0.1 is out."
    );
    // The service may offer a release the public list calls older.
    assert_eq!(
        offer(&package("1.1.0"), &choice(name, "1.0.1"), 2026),
        "1.0.1 is out."
    );
    assert_eq!(
        offer(
            &package("1.1.0"),
            &choice("@cortexkit/other", "1.1.0"),
            2026
        ),
        "1.1.0 is out."
    );
}
