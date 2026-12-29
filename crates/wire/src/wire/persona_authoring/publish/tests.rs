//! `persona.publish_prepare` read against every case of the tagged
//! persona-authoring-v1.1 recordings (`publish.json`), and the requests
//! built from typed values compared with the recorded ones.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

/// One change to a recorded reply, with what it changes.
type Change = (&'static str, fn(&mut Value));

const RECORDED: &str = fixture!("persona-authoring-v1.1/publish.json");

fn recordings() -> Value {
    serde_json::from_str(RECORDED).unwrap()
}

fn case(name: &str) -> Value {
    recordings()["samples"][name].clone()
}

fn notes_case(name: &str) -> Value {
    let sample: Value = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/persona-authoring-v1.6/publish.json"
    )))
    .unwrap();
    sample["samples"][name].clone()
}

#[test]
fn publication_includes_the_exact_changelog_in_the_catalog_check() {
    for name in ["changes", "changes-carried-forward"] {
        let sample = notes_case(name);
        let params = &sample["request"]["params"];
        let lines: Vec<String> = serde_json::from_value(params["changes"].clone()).unwrap();
        let request = built(params)
            .unwrap()
            .with_changes(Notes::from_lines(&lines.join("\n")).unwrap());
        assert_eq!(&request.params(), params);
        let reply = &sample["reply"];
        let Ok(Prepared::Release(release)) = prepare_reply(&request, reply_of(reply).as_deref())
        else {
            panic!("{name}")
        };
        assert_eq!(release.changes().unwrap().lines(), lines);
        let preview = &reply["result"]["preview"];
        assert_eq!(
            release.files().expectation(),
            json!({"files":[
                {"path":"ck.json", "json":preview},
                {"path":"PROMPT.md", "sha256":preview["files"][1]["sha256"]},
                {"path":"CHANGELOG.md", "sha256":preview["files"][0]["sha256"]}
            ]})
        );
        let altered = built(params)
            .unwrap()
            .with_changes(Notes::from_lines("Another note.").unwrap());
        for different in [altered, built(params).unwrap()] {
            assert_eq!(
                prepare_reply(&different, reply_of(reply).as_deref()),
                Err(PrepareFailure::Malformed)
            );
        }
        for (field, value) in [
            ("/result/changelog", Value::Null),
            ("/result/changelog/0/version", json!("0.1.0")),
            ("/result/preview/files/0/path", json!("Other.md")),
            ("/result/preview/files/0/bytes", json!(7)),
            ("/result/preview/files/0/sha256", json!("0".repeat(64))),
            ("/result/preview/files/1/path", json!("CHANGELOG.md")),
        ] {
            let mut changed = reply.clone();
            *changed.pointer_mut(field).unwrap() = value;
            assert_eq!(
                prepare_reply(&request, reply_of(&changed).as_deref()),
                Err(PrepareFailure::Malformed),
                "{name}: {field}"
            );
        }
        let mut changed = reply.clone();
        changed["result"]
            .as_object_mut()
            .unwrap()
            .remove("changelog");
        changed["result"]["preview"]["files"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        assert_eq!(
            prepare_reply(&request, reply_of(&changed).as_deref()),
            Err(PrepareFailure::Malformed)
        );
    }
}

#[test]
fn the_recorded_change_refusals_point_to_the_field_or_the_line() {
    for (name, issue) in [
        ("changes-missing", ChangeProblem::Missing),
        ("changes-not-plain", ChangeProblem::NotPlain(1)),
    ] {
        let sample = notes_case(name);
        let params = &sample["request"]["params"];
        let lines: Vec<String> = serde_json::from_value(params["changes"].clone()).unwrap();
        assert_eq!(Notes::from_lines(&lines.join("\n")), Err(issue));
        assert_eq!(
            prepare_reply(
                &built(params).unwrap(),
                reply_of(&sample["reply"]).as_deref()
            ),
            Err(PrepareFailure::Refused(PrepareRefusal::Changes(issue)))
        );
    }
    assert!(Notes::from_lines(&"á".repeat(200)).is_ok());
    assert_eq!(
        Notes::from_lines(&"á".repeat(201)),
        Err(ChangeProblem::Entry(0))
    );
    assert_eq!(
        Notes::from_lines(&"one\n".repeat(11)),
        Err(ChangeProblem::TooMany)
    );
    for line in [
        "<b>hi",
        "<Link/>",
        "![photo]",
        "[x](y)",
        "a\u{202e}b",
        "a\u{2069}b",
        "a\tb",
    ] {
        assert_eq!(Notes::from_lines(line), Err(ChangeProblem::NotPlain(0)));
    }
}

/// The recorded reply as the call hands it over: a success body's bytes, or
/// the module's refusal.
fn reply_of(reply: &Value) -> Result<Vec<u8>, CallError> {
    if reply.get("code").is_some() {
        return Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ));
    }
    Ok(serde_json::to_vec(reply).unwrap())
}

fn publisher(scope: &str) -> Publisher {
    Publisher {
        scope: scope.into(),
        registry: "https://registry.example".into(),
    }
}

/// The typed request for a recorded one, when a typed request can say it:
/// the form never sends a `name` (the service names the release from the
/// publisher and the persona), and never a version that isn't one exact
/// version.
fn built(params: &Value) -> Option<PrepareRelease> {
    if params.get("name").is_some() {
        return None;
    }
    let version = match params.get("version") {
        Some(version) => Some(ExactVersion::parse(version.as_str()?)?),
        None => None,
    };
    PrepareRelease::new(
        Digest::parse(params["digest"].as_str()?)?,
        &publisher(&format!("@{}", params["scope"].as_str()?)),
        version,
        params["license"].as_str()?.into(),
        params["source"].as_str()?.into(),
        RequestKey::new(params["request_key"].as_str()?)?,
    )
}

/// A request for the refusals no typed request can express. A refusal is
/// read the same whatever was asked.
fn placeholder() -> PrepareRelease {
    PrepareRelease::new(
        Digest::parse(&"a".repeat(64)).unwrap(),
        &publisher("@fixture"),
        None,
        "MIT".into(),
        "https://example.test/persona-release".into(),
        RequestKey::new("placeholder").unwrap(),
    )
    .unwrap()
}

fn refused(code: &str, refusal: PrepareRefusal) -> (String, Result<Prepared, PrepareFailure>) {
    (code.into(), Err(PrepareFailure::Refused(refusal)))
}

#[test]
fn every_recorded_prepare_reply_reads_as_its_outcome() {
    let recordings = recordings();
    let samples = recordings["samples"].as_object().unwrap();
    let mut releases = 0;
    for (name, case) in samples {
        assert_eq!(
            case["request"]["method"],
            json!(Op::CorePersonaPublishPrepare.name())
        );
        let params = &case["request"]["params"];
        let typed = built(params);
        if let Some(typed) = &typed {
            assert_eq!(
                &typed.params(),
                params,
                "{name}: the request goes out as recorded"
            );
        }
        let request = typed.unwrap_or_else(placeholder);
        let read = prepare_reply(&request, reply_of(&case["reply"]).as_deref());
        let field = |field: &str| PrepareRefusal::Invalid {
            field: field.into(),
        };
        let expected = match name.as_str() {
            "ancestor-cycle" | "invalid-name" => refused(name, field("name")),
            "invalid-body" => refused(name, field("body")),
            "invalid-size" => refused(name, field("size")),
            "invalid-version" => refused(name, field("version")),
            "builtin" => refused(name, PrepareRefusal::BuiltinBase),
            "dependency-missing" => refused(
                name,
                PrepareRefusal::DependencyMissing {
                    package: "@example/flow-inherited".into(),
                    version: Some("1.2.3".into()),
                },
            ),
            "folder-conflict" | "version-exists" => refused(
                name,
                PrepareRefusal::VersionExists {
                    name: "@fixture/persona-triage".into(),
                    version: params["version"].as_str().unwrap().into(),
                },
            ),
            "folder-write-error" => refused(name, PrepareRefusal::WriteFailed),
            "in-progress" => refused(
                name,
                PrepareRefusal::InProgress {
                    name: "@fixture/persona-triage".into(),
                },
            ),
            "key-conflict" => refused(name, PrepareRefusal::RequestKeyConflict),
            "missing" => refused(
                name,
                PrepareRefusal::PrivateMissing {
                    digest: "a".repeat(64),
                },
            ),
            "untrusted" => refused(name, PrepareRefusal::CallerNotAdmitted),
            "unchanged" => (name.clone(), Ok(Prepared::Unchanged)),
            "catalog-child" | "edited-fork" | "first" | "patch" | "private-fork" | "replay"
            | "second-scope" | "skills-only-minor" => {
                let result = &case["reply"]["result"];
                let Ok(Prepared::Release(release)) = &read else {
                    panic!("{name} is a release, read as {read:?}");
                };
                assert_eq!(release.path(), result["path"].as_str().unwrap(), "{name}");
                let manifest = release.manifest();
                let preview = &result["preview"];
                assert_eq!(manifest.name.as_str(), preview["name"], "{name}");
                assert_eq!(manifest.version.as_str(), preview["version"], "{name}");
                assert_eq!(manifest.title, preview["title"], "{name}");
                assert_eq!(manifest.files.len(), 1, "{name}");
                assert_eq!(manifest.files[0].path, PROMPT_FILE, "{name}");
                assert_eq!(
                    manifest.forked_from.is_some(),
                    preview.get("forked_from").is_some(),
                    "{name}"
                );
                releases += 1;
                continue;
            }
            other => panic!("a recorded case this test doesn't know: {other}"),
        };
        assert_eq!((name.clone(), read), expected);
    }
    assert_eq!(samples.len(), 23);
    assert_eq!(releases, 8);
}

#[test]
fn a_fork_release_keeps_its_whole_manifest() {
    let case = case("edited-fork");
    let request = built(&case["request"]["params"]).unwrap();
    let Ok(Prepared::Release(release)) =
        prepare_reply(&request, reply_of(&case["reply"]).as_deref())
    else {
        panic!("the edited fork is a release");
    };
    let manifest = release.manifest();
    let package = |name: &str| PackageName::parse(name).unwrap();
    let version = |version: &str| ExactVersion::parse(version).unwrap();
    assert_eq!(
        release.path(),
        "/data/persona-releases/fixture/persona-fork/1.0.0"
    );
    assert_eq!(manifest.name, package("@fixture/persona-fork"));
    assert_eq!(manifest.version, version("1.0.0"));
    assert_eq!(
        manifest.forked_from,
        Some(ForkedFrom {
            name: package("@example/persona-source"),
            version: version("1.0.0"),
        })
    );
    assert_eq!(manifest.license, "MIT");
    assert_eq!(manifest.source, "https://example.test/persona-release");
    assert_eq!(manifest.summary, "Source with direct pins.");
    assert_eq!(
        manifest.files,
        vec![ReleaseFile {
            bytes: 20,
            path: "PROMPT.md".into(),
            sha256: "4422dfef8fb61e7c5b419e329cec039820764d8e2c2ce6bce81dbe785119d68a".into(),
        }]
    );
    assert!(manifest.requires.capabilities.is_empty());
    let requirements: Vec<(&str, &str)> = manifest
        .requires
        .packages
        .0
        .iter()
        .map(|(name, requirement)| (name.as_str(), requirement.as_str()))
        .collect();
    assert_eq!(
        requirements,
        [
            ("@example/flow-inherited", "=1.2.3"),
            ("@example/persona-parent", "=1.2.3"),
            ("@example/skill-notes", "=2.1.0"),
        ]
    );
    assert_eq!(manifest.body.options.len(), 1);
    assert_eq!(manifest.body.skills.len(), 1);
    assert_eq!(manifest.body.flows.len(), 1);
    assert_eq!(manifest.body.prompt, PROMPT_FILE);
}

/// The recorded `first` release, changed by `change`, read for the request
/// that recorded it.
fn first_changed(change: impl FnOnce(&mut Value)) -> Result<Prepared, PrepareFailure> {
    let case = case("first");
    let mut reply = case["reply"].clone();
    change(&mut reply);
    let bytes = serde_json::to_vec(&reply).unwrap();
    prepare_reply(&built(&case["request"]["params"]).unwrap(), Ok(&bytes))
}

#[test]
fn a_release_unlike_the_recordings_is_malformed() {
    assert!(matches!(first_changed(|_| ()), Ok(Prepared::Release(_))));
    let changes: [Change; 15] = [
        ("a second file", |reply| {
            let files = reply["result"]["preview"]["files"].as_array_mut().unwrap();
            let mut second = files[0].clone();
            second["path"] = json!("notes.md");
            files.push(second);
        }),
        ("no file", |reply| {
            reply["result"]["preview"]["files"] = json!([]);
        }),
        ("another prompt file", |reply| {
            reply["result"]["preview"]["body"]["prompt"] = json!("prompt.md");
            reply["result"]["preview"]["files"][0]["path"] = json!("prompt.md");
        }),
        ("an unrecorded manifest member", |reply| {
            reply["result"]["preview"]["homepage"] = json!("https://example.test");
        }),
        ("an unrecorded result member", |reply| {
            reply["result"]["digest"] = json!("a".repeat(64));
        }),
        ("another kind", |reply| {
            reply["result"]["preview"]["kind"] = json!("skill");
        }),
        ("another schema", |reply| {
            reply["result"]["preview"]["schema"] = json!("ck-package/v2");
        }),
        ("another license", |reply| {
            reply["result"]["preview"]["license"] = json!("Apache-2.0");
        }),
        ("another source", |reply| {
            reply["result"]["preview"]["source"] = json!("https://example.test/other");
        }),
        ("a null fork source", |reply| {
            reply["result"]["preview"]["forked_from"] = json!(null);
        }),
        ("a refusal beside the result", |reply| {
            reply["code"] = json!("release_unchanged");
        }),
        ("no folder", |reply| {
            reply["result"]["path"] = json!("");
        }),
        ("an uppercase file digest", |reply| {
            let sha = &mut reply["result"]["preview"]["files"][0]["sha256"];
            *sha = json!(sha.as_str().unwrap().to_uppercase());
        }),
        ("a range for a version", |reply| {
            reply["result"]["preview"]["version"] = json!("^1.0.0");
        }),
        ("a positional manifest", |reply| {
            reply["result"]["preview"] = json!(["persona"]);
        }),
    ];
    for (what, change) in changes {
        assert_eq!(
            first_changed(change),
            Err(PrepareFailure::Malformed),
            "{what}"
        );
    }
}

#[test]
fn a_manifest_is_for_the_selected_private_name_and_digest() {
    let first = case("first");
    let request = built(&first["request"]["params"]).unwrap();
    let reply = reply_of(&first["reply"]);
    let mut slot = SlotReference {
        digest: request.digest().clone(),
        slug: crate::wire::persona_authoring::Slug::parse("triage").unwrap(),
    };
    assert!(matches!(
        prepared_for(&slot, &request, reply.as_deref()),
        Ok(Prepared::Release(_))
    ));
    slot.slug = crate::wire::persona_authoring::Slug::parse("triage-copy").unwrap();
    assert_eq!(
        prepared_for(&slot, &request, reply.as_deref()),
        Err(PrepareFailure::Malformed)
    );
    slot.slug = crate::wire::persona_authoring::Slug::parse("triage").unwrap();
    slot.digest = Digest::parse(&"b".repeat(64)).unwrap();
    assert_ne!(&slot.digest, request.digest());
    assert_eq!(
        prepared_for(&slot, &request, reply.as_deref()),
        Err(PrepareFailure::Malformed)
    );
}

#[test]
fn a_release_for_another_publisher_or_version_is_malformed() {
    let case = case("first");
    let reply = reply_of(&case["reply"]);
    let params = &case["request"]["params"];
    let asked = |scope: &str, version: Option<&str>| {
        PrepareRelease::new(
            Digest::parse(params["digest"].as_str().unwrap()).unwrap(),
            &publisher(scope),
            version.map(|version| ExactVersion::parse(version).unwrap()),
            "MIT".into(),
            "https://example.test/persona-release".into(),
            RequestKey::new("release-first").unwrap(),
        )
        .unwrap()
    };
    let read = |request: &PrepareRelease| prepare_reply(request, reply.as_deref());
    assert!(matches!(
        read(&asked("@fixture", Some("1.0.0"))),
        Ok(Prepared::Release(_))
    ));
    // `@fixture-two` begins with `fixture` too; only the whole scope counts.
    for scope in ["@other", "@fixture-two", "@fixtur"] {
        assert_eq!(
            read(&asked(scope, None)),
            Err(PrepareFailure::Malformed),
            "{scope}"
        );
    }
    assert_eq!(
        read(&asked("@fixture", Some("1.0.1"))),
        Err(PrepareFailure::Malformed)
    );
}

#[test]
fn a_package_required_twice_is_malformed() {
    let case = case("first");
    let text = serde_json::to_string(&case["reply"]).unwrap();
    let twice = text.replace(
        r#""packages":{}"#,
        r#""packages":{"@a/b":"=1.0.0","@a/b":"=2.0.0"}"#,
    );
    assert_ne!(text, twice);
    let request = built(&case["request"]["params"]).unwrap();
    assert_eq!(
        prepare_reply(&request, Ok(twice.as_bytes())),
        Err(PrepareFailure::Malformed)
    );
}

#[test]
fn a_duplicate_inside_an_untyped_manifest_entry_is_malformed() {
    let case = case("first");
    let text = serde_json::to_string(&case["reply"]).unwrap();
    let request = built(&case["request"]["params"]).unwrap();
    for (entry, accepted) in [
        (r#"{"rule":{"limit":1}}"#, true),
        (r#"{"rule":{"limit":1,"limit":2}}"#, false),
    ] {
        let changed = text.replace(
            r#""requires":{"capabilities":[],"#,
            &format!(r#""requires":{{"capabilities":[{entry}],"#),
        );
        assert_ne!(text, changed);
        assert_eq!(
            prepare_reply(&request, Ok(changed.as_bytes())).is_ok(),
            accepted
        );
    }
}

#[test]
fn the_explanation_does_not_change_what_preparing_a_release_returned() {
    let samples: Value =
        serde_json::from_str(fixture!("persona-authoring-v1-0.1.3/publish.json")).unwrap();
    for name in ["dependency-missing", "unchanged"] {
        let pair = &samples["samples"];
        let old = &pair[name]["reply"];
        let explained = &pair[format!("{name}-app-reads-causes")]["reply"];
        assert!(explained["detail"]["causes"].is_array());
        let request = placeholder();
        let before = prepare_reply(&request, reply_of(old).as_deref());
        assert!(matches!(
            before,
            Ok(Prepared::Unchanged)
                | Err(PrepareFailure::Refused(
                    PrepareRefusal::DependencyMissing { .. }
                ))
        ));
        assert_eq!(
            before,
            prepare_reply(&request, reply_of(explained).as_deref())
        );
    }
}

#[test]
fn release_unchanged_is_its_own_outcome_and_only_as_recorded() {
    let request = placeholder();
    let unchanged = case("unchanged")["reply"].clone();
    assert_eq!(
        prepare_reply(&request, reply_of(&unchanged).as_deref()),
        Ok(Prepared::Unchanged)
    );
    let mut detailed = unchanged;
    detailed["detail"] =
        json!({"causes": [{"code":"release_without_changes","group":"input","started":"no"}]});
    assert_eq!(
        prepare_reply(&request, reply_of(&detailed).as_deref()),
        Ok(Prepared::Unchanged)
    );
    detailed["detail"]["version"] = json!("1.0.0");
    assert!(matches!(
        prepare_reply(&request, reply_of(&detailed).as_deref()),
        Err(PrepareFailure::Refused(PrepareRefusal::Malformed { .. }))
    ));
    detailed["detail"] = json!({"version": "1.0.0"});
    assert_eq!(
        prepare_reply(&request, reply_of(&detailed).as_deref()),
        Err(PrepareFailure::Refused(PrepareRefusal::Malformed {
            code: "release_unchanged".into()
        }))
    );
}

#[test]
fn a_refusal_with_an_unrecorded_detail_is_not_taken_for_its_code() {
    let request = placeholder();
    let refusal = |reply: Value| prepare_reply(&request, reply_of(&reply).as_deref());
    assert_eq!(
        refusal(json!({"code": "release_invalid", "message": "", "detail": {"name": "x"}})),
        Err(PrepareFailure::Refused(PrepareRefusal::Malformed {
            code: "release_invalid".into()
        }))
    );
    assert_eq!(
        refusal(json!({"code": "release_io_error", "message": "", "detail": {"path": "/x"}})),
        Err(PrepareFailure::Refused(PrepareRefusal::Malformed {
            code: "release_io_error".into()
        }))
    );
    assert_eq!(
        refusal(json!({"code": "store_busy", "message": "", "detail": {"retry_after_ms": 5}})),
        Err(PrepareFailure::Refused(PrepareRefusal::Other {
            code: "store_busy".into(),
            detail: Some(json!({"retry_after_ms": 5})),
        }))
    );
}

#[test]
fn the_request_names_the_chosen_publisher_without_its_at_sign() {
    let digest = Digest::parse(&"b".repeat(64)).unwrap();
    let key = RequestKey::new("press-1").unwrap();
    let request = |scope: &str, version: Option<&str>| {
        PrepareRelease::new(
            digest.clone(),
            &publisher(scope),
            version.map(|version| ExactVersion::parse(version).unwrap()),
            "MIT".into(),
            "https://example.org/reviewer".into(),
            key.clone(),
        )
    };
    let request_without_version = request("@example", None).unwrap();
    assert_eq!(
        request_without_version.params(),
        json!({
            "digest": "b".repeat(64),
            "license": "MIT",
            "request_key": "press-1",
            "scope": "example",
            "source": "https://example.org/reviewer",
        })
    );
    assert_eq!(
        request("@example", Some("2.0.0")).unwrap().params()["version"],
        json!("2.0.0")
    );
    let body: Value = serde_json::from_slice(&request_without_version.body()).unwrap();
    assert_eq!(body["method"], json!("persona.publish_prepare"));
    assert_eq!(body["params"], request_without_version.params());
    // Only a publisher spelled as the verified list spells one builds a
    // request.
    for scope in ["example", "@", "@example/pkg", ""] {
        assert_eq!(request(scope, None), None, "{scope:?}");
    }
}
