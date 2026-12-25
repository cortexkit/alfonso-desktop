use super::*;

macro_rules! example {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/plugin-review-v2/",
            $name,
            ".json"
        ))
    };
}
pub(super) use example;

pub(super) const ACCEPTED: [(&str, &str, usize); 21] = [
    ("scopes-first-install", example!("scopes-first-install"), 1),
    ("api-key", example!("api-key"), 1),
    ("connectorless", example!("connectorless"), 1),
    ("from-server-resource", example!("from-server-resource"), 1),
    ("linear-with-picks", example!("linear-with-picks"), 1),
    (
        "published-linear-with-picks",
        example!("published-linear-with-picks"),
        1,
    ),
    ("reviewed-zero", example!("reviewed-zero"), 1),
    (
        "same-provider-resources",
        example!("same-provider-resources"),
        2,
    ),
    (
        "scopes-connector-dropped",
        example!("scopes-connector-dropped"),
        1,
    ),
    ("scopes-dropped", example!("scopes-dropped"), 1),
    ("scopes-narrowed", example!("scopes-narrowed"), 1),
    ("scopes-widened", example!("scopes-widened"), 1),
    ("slack-first-install", example!("slack-first-install"), 1),
    ("update-action-rows", example!("update-action-rows"), 1),
    (
        "update-action-rows-keeps-access",
        example!("update-action-rows-keeps-access"),
        1,
    ),
    ("update-keeps-access", example!("update-keeps-access"), 1),
    ("update-url", example!("update-url"), 1),
    (
        "update-sign-in-changed",
        example!("update-sign-in-changed"),
        1,
    ),
    ("update-sign-in-added", example!("update-sign-in-added"), 1),
    (
        "update-connector-added",
        example!("update-connector-added"),
        1,
    ),
    ("update-tools-changed", example!("update-tools-changed"), 1),
];

#[test]
fn every_plexus_v2_5_fixture_fact_decodes() {
    for (name, sample, count) in ACCEPTED {
        let reply: Value = serde_json::from_str(sample).unwrap();
        let facts = reply["result"]["facts"].as_array().unwrap();
        assert_eq!(facts.len(), count, "{name}");
        for raw in facts {
            let fact = serde_json::from_value::<Fact>(raw.clone());
            assert!(fact.is_ok(), "{name}: {fact:?}");
            let fact = fact.unwrap();
            assert_eq!(fact.package, raw["package"].as_str().unwrap(), "{name}");
            assert_eq!(fact.version, raw["version"].as_str().unwrap(), "{name}");
            assert_eq!(fact.status, None, "{name}");
            connector(&fact);
        }
    }

    let old: Value = serde_json::from_str(example!("old-mode")).unwrap();
    assert!(old["result"].get("facts").is_none());
    let refused: Value = serde_json::from_str(example!("review-too-large")).unwrap();
    assert!(refused["error"].is_object());
    assert!(refused.get("result").is_none());
    assert!(refused["error"].get("facts").is_none());

    // A check that can't compare the update with the installed version
    // refuses the plugin outright and sends no facts. The installer turns
    // such a refusal into its own refusal of the whole review, which the
    // app shows as it shows any refused review.
    for (sample, code) in [
        (example!("update-replaces-mismatch"), "replaces_mismatch: "),
        (
            example!("update-replaced-unreadable"),
            "replaced_package_unavailable: ",
        ),
    ] {
        let reply: Value = serde_json::from_str(sample).unwrap();
        let result = &reply["result"];
        assert_eq!(result["ok"], false, "{code}");
        assert!(result.get("facts").is_none(), "{code}");
        let [refusal] = result["refusals"].as_array().unwrap().as_slice() else {
            panic!("{code}: expected one refusal");
        };
        assert_eq!(refusal["package"], "@cortexkit/plugin-linear", "{code}");
        assert!(
            refusal["reason"].as_str().unwrap().starts_with(code),
            "{refusal}"
        );
    }
}
