use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use subc_protocol::operator_review::{
    CanonicalOperatorReview, CanonicalReviewError, MAX_CANONICAL_REVIEW_BYTES, OperatorReview,
};

use super::*;

const PEER: &str = "authenticated-peer-a";

fn daemon_sample(number: usize) -> Value {
    let vectors: Value = serde_json::from_str(fixture!("operator-review-v1/samples.json")).unwrap();
    let sample = &vectors["samples"][number - 1];
    assert_eq!(sample["number"], number);
    sample.clone()
}

fn device_vectors() -> Value {
    serde_json::from_str(fixture!("presence-review-vectors-v1.0/cases.json")).unwrap()
}

fn step<'a>(case: &'a Value, key: &str, value: &str) -> &'a Value {
    case["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step[key] == value)
        .unwrap()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}

fn freeze_recorded(case: &Value) -> Result<CanonicalOperatorReview, CanonicalReviewError> {
    let request = &step(case, "direction", "to_daemon")["body"];
    let review = OperatorReview::parse_shape(request["review"].clone())
        .map_err(CanonicalReviewError::Invalid)?;
    let summary = text(request, "summary");
    review
        .validate_format()
        .map_err(CanonicalReviewError::Invalid)?;
    review
        .validate_content(summary)
        .map_err(CanonicalReviewError::Invalid)?;
    let fields = &step(case, "kind", "canonicalize")["fields"];
    OperatorReviewHeader::new(
        text(fields, "computer_name").into(),
        text(fields, "asked_by").into(),
        text(fields, "opened_by").into(),
        text(fields, "request_id").into(),
        fields["expires_at_ms"].as_u64().unwrap(),
        summary.into(),
        review,
    )
    .freeze()
}

fn recorded_facts(case: &Value) -> ReviewFacts {
    let expected = step(case, "kind", "canonicalize");
    let canonical = freeze_recorded(case).unwrap();
    let recorded_bytes = URL_SAFE_NO_PAD.decode(text(expected, "canonical")).unwrap();
    assert!(
        canonical.bytes() == recorded_bytes,
        "canonical bytes differ from the recording"
    );
    assert_eq!(
        recorded_bytes.len() as u64,
        expected["canonical_bytes"].as_u64().unwrap()
    );
    assert_eq!(canonical.digest(), text(expected, "review_digest"));
    assert_eq!(canonical.check_code(), text(expected, "check_code"));
    // Both routes carry identical canonical header bytes. Feed the recorded
    // bytes, not the SDK's re-encoding, to the paired receive projection.
    let fields = &expected["fields"];
    let facts = ReviewFacts::verify_paired(
        PEER,
        PairedReview {
            encoded: text(expected, "canonical"),
            review_digest: text(expected, "review_digest"),
            request_id: text(fields, "request_id"),
            expires_at_ms: fields["expires_at_ms"].as_u64().unwrap(),
            summary: text(&step(case, "direction", "to_daemon")["body"], "summary"),
            asked_by: text(fields, "asked_by"),
            opened_by: text(fields, "opened_by"),
            computer_name: text(fields, "computer_name"),
            scope: ReviewScope::Shared,
            remaining_ms: 20_000,
        },
    )
    .unwrap();
    assert_eq!(facts.identity().digest(), text(expected, "review_digest"));
    assert_eq!(
        facts.presentation().check_code(),
        text(expected, "check_code")
    );
    facts
}

fn device_notice(value: &Value) -> PairedReview<'_> {
    PairedReview {
        encoded: text(value, "review"),
        review_digest: text(value, "review_digest"),
        request_id: text(value, "request_id"),
        expires_at_ms: value["expires_at_ms"].as_u64().unwrap(),
        summary: text(value, "summary"),
        asked_by: text(value, "asked_by"),
        opened_by: text(value, "opened_by"),
        computer_name: text(value, "computer_name"),
        scope: match text(value, "scope") {
            "any" => ReviewScope::Shared,
            "device" => ReviewScope::DeviceOnly,
            _ => panic!("unknown recorded scope"),
        },
        remaining_ms: value["remaining_ms"].as_u64().unwrap(),
    }
}

#[test]
fn daemon_small_vector_projects_exact_facts_and_keeps_empty_section() {
    let facts = recorded_facts(&daemon_sample(1)["cases"][0]);
    let view = facts.presentation();
    assert_eq!(view.scope(), ReviewScope::Shared);
    assert_eq!(view.computer_name(), "Example Computer");
    assert_eq!(view.asked_by(), "Example Workspace Tools");
    assert_eq!(view.opened_by(), "Alfonso Desktop");
    assert_eq!(view.title(), "Apply sample changes — café");
    assert_eq!(view.request_id(), "00000000000000000000000000000001");
    assert_eq!(view.expires_at_ms(), 1_796_688_000_000);
    assert_eq!(view.check_code(), "AD8-0DF");
    let [access, turned_off] = view.sections() else {
        panic!("expected both recorded sections in order");
    };
    assert_eq!(access.heading(), "Access");
    let [entry] = access.entries().unwrap() else {
        panic!("expected one recorded entry");
    };
    assert_eq!(entry.label(), "Read \"Example\"");
    assert_eq!(entry.detail(), Some("Büro / Cal"));
    assert_eq!(turned_off.heading(), "Turned off");
    assert!(turned_off.entries().is_none());
}

#[test]
fn daemon_size_boundary_accepts_exact_limit_and_refuses_one_byte_over() {
    let sample = daemon_sample(2);
    let [at_limit, over_limit] = sample["cases"].as_array().unwrap().as_slice() else {
        panic!("expected both recorded size cases");
    };
    let facts = recorded_facts(at_limit);
    let entries = facts.presentation().sections()[0].entries().unwrap();
    assert!(!entries.is_empty());
    assert!(entries.iter().all(|entry| entry.detail().is_none()));

    let accepted = step(at_limit, "kind", "canonicalize");
    assert_eq!(accepted["canonical_bytes"], MAX_CANONICAL_REVIEW_BYTES);
    let refused = step(over_limit, "kind", "canonicalize");
    assert_eq!(refused["canonical_bytes"], MAX_CANONICAL_REVIEW_BYTES + 1);
    for field in ["canonical", "review_digest", "check_code"] {
        assert!(refused.get(field).is_none());
    }
    assert_refusal(over_limit);
}

#[test]
fn daemon_same_summary_different_detail_has_distinct_verified_identity_and_code() {
    let sample = daemon_sample(3);
    let before = recorded_facts(&sample["cases"][0]);
    let after = recorded_facts(&sample["cases"][1]);
    assert_eq!(
        before.identity().request_id(),
        after.identity().request_id()
    );
    assert_eq!(before.presentation().title(), after.presentation().title());
    assert_ne!(before.identity(), after.identity());
    assert_ne!(
        before.presentation().check_code(),
        after.presentation().check_code()
    );
    assert_eq!(
        before.presentation().sections()[0].entries().unwrap()[0].detail(),
        Some("Büro / Cal")
    );
    assert_eq!(
        after.presentation().sections()[0].entries().unwrap()[0].detail(),
        Some("Büro / Notes")
    );
}

fn assert_refusal(case: &Value) -> CanonicalReviewError {
    let expected = &step(case, "direction", "from_daemon")["body"];
    assert_eq!(expected["code"], "operator_review_invalid");
    let error = freeze_recorded(case).unwrap_err();
    let CanonicalReviewError::Invalid(detail) = &error else {
        panic!("expected a structured refusal from the SDK");
    };
    assert_eq!(serde_json::to_value(detail).unwrap(), expected["detail"]);
    error
}

#[test]
fn daemon_private_refusals_exclude_all_recorded_sentinels() {
    let sample = daemon_sample(4);
    let cases = sample["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 13);
    for case in cases {
        let sentinel = text(case, "sentinel");
        assert!(
            step(case, "direction", "to_daemon")["body"]
                .to_string()
                .contains(sentinel)
        );
        let error = assert_refusal(case);
        let refusal = &step(case, "direction", "from_daemon")["body"];
        assert!(!format!("{error} {error:?} {refusal}").contains(sentinel));
    }
}

#[test]
fn device_review_projects_checked_device_name_and_code() {
    let vectors = device_vectors();
    let facts = ReviewFacts::verify_paired(
        PEER,
        device_notice(&vectors["signed_decisions"][1]["notice"]),
    )
    .unwrap();
    let view = facts.presentation();
    assert_eq!(view.scope(), ReviewScope::DeviceOnly);
    assert_eq!(view.opened_by(), "Example Device");
    assert_eq!(view.computer_name(), "Example Computer");
    assert_eq!(view.asked_by(), "Example Module");
    assert_eq!(view.title(), "Enable example settings");
    assert_eq!(view.check_code(), "AF2-7F0");
    assert_eq!(
        view.sections()[0].entries().unwrap()[0].detail(),
        Some("Example only")
    );
}

#[test]
fn paired_review_rejects_mismatched_carrying_fields() {
    let vectors = device_vectors();
    let value = &vectors["any_approve"]["notice"];
    for field in [
        "request_id",
        "expires_at_ms",
        "summary",
        "asked_by",
        "opened_by",
        "computer_name",
    ] {
        let mut notice = device_notice(value);
        match field {
            "request_id" => notice.request_id = "00000000000000000000000000000008",
            "expires_at_ms" => notice.expires_at_ms += 1,
            "summary" => notice.summary = "A different title",
            "asked_by" => notice.asked_by = "A different module",
            "opened_by" => notice.opened_by = "A different app",
            "computer_name" => notice.computer_name = "A different computer",
            _ => unreachable!(),
        }
        assert_eq!(
            ReviewFacts::verify_paired(PEER, notice).unwrap_err(),
            VerifyOperatorReviewError::FrameMismatch,
            "{field}"
        );
    }
    let mut notice = device_notice(value);
    notice.review_digest = "different-digest";
    assert_eq!(
        ReviewFacts::verify_paired(PEER, notice).unwrap_err(),
        VerifyOperatorReviewError::DigestMismatch
    );
}

#[test]
fn canonical_review_rejects_duplicate_members_even_with_matching_digest() {
    let vectors = device_vectors();
    let mut notice = device_notice(&vectors["any_approve"]["notice"]);
    let bytes = URL_SAFE_NO_PAD.decode(notice.encoded).unwrap();
    let body = std::str::from_utf8(&bytes).unwrap().replacen(
        r#""label":"Sample setting""#,
        r#""label":"PRIVATE-duplicate","label":"Sample setting""#,
        1,
    );
    assert!(body.contains("PRIVATE-duplicate"));
    let encoded = URL_SAFE_NO_PAD.encode(body.as_bytes());
    let digest = hex::encode(Sha256::digest(body.as_bytes()));
    notice.encoded = &encoded;
    notice.review_digest = &digest;
    let error = ReviewFacts::verify_paired(PEER, notice).unwrap_err();
    assert_eq!(error, VerifyOperatorReviewError::CanonicalBody);
    assert!(!format!("{error} {error:?}").contains("PRIVATE-duplicate"));
}

#[test]
fn review_debug_redacts_content_even_when_nested_and_the_view_keeps_it() {
    let vectors = device_vectors();
    let mut notice = device_notice(&vectors["any_approve"]["notice"]);
    let review = OperatorReview::parse_shape(serde_json::json!({
        "format": "operator-review/v1",
        "title": r"PRIVATE-title\u{202E}",
        "sections": [{"heading": "PRIVATE-heading", "entries": [{
            "label": "PRIVATE-label",
            "detail": "private-address@example.invalid"
        }]}]
    }))
    .unwrap();
    notice.summary = r"PRIVATE-title\u{202E}";
    notice.asked_by = "PRIVATE-asker";
    notice.opened_by = "PRIVATE-opener";
    notice.computer_name = "PRIVATE-computer\u{202e}";
    let header = OperatorReviewHeader::new(
        notice.computer_name.into(),
        notice.asked_by.into(),
        notice.opened_by.into(),
        notice.request_id.into(),
        notice.expires_at_ms,
        notice.summary.into(),
        review,
    );
    let canonical = header.freeze().unwrap();
    let encoded = canonical.encode();
    let code = canonical.check_code();
    notice.encoded = &encoded;
    notice.review_digest = canonical.digest();
    let raw_notice_debug = format!("{:?}", Some(&notice));
    let facts = ReviewFacts::verify_paired(PEER, notice).unwrap();
    let view = facts.presentation();
    let sections = view.sections();
    let entries = sections[0].entries().unwrap();
    assert_eq!(view.computer_name(), r"PRIVATE-computer\u{202E}");
    assert_eq!(facts.verified_computer_name(), "PRIVATE-computer\u{202e}");
    assert_eq!(view.title(), r"PRIVATE-title\\u{202E}");
    assert_eq!(view.check_code(), code);
    assert_eq!(entries[0].detail(), Some("private-address@example.invalid"));

    let delivered = Some((facts.identity(), view, sections, entries, &facts));
    let mut malformed = device_notice(&vectors["any_approve"]["notice"]);
    malformed.encoded = "!PRIVATE-invalid-payload";
    let refused = ReviewFacts::verify_paired(PEER, malformed);
    assert!(refused.is_err());
    let debug = format!(
        "{raw_notice_debug} {delivered:?} {refused:?} {}",
        refused.as_ref().unwrap_err()
    );
    for sentinel in [
        "PRIVATE-",
        "private-address@example.invalid",
        &encoded,
        &code,
    ] {
        assert!(!debug.contains(sentinel));
    }
}

#[test]
fn delayed_processing_uses_original_receipt_and_handoff_expires_at_equality() {
    let vectors = device_vectors();
    let mut notice = device_notice(&vectors["any_approve"]["notice"]);
    notice.remaining_ms = 9_000;
    let received_at = Instant::now();
    let receipt = ReceiptClock::new(notice.expires_at_ms as i64, received_at);
    let facts = ReviewFacts::verify_paired(PEER, notice).unwrap();
    let mut deadlines = ReviewDeadlines::default();
    let published_at = received_at + Duration::from_secs(4);
    deadlines.observe(&facts, receipt);
    let effective = deadlines.get(facts.identity()).unwrap();
    assert_eq!(effective.remaining(published_at), Duration::from_secs(5));
    let handoff = received_at + Duration::from_secs(9);
    assert!(!effective.is_expired(handoff - Duration::from_nanos(1)));
    assert!(effective.is_expired(handoff));
    assert_eq!(effective.remaining(handoff), Duration::ZERO);
}

#[test]
fn neither_the_clock_nor_a_replay_retimes_an_existing_review() {
    let vectors = device_vectors();
    let notice = || {
        let mut notice = device_notice(&vectors["any_approve"]["notice"]);
        notice.remaining_ms = 10_000;
        notice
    };
    let facts = ReviewFacts::verify_paired(PEER, notice()).unwrap();
    let other = ReviewFacts::verify_paired("authenticated-peer-b", notice()).unwrap();
    assert_eq!(facts.identity().request_id(), other.identity().request_id());
    assert_eq!(facts.identity().digest(), other.identity().digest());
    let wall_ms = facts.presentation().expires_at_ms() as i64;
    let now = Instant::now();
    let mut deadlines = ReviewDeadlines::default();
    let original = deadlines.observe(&facts, ReceiptClock::new(wall_ms, now));
    let later = now + Duration::from_secs(2);

    let rollback = ReceiptClock::new(wall_ms - 60_000, later);
    assert_eq!(deadlines.observe(&facts, rollback), original);
    assert_eq!(
        deadlines.observe(&other, rollback).remaining(later),
        Duration::from_secs(10)
    );
    let advance = ReceiptClock::new(wall_ms + 60_000, later);
    assert_eq!(
        deadlines.observe(&other, advance).remaining(later),
        Duration::from_secs(10)
    );
    assert_eq!(
        deadlines.get(facts.identity()).unwrap().remaining(later),
        Duration::from_secs(8)
    );

    // Sharing a request ID and digest with a paired computer does not make the
    // paired deadline apply to the daemon's own review.
    let local = ReviewIdentity {
        origin: ReviewOrigin::Local,
        ..facts.identity().clone()
    };
    assert!(deadlines.get(&local).is_none());
    deadlines.end(&local);
    assert_eq!(deadlines.get(facts.identity()), Some(original));
}

#[test]
fn shorter_relative_replay_survives_expiry_and_watch_replacement() {
    let vectors = device_vectors();
    let shared = &vectors["any_approve"];
    let notice = device_notice(&shared["notice"]);
    let wall_ms = notice.expires_at_ms as i64 - 500_000;
    let received_at = Instant::now();
    let mut deadlines = ReviewDeadlines::default();
    let facts = ReviewFacts::verify_paired(PEER, notice).unwrap();
    let identity = facts.identity().clone();
    let first = deadlines.observe(&facts, ReceiptClock::new(wall_ms, received_at));
    assert_eq!(first.remaining(received_at), Duration::from_secs(290));

    let replay = ReviewFacts::verify_paired(PEER, device_notice(&shared["replayed"])).unwrap();
    assert_eq!(replay.identity(), &identity);
    let shortened = deadlines.observe(
        &replay,
        ReceiptClock::new(wall_ms + 10_000, received_at + Duration::from_secs(10)),
    );
    assert!(shortened < first);
    let expired_at = received_at + Duration::from_millis(287_655);
    assert!(shortened.is_expired(expired_at));
    assert!(!first.is_expired(expired_at));

    // The watch loses the live facts. The service keeps the deadline ledger
    // and observes the same review again when a fresh watch opens it.
    drop((facts, replay));
    let reopened = ReviewFacts::verify_paired(PEER, device_notice(&shared["notice"])).unwrap();
    let fresh_sample = ReceiptClock::new(wall_ms + 287_655, expired_at);
    assert_eq!(deadlines.observe(&reopened, fresh_sample), shortened);
    assert!(deadlines.get(&identity).unwrap().is_expired(expired_at));
    deadlines.end(&identity);
    assert!(deadlines.get(&identity).is_none());
}

/// Service-authored reviews from Subconscious's `operator-review-v1` set
/// (`service-samples.json`) are carried to a paired watch exactly as a module's
/// own review is, so the app's verifier and presentation read them the same way.
#[test]
fn service_authored_reviews_verify_and_present_for_a_paired_watch() {
    let vectors: Value =
        serde_json::from_str(fixture!("operator-review-v1/service-samples.json")).unwrap();
    let titles = [
        "Restart module Example Module",
        "Upgrade the CortexKit service in place",
        "Authorize module control",
    ];
    let reviews = vectors["service_reviews"].as_array().unwrap();
    assert_eq!(reviews.len(), titles.len());
    for (item, title) in reviews.iter().zip(titles) {
        let notice = PairedReview {
            encoded: text(item, "review"),
            review_digest: text(item, "review_digest"),
            request_id: text(item, "request_id"),
            expires_at_ms: vectors["expires_at_ms"].as_u64().unwrap(),
            summary: text(item, "summary"),
            asked_by: "CortexKit",
            opened_by: text(&vectors, "opened_by"),
            computer_name: text(&vectors, "computer_name"),
            scope: ReviewScope::Shared,
            remaining_ms: 60_000,
        };
        let facts = ReviewFacts::verify_paired(PEER, notice).unwrap();
        assert_eq!(facts.identity().digest(), text(item, "review_digest"));
        assert_eq!(facts.identity().request_id(), text(item, "request_id"));
        assert_eq!(facts.presentation().title(), title);
        assert_eq!(facts.presentation().title(), text(item, "summary"));
        assert_eq!(facts.presentation().computer_name(), "Example computer");
        let sections = facts.presentation().sections();
        assert_eq!(sections.len(), 2, "{title}");
        assert_eq!(sections[0].heading(), "What will happen");
        assert_eq!(sections[1].heading(), "Who asked");
    }
}
