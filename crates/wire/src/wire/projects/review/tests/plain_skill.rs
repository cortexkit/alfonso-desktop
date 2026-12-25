//! `plain-skill.json`: a plain skill with no module facts, prepared and
//! applied on a paired phone, applied again under the same key, and status
//! reads by the review and by a key never sent.

use super::*;

#[test]
fn a_plain_skill_applies_once_and_its_status_reads_by_key() {
    let recording = recording(
        "plain-skill.json",
        fixture!("catalog-review-v2/plain-skill.json"),
        &[
            ("phone-prepare-skill", Use::Built),
            ("phone-apply", Use::Built),
            ("phone-apply-again", Use::Built),
            (
                "phone-status-by-review",
                Use::DecodeOnly(
                    "the app reads a status only by its attempt's request key, never by the review",
                ),
            ),
            ("phone-status-unknown", Use::Built),
        ],
    );
    let review = prepared(
        "phone-prepare-skill",
        recording.sent(
            "phone-prepare-skill",
            &prepare(
                Change::Add {
                    name: "@example/hello-skill",
                    version: "1.0.0",
                },
                None,
            ),
        ),
    );
    assert!(review.complete && review.sources.is_empty());
    assert_eq!(
        review.review_digest.as_str(),
        "1e4dc90ad12f10d6d7e1a116991d0d7f0769e11c51ebac46b2026461e2088b7d"
    );
    let [section] = review.sections.as_slice() else {
        panic!("one section: {:?}", review.sections);
    };
    assert_eq!(
        (section.module_id.as_str(), section.label.as_str()),
        ("prefrontal", "Skills (Agent Coordination)")
    );
    assert!(matches!(&section.body, SectionBody::Text { text, .. }
        if text == "Adds @example/hello-skill to this computer's Fonsos."));

    let apply_request = apply(
        &review.review_id,
        &review.review_digest,
        "skill-apply",
        None,
    );
    let first = read(
        "phone-apply",
        apply_reply(recording.sent("phone-apply", &apply_request)),
    );
    let again = read(
        "phone-apply-again",
        apply_reply(recording.sent("phone-apply-again", &apply_request)),
    );
    assert_eq!(first, again);
    assert_eq!(first.generation, 7);

    assert_eq!(
        recording.request("phone-status-by-review")["params"],
        serde_json::json!({"review_id": "<review-1>"})
    );
    assert_eq!(
        read(
            "phone-status-by-review",
            status_reply(recording.decode_only("phone-status-by-review"))
        ),
        Status::Applied { generation: 7 }
    );
    assert_eq!(
        read(
            "phone-status-unknown",
            status_reply(recording.sent("phone-status-unknown", &status("never-sent")))
        ),
        Status::Unknown
    );
    recording.done();
}
