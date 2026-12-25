//! `update-removed-and-github.json`: updates of a persona that drop a flow or
//! a skill pinned on GitHub, and the move of such a skill to another commit.

use super::*;

const COMMIT: &str = "the app never asks for a commit; a skill moves with what brings it";

#[test]
fn an_update_reads_with_what_it_drops_and_what_it_moves_on_github() {
    let recording = recording(
        "update-removed-and-github.json",
        fixture!("catalog-review-v2/update-removed-and-github.json"),
        &[
            ("phone-update-removes-package", Use::Built),
            ("phone-update-removes-github-skill", Use::Built),
            ("phone-update-moves-github-skill", Use::DecodeOnly(COMMIT)),
        ],
    );
    let prepared = |case: &str, name: &str| {
        let change = Change::Update {
            name,
            version: "1.1.0",
        };
        read(
            case,
            review_reply(
                Op::CatalogReviewPrepare,
                recording.sent(case, &prepare(change, None)),
            ),
        )
    };
    let gone = |review: &Review| -> Vec<(String, String, bool)> {
        review
            .packages
            .iter()
            .filter(|package| package.status == PackageStatus::Removed)
            .map(|package| {
                (
                    package.name.clone(),
                    package.version.clone(),
                    package.publisher.is_some(),
                )
            })
            .collect()
    };
    let flow = prepared("phone-update-removes-package", "@example/persona-cto");
    assert_eq!(
        gone(&flow),
        [("@example/flow-remind-at".into(), "1.0.0".into(), true)]
    );
    let skill = prepared(
        "phone-update-removes-github-skill",
        "@example/persona-software-head",
    );
    assert_eq!(
        gone(&skill),
        [(
            "github:cortexkit/skills#release-notes".into(),
            "fedcba9876543210fedcba9876543210fedcba98".into(),
            false
        )]
    );
    let case = "phone-update-moves-github-skill";
    let moved = read(
        case,
        review_reply(Op::CatalogReviewPrepare, recording.decode_only(case)),
    );
    let (from, to) = (
        "0123456789abcdef0123456789abcdef01234567",
        "89abcdef0123456789abcdef0123456789abcdef",
    );
    assert_eq!(
        moved.change,
        ReviewedChange::Update {
            name: "github:cortexkit/skills#board-usage".into(),
            version: to.into(),
        }
    );
    let row = &moved.update.as_ref().expect("an update").rows[0];
    assert_eq!(
        (row.from.version.as_str(), row.to.version.as_str()),
        (from, to)
    );
    for side in [&row.from, &row.to] {
        assert!(side.archive_sha256.is_none() && side.content_sha256.is_some());
    }
    recording.done();
}
