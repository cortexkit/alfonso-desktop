//! `compare.json`: an update review with its archive rows, compared, and a
//! comparison of a package the review doesn't update.

use super::*;

#[test]
fn an_update_review_compares_the_archives_it_names() {
    let recording = recording(
        "compare.json",
        fixture!("catalog-review-v2/compare.json"),
        &[
            ("prepare-update", Use::Built),
            ("compare", Use::Built),
            ("compare-not-in-review", Use::Built),
        ],
    );
    let review = prepared(
        "prepare-update",
        recording.sent(
            "prepare-update",
            &prepare(
                Change::Update {
                    name: "@example/hello-skill",
                    version: "2.0.0",
                },
                None,
            ),
        ),
    );
    assert_eq!(
        review.change,
        ReviewedChange::Update {
            name: "@example/hello-skill".into(),
            version: "2.0.0".into()
        }
    );
    let [skill] = review.packages.as_slice() else {
        panic!("one package: {:?}", review.packages);
    };
    assert_eq!(
        (skill.status.clone(), skill.from_version.as_deref()),
        (PackageStatus::Updated, Some("1.0.0"))
    );
    assert!(review.sources.is_empty());
    assert!(matches!(
        &review.sections[0].body,
        SectionBody::Text { packages, .. } if packages == &[PackageRef {
            package: "@example/hello-skill".into(),
            version: "2.0.0".into(),
        }]
    ));
    let update = review.update.as_ref().expect("an update review's archives");
    assert_eq!(
        update,
        &Update {
            package: "@example/hello-skill".into(),
            rows: vec![UpdateRow {
                package: "@example/hello-skill".into(),
                from: Archive {
                    version: "1.0.0".into(),
                    archive_sha256: Some(
                        "4b4a3201def8f27c4e238211952187f406edd627ab4e10350de090ec5dcaaa32".into()
                    ),
                    content_sha256: None,
                },
                to: Archive {
                    version: "2.0.0".into(),
                    archive_sha256: Some(
                        "6ff236019b35c504549a2ddb21ce86fcd2cc0beacc4c075a08424ba4d003c41b".into()
                    ),
                    content_sha256: None,
                },
            }],
            truncated: false,
            used_by: vec![],
            used_by_total: 0,
        }
    );

    let comparison = read(
        "compare",
        compare_reply(recording.sent(
            "compare",
            &compare(&review.review_id, &update.rows[0].package),
        )),
    );
    let [file] = comparison.diff.as_slice() else {
        panic!("one file: {:?}", comparison.diff);
    };
    assert_eq!(
        (
            file.path.as_str(),
            file.change.clone(),
            file.old_size,
            file.new_size
        ),
        ("ck.json", DiffChange::Changed, Some(439), Some(439))
    );
    assert_eq!(
        (file.old_sha256.as_deref(), file.new_sha256.as_deref()),
        (
            Some("81d84b53d5522f2ad29aae2a3e84c16a2f7b2e2c9ae63159ca984bb379422186"),
            Some("0fa5783f6b70a88c4ab9b5ab6cb46cda94f611afa94f5a8d8b937ca835a60b03")
        )
    );
    assert!(
        file.text_diff
            .as_deref()
            .unwrap()
            .starts_with("--- a/ck.json\n")
    );
    assert_eq!(
        comparison.diff_sha256,
        "04cf2f5ae0f6109e3e3bce5b0456b3ab8365ec5d677b6ca072c2a069d8a013e6"
    );
    assert!(!comparison.truncated);

    assert_eq!(
        refused(
            "compare-not-in-review",
            compare_reply(recording.sent(
                "compare-not-in-review",
                &compare(&review.review_id, "@cortexkit/alpha-skill"),
            ))
        ),
        Refusal::Code(Code::NotInReview)
    );
    recording.done();
}
