//! The offer of an update on the Catalog side. The update itself is
//! reviewed and approved as an install is (`review`).

use super::*;

fn inventory() -> Vec<Vec<Installed>> {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(fixture!("catalog-installed-v1/structure.json")).unwrap();
    assert_eq!(rows.len(), 4);
    rows.iter()
        .map(|row| {
            let bytes = serde_json::to_vec(&row["reply"]).unwrap();
            crate::wire::projects::kinds::installed_reply(&bytes).unwrap()
        })
        .collect()
}

fn release(name: &str, version: &str) -> Package {
    serde_json::from_value(serde_json::json!({
        "name": name, "kind": "skill", "latest_version": version, "title": "Shared title",
        "summary": "A skill.", "first_party": true, "published_at": "2026-12-06T09:00:00Z"
    }))
    .unwrap()
}

#[test]
fn updates_use_explicit_selections_even_when_a_parent_also_requires_them() {
    let shared = "@cortexkit/b-shared";
    let root = "@cortexkit/a-root";
    let packages = [
        release(shared, "2.0.0"),
        release("@cortexkit/c-leaf", "3.0.0"),
        release(root, "1.0.1"),
        release("@cortexkit/d-other-root", "1.0.0"),
    ];
    let row = |name: &str, version: &str| PackageUpdate {
        name: "Shared title".into(),
        package: name.into(),
        from: "1.0.0".into(),
        to: version.into(),
    };
    for (i, mut list) in inventory().into_iter().enumerate() {
        // The last two readings have both versions of b. The new one is
        // already chosen even while the old one is active here.
        let mut expected = vec![row(root, "1.0.1")];
        if i < 2 {
            expected.insert(0, row(shared, "2.0.0"));
        }
        for _ in 0..2 {
            assert_eq!(
                selected_updates(&packages, &list),
                Section::Known(expected.clone()),
                "read {i}"
            );
            list.reverse();
        }
    }
}

#[test]
fn a_missing_selection_report_or_ambiguous_pin_does_not_claim_up_to_date() {
    let packages = [release("@cortexkit/a-root", "2.0.0")];
    assert_eq!(selected_updates(&packages, &[]), Section::Known(vec![]));
    let mut list = inventory().remove(1);
    let original = list[0].clone();
    assert_eq!(original.name, packages[0].name);
    for row in &mut list {
        row.selection.selected = None;
        row.selection.required_by = None;
    }
    assert_eq!(selected_updates(&packages, &list), Section::Unavailable);
    let mut changed = original.clone();
    changed.kind = "persona".into();
    assert_eq!(
        selected_updates(&packages, &[changed]),
        Section::Unavailable
    );
    assert_eq!(
        selected_updates(&packages, &[original.clone(), original.clone()]),
        Section::Unavailable
    );
    let mut removed = original;
    removed.local = Local::Previous;
    removed.selection.selected = None;
    assert_eq!(
        selected_updates(&packages, &[removed]),
        Section::Known(vec![])
    );
}

#[test]
fn newer_versions_compare_by_their_numbers() {
    assert!(newer("1.0.0", "1.1.0"));
    assert!(newer("1.9.0", "1.10.0"));
    assert!(!newer("1.1.0", "1.0.0"));
    assert!(!newer("1.0.0", "1.0.0"));
    assert!(newer("abc", "abd"));
}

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

/// Every kind the catalog lists can be updated from the app, through the
/// same review an install has; a memory pack only when it is for projects,
/// and never a kind the app doesn't know.
#[test]
fn each_kind_the_catalog_lists_can_be_reviewed_for_an_update() {
    let package = |kind: &str, role: Option<&str>| -> Package {
        let mut row = serde_json::json!({
            "name": "@cortexkit/thing", "kind": kind, "latest_version": "1.1.0",
            "summary": "A package.", "first_party": true,
            "published_at": "2026-12-06T09:00:00Z",
        });
        if let Some(role) = role {
            row["memory"] = serde_json::json!({"role": role, "serves": []});
        }
        serde_json::from_value(row).unwrap()
    };
    for kind in ["skill", "flow", "persona", "plugin", "ability"] {
        assert!(can_review(&package(kind, None)), "{kind}");
    }
    assert!(can_review(&package("memory-profile", Some("project"))));
    assert!(!can_review(&package("memory-profile", Some("person"))));
    assert!(!can_review(&package("memory-profile", None)));
    assert!(!can_review(&package("something-new", None)));
}
