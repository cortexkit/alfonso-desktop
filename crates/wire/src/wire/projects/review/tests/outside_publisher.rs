//! `outside-publisher.json`: a package CortexKit certifies that depends on a
//! package from another publisher. Only the certified package is first
//! party; its dependency keeps its own publisher.

use super::*;

#[test]
fn only_the_certified_package_is_first_party() {
    let recording = recording(
        "outside-publisher.json",
        fixture!("catalog-review-v2/outside-publisher.json"),
        &[("prepare", Use::Built)],
    );
    let review = prepared(
        "prepare",
        recording.sent(
            "prepare",
            &prepare(
                Change::Add {
                    name: "@cortexkit/alpha-skill",
                    version: "1.0.0",
                },
                None,
            ),
        ),
    );
    assert!(review.complete);
    let publishers: Vec<_> = review
        .packages
        .iter()
        .map(|one| {
            (
                one.name.as_str(),
                one.version.as_str(),
                one.status.clone(),
                one.parents.clone(),
                one.publisher.as_ref().unwrap().scope.as_str(),
                one.publisher.as_ref().unwrap().first_party,
            )
        })
        .collect();
    assert_eq!(
        publishers,
        [
            (
                "@cortexkit/alpha-skill",
                "1.0.0",
                PackageStatus::Added,
                vec![],
                "@cortexkit",
                Some(true)
            ),
            (
                "@example/hello-skill",
                "1.0.0",
                PackageStatus::Added,
                vec!["@cortexkit/alpha-skill".to_owned()],
                "@example",
                None
            ),
        ]
    );
    assert!(review.packages[0].publisher.as_ref().unwrap().first_party());
    assert!(!review.packages[1].publisher.as_ref().unwrap().first_party());
    let [section] = review.sections.as_slice() else {
        panic!("one section: {:?}", review.sections);
    };
    assert!(matches!(&section.body, SectionBody::Text { packages, .. } if packages.len() == 2));
    recording.done();
}
