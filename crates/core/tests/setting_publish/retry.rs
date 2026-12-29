use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use alfonso_core::{
    approval_registration::{
        ApprovalKey, Failure, KeyFailure, Keys, LocalAction, LocalTarget, Rules, Slot, Ticket,
    },
    gate::{DWELL, EXPIRY, Gate, Operation, Press},
    panes::settings::{
        levels::Half,
        shared::{
            DispatchTicket, PairReply, PairTicket, PendingReview, PlanRequest, Preparation,
            PublishHandoff, PublishPress, RegistrationIdentity, RegistrationObservation, Resend,
            RetryProgress, RetryReply, Review, ReviewDraft, ReviewState, StatusPhase, StatusTicket,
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
        settings::{Edit, EditAction, Schema, ShowPair, decode_schema, decode_show},
    },
};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::{Value, json};
use subc_control::config::{ConfigFleetPlan, ConfigFleetSubject};

const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const OTHER_MACHINE: &str = "fedcba9876543210fedcba9876543210";
const TARGET: &str = "c0ffee11d2a94b7e";
const EPOCH: u64 = 10;
const OWNER: u8 = 5;
const REVISION: u64 = 7;
const REGISTERED_AT: u64 = 1_700_000_000_000;
const SUBJECT: &str = "bfd6dac74de8b24618f044aebff89998";
const PREDECESSOR_ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HELD_ID: &str = "ffffffffffffffffffffffffffffffff";
const HELD_DIGEST: &str = "7cd8dd8cd72d816e4c24afd10f4b485f92e9534ff1256d737b7ce3958c86646d";
const OTHER_DIGEST: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn predecessor() -> Value {
    json!({
        "module_id":"spend", "pointer":"/limit", "subject_key":SUBJECT,
        "record_id":PREDECESSOR_ID,
        "record_digest":"43dd894fc7d7d865849223276c0523a8175ff3cd29a2f20c6d734b23fe87cbfb",
        "state":"applied", "generation":1, "overridden":[],
    })
}

fn held(digest: &str) -> Value {
    json!({
        "module_id":"spend", "pointer":"/limit", "subject_key":SUBJECT,
        "record_id":HELD_ID, "record_digest":digest,
        "state":"waiting", "generation":2, "overridden":[],
    })
}

fn row(value: Value) -> [ConfigFleetSubject; 1] {
    [serde_json::from_value(value).unwrap()]
}

fn schema(marked: bool) -> Schema {
    decode_schema(&encode(&json!({
        "module_id":"spend", "schema_digest":"test", "schema":{
            "properties":{"limit":{"type":"number", "x-ck-fleet":marked}}
        }
    })))
    .unwrap()
}

fn show_pair(limit: u64, generation: u64, file_error: bool) -> ShowPair {
    let mut shown = json!({
        "module_id":"spend", "base_generation":generation, "stamped":true,
        "effective":{"limit":limit}, "sources":{"/limit":"fleet"}, "layers":[
            {"layer":"default", "document":{"limit":1}},
            {"layer":"fleet", "document":{"limit":limit}},
            {"layer":"user", "document":{}}
        ]
    });
    if file_error {
        shown["file_error"] = json!({"code":"read_failed", "layer":"user", "path":"/example", "message":"unreadable"});
    }
    let shown_half = decode_show(&encode(&shown)).unwrap();
    shown.as_object_mut().unwrap().remove("file_error");
    shown["layers"].as_array_mut().unwrap().pop();
    shown["through"] = json!("fleet");
    ShowPair {
        shown: shown_half,
        above: decode_show(&encode(&shown)).unwrap(),
    }
}

fn pair_reply<'a>(ticket: &'a PairTicket, schema: &'a Schema, pair: &'a ShowPair) -> PairReply<'a> {
    PairReply {
        shown_target: ticket.target(Half::Shown),
        above_target: ticket.target(Half::Above),
        schema,
        pair,
    }
}

fn receipt(name: &str) -> Value {
    let vectors: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/fleet-setting-publish-v1.3/cases.json"
    ))
    .unwrap();
    vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()
        .clone()
}

#[derive(Default)]
struct RecordingTransport {
    plans: usize,
    sends: Vec<(DispatchTicket, Request)>,
}

impl RecordingTransport {
    fn plan(&mut self, request: &PlanRequest) -> ConfigFleetPlan {
        self.plans += 1;
        assert_eq!(request.base_generations.get("spend"), Some(&3));
        assert_eq!(request.edit.path, "/limit");
        let fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/config-settings-v1/fleet-plan.json"
        ))
        .unwrap();
        ConfigFleetPlan::from_reply(&encode(&fixture["reply"])).unwrap()
    }

    fn handoff(&mut self, handoff: Option<PublishHandoff>) -> Option<DispatchTicket> {
        let (ticket, request) = handoff?.into_parts();
        self.sends.push((ticket.clone(), request));
        Some(ticket)
    }
}

struct TestSigner {
    key: SigningKey,
    calls: Cell<usize>,
}

impl Signer for TestSigner {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.calls.set(self.calls.get() + 1);
        let sig: Signature = self.key.sign(input.as_bytes());
        Ok(sig.normalize_s().unwrap_or(sig).to_der().as_bytes().into())
    }
}

fn private_key(byte: u8) -> SigningKey {
    SigningKey::from_bytes((&[byte; 32]).into()).unwrap()
}

fn approval_key(key: &SigningKey) -> ApprovalKey {
    let public = key.verifying_key().to_encoded_point(false);
    ApprovalKey::from_public(ApprovalPublicKey::P256(
        public.as_bytes().try_into().unwrap(),
    ))
    .unwrap()
}

fn registration(key: &ApprovalKey, registered_at_ms: u64) -> LocalStatus {
    LocalStatus::Registered(LocalRegistration {
        fingerprint: hex::encode(key.fingerprint()),
        registered_at_ms,
        computer: None,
    })
}

fn target(computer: &str, epoch: u64) -> LocalTarget {
    LocalTarget {
        computer: computer.into(),
        epoch,
    }
}

struct Attempt {
    review: Review<u8>,
    rules: Rules,
    gate: Gate,
    now: Instant,
    signer: TestSigner,
    key: ApprovalKey,
    identity: RegistrationIdentity,
    transport: RecordingTransport,
}

impl Attempt {
    fn new() -> Self {
        let signer = TestSigner {
            key: private_key(7),
            calls: Cell::new(0),
        };
        let key = approval_key(&signer.key);
        let mut rules = Rules::new(Keys {
            approval: Slot::Found(key.clone()),
            deposit: Slot::Missing,
        });
        rules.observe_local_target(Some(target(TARGET, EPOCH)));
        assert!(rules.observe_local_check(true));
        let Some(LocalAction::Status(read, _)) = rules.read_local_status() else {
            panic!("expected a local registration read");
        };
        rules.local_status_finished(&read, Ok(registration(&key, REGISTERED_AT)));
        let identity = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();

        let mut transport = RecordingTransport::default();
        let (schema, pair) = (schema(true), show_pair(11, 3, false));
        let edit = Edit {
            module_id: "spend".into(),
            path: "/limit".into(),
            layer: "fleet".into(),
            project_id: None,
            workspace_id: None,
            action: EditAction::Set(json!(12)),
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
            &rules,
            Some(MACHINE),
        )
        .unwrap_or_else(|review| panic!("expected preparation, got {:?}", review.state()));
        let Some(Preparation::ReadStatus(base)) = pending.pair_finished(
            &pair_ticket,
            Some(pair_reply(&pair_ticket, &schema, &pair)),
            &rules,
            Some(MACHINE),
        ) else {
            panic!("expected the initial status read")
        };
        let base_rows = row(predecessor());
        let Some(Preparation::Plan(request)) =
            pending.status_finished(&base, None, Some(&base_rows), &rules, Some(MACHINE))
        else {
            panic!("expected the plan request")
        };
        let plan = transport.plan(&request);
        let Some(Preparation::ReadStatus(post)) =
            pending.plan_finished(request.ticket, Ok(plan), &rules, Some(MACHINE))
        else {
            panic!("expected the post-plan status read")
        };
        let Some(Preparation::Finished(mut review)) =
            pending.status_finished(&post, None, Some(&base_rows), &rules, Some(MACHINE))
        else {
            panic!("expected completed preparation")
        };

        let start = Instant::now();
        let now = start + DWELL;
        let mut gate = Gate::default();
        gate.set_active(OWNER.into(), true, start);
        let job = review
            .publish(
                PublishPress {
                    owner: OWNER,
                    review: review.id(),
                    press: Press::Direct,
                    now,
                },
                &mut gate,
                &rules,
                Some(MACHINE),
            )
            .expect("settled publish press");
        assert!(
            transport
                .handoff(review.signing_finished(job.run(&signer), &rules, Some(MACHINE)))
                .is_some()
        );
        assert!(matches!(review.state(), ReviewState::InFlight));
        Self {
            review,
            rules,
            gate,
            now,
            signer,
            key,
            identity,
            transport,
        }
    }

    fn lost() -> Self {
        let mut attempt = Self::new();
        let first = &attempt.transport.sends[0].0;
        let observe = attempt
            .review
            .publish_unanswered(first)
            .expect("loss starts an observe read");
        attempt
            .review
            .observe_finished(&observe, None, None, &attempt.rules, Some(MACHINE));
        attempt.unknown(Resend::Held, 1);
        attempt
    }

    fn retry(&mut self) -> Option<StatusTicket> {
        self.review.retry(
            PublishPress {
                owner: OWNER,
                review: self.review.id(),
                press: Press::Direct,
                now: self.now,
            },
            &mut self.gate,
            &self.rules,
            Some(MACHINE),
        )
    }

    fn retry_read(&mut self) -> StatusTicket {
        let ticket = self.retry().expect("fresh retry press should read status");
        assert_eq!(ticket.phase(), StatusPhase::PostLoss);
        assert_eq!(ticket.filter(), None);
        assert_eq!(ticket.id().review, self.review.id());
        ticket
    }

    fn post_loss(
        &mut self,
        ticket: &StatusTicket,
        rows: Option<&[ConfigFleetSubject]>,
    ) -> Option<DispatchTicket> {
        self.post_loss_filtered(ticket, rows, None)
    }

    fn post_loss_filtered(
        &mut self,
        ticket: &StatusTicket,
        rows: Option<&[ConfigFleetSubject]>,
        filter: Option<&str>,
    ) -> Option<DispatchTicket> {
        self.transport.handoff(self.review.retry_finished(
            RetryReply {
                owner: OWNER,
                ticket,
                actual_filter: filter,
                rows,
                now: self.now,
            },
            &mut self.gate,
            &self.rules,
            Some(MACHINE),
        ))
    }

    fn complete_with_predecessor(&mut self, ticket: &StatusTicket) -> Option<DispatchTicket> {
        self.post_loss(ticket, Some(&row(predecessor())))
    }

    fn refresh(&mut self) -> PairTicket {
        self.review
            .request_pair_refresh(OWNER, &self.rules, Some(MACHINE))
            .expect("fresh pair ticket")
    }

    fn complete_pair(&mut self, ticket: &PairTicket, schema: &Schema, pair: &ShowPair) {
        self.review.pair_finished(
            ticket,
            Some(pair_reply(ticket, schema, pair)),
            &self.rules,
            Some(MACHINE),
        );
    }

    fn deliver_registration(&mut self) {
        self.review.observe_registration(&self.rules, Some(MACHINE));
    }

    fn start_registration_read(&mut self) -> Ticket {
        let Some(LocalAction::Status(read, _)) = self.rules.read_local_status() else {
            panic!("expected a fresh registration read");
        };
        self.deliver_registration();
        read
    }

    fn set_slot(&mut self, approval: Slot<ApprovalKey>) {
        self.rules.observe_keys(Keys {
            approval,
            deposit: Slot::Missing,
        });
        self.deliver_registration();
    }

    fn read_registration(&mut self, registered_at_ms: u64) {
        let read = self.start_registration_read();
        self.rules
            .local_status_finished(&read, Ok(registration(&self.key, registered_at_ms)));
        self.deliver_registration();
    }

    fn reconnect(&mut self, computer: &str) {
        self.rules.observe_local_target(None);
        self.deliver_registration();
        self.rules
            .observe_local_target(Some(target(computer, EPOCH + 1)));
        self.deliver_registration();
        assert!(self.rules.observe_local_check(true));
        self.deliver_registration();
    }

    fn counts(&self, sends: usize) {
        assert_eq!(self.transport.sends.len(), sends, "transport handoff count");
        assert_eq!(self.signer.calls.get(), 1, "signer invocation count");
        assert_eq!(self.transport.plans, 1, "plan request count");
    }

    fn unknown(&self, expected: Resend, sends: usize) {
        self.counts(sends);
        assert!(
            matches!(self.review.state(), ReviewState::Unknown { resend } if resend == expected),
            "expected Unknown with {expected:?}, got {:?}",
            self.review.state()
        );
    }

    fn prove_publication(&mut self) {
        let ticket = self
            .review
            .observe(&self.rules, Some(MACHINE))
            .expect("proof-only observe");
        self.review.observe_finished(
            &ticket,
            None,
            Some(&row(held(HELD_DIGEST))),
            &self.rules,
            Some(MACHINE),
        );
    }

    fn published(&self, sends: usize) {
        self.counts(sends);
        let ReviewState::Published {
            record_key,
            revision,
        } = self.review.state()
        else {
            panic!("expected publication, got {:?}", self.review.state());
        };
        assert_eq!(
            (record_key.id(), record_key.digest(), revision),
            (HELD_ID, HELD_DIGEST, REVISION)
        );
    }
}

#[test]
fn retry_readiness_agrees_with_a_press_before_during_and_after_a_cancelled_read() {
    let mut a = Attempt::lost();
    assert!(a.review.retry_ready(&a.rules, Some(MACHINE)));
    let read = a.retry_read();
    assert!(!a.review.retry_ready(&a.rules, Some(MACHINE)));
    assert!(a.retry().is_none());

    a.review.cancel_retry_press();
    assert!(
        !a.review.retry_ready(&a.rules, Some(MACHINE)),
        "cancelling the press did not finish its retry read"
    );
    assert!(a.retry().is_none());
    assert!(a.complete_with_predecessor(&read).is_none());
    assert!(a.review.retry_ready(&a.rules, Some(MACHINE)));
    let next = a.retry_read();
    assert!(a.complete_with_predecessor(&next).is_some());
    assert!(!a.review.retry_ready(&a.rules, Some(MACHINE)));
    assert!(a.retry().is_none());
}

#[test]
fn retry_readiness_agrees_with_a_press_for_refresh_epoch_and_registration() {
    let mut a = Attempt::lost();
    let (schema, pair) = (schema(true), show_pair(11, 3, false));
    let refresh = a.refresh();
    assert!(!a.review.retry_ready(&a.rules, Some(MACHINE)));
    assert!(a.retry().is_none());
    a.complete_pair(&refresh, &schema, &pair);
    assert!(a.review.retry_ready(&a.rules, Some(MACHINE)));

    a.reconnect(TARGET);
    a.read_registration(REGISTERED_AT);
    assert!(!a.review.retry_ready(&a.rules, Some(MACHINE)), "pair epoch is stale");
    assert!(a.retry().is_none());
    let refresh = a.refresh();
    a.complete_pair(&refresh, &schema, &pair);
    assert!(a.review.retry_ready(&a.rules, Some(MACHINE)));

    let read = a.start_registration_read();
    assert!(!a.review.retry_ready(&a.rules, Some(MACHINE)), "registration unavailable");
    assert!(a.retry().is_none());
    a.rules.local_status_finished(&read, Ok(registration(&a.key, REGISTERED_AT)));
    assert!(a.review.retry_ready(&a.rules, Some(MACHINE)));

    // Test against replacement before the review has received the observation.
    a.rules.observe_keys(Keys { approval: Slot::Missing, deposit: Slot::Missing });
    assert!(!a.review.retry_ready(&a.rules, Some(MACHINE)), "registration replaced");
    assert!(a.retry().is_none());
    a.unknown(Resend::Revoked, 1);
}

#[test]
fn explicit_retry_progress_distinguishes_checking_saving_and_unanswered() {
    let mut a = Attempt::new();
    assert_eq!(a.review.retry_progress(), None, "initial dispatch");
    let first = &a.transport.sends[0].0;
    let observe = a.review.publish_unanswered(first).unwrap();
    assert_eq!(a.review.retry_progress(), None, "unanswered initial attempt");
    a.review
        .observe_finished(&observe, None, None, &a.rules, Some(MACHINE));

    let cancelled = a.retry_read();
    assert_eq!(a.review.retry_progress(), Some(RetryProgress::Checking));
    a.review.cancel_retry_press();
    assert_eq!(a.review.retry_progress(), None, "proof-only read");
    assert!(!a.review.retry_ready(&a.rules, Some(MACHINE)));
    assert!(a.complete_with_predecessor(&cancelled).is_none());

    let read = a.retry_read();
    assert_eq!(a.review.retry_progress(), Some(RetryProgress::Checking));
    let retry = a.complete_with_predecessor(&read).unwrap();
    assert_eq!(a.review.retry_progress(), Some(RetryProgress::Saving));
    a.unknown(Resend::Held, 2);

    assert!(a.review.publish_unanswered(&retry).is_some());
    assert_eq!(a.review.retry_progress(), None, "unanswered retry");
    a.unknown(Resend::Held, 2);
}

#[test]
fn unchanged_predecessor_hands_off_the_exact_signed_bytes_only_once_per_press() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    assert!(a.retry().is_none(), "one read for the press");
    a.unknown(Resend::Held, 1);
    let sent = a.complete_with_predecessor(&read).expect("retry handoff");
    let [(first, (_, _, first_body)), (second, (_, _, second_body))] = &a.transport.sends[..]
    else {
        panic!("expected one handoff for each press");
    };
    assert_eq!(&sent, second);
    assert_ne!(first.id(), second.id());
    assert_eq!(second_body, first_body);
    for (name, body) in [
        ("daemon-plan-published", first_body),
        ("daemon-plan-identical-retry", second_body),
    ] {
        assert_eq!(
            serde_json::from_slice::<Value>(body).unwrap(),
            receipt(name)["request"]
        );
    }
    assert!(
        a.complete_with_predecessor(&read).is_none(),
        "single-use reply"
    );
    assert!(a.retry().is_none(), "the retry handoff is in flight");
    a.unknown(Resend::Held, 2);
}

#[test]
fn a_concurrent_pending_record_or_new_local_override_prevents_a_second_send() {
    let mut concurrent = predecessor();
    concurrent["pending"] = json!({
        "record_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "generation":1,
        "record_digest":OTHER_DIGEST,"state":"waiting","reason":"signer_unknown",
    });
    let mut overridden = predecessor();
    overridden["state"] = json!("applied_overridden");
    overridden["overridden"] = json!(["/limit"]);
    for changed in [concurrent, overridden] {
        let mut a = Attempt::lost();
        let read = a.retry_read();
        assert!(a.post_loss(&read, Some(&row(changed))).is_none());
        a.unknown(Resend::Revoked, 1);
        assert!(a.retry().is_none());
        a.prove_publication();
        a.published(1);
    }
}

#[test]
fn moving_the_window_during_the_read_needs_a_new_press_even_after_settling() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    a.gate.moved(OWNER.into(), a.now);
    a.now += DWELL;
    assert!(a.complete_with_predecessor(&read).is_none());
    a.unknown(Resend::Held, 1);
    let fresh = a.retry_read();
    assert!(a.complete_with_predecessor(&fresh).is_some());
    a.unknown(Resend::Held, 2);
    assert_eq!(a.transport.sends[0].1.2, a.transport.sends[1].1.2);
}

#[test]
fn a_late_receipt_before_the_status_read_never_spends_a_second_press() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    let first = &a.transport.sends[0].0;
    assert!(
        a.review
            .publish_finished(first, Ok(&receipt_reply("daemon-plan-published")))
            .is_none()
    );
    assert!(a.complete_with_predecessor(&read).is_none());
    a.published(1);
    assert!(a.retry().is_none());
}

#[test]
fn exact_publication_in_the_post_loss_read_reconciles_without_resending() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    assert!(a.post_loss(&read, Some(&row(held(HELD_DIGEST)))).is_none());
    a.published(1);
}

#[test]
fn incompatible_post_loss_evidence_permanently_revokes_resend() {
    let mut different_head = predecessor();
    different_head["record_id"] = json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let mut pending_head = predecessor();
    pending_head["pending"] = json!({
        "record_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "generation":2,
        "record_digest":OTHER_DIGEST,"state":"refused",
    });
    let mut different_digest = predecessor();
    different_digest["record_digest"] = json!(OTHER_DIGEST);
    let cases: [Vec<ConfigFleetSubject>; 5] = [
        row(different_head).into(),
        row(pending_head).into(),
        row(different_digest).into(),
        row(held(OTHER_DIGEST)).into(),
        Vec::new(),
    ];
    for rows in cases {
        let mut a = Attempt::lost();
        let read = a.retry_read();
        assert!(a.post_loss(&read, Some(&rows)).is_none());
        a.unknown(Resend::Revoked, 1);
        let restored = a.review.observe(&a.rules, Some(MACHINE)).unwrap();
        a.review.observe_finished(
            &restored,
            None,
            Some(&row(predecessor())),
            &a.rules,
            Some(MACHINE),
        );
        assert!(
            a.retry().is_none(),
            "restoring the predecessor cannot restore the right to resend"
        );
        a.unknown(Resend::Revoked, 1);
    }
}

#[test]
fn unreadable_or_wrong_scope_reads_keep_the_retry_for_a_new_press() {
    let mut damaged = predecessor();
    damaged["reason"] = json!("schema_damaged");
    let mut foreign_subject = predecessor();
    foreign_subject["pointer"] = json!("/other");
    let mut foreign_id = held(HELD_DIGEST);
    foreign_id["pointer"] = json!("/other");
    foreign_id["subject_key"] = json!("0123456789abcdef0123456789abcdef");
    let damaged = row(damaged);
    let foreign_subject = row(foreign_subject);
    let foreign_id = row(foreign_id);
    let predecessor = row(predecessor());
    for (rows, filter) in [
        (Some(damaged.as_slice()), None),
        (Some(foreign_subject.as_slice()), None),
        (Some(foreign_id.as_slice()), None),
        (None, None),
        (Some(predecessor.as_slice()), Some("spend")),
    ] {
        let mut a = Attempt::lost();
        let read = a.retry_read();
        assert!(a.post_loss_filtered(&read, rows, filter).is_none());
        a.unknown(Resend::Held, 1);
        let fresh = a.retry_read();
        assert_ne!(read, fresh);
        assert!(
            a.complete_with_predecessor(&read).is_none(),
            "late reply cannot spend the newer press"
        );
        assert!(a.complete_with_predecessor(&fresh).is_some());
        a.unknown(Resend::Held, 2);
    }
}

fn unrelated_operation() -> Operation {
    Operation {
        kind: "unrelated",
        target: "elsewhere".into(),
        choice: "confirm".into(),
    }
}

#[test]
fn cancelled_retry_read_is_proof_only_and_leaves_the_new_reservation_intact() {
    for rows in [
        row(predecessor()),
        row(held(HELD_DIGEST)),
        row(held(OTHER_DIGEST)),
    ] {
        let expected = if rows[0].record_id == PREDECESSOR_ID {
            Some(Resend::Held)
        } else if rows[0].record_digest.as_deref() == Some(HELD_DIGEST) {
            None
        } else {
            Some(Resend::Revoked)
        };
        let mut a = Attempt::lost();
        let read = a.retry_read();
        a.review.cancel_retry_press();
        let other = unrelated_operation();
        a.gate
            .authorize(other.clone(), Press::Direct, a.now)
            .unwrap();
        assert!(
            a.retry().is_none(),
            "the proof-only read is still outstanding"
        );
        assert!(a.post_loss(&read, Some(&rows)).is_none());
        assert!(a.gate.consume(&other, a.now).is_ok());
        assert!(a.gate.consume(&other, a.now).is_err());
        if let Some(resend) = expected {
            a.unknown(resend, 1);
            if resend == Resend::Held {
                let fresh = a.retry_read();
                assert!(a.complete_with_predecessor(&fresh).is_some());
                a.unknown(Resend::Held, 2);
            }
        } else {
            a.published(1);
        }
    }
}

#[test]
fn expired_reservation_sends_nothing_until_a_fresh_press() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    a.now += EXPIRY + Duration::from_nanos(1);
    assert!(
        a.complete_with_predecessor(&read).is_none(),
        "expired retry reservation must not hand off"
    );
    a.unknown(Resend::Held, 1);
    let fresh = a.retry_read();
    a.now += EXPIRY;
    assert!(
        a.complete_with_predecessor(&fresh).is_some(),
        "the gate permits the exact expiry boundary"
    );
    a.unknown(Resend::Held, 2);
}

#[test]
fn retry_requires_dwell_a_direct_press_and_a_writing_window() {
    let mut a = Attempt::lost();
    a.gate.moved(OWNER.into(), a.now);
    assert!(a.retry().is_none());
    a.now += DWELL;
    for press in [Press::of_pointer(false, 2), Press::of_key(true)] {
        assert!(
            a.review
                .retry(
                    PublishPress {
                        owner: OWNER,
                        review: a.review.id(),
                        press,
                        now: a.now
                    },
                    &mut a.gate,
                    &a.rules,
                    Some(MACHINE),
                )
                .is_none()
        );
    }
    let read = a.retry_read();
    a.review.look_only();
    a.gate.look_only();
    assert!(a.complete_with_predecessor(&read).is_none());
    assert!(a.retry().is_none());
    a.unknown(Resend::Held, 1);
}

#[test]
fn wrong_owner_and_replacement_review_leave_window_reservations_alone() {
    let mut a = Attempt::lost();
    let mut other_gate = Gate::default();
    other_gate.set_active(u64::from(OWNER + 1), true, a.now - DWELL);
    let operation = unrelated_operation();
    other_gate
        .authorize(operation.clone(), Press::Direct, a.now)
        .unwrap();
    assert!(
        a.review
            .retry(
                PublishPress {
                    owner: OWNER + 1,
                    review: a.review.id(),
                    press: Press::Direct,
                    now: a.now
                },
                &mut other_gate,
                &a.rules,
                Some(MACHINE),
            )
            .is_none()
    );
    let read = a.retry_read();
    let rows = row(predecessor());
    let handoff = a.review.retry_finished(
        RetryReply {
            owner: OWNER + 1,
            ticket: &read,
            actual_filter: None,
            rows: Some(&rows),
            now: a.now,
        },
        &mut other_gate,
        &a.rules,
        Some(MACHINE),
    );
    assert!(a.transport.handoff(handoff).is_none());
    assert!(other_gate.consume(&operation, a.now).is_ok());
    a.unknown(Resend::Held, 1);

    let mut replacement = Attempt::lost();
    let current = replacement.retry_read();
    assert!(replacement.complete_with_predecessor(&read).is_none());
    assert!(replacement.complete_with_predecessor(&current).is_some());
    replacement.unknown(Resend::Held, 2);
    assert!(
        a.complete_with_predecessor(&read).is_some(),
        "wrong owner did not retire the read or spend the gate"
    );
    a.unknown(Resend::Held, 2);
}

#[test]
fn refresh_start_cancels_the_press_and_a_file_error_holds_retry_until_a_clean_pair() {
    for file_error in [false, true] {
        let mut a = Attempt::lost();
        let read = a.retry_read();
        let refresh = a.refresh();
        assert!(a.retry().is_none());
        a.complete_pair(&refresh, &schema(true), &show_pair(11, 42, file_error));
        assert!(
            a.complete_with_predecessor(&read).is_none(),
            "refresh must not revive the cancelled press"
        );
        a.unknown(Resend::Held, 1);
        if file_error {
            assert!(
                a.retry().is_none(),
                "last-approved values are not current pair evidence"
            );
            let fresh = a.refresh();
            a.complete_pair(&fresh, &schema(true), &show_pair(11, 43, false));
        }
        let fresh = a.retry_read();
        assert!(a.complete_with_predecessor(&fresh).is_some());
        a.unknown(Resend::Held, 2);
    }
}

#[test]
fn confirmed_pair_or_declaration_changes_and_new_revisions_revoke_but_keep_proof() {
    for change in [
        "content",
        "declaration",
        "draft before press",
        "draft after press",
    ] {
        let mut a = Attempt::lost();
        let read = (change != "draft before press").then(|| a.retry_read());
        match change {
            "content" | "declaration" => {
                let refresh = a.refresh();
                let marked = change != "declaration";
                let limit = if change == "content" { 10 } else { 11 };
                a.complete_pair(&refresh, &schema(marked), &show_pair(limit, 3, false));
                let restored = a.refresh();
                a.complete_pair(&restored, &schema(true), &show_pair(11, 3, false));
            }
            _ => {
                a.review.edited(REVISION + 1);
                a.review.edited(REVISION + 2);
            }
        }
        if let Some(read) = read {
            assert!(a.complete_with_predecessor(&read).is_none());
        }
        assert!(a.retry().is_none(), "{change}");
        a.unknown(Resend::Revoked, 1);
        a.prove_publication();
        a.published(1);
    }
}

#[test]
fn same_key_reregistered_between_presses_or_during_retry_is_permanently_revoked() {
    for during_retry in [false, true] {
        let mut a = Attempt::lost();
        let read = during_retry.then(|| a.retry_read());
        a.read_registration(REGISTERED_AT + 1);
        a.unknown(Resend::Revoked, 1);
        a.read_registration(REGISTERED_AT);
        assert!(matches!(
            a.identity.observe(&a.rules, MACHINE),
            RegistrationObservation::Eligible(_)
        ));
        if let Some(read) = read {
            assert!(a.complete_with_predecessor(&read).is_none());
        }
        assert!(a.retry().is_none());
        a.unknown(Resend::Revoked, 1);
        a.prove_publication();
        a.published(1);
    }
}

#[test]
fn restored_slot_does_not_restore_revoked_retry_even_across_reconnect_or_with_a_read_pending() {
    let other_key = approval_key(&private_key(8));
    for (name, slot) in [
        ("different key", Slot::Found(other_key.clone())),
        ("missing", Slot::Missing),
        ("half-made", Slot::HalfMade(Some(other_key.fingerprint()))),
    ] {
        for across_epoch in [false, true] {
            for during_retry in [false, true] {
                let mut a = Attempt::lost();
                let old_retry = during_retry.then(|| a.retry_read());
                if across_epoch {
                    a.reconnect(TARGET);
                    a.unknown(Resend::Held, 1);
                }
                // The slot observation must count even while the latest
                // registration read has not answered.
                let registration_read = a.start_registration_read();
                a.set_slot(slot.clone());
                a.set_slot(Slot::Found(a.key.clone()));
                a.rules.local_status_finished(
                    &registration_read,
                    Ok(registration(&a.key, REGISTERED_AT)),
                );
                a.deliver_registration();
                assert!(matches!(
                    a.identity.observe(&a.rules, MACHINE),
                    RegistrationObservation::Eligible(_)
                ));
                if across_epoch {
                    let current = a.refresh();
                    a.complete_pair(&current, &schema(true), &show_pair(11, 4, false));
                }
                if let Some(read) = old_retry {
                    assert!(a.complete_with_predecessor(&read).is_none());
                }
                assert!(
                    a.retry().is_none(),
                    "restored {name} replacement allowed a new press"
                );
                a.unknown(Resend::Revoked, 1);
                a.prove_publication();
                a.published(1);
            }
        }
    }
}

#[test]
fn identical_background_registration_read_cancels_only_the_current_press() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    let RegistrationObservation::Eligible(checked) = a.identity.observe(&a.rules, MACHINE) else {
        panic!("expected eligible registration before the read");
    };
    let version = checked.version();
    a.read_registration(REGISTERED_AT);
    let RegistrationObservation::Eligible(checked) = a.identity.observe(&a.rules, MACHINE) else {
        panic!("expected eligible registration after the read");
    };
    assert_eq!(
        version,
        checked.version(),
        "an identical background read does not bump the version"
    );
    assert!(
        a.complete_with_predecessor(&read).is_none(),
        "an intervening background read must cancel the retry press"
    );
    a.unknown(Resend::Held, 1);
    let fresh = a.retry_read();
    assert!(a.complete_with_predecessor(&fresh).is_some());
    a.unknown(Resend::Held, 2);
}

#[test]
fn blocked_slot_and_failed_registration_read_are_unavailable_not_replaced() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    a.set_slot(Slot::Blocked(KeyFailure::Backend));
    assert!(a.complete_with_predecessor(&read).is_none());
    a.unknown(Resend::Held, 1);
    assert!(a.retry().is_none());
    a.set_slot(Slot::Found(a.key.clone()));
    let read = a.retry_read();
    let failed = a.start_registration_read();
    a.rules
        .local_status_finished(&failed, Err(Failure::Malformed));
    a.deliver_registration();
    assert!(a.complete_with_predecessor(&read).is_none());
    a.unknown(Resend::Held, 1);
    assert!(a.retry().is_none());
    a.read_registration(REGISTERED_AT);
    let fresh = a.retry_read();
    assert!(a.complete_with_predecessor(&fresh).is_some());
    a.unknown(Resend::Held, 2);
}

#[test]
fn handoff_rechecks_version_even_if_fresh_evidence_is_eligible_again() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    // Exercise the handoff's own check independently of the owner's delivery
    // of Unavailable, which would already cancel this press.
    assert!(a.rules.observe_local_check(false));
    assert!(a.rules.observe_local_check(true));
    assert!(matches!(
        a.identity.observe(&a.rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));
    assert!(a.complete_with_predecessor(&read).is_none());
    a.unknown(Resend::Held, 1);
    let fresh = a.retry_read();
    assert!(a.complete_with_predecessor(&fresh).is_some());
    a.unknown(Resend::Held, 2);
}

#[test]
fn cross_epoch_retry_needs_new_pair_and_status_tickets_but_no_new_signature() {
    let mut a = Attempt::lost();
    let old_status = a.retry_read();
    a.reconnect(TARGET);
    a.read_registration(REGISTERED_AT);
    assert!(
        a.retry().is_none(),
        "old-epoch pair evidence is not current"
    );
    let fresh_pair = a.refresh();
    assert_eq!(fresh_pair.id().epoch, EPOCH + 1);
    assert!(
        a.retry().is_none(),
        "the current refresh is still outstanding"
    );
    a.complete_pair(&fresh_pair, &schema(true), &show_pair(11, 99, false));
    let fresh_status = a.retry_read();
    assert_eq!(fresh_status.id().epoch, EPOCH + 1);
    assert!(
        a.post_loss(&old_status, Some(&row(held(HELD_DIGEST))))
            .is_none()
    );
    a.unknown(Resend::Held, 1);
    let handed = a
        .complete_with_predecessor(&fresh_status)
        .expect("new-epoch handoff");
    assert_eq!(handed.id().epoch, EPOCH + 1);
    a.unknown(Resend::Held, 2);
    assert_eq!(a.transport.sends[0].1.2, a.transport.sends[1].1.2);
}

#[test]
fn a_different_machine_id_or_target_revokes_a_held_retry() {
    for (machine, computer) in [(OTHER_MACHINE, TARGET), (MACHINE, "e111ef11d2a94b7e")] {
        let mut a = Attempt::lost();
        if computer == TARGET {
            a.review.observe_registration(&a.rules, Some(machine));
        } else {
            a.reconnect(computer);
        }
        a.unknown(Resend::Revoked, 1);
        a.reconnect(TARGET);
        a.read_registration(REGISTERED_AT);
        let refresh = a.refresh();
        a.complete_pair(&refresh, &schema(true), &show_pair(11, 3, false));
        assert!(a.retry().is_none());
        a.unknown(Resend::Revoked, 1);
        a.prove_publication();
        a.published(1);
    }
}

#[test]
fn retry_offline_keeps_the_held_request_and_retry_stale_revokes_only_resend() {
    for (name, state) in [
        ("hub_unavailable", Resend::Held),
        ("daemon-plan-stale", Resend::Revoked),
    ] {
        let mut a = Attempt::lost();
        let read = a.retry_read();
        let retry = a.complete_with_predecessor(&read).unwrap();
        assert!(
            a.review
                .publish_finished(&retry, Ok(&receipt_reply(name)))
                .is_none()
        );
        a.unknown(state, 2);
        a.prove_publication();
        assert!(a.review.publish_unanswered(&retry).is_none());
        assert!(a.post_loss(&read, Some(&row(held(OTHER_DIGEST)))).is_none());
        a.published(2);
    }
}

fn receipt_reply(name: &str) -> Vec<u8> {
    encode(&json!({"result":receipt(name)["reply"]["result"]}))
}

#[test]
fn an_older_dispatch_can_prove_success_but_cannot_end_a_newer_handoff() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    let retry = a.complete_with_predecessor(&read).unwrap();
    let first = &a.transport.sends[0].0;
    assert!(
        a.review
            .publish_finished(first, Ok(&receipt_reply("hub_unavailable")))
            .is_none()
    );
    assert!(
        a.retry().is_none(),
        "a late negative answer did not finish the newer handoff"
    );
    a.unknown(Resend::Held, 2);
    let first = &a.transport.sends[0].0;
    assert!(
        a.review
            .publish_finished(first, Ok(&receipt_reply("daemon-plan-published")))
            .is_none()
    );
    assert!(
        a.review
            .publish_finished(&retry, Ok(&receipt_reply("daemon-plan-stale")))
            .is_none()
    );
    a.published(2);
}

#[test]
fn incompatible_observation_revokes_a_retry_read_but_the_read_can_still_prove_publication() {
    let mut a = Attempt::lost();
    let read = a.retry_read();
    let observe = a.review.observe(&a.rules, Some(MACHINE)).unwrap();
    a.review.observe_finished(
        &observe,
        None,
        Some(&row(held(OTHER_DIGEST))),
        &a.rules,
        Some(MACHINE),
    );
    a.unknown(Resend::Revoked, 1);
    assert!(a.post_loss(&read, Some(&row(held(HELD_DIGEST)))).is_none());
    a.published(1);
}
