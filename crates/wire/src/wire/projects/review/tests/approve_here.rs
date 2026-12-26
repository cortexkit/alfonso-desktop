//! `approve-here.json`: a release is approved on one computer, even when
//! the request comes from a paired device. The request body is the same.

use super::*;
use crate::wire::projects::kinds::{ApprovalHere, installed};
use serde_json::json;

const FIXTURE: &str = fixture!("catalog-review-v2/approve-here.json");
const LOCAL_ONLY: Code = Code::CallerForbidden { local_only: true };

fn prepare_release(name: &str, version: &str) -> Request {
    prepare(Change::ApproveHere { name, version }, None)
}

#[test]
fn approve_here_prepare_bytes_match_every_recorded_prepare() {
    // Compare the encoding even for the prepares Desktop never sends, without
    // treating them as sends in the replay.
    let rows: Vec<Value> = serde_json::from_str(FIXTURE).unwrap();
    let mut prepares = 0;
    for row in rows {
        let recorded = row["request_bytes"].as_str().unwrap();
        let request: Value = serde_json::from_str(recorded).unwrap();
        if request["method"] != "catalog.review_prepare" {
            continue;
        }
        let release = &request["params"]["change"]["approve_here"];
        let built = prepare_release(
            release["name"].as_str().unwrap(),
            release["version"].as_str().unwrap(),
        );
        assert_eq!(built.body(), recorded.as_bytes(), "{}", row["case"]);
        prepares += 1;
    }
    assert_eq!(prepares, 11);
}

#[test]
fn approve_here_recording_replays_both_paired_and_local_requests() {
    const UNPAIRED: Use = Use::DecodeOnly("Desktop does not send over an unpaired link");
    const RETRY: Use = Use::DecodeOnly("Desktop does not resend an apply");
    let recording = recording(
        "approve-here.json",
        FIXTURE,
        &[
            ("unpaired-prepare", UNPAIRED),
            ("phone-prepare", Use::Built),
            ("prepare-second-approved-root", Use::Built),
            ("unpaired-apply", UNPAIRED),
            (
                "phone-legacy-apply-refused",
                Use::DecodeOnly("Only the phone route refuses the Desktop method"),
            ),
            ("phone-apply", Use::Built),
            ("apply-retry", RETRY),
            ("second-root-after-shared-approval", Use::Built),
            ("remote-desktop-prepare", Use::Built),
            ("remote-desktop-apply", Use::Built),
            ("already-approved", Use::Built),
            ("first-party", Use::Built),
            ("not-selected", Use::Built),
            ("prepare-before-selection-change", Use::Built),
            ("selection-changed-during-prompt", Use::Built),
            ("phone-prepare-before-release-change", Use::Built),
            ("phone-apply-after-release-change", Use::Built),
            ("prepare-dependency-only", Use::Built),
            ("apply-dependency-only", Use::Built),
            ("inventory-after-dependency-only-approval", Use::Built),
            ("other-computer-already-approved", Use::Built),
            ("target-computer-still-needs-approval", Use::Built),
            ("phone-prepare-on-target", Use::Built),
            ("target-apply-reply-lost", Use::Built),
            ("phone-check-lost-apply", Use::Built),
            ("target-computer-now-approved", Use::Built),
        ],
    );
    let forbidden = Refusal::Code(Code::CallerForbidden { local_only: false });
    let case = "unpaired-prepare";
    let reply = review_reply(Op::CatalogReviewPrepare, recording.decode_only(case));
    assert_eq!(refused(case, reply), forbidden, "{case}");
    let case = "unpaired-apply";
    assert_eq!(
        refused(case, apply_reply(recording.decode_only(case))),
        forbidden,
        "{case}"
    );

    let cto = "@example/persona-cto";
    let second = "@example/persona-second-root";
    let tidy = "@example/flow-board-tidy";
    let skill = "@example/hello-skill";
    let review = |case, subject, marked| {
        let review = prepared(
            case,
            recording.sent(case, &prepare_release(subject, "1.0.0")),
        );
        assert_eq!(
            review.change,
            ReviewedChange::ApproveHere {
                name: subject.into(),
                version: "1.0.0".into(),
            },
            "{case}"
        );
        let marks: Vec<_> = review
            .packages
            .iter()
            .filter(|p| p.approval_here == Some(ApprovalHere::Needed))
            .map(|p| (p.name.as_str(), p.version.as_str()))
            .collect();
        assert_eq!(marks, [(marked, "1.0.0")], "{case}");
        review
    };
    let first = review("phone-prepare", cto, tidy);
    let legacy = "phone-legacy-apply-refused";
    assert_eq!(
        recording.request(legacy),
        recording.request("unpaired-apply")
    );
    assert_eq!(
        refused(legacy, apply_reply(recording.decode_only(legacy))).code(),
        Code::of("use_review_apply_checked")
    );
    review("prepare-second-approved-root", second, tidy);
    let through_root = "phone-apply";
    let applied = read(
        through_root,
        apply_recorded(
            &recording,
            through_root,
            &first,
            || "shared-dependency-approval",
        ),
    );
    assert_eq!(applied.generation, 10);
    assert_eq!(
        read(
            "apply-retry",
            apply_reply(recording.decode_only("apply-retry"))
        ),
        applied,
    );
    assert_installed_marks(
        &recording,
        "second-root-after-shared-approval",
        &[(skill, "1.0.0")],
    );

    let desktop = review("remote-desktop-prepare", skill, skill);
    let case = "remote-desktop-apply";
    assert_eq!(
        read(
            case,
            apply_recorded(&recording, case, &desktop, || "desktop-approval")
        )
        .generation,
        10
    );
    for (case, name, version) in [
        ("already-approved", second, "1.0.0"),
        ("first-party", "@cortexkit/alpha-skill", "1.0.0"),
        ("not-selected", cto, "2.0.0"),
    ] {
        let result = recording.sent(case, &prepare_release(name, version));
        let refusal = refused(case, review_reply(Op::CatalogReviewPrepare, result));
        assert_eq!(refusal, Refusal::Code(Code::ApprovalNotNeeded), "{case}");
    }

    let standalone = review("prepare-before-selection-change", skill, skill);
    let changed = "selection-changed-during-prompt";
    let reply = apply_recorded(
        &recording,
        changed,
        &standalone,
        || "selection-change-during-prompt",
    );
    assert!(matches!(
        refused(changed, reply),
        Refusal::ReviewChanged(Err(Failure::Malformed(_)))
    ));
    let stale = review("phone-prepare-before-release-change", skill, skill);
    let case = "phone-apply-after-release-change";
    let reply = apply_recorded(&recording, case, &stale, || "stale-release");
    assert!(matches!(
        refused(case, reply),
        Refusal::ReviewChanged(Err(Failure::Malformed(_)))
    ));
    let flow = review("prepare-dependency-only", tidy, tidy);
    let direct = "apply-dependency-only";
    let applied = read(
        direct,
        apply_recorded(&recording, direct, &flow, || "dependency-only-approval"),
    );
    assert_eq!(applied.generation, 8);
    assert_installed_marks(&recording, "inventory-after-dependency-only-approval", &[]);
    assert_installed_marks(&recording, "other-computer-already-approved", &[]);
    assert_installed_marks(
        &recording,
        "target-computer-still-needs-approval",
        &[(skill, "1.0.0")],
    );
    let target = review("phone-prepare-on-target", skill, skill);
    let case = "target-apply-reply-lost";
    let key = "target-approval-lost-reply";
    let saved = read(case, apply_recorded(&recording, case, &target, || key));
    let case = "phone-check-lost-apply";
    assert_eq!(
        read(case, status_reply(recording.sent(case, &status(key)))),
        Status::Applied {
            generation: saved.generation
        }
    );
    assert_installed_marks(&recording, "target-computer-now-approved", &[]);
    recording.done();
}

fn apply_recorded(
    recording: &Recording,
    case: &str,
    review: &Review,
    key: impl FnOnce() -> &'static str,
) -> Reply<Applied> {
    let row = recording.row(case);
    assert_eq!(row.use_, Use::Built, "{case}");
    let built = apply(&review.review_id, &review.review_digest, key(), None);
    assert_eq!(
        built.body(),
        desktop_bytes(case, &row.request).as_bytes(),
        "{case}"
    );
    apply_reply(row.result())
}

fn assert_installed_marks(recording: &Recording, case: &str, marks: &[(&str, &str)]) {
    let bytes = recording.sent(case, &installed()).unwrap();
    let rows = readiness(&bytes).unwrap().rows;
    let marked: Vec<_> = rows
        .iter()
        .filter(|r| r.selection.approval_here == Some(ApprovalHere::Needed))
        .map(|r| (r.name.as_str(), r.version.as_str()))
        .collect();
    assert_eq!(marked, marks, "{case}");
}

fn module_error(code: &str, detail: Option<Value>) -> Result<Vec<u8>, CallError> {
    let mut error = json!({"code": code, "message": "refused"});
    if let Some(detail) = detail {
        error["detail"] = detail;
    }
    Err(CallError::Module(serde_json::from_value(error).unwrap()))
}

#[test]
fn approve_here_refusals_and_status_keep_the_exact_codes() {
    for (word, code) in [
        ("approval_not_needed", Code::ApprovalNotNeeded),
        (
            "caller_forbidden",
            Code::CallerForbidden { local_only: false },
        ),
        ("operator_declined", Code::OperatorDeclined),
        (
            "operator_presence_unavailable",
            Code::OperatorPresenceUnavailable,
        ),
        ("invalid_params", Code::InvalidParams),
        ("unknown_method", Code::UnknownMethod),
        ("unknown_operation", Code::UnknownMethod),
        ("unknown_op", Code::UnknownMethod),
        ("method_not_found", Code::UnknownMethod),
        ("unsupported_operation", Code::UnknownMethod),
        ("unsupported_request", Code::UnknownMethod),
    ] {
        assert_eq!(crate::wire::not_offered(word), code == Code::UnknownMethod);
        let reply = apply_reply(module_error(word, None));
        assert_eq!(refused(word, reply), Refusal::Code(code.clone()), "{word}");
        let status = json!({"result": {"state": "refused", "code": word}});
        let reply = status_reply(Ok(serde_json::to_vec(&status).unwrap()));
        assert_eq!(read(word, reply), Status::Refused(code), "{word}");
    }
}

#[test]
fn approve_here_local_only_requires_both_the_caller_code_and_exact_reason() {
    let reason = json!({"reason": "approve_here_local_only"});
    let local_only = |code, detail| refused(code, apply_reply(module_error(code, detail))).code();
    assert_eq!(
        local_only("caller_forbidden", Some(reason.clone())),
        LOCAL_ONLY,
        "the exact caller refusal and reason must preserve the local-only flag"
    );
    for detail in [
        None,
        Some(json!(null)),
        Some(json!({})),
        Some(json!({"reason": 3})),
        Some(json!({"reason": "approve_here_local_only "})),
        Some(json!({"nested": reason.clone()})),
        Some(json!("approve_here_local_only")),
    ] {
        assert_eq!(
            local_only("caller_forbidden", detail),
            Code::CallerForbidden { local_only: false }
        );
    }
    for (code, expected) in [
        ("approval_not_needed", Code::ApprovalNotNeeded),
        ("operator_declined", Code::OperatorDeclined),
        (
            "operator_presence_unavailable",
            Code::OperatorPresenceUnavailable,
        ),
        ("invalid_params", Code::InvalidParams),
        ("unknown_method", Code::UnknownMethod),
        (
            "future_refusal",
            Code::Unrecognized("future_refusal".into()),
        ),
    ] {
        assert_eq!(local_only(code, Some(reason.clone())), expected, "{code}");
    }
}
