//! The installer's recorded updates of Linear from its `/sse` address to
//! `/mcp` (`fixtures/catalog-consumer-replaces-v1/`): the installer pins the
//! replaced version, Service Connections compares the two packages, and the
//! review carries a changed address with the sign-in bound to it. When the
//! replaced package can't be read, the review is refused and may be asked
//! again; an answer that leaves out the update breaks the review's rules.

use super::*;

const UPDATE: &str = fixture!("catalog-consumer-replaces-v1/phone-update.json");
const UNAVAILABLE: &str =
    fixture!("catalog-consumer-replaces-v1/phone-replaced-package-unavailable.json");
const NULL_UPDATE: &str = fixture!("catalog-consumer-replaces-v1/null-update.json");

/// The address and its sign-in, both moving from `/sse` to `/mcp`.
fn moved_with_its_sign_in(review: &Review) {
    let plugin = connector(only_fact(review));
    let update = plugin.update.as_ref().unwrap();
    let (old, new) = ("https://mcp.linear.app/sse", "https://mcp.linear.app/mcp");
    let need = |resource: &str| FactNeed {
        provider: "mcp".into(),
        resource: Some(resource.into()),
    };
    assert!(!update.keeps_access);
    assert_eq!(
        update.rows,
        [
            AccessRow::Listed(AccessChange {
                label: "url".into(),
                before: old.into(),
                after: new.into(),
                change: "changed".into(),
            }),
            AccessRow::ChangedSignIn {
                before: need(old),
                after: need(new),
            },
        ]
    );
    assert_eq!(plugin.needs, [need(new)]);
    assert_eq!(review.needs.len(), 1);
    assert_eq!(review.needs[0].resource.as_deref(), Some(new));
}

#[test]
fn an_update_with_its_replaced_version_reads_and_applies() {
    let recording = recording(
        "phone-update.json",
        UPDATE,
        &[
            ("phone-prepare", Use::Built),
            ("phone-apply", Use::Built),
            ("phone-status", Use::Built),
        ],
    );
    let review = prepared_as_recorded(&recording, "phone-prepare");
    moved_with_its_sign_in(&review);
    let key = "phone-update-replaces";
    let request = apply(&review.review_id, &review.review_digest, key, None);
    let applied = read(
        "phone-apply",
        apply_reply(recording.sent("phone-apply", &request)),
    );
    assert_eq!(applied.generation, 8);
    assert_eq!(
        read(
            "phone-status",
            status_reply(recording.sent("phone-status", &status(key)))
        ),
        Status::Applied { generation: 8 }
    );
    recording.done();
}

#[test]
fn a_replaced_package_that_cant_be_read_refuses_and_a_fresh_review_applies() {
    let recording = recording(
        "phone-replaced-package-unavailable.json",
        UNAVAILABLE,
        &[
            ("phone-prepare-refused", Use::Built),
            ("phone-replacement-prepare-before-refusal", Use::Built),
            ("phone-replacement-apply-unavailable", Use::Built),
            ("phone-replacement-status-refused", Use::Built),
            ("phone-replacement-prepare-after-refusal", Use::Built),
            ("phone-replacement-apply-new-key", Use::Built),
            ("phone-replacement-status-applied", Use::Built),
            ("phone-plain-prepare-before-refusal", Use::Built),
            ("phone-plain-apply-unavailable", Use::Built),
            ("phone-plain-status-refused", Use::Built),
            ("phone-plain-prepare-after-refusal", Use::Built),
            ("phone-plain-apply-new-key", Use::Built),
            ("phone-plain-status-applied", Use::Built),
        ],
    );
    let linear = Change::Update {
        name: "@cortexkit/plugin-linear",
        version: "2.0.0",
    };
    let unavailable = Refusal::Code(Code::ConsumerUnavailable);
    let case = "phone-prepare-refused";
    assert_eq!(
        refused(
            case,
            review_reply(
                Op::CatalogReviewPrepare,
                recording.sent(case, &prepare(linear, None))
            )
        ),
        unavailable
    );
    for (way, replaces) in [("replacement", true), ("plain", false)] {
        let case = format!("phone-{way}-prepare-before-refusal");
        let first = prepared(&case, recording.sent(&case, &prepare(linear, None)));
        moved_with_its_sign_in(&first);
        let refused_key = format!("phone-{way}-refused-key");
        let case = format!("phone-{way}-apply-unavailable");
        let request = apply(&first.review_id, &first.review_digest, &refused_key, None);
        assert_eq!(
            refused(&case, apply_reply(recording.sent(&case, &request))),
            unavailable
        );
        let case = format!("phone-{way}-status-refused");
        assert_eq!(
            read(
                &case,
                status_reply(recording.sent(&case, &status(&refused_key)))
            ),
            Status::Refused(Code::ConsumerUnavailable)
        );
        // A fresh review, named as replacing the refused one or not.
        let case = format!("phone-{way}-prepare-after-refusal");
        let named = replaces.then_some(&first.review_id);
        let fresh = prepared(&case, recording.sent(&case, &prepare(linear, named)));
        moved_with_its_sign_in(&fresh);
        let fresh_key = format!("phone-{way}-fresh-key");
        let case = format!("phone-{way}-apply-new-key");
        let request = apply(&fresh.review_id, &fresh.review_digest, &fresh_key, None);
        assert_eq!(
            read(&case, apply_reply(recording.sent(&case, &request))).generation,
            8
        );
        let case = format!("phone-{way}-status-applied");
        assert_eq!(
            read(
                &case,
                status_reply(recording.sent(&case, &status(&fresh_key)))
            ),
            Status::Applied { generation: 8 }
        );
    }
    recording.done();
}

/// Service Connections' answer for an update that leaves the update out,
/// which reads as a first install of Linear needing its MCP sign-in, is
/// refused by the installer as breaking the review's rules.
#[test]
fn an_answer_without_its_update_is_refused_as_breaking_the_rules() {
    let rows: Vec<Value> = serde_json::from_str(NULL_UPDATE).unwrap();
    let [row] = rows.as_slice() else {
        panic!("expected one exchange");
    };
    let refusal: subc_protocol::ErrorBody =
        serde_json::from_str(row["review_refusal_bytes"].as_str().unwrap()).unwrap();
    assert_eq!(
        Refusal::read(&refusal),
        Refusal::Code(Code::ConsumerContractViolation)
    );
    let reply: Value = serde_json::from_str(row["consumer_reply_bytes"].as_str().unwrap()).unwrap();
    let fact: Fact = serde_json::from_value(reply["result"]["facts"][0].clone()).unwrap();
    let plugin = connector(&fact);
    assert!(plugin.update.is_none());
    assert_eq!(
        plugin.needs,
        [FactNeed {
            provider: "mcp".into(),
            resource: Some("https://mcp.linear.app/mcp".into()),
        }]
    );
}
