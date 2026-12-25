use super::{bytes, publisher, recorded, review_of, sha};
use crate::panes::persona_publish::release::{Problem, Release, Review, ReviewFailure};
use crate::wire::Op;
use crate::wire::persona_authoring::private::RequestKey;
use crate::wire::persona_authoring::publish::{PrepareRelease, Prepared, prepare_reply};
use crate::wire::persona_authoring::{Digest, ExactVersion};
use crate::wire::projects::release::{Refusal, Reply};
use serde_json::{Value, json};

const RELEASE_DIGEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

fn sample(case: &str) -> Value {
    let recordings: Value =
        serde_json::from_str(fixture!("persona-authoring-v1.1/publish.json")).unwrap();
    recordings["samples"][case].clone()
}

fn confirmed(name: &str) -> Value {
    json!({"result": {
        "expect_matched": true,
        "packages": [{"archive_sha256": "a".repeat(64),
                      "kind": "persona", "name": name, "version": "1.0.0"}],
        "release_digest": RELEASE_DIGEST,
    }})
}

#[test]
fn a_confirmed_persona_preview_sends_the_original_manifest_and_prompt_digest() {
    for (case, name, prompt_digest) in [
        (
            "first",
            "persona-triage",
            "20c76b2c41c2db95f62540ace8bbe1c3549255dae8c21355cf152a213ffe47c7",
        ),
        (
            "edited-fork",
            "persona-fork",
            "4422dfef8fb61e7c5b419e329cec039820764d8e2c2ce6bce81dbe785119d68a",
        ),
    ] {
        let Ok(Prepared::Release(prepared)) = recorded(case) else {
            panic!("expected a prepared release for {case}")
        };
        let original = &sample(case)["reply"]["result"]["preview"];
        assert_eq!(original.get("forked_from").is_some(), case == "edited-fork");
        assert_eq!(original["license"], "MIT");
        assert_eq!(original["source"], "https://example.test/persona-release");

        let mut release = Release::new(&prepared, &publisher("@fixture"));
        let request = release.folder().preview();
        let release_dir = format!("/data/persona-releases/fixture/{name}/1.0.0");
        let expected = json!({
            "release_dir": release_dir,
            "scope": "@fixture",
            "expect": {"files": [
                {"path": "ck.json", "json": original},
                {"path": "PROMPT.md", "sha256": prompt_digest},
            ]},
        });
        assert_eq!(request.op(), Op::CatalogPreviewRelease);
        assert_eq!(request.params(), &expected);
        let body: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(
            body,
            json!({"method": "catalog.preview_release", "params": expected})
        );

        let ticket = release.issue_read().unwrap();
        let name = format!("@fixture/{name}");
        let reply = release.folder().preview_reply(bytes(&confirmed(&name)));
        assert!(release.read_landed(ticket, reply));
        let review = review_of(&release);
        assert_eq!(review.packages().len(), 1);
        assert_eq!(review.packages()[0].name.as_str(), name);
        assert_eq!(review.digest().as_str(), RELEASE_DIGEST);
        let publish = release
            .request(review.digest(), "test-only")
            .unwrap()
            .request();
        assert_eq!(publish.op(), Op::CatalogPublishRelease);
        assert_eq!(
            publish.params(),
            &json!({
                "registry": "https://registry.example", "scope": "@fixture",
                "release_dir": release_dir, "release_digest": RELEASE_DIGEST, "request_key": "test-only",
            })
        );
    }
}

#[test]
fn preview_requires_one_explicit_boolean_proof_in_the_wrapped_result() {
    let Ok(Prepared::Release(prepared)) = recorded("first") else {
        panic!("expected a prepared release")
    };
    let valid = confirmed("@fixture/persona-triage");
    let encoded = serde_json::to_string(&valid).unwrap();
    let evaluate = |label: &str, body: Vec<u8>| {
        let mut release = Release::new(&prepared, &publisher("@fixture"));
        let ticket = release.issue_read().unwrap();
        let reply = release.folder().preview_reply(Ok(body));
        assert!(release.read_landed(ticket, reply), "{label}");
        assert_eq!(
            release.review(),
            Review::Failed(&ReviewFailure::NoAnswer),
            "{label}"
        );
        assert_eq!(
            release
                .request(&sha(RELEASE_DIGEST), "no-proof")
                .unwrap_err(),
            Problem::NotReviewed,
            "{label}"
        );
    };
    for (label, replacement) in [
        ("false", r#""expect_matched":false,"#),
        ("null", r#""expect_matched":null,"#),
        ("string", r#""expect_matched":"true","#),
        ("number", r#""expect_matched":1,"#),
        (
            "repeated",
            r#""expect_matched":true,"expect_matched":true,"#,
        ),
        ("missing", ""),
        (
            "unknown result member",
            r#""expect_matched":true,"extra":true,"#,
        ),
    ] {
        let malformed = encoded.replace(r#""expect_matched":true,"#, replacement);
        assert_ne!(malformed, encoded, "{label}");
        evaluate(label, malformed.into_bytes());
    }
    evaluate(
        "bare success",
        serde_json::to_vec(&valid["result"]).unwrap(),
    );
    let mut extra = valid.clone();
    extra["unexpected"] = json!(true);
    evaluate("unknown envelope member", bytes(&extra).unwrap());
    let mut missing = valid;
    missing["result"]
        .as_object_mut()
        .unwrap()
        .remove("packages");
    evaluate("missing packages", bytes(&missing).unwrap());
    missing["result"]["packages"] = json!([]);
    evaluate("empty packages", bytes(&missing).unwrap());
}

#[test]
fn the_service_can_refuse_a_changed_missing_or_extra_file_without_authorizing_publish() {
    let Ok(Prepared::Release(prepared)) = recorded("first") else {
        panic!("expected a prepared release")
    };
    let mut release = Release::new(&prepared, &publisher("@fixture"));
    for (path, reason) in [
        ("PROMPT.md", "changed"),
        ("ck.json", "changed"),
        ("PROMPT.md", "missing"),
        ("notes.md", "extra"),
    ] {
        let response = json!({
            "code": "operator_approval_stale", "message": "The file check failed.",
            "detail": {"path": path, "reason": reason},
        });
        let ticket = release.issue_read().unwrap();
        let reply = release.folder().preview_reply(bytes(&response));
        assert!(release.read_landed(ticket, reply));
        assert_eq!(
            release.review(),
            Review::Failed(&ReviewFailure::Refused(Refusal::Other(
                "operator_approval_stale".into()
            )))
        );
        assert_eq!(
            release
                .request(&sha(RELEASE_DIGEST), "no-proof")
                .unwrap_err(),
            Problem::NotReviewed
        );
        assert!(release.may_check_again());
    }
}

#[test]
fn a_confirmation_cannot_land_for_another_preparation_of_the_same_version() {
    let sample = sample("edited-fork");
    let original = &sample["reply"];
    let params = &sample["request"]["params"];
    let publisher = publisher("@fixture");
    let read = |key: &str, reply: &Value| {
        let request = PrepareRelease::new(
            Digest::parse(params["digest"].as_str().unwrap()).unwrap(),
            &publisher,
            ExactVersion::parse("1.0.0"),
            "MIT".into(),
            "https://example.test/persona-release".into(),
            RequestKey::new(key).unwrap(),
        )
        .unwrap();
        let Ok(Prepared::Release(prepared)) = prepare_reply(&request, Ok(&bytes(reply).unwrap()))
        else {
            panic!("expected a prepared release")
        };
        Release::new(&prepared, &publisher)
    };
    let key = "original-press";
    let mut first = read(key, original);
    let old = first.issue_read().unwrap();
    let success = confirmed("@fixture/persona-fork");
    let mut changed_prompt = original.clone();
    changed_prompt["result"]["preview"]["files"][0]["sha256"] = json!("b".repeat(64));
    let mut changed_setting = original.clone();
    changed_setting["result"]["preview"]["body"]["options"][0]["default"] = json!("say");
    let mut reissued = read("another-press", original);
    assert_eq!(reissued.folder().preview(), first.folder().preview());
    for (label, other) in [
        ("another press with identical files", &mut reissued),
        ("changed prompt", &mut read(key, &changed_prompt)),
        ("changed setting", &mut read(key, &changed_setting)),
    ] {
        assert_eq!(first.folder().release_dir(), other.folder().release_dir());
        let ticket = other.issue_read().unwrap();
        assert_eq!(
            old, ticket,
            "independent releases can issue the same ticket number"
        );
        let prior = first.folder().preview_reply(bytes(&success));
        assert!(matches!(prior, Reply::Read(_)));
        assert!(!other.read_landed(ticket, prior), "{label}");
        assert_eq!(other.review(), Review::Reading, "{label}");
        let fresh = other.folder().preview_reply(bytes(&success));
        assert!(other.read_landed(ticket, fresh));
        assert_eq!(review_of(other).digest().as_str(), RELEASE_DIGEST);
    }
}
