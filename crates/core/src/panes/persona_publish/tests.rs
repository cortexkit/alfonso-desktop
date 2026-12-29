//! The preparation's rules against the pinned samples: the publisher reads
//! of catalog-publish-scopes-v1 and the `persona.publish_prepare` replies
//! of persona-authoring-v1.1 `publish.json`.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::prepare::{
    Choice, Form, Preparation, Problem, Stage, manifest_lines, operation, package_shown,
};
use super::prepare_title;
use crate::panes::persona_authoring::ComputerId;
use crate::wire::persona_authoring::private::RequestKey;
use crate::wire::persona_authoring::publish::{
    PrepareFailure, PrepareRefusal, PrepareRelease, Prepared, prepare_reply,
};
use crate::wire::persona_authoring::{Digest, Slug};
use crate::wire::projects::publishers::{self, Publisher, Publishers};

const DIGEST: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";

fn digest() -> Digest {
    Digest::parse(DIGEST).unwrap()
}

fn key(key: &str) -> RequestKey {
    RequestKey::new(key).unwrap()
}

fn publisher(scope: &str) -> Publisher {
    Publisher {
        scope: scope.into(),
        registry: "https://registry.example".into(),
    }
}

/// The recorded reply of the publisher case `case`, decoded as the app
/// decodes it.
fn scopes_case(case: &str) -> Result<Publishers, ()> {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-publish-scopes-v1/scopes.json")).unwrap();
    let row = rows
        .into_iter()
        .find(|row| row["case"] == case)
        .unwrap_or_else(|| panic!("no case {case}"));
    publishers::decode(&serde_json::to_vec(&row["reply"]).unwrap()).map_err(|_| ())
}

/// A preparation whose read answered `read`.
fn read(read: Result<Publishers, ()>) -> Preparation {
    let mut preparation = Preparation::new();
    let ticket = preparation.issue_read().unwrap();
    assert!(preparation.read_landed(ticket, read));
    preparation
}

fn form(version: &str) -> Form {
    Form {
        version: version.into(),
        license: "MIT".into(),
        source: "https://example.org/reviewer".into(),
        changes: "Reviews each change.".into(),
    }
}

#[test]
fn the_preparation_names_the_persona() {
    assert_eq!(
        prepare_title("Reviewer"),
        "Prepare Reviewer for publication"
    );
}

// --- The publishers ---------------------------------------------------------------

#[test]
fn one_verified_publisher_is_shown_as_it_is() {
    let preparation = read(scopes_case("one-scope"));
    let example = publisher("@example");
    assert_eq!(preparation.choice(), Choice::One(&example));
    assert_eq!(preparation.publisher(), Some(&example));
    assert!(!preparation.may_check_again());
}

#[test]
fn several_verified_publishers_are_offered_with_the_first_picked() {
    let mut preparation = read(scopes_case("two-scopes"));
    let Choice::Several { publishers, picked } = preparation.choice() else {
        panic!("several are offered: {:?}", preparation.choice());
    };
    assert_eq!(publishers.len(), 2);
    assert_eq!(picked.scope, "@acme");
    assert!(preparation.pick("@example"));
    assert_eq!(preparation.publisher().unwrap().scope, "@example");
    assert!(
        !preparation.pick("@typed"),
        "a name never verified is never picked"
    );
    assert_eq!(preparation.publisher().unwrap().scope, "@example");
}

#[test]
fn no_verified_publisher_shows_none_and_a_failed_read_is_told_apart() {
    for case in ["no-scopes", "key-not-listed", "scope-unknown", "not-mapped"] {
        let preparation = read(scopes_case(case));
        assert_eq!(preparation.choice(), Choice::None, "{case}");
        assert!(!preparation.may_check_again(), "{case}");
    }
    for case in ["vault-down", "registry-down", "agent-route-refused"] {
        let preparation = read(scopes_case(case));
        assert_eq!(preparation.choice(), Choice::Failed, "{case}");
        assert!(preparation.may_check_again(), "{case}");
    }
}

#[test]
fn check_again_only_follows_a_failed_read_and_only_its_newest_answer_is_heard() {
    let mut preparation = Preparation::new();
    assert_eq!(preparation.choice(), Choice::Reading);
    let first = preparation.issue_read().unwrap();
    assert_eq!(preparation.issue_read(), None, "one read at a time");
    assert!(preparation.read_landed(first, Err(())));
    assert_eq!(preparation.choice(), Choice::Failed);
    let again = preparation.issue_read().unwrap();
    assert!(
        !preparation.read_landed(first, scopes_case("one-scope")),
        "an earlier read's answer is not heard"
    );
    assert!(preparation.read_landed(again, scopes_case("two-scopes")));
    assert!(matches!(preparation.choice(), Choice::Several { .. }));
    assert_eq!(
        preparation.issue_read(),
        None,
        "a read list is not read again"
    );
}

#[test]
fn the_package_shown_is_the_persona_s_own_name() {
    assert_eq!(
        package_shown(&Slug::parse("reviewer").unwrap()),
        "persona-reviewer"
    );
}

// --- The request -------------------------------------------------------------------

#[test]
fn the_request_names_the_exact_digest_the_picked_publisher_and_the_typed_version() {
    let mut preparation = read(scopes_case("two-scopes"));
    preparation.pick("@example");
    let request = preparation
        .request(&digest(), &form(" 1.0.0 "), key("k1"))
        .unwrap();
    assert_eq!(
        request.params(),
        json!({
            "digest": DIGEST, "license": "MIT", "request_key": "k1", "scope": "example",
            "changes": ["Reviews each change."],
            "source": "https://example.org/reviewer", "version": "1.0.0",
        })
    );
}

#[test]
fn an_empty_version_lets_the_service_pick_it() {
    let preparation = read(scopes_case("one-scope"));
    let request = preparation
        .request(&digest(), &form(""), key("k1"))
        .unwrap();
    assert_eq!(request.version(), None);
    assert!(request.params().get("version").is_none());
}

#[test]
fn the_form_s_problems_send_nothing() {
    let preparation = read(scopes_case("one-scope"));
    let request = |form: Form| preparation.request(&digest(), &form, key("k"));
    assert_eq!(request(form("v1.0.0")), Err(Problem::Version));
    assert_eq!(request(form("1.0")), Err(Problem::Version));
    let mut blank = form("");
    blank.changes.clear();
    assert!(matches!(request(blank), Err(Problem::Changes(_))));
    let mut no_license = form("");
    no_license.license = "  ".into();
    assert_eq!(request(no_license), Err(Problem::License));
    let mut no_source = form("");
    no_source.source.clear();
    assert_eq!(request(no_source), Err(Problem::Source));
    let none = read(scopes_case("no-scopes"));
    assert_eq!(
        none.request(&digest(), &form(""), key("k")),
        Err(Problem::NoPublisher)
    );
}

#[test]
fn a_press_while_one_waits_sends_nothing() {
    let mut preparation = read(scopes_case("one-scope"));
    let request = preparation
        .request(&digest(), &form(""), key("k1"))
        .unwrap();
    preparation.sent(request);
    assert!(preparation.stage().waiting());
    assert_eq!(
        preparation.request(&digest(), &form(""), key("k2")),
        Err(Problem::Waiting)
    );
    assert!(!preparation.pick("@example"), "nor does a pick");
}

// --- Answers -------------------------------------------------------------------------

/// A preparation of the one verified publisher that sent `form` under key
/// `k1` and was answered with `outcome`.
fn answered(form: &Form, outcome: Result<Prepared, PrepareFailure>) -> Preparation {
    let mut preparation = read(scopes_case("one-scope"));
    let request = preparation.request(&digest(), form, key("k1")).unwrap();
    let ticket = preparation.sent(request);
    assert!(preparation.answered(ticket, outcome));
    preparation
}

#[test]
fn a_lost_answer_is_unknown_and_the_same_press_reuses_its_key() {
    let lost = Err(PrepareFailure::Unanswered { maybe_sent: true });
    let preparation = answered(&form("1.0.0"), lost);
    assert_eq!(preparation.stage(), &Stage::Unknown);
    assert!(preparation.stage().alert());
    let again = preparation
        .request(&digest(), &form("1.0.0"), key("k2"))
        .unwrap();
    assert_eq!(
        again.key().as_str(),
        "k1",
        "the very same request, the same key"
    );
}

#[test]
fn a_changed_press_after_a_lost_answer_takes_a_fresh_key() {
    let lost = || Err(PrepareFailure::Unanswered { maybe_sent: true });
    let preparation = answered(&form("1.0.0"), lost());
    let changed = preparation
        .request(&digest(), &form("1.0.1"), key("k2"))
        .unwrap();
    assert_eq!(changed.key().as_str(), "k2");

    // Another publisher is another request.
    let mut preparation = read(scopes_case("two-scopes"));
    let request = preparation
        .request(&digest(), &form("1.0.0"), key("k1"))
        .unwrap();
    let ticket = preparation.sent(request);
    preparation.answered(ticket, lost());
    assert!(preparation.pick("@example"));
    let other = preparation
        .request(&digest(), &form("1.0.0"), key("k2"))
        .unwrap();
    assert_eq!(other.key().as_str(), "k2");
}

#[test]
fn an_answer_that_couldn_t_be_read_also_keeps_its_key_for_the_same_press() {
    let preparation = answered(&form(""), Err(PrepareFailure::Malformed));
    assert_eq!(preparation.stage(), &Stage::Unreadable);
    let again = preparation
        .request(&digest(), &form(""), key("k2"))
        .unwrap();
    assert_eq!(again.key().as_str(), "k1");
}

#[test]
fn a_preparation_that_never_left_is_not_sent_and_keeps_no_key() {
    let unsent = Err(PrepareFailure::Unanswered { maybe_sent: false });
    let preparation = answered(&form(""), unsent);
    assert_eq!(preparation.stage(), &Stage::NotSent);
    let again = preparation
        .request(&digest(), &form(""), key("k2"))
        .unwrap();
    assert_eq!(again.key().as_str(), "k2");
}

#[test]
fn only_the_answer_to_the_send_waited_on_is_heard() {
    let mut preparation = read(scopes_case("one-scope"));
    let request = preparation
        .request(&digest(), &form(""), key("k1"))
        .unwrap();
    let first = preparation.sent(request.clone());
    let lost = Err(PrepareFailure::Unanswered { maybe_sent: true });
    preparation.answered(first, lost);
    let second = preparation.sent(request);
    assert!(!preparation.answered(first, Ok(Prepared::Unchanged)));
    assert!(preparation.stage().waiting());
    assert!(preparation.answered(second, Ok(Prepared::Unchanged)));
    assert!(!preparation.answered(second, Ok(Prepared::Unchanged)));
}

// --- The recorded replies ------------------------------------------------------------

/// The recorded `persona.publish_prepare` sample `case`: the request it
/// sent, built from typed values, and the app's reading of its reply.
fn recorded(case: &str) -> Result<Prepared, PrepareFailure> {
    let samples: Value =
        serde_json::from_str(fixture!("persona-authoring-v1.1/publish.json")).unwrap();
    let sample = &samples["samples"][case];
    let params = &sample["request"]["params"];
    let text = |member: &str| params[member].as_str().unwrap().to_owned();
    let version = params["version"]
        .as_str()
        .map(|v| crate::wire::persona_authoring::ExactVersion::parse(v).unwrap());
    let request = PrepareRelease::new(
        Digest::parse(&text("digest")).unwrap(),
        &publisher(&format!("@{}", text("scope"))),
        version,
        text("license"),
        text("source"),
        key(&text("request_key")),
    )
    .unwrap();
    let reply = &sample["reply"];
    if reply.get("code").is_some() {
        let error = CallError::Module(serde_json::from_value(reply.clone()).unwrap());
        prepare_reply(&request, Err(&error))
    } else {
        prepare_reply(&request, Ok(&serde_json::to_vec(reply).unwrap()))
    }
}

#[test]
fn release_unchanged_is_shown_as_nothing_changed_not_as_a_failure() {
    let preparation = answered(&form("1.0.0"), recorded("unchanged"));
    assert_eq!(preparation.stage(), &Stage::Unchanged);
    assert!(!preparation.stage().alert());
    assert_eq!(preparation.stage().words("Reviewer", Some("Studio")), None);
    assert_eq!(
        super::prepare::unchanged_headline("Reviewer"),
        "Nothing changed in Reviewer since its last release."
    );
}

#[test]
fn a_recorded_refusal_reads_in_plain_words() {
    let preparation = answered(&form("1.0.0"), recorded("version-exists"));
    let Stage::Refused(PrepareRefusal::VersionExists { .. }) = preparation.stage() else {
        panic!("refused: {:?}", preparation.stage());
    };
    assert!(preparation.stage().alert());
    assert_eq!(
        preparation
            .stage()
            .words("Reviewer", Some("Studio"))
            .unwrap(),
        "Reviewer 1.0.0 is already released. Choose another version."
    );
    let preparation = answered(&form(""), recorded("folder-write-error"));
    assert_eq!(
        preparation.stage().words("Reviewer", None).unwrap(),
        "The release folder couldn\u{2019}t be written on this computer."
    );
}

#[test]
fn a_prepared_release_shows_its_whole_manifest_and_folder() {
    let preparation = answered(&form(""), recorded("edited-fork"));
    let Stage::Prepared(release) = preparation.stage() else {
        panic!("prepared: {:?}", preparation.stage());
    };
    let lines: Vec<(&str, String)> = manifest_lines(release)
        .into_iter()
        .map(|line| (line.label, line.value))
        .collect();
    let expected = [
        ("Package", "@fixture/persona-fork"),
        ("Version", "1.0.0"),
        ("Title", "Catalog source"),
        ("Summary", "Source with direct pins."),
        ("License", "MIT"),
        ("Source", "https://example.test/persona-release"),
        ("Copied from", "@example/persona-source 1.0.0"),
        ("Builds on", "@example/persona-parent"),
        (
            "Includes",
            "No tool groups, 1 skill, 1 automation and 1 option",
        ),
        (
            "Needs",
            "@example/flow-inherited =1.2.3, @example/persona-parent =1.2.3, \
                 @example/skill-notes =2.1.0",
        ),
        ("Files", "ck.json, PROMPT.md (20 bytes)"),
        (
            "Folder",
            "/data/persona-releases/fixture/persona-fork/1.0.0",
        ),
    ]
    .map(|(label, value)| (label, value.to_owned()));
    assert_eq!(lines, expected);
}

// --- Once the preparation is answered -----------------------------------------------

/// A preparation of `@acme`, the first of two verified publishers, sent
/// under key `k1` and answered with the recorded folder of an edited fork.
fn written() -> Preparation {
    let mut preparation = read(scopes_case("two-scopes"));
    let request = preparation
        .request(&digest(), &form(""), key("k1"))
        .unwrap();
    let ticket = preparation.sent(request);
    assert!(preparation.answered(ticket, recorded("edited-fork")));
    preparation
}

#[test]
fn the_form_stands_until_a_press_is_sent_and_again_after_it_failed() {
    let mut preparation = read(scopes_case("two-scopes"));
    assert!(preparation.editable());
    let request = preparation
        .request(&digest(), &form(""), key("k1"))
        .unwrap();
    preparation.sent(request);
    assert!(!preparation.editable(), "not while the press waits");
    assert!(!preparation.pick("@example"));
    assert_eq!(preparation.publisher().unwrap().scope, "@acme");

    for outcome in [
        Err(PrepareFailure::Unanswered { maybe_sent: true }),
        Err(PrepareFailure::Unanswered { maybe_sent: false }),
        Err(PrepareFailure::Malformed),
        recorded("version-exists"),
    ] {
        let mut preparation = read(scopes_case("two-scopes"));
        let request = preparation
            .request(&digest(), &form(""), key("k1"))
            .unwrap();
        let ticket = preparation.sent(request);
        assert!(preparation.answered(ticket, outcome));
        let stage = preparation.stage().clone();
        assert!(preparation.editable(), "{stage:?}");
        assert_eq!(preparation.prepared(), None, "{stage:?}");
        assert!(
            preparation.pick("@example"),
            "{stage:?}: the form stands again"
        );
        assert_eq!(preparation.publisher().unwrap().scope, "@example");
        assert!(
            preparation.request(&digest(), &form(""), key("k2")).is_ok(),
            "{stage:?}"
        );
    }
}

#[test]
fn a_written_folder_takes_no_other_publisher_and_no_further_preparation() {
    let mut preparation = written();
    assert!(!preparation.editable());
    assert!(
        !preparation.pick("@example"),
        "a verified name is not picked once the folder is written"
    );
    assert_eq!(preparation.publisher().unwrap().scope, "@acme");
    for version in ["", "1.0.1"] {
        assert_eq!(
            preparation.request(&digest(), &form(version), key("k2")),
            Err(Problem::Settled),
            "{version:?}"
        );
    }
    let (folder, under) = preparation.prepared().expect("the folder is written");
    assert_eq!(
        folder.path(),
        "/data/persona-releases/fixture/persona-fork/1.0.0"
    );
    assert_eq!(under.scope, "@acme");
    assert_eq!(
        Problem::Settled.words(),
        "What was shown has changed since. Nothing was sent."
    );

    // Nothing changed since the last release settles the preparation too:
    // its one verified name, picked already, isn't picked again.
    let mut unchanged = answered(&form("1.0.0"), recorded("unchanged"));
    assert!(!unchanged.editable());
    assert!(!unchanged.pick("@example"));
    assert_eq!(
        unchanged.request(&digest(), &form("1.0.0"), key("k2")),
        Err(Problem::Settled)
    );
    assert_eq!(unchanged.prepared(), None);
}

#[test]
fn the_written_folder_belongs_to_the_publisher_its_request_went_out_under() {
    let mut preparation = read(scopes_case("two-scopes"));
    let request = preparation
        .request(&digest(), &form(""), key("k1"))
        .unwrap();
    // A pick made after the request was built changes the form, not the
    // request that goes out, so not the folder it writes.
    assert!(preparation.pick("@example"));
    let ticket = preparation.sent(request);
    assert!(preparation.answered(ticket, recorded("edited-fork")));
    assert_eq!(preparation.publisher().unwrap().scope, "@example");
    let under = preparation
        .prepared()
        .map(|(_, under)| under.scope.as_str());
    assert_eq!(under, Some("@acme"));

    // The second name, picked before the request is built, is the one its
    // folder belongs to.
    let mut preparation = read(scopes_case("two-scopes"));
    assert!(preparation.pick("@example"));
    let request = preparation
        .request(&digest(), &form(""), key("k1"))
        .unwrap();
    assert_eq!(request.params()["scope"], "example");
    let ticket = preparation.sent(request);
    assert!(preparation.answered(ticket, recorded("edited-fork")));
    let under = preparation
        .prepared()
        .map(|(_, under)| under.scope.as_str());
    assert_eq!(under, Some("@example"));
}

// --- The input gate ------------------------------------------------------------------

#[test]
fn the_gate_authorises_exactly_the_request_but_its_key() {
    let preparation = read(scopes_case("one-scope"));
    let request = preparation
        .request(&digest(), &form("1.0.0"), key("k1"))
        .unwrap();
    let operation = operation(&ComputerId::new("here"), &request);
    assert_eq!(operation.kind, "persona.publish_prepare");
    assert_eq!(operation.target, format!("here:{DIGEST}"));
    assert!(!operation.choice.contains("k1"));
    assert!(operation.choice.contains("\"version\":\"1.0.0\""));
    assert!(operation.choice.contains("\"scope\":\"example\""));
    assert!(operation.choice.contains("Reviews each change."));
    let mut edited = form("1.0.0");
    edited.changes = "Reviews a different file.".into();
    let edited = preparation.request(&digest(), &edited, key("k1")).unwrap();
    assert_ne!(
        super::prepare::operation(&ComputerId::new("here"), &edited),
        operation
    );
    let other = preparation
        .request(&digest(), &form("1.0.1"), key("k1"))
        .unwrap();
    assert_ne!(
        super::prepare::operation(&ComputerId::new("here"), &other),
        operation
    );
}

// --- The final review and the publication --------------------------------------------

mod release {
    //! The final review against the tagged catalog-release-v1 recordings,
    //! over a folder prepared as persona-authoring-v1.1 `publish.json`
    //! records it.

    use serde_json::{Value, json};
    use subc_client_rs::CallError;

    use super::{publisher, recorded};
    use crate::panes::persona_authoring::ComputerId;
    use crate::panes::persona_publish::prepare::PREPARED_NOTE;
    use crate::panes::persona_publish::release::{
        CONFIRM, Problem, REGISTRY_REFUSALS, Release, Review, ReviewFailure, Stage, Standing,
        file_lines, fork_of, license_line, manifest_note, operation, package_line, publish_title,
        publish_to,
    };
    use crate::wire::Op;
    use crate::wire::persona_authoring::publish::{Prepared, PreparedRelease};
    use crate::wire::projects::release::{
        Published, Refusal, ReleaseFolder, ReleaseReview, Reply, Sha256,
    };

    mod confirmation;

    /// The digest of the recorded preview, `preview.json`.
    const RECORDED_DIGEST: &str =
        "e328bd7456a462f1f4bc3117e34e901c6cd3324f7b99967fb730829e07ae454d";

    fn rows(text: &str) -> Vec<Value> {
        serde_json::from_str(text).unwrap()
    }

    fn sha(digest: &str) -> Sha256 {
        serde_json::from_value(json!(digest)).unwrap()
    }

    mod catalog_content_proof {
        use super::*;

        fn sample(name: &str) -> Value {
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/catalog-release-v1")
                .join(format!("preview-expect-{name}.json"));
            let [one]: [Value; 1] = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            assert_eq!(one["case"], name);
            assert_eq!(one["caller"], "direct");
            assert_eq!(one["method"], "catalog.preview_release");
            one
        }

        fn start(name: &str) -> Release {
            let book: Value =
                serde_json::from_str(fixture!("persona-authoring-v1.2/publish.json")).unwrap();
            let first = &book["samples"]["first"];
            let params = &first["request"]["params"];
            let mut answer = first["reply"].clone();
            if name == "changed-setting" {
                answer["result"]["preview"]["title"] = json!("Review");
            }
            let owner = publisher("@fixture");
            let request = super::super::PrepareRelease::new(
                super::super::Digest::parse(params["digest"].as_str().unwrap()).unwrap(),
                &owner,
                None,
                params["license"].as_str().unwrap().into(),
                params["source"].as_str().unwrap().into(),
                super::super::key("release-first"),
            )
            .unwrap();
            let Ok(Prepared::Release(prepared)) =
                super::super::prepare_reply(&request, Ok(&serde_json::to_vec(&answer).unwrap()))
            else {
                panic!("the first preparation")
            };
            Release::new(&prepared, &owner)
        }

        #[test]
        fn sends_the_original_preview_and_exact_prompt_digest_in_one_request() {
            for name in [
                "match",
                "changed-prompt",
                "changed-setting",
                "extra-file",
                "duplicate-key",
            ] {
                let release = start(name);
                let mut expected = sample(name)["request"].clone();
                assert_eq!(
                    expected["release_dir"],
                    "/path/on/receiving-computer/release"
                );
                expected["release_dir"] =
                    json!("/data/persona-releases/fixture/persona-triage/1.0.0");
                let call = release.folder().preview();
                assert_eq!(call.op(), Op::CatalogPreviewRelease);
                assert_eq!(call.params(), &expected, "{name}");
            }
        }

        #[test]
        fn a_paired_desktop_receives_the_same_content_proof() {
            let direct = sample("match");
            let [paired]: [Value; 1] = serde_json::from_str(fixture!(
                "catalog-release-v1/preview-expect-match-paired-desktop.json"
            ))
            .unwrap();
            assert_eq!(paired["caller"], "paired-desktop");
            assert_eq!(paired["method"], direct["method"]);
            assert_eq!(paired["request"], direct["request"]);
            assert_eq!(paired["reply"], direct["reply"]);
            let mut release = start("match");
            let ticket = release.issue_read().unwrap();
            let answer = release.folder().preview_reply(bytes(&paired["reply"]));
            assert!(release.read_landed(ticket, answer));
            let digest = sha(paired["reply"]["result"]["release_digest"]
                .as_str()
                .unwrap());
            assert!(release.request(&digest, "paired-press").is_ok());
        }

        #[test]
        fn only_the_proven_review_can_make_a_request() {
            let sample = sample("match");
            let mut release = start("match");
            let ticket = release.issue_read().unwrap();
            let answer = release.folder().preview_reply(bytes(&sample["reply"]));
            assert!(release.read_landed(ticket, answer));
            let digest = &sample["reply"]["result"]["release_digest"];
            let attempt = release
                .request(&sha(digest.as_str().unwrap()), "only-this-press")
                .unwrap()
                .request();
            assert_eq!(
                attempt.params(),
                &json!({"release_dir":"/data/persona-releases/fixture/persona-triage/1.0.0","scope":"@fixture","release_digest":digest,"registry":"https://registry.example","request_key":"only-this-press"})
            );
        }

        #[test]
        fn changed_incomplete_and_duplicate_previews_never_enable_publish() {
            let proof = sample("match");
            let digest = sha(proof["reply"]["result"]["release_digest"].as_str().unwrap());
            for name in [
                "changed-prompt",
                "changed-setting",
                "extra-file",
                "duplicate-key",
            ] {
                let mut release = start(name);
                let ticket = release.issue_read().unwrap();
                let failure = sample(name);
                let answer = release.folder().preview_reply(bytes(&failure["reply"]));
                assert!(matches!(&answer, Reply::Refused(_)), "{name}");
                assert!(release.read_landed(ticket, answer));
                assert!(matches!(
                    release.review(),
                    Review::Failed(ReviewFailure::Refused(_))
                ));
                assert_eq!(
                    release.request(&digest, "not-sent").unwrap_err(),
                    Problem::NotReviewed
                );
            }
        }

        #[test]
        fn same_release_without_the_positive_confirmation_is_not_enough() {
            let mut release = start("match");
            let old = rows(fixture!("catalog-release-v1/preview-persona.json")).remove(0);
            let ticket = release.issue_read().unwrap();
            let answer = release.folder().preview_reply(bytes(&old));
            assert!(release.read_landed(ticket, answer));
            assert!(
                matches!(release.review(), Review::Failed(_)),
                "old reply enabled publication"
            );
        }
    }

    fn bytes(reply: &Value) -> Result<Vec<u8>, CallError> {
        if reply.get("code").is_some() {
            return Err(CallError::Module(
                serde_json::from_value(reply.clone()).unwrap(),
            ));
        }
        Ok(serde_json::to_vec(reply).unwrap())
    }

    fn lost() -> CallError {
        CallError::OutcomeUnknown("no answer came".into())
    }

    /// The folder the recorded preparation of an edited fork wrote.
    fn prepared() -> PreparedRelease {
        match recorded("edited-fork") {
            Ok(Prepared::Release(release)) => *release,
            other => panic!("a recorded release: {other:?}"),
        }
    }

    /// The recorded refusal of `code` in `paired-refusals.json` for
    /// `method`.
    fn refusal(method: &str, code: &str) -> Value {
        rows(fixture!("catalog-release-v1/paired-refusals.json"))
            .into_iter()
            .find(|row| row["method"] == method && row["reply"]["code"] == code)
            .unwrap_or_else(|| panic!("no {method} {code}"))["reply"]
            .clone()
    }

    /// Exercise the package-by-package outcome rules with Catalog's
    /// recorded three-skill review. The persona editor must reject this
    /// as an actual response to Prepare, as checked below.
    fn reviewed() -> Release {
        let mut release = Release::new(&prepared(), &publisher("@example"));
        let generic = ReleaseFolder::new(release.folder().release_dir(), &publisher("@example"));
        let Reply::Read(review) =
            generic.preview_reply(bytes(&rows(fixture!("catalog-release-v1/preview.json"))[0]))
        else {
            panic!("the recorded skill release")
        };
        assert_eq!(review.packages().len(), 3);
        assert_eq!(review.digest().as_str(), RECORDED_DIGEST);
        release.reviewed_as(review);
        release
    }

    fn review_of(release: &Release) -> ReleaseReview {
        match release.review() {
            Review::Ready(review) => review.clone(),
            other => panic!("a review: {other:?}"),
        }
    }

    /// `release` after a press under `key` that was answered with `reply`,
    /// read for its review as the app reads it.
    fn published(
        release: &mut Release,
        key: &str,
        reply: Result<Vec<u8>, CallError>,
    ) -> PublishedKey {
        let request = release.request(&sha(RECORDED_DIGEST), key).unwrap();
        let sent = request.key().to_owned();
        let read = request.review().publish_reply(reply);
        let ticket = release.sent(request);
        assert!(release.answered(ticket, read));
        PublishedKey(sent)
    }

    /// The key a press went out under.
    struct PublishedKey(String);

    fn publication(index: usize) -> Result<Vec<u8>, CallError> {
        bytes(&rows(fixture!("catalog-release-v1/publish.json"))[index])
    }

    #[test]
    fn one_persona_in_the_actual_version_folder_is_reviewed_without_rewriting_the_path() {
        let Ok(Prepared::Release(prepared)) = recorded("first") else {
            panic!("expected a prepared release")
        };
        let mut release = Release::new(&prepared, &publisher("@fixture"));
        let request = release.folder().preview();
        assert_eq!(request.op(), Op::CatalogPreviewRelease);
        let version_dir = "/data/persona-releases/fixture/persona-triage/1.0.0";
        assert_eq!(request.params()["release_dir"], version_dir);
        let digest = "599a1a74a8db7dbbf08844988f680ce737e73b6d1dccf8bef7069ca95eda9970";
        let [preview]: [Value; 1] = rows(fixture!("catalog-release-v1/preview-persona.json"))
            .try_into()
            .unwrap();
        let [refusal]: [Value; 1] = rows(fixture!(
            "catalog-release-v1/preview-package-folder-refused.json"
        ))
        .try_into()
        .unwrap();
        let old = release.issue_read().unwrap();
        let failed = release.folder().preview_reply(bytes(&refusal));
        assert!(release.read_landed(old, failed));
        assert!(
            matches!(release.review(), Review::Failed(ReviewFailure::Refused(Refusal::Other(code))) if code == "invalid_params")
        );
        assert_eq!(
            release.request(&sha(digest), "no-review").unwrap_err(),
            Problem::NotReviewed
        );
        assert!(release.may_check_again());
        let ticket = release.issue_read().unwrap();
        assert!(!release.read_landed(old, release.folder().preview_reply(bytes(&preview))));
        let reply = release.folder().preview_reply(bytes(&preview));
        assert!(release.read_landed(ticket, reply));
        assert_eq!(
            release.review(),
            Review::Failed(&ReviewFailure::NoAnswer),
            "the recorded preview has no proof for the prepared files"
        );
        assert_eq!(
            release.request(&sha(digest), "no-proof").unwrap_err(),
            Problem::NotReviewed
        );
        assert_eq!(release.stage(), &Stage::Ready);
    }

    #[test]
    fn the_final_review_reads_the_prepared_folder_under_its_publisher() {
        let prepared = prepared();
        let mut release = Release::new(&prepared, &publisher("@fixture"));
        assert_eq!(release.review(), Review::Reading);
        let request = release.folder().preview();
        assert_eq!(request.op(), Op::CatalogPreviewRelease);
        assert_eq!(request.params()["release_dir"], prepared.path());
        assert_eq!(request.params()["scope"], "@fixture");
        let ticket = release.issue_read().unwrap();
        assert_eq!(release.issue_read(), None, "one read at a time");
        let mut wrong_packages = rows(fixture!("catalog-release-v1/preview.json"))[0].clone();
        wrong_packages["result"]["expect_matched"] = json!(true);
        let reply = release.folder().preview_reply(bytes(&wrong_packages));
        assert!(release.read_landed(ticket, reply));
        assert_eq!(release.review(), Review::Failed(&ReviewFailure::NoAnswer));
        assert_eq!(
            release.request(&sha(RECORDED_DIGEST), "k1").unwrap_err(),
            Problem::NotReviewed
        );
        let ticket = release.issue_read().unwrap();
        let answer = json!({"result": {"expect_matched": true, "packages": [{"archive_sha256":"d".repeat(64), "kind":"persona", "name":"@fixture/persona-fork", "version":"1.0.0"}],"release_digest":"b".repeat(64)}});
        let reply = release.folder().preview_reply(bytes(&answer));
        assert!(release.read_landed(ticket, reply));
        let review = review_of(&release);
        assert_eq!(review.digest().as_str(), "b".repeat(64));
        assert_eq!(review.packages().len(), 1);
        assert_eq!(review.packages()[0].name, prepared.manifest().name);
        let publication = release.request(review.digest(), "k2").unwrap().request();
        assert_eq!(publication.params()["release_dir"], prepared.path());
        assert_eq!(publication.params()["scope"], "@fixture");
        assert_eq!(publication.params()["release_digest"], "b".repeat(64));
        assert!(!release.may_check_again());
        assert_eq!(release.issue_read(), None, "a read review is read once");
    }

    #[test]
    fn a_failed_review_is_told_apart_and_check_again_only_reads_it_again() {
        let mut release = Release::new(&prepared(), &publisher("@example"));
        let first = release.issue_read().unwrap();
        assert!(release.read_landed(first, Reply::NoAnswer(lost())));
        assert_eq!(release.review(), Review::Failed(&ReviewFailure::NoAnswer));
        assert!(release.may_check_again());
        let second = release.issue_read().unwrap();
        let refused = release.folder().preview_reply(bytes(&refusal(
            "catalog.preview_release",
            "write_not_permitted",
        )));
        assert!(
            !release.read_landed(first, Reply::NoAnswer(lost())),
            "only the newest read is heard"
        );
        assert!(release.read_landed(second, refused));
        assert_eq!(
            release.review(),
            Review::Failed(&ReviewFailure::Refused(Refusal::WriteNotPermitted))
        );
        assert_eq!(release.stage(), &Stage::Ready, "a read publishes nothing");
    }

    #[test]
    fn publish_quotes_the_digest_the_review_gave() {
        let unread = Release::new(&prepared(), &publisher("@example"));
        assert_eq!(
            unread.request(&sha(RECORDED_DIGEST), "k1").unwrap_err(),
            Problem::NotReviewed
        );
        let release = reviewed();
        let request = release.request(&sha(RECORDED_DIGEST), "k1").unwrap();
        let built = request.request();
        assert_eq!(built.op(), Op::CatalogPublishRelease);
        assert_eq!(
            built.params(),
            &json!({
                "registry": "https://registry.example",
                "release_digest": RECORDED_DIGEST,
                "release_dir": prepared().path(),
                "request_key": "k1",
                "scope": "@example",
            })
        );
    }

    #[test]
    fn a_press_drawn_with_another_digest_sends_nothing() {
        let release = reviewed();
        let stale = sha(&"0".repeat(64));
        assert_eq!(release.request(&stale, "k1").unwrap_err(), Problem::Changed);
    }

    #[test]
    fn a_press_while_one_waits_sends_nothing() {
        let mut release = reviewed();
        let request = release.request(&sha(RECORDED_DIGEST), "k1").unwrap();
        release.sent(request);
        assert!(release.stage().waiting());
        assert_eq!(
            release.request(&sha(RECORDED_DIGEST), "k2").unwrap_err(),
            Problem::Waiting
        );
    }

    #[test]
    fn a_lost_answer_is_unknown_and_the_same_press_reuses_its_key() {
        let mut release = reviewed();
        published(&mut release, "k1", Err(lost()));
        assert_eq!(release.stage(), &Stage::Unknown);
        assert!(release.stage().alert());
        assert_eq!(
            release
                .stage()
                .words("Reviewer", &publisher("@example"), Some("Studio"))
                .unwrap(),
            "It isn\u{2019}t known whether Reviewer was published. Publish publicly again asks \
             for the same release, and it can\u{2019}t be published twice."
        );
        let again = release.request(&sha(RECORDED_DIGEST), "k2").unwrap();
        assert_eq!(again.key(), "k1", "the very same request, the same key");
    }

    #[test]
    fn a_changed_press_after_a_lost_answer_takes_a_fresh_key() {
        let mut release = reviewed();
        published(&mut release, "k1", Err(lost()));
        let other = json!({"result": {
            "packages": [{
                "archive_sha256": "d".repeat(64), "kind": "persona",
                "name": "@example/persona-reviewer", "version": "1.0.1",
            }],
            "release_digest": "c".repeat(64),
        }});
        let Reply::Read(review) = review_of(&release).folder().preview_reply(bytes(&other)) else {
            panic!("a review of another release");
        };
        release.reviewed_as(review);
        let changed = release.request(&sha(&"c".repeat(64)), "k2").unwrap();
        assert_eq!(changed.key(), "k2");
    }

    #[test]
    fn an_answer_that_couldn_t_be_read_also_keeps_its_key_for_the_same_press() {
        let mut release = reviewed();
        published(&mut release, "k1", Ok(b"{\"result\": {}}".to_vec()));
        assert_eq!(release.stage(), &Stage::Unreadable);
        let again = release.request(&sha(RECORDED_DIGEST), "k2").unwrap();
        assert_eq!(again.key(), "k1");
    }

    #[test]
    fn a_publication_that_never_left_is_not_sent_and_keeps_an_earlier_lost_key() {
        let mut release = reviewed();
        let request = release.request(&sha(RECORDED_DIGEST), "k1").unwrap();
        let ticket = release.sent(request);
        assert!(release.never_left(ticket));
        assert_eq!(release.stage(), &Stage::NotSent);
        assert_eq!(
            release.request(&sha(RECORDED_DIGEST), "k2").unwrap().key(),
            "k2",
            "nothing left, so nothing to repeat"
        );

        published(&mut release, "k2", Err(lost()));
        let request = release.request(&sha(RECORDED_DIGEST), "k3").unwrap();
        let ticket = release.sent(request);
        assert!(release.never_left(ticket));
        assert_eq!(
            release.stage(),
            &Stage::Unknown,
            "a press that never left settles nothing of the lost one"
        );
        assert_eq!(
            release.request(&sha(RECORDED_DIGEST), "k4").unwrap().key(),
            "k2",
            "the lost request is still the one whose outcome isn't known"
        );
    }

    fn declined() -> Result<Vec<u8>, CallError> {
        bytes(&refusal("catalog.publish_release", "operator_declined"))
    }

    /// A refusal with a code the recordings don't show.
    fn unknown_code() -> Result<Vec<u8>, CallError> {
        bytes(&json!({"code": "registry_hiccup", "detail": null, "message": "refused"}))
    }

    /// A failure that proves the call never left this computer.
    fn never_left() -> CallError {
        CallError::DaemonTooOld {
            daemon_ver: "0.38.0".into(),
        }
    }

    /// What a later press of Publish publicly met: none when it found it
    /// couldn't send, otherwise the service's answer.
    type Answer = Option<Result<Vec<u8>, CallError>>;

    /// A later press of Publish publicly on `release` under the fresh key
    /// `key`: it found it couldn't send when `answer` is none, and was
    /// answered with `answer` otherwise. Returns the key it went out under.
    fn pressed_again(release: &mut Release, key: &str, answer: Answer) -> String {
        let request = release.request(&sha(RECORDED_DIGEST), key).unwrap();
        let sent = request.key().to_owned();
        let read = answer.map(|answer| request.review().publish_reply(answer));
        let ticket = release.sent(request);
        match read {
            Some(read) => assert!(release.answered(ticket, read)),
            None => assert!(release.never_left(ticket)),
        }
        sent
    }

    /// The later presses that settle nothing of an earlier publication
    /// whose outcome isn't known, by name.
    fn failed_retries() -> [(&'static str, Answer); 6] {
        [
            ("found it couldn't send", None),
            ("answered that it never left", Some(Err(never_left()))),
            ("declined", Some(declined())),
            (
                "refused for want of a key",
                Some(bytes(&refusal(
                    "catalog.publish_release",
                    "publisher_key_missing",
                ))),
            ),
            ("refused with an unknown code", Some(unknown_code())),
            ("lost", Some(Err(lost()))),
        ]
    }

    #[test]
    fn a_later_press_that_failed_never_settles_a_lost_publication() {
        for (how, answer) in failed_retries() {
            let mut release = reviewed();
            let PublishedKey(first) = published(&mut release, "k1", Err(lost()));
            assert_eq!(release.stage(), &Stage::Unknown);
            let again = pressed_again(&mut release, "k2", answer);
            assert_eq!(again, first, "{how}: the same request, the same key");
            assert_eq!(release.stage(), &Stage::Unknown, "{how}");
            assert!(release.stage().alert(), "{how}");
            assert!(release.may_be_published(), "{how}");
            assert_eq!(
                release
                    .stage()
                    .words("Reviewer", &publisher("@example"), Some("Studio"))
                    .unwrap(),
                "It isn\u{2019}t known whether Reviewer was published. Publish publicly again \
                 asks for the same release, and it can\u{2019}t be published twice.",
                "{how}"
            );
            assert_eq!(
                release.request(&sha(RECORDED_DIGEST), "k3").unwrap().key(),
                first,
                "{how}: the next press still asks under the lost key"
            );
        }
    }

    #[test]
    fn a_later_press_that_failed_after_an_unreadable_answer_keeps_it_unsettled() {
        for (how, answer) in failed_retries() {
            let mut release = reviewed();
            published(&mut release, "k1", Ok(b"{\"result\": {}}".to_vec()));
            assert_eq!(release.stage(), &Stage::Unreadable);
            let again = pressed_again(&mut release, "k2", answer);
            assert_eq!(again, "k1", "{how}");
            let expected = if how == "lost" {
                Stage::Unknown
            } else {
                Stage::Unreadable
            };
            assert_eq!(release.stage(), &expected, "{how}");
            assert!(release.may_be_published(), "{how}");
            assert_eq!(
                release.request(&sha(RECORDED_DIGEST), "k3").unwrap().key(),
                "k1",
                "{how}"
            );
        }
    }

    #[test]
    fn an_unknown_refusal_code_leaves_the_publication_unknown() {
        let mut release = reviewed();
        let PublishedKey(first) = published(&mut release, "k1", unknown_code());
        assert_eq!(release.stage(), &Stage::Unknown);
        assert!(release.may_be_published());
        assert_eq!(
            release.request(&sha(RECORDED_DIGEST), "k2").unwrap().key(),
            first,
            "the next press asks for the same release under the same key"
        );
    }

    /// The recorded review's three packages, in its order.
    const PACKAGES: [&str; 3] = [
        "@example/skill-alpha",
        "@example/skill-bravo",
        "@example/skill-zulu",
    ];

    /// A synthetic answer to a publication of the recorded review, shaped
    /// as the pinned `publish.json`: each package at 1.0.0 with `status`,
    /// or refused with the code after `refused:`.
    fn answer(statuses: [&str; 3]) -> Result<Vec<u8>, CallError> {
        let packages: Vec<Value> = PACKAGES
            .iter()
            .zip(statuses)
            .map(|(name, status)| match status.strip_prefix("refused:") {
                Some(code) => json!({
                    "code": code, "field": "archive", "message": "refused",
                    "name": name, "status": "refused", "version": "1.0.0",
                }),
                None => json!({"name": name, "status": status, "version": "1.0.0"}),
            })
            .collect();
        bytes(&json!({"result": {"packages": packages}}))
    }

    /// The recorded first answer's packages: alpha published, bravo refused
    /// for the registry's storage limit, zulu held already.
    const PARTIAL: [Standing; 3] = [
        Standing::Published,
        Standing::NotPublished,
        Standing::AlreadyPublished,
    ];

    /// The same once a later press may have uploaded bravo.
    const BRAVO_UNCONFIRMED: [Standing; 3] = [
        Standing::Published,
        Standing::Unconfirmed,
        Standing::AlreadyPublished,
    ];

    /// What the outcome of `release`, a publication of Reviewer, says: its
    /// headline and the words for each package.
    fn outcome_of(release: &Release) -> (String, Vec<String>) {
        release
            .outcome("Reviewer")
            .expect("an answer with packages")
    }

    /// Later presses proven to have uploaded nothing.
    fn uploaded_nothing() -> [(&'static str, Answer); 4] {
        [
            ("found it couldn't send", None),
            ("answered that it never left", Some(Err(never_left()))),
            ("declined", Some(declined())),
            (
                "refused for want of a key",
                Some(bytes(&refusal(
                    "catalog.publish_release",
                    "publisher_key_missing",
                ))),
            ),
        ]
    }

    /// Later presses that may have reached the registry and gave no
    /// package's outcome.
    fn may_have_uploaded() -> [(&'static str, Answer); 3] {
        [
            ("lost", Some(Err(lost()))),
            ("unreadable", Some(Ok(b"{\"result\": {}}".to_vec()))),
            ("refused with an unknown code", Some(unknown_code())),
        ]
    }

    #[test]
    fn a_later_press_that_uploaded_nothing_leaves_a_partial_answer_as_it_was() {
        for (how, answer) in uploaded_nothing() {
            let mut release = reviewed();
            let PublishedKey(first) = published(&mut release, "k1", publication(0));
            let partial = release.stage().clone();
            assert!(matches!(partial, Stage::Published(_)) && !partial.done());
            assert_eq!(release.standings(), PARTIAL);
            let again = pressed_again(&mut release, "k2", answer);
            assert_eq!(again, first, "{how}");
            assert_eq!(release.stage(), &partial, "{how}");
            assert_eq!(release.standings(), PARTIAL, "{how}");
            let (headline, lines) = outcome_of(&release);
            assert_eq!(
                headline, "Part of Reviewer wasn\u{2019}t published.",
                "{how}"
            );
            assert_eq!(
                lines[1], "@example/skill-bravo 1.0.0 wasn\u{2019}t published.",
                "{how}"
            );
            assert!(release.may_be_published(), "{how}");

            let PublishedKey(last) = published(&mut release, "k3", publication(1));
            assert_eq!(last, first, "{how}");
            assert!(release.stage().done(), "{how}");
        }
    }

    #[test]
    fn a_later_press_that_may_have_uploaded_leaves_refused_packages_unconfirmed() {
        for (how, answer) in may_have_uploaded() {
            let mut release = reviewed();
            let PublishedKey(first) = published(&mut release, "k1", publication(0));
            let partial = release.stage().clone();
            let again = pressed_again(&mut release, "k2", answer);
            assert_eq!(again, first, "{how}: the same request, the same key");
            assert_eq!(
                release.stage(),
                &partial,
                "{how}: the packages the answer gave stay shown"
            );
            assert_eq!(release.standings(), BRAVO_UNCONFIRMED, "{how}");
            assert!(!release.stage().done(), "{how}");
            assert!(release.may_be_published(), "{how}");
            assert_eq!(
                outcome_of(&release),
                (
                    "Publication of Reviewer isn\u{2019}t confirmed.".to_owned(),
                    vec![
                        "@example/skill-alpha 1.0.0 is published.".to_owned(),
                        "Publication of @example/skill-bravo 1.0.0 isn\u{2019}t confirmed."
                            .to_owned(),
                        "@example/skill-zulu 1.0.0 was already published.".to_owned(),
                    ]
                ),
                "{how}"
            );

            // No later press that uploaded nothing makes bravo refused again.
            for (then, answer) in uploaded_nothing() {
                let again = pressed_again(&mut release, "k3", answer);
                assert_eq!(again, first, "{how}, then {then}");
                assert_eq!(release.standings(), BRAVO_UNCONFIRMED, "{how}, then {then}");
            }
            assert_eq!(
                release.request(&sha(RECORDED_DIGEST), "k4").unwrap().key(),
                first,
                "{how}"
            );
            let PublishedKey(last) = published(&mut release, "k4", publication(1));
            assert_eq!(last, first, "{how}");
            assert!(release.stage().done(), "{how}");
            assert_eq!(
                outcome_of(&release).0,
                "Reviewer is published in Catalog.",
                "{how}"
            );
        }
    }

    #[test]
    fn only_the_registry_s_explicit_refusal_says_a_package_wasn_t_published() {
        for code in REGISTRY_REFUSALS {
            let mut release = reviewed();
            let refused = format!("refused:{code}");
            published(
                &mut release,
                "k1",
                answer(["published", refused.as_str(), "already_published"]),
            );
            assert_eq!(release.standings(), PARTIAL, "{code}");
            assert_eq!(
                outcome_of(&release).0,
                "Part of Reviewer wasn\u{2019}t published.",
                "{code}"
            );
        }
        for code in [
            "registry_timeout",
            "registry_transport",
            "registry_http_error",
            "json_too_large",
            "invalid_reply",
            "registry_redirect_invalid",
            "registry_redirect_limit",
            "registry_not_allowlisted",
        ] {
            let mut release = reviewed();
            let refused = format!("refused:{code}");
            let PublishedKey(first) = published(
                &mut release,
                "k1",
                answer(["published", refused.as_str(), "already_published"]),
            );
            assert_eq!(release.standings(), BRAVO_UNCONFIRMED, "{code}");
            let (headline, lines) = outcome_of(&release);
            assert_eq!(
                headline, "Publication of Reviewer isn\u{2019}t confirmed.",
                "{code}"
            );
            assert_eq!(
                lines[1], "Publication of @example/skill-bravo 1.0.0 isn\u{2019}t confirmed.",
                "{code}"
            );
            assert!(!release.stage().done(), "{code}");
            assert_eq!(
                release.request(&sha(RECORDED_DIGEST), "k2").unwrap().key(),
                first,
                "{code}: the next press resumes it under the same key"
            );
        }
    }

    #[test]
    fn an_explicit_refusal_after_a_lost_press_proves_nothing() {
        let mut release = reviewed();
        let PublishedKey(first) = published(&mut release, "k1", Err(lost()));
        assert_eq!(release.stage(), &Stage::Unknown);
        let again = pressed_again(
            &mut release,
            "k2",
            Some(answer([
                "published",
                "refused:version_exists",
                "already_published",
            ])),
        );
        assert_eq!(again, first);
        assert_eq!(
            release.standings(),
            BRAVO_UNCONFIRMED,
            "the lost press may have uploaded it"
        );
        assert_eq!(
            outcome_of(&release).0,
            "Publication of Reviewer isn\u{2019}t confirmed."
        );
        assert_eq!(
            release.request(&sha(RECORDED_DIGEST), "k3").unwrap().key(),
            first
        );
    }

    #[test]
    fn a_confirmed_package_stays_confirmed_and_an_unconfirmed_one_is_never_refused_again() {
        let mut release = reviewed();
        let PublishedKey(first) = published(&mut release, "k1", publication(0));
        pressed_again(&mut release, "k2", Some(Err(lost())));
        assert_eq!(release.standings(), BRAVO_UNCONFIRMED);
        let PublishedKey(again) = published(
            &mut release,
            "k3",
            answer([
                "refused:storage_limit",
                "refused:storage_limit",
                "already_published",
            ]),
        );
        assert_eq!(again, first);
        assert_eq!(
            release.standings(),
            BRAVO_UNCONFIRMED,
            "alpha stays published and bravo unconfirmed"
        );
        assert_eq!(
            outcome_of(&release).1[0],
            "@example/skill-alpha 1.0.0 is published."
        );
        let PublishedKey(last) = published(
            &mut release,
            "k4",
            answer(["already_published", "published", "already_published"]),
        );
        assert_eq!(last, first);
        assert!(release.stage().done());
        assert_eq!(outcome_of(&release).0, "Reviewer is published in Catalog.");
    }

    #[test]
    fn the_manifest_says_nothing_is_published_only_while_nothing_may_be() {
        let note = |release: Option<&Release>| manifest_note(release, "Reviewer", Some("Studio"));
        let yet = (PREPARED_NOTE.to_owned(), false);
        let unknown = (
            "It isn\u{2019}t known whether Reviewer was published. Publish publicly again asks \
             for the same release, and it can\u{2019}t be published twice."
                .to_owned(),
            true,
        );
        assert_eq!(note(None), yet, "no review yet");
        let mut release = reviewed();
        assert_eq!(note(Some(&release)), yet, "reviewed, not pressed");

        let request = release.request(&sha(RECORDED_DIGEST), "k1").unwrap();
        let ticket = release.sent(request);
        assert_eq!(
            note(Some(&release)),
            ("Publishing Reviewer\u{2026}".to_owned(), false)
        );
        assert!(release.answered(ticket, Reply::NoAnswer(lost())));
        assert_eq!(note(Some(&release)), unknown, "lost");
        pressed_again(&mut release, "k2", Some(declined()));
        assert_eq!(note(Some(&release)), unknown, "lost, then declined");

        let mut release = reviewed();
        published(&mut release, "k1", declined());
        assert_eq!(note(Some(&release)), yet, "declined at the first press");
        let mut release = reviewed();
        pressed_again(&mut release, "k1", Some(Err(never_left())));
        assert_eq!(note(Some(&release)), yet, "never left at the first press");

        let mut release = reviewed();
        published(&mut release, "k1", Ok(b"{\"result\": {}}".to_vec()));
        assert_eq!(
            note(Some(&release)),
            (
                "The answer from Studio couldn\u{2019}t be read. Publish publicly again asks for \
                 the same release, and it can\u{2019}t be published twice."
                    .to_owned(),
                true
            )
        );

        let mut release = reviewed();
        published(&mut release, "k1", publication(0));
        assert_eq!(
            note(Some(&release)),
            (
                "Part of Reviewer wasn\u{2019}t published.".to_owned(),
                false
            )
        );
        pressed_again(&mut release, "k2", Some(Err(never_left())));
        assert_eq!(
            note(Some(&release)).0,
            "Part of Reviewer wasn\u{2019}t published.",
            "a partial answer, then a press that never left"
        );
        pressed_again(&mut release, "k2", Some(Err(lost())));
        assert_eq!(
            note(Some(&release)),
            (
                "Publication of Reviewer isn\u{2019}t confirmed.".to_owned(),
                false
            ),
            "a partial answer, then a lost press"
        );
        published(&mut release, "k2", publication(1));
        assert_eq!(
            note(Some(&release)),
            ("Reviewer is published in Catalog.".to_owned(), false)
        );
    }

    #[test]
    fn a_recorded_refusal_settles_the_publication_in_plain_words() {
        for (code, expected, words) in [
            (
                "publisher_key_missing",
                Refusal::PublisherKeyMissing,
                "Studio has no signing key for @example. Nothing was published.",
            ),
            (
                "operator_declined",
                Refusal::OperatorDeclined,
                "Verifying it\u{2019}s you didn\u{2019}t complete. Nothing was published.",
            ),
        ] {
            let mut release = reviewed();
            published(
                &mut release,
                "k1",
                bytes(&refusal("catalog.publish_release", code)),
            );
            assert_eq!(release.stage(), &Stage::Refused(expected), "{code}");
            assert!(release.stage().alert());
            assert_eq!(
                release
                    .stage()
                    .words("Reviewer", &publisher("@example"), Some("Studio"))
                    .unwrap(),
                words
            );
            assert_eq!(
                release.request(&sha(RECORDED_DIGEST), "k2").unwrap().key(),
                "k2",
                "{code}: nothing was published, so a new press is a new request"
            );
        }
    }

    #[test]
    fn a_partly_refused_publication_is_asked_again_under_its_key_until_done() {
        let mut release = reviewed();
        let PublishedKey(first) = published(&mut release, "k1", publication(0));
        assert!(matches!(release.stage(), Stage::Published(_)));
        assert!(!release.stage().done());
        assert!(!release.stage().alert());
        assert_eq!(
            outcome_of(&release),
            (
                "Part of Reviewer wasn\u{2019}t published.".to_owned(),
                vec![
                    "@example/skill-alpha 1.0.0 is published.".to_owned(),
                    "@example/skill-bravo 1.0.0 wasn\u{2019}t published.".to_owned(),
                    "@example/skill-zulu 1.0.0 was already published.".to_owned(),
                ]
            ),
            "the registry's storage limit is its own explicit refusal"
        );
        let PublishedKey(retry) = published(&mut release, "k2", publication(1));
        assert_eq!(retry, first, "the recorded retry repeats the request");
        assert!(release.stage().done());
        assert_eq!(outcome_of(&release).0, "Reviewer is published in Catalog.");
        assert_eq!(
            release.request(&sha(RECORDED_DIGEST), "k3").unwrap_err(),
            Problem::Done
        );
    }

    #[test]
    fn only_the_answer_to_the_send_waited_on_is_heard() {
        let mut release = reviewed();
        let request = release.request(&sha(RECORDED_DIGEST), "k1").unwrap();
        let first = release.sent(request.clone());
        assert!(release.answered(first, Reply::NoAnswer(lost())));
        let second = release.sent(request);
        assert!(!release.answered(first, Reply::Read(Published { packages: vec![] })));
        assert!(!release.never_left(first));
        assert!(release.stage().waiting());
        assert!(release.answered(second, Reply::NoAnswer(lost())));
        assert!(!release.answered(second, Reply::NoAnswer(lost())));
    }

    #[test]
    fn the_gate_authorises_exactly_the_publication_but_its_key() {
        let release = reviewed();
        let request = release.request(&sha(RECORDED_DIGEST), "k1").unwrap();
        let here = ComputerId::new("here");
        let authorised = operation(&here, &request);
        assert_eq!(authorised.kind, "catalog.publish_release");
        assert_eq!(authorised.target, format!("here:{}", prepared().path()));
        assert!(!authorised.choice.contains("k1"));
        assert!(authorised.choice.contains(RECORDED_DIGEST));
        assert!(authorised.choice.contains("\"scope\":\"@example\""));
        let same = release.request(&sha(RECORDED_DIGEST), "k2").unwrap();
        assert_eq!(operation(&here, &same), authorised);
    }

    #[test]
    fn the_review_s_words_and_its_files() {
        assert_eq!(publish_title("Reviewer"), "Publish Reviewer to Catalog?");
        assert_eq!(
            package_line("@example/persona-reviewer", "1.0.0"),
            "@example/persona-reviewer \u{b7} 1.0.0"
        );
        assert_eq!(
            publish_to("https://catalog.example.org"),
            "Publish to https://catalog.example.org"
        );
        assert_eq!(
            license_line("MIT", "https://example.org/reviewer"),
            "MIT \u{b7} https://example.org/reviewer"
        );
        assert_eq!(
            fork_of("@cortexkit/persona-code", "2.0.0"),
            "Copy of @cortexkit/persona-code 2.0.0"
        );
        assert_eq!(CONFIRM, "This computer asks you to verify it\u{2019}s you.");

        let release = reviewed();
        let lines: Vec<(&str, String)> = file_lines(&prepared(), &review_of(&release))
            .into_iter()
            .map(|line| (line.label, line.value))
            .collect();
        assert_eq!(lines[0], ("Files", "ck.json, PROMPT.md (20 bytes)".into()));
        assert_eq!(lines[1], ("Package", "@example/skill-alpha 1.0.0".into()));
        assert_eq!(
            lines[2],
            (
                "Archive digest",
                "2f4680843c65c9819dd7d09b8efa0a8627ef8c048277a247d03f0816b6d287f4".into()
            )
        );
        assert_eq!(
            lines[lines.len() - 2],
            ("Release digest", RECORDED_DIGEST.into())
        );
        assert_eq!(lines[lines.len() - 1], ("Folder", prepared().path().into()));
    }
}
