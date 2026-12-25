//! `cto-pair.json`: the CTO persona with board-tidy (already installed) and
//! remind-at, prepared, read again, board-tidy's 20,033-byte script read in
//! two ranges, applied, its status read, and the installed list after it.

use sha2::{Digest, Sha256};

use super::*;

const NOT_A_RANGE: &str =
    "the request names no offset or length, and every source read the app sends names both";

#[test]
fn the_cto_pair_replays_from_prepare_to_readiness() {
    let recording = recording(
        "cto-pair.json",
        fixture!("catalog-review-v2/cto-pair.json"),
        &[
            ("prepare-cto", Use::Built),
            ("get", Use::Built),
            ("source-first-chunk", Use::Built),
            ("source-last-chunk", Use::Built),
            ("source-unknown", Use::DecodeOnly(NOT_A_RANGE)),
            ("apply", Use::Built),
            ("status", Use::Built),
            ("installed-on-desktop", Use::Built),
        ],
    );
    let review = prepared(
        "prepare-cto",
        recording.sent(
            "prepare-cto",
            &prepare(
                Change::Add {
                    name: "@example/persona-cto",
                    version: "1.0.0",
                },
                None,
            ),
        ),
    );
    assert_eq!(review.review_id.as_str(), "<review-1>");
    assert_eq!(review.review_digest.as_str(), "<review-digest-1>");
    assert_cto(&review);

    let again = read(
        "get",
        review_reply(
            Op::CatalogReviewGet,
            recording.sent("get", &get(&review.review_id)),
        ),
    );
    assert_eq!(again, review);

    // board-tidy's script, in the two ranges the app asks for.
    let declared = &review.sources[0];
    assert_eq!(declared.source_ref.as_str(), "<source-1>");
    let first = read(
        "source-first-chunk",
        source_reply(recording.sent(
            "source-first-chunk",
            &source(&review.review_id, &declared.source_ref, 0),
        )),
    );
    let last = read(
        "source-last-chunk",
        source_reply(recording.sent(
            "source-last-chunk",
            &source(&review.review_id, &declared.source_ref, 16_384),
        )),
    );
    assert_eq!(
        (
            first.offset,
            first.bytes.len(),
            last.offset,
            last.bytes.len()
        ),
        (0, 16_384, 16_384, 3_649)
    );
    for chunk in [&first, &last] {
        assert_eq!(
            (chunk.total, chunk.sha256.as_str(), chunk.language.as_str()),
            (20_033, declared.sha256.as_str(), "javascript")
        );
    }
    let script = [first.bytes, last.bytes].concat();
    assert_eq!(script.len() as u64, declared.bytes);
    assert_eq!(hex::encode(Sha256::digest(&script)), declared.sha256);

    let unknown = recording.request("source-unknown");
    assert!(unknown["params"].get("offset").is_none() && unknown["params"].get("length").is_none());
    assert_eq!(
        refused(
            "source-unknown",
            source_reply(recording.decode_only("source-unknown"))
        ),
        Refusal::Code(Code::SourceUnknown)
    );

    let applied = read(
        "apply",
        apply_reply(recording.sent(
            "apply",
            &apply(&review.review_id, &review.review_digest, "cto-apply", None),
        )),
    );
    assert_eq!(applied.generation, 8);
    assert_eq!(
        applied.pin_digest,
        "16097f07cafcb54554c9812c042e842142a328d367c506d48481e51f58ad0d12"
    );
    assert_eq!(
        read(
            "status",
            status_reply(recording.sent("status", &status("cto-apply")))
        ),
        Status::Applied { generation: 8 }
    );

    // The installed list is its own read: board-tidy, already installed, is
    // ready; the new packages wait for their modules.
    let Ok(bytes) = recording.sent(
        "installed-on-desktop",
        &crate::wire::projects::kinds::installed(),
    ) else {
        panic!("installed-on-desktop: a refusal");
    };
    let rows = super::super::readiness(&bytes).unwrap().rows;
    let here: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.name.as_str(),
                row.version.as_str(),
                row.pinned,
                row.here.clone(),
                row.waiting_for.clone(),
            )
        })
        .collect();
    let both = Some(vec!["basal".to_owned(), "prefrontal".to_owned()]);
    assert_eq!(
        here,
        [
            (
                "@example/flow-board-tidy",
                "1.0.0",
                Some(true),
                Here::Active,
                None
            ),
            (
                "@example/flow-remind-at",
                "1.0.0",
                Some(true),
                Here::Waiting,
                both.clone()
            ),
            (
                "@example/persona-cto",
                "1.0.0",
                Some(true),
                Here::Waiting,
                both
            ),
        ]
    );
    recording.done();
}

/// Every fact of the CTO review, as the review rules need them.
pub(super) fn assert_cto(review: &Review) {
    assert!(review.complete);
    assert_eq!(
        review.change,
        ReviewedChange::Add {
            name: "@example/persona-cto".into(),
            version: Some("1.0.0".into())
        }
    );
    assert_eq!(
        (
            review.subject.kind.as_str(),
            review.subject.name.as_str(),
            review.subject.version.as_str(),
            review.subject.summary.as_str()
        ),
        (
            "persona",
            "@example/persona-cto",
            "1.0.0",
            "A chief technology officer"
        )
    );
    // The recorded manifest names no title.
    assert_eq!(review.subject.title, None);
    let packages: Vec<_> = review
        .packages
        .iter()
        .map(|one| {
            (
                one.kind.as_str(),
                one.name.as_str(),
                one.version.as_str(),
                one.status.clone(),
                one.from_version.as_deref(),
                one.parents.clone(),
                one.publisher.as_ref().unwrap().scope.as_str(),
                one.publisher.as_ref().unwrap().first_party,
            )
        })
        .collect();
    let cto = vec!["@example/persona-cto".to_owned()];
    assert_eq!(
        packages,
        [
            (
                "flow",
                "@example/flow-board-tidy",
                "1.0.0",
                PackageStatus::Present,
                None,
                cto.clone(),
                "@example",
                None
            ),
            (
                "flow",
                "@example/flow-remind-at",
                "1.0.0",
                PackageStatus::Added,
                None,
                cto,
                "@example",
                None
            ),
            (
                "persona",
                "@example/persona-cto",
                "1.0.0",
                PackageStatus::Added,
                None,
                vec![],
                "@example",
                None
            ),
        ]
    );
    assert!(
        review
            .packages
            .iter()
            .filter_map(|one| one.publisher.as_ref())
            .all(|publisher| !publisher.first_party()
                && publisher.fingerprint
                    == "e59aba440dbdcfead40e3951057f266b2319ba945125a5d551c369b8daa2423d")
    );

    let [flows, personas] = review.sections.as_slice() else {
        panic!("two sections: {:?}", review.sections);
    };
    assert_eq!(
        (flows.module_id.as_str(), flows.label.as_str()),
        ("basal", "Flows (Automations)")
    );
    let facts = facts(flows);
    let tidy = flow(&facts[0]);
    assert_eq!(
        (
            facts[0].package.as_str(),
            facts[0].version.as_str(),
            facts[0].status.as_deref().unwrap()
        ),
        ("@example/flow-board-tidy", "1.0.0", "present")
    );
    assert_eq!(tidy.title, "Flow board-tidy");
    assert_eq!(tidy.purpose, "Keep the project board tidy.");
    assert_eq!(
        tidy.explanation,
        "Runs on a schedule and changes only the project board."
    );
    assert_eq!(tidy.runs, "Every weekday at 9 a.m.");
    assert_eq!(tidy.can_read, ["Project board"]);
    assert!(tidy.can_change.is_empty() && tidy.extra.is_empty() && tidy.warnings.is_empty());
    assert_eq!(tidy.update, None);
    assert_eq!(
        (
            tidy.source.source_ref.as_str(),
            tidy.source.bytes,
            tidy.source.language.as_str()
        ),
        ("<source-1>", 20_033, "javascript")
    );
    assert_eq!(
        (
            facts[1].package.as_str(),
            facts[1].status.as_deref().unwrap(),
            flow(&facts[1]).source.source_ref.as_str(),
            flow(&facts[1]).source.bytes
        ),
        ("@example/flow-remind-at", "added", "<source-2>", 75)
    );
    assert_eq!(
        personas.body,
        SectionBody::Text {
            // This text comes from the recorded service, not Desktop's labels.
            text: "Adds @example/persona-cto to this computer's Fonsos.".into(),
            packages: vec![PackageRef {
                package: "@example/persona-cto".into(),
                version: "1.0.0".into()
            }],
        }
    );
    assert_eq!(personas.label, "Personas (Agent Coordination)");

    let sources: Vec<_> = review
        .sources
        .iter()
        .map(|one| {
            (
                one.source_ref.as_str(),
                one.package.as_str(),
                one.version.as_str(),
                one.bytes,
                one.language.as_str(),
                one.sha256.as_str(),
            )
        })
        .collect();
    assert_eq!(
        sources,
        [
            (
                "<source-1>",
                "@example/flow-board-tidy",
                "1.0.0",
                20_033,
                "javascript",
                "24c0034600c59abbf747a307e16e975f19fc93f02a0b0e0753d482361864f23c"
            ),
            (
                "<source-2>",
                "@example/flow-remind-at",
                "1.0.0",
                75,
                "javascript",
                "7a1f0c709de7f790120bdc31f99eadd20eef2e225d41685e5af14872c14a360c"
            ),
        ]
    );
    assert_eq!(
        (review.update.as_ref(), review.requested_by.as_ref()),
        (None, None)
    );
}
