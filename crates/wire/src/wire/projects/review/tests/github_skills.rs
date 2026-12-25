//! `hire-github-skills.json`: a persona whose two skills are pinned to a
//! commit on GitHub. Their rows have a source in place of a publisher.

use serde_json::json;

use super::*;

const HIRES: &str = "catalog.hire_prepare belongs to Agent Coordination; the app never sends it";
const PROPOSED: &str = "the proposal's review id comes from a prepare the app never sends";

fn recorded() -> Recording {
    recording(
        "hire-github-skills.json",
        fixture!("catalog-review-v2/hire-github-skills.json"),
        &[
            ("fonso-hire-prepare", Use::Excluded(HIRES)),
            ("fonso-hire-review-get", Use::DecodeOnly(PROPOSED)),
            ("person-hire-prepare", Use::Excluded(HIRES)),
            ("person-hire-review-get", Use::DecodeOnly(PROPOSED)),
        ],
    )
}

#[test]
fn a_skill_on_github_reads_without_a_publisher() {
    let recording = recorded();
    for case in ["fonso-hire-review-get", "person-hire-review-get"] {
        let review = read(
            case,
            review_reply(Op::CatalogReviewGet, recording.decode_only(case)),
        );
        let rows: Vec<_> = review
            .packages
            .iter()
            .map(|one| {
                let scope = one.publisher.as_ref().map(|one| one.scope.as_str());
                (one.kind.as_str(), one.name.as_str(), scope)
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "persona",
                    "@example/persona-software-head",
                    Some("@example")
                ),
                ("skill", "github:cortexkit/skills#board-usage", None),
                ("skill", "github:cortexkit/skills#release-notes", None),
            ],
            "{case}"
        );
    }
    recording.done();
}

#[test]
fn a_row_without_a_whole_origin_is_not_read() {
    let recording = recorded();
    let reply = recording.decode_only("person-hire-review-get").unwrap();
    recording.decode_only("fonso-hire-review-get").unwrap();
    let whole: Value = serde_json::from_slice(&reply).unwrap();
    let reads = |change: &dyn Fn(&mut Value)| {
        let mut json = whole.clone();
        change(&mut json["result"]["packages"][1]);
        let bytes = serde_json::to_vec(&json).unwrap();
        matches!(
            review_reply(Op::CatalogReviewGet, Ok(bytes)),
            Reply::Read(_)
        )
    };
    assert!(reads(&|_| {}));
    let without = |member: &'static str| {
        move |row: &mut Value| {
            row.as_object_mut().unwrap().remove(member);
        }
    };
    assert!(!reads(&without("source")));
    assert!(!reads(&without("content_sha256")));
    for (member, value) in [
        ("source", json!("elsewhere")),
        ("source", json!(null)),
        ("content_sha256", json!("ab")),
        ("version", json!("1.0.0")),
        ("name", json!("@example/board-usage")),
        ("kind", json!("plugin")),
        (
            "publisher",
            json!({"scope": "@example", "fingerprint": "ab"}),
        ),
    ] {
        assert!(!reads(&|row| row[member] = value.clone()), "{member}");
    }
}
