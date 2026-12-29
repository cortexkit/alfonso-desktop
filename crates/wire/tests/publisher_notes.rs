use alfonso_wire::wire::{
    Op,
    projects::review::{self, Reply},
};
use serde_json::Value;

fn replies() -> Vec<Value> {
    serde_json::from_slice(include_bytes!(
        "../../../fixtures/catalog-review-v2/review-changelog.json"
    ))
    .unwrap()
}

#[test]
fn opting_in_changes_only_the_display_of_the_review() {
    let rows = replies();
    assert_eq!(rows.len(), 7);
    let mut read = Vec::new();
    for row in &rows {
        let name = row["case"].as_str().unwrap();
        let op = if name.starts_with("get-") {
            Op::CatalogReviewGet
        } else {
            Op::CatalogReviewPrepare
        };
        let bytes = row["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
        let Reply::Read(review) = review::review_reply(op, Ok(bytes)) else {
            panic!("{name} failed to decode")
        };
        let mut notes = review.packages.iter().filter_map(|p| p.changelog.as_ref());
        match name {
            "prepare-update-with-changelog" | "get-with-changelog" => {
                let dependency = notes.next().unwrap();
                assert_eq!(
                    dependency.entries[0].changes,
                    ["Preserve list indentation."]
                );
                assert!(!dependency.earlier_missing);
                let root = notes.next().unwrap();
                assert!(root.earlier_missing);
                assert_eq!(
                    root.entries
                        .iter()
                        .map(|one| one.version.as_str())
                        .collect::<Vec<_>>(),
                    ["1.0.3", "1.0.2"]
                );
            }
            "prepare-install-with-changelog" => {
                let log = notes.next().unwrap();
                assert_eq!(log.entries.len(), 1);
                assert_eq!(log.entries[0].version, "1.0.3");
                assert!(!log.earlier_missing);
            }
            "get-without-changelog"
            | "prepare-update-without-changelog"
            | "prepare-update-malformed-changelog-ignored"
            | "prepare-update-legacy-body-ref-ignored" => {}
            _ => panic!("unknown case: {name}"),
        }
        assert!(notes.next().is_none(), "{name}");
        read.push(review);
    }
    assert_eq!(read[0], read[2]);
    assert_eq!(read[0].review_id, read[1].review_id);
    assert_eq!(read[0].review_digest, read[1].review_digest);
    assert_eq!(read[0].review_digest, read[3].review_digest);
}

#[test]
fn a_note_for_the_wrong_release_is_not_shown_under_the_target_version() {
    let mut review: Value =
        serde_json::from_str(replies()[0]["reply_bytes"].as_str().unwrap()).unwrap();
    review["result"]["packages"][0]["changelog"]["entries"][0]["version"] = "1.0.4".into();
    assert!(matches!(
        review::review_reply(
            Op::CatalogReviewPrepare,
            Ok(serde_json::to_vec(&review).unwrap())
        ),
        Reply::Unreadable(_)
    ));
}
