use std::cell::Cell;

use subc_client_rs::AppConfirmAction;

use super::*;
use crate::wire::{
    conn::{PairedError, PairedFailure},
    paired_approval::presence::ReviewAnswerRefusal,
};

fn approve_vectors(vectors: &Value) -> [&Value; 2] {
    [&vectors["any_approve"], &vectors["signed_decisions"][1]]
}

fn recorded_signature(vector: &Value) -> Vec<u8> {
    let encoded = vector["answer"]["request"]["params"]["signature"]
        .as_str()
        .unwrap();
    let der = STANDARD.decode(encoded).unwrap();
    let signature = Signature::from_der(&der).unwrap();
    // The existing desktop verifier only accepts low-S signatures.
    signature
        .normalize_s()
        .unwrap_or(signature)
        .to_der()
        .as_bytes()
        .to_vec()
}

fn recorded_registration(vectors: &Value) -> Registration {
    let sec1: [u8; 65] = hex::decode(vectors["phone_public_key_sec1_hex"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let approval = ApprovalKey::from_public(ApprovalPublicKey::P256(&sec1)).unwrap();
    let fingerprint = hex::encode(approval.fingerprint());
    let mut registration = Registration::new(Keys {
        approval: Slot::Found(approval),
        deposit: Slot::Found([5; 32]),
    });
    let sample = &vectors["any_approve"]["notice"];
    let mut pair = pairing(A, sample);
    pair.device_key = [2; 32];
    registration.pair(pair);
    let ticket = read_status(&mut registration, A);
    registration.status_finished(&ticket, Ok(status(sample, fingerprint)));
    registration
}

struct RecordedSigner<'a> {
    expected_prompt: &'a ReviewPrompt,
    slot_public: &'a [u8],
    vector: &'a Value,
    checks: &'a Cell<usize>,
    signatures: &'a Cell<usize>,
    check_result: Result<(), SignError>,
    invalid_signature: bool,
}

impl ReviewSigner for RecordedSigner<'_> {
    fn sign(&self, input: ReviewSigningInput<'_>) -> Result<Vec<u8>, SignError> {
        let material = input
            .authorize(self.expected_prompt, self.slot_public)
            .map_err(|_| SignError::Failed)?;
        self.checks.set(self.checks.get() + 1);
        let AppConfirmAction::ApproveReview {
            computer,
            check_code,
        } = material.app_confirm_action()
        else {
            panic!("expected the typed review check");
        };
        assert_eq!(
            computer,
            self.vector["notice"]["computer_name"].as_str().unwrap()
        );
        if self.vector["notice"]["scope"] == "device" {
            assert_eq!(check_code, "AF2-7F0");
        }
        assert_eq!(
            material.check_reason(),
            format!("Approve the review from Example Computer. Check code {check_code}.")
        );
        self.check_result?;
        let wire = &self.vector["answer"]["request"]["params"];
        assert_eq!(
            material.as_bytes(),
            wire["statement"].as_str().unwrap().as_bytes()
        );
        self.signatures.set(self.signatures.get() + 1);
        if self.invalid_signature {
            return Ok(vec![0]);
        }
        Ok(recorded_signature(self.vector))
    }
}

impl Replay {
    fn for_answer(vectors: &Value, sample: &Value) -> Self {
        let mut replay = Self {
            registration: recorded_registration(vectors),
            ..Self::new()
        };
        assert!(matches!(
            replay.event(&sample["notice"]).unwrap().review,
            Some(ReviewChange::Opened)
        ));
        replay
    }

    fn approve(
        &mut self,
        authority: &ReviewAuthority,
    ) -> Result<ReviewSigningJob, ReviewAnswerError> {
        self.rules
            .start_review_approve(authority, &self.registration, self.now)
    }

    fn decline(&mut self, authority: &ReviewAuthority) -> Result<ReviewSend, ReviewAnswerError> {
        self.rules
            .dispatch_review_decline(authority, &self.registration, self.now)
    }

    fn finish(&mut self, result: ReviewSigningResult) -> Result<ReviewSend, ReviewAnswerError> {
        self.rules
            .finish_review_signing(&self.registration, result, self.now)
    }

    fn receipt(
        &mut self,
        receipt: &ReviewAnswerReceipt,
        reply: Result<Vec<u8>, CallError>,
    ) -> Option<ReviewAnswerStatus> {
        self.rules.review_answer_finished(receipt, reply, self.now)
    }
}

#[test]
fn full_approve_checks_the_bound_prompt_and_sends_the_recorded_statement_on_each_route() {
    let vectors = vectors();
    for vector in approve_vectors(&vectors) {
        let mut replay = Replay::for_answer(&vectors, vector);
        let approval = replay.approve(&replay.authority()).unwrap();
        let public = replay
            .registration
            .presence_binding(A)
            .unwrap()
            .approval_key;
        let prompt = approval.prompt().clone();
        let (checks, signatures) = (Cell::new(0), Cell::new(0));
        let result = approval.run(&RecordedSigner {
            expected_prompt: &prompt,
            slot_public: public.public(),
            vector,
            checks: &checks,
            signatures: &signatures,
            check_result: Ok(()),
            invalid_signature: false,
        });
        let (plan, receipt) = replay.finish(result).unwrap().into_parts();
        let (op, params) = plan.for_test_connection(Some(A)).unwrap();
        assert_eq!(op, Op::CallosumPresenceAnswer);
        let expected = &vector["answer"]["request"]["params"];
        assert_eq!(
            *params,
            json!({
                "request_id": expected["request_id"],
                "statement": expected["statement"],
                "signature": STANDARD.encode(recorded_signature(vector)),
            })
        );
        assert!(plan.for_test_connection(Some(B)).is_err());
        assert!(plan.for_test_connection(None).is_err());
        assert_eq!((checks.get(), signatures.get()), (1, 1));
        let authority = replay.rows().next().unwrap().opening.clone();
        assert_eq!(
            replay.approve(&authority).err(),
            Some(ReviewAnswerError::Stale)
        );
        assert_eq!(
            replay.receipt(&receipt, Ok(encoded(&vector["answer"]["reply"]))),
            Some(ReviewAnswerStatus::Acknowledged)
        );
        assert_eq!(replay.rows().count(), 1, "the reply is not the end notice");
        assert!(!replay.actionable(&authority));
        assert!(matches!(
            replay.event(&vector["ended"]).unwrap().review,
            Some(ReviewChange::Ended {
                reason: EndReason::Answered,
                ..
            })
        ));
        assert_eq!(replay.rows().count(), 0);
    }
}

#[test]
fn crossed_review_prompt_and_replacement_slot_each_stop_before_checking() {
    let vectors = vectors();
    let [first, second] = approve_vectors(&vectors);
    let mut a = Replay::for_answer(&vectors, first);
    let mut b = Replay::for_answer(&vectors, second);
    let first_authority = a.authority();
    let first_job = a.approve(&first_authority).unwrap();
    let second_job = b.approve(&b.authority()).unwrap();
    let registered = a.registration.presence_binding(A).unwrap().approval_key;
    let wrong_key = sign_key(4).verifying_key().to_encoded_point(false);
    let first_prompt = first_job.prompt().clone();
    let (checks, signatures) = (Cell::new(0), Cell::new(0));
    let mut job = first_job;
    for (prompt, slot_public) in [
        (second_job.prompt(), registered.public()),
        (&first_prompt, wrong_key.as_bytes()),
    ] {
        let result = job.run(&RecordedSigner {
            expected_prompt: prompt,
            slot_public,
            vector: first,
            checks: &checks,
            signatures: &signatures,
            check_result: Ok(()),
            invalid_signature: false,
        });
        assert_eq!(
            (checks.get(), signatures.get()),
            (0, 0),
            "unchecked material reached the signer"
        );
        assert_eq!(
            a.finish(result).err(),
            Some(ReviewAnswerError::SigningFailed)
        );
        job = a.approve(&first_authority).unwrap();
    }
    let result = job.run(&RecordedSigner {
        expected_prompt: &first_prompt,
        slot_public: registered.public(),
        vector: first,
        checks: &checks,
        signatures: &signatures,
        check_result: Ok(()),
        invalid_signature: false,
    });
    assert_eq!((checks.get(), signatures.get()), (1, 1));
    assert!(a.finish(result).is_ok());
    second_job.abandon(&mut b.rules);
}

#[test]
fn cancelled_checks_and_failed_signatures_leave_both_scopes_live() {
    let vectors = vectors();
    for vector in approve_vectors(&vectors) {
        let mut replay = Replay::for_answer(&vectors, vector);
        let authority = replay.authority();
        let public = replay
            .registration
            .presence_binding(A)
            .unwrap()
            .approval_key;
        for (check_result, invalid_signature, error, status, signatures_expected) in [
            (
                Err(SignError::Cancelled),
                false,
                ReviewAnswerError::CheckCancelled,
                ReviewAnswerStatus::CheckCancelled,
                0,
            ),
            (
                Err(SignError::Failed),
                false,
                ReviewAnswerError::SigningFailed,
                ReviewAnswerStatus::SigningFailed,
                0,
            ),
            (
                Ok(()),
                true,
                ReviewAnswerError::SignatureDoesNotVerify,
                ReviewAnswerStatus::SignatureDoesNotVerify,
                1,
            ),
        ] {
            let job = replay.approve(&authority).unwrap();
            let prompt = job.prompt().clone();
            let (checks, signatures) = (Cell::new(0), Cell::new(0));
            let result = job.run(&RecordedSigner {
                expected_prompt: &prompt,
                slot_public: public.public(),
                vector,
                checks: &checks,
                signatures: &signatures,
                check_result,
                invalid_signature,
            });
            assert_eq!(replay.finish(result).err(), Some(error));
            assert_eq!((checks.get(), signatures.get()), (1, signatures_expected));
            let row = replay.rows().next().unwrap();
            assert_eq!(row.answer_status, Some(status));
            assert!(replay.actionable(&authority));
        }
    }
}

#[test]
fn a_full_decline_is_unsigned_on_the_exact_route_for_either_scope() {
    let vectors = vectors();
    for vector in [&vectors["any_approve"], &vectors["unsigned_decline"]] {
        let mut replay = Replay::for_answer(&vectors, vector);
        let (plan, _) = replay.decline(&replay.authority()).unwrap().into_parts();
        let (op, params) = plan.for_test_connection(Some(A)).unwrap();
        assert_eq!(op, Op::CallosumPresenceAnswer);
        let request_id = &vector["notice"]["request_id"];
        assert_eq!(
            *params,
            json!({"request_id": request_id, "answer": "decline"})
        );
        if vector["notice"]["scope"] == "device" {
            assert_eq!(*params, vector["answer"]["request"]["params"]);
        }
        assert!(plan.for_test_connection(Some(B)).is_err());
    }
}

#[test]
fn a_not_sent_receipt_allows_a_fresh_press_but_cannot_release_that_new_attempt() {
    let vectors = vectors();
    for vector in approve_vectors(&vectors) {
        let mut replay = Replay::for_answer(&vectors, vector);
        let authority = replay.authority();
        let (_, first) = replay.decline(&authority).unwrap().into_parts();
        assert_eq!(
            replay.receipt(
                &first,
                Err(PairedError::NotSent(PairedFailure::CannotBeReached).into()),
            ),
            Some(ReviewAnswerStatus::NotSent)
        );
        let (_, second) = replay.decline(&authority).unwrap().into_parts();
        assert_eq!(replay.receipt(&first, Ok(b"{}".to_vec())), None);
        assert_eq!(
            replay.rows().next().unwrap().answer_status,
            Some(ReviewAnswerStatus::Sending)
        );
        assert_eq!(
            replay.receipt(&second, Ok(br#"{"result":{}}"#.to_vec())),
            Some(ReviewAnswerStatus::Acknowledged)
        );
        assert!(!replay.actionable(&authority));
    }
}

#[test]
fn an_unproven_not_sent_reply_keeps_both_review_scopes_non_actionable() {
    let vectors = vectors();
    for vector in approve_vectors(&vectors) {
        let mut replay = Replay::for_answer(&vectors, vector);
        let authority = replay.authority();
        let (_, receipt) = replay.decline(&authority).unwrap().into_parts();
        assert_eq!(
            replay.receipt(
                &receipt,
                Err(CallError::NotSent("reply channel closed".into())),
            ),
            Some(ReviewAnswerStatus::OutcomeUnknown),
        );
        assert!(!replay.actionable(&authority));
        replay.watch = replay
            .rules
            .open_watch_with_mode(A, PresenceWatchMode::Reviews);
        replay.event(&vector["notice"]).unwrap();
        let row = replay.rows().next().unwrap();
        assert_eq!(row.answer_status, Some(ReviewAnswerStatus::OutcomeUnknown));
        assert!(row.authority.is_none());
        let opening = row.opening.clone();
        assert_eq!(
            replay.approve(&opening).err(),
            Some(ReviewAnswerError::Stale)
        );
        assert_eq!(
            replay.decline(&opening).err(),
            Some(ReviewAnswerError::Stale)
        );
    }
}

#[test]
fn full_reply_outcomes_do_not_export_untrusted_reply_text() {
    let vectors = vectors();
    for vector in approve_vectors(&vectors) {
        for (reply, status, answerable) in [
            (Ok(encoded(&vectors["expired"]["answer"]["reply"])), ReviewAnswerStatus::Expired, false),
            (Ok(br#"{"error":{"code":"fed_presence_unknown","detail":{"reason":"PRIVATE_REVIEW_SENTINEL"}}}"#.to_vec()), ReviewAnswerStatus::NoLongerOpen, false),
            (Ok(br#"{"code":"fed_presence_already_answered"}"#.to_vec()), ReviewAnswerStatus::NoLongerOpen, false),
            (Ok(br#"{"code":"fed_presence_bad_statement","detail":{"reason":"signature"}}"#.to_vec()), ReviewAnswerStatus::Refused(ReviewAnswerRefusal::BadSignature), true),
            (Ok(br#"{"code":"PRIVATE_REVIEW_SENTINEL"}"#.to_vec()), ReviewAnswerStatus::Refused(ReviewAnswerRefusal::Unrecognized), true),
            (Ok(br#"{"code":"fed_outcome_unknown","detail":{"reason":"PRIVATE_REVIEW_SENTINEL"}}"#.to_vec()), ReviewAnswerStatus::OutcomeUnknown, false),
            (Ok(br#"{"result":{},"result":{}}"#.to_vec()), ReviewAnswerStatus::OutcomeUnknown, false),
            (Err(CallError::OutcomeUnknown("PRIVATE_REVIEW_SENTINEL".into())), ReviewAnswerStatus::OutcomeUnknown, false),
        ] {
            let mut replay = Replay::for_answer(&vectors, vector);
            let authority = replay.authority();
            let (_, receipt) = replay.decline(&authority).unwrap().into_parts();
            let outcome = replay.receipt(&receipt, reply);
            assert_eq!(outcome, Some(status));
            assert!(!format!("{outcome:?}").contains("PRIVATE_REVIEW_SENTINEL"));
            assert_eq!(replay.actionable(&authority), answerable);
        }
    }
}

#[test]
fn uncertain_answer_survives_reopen_until_a_matching_end_even_without_a_new_open() {
    let vectors = vectors();
    for vector in approve_vectors(&vectors) {
        let mut replay = Replay::for_answer(&vectors, vector);
        let (_, receipt) = replay.decline(&replay.authority()).unwrap().into_parts();
        replay.watch = replay
            .rules
            .open_watch_with_mode(A, PresenceWatchMode::Reviews);
        assert_eq!(replay.rows().count(), 0);
        assert_eq!(
            replay.receipt(&receipt, Err(CallError::OutcomeUnknown("no reply".into()))),
            Some(ReviewAnswerStatus::OutcomeUnknown)
        );
        replay.event(&vector["notice"]).unwrap();
        let row = replay.rows().next().unwrap();
        assert_eq!(row.answer_status, Some(ReviewAnswerStatus::OutcomeUnknown));
        assert!(row.authority.is_none());
        let opening = row.opening.clone();
        assert_eq!(
            replay.decline(&opening).err(),
            Some(ReviewAnswerError::Stale),
            "a replay must not authorize another send"
        );
        replay.watch = replay
            .rules
            .open_watch_with_mode(A, PresenceWatchMode::Reviews);
        let mut wrong_end = vector["ended"].clone();
        if wrong_end.get("request_ref").is_some() {
            wrong_end.as_object_mut().unwrap().remove("request_ref");
        } else {
            wrong_end["request_ref"] = json!("ref-for-a-different-recipient");
        }
        assert!(replay.event(&wrong_end).unwrap().review.is_none());
        assert!(matches!(
            replay.event(&vector["ended"]).unwrap().review,
            Some(ReviewChange::Ended { .. })
        ));
        assert!(matches!(
            replay.event(&vector["notice"]).unwrap().review,
            Some(ReviewChange::Ignored)
        ));
        assert_eq!(replay.receipt(&receipt, Ok(b"{}".to_vec())), None);
    }
}

#[test]
fn after_signing_the_live_watch_registration_and_shortened_deadline_still_matter() {
    let vectors = vectors();
    let [vector, _] = approve_vectors(&vectors);
    for interrupted in [
        "watch replaced",
        "registration changed",
        "ended",
        "deadline",
    ] {
        let mut replay = Replay::for_answer(&vectors, vector);
        let authority = replay.authority();
        let job = replay.approve(&authority).unwrap();
        let prompt = job.prompt().clone();
        let public = replay
            .registration
            .presence_binding(A)
            .unwrap()
            .approval_key;
        let (checks, signatures) = (Cell::new(0), Cell::new(0));
        let result = job.run(&RecordedSigner {
            expected_prompt: &prompt,
            slot_public: public.public(),
            vector,
            checks: &checks,
            signatures: &signatures,
            check_result: Ok(()),
            invalid_signature: false,
        });
        match interrupted {
            "watch replaced" => {
                replay.watch = replay
                    .rules
                    .open_watch_with_mode(A, PresenceWatchMode::Reviews);
                replay.event(&vector["notice"]).unwrap();
            }
            "registration changed" => {
                replay.rules.invalidate_review_registration(A);
                replay.event(&vector["notice"]).unwrap();
            }
            "ended" => {
                replay.event(&vector["ended"]).unwrap();
            }
            "deadline" => {
                let mut shorter = vector["notice"].clone();
                shorter["remaining_ms"] = json!(5);
                replay.event(&shorter).unwrap();
                replay.now += Duration::from_millis(5);
            }
            _ => unreachable!(),
        }
        assert_eq!(
            replay.finish(result).err(),
            Some(ReviewAnswerError::Stale),
            "{interrupted}"
        );
        assert_eq!((checks.get(), signatures.get()), (1, 1));
        assert_eq!(
            replay.decline(&authority).err(),
            Some(ReviewAnswerError::Stale)
        );
        if matches!(interrupted, "watch replaced" | "registration changed") {
            assert!(replay.authority() != authority);
            assert!(replay.actionable(&replay.authority()));
        }
    }
}
