//! Tests of `crate::wire::projects::review::readiness` that need a page: its words, rows or controls.

use crate::wire::projects::Op;
use crate::wire::projects::review::*;
use serde_json::Value;

fn read<T: std::fmt::Debug>(case: &str, reply: Reply<T>) -> T {
    match reply {
        Reply::Read(answer) => answer,
        other => panic!("{case}: {other:?}"),
    }
}

#[test]
fn named_key_providers_do_not_inherit_the_plugins_mcp_address() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/phone-key-provider.json")).unwrap();
    let (pairs, rest) = rows.as_chunks::<2>();
    assert!(rest.is_empty());
    let [plugin, flow, persona] = pairs else {
        panic!("expected three prepare and get pairs")
    };
    for (pair, (package, provider, consumer, handle)) in [plugin, flow].into_iter().zip([
        (
            "@cortexkit/plugin-api-key",
            "exa",
            "plexus",
            "<connect-ref-1>",
        ),
        ("@example/flow-watch", "openai", "basal", "<connect-ref-2>"),
    ]) {
        for (row, op) in pair
            .iter()
            .zip([Op::CatalogReviewPrepare, Op::CatalogReviewGet])
        {
            let request: Value =
                serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
            assert_eq!(request["method"], op.name());
            let review = read(
                row["case"].as_str().unwrap(),
                review_reply(
                    op,
                    Ok(row["reply_bytes"].as_str().unwrap().as_bytes().to_vec()),
                ),
            );
            assert_eq!(review.subject.name, package);
            let [need] = review.needs.as_slice() else {
                panic!("one provider per review")
            };
            assert_eq!(need.package, package);
            assert_eq!(need.version, "1.0.0");
            assert_eq!(need.consumer, consumer);
            assert_eq!(need.provider, provider);
            assert_eq!(need.connect_ref.as_str(), handle);
            assert_eq!(need.resource, None);
        }
    }

    // Both flows have the same title. Keep all three package bindings,
    // even though the two flows only need two distinct connections.
    for (row, op) in persona
        .iter()
        .zip([Op::CatalogReviewPrepare, Op::CatalogReviewGet])
    {
        let request: Value = serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
        assert_eq!(request["method"], op.name());
        let review = read(
            row["case"].as_str().unwrap(),
            review_reply(
                op,
                Ok(row["reply_bytes"].as_str().unwrap().as_bytes().to_vec()),
            ),
        );
        assert_eq!(review.subject.name, "@example/persona-keyed-flows");
        let mut bindings: Vec<_> = review
            .needs
            .iter()
            .map(|need| {
                assert_eq!(need.consumer, "basal");
                assert_eq!(need.version, "1.0.0");
                assert_eq!(need.connect_ref.as_str(), "<connect-ref-3>");
                assert_eq!(need.resource, None);
                (need.package.as_str(), need.provider.as_str())
            })
            .collect();
        bindings.sort_unstable();
        assert_eq!(
            bindings,
            [
                ("@example/flow-note", "github"),
                ("@example/flow-note", "openai"),
                ("@example/flow-watch", "openai")
            ]
        );
        let mut providers: Vec<_> = crate::connect::review_needs(&review.needs)
            .into_iter()
            .map(|need| {
                assert_eq!(need.connect_ref, "<connect-ref-3>");
                assert_eq!(need.resource, None);
                need.provider
            })
            .collect();
        providers.sort_unstable();
        assert_eq!(providers, ["github", "openai"]);
    }
}
