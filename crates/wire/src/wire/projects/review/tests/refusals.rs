//! `refusals.json`: a review that changed after it was read (with the
//! current review in the refusal), its status, the same reply for the same
//! key, a replaced review, a request key used for another review, the
//! refusals of a prepare, replacing a review, a script that no longer
//! matches, and an expired review.

use super::*;

#[test]
fn each_refusal_reads_as_its_code_with_the_detail_it_carries() {
    let recording = recording(
        "refusals.json",
        fixture!("catalog-review-v2/refusals.json"),
        &[
            ("prepare-flow", Use::Built),
            ("apply-changed", Use::Built),
            ("status-changed", Use::Built),
            ("apply-changed-again", Use::Built),
            ("apply-replaced", Use::Built),
            ("request-key-conflict", Use::Built),
            ("prepare-wrong-script", Use::Built),
            ("prepare-too-large", Use::Built),
            ("prepare-old-flow-consumer", Use::Built),
            ("prepare-first", Use::Built),
            ("prepare-replacement", Use::Built),
            ("prepare-replace-race", Use::Built),
            ("prepare-replace-mismatch", Use::Built),
            ("apply-replaced-first", Use::Built),
            (
                "source-mismatch",
                Use::DecodeOnly(
                    "the request names no offset or length, and every source read the app sends names both",
                ),
            ),
            ("apply-expired", Use::Built),
        ],
    );
    let remind_at = Change::Add {
        name: "@example/flow-remind-at",
        version: "1.0.0",
    };
    let board_tidy = Change::Add {
        name: "@example/flow-board-tidy",
        version: "1.0.0",
    };
    let first = prepared(
        "prepare-flow",
        recording.sent("prepare-flow", &prepare(remind_at, None)),
    );
    let warnings = |review: &Review| flow(&facts(&review.sections[0])[0]).warnings.clone();
    assert!(warnings(&first).is_empty());

    // The review changed: the refusal carries the current review, with the
    // new warning and a new digest.
    let changed_apply = apply(&first.review_id, &first.review_digest, "changed", None);
    let Refusal::ReviewChanged(Ok(current)) = refused(
        "apply-changed",
        apply_reply(recording.sent("apply-changed", &changed_apply)),
    ) else {
        panic!("apply-changed: not a changed review");
    };
    assert_eq!(current.review_id.as_str(), "<review-2>");
    assert_eq!(
        current.review_digest.as_str(),
        "dff8dad02c213da7e3348317f3dd72ea994971d861a43f80397aa743216205ab"
    );
    assert_ne!(current.review_digest, first.review_digest);
    assert_eq!(warnings(&current), ["Now also posts to the team channel."]);
    assert_eq!(current.change, first.change);
    assert_eq!(current.sources[0].source_ref.as_str(), "<source-2>");

    assert_eq!(
        read(
            "status-changed",
            status_reply(recording.sent("status-changed", &status("changed")))
        ),
        Status::Refused(Code::ReviewChanged)
    );
    let again = refused(
        "apply-changed-again",
        apply_reply(recording.sent("apply-changed-again", &changed_apply)),
    );
    assert_eq!(again, Refusal::ReviewChanged(Ok(current.clone())));
    assert_eq!(again.code(), Code::ReviewChanged);

    assert_eq!(
        refused(
            "apply-replaced",
            apply_reply(recording.sent(
                "apply-replaced",
                &apply(&first.review_id, &first.review_digest, "replaced", None),
            ))
        ),
        Refusal::ReviewReplaced(Ok(current.review_id.clone()))
    );
    assert_eq!(
        refused(
            "request-key-conflict",
            apply_reply(recording.sent(
                "request-key-conflict",
                &apply(&current.review_id, &current.review_digest, "changed", None),
            ))
        ),
        Refusal::Code(Code::RequestKeyConflict)
    );

    for (case, code) in [
        ("prepare-wrong-script", Code::ConsumerContractViolation),
        ("prepare-too-large", Code::ReviewTooLarge),
        ("prepare-old-flow-consumer", Code::ConsumerUnavailable),
    ] {
        assert_eq!(
            refused(
                case,
                review_reply(
                    Op::CatalogReviewPrepare,
                    recording.sent(case, &prepare(board_tidy, None))
                )
            ),
            Refusal::Code(code),
            "{case}"
        );
    }

    let replaced = prepared(
        "prepare-first",
        recording.sent("prepare-first", &prepare(board_tidy, None)),
    );
    assert_eq!(replaced.review_id.as_str(), "<review-3>");
    let replacement = prepared(
        "prepare-replacement",
        recording.sent(
            "prepare-replacement",
            &prepare(board_tidy, Some(&replaced.review_id)),
        ),
    );
    assert_eq!(replacement.review_id.as_str(), "<review-4>");
    assert_eq!(
        refused(
            "prepare-replace-race",
            review_reply(
                Op::CatalogReviewPrepare,
                recording.sent(
                    "prepare-replace-race",
                    &prepare(board_tidy, Some(&replaced.review_id)),
                )
            )
        ),
        Refusal::ReviewReplaced(Ok(replacement.review_id.clone()))
    );
    assert_eq!(
        refused(
            "prepare-replace-mismatch",
            review_reply(
                Op::CatalogReviewPrepare,
                recording.sent(
                    "prepare-replace-mismatch",
                    &prepare(remind_at, Some(&replacement.review_id)),
                )
            )
        ),
        Refusal::Code(Code::ReplaceMismatch)
    );
    assert_eq!(
        refused(
            "apply-replaced-first",
            apply_reply(recording.sent(
                "apply-replaced-first",
                &apply(&replaced.review_id, &replaced.review_digest, "first", None),
            ))
        ),
        Refusal::ReviewReplaced(Ok(replacement.review_id.clone()))
    );

    let mismatch = recording.request("source-mismatch");
    assert_eq!(
        mismatch["params"],
        serde_json::json!({"review_id": "<review-4>", "source_ref": "<source-4>"})
    );
    assert_eq!(
        replacement.sources[0].source_ref.as_str(),
        "<source-4>",
        "the script the refusal names is the replacement's"
    );
    assert_eq!(
        refused(
            "source-mismatch",
            source_reply(recording.decode_only("source-mismatch"))
        ),
        Refusal::Code(Code::SourceMismatch)
    );
    assert_eq!(
        refused(
            "apply-expired",
            apply_reply(recording.sent(
                "apply-expired",
                &apply(
                    &replacement.review_id,
                    &replacement.review_digest,
                    "expired",
                    None
                ),
            ))
        ),
        Refusal::Code(Code::ReviewExpired)
    );
    recording.done();
}
