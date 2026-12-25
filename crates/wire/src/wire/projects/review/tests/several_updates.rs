//! `multi-update-direct.json`: four packages whose installed versions hold
//! one another back. Each is refused on its own; the list is reviewed and
//! applied whole.

use serde_json::json;

use super::*;

const BASE: &str = "@example/persona-session";
const CHAT: &str = "@example/persona-session-chat";
const CODE: &str = "@example/persona-session-code";
const WEB: &str = "@example/persona-session-code-web";

fn release(package: &str) -> PackageRef {
    PackageRef {
        package: package.into(),
        version: "1.0.1".into(),
    }
}

#[test]
fn a_list_of_updates_replays_and_its_refusals_name_their_packages() {
    let recording = recording(
        "multi-update-direct.json",
        fixture!("catalog-review-v2/multi-update-direct.json"),
        &[
            ("single-base", Use::Built),
            ("single-chat", Use::Built),
            ("single-code", Use::Built),
            ("single-web", Use::Built),
            ("prepare", Use::Built),
            ("apply", Use::Built),
            ("apply-replay", Use::Built),
        ],
    );
    let all = [BASE, CHAT, CODE, WEB].map(release);
    // Each refusal names a package and who asked for it. Which one of a list
    // it is about depends on what the list holds.
    for (case, package, whole, without) in [
        ("single-base", BASE, vec![BASE], vec![CHAT]),
        ("single-chat", CHAT, vec![BASE], vec![CHAT]),
        ("single-code", CODE, vec![BASE], vec![CODE]),
        ("single-web", WEB, vec![CODE], vec![WEB]),
    ] {
        let change = Change::Update {
            name: package,
            version: "1.0.1",
        };
        let result = recording.sent(case, &prepare(change, None));
        let (reply, named) = updates_reply(Op::CatalogReviewPrepare, result);
        assert!(matches!(reply, Reply::Refused(_)), "{case}");
        assert!(!named.registry);
        assert_eq!(named.within(&all), whole, "{case}");
        let rest: Vec<PackageRef> = all
            .iter()
            .filter(|one| !whole.contains(&one.package.as_str()))
            .cloned()
            .collect();
        assert_eq!(named.within(&rest), without, "{case}");
        assert!(named.within(&[release("@example/other")]).is_empty());
    }

    let result = recording.sent("prepare", &prepare(Change::Updates(&all), None));
    let (Reply::Read(review), named) = updates_reply(Op::CatalogReviewPrepare, result) else {
        panic!("the list is reviewed");
    };
    assert_eq!(named, Named::default());
    assert_eq!(review.change, ReviewedChange::Updates(all.to_vec()));
    assert_eq!(review.subject.name, BASE);
    assert_eq!(review.update.as_ref().unwrap().rows.len(), 4);
    for case in ["apply", "apply-replay"] {
        let request = apply(
            &review.review_id,
            &review.review_digest,
            "update-interlocked",
            None,
        );
        let Reply::Read(applied) = apply_reply(recording.sent(case, &request)) else {
            panic!("{case}: not applied");
        };
        assert_eq!(applied.generation, 11);
    }
    recording.done();
}

fn refused(code: &str, detail: serde_json::Value) -> Named {
    let body = json!({"code": code, "message": "refused", "detail": detail});
    Named::of(&CallError::Module(serde_json::from_value(body).unwrap()))
}

/// Every way a refusal's detail names packages, and the one that is about
/// none: the package server's own failure.
#[test]
fn a_refusal_names_packages_in_each_of_its_shapes() {
    let set = [BASE, CHAT, CODE].map(release);
    for detail in [
        json!({"package": CHAT}),
        json!({"packages": [{"package": CHAT, "version": "1.0.1"}]}),
        json!({"packages": [format!("{CHAT}@1.0.1")]}),
        json!({"refusals": [{"package": CHAT, "reason": "replaces_mismatch: no match"}]}),
        json!({"incomplete": [{"package": CHAT, "version": "1.0.1", "code": "module_off"}]}),
        json!({"package": "@example/shared", "requested_by": format!("{CHAT}@1.0.1")}),
    ] {
        assert_eq!(
            refused("any", detail.clone()).within(&set),
            [CHAT],
            "{detail}"
        );
    }
    for detail in [serde_json::Value::Null, json!({"field": "change.update"})] {
        let named = refused("invalid_params", detail);
        assert!(named.within(&set).is_empty() && !named.registry);
    }
    assert!(refused("registry_timeout", serde_json::Value::Null).registry);
    let lost = CallError::OutcomeUnknown("timed out".into());
    assert_eq!(Named::of(&lost), Named::default());
}

/// A list the service repeats must name packages, each as strictly as one
/// alone.
#[test]
fn a_malformed_list_makes_the_review_malformed() {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(fixture!("catalog-review-v2/multi-update-direct.json")).unwrap();
    let row = rows.iter().find(|row| row["case"] == "prepare").unwrap();
    let good: serde_json::Value =
        serde_json::from_str(row["reply_bytes"].as_str().unwrap()).unwrap();
    for change in [
        json!([]),
        json!([{"name": BASE}]),
        json!([{"name": BASE, "version": "1.0.1", "force": true}]),
        json!(BASE),
    ] {
        let mut bad = good.clone();
        bad["result"]["change"]["update"] = change.clone();
        let bytes = serde_json::to_vec(&bad).unwrap();
        assert!(
            matches!(
                review_reply(Op::CatalogReviewPrepare, Ok(bytes)),
                Reply::Unreadable(Failure::Malformed(_))
            ),
            "{change}"
        );
    }
}
