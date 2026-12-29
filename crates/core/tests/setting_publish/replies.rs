use std::{cell::Cell, time::Instant};

use alfonso_core::{
    approval_registration::{ApprovalKey, Keys, LocalAction, LocalTarget, Rules, Slot},
    gate::{DWELL, Gate, Press},
    panes::settings::{
        levels::Half,
        shared::{
            Cause, DispatchTicket, PairReply, PendingReview, Preparation, PublishPress, Resend,
            Review, ReviewDraft, ReviewState, SigningJob,
        },
    },
    vault_card_approval::SignError,
    wire::{
        Request,
        paired_approval::{
            local::{LocalRegistration, LocalStatus},
            registration::ApprovalPublicKey,
        },
        setting_status::{Signer, SigningInput},
        settings::{Edit, EditAction, decode_schema, decode_show},
    },
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;
use subc_control::config::{ConfigFleetPlan, ConfigFleetSubject};
use subc_protocol::{ErrorBody, FrameBuildError, RouteTarget};

const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const TARGET: &str = "c0ffee11d2a94b7e";
const EPOCH: u64 = 10;
const OWNER: u8 = 5;
const REVISION: u64 = 7;
const RECORD_ID: &str = "ffffffffffffffffffffffffffffffff";
const RECORD_DIGEST: &str = "7cd8dd8cd72d816e4c24afd10f4b485f92e9534ff1256d737b7ce3958c86646d";
const SIGNER_FINGERPRINT: &str = "c8f193e678e762f9c4b28fc9e11a6e43d5cd792d2e1e376e56b80a76f22744ac";

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn fixtures() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../fixtures/fleet-setting-publish-v1.3/cases.json"
    ))
    .unwrap()
}

fn case<'a>(fixtures: &'a Value, name: &str) -> &'a Value {
    fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("missing receipt {name}"))
}

fn plan() -> ConfigFleetPlan {
    let fixture: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/config-settings-v1/fleet-plan.json"
    ))
    .unwrap();
    ConfigFleetPlan::from_reply(&encode(&fixture["reply"])).unwrap()
}

fn local_target(epoch: u64) -> LocalTarget {
    LocalTarget {
        computer: TARGET.into(),
        epoch,
    }
}

fn registered(key: ApprovalKey) -> Rules {
    let status = LocalStatus::Registered(LocalRegistration {
        fingerprint: hex::encode(key.fingerprint()),
        registered_at_ms: 1_700_000_000_000,
        computer: None,
    });
    let mut rules = Rules::new(Keys {
        approval: Slot::Found(key),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(Some(local_target(EPOCH)));
    assert!(rules.observe_local_check(true));
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("expected a local registration read");
    };
    rules.local_status_finished(&ticket, Ok(status));
    rules
}

fn prepare(rules: &Rules, plan: ConfigFleetPlan, action: EditAction) -> Review<u8> {
    use alfonso_core::wire::settings::ShowPair;

    let edit = Edit {
        module_id: "spend".into(),
        path: "/limit".into(),
        layer: "fleet".into(),
        project_id: None,
        workspace_id: None,
        action,
    };
    let schema = decode_schema(&encode(&json!({
        "module_id":"spend", "schema_digest":"test", "schema":{
            "properties":{"limit":{"type":"number", "x-ck-fleet":true}}
        }
    })))
    .unwrap();
    let mut shown = json!({
        "module_id":"spend", "base_generation":3, "stamped":true, "effective":{"limit":11},
        "sources": {"/limit":"fleet"}, "layers":[
            {"layer":"default", "document":{"limit":1}},
            {"layer":"fleet", "document":{"limit":11}},
            {"layer":"user", "document":{}}
        ]
    });
    let shown_half = decode_show(&encode(&shown)).unwrap();
    shown["layers"].as_array_mut().unwrap().pop();
    shown["through"] = json!("fleet");
    let pair = ShowPair {
        shown: shown_half,
        above: decode_show(&encode(&shown)).unwrap(),
    };
    let (mut pending, pair_ticket) = PendingReview::begin(
        OWNER,
        ReviewDraft {
            revision: REVISION,
            edit: &edit,
            also: None,
            schema: &schema,
            reference: &pair,
        },
        rules,
        Some(MACHINE),
    )
    .unwrap_or_else(|review| panic!("expected review preparation, got {:?}", review.state()));
    let Some(Preparation::ReadStatus(base)) = pending.pair_finished(
        &pair_ticket,
        Some(PairReply {
            shown_target: pair_ticket.target(Half::Shown),
            above_target: pair_ticket.target(Half::Above),
            schema: &schema,
            pair: &pair,
        }),
        rules,
        Some(MACHINE),
    ) else {
        panic!("expected the base read");
    };
    let rows = [serde_json::from_value::<ConfigFleetSubject>(json!({
        "module_id":"spend", "pointer":"/limit", "subject_key":"bfd6dac74de8b24618f044aebff89998",
        "record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "record_digest":"43dd894fc7d7d865849223276c0523a8175ff3cd29a2f20c6d734b23fe87cbfb",
        "state":"applied", "generation":1, "overridden":[],
    }))
    .unwrap()];
    let Some(Preparation::Plan(request)) =
        pending.status_finished(&base, None, Some(&rows), rules, Some(MACHINE))
    else {
        panic!("expected one plan request");
    };
    let Some(Preparation::ReadStatus(post)) =
        pending.plan_finished(request.ticket, Ok(plan), rules, Some(MACHINE))
    else {
        panic!("expected the post-plan read");
    };
    let Some(Preparation::Finished(review)) =
        pending.status_finished(&post, None, Some(&rows), rules, Some(MACHINE))
    else {
        panic!("expected completed preparation");
    };
    assert!(matches!(review.state(), ReviewState::Approvable));
    review
}

fn press(review: &mut Review<u8>, rules: &Rules) -> Option<SigningJob> {
    let mut gate = Gate::default();
    let start = Instant::now();
    gate.set_active(OWNER.into(), true, start);
    review.publish(
        PublishPress {
            owner: OWNER,
            review: review.id(),
            press: Press::Direct,
            now: start + DWELL,
        },
        &mut gate,
        rules,
        Some(MACHINE),
    )
}

struct Check {
    key: SigningKey,
    calls: Cell<usize>,
}

impl Check {
    fn new(byte: u8) -> Self {
        Self {
            key: SigningKey::from_bytes((&[byte; 32]).into()).unwrap(),
            calls: Cell::new(0),
        }
    }

    fn signature(&self, message: &[u8]) -> Vec<u8> {
        let signature: Signature = self.key.sign(message);
        signature
            .normalize_s()
            .unwrap_or(signature)
            .to_der()
            .as_bytes()
            .to_vec()
    }
}

impl Signer for Check {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.calls.set(self.calls.get() + 1);
        Ok(self.signature(input.as_bytes()))
    }
}

fn pinned_rules() -> Rules {
    let spki = URL_SAFE_NO_PAD
        .decode(
            include_str!(
                "../../../../fixtures/fleet-setting-publish-v1.3/test-approval-key-spki.b64url"
            )
            .trim(),
        )
        .unwrap();
    let point: &[u8; 65] = spki[spki.len() - 65..].try_into().unwrap();
    let key = ApprovalKey::from_public(ApprovalPublicKey::P256(point)).unwrap();
    assert_eq!(hex::encode(key.fingerprint()), SIGNER_FINGERPRINT);
    registered(key)
}

struct Attempt {
    review: Review<u8>,
    rules: Rules,
    check: Check,
    sent: Vec<(DispatchTicket, Request)>,
}

impl Attempt {
    fn new(rules: Rules, check: Check, plan: ConfigFleetPlan, action: EditAction) -> Self {
        let review = prepare(&rules, plan, action);
        Self {
            review,
            rules,
            check,
            sent: Vec::new(),
        }
    }

    fn pinned() -> Self {
        Self::new(
            pinned_rules(),
            Check::new(7),
            plan(),
            EditAction::Set(json!(12)),
        )
    }

    fn handoff(&mut self, expected: &Value) -> DispatchTicket {
        let job = press(&mut self.review, &self.rules).expect("settled press starts signing");
        let result = job.run(&self.check);
        let handoff = self
            .review
            .signing_finished(result, &self.rules, Some(MACHINE))
            .unwrap();
        self.sent.push(handoff.into_parts());
        let [(ticket, (route, _, body))] = &self.sent[..] else {
            panic!("expected exactly one handoff");
        };
        assert_eq!(ticket.machine_id(), MACHINE);
        assert_eq!(ticket.revision(), REVISION);
        assert_eq!(ticket.id().review, self.review.id());
        assert_eq!(ticket.id().epoch, EPOCH);
        assert_eq!(ticket.id().sequence, 1);
        assert_eq!(
            route,
            &RouteTarget::ManagementSurface {
                module_id: "cingulate".into()
            }
        );
        assert_eq!(&serde_json::from_slice::<Value>(body).unwrap(), expected);
        assert!(matches!(self.review.state(), ReviewState::InFlight));
        ticket.clone()
    }

    fn fixture_reply(&mut self, ticket: &DispatchTicket, receipt: &Value) {
        if let Some(error) = receipt["reply"].get("error") {
            self.review.publish_finished(
                ticket,
                Err(CallError::Module(ErrorBody::new(
                    error["code"].as_str().unwrap(),
                    error["message"].as_str().unwrap(),
                ))),
            );
        } else {
            self.review
                .publish_finished(ticket, Ok(&encode(&receipt["reply"])));
        }
    }

    fn counts(&mut self, signers: usize, sends: usize) {
        assert!(
            press(&mut self.review, &self.rules).is_none(),
            "a reply cannot arm another first press"
        );
        assert_eq!(self.check.calls.get(), signers);
        assert_eq!(self.sent.len(), sends);
    }
}

fn published(review: &Review<u8>, digest: &str) {
    let ReviewState::Published {
        record_key,
        revision,
    } = review.state()
    else {
        panic!("expected publication, got {:?}", review.state());
    };
    assert_eq!(record_key.id(), RECORD_ID);
    assert_eq!(record_key.digest(), digest);
    assert_eq!(revision, REVISION);
}

fn rejected(review: &Review<u8>, expected: Cause) {
    let ReviewState::NotApprovable { cause } = review.state() else {
        panic!("expected {expected:?}, got {:?}", review.state());
    };
    assert_eq!(
        std::mem::discriminant(cause),
        std::mem::discriminant(&expected),
        "expected {expected:?}, got {cause:?}"
    );
}

fn unknown(review: &Review<u8>, expected: Resend) {
    let ReviewState::Unknown { resend } = review.state() else {
        panic!(
            "expected Unknown with {expected:?}, got {:?}",
            review.state()
        );
    };
    assert_eq!(resend, expected);
}

#[test]
fn daemon_plan_receipts_settle_their_exact_signed_fixture_requests() {
    let fixtures = fixtures();
    for (name, writes) in [
        ("daemon-plan-published", true),
        ("daemon-plan-identical-retry", true),
        ("daemon-plan-stale", false),
    ] {
        let receipt = case(&fixtures, name);
        let mut attempt = Attempt::pinned();
        let ticket = attempt.handoff(&receipt["request"]);
        attempt.fixture_reply(&ticket, receipt);
        if writes {
            published(&attempt.review, RECORD_DIGEST);
        } else {
            rejected(&attempt.review, Cause::Stale);
        }
        attempt.counts(1, 1);
    }
}

#[test]
fn recorded_shape_only_replies_use_the_real_handoffs_identity_and_state() {
    let fixtures = fixtures();
    let approved = &case(&fixtures, "daemon-plan-published")["request"];
    // The original vectors describe the service envelope, but their requests
    // carry shape-only signatures rather than valid approvals.
    for (name, refusal) in [
        ("module_refused", Some(Cause::OperatorRequired)),
        ("plain_direct_refused", Some(Cause::OperatorRequired)),
        ("wrong_record_kind", Some(Cause::InvalidRequest)),
        ("wrong_payload_digest", Some(Cause::InvalidRequest)),
        ("bad_payload_shape", Some(Cause::InvalidRequest)),
        ("bad_signature_encoding", Some(Cause::InvalidRequest)),
        ("absent_predecessor", Some(Cause::Stale)),
        ("publish_set", None),
        ("identical_republish", None),
        ("record_conflict", Some(Cause::RecordConflict)),
        ("publish_clear", None),
        ("newer_record_already_present", Some(Cause::Stale)),
        ("hub_unavailable", Some(Cause::HubUnavailable)),
    ] {
        let mut attempt = Attempt::pinned();
        let ticket = attempt.handoff(approved);
        attempt.fixture_reply(&ticket, case(&fixtures, name));
        if let Some(refusal) = refusal {
            rejected(&attempt.review, refusal);
        } else {
            unknown(&attempt.review, Resend::Held);
        }
        attempt.counts(1, 1);
    }
}

#[test]
fn only_transport_evidence_of_non_delivery_keeps_the_not_sent_cause() {
    let fixtures = fixtures();
    let receipt = case(&fixtures, "daemon-plan-published");
    let approved = &receipt["request"];
    let mut attempt = Attempt::pinned();
    let ticket = attempt.handoff(approved);
    let rejected_frame = CallError::from(FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    });
    assert_eq!(rejected_frame.never_forwarded(), Some(true));
    let original = format!("{rejected_frame:?}");
    attempt
        .review
        .publish_finished(&ticket, Err(rejected_frame));
    let ReviewState::NotApprovable {
        cause: Cause::NotSent(error),
    } = attempt.review.state()
    else {
        panic!("expected NotSent, got {:?}", attempt.review.state());
    };
    assert_eq!(error.never_forwarded(), Some(true));
    assert_eq!(format!("{error:?}"), original);
    attempt.fixture_reply(&ticket, receipt);
    assert!(
        matches!(attempt.review.state(), ReviewState::NotApprovable { cause: Cause::NotSent(error) } if format!("{error:?}") == original)
    );
    attempt.counts(1, 1);

    for error in [
        CallError::NotSent("reply channel closed".into()),
        CallError::RouteDead(Box::new(ErrorBody::new("unknown_channel", "route closed"))),
        CallError::Module(ErrorBody::new("record_conflict", "not an elicitation code")),
    ] {
        let mut attempt = Attempt::pinned();
        let ticket = attempt.handoff(approved);
        assert_ne!(error.never_forwarded(), Some(true));
        attempt.review.publish_finished(&ticket, Err(error));
        unknown(&attempt.review, Resend::Held);
        attempt.counts(1, 1);
    }
}

#[test]
fn malformed_or_unrecognized_replies_leave_the_approved_request_held() {
    let fixtures = fixtures();
    let approved = &case(&fixtures, "daemon-plan-published")["request"];
    let bad: &[&[u8]] = &[
        br#"{"result":{"outcome":"published"}}"#,
        br#"{"result":{"outcome":"refused","code":"new_code"}}"#,
        br#"{"result":{"outcome":"unknown"}}"#,
        br#"{"result":{"outcome":"published","record_id":1}}"#,
        br#"{"result":{"outcome":"hub_unavailable","outcome":"stale"}}"#,
        br#"{"result":{"outcome":"stale"},"error":{"code":"elicitation_invalid_request"}}"#,
        b"\xff",
    ];
    for body in bad {
        let mut attempt = Attempt::pinned();
        let ticket = attempt.handoff(approved);
        attempt.review.publish_finished(&ticket, Ok(body));
        unknown(&attempt.review, Resend::Held);
        attempt.counts(1, 1);
    }
}

#[test]
fn an_unanswered_dispatch_accepts_only_positive_late_proof_on_its_own_ticket() {
    let fixtures = fixtures();
    let success = case(&fixtures, "daemon-plan-published");
    let stale = case(&fixtures, "daemon-plan-stale");
    let mut a = Attempt::pinned();
    let mut b = Attempt::pinned();
    let first = a.handoff(&success["request"]);
    let other = b.handoff(&success["request"]);
    assert_ne!(first, other);
    assert_ne!(first.id().review, other.id().review);

    a.review.publish_unanswered(&other);
    a.fixture_reply(&other, success);
    assert!(matches!(a.review.state(), ReviewState::InFlight));
    a.review.publish_unanswered(&first);
    a.review.publish_unanswered(&first);
    a.fixture_reply(&first, stale);
    a.fixture_reply(&first, case(&fixtures, "hub_unavailable"));
    unknown(&a.review, Resend::Held);
    a.fixture_reply(&first, success);
    published(&a.review, RECORD_DIGEST);

    b.fixture_reply(&first, stale);
    assert!(matches!(b.review.state(), ReviewState::InFlight));
    b.fixture_reply(&other, stale);
    b.fixture_reply(&other, success);
    rejected(&b.review, Cause::Stale);
    a.review.publish_unanswered(&first);
    a.fixture_reply(&first, stale);
    a.fixture_reply(&first, success);
    published(&a.review, RECORD_DIGEST);
    a.counts(1, 1);
    b.counts(1, 1);
}

#[test]
fn edited_draft_does_not_change_the_revision_returned_by_a_matching_publication() {
    let fixtures = fixtures();
    let success = case(&fixtures, "daemon-plan-published");
    let mut attempt = Attempt::pinned();
    let ticket = attempt.handoff(&success["request"]);
    let draft = (REVISION + 1, EditAction::Set(json!(13)));
    attempt.review.edited(draft.0);
    assert!(matches!(attempt.review.state(), ReviewState::InFlight));
    attempt.review.publish_unanswered(&ticket);
    unknown(&attempt.review, Resend::Revoked);
    attempt.fixture_reply(&ticket, success);
    published(&attempt.review, RECORD_DIGEST);
    assert!(matches!(&draft.1, EditAction::Set(value) if value == &json!(13)));
    attempt.counts(1, 1);
}

#[test]
fn disconnect_cancels_a_queued_signer_but_preserves_an_unanswered_handoff() {
    let mut before = Attempt::pinned();
    let job = press(&mut before.review, &before.rules).unwrap();
    before.rules.observe_local_target(None);
    before.review.observe_registration(&before.rules, None);
    let result = job.run(&before.check);
    assert!(
        before
            .review
            .signing_finished(result, &before.rules, None)
            .is_none()
    );
    rejected(&before.review, Cause::Invalidated);
    before.counts(0, 0);

    let fixtures = fixtures();
    let success = case(&fixtures, "daemon-plan-published");
    for report_disconnect in [false, true] {
        let mut after = Attempt::pinned();
        let ticket = after.handoff(&success["request"]);
        if report_disconnect {
            after.rules.observe_local_target(None);
            after.review.observe_registration(&after.rules, None);
            unknown(&after.review, Resend::Held);
        }
        after
            .rules
            .observe_local_target(Some(local_target(EPOCH + 1)));
        after
            .review
            .observe_registration(&after.rules, Some(MACHINE));
        unknown(&after.review, Resend::Held);
        after.fixture_reply(&ticket, success);
        after.fixture_reply(&ticket, case(&fixtures, "daemon-plan-stale"));
        after.review.publish_unanswered(&ticket);
        unknown(&after.review, Resend::Held);
        after.counts(1, 1);
    }
}

#[test]
fn synthetic_fractional_set_and_clear_are_verified_before_publication() {
    let fixtures = fixtures();
    let success = case(&fixtures, "daemon-plan-published");
    for (action, payload) in [
        (EditAction::Set(json!(12.5)), &b"{\"set\":12.5}"[..]),
        (EditAction::Remove, &b"{\"clear\":true}"[..]),
    ] {
        let check = Check::new(9);
        let point = check.key.verifying_key().to_encoded_point(false);
        let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
            point.as_bytes().try_into().unwrap(),
        ))
        .unwrap();
        let signer = hex::encode(Sha256::digest(point.as_bytes()));
        let mut plan = plan();
        plan.payload_b64url = URL_SAFE_NO_PAD.encode(payload);
        plan.record["value_digest"] = json!(hex::encode(Sha256::digest(payload)));
        let record = serde_jcs::to_vec(&plan.record).unwrap();
        plan.record_b64url = URL_SAFE_NO_PAD.encode(&record);
        let digest = hex::encode(Sha256::digest(&record));
        let message = format!(
            r#"{{"kind":"fleet-signature/v1","record_digest":"{digest}","signer":{{"fingerprint":"{signer}","key":"device"}}}}"#
        );
        let expected = json!({
            "method":"fleet.setting_publish",
            "params":{
                "record_b64url": plan.record_b64url,
                "payload_b64url": URL_SAFE_NO_PAD.encode(payload),
                "signature_b64url": URL_SAFE_NO_PAD.encode(check.signature(message.as_bytes())),
                "signer": signer,
            },
        });
        let mut attempt = Attempt::new(registered(key), check, plan, action);
        let ticket = attempt.handoff(&expected);
        attempt.fixture_reply(&ticket, success);
        published(&attempt.review, &digest);
        attempt.counts(1, 1);
    }
}

#[test]
fn a_replaced_registration_cannot_restore_resend_or_erase_same_epoch_evidence() {
    let data = fixtures();
    let success = case(&data, "daemon-plan-published");
    for lost_first in [false, true] {
        let mut a = Attempt::pinned();
        let first = a.handoff(&success["request"]);
        if lost_first {
            a.review.publish_unanswered(&first);
            unknown(&a.review, Resend::Held);
        }
        a.rules.observe_keys(Keys {
            approval: Slot::Missing,
            deposit: Slot::Missing,
        });
        a.review.observe_registration(&a.rules, Some(MACHINE));
        if !lost_first {
            assert!(matches!(a.review.state(), ReviewState::InFlight));
        }
        a.rules = pinned_rules();
        a.review.observe_registration(&a.rules, Some(MACHINE));
        a.review.publish_unanswered(&first);
        unknown(&a.review, Resend::Revoked);
        a.fixture_reply(&first, case(&data, "daemon-plan-stale"));
        unknown(&a.review, Resend::Revoked);
        a.fixture_reply(&first, success);
        published(&a.review, RECORD_DIGEST);
        a.counts(1, 1);
    }
}

#[test]
fn a_new_draft_does_not_turn_the_first_negative_answer_into_a_lost_reply() {
    let data = fixtures();
    let approval = case(&data, "daemon-plan-published");
    for (name, expected) in [
        ("hub_unavailable", Cause::HubUnavailable),
        ("record_conflict", Cause::RecordConflict),
    ] {
        let mut a = Attempt::pinned();
        let t = a.handoff(&approval["request"]);
        a.review.edited(REVISION + 1);
        assert!(matches!(a.review.state(), ReviewState::InFlight));
        a.fixture_reply(&t, case(&data, name));
        a.review.publish_unanswered(&t);
        a.fixture_reply(&t, approval);
        rejected(&a.review, expected);
        a.counts(1, 1);
    }
}

#[test]
fn losing_the_connection_retires_late_proof_even_if_the_machine_returns() {
    let data = fixtures();
    let approval = case(&data, "daemon-plan-published");
    let mut a = Attempt::pinned();
    let t = a.handoff(&approval["request"]);
    a.review.publish_unanswered(&t);
    unknown(&a.review, Resend::Held);
    a.rules.observe_local_target(None);
    a.review.observe_registration(&a.rules, None);
    a.fixture_reply(&t, approval);
    unknown(&a.review, Resend::Held);
    a.rules.observe_local_target(Some(local_target(EPOCH + 1)));
    a.review.observe_registration(&a.rules, Some(MACHINE));
    a.fixture_reply(&t, approval);
    a.review.edited(REVISION + 1);
    unknown(&a.review, Resend::Revoked);
    a.fixture_reply(&t, approval);
    unknown(&a.review, Resend::Revoked);
    a.counts(1, 1);
}
