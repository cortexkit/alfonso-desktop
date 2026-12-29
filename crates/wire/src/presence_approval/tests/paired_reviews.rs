use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use subc_protocol::operator_review::{OperatorReview, OperatorReviewHeader};

use super::*;
use crate::operator_review::{ReviewOrigin, ReviewScope};

mod answers;

const WALL: u64 = 1_796_687_700_000;
const BUDGET: usize = 131_072;

fn vectors() -> Value {
    serde_json::from_str(fixture!("presence-review-vectors-v1.0/cases.json")).unwrap()
}

fn register_review(registration: &mut Registration, computer: &str, sample: &Value) {
    let mut pairing = pairing(computer, sample);
    pairing.device_key = [2; 32];
    registration.pair(pairing);
    let ticket = read_status(registration, computer);
    registration.status_finished(&ticket, Ok(status(sample, fingerprint(3))));
    assert!(registration.presence_binding(computer).is_some());
}

struct Replay {
    rules: Rules,
    registration: Registration,
    now: Instant,
    watch: Watch,
}

impl Replay {
    fn new() -> Self {
        let mut rules = Rules::default();
        let mut registration = Registration::new(keys(3, 5));
        register_review(&mut registration, A, &vectors()["any_approve"]["notice"]);
        let watch = rules.open_watch_with_mode(A, PresenceWatchMode::Reviews);
        Self {
            rules,
            registration,
            now: Instant::now(),
            watch,
        }
    }

    fn raw(&mut self, bytes: &[u8]) -> Result<WatchUpdate, MalformedNotice> {
        self.rules.watch_event_at(
            &self.watch,
            &self.registration,
            bytes,
            (ReceiptClock::new(WALL as i64, self.now), None),
            WALL,
            self.now,
        )
    }

    fn event(&mut self, notice: &Value) -> Result<WatchUpdate, MalformedNotice> {
        self.raw(&encoded(notice))
    }

    fn rows(&self) -> impl Iterator<Item = ReviewRow<'_>> {
        self.rules.review_rows(&self.registration, self.now)
    }

    fn authority(&self) -> ReviewAuthority {
        self.rows().next().unwrap().authority.unwrap().clone()
    }

    fn actionable(&self, authority: &ReviewAuthority) -> bool {
        self.rules
            .review_for_answer(authority, &self.registration, self.now)
            .is_some()
    }
}

#[test]
fn session_offer_selects_wire_parameters_but_only_actual_mode_admits_full_notices() {
    let sample = vectors()["any_approve"]["notice"].clone();
    let mut replay = Replay::new();
    for (ready, hello, budget, offered, actual) in [
        (
            false,
            Some(&["presence-review-v1"][..]),
            BUDGET,
            PresenceWatchMode::Shared,
            PresenceWatchMode::Shared,
        ),
        (
            true,
            None,
            BUDGET,
            PresenceWatchMode::Shared,
            PresenceWatchMode::Shared,
        ),
        (
            true,
            Some(&["presence-request-review/v1"][..]),
            BUDGET,
            PresenceWatchMode::Shared,
            PresenceWatchMode::Shared,
        ),
        (
            true,
            Some(&["presence-review-v1"][..]),
            BUDGET - 1,
            PresenceWatchMode::Shared,
            PresenceWatchMode::Shared,
        ),
        (
            true,
            Some(&["presence-review-v1"][..]),
            BUDGET,
            PresenceWatchMode::Reviews,
            PresenceWatchMode::Reviews,
        ),
        (
            true,
            Some(&["presence-review-v1"][..]),
            BUDGET,
            PresenceWatchMode::Reviews,
            PresenceWatchMode::Shared,
        ),
        (
            true,
            Some(&["presence-review-v1"][..]),
            BUDGET,
            PresenceWatchMode::Reviews,
            PresenceWatchMode::Targeted,
        ),
    ] {
        let proposed = PresenceWatchMode::requested(ready, hello, budget).plan(A);
        let (op, params) = proposed.for_test_connection(Some(A)).unwrap();
        assert_eq!(op.name(), "callosum.presence_watch");
        assert_eq!(
            *params,
            if offered == PresenceWatchMode::Reviews {
                json!({"any_device":true,"reviews":true})
            } else {
                json!({"any_device":true})
            }
        );
        replay.watch = replay.rules.open_watch_with_mode(A, actual);
        assert_eq!(replay.watch.mode(), actual);
        assert_eq!(
            *replay.watch.plan().for_test_connection(Some(A)).unwrap().1,
            match actual {
                PresenceWatchMode::Targeted => json!({}),
                PresenceWatchMode::Shared => json!({"any_device":true}),
                PresenceWatchMode::Reviews => json!({"any_device":true,"reviews":true}),
                _ => unreachable!("legacy modes only"),
            }
        );
        assert_eq!(
            replay.event(&sample).is_ok(),
            actual == PresenceWatchMode::Reviews
        );
        assert_eq!(
            replay.rows().count(),
            usize::from(actual == PresenceWatchMode::Reviews)
        );
        assert!(
            replay
                .rules
                .watch_event(&replay.watch, None, &encoded(&sample), WALL)
                .is_err()
        );
    }
}

#[test]
fn raw_duplicate_malformed_or_mixed_full_notices_never_make_short_authority() {
    let mut replay = Replay::new();
    let sample = &vectors()["any_approve"]["notice"];
    let data = sample.to_string();
    for raw in [
        format!(r#"{{"scope":"device",{}}}"#, &data[1..data.len() - 1]),
        format!(
            r#"{{"result":{{"scope":"device",{}}}}}"#,
            &data[1..data.len() - 1]
        ),
        format!(r#"{{"result":null,"result":{data}}}"#),
        format!(r#"{{"result":{data},"scope":"any"}}"#),
        format!(r#"{{"result":{{"result":{data}}}}}"#),
    ] {
        assert!(
            replay.raw(raw.as_bytes()).is_err(),
            "duplicate or mixed JSON accepted"
        );
    }
    for (field, wrong) in [
        ("review", json!(null)),
        ("review_digest", json!("private sentinel")),
        ("asked_by", json!("private sentinel")),
        ("opened_by", json!("private sentinel")),
        ("computer_name", json!("private sentinel")),
        ("summary", json!("private sentinel")),
        ("pairing_id", json!("wrong pairing")),
        ("device_fingerprint", json!("wrong device")),
        ("computer", json!("wrong peer")),
        ("request_ref", json!(null)),
        ("any_device", json!(false)),
        ("scope", json!("device")),
        ("remaining_ms", json!(-1)),
        ("summary_sha256", json!("a short field")),
        ("ended", json!("answered")),
    ] {
        let mut changed = sample.clone();
        changed[field] = wrong;
        let Err(error) = replay.event(&changed) else {
            panic!("accepted contradictory {field}");
        };
        assert!(!format!("{error:?}").contains("private sentinel"));
    }
    let mut mixed = notice();
    mixed["review_digest"] = json!(null);
    assert!(replay.event(&mixed).is_err());
    assert_eq!(replay.rows().count(), 0);
    assert!(
        replay
            .rules
            .current(&replay.registration, |_| WALL)
            .is_none()
    );
}

#[test]
fn reference_and_scope_bind_the_recorded_opens_and_ends() {
    let all = vectors();
    for (key, scope) in [
        ("any_approve", ReviewScope::Shared),
        ("expired", ReviewScope::DeviceOnly),
    ] {
        let mut replay = Replay::new();
        let sample = &all[key]["notice"];
        let end = &all[key]["ended"];
        assert!(matches!(
            replay.event(&json!({"result":sample})).unwrap().review,
            Some(ReviewChange::Opened)
        ));
        let row = replay.rows().next().unwrap();
        assert_eq!(
            row.facts.identity().origin(),
            &ReviewOrigin::Paired(A.into())
        );
        assert_eq!(row.facts.presentation().scope(), scope);
        assert_eq!(row.request_ref, sample["request_ref"].as_str());
        let held = replay.authority();
        for wrong in [json!("other ref"), Value::Null] {
            let mut changed = end.clone();
            changed["request_ref"] = wrong;
            assert!(replay.event(&changed).is_err());
            assert!(replay.actionable(&held));
        }
        if scope == ReviewScope::Shared {
            let mut missing = end.clone();
            missing.as_object_mut().unwrap().remove("request_ref");
            assert!(replay.event(&missing).is_err());
        }
        assert!(matches!(
            replay.event(end).unwrap().review,
            Some(ReviewChange::Ended { .. })
        ));
        assert!(!replay.actionable(&held));
        replay.event(sample).unwrap();
        assert_eq!(
            replay.rows().count(),
            0,
            "an end cannot be undone by replay on the watch"
        );
    }
}

fn altered_detail(sample: &Value, detail: &str) -> Value {
    let data = URL_SAFE_NO_PAD
        .decode(sample["review"].as_str().unwrap())
        .unwrap();
    let mut header: Value = serde_json::from_slice(&data).unwrap();
    header["review"]["sections"][0]["entries"][0]["detail"] = json!(detail);
    let fields = |key: &str| header[key].as_str().unwrap().to_owned();
    let canonical = OperatorReviewHeader::new(
        fields("computer_name"),
        fields("asked_by"),
        fields("opened_by"),
        fields("request_id"),
        header["expires_at_ms"].as_u64().unwrap(),
        fields("summary"),
        OperatorReview::parse_shape(header["review"].clone()).unwrap(),
    )
    .freeze()
    .unwrap();
    let mut changed = sample.clone();
    changed["review"] = json!(URL_SAFE_NO_PAD.encode(canonical.bytes()));
    changed["review_digest"] = json!(canonical.digest());
    changed
}

#[test]
fn conflicting_digest_ref_or_scope_revokes_both_and_only_a_matching_full_end_closes() {
    let vectors = vectors();
    let sample = &vectors["any_approve"]["notice"];
    let end = &vectors["any_approve"]["ended"];
    let id = sample["request_id"].as_str().unwrap();
    let mut other_ref = sample.clone();
    other_ref["request_ref"] = json!("0123456789abcdef0123456789abcdef");
    let mut device = sample.clone();
    device["scope"] = json!("device");
    for field in ["request_ref", "any_device"] {
        device.as_object_mut().unwrap().remove(field);
    }
    for other in [
        altered_detail(sample, "A different detail"),
        other_ref,
        device,
    ] {
        let mut replay = Replay::new();
        register_review(&mut replay.registration, B, sample);
        let other_watch = replay
            .rules
            .open_watch_with_mode(B, PresenceWatchMode::Reviews);
        replay
            .rules
            .watch_event_at(
                &other_watch,
                &replay.registration,
                &encoded(sample),
                (ReceiptClock::new(WALL as i64, replay.now), None),
                WALL,
                replay.now,
            )
            .unwrap();
        replay.event(sample).unwrap();
        let held = replay
            .rows()
            .find(|row| row.computer == A)
            .unwrap()
            .authority
            .unwrap()
            .clone();
        let other_peer = replay
            .rows()
            .find(|row| row.computer == B)
            .unwrap()
            .authority
            .unwrap()
            .clone();
        assert!(matches!(
            replay.event(&other).unwrap().review,
            Some(ReviewChange::FullCollision)
        ));
        assert!(!replay.actionable(&held));
        assert!(replay.actionable(&other_peer));
        assert!(
            replay
                .event(&json!({"request_id": id, "ended":"withdrawn", "request_ref":"unrelated"}))
                .is_err()
        );
        replay.event(sample).unwrap();
        assert_eq!(replay.rows().count(), 1);
        assert!(matches!(
            replay.event(end).unwrap().review,
            Some(ReviewChange::Ended { .. })
        ));
        replay.event(&other).unwrap();
        assert_eq!(replay.rows().count(), 1);
    }
}

fn short_for(sample: &Value) -> Value {
    let mut short = notice();
    for key in [
        "request_id",
        "pairing_id",
        "computer",
        "device_fingerprint",
        "expires_at_ms",
    ] {
        short[key] = sample[key].clone();
    }
    short
}

#[test]
fn a_short_full_collision_disarms_a_pending_short_signature_and_rejects_a_short_only_end() {
    let vectors = vectors();
    let sample = &vectors["any_approve"]["notice"];
    let short = short_for(sample);
    let id = short["request_id"].as_str().unwrap();
    let mut replay = Replay::new();
    replay.event(&short).unwrap();
    let prepared = replay
        .rules
        .prepare(&replay.registration, A, id, Decision::Approve, WALL)
        .unwrap();
    let mut gate = press(prepared.operation(), replay.now);
    let signing = replay
        .rules
        .start_approve(
            &replay.registration,
            prepared,
            &mut gate,
            replay.now,
            WALL,
            SyntheticSigner::default(),
        )
        .unwrap();
    assert!(matches!(
        replay.event(sample).unwrap().review,
        Some(ReviewChange::FullCollision)
    ));
    assert!(matches!(
        replay
            .rules
            .finish_signing(&replay.registration, signing.run(), WALL),
        Err(AnswerError::Stale)
    ));
    assert_eq!(replay.rows().count(), 0);
    assert!(
        replay
            .rules
            .current(&replay.registration, |_| WALL)
            .is_none()
    );
    assert!(
        replay
            .event(&json!({"request_id":id,"ended":"answered"}))
            .is_err()
    );
    assert!(matches!(
        replay.event(sample).unwrap().review,
        Some(ReviewChange::Replayed)
    ));
    replay.event(&vectors["any_approve"]["ended"]).unwrap();
    replay.event(&short).unwrap();
    assert!(
        replay
            .rules
            .current(&replay.registration, |_| WALL)
            .is_none()
    );
    replay.watch = replay
        .rules
        .open_watch_with_mode(A, PresenceWatchMode::Reviews);
    replay.event(sample).unwrap();
    assert!(replay.actionable(&replay.authority()));
}

#[test]
fn same_facts_after_registration_or_watch_change_never_reuse_authority() {
    let sample = &vectors()["any_approve"]["notice"];
    let mut replay = Replay::new();
    replay.event(sample).unwrap();
    let held = replay.authority();
    assert!(replay.actionable(&held));
    replay.registration.observe_keys(keys(4, 5));
    replay.rules.invalidate_review_registration(A);
    assert!(!replay.actionable(&held));
    replay.registration.observe_keys(keys(3, 5));
    replay.rules.invalidate_review_registration(A);
    register_review(&mut replay.registration, A, sample);
    assert_eq!(
        replay.rows().next().unwrap().availability,
        Availability::SetupRequired
    );
    replay.event(sample).unwrap();
    let registered_again = replay.authority();
    assert!(!replay.actionable(&held));
    assert!(replay.actionable(&registered_again));

    let first = replay.watch.clone();
    replay
        .rules
        .watch_finished(&first, Ok(()))
        .unwrap()
        .unwrap();
    assert!(!replay.actionable(&registered_again));
    assert_eq!(replay.rows().count(), 0);
    replay.watch = replay
        .rules
        .open_watch_with_mode(A, PresenceWatchMode::Shared);
    assert!(replay.event(sample).is_err());
    replay.watch = replay
        .rules
        .open_watch_with_mode(A, PresenceWatchMode::Reviews);
    replay.event(sample).unwrap();
    let again = replay.authority();
    assert!(!replay.actionable(&registered_again));
    assert!(replay.rules.watch_finished(&first, Ok(())).is_none());
    let stale = replay
        .rules
        .watch_event_at(
            &first,
            &replay.registration,
            &encoded(&vectors()["any_approve"]["ended"]),
            (ReceiptClock::new(WALL as i64, replay.now), None),
            WALL,
            replay.now,
        )
        .unwrap();
    assert!(stale.review.is_none());
    assert!(replay.actionable(&again));
}

#[test]
fn receipt_clock_deadline_floor_survives_replay_and_replacement_without_grace() {
    let vectors = vectors();
    let mut replay = Replay::new();
    let start = replay.now;
    let sample = &vectors["any_approve"]["notice"];
    let mut short_time = sample.clone();
    short_time["remaining_ms"] = json!(12);
    replay.now = start + Duration::from_millis(5);
    replay
        .rules
        .watch_event_at(
            &replay.watch,
            &replay.registration,
            &encoded(&short_time),
            (ReceiptClock::new(WALL as i64, start), None),
            WALL + 50_000,
            replay.now,
        )
        .unwrap();
    assert_eq!(
        replay.rows().next().unwrap().deadline.remaining(replay.now),
        Duration::from_millis(7)
    );
    let old = replay.authority();
    replay.watch = replay
        .rules
        .open_watch_with_mode(A, PresenceWatchMode::Reviews);
    replay
        .rules
        .watch_event_at(
            &replay.watch,
            &replay.registration,
            &encoded(sample),
            (ReceiptClock::new(WALL as i64 - 100, replay.now), None),
            WALL - 100,
            replay.now,
        )
        .unwrap();
    assert_eq!(
        replay.rows().next().unwrap().deadline.remaining(replay.now),
        Duration::from_millis(7)
    );
    assert!(!replay.actionable(&old));
    let current = replay.authority();
    short_time["remaining_ms"] = json!(3);
    replay.event(&short_time).unwrap();
    replay.now = start + Duration::from_millis(8);
    assert!(
        !replay.actionable(&current),
        "equality must expire the handoff"
    );
    replay.event(sample).unwrap();
    assert_eq!(replay.rows().count(), 0);
    replay.rules.expire_reviews(|_| WALL, replay.now);
    replay.event(sample).unwrap();
    assert_eq!(
        replay.rows().count(),
        0,
        "discarding the expired body must keep the floor"
    );
}

#[test]
fn ambiguity_lasts_until_all_contenders_expire_and_a_matching_end_keeps_unresolved_floors() {
    let vectors = vectors();
    let mut replay = Replay::new();
    let mut first = vectors["any_approve"]["notice"].clone();
    let mut second = altered_detail(&first, "A different detail");
    second["request_ref"] = json!("0123456789abcdef0123456789abcdef");
    first["remaining_ms"] = json!(3);
    second["remaining_ms"] = json!(8);
    replay.event(&first).unwrap();
    replay.event(&second).unwrap();
    let short = short_for(&first);
    replay.now += Duration::from_millis(3);
    replay.rules.expire_reviews(|_| WALL, replay.now);
    assert!(matches!(
        replay.event(&second).unwrap().review,
        Some(ReviewChange::Replayed)
    ));
    assert_eq!(replay.rows().count(), 0);
    replay.event(&vectors["any_approve"]["ended"]).unwrap();
    replay.watch = replay
        .rules
        .open_watch_with_mode(A, PresenceWatchMode::Reviews);
    second["remaining_ms"] = json!(1000);
    replay.event(&second).unwrap();
    assert_eq!(
        replay.rows().next().unwrap().deadline.remaining(replay.now),
        Duration::from_millis(5)
    );

    replay.watch = replay
        .rules
        .open_watch_with_mode(A, PresenceWatchMode::Reviews);
    replay.event(&second).unwrap();
    let held = replay.authority();
    assert!(matches!(
        replay.event(&short).unwrap().review,
        Some(ReviewChange::Ambiguous)
    ));
    assert!(!replay.actionable(&held));
    replay.now += Duration::from_millis(5);
    replay.rules.expire_reviews(|_| WALL, replay.now);
    replay.event(&short).unwrap();
    assert!(
        replay
            .rules
            .current(&replay.registration, |_| WALL)
            .is_none(),
        "the short claim has not expired"
    );
    replay
        .rules
        .expire_reviews(|_| short["expires_at_ms"].as_u64().unwrap(), replay.now);
    let other = altered_detail(&first, "A different detail");
    replay.event(&other).unwrap();
    assert_eq!(
        replay.rows().count(),
        0,
        "an already expired digest cannot acquire a new floor"
    );
    let mut third = altered_detail(&first, "A third detail");
    third["remaining_ms"] = json!(1000);
    assert!(matches!(
        replay.event(&third).unwrap().review,
        Some(ReviewChange::Opened)
    ));
}

#[test]
fn maximum_canonical_review_is_admitted_inside_a_larger_notice_and_empty_vectors_stay_empty() {
    let all: Value = serde_json::from_str(fixture!("operator-review-v1/samples.json")).unwrap();
    let steps = all["samples"][1]["cases"][0]["steps"].as_array().unwrap();
    let canon = steps
        .iter()
        .find(|step| step["kind"] == "canonicalize")
        .unwrap();
    let request = steps
        .iter()
        .find(|step| step["direction"] == "to_daemon")
        .unwrap();
    assert_eq!(
        URL_SAFE_NO_PAD
            .decode(canon["canonical"].as_str().unwrap())
            .unwrap()
            .len(),
        65_536
    );
    let cases = vectors();
    let mut notice = cases["any_approve"]["notice"].clone();
    for key in [
        "asked_by",
        "opened_by",
        "computer_name",
        "request_id",
        "expires_at_ms",
    ] {
        notice[key] = canon["fields"][key].clone();
    }
    notice["summary"] = request["body"]["summary"].clone();
    notice["review"] = canon["canonical"].clone();
    notice["review_digest"] = canon["review_digest"].clone();
    let mut replay = Replay::new();
    let refused = cases["request_refusals"].as_array().unwrap();
    for case in std::iter::once(&cases["cap_too_small"]).chain(refused) {
        let notices = case["watch_notices"].as_array().unwrap();
        for notice in notices {
            replay.event(notice).unwrap();
        }
        assert!(notices.is_empty());
        assert_eq!(replay.rows().count(), 0);
    }
    let bytes = encoded(&notice);
    assert!(bytes.len() > 65_536 && bytes.len() < BUDGET);
    assert!(matches!(
        replay.raw(&bytes).unwrap().review,
        Some(ReviewChange::Opened)
    ));
    assert!(replay.actionable(&replay.authority()));
}
