//! `catalog.preview_release` and `catalog.publish_release` read against
//! every case of the tagged catalog-release-v1 recordings, and the requests
//! built from typed values compared with the recorded ones.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

/// One change to a recorded reply, with what it changes.
type Change = (&'static str, fn(&mut Value));

fn rows(text: &str) -> Vec<Value> {
    serde_json::from_str(text).unwrap()
}

fn reply_of(reply: &Value) -> Result<Vec<u8>, CallError> {
    if reply.get("code").is_some() {
        return Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ));
    }
    Ok(serde_json::to_vec(reply).unwrap())
}

/// The publisher a recorded request names, as the verified list gives it:
/// the recordings publish `@example` to `https://registry.example`.
fn example() -> Publisher {
    Publisher {
        scope: "@example".into(),
        registry: "https://registry.example".into(),
    }
}

const RELEASE_DIR: &str = "/path/on/receiving-computer/release";

fn folder() -> ReleaseFolder {
    ReleaseFolder::new(RELEASE_DIR, &example())
}

#[test]
fn delivery_errors_are_not_registry_decisions() {
    let review = review_of(&rows(fixture!("catalog-release-v1/preview.json"))[0]);
    let mut reply = rows(fixture!("catalog-release-v1/publish.json"))[0].clone();
    let refused = &mut reply["result"]["packages"][1];
    refused.as_object_mut().unwrap().remove("field").unwrap();
    for code in [
        "registry_timeout",
        "registry_transport",
        "registry_http_error",
        "invalid_reply",
        "json_too_large",
        "registry_redirect_invalid",
        "registry_redirect_limit",
        "registry_not_allowlisted",
    ] {
        reply["result"]["packages"][1]["code"] = json!(code);
        let Reply::Read(answer) = review.publish_reply(reply_of(&reply)) else {
            panic!("{code}")
        };
        assert_eq!(answer.packages[0].status, PackageStatus::Published);
        assert_eq!(
            answer.packages[1].status,
            PackageStatus::Unconfirmed,
            "{code}"
        );
        assert_eq!(answer.packages[2].status, PackageStatus::AlreadyPublished);
    }
    reply["result"]["packages"][1]["code"] = json!("storage_limit");
    reply["result"]["packages"][1]["detail"] = json!({"count":3});
    let Reply::Read(answer) = review.publish_reply(reply_of(&reply)) else {
        panic!("refusal without a field")
    };
    assert!(
        matches!(&answer.packages[1].status, PackageStatus::Refused { code, field:None, .. } if code=="storage_limit")
    );
    reply["result"]["packages"][1]["other"] = json!(true);
    assert!(matches!(
        review.publish_reply(reply_of(&reply)),
        Reply::Unreadable(_)
    ));
}

fn review_of(reply: &Value) -> ReleaseReview {
    match folder().preview_reply(reply_of(reply)) {
        Reply::Read(review) => review,
        other => panic!("a recorded preview, read as {other:?}"),
    }
}

fn package(name: &str) -> PackageName {
    PackageName::parse(name).unwrap()
}

fn version() -> ExactVersion {
    ExactVersion::parse("1.0.0").unwrap()
}

#[test]
fn the_recorded_preview_names_each_package_and_the_release_digest() {
    let recorded = rows(fixture!("catalog-release-v1/preview.json"));
    assert_eq!(recorded.len(), 1);
    let review = review_of(&recorded[0]);
    let names: Vec<&str> = review.packages().iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "@example/skill-alpha",
            "@example/skill-bravo",
            "@example/skill-zulu"
        ]
    );
    assert!(
        review
            .packages()
            .iter()
            .all(|p| p.kind == "skill" && p.version == version())
    );
    assert_eq!(
        review.packages()[0].archive_sha256.as_str(),
        "2f4680843c65c9819dd7d09b8efa0a8627ef8c048277a247d03f0816b6d287f4"
    );
    assert_eq!(
        review.digest().as_str(),
        "e328bd7456a462f1f4bc3117e34e901c6cd3324f7b99967fb730829e07ae454d"
    );
    assert_eq!(review.folder(), &folder());
}

#[test]
fn the_recorded_publication_and_its_retry_read_package_by_package() {
    let review = review_of(&rows(fixture!("catalog-release-v1/preview.json"))[0]);
    let recorded = rows(fixture!("catalog-release-v1/publish.json"));
    assert_eq!(recorded.len(), 2);
    let outcome = |name: &str, status: PackageStatus| PackageOutcome {
        name: package(name),
        version: version(),
        status,
    };
    let first = match review.publish_reply(reply_of(&recorded[0])) {
        Reply::Read(published) => published,
        other => panic!("the first publication, read as {other:?}"),
    };
    assert_eq!(
        first.packages,
        [
            outcome("@example/skill-alpha", PackageStatus::Published),
            outcome(
                "@example/skill-bravo",
                PackageStatus::Refused {
                    code: "storage_limit".into(),
                    field: Some("archive".into()),
                    message: "registry storage limit; repeat the identical publish to retry".into(),
                }
            ),
            outcome("@example/skill-zulu", PackageStatus::AlreadyPublished),
        ]
    );
    let retry = match review.publish_reply(reply_of(&recorded[1])) {
        Reply::Read(published) => published,
        other => panic!("the retry, read as {other:?}"),
    };
    assert_eq!(
        retry.packages,
        [
            outcome("@example/skill-alpha", PackageStatus::Published),
            outcome("@example/skill-bravo", PackageStatus::Published),
            outcome("@example/skill-zulu", PackageStatus::AlreadyPublished),
        ]
    );
}

#[test]
fn a_timeout_is_not_a_refusal_and_does_not_hide_the_confirmed_package() {
    let review = review_of(&rows(fixture!("catalog-release-v1/paired-desktop.json"))[0]["reply"]);
    let request = review.publish("release-1");
    let cases = rows(fixture!("catalog-release-v1/publish-refused.json"))
        .into_iter()
        .chain(rows(fixture!("catalog-release-v1/publish-timeout.json")));
    let mut seen = Vec::new();
    for row in cases {
        assert_eq!(row["caller"], "paired-desktop");
        assert_eq!(row["method"], request.op().name());
        assert_eq!(&row["request"], request.params());
        let case = row["case"].as_str().unwrap();
        let Reply::Read(answer) = review.publish_reply(reply_of(&row["reply"])) else {
            panic!("missing outcomes for {case}")
        };
        assert_eq!(answer.packages.len(), 2);
        assert_eq!(answer.packages[0].name, package("@example/skill-alpha"));
        assert_eq!(answer.packages[0].status, PackageStatus::Published);
        assert_eq!(answer.packages[1].name, package("@example/skill-bravo"));
        let status = &answer.packages[1].status;
        match case {
            "timeout" => assert_eq!(*status, PackageStatus::Unconfirmed),
            "retry-after-timeout" => assert_eq!(*status, PackageStatus::AlreadyPublished),
            "version_exists" | "kind_retired" => {
                let PackageStatus::Refused { code, field, .. } = status else {
                    panic!("missing refusal for {case}")
                };
                assert_eq!(code, case);
                let expected = if case == "version_exists" {
                    "version"
                } else {
                    "kind"
                };
                assert_eq!(field.as_deref(), Some(expected));
            }
            other => panic!("unexpected case {other}"),
        }
        seen.push(case.to_owned());
    }
    assert_eq!(
        seen,
        [
            "version_exists",
            "kind_retired",
            "timeout",
            "retry-after-timeout"
        ]
    );
}

#[test]
fn an_app_command_cannot_be_reviewed_as_a_persona() {
    let [declared, invalid]: [Value; 2] = rows(fixture!("catalog-release-v1/app-commands.json"))
        .try_into()
        .unwrap();
    let mut publisher = example();
    publisher.scope = "@acme".into();
    let folder = ReleaseFolder::new(RELEASE_DIR, &publisher);
    // The persona editor cannot show the command's effects. Dropping that
    // part of the preview would offer to publish an incomplete review.
    assert!(matches!(
        folder.preview_reply(reply_of(&declared)),
        Reply::Unreadable(_)
    ));
    assert!(matches!(
        folder.preview_reply(reply_of(&invalid["error"])),
        Reply::Refused(Refusal::Other(code)) if code == "manifest_invalid"
    ));
}

/// Every case of the paired recordings: each request built from typed
/// values goes out as recorded, a publication quoting the digest its own
/// preview gave, and each reply reads as its outcome.
#[test]
fn every_paired_case_is_sent_and_read_as_recorded() {
    let mut cases = 0;
    for text in [
        fixture!("catalog-release-v1/paired-desktop.json"),
        fixture!("catalog-release-v1/paired-phone.json"),
        fixture!("catalog-release-v1/paired-refusals.json"),
    ] {
        let mut review: Option<ReleaseReview> = None;
        for row in rows(text) {
            let case = format!("{} {} {}", row["caller"], row["case"], row["method"]);
            let request = &row["request"];
            let reply = reply_of(&row["reply"]);
            let method = row["method"].as_str().unwrap();
            let read_refusal = match method {
                "catalog.preview_release" => {
                    let built = folder().preview();
                    assert_eq!(built.op(), Op::CatalogPreviewRelease);
                    assert_eq!(built.params(), request, "{case}");
                    match folder().preview_reply(reply) {
                        Reply::Read(read) => {
                            review = Some(read);
                            None
                        }
                        Reply::Refused(refusal) => Some(refusal),
                        other => panic!("{case}: {other:?}"),
                    }
                }
                "catalog.publish_release" => {
                    // A refusal recorded without its preview is read against
                    // a review of the digest it quotes.
                    let quoted = request["release_digest"].as_str().unwrap();
                    let this = review
                        .clone()
                        .filter(|review| review.digest().as_str() == quoted)
                        .unwrap_or_else(|| ReleaseReview {
                            folder: folder(),
                            packages: vec![],
                            digest: Sha256(quoted.into()),
                        });
                    let built = this.publish(request["request_key"].as_str().unwrap());
                    assert_eq!(built.op(), Op::CatalogPublishRelease);
                    assert_eq!(built.params(), request, "{case}");
                    match this.publish_reply(reply) {
                        Reply::Read(published) => {
                            assert!(
                                published
                                    .packages
                                    .iter()
                                    .all(|p| p.status == PackageStatus::Published),
                                "{case}"
                            );
                            None
                        }
                        Reply::Refused(refusal) => Some(refusal),
                        other => panic!("{case}: {other:?}"),
                    }
                }
                other => panic!("an unrecorded method {other}"),
            };
            let expected = match row["reply"]["code"].as_str() {
                None => None,
                Some("publisher_key_missing") => Some(Refusal::PublisherKeyMissing),
                Some("operator_declined") => Some(Refusal::OperatorDeclined),
                Some("write_not_permitted") => Some(Refusal::WriteNotPermitted),
                Some("caller_forbidden") => Some(Refusal::CallerForbidden),
                Some(code) => panic!("{case}: an unrecorded code {code}"),
            };
            assert_eq!(read_refusal, expected, "{case}");
            cases += 1;
        }
    }
    assert_eq!(cases, 14);
}

/// The recorded preview, changed by `change`, read again.
fn preview_changed(change: impl FnOnce(&mut Value)) -> Reply<ReleaseReview> {
    let mut reply = rows(fixture!("catalog-release-v1/preview.json"))[0].clone();
    change(&mut reply);
    folder().preview_reply(Ok(serde_json::to_vec(&reply).unwrap()))
}

#[test]
fn a_preview_unlike_the_recordings_is_unreadable() {
    assert!(matches!(preview_changed(|_| ()), Reply::Read(_)));
    let changes: [Change; 11] = [
        ("no package", |reply| {
            reply["result"]["packages"] = json!([]);
        }),
        ("packages out of name order", |reply| {
            reply["result"]["packages"]
                .as_array_mut()
                .unwrap()
                .swap(0, 1);
        }),
        ("a package twice", |reply| {
            let packages = reply["result"]["packages"].as_array_mut().unwrap();
            packages[1] = packages[0].clone();
        }),
        ("an unrecorded package member", |reply| {
            reply["result"]["packages"][0]["files"] = json!([]);
        }),
        ("an unrecorded result member", |reply| {
            reply["result"]["needs_approval"] = json!(false);
        }),
        ("a refusal beside the result", |reply| {
            reply["code"] = json!("caller_forbidden");
        }),
        ("an uppercase release digest", |reply| {
            let digest = &mut reply["result"]["release_digest"];
            *digest = json!(digest.as_str().unwrap().to_uppercase());
        }),
        ("a short archive digest", |reply| {
            reply["result"]["packages"][0]["archive_sha256"] = json!("2f46");
        }),
        ("no release digest", |reply| {
            reply["result"]
                .as_object_mut()
                .unwrap()
                .remove("release_digest");
        }),
        ("a positional package", |reply| {
            reply["result"]["packages"][0] =
                json!([&"a".repeat(64), "skill", "@example/skill-alpha", "1.0.0"]);
        }),
        ("a bare reply", |reply| {
            *reply = reply["result"].clone();
        }),
    ];
    for (what, change) in changes {
        assert!(
            matches!(preview_changed(change), Reply::Unreadable(_)),
            "{what}"
        );
    }
}

/// The recorded first publication, changed by `change`, read for the
/// recorded preview.
fn publication_changed(change: impl FnOnce(&mut Value)) -> Reply<Published> {
    let review = review_of(&rows(fixture!("catalog-release-v1/preview.json"))[0]);
    let mut reply = rows(fixture!("catalog-release-v1/publish.json"))[0].clone();
    change(&mut reply);
    review.publish_reply(Ok(serde_json::to_vec(&reply).unwrap()))
}

#[test]
fn a_publication_unlike_the_recordings_or_of_other_packages_is_unreadable() {
    assert!(matches!(publication_changed(|_| ()), Reply::Read(_)));
    let changes: [Change; 8] = [
        ("a package left out", |reply| {
            reply["result"]["packages"].as_array_mut().unwrap().pop();
        }),
        ("another package", |reply| {
            reply["result"]["packages"][0]["name"] = json!("@example/skill-other");
        }),
        ("another version", |reply| {
            reply["result"]["packages"][0]["version"] = json!("1.0.1");
        }),
        ("another order", |reply| {
            reply["result"]["packages"]
                .as_array_mut()
                .unwrap()
                .swap(0, 2);
        }),
        ("an unrecorded status", |reply| {
            reply["result"]["packages"][0]["status"] = json!("pending");
        }),
        ("a refusal without its code", |reply| {
            reply["result"]["packages"][1]
                .as_object_mut()
                .unwrap()
                .remove("code");
        }),
        ("a refusal's members on a publication", |reply| {
            reply["result"]["packages"][0]["code"] = json!("storage_limit");
        }),
        ("a positional row", |reply| {
            reply["result"]["packages"][0] = json!(["published", "@example/skill-alpha", "1.0.0"]);
        }),
    ];
    for (what, change) in changes {
        assert!(
            matches!(publication_changed(change), Reply::Unreadable(_)),
            "{what}"
        );
    }
}

#[test]
fn a_status_given_twice_is_unreadable() {
    let review = review_of(&rows(fixture!("catalog-release-v1/preview.json"))[0]);
    let text =
        serde_json::to_string(&rows(fixture!("catalog-release-v1/publish.json"))[0]).unwrap();
    let twice = text.replacen(
        r#""status":"published""#,
        r#""status":"published","status":"refused""#,
        1,
    );
    assert_ne!(text, twice);
    assert!(matches!(
        review.publish_reply(Ok(twice.into_bytes())),
        Reply::Unreadable(_)
    ));
}

#[test]
fn a_publication_names_the_reviewed_folder_publisher_and_digest() {
    let publisher = Publisher {
        scope: "@acme".into(),
        registry: "https://acme.example".into(),
    };
    let folder = ReleaseFolder::new(
        "/data/persona-releases/acme/persona-triage/1.0.0",
        &publisher,
    );
    let preview = folder.preview();
    assert_eq!(
        preview.params(),
        &json!({
            "release_dir": "/data/persona-releases/acme/persona-triage/1.0.0",
            "scope": "@acme",
        })
    );
    let digest = "c".repeat(64);
    let reply = json!({"result": {
        "packages": [{
            "archive_sha256": "d".repeat(64),
            "kind": "persona",
            "name": "@acme/persona-triage",
            "version": "1.0.0",
        }],
        "release_digest": digest,
    }});
    let Reply::Read(review) = folder.preview_reply(reply_of(&reply)) else {
        panic!("a persona release's preview");
    };
    let publish = review.publish("press-7");
    assert_eq!(
        publish.params(),
        &json!({
            "registry": "https://acme.example",
            "release_digest": digest,
            "release_dir": "/data/persona-releases/acme/persona-triage/1.0.0",
            "request_key": "press-7",
            "scope": "@acme",
        })
    );
    let body: Value = serde_json::from_slice(&publish.body()).unwrap();
    assert_eq!(body["method"], json!("catalog.publish_release"));
    let body: Value = serde_json::from_slice(&preview.body()).unwrap();
    assert_eq!(body["method"], json!("catalog.preview_release"));
}

#[test]
fn an_unrecorded_refusal_code_is_kept_for_the_log() {
    let refused = json!({"code": "release_digest_mismatch", "message": "changed", "detail": null});
    assert!(matches!(
        folder().preview_reply(reply_of(&refused)),
        Reply::Refused(Refusal::Other(code)) if code == "release_digest_mismatch"
    ));
}
