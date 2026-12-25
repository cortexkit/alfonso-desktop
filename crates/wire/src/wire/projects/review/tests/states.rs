//! `states.json`: replacing a review while its apply waits, a review that
//! couldn't check every package, an update review replaced and then
//! expired (its script and comparison refused either way), and an apply
//! whose reply was lost, read back by status and by a retry under the same
//! key.

use super::*;

const NOT_A_RANGE: &str =
    "the request names no offset or length, and every source read the app sends names both";

#[test]
fn applying_replacing_and_expiring_reviews_replay_as_recorded() {
    let recording = recording(
        "states.json",
        fixture!("catalog-review-v2/states.json"),
        &[
            ("phone-prepare", Use::Built),
            ("replace-while-applying", Use::Built),
            ("pending-apply-commits", Use::Built),
            ("prepare-without-flow-consumer", Use::Built),
            ("apply-incomplete", Use::Built),
            ("prepare-update", Use::Built),
            ("replace-update", Use::Built),
            ("source-replaced", Use::DecodeOnly(NOT_A_RANGE)),
            ("compare-replaced", Use::Built),
            ("source-expired", Use::DecodeOnly(NOT_A_RANGE)),
            ("compare-expired", Use::Built),
            ("prepare-lost-reply", Use::Built),
            ("apply-reply-lost", Use::Built),
            ("status-after-lost-reply", Use::Built),
            ("retry-after-lost-reply", Use::Built),
        ],
    );
    let skill = Change::Add {
        name: "@example/hello-skill",
        version: "1.0.0",
    };
    let pending = prepared(
        "phone-prepare",
        recording.sent("phone-prepare", &prepare(skill, None)),
    );
    assert_eq!(
        refused(
            "replace-while-applying",
            review_reply(
                Op::CatalogReviewPrepare,
                recording.sent(
                    "replace-while-applying",
                    &prepare(skill, Some(&pending.review_id)),
                )
            )
        ),
        Refusal::Code(Code::ReviewApplying)
    );
    assert_eq!(
        read(
            "pending-apply-commits",
            apply_reply(recording.sent(
                "pending-apply-commits",
                &apply(
                    &pending.review_id,
                    &pending.review_digest,
                    "pending-replacement",
                    None
                ),
            ))
        )
        .generation,
        7
    );

    // Without Automations, the flow's review is incomplete and has no
    // sections, names the flow as having no module to run it, and applying
    // it is refused with the same list.
    let incomplete = prepared(
        "prepare-without-flow-consumer",
        recording.sent(
            "prepare-without-flow-consumer",
            &prepare(
                Change::Add {
                    name: "@example/flow-board-tidy",
                    version: "1.0.0",
                },
                None,
            ),
        ),
    );
    assert!(!incomplete.complete);
    assert!(incomplete.sections.is_empty() && incomplete.sources.is_empty());
    assert_eq!(incomplete.packages[0].status, PackageStatus::Added);
    let no_consumer = vec![Incomplete {
        package: "@example/flow-board-tidy".into(),
        version: "1.0.0".into(),
        module_id: None,
        code: IncompleteCode::NoConsumer,
    }];
    assert_eq!(incomplete.incomplete, no_consumer);
    assert_eq!(
        refused(
            "apply-incomplete",
            apply_reply(recording.sent(
                "apply-incomplete",
                &apply(
                    &incomplete.review_id,
                    &incomplete.review_digest,
                    "incomplete",
                    None
                ),
            ))
        ),
        Refusal::ReviewIncomplete(no_consumer)
    );

    // The recorded update review: the package's fleet status says it is
    // updated from 1.0.0, while Automations' own fact calls the flow added
    // at its revision 1. Both are kept as sent.
    let tidy_update = Change::Update {
        name: "@example/flow-board-tidy",
        version: "2.0.0",
    };
    let update = prepared(
        "prepare-update",
        recording.sent("prepare-update", &prepare(tidy_update, None)),
    );
    assert_eq!(update.review_id.as_str(), "<review-3>");
    assert_eq!(update.review_digest.as_str(), "<review-digest-1>");
    assert_eq!(
        (
            update.packages[0].status.clone(),
            update.packages[0].from_version.as_deref()
        ),
        (PackageStatus::Updated, Some("1.0.0"))
    );
    let fact = &facts(&update.sections[0])[0];
    assert_eq!(
        (fact.status.as_deref().unwrap(), fact.version.as_str()),
        ("added", "2.0.0")
    );
    assert_eq!(
        flow(fact).update,
        Some(FlowUpdate {
            access: None,
            from_version: 1,
            rows: vec![],
            changes: None
        })
    );
    let row = &update.update.as_ref().expect("archives").rows[0];
    assert_eq!(
        (row.from.version.as_str(), row.to.version.as_str()),
        ("1.0.0", "2.0.0")
    );

    let replacement = prepared(
        "replace-update",
        recording.sent(
            "replace-update",
            &prepare(tidy_update, Some(&update.review_id)),
        ),
    );
    assert_eq!(replacement.review_id.as_str(), "<review-4>");

    // The replaced review's script and comparison are refused, naming the
    // replacement.
    assert_eq!(
        recording.request("source-replaced")["params"],
        serde_json::json!({"review_id": "<review-3>", "source_ref": "<source-1>"})
    );
    let by_replacement = Refusal::ReviewReplaced(Ok(replacement.review_id.clone()));
    assert_eq!(
        refused(
            "source-replaced",
            source_reply(recording.decode_only("source-replaced"))
        ),
        by_replacement
    );
    assert_eq!(
        refused(
            "compare-replaced",
            compare_reply(recording.sent(
                "compare-replaced",
                &compare(&update.review_id, &row.package),
            ))
        ),
        by_replacement
    );
    assert_eq!(
        recording.request("source-expired")["params"],
        serde_json::json!({"review_id": "<review-4>", "source_ref": "<source-2>"})
    );
    assert_eq!(
        refused(
            "source-expired",
            source_reply(recording.decode_only("source-expired"))
        ),
        Refusal::Code(Code::ReviewExpired)
    );
    assert_eq!(
        refused(
            "compare-expired",
            compare_reply(recording.sent(
                "compare-expired",
                &compare(&replacement.review_id, &row.package),
            ))
        ),
        Refusal::Code(Code::ReviewExpired)
    );

    // An apply whose reply was lost: its status by the same key, and a retry
    // of the same attempt, answer with the first apply's generation.
    let lost = prepared(
        "prepare-lost-reply",
        recording.sent("prepare-lost-reply", &prepare(skill, None)),
    );
    let attempt = apply(&lost.review_id, &lost.review_digest, "lost-reply", None);
    let applied = read(
        "apply-reply-lost",
        apply_reply(recording.sent("apply-reply-lost", &attempt)),
    );
    assert_eq!(
        read(
            "status-after-lost-reply",
            status_reply(recording.sent("status-after-lost-reply", &status("lost-reply")))
        ),
        Status::Applied {
            generation: applied.generation
        }
    );
    assert_eq!(
        read(
            "retry-after-lost-reply",
            apply_reply(recording.sent("retry-after-lost-reply", &attempt))
        ),
        applied
    );
    recording.done();
}
