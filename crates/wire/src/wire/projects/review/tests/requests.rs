//! The requests themselves: which operation each builder sends, that only
//! the apply is a write with the computer's check's deadline, and that a
//! source read always asks for the full length.

use std::time::Duration;

use super::*;
use crate::wire::projects::{is_write, read_options, write_options};

fn handles() -> (ReviewId, SourceRef, ReviewDigest) {
    (
        ReviewId::try_from("<review-1>".to_owned()).unwrap(),
        SourceRef::try_from("<source-1>".to_owned()).unwrap(),
        ReviewDigest::try_from("<review-digest-1>".to_owned()).unwrap(),
    )
}

#[test]
fn each_builder_sends_its_one_operation() {
    let (review, script, digest) = handles();
    let add = Change::Add {
        name: "@example/a",
        version: "1.0.0",
    };
    let built = [
        (prepare(add, None), "catalog.review_prepare"),
        (prepare(add, Some(&review)), "catalog.review_prepare"),
        (get(&review), "catalog.review_get"),
        (source(&review, &script, 0), "catalog.review_source"),
        (compare(&review, "@example/a"), "catalog.review_compare"),
        (apply(&review, &digest, "key", None), "catalog.review_apply"),
        (status("key"), "catalog.review_status"),
    ];
    for (request, method) in built {
        assert_eq!(request.op().name(), method);
        let body: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(body["method"], method);
        assert_eq!(request.op().module(), "entorhinal");
    }
    // An apply carries no selection: no recorded apply sends one.
    let body: Value = serde_json::from_slice(&apply(&review, &digest, "key", None).body()).unwrap();
    assert_eq!(
        body["params"],
        serde_json::json!({
            "request_key": "key", "review_digest": "<review-digest-1>", "review_id": "<review-1>"
        })
    );
}

#[test]
fn a_source_read_always_asks_for_the_full_length() {
    let (review, script, _) = handles();
    // A script of 20,033 bytes: the read at 16,384 still asks for 16,384,
    // not for the 3,649 that remain.
    for offset in [0, 16_384, 20_000, 20_033] {
        let body: Value = serde_json::from_slice(&source(&review, &script, offset).body()).unwrap();
        assert_eq!(
            body["params"],
            serde_json::json!({
                "length": 16_384, "offset": offset,
                "review_id": "<review-1>", "source_ref": "<source-1>",
            }),
            "{offset}"
        );
    }
    assert_eq!(SOURCE_LENGTH, 16_384);
}

#[test]
fn template_text_joins_the_other_accepted_facts_only_on_review_reads() {
    let (review, _, digest) = handles();
    for asked in [get(&review), accepting_growth_text(get(&review))] {
        let accepted = accepting_template_text(accepting_template_text(asked));
        assert_eq!(
            accepted.params()["accepts"],
            serde_json::json!(["flow.growth_text", "flow.template_text"])
        );
    }
    let apply = apply(&review, &digest, "key", None);
    assert_eq!(accepting_template_text(apply.clone()).body(), apply.body());
}

#[test]
fn only_the_apply_is_a_write_and_only_it_waits_for_the_computers_check() {
    let reviews = [
        Op::CatalogReviewPrepare,
        Op::CatalogReviewGet,
        Op::CatalogReviewSource,
        Op::CatalogReviewCompare,
        Op::CatalogReviewApply,
        Op::CatalogReviewStatus,
    ];
    let check = write_options().timeout;
    assert_eq!(check, Duration::from_secs(300));
    for op in reviews {
        let write = op == Op::CatalogReviewApply;
        assert_eq!(is_write(op), write, "{op:?}");
        if !write {
            assert!(read_options(op).timeout < check, "{op:?}");
        }
    }
    // Preparing and comparing gather much, as listing every project does,
    // but never wait for the check.
    for op in [Op::CatalogReviewPrepare, Op::CatalogReviewCompare] {
        assert_eq!(
            read_options(op).timeout,
            read_options(Op::ProjectsEnumerate).timeout,
            "{op:?}"
        );
    }
}
