//! `hire.json`: a review Agent Coordination prepared for a hiring proposal.
//! The app can read it, and its apply as an install is refused; the hiring
//! requests themselves are Agent Coordination's.

use super::*;

const AGENT_COORDINATION: &str =
    "catalog.hire_prepare and agent.create belong to Agent Coordination; the app never sends them";

#[test]
fn a_proposals_review_reads_but_is_never_applied_as_an_install() {
    let recording = recording(
        "hire.json",
        fixture!("catalog-review-v2/hire.json"),
        &[
            ("hire-prepare", Use::Excluded(AGENT_COORDINATION)),
            ("apply-proposal-review", Use::Built),
            ("app-reads-proposal-review", Use::Built),
            ("create-wrong-requester", Use::Excluded(AGENT_COORDINATION)),
            ("create-with-review", Use::Excluded(AGENT_COORDINATION)),
            ("hire-prepare-workspace", Use::Excluded(AGENT_COORDINATION)),
            (
                "create-workspace-head-with-review",
                Use::Excluded(AGENT_COORDINATION),
            ),
        ],
    );
    // The proposal's review id comes from Agent Coordination's prepare,
    // which the app never sends: here, the recording's placeholder for it.
    let proposal = ReviewId::try_from("<review-1>".to_owned()).unwrap();
    let review = read(
        "app-reads-proposal-review",
        review_reply(
            Op::CatalogReviewGet,
            recording.sent("app-reads-proposal-review", &get(&proposal)),
        ),
    );
    assert_eq!(review.review_id, proposal);
    assert_eq!(
        review.requested_by,
        Some(RequestedBy {
            agent_id: "agent_5f00000000000009".into()
        })
    );
    // The proposal adds its root without naming the version; the package
    // rows name it.
    assert_eq!(
        review.change,
        ReviewedChange::Add {
            name: "@example/persona-cto".into(),
            version: None
        }
    );
    assert!(
        review
            .packages
            .iter()
            .all(|one| one.version == "1.0.0" && one.status == PackageStatus::Added)
    );
    assert_eq!(
        refused(
            "apply-proposal-review",
            apply_reply(recording.sent(
                "apply-proposal-review",
                &apply(&review.review_id, &review.review_digest, "standalone", None),
            ))
        ),
        Refusal::Code(Code::ReviewBoundToProposal)
    );
    recording.done();
}
