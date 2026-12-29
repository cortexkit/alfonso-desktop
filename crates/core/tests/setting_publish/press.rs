use std::{cell::Cell, time::Instant};

use alfonso_core::{
    approval_registration::{
        ApprovalKey, Keys, LocalAction, LocalTarget, Rules, Slot, Ticket,
        first_allow::{CHAIN, Carried, FirstAllow},
    },
    gate::{DWELL, Gate, Operation, Press},
    panes::settings::{
        levels::Half,
        shared::{
            Cause, DispatchTicket, PairReply, PairTicket, PendingReview, Preparation,
            PublishHandoff, PublishPress, Review, ReviewDraft, ReviewState, ReviewedChange,
            SigningJob, StatusTicket,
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
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_control::config::ConfigFleetPlan;
use subc_protocol::RouteTarget;

const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const OTHER_MACHINE: &str = "fedcba9876543210fedcba9876543210";
const TARGET: &str = "c0ffee11d2a94b7e";
const OTHER_TARGET: &str = "e111ef11d2a94b7e";
const EPOCH: u64 = 10;
const OWNER: u8 = 5;
const REVISION: u64 = 7;
const REGISTERED_AT: u64 = 1_700_000_000_000;

fn private_key(byte: u8) -> SigningKey {
    SigningKey::from_bytes((&[byte; 32]).into()).unwrap()
}

fn public_key(byte: u8) -> ApprovalKey {
    let point = private_key(byte).verifying_key().to_encoded_point(false);
    ApprovalKey::from_public(ApprovalPublicKey::P256(
        point.as_bytes().try_into().unwrap(),
    ))
    .unwrap()
}

fn keys(key: ApprovalKey) -> Keys {
    Keys {
        approval: Slot::Found(key),
        deposit: Slot::Missing,
    }
}

fn status(key: &ApprovalKey) -> LocalStatus {
    LocalStatus::Registered(LocalRegistration {
        fingerprint: hex::encode(key.fingerprint()),
        registered_at_ms: REGISTERED_AT,
        computer: None,
    })
}

fn start_read(rules: &mut Rules) -> Ticket {
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("expected a local registration read");
    };
    ticket
}

fn set_target(rules: &mut Rules, computer: &str, epoch: u64) {
    rules.observe_local_target(Some(LocalTarget {
        computer: computer.into(),
        epoch,
    }));
}

struct Setup {
    rules: Rules,
    key: ApprovalKey,
    edit: Edit,
    schema: Schema,
    pair: ShowPair,
    plan: ConfigFleetPlan,
    plans: Cell<usize>,
}

impl Setup {
    fn new() -> Self {
        let key = public_key(1);
        let mut rules = Rules::new(keys(key.clone()));
        set_target(&mut rules, TARGET, EPOCH);
        assert!(rules.observe_local_check(true));
        let read = start_read(&mut rules);
        rules.local_status_finished(&read, Ok(status(&key)));

        let schema = decode_schema(&encode(&json!({
            "module_id":"spend", "schema_digest":"test", "schema":{
                "properties":{"limit":{"type":"number", "x-ck-fleet":true}}
            }
        })))
        .unwrap();
        let mut body = json!({
            "module_id":"spend", "base_generation":3, "stamped":true, "effective":{"limit":9},
            "sources": {"/limit":"fleet"}, "layers":[
                {"layer":"default", "document":{"limit":1}},
                {"layer":"fleet", "document":{"limit":9}},
                {"layer":"user", "document":{}}
            ]
        });
        let shown = decode_show(&encode(&body)).unwrap();
        body["layers"].as_array_mut().unwrap().pop();
        body["through"] = json!("fleet");
        let above = decode_show(&encode(&body)).unwrap();
        let fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/config-settings-v1/fleet-plan.json"
        ))
        .unwrap();
        Self {
            rules,
            key,
            edit: Edit {
                module_id: "spend".into(),
                path: "/limit".into(),
                layer: "fleet".into(),
                project_id: None,
                workspace_id: None,
                action: EditAction::Set(json!(12)),
            },
            schema,
            pair: ShowPair { shown, above },
            plan: ConfigFleetPlan::from_reply(&encode(&fixture["reply"])).unwrap(),
            plans: Cell::new(0),
        }
    }

    fn prepare(&self, owner: u8) -> Review<u8> {
        let (mut pending, pair) = PendingReview::begin(
            owner,
            ReviewDraft {
                revision: REVISION,
                edit: &self.edit,
                also: None,
                schema: &self.schema,
                reference: &self.pair,
            },
            &self.rules,
            Some(MACHINE),
        )
        .unwrap_or_else(|review| panic!("expected a pending review, got {:?}", review.state()));
        let base = read_status(pending.pair_finished(
            &pair,
            Some(self.pair_reply(&pair)),
            &self.rules,
            Some(MACHINE),
        ));
        let Some(Preparation::Plan(plan)) =
            pending.status_finished(&base, None, Some(&[]), &self.rules, Some(MACHINE))
        else {
            panic!("expected exactly one plan request");
        };
        self.plans.set(self.plans.get() + 1);
        let post = read_status(pending.plan_finished(
            plan.ticket,
            Ok(self.plan.clone()),
            &self.rules,
            Some(MACHINE),
        ));
        let Some(Preparation::Finished(review)) =
            pending.status_finished(&post, None, Some(&[]), &self.rules, Some(MACHINE))
        else {
            panic!("expected the post-plan status to finish preparation");
        };
        assert!(matches!(review.state(), ReviewState::Approvable));
        review
    }

    fn pair_reply<'a>(&'a self, ticket: &'a PairTicket) -> PairReply<'a> {
        PairReply {
            shown_target: ticket.target(Half::Shown),
            above_target: ticket.target(Half::Above),
            schema: &self.schema,
            pair: &self.pair,
        }
    }

    fn payload(&mut self, action: EditAction, bytes: &[u8]) {
        self.edit.action = action;
        self.plan.payload_b64url = URL_SAFE_NO_PAD.encode(bytes);
        self.plan.record["value_digest"] = json!(hex::encode(Sha256::digest(bytes)));
        self.plan.record_b64url =
            URL_SAFE_NO_PAD.encode(serde_jcs::to_vec(&self.plan.record).unwrap());
    }
}

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn read_status(next: Option<Preparation<u8>>) -> StatusTicket {
    let Some(Preparation::ReadStatus(ticket)) = next else {
        panic!("expected an unfiltered status read");
    };
    assert_eq!(ticket.filter(), None);
    ticket
}

fn gate(owner: u8) -> (Gate, Instant) {
    let mut gate = Gate::default();
    let start = Instant::now();
    gate.set_active(owner.into(), true, start);
    (gate, start + DWELL)
}

fn queue(review: &mut Review<u8>, rules: &Rules, gate: &mut Gate, now: Instant) -> SigningJob {
    let job = review
        .publish(
            PublishPress {
                owner: OWNER,
                review: review.id(),
                press: Press::Direct,
                now,
            },
            gate,
            rules,
            Some(MACHINE),
        )
        .expect("the owning window's settled press starts signing");
    assert!(matches!(review.state(), ReviewState::Signing));
    job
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

fn cannot_press_again(review: &mut Review<u8>, rules: &Rules, gate: &mut Gate, now: Instant) {
    let operation = Operation::transcribe(1);
    gate.authorize(operation.clone(), Press::Direct, now)
        .unwrap();
    assert!(
        review
            .publish(
                PublishPress {
                    owner: OWNER,
                    review: review.id(),
                    press: Press::Direct,
                    now
                },
                gate,
                rules,
                Some(MACHINE),
            )
            .is_none()
    );
    assert!(
        gate.consume(&operation, now).is_ok(),
        "a refused repeat must not touch the gate"
    );
}

struct Check<F> {
    calls: Cell<usize>,
    sign: F,
}

impl<F: Fn(&[u8]) -> Result<Vec<u8>, SignError>> Check<F> {
    fn new(sign: F) -> Self {
        Self {
            calls: Cell::new(0),
            sign,
        }
    }
}

impl<F: Fn(&[u8]) -> Result<Vec<u8>, SignError>> Signer for Check<F> {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.calls.set(self.calls.get() + 1);
        (self.sign)(input.as_bytes())
    }
}

fn low_signature(key: u8, message: &[u8]) -> Signature {
    let sig: Signature = private_key(key).sign(message);
    sig.normalize_s().unwrap_or(sig)
}

fn signature(message: &[u8]) -> Result<Vec<u8>, SignError> {
    Ok(low_signature(1, message).to_der().as_bytes().to_vec())
}

#[derive(Default)]
struct Transport(Vec<(DispatchTicket, Request)>);

impl Transport {
    fn record(&mut self, handoff: Option<PublishHandoff>) {
        if let Some(handoff) = handoff {
            self.0.push(handoff.into_parts());
        }
    }

    fn nothing_sent(&self) {
        assert_eq!(self.0.len(), 0);
    }
}

#[test]
fn publish_press_checks_the_owner_and_review_before_either_gate() {
    let setup = Setup::new();
    let other_owner = OWNER + 1;
    let mut review = setup.prepare(OWNER);
    let other = setup.prepare(other_owner);
    let (mut owner_gate, owner_at) = gate(OWNER);
    let (mut other_gate, other_at) = gate(other_owner);
    let owner_op = Operation::transcribe(1);
    let other_op = Operation::transcribe(2);
    for (owner, id) in [(other_owner, review.id()), (OWNER, other.id())] {
        for (gate, now, operation) in [
            (&mut owner_gate, owner_at, &owner_op),
            (&mut other_gate, other_at, &other_op),
        ] {
            gate.authorize(operation.clone(), Press::Direct, now)
                .unwrap();
            assert!(
                review
                    .publish(
                        PublishPress {
                            owner,
                            review: id,
                            press: Press::Direct,
                            now
                        },
                        gate,
                        &setup.rules,
                        Some(MACHINE),
                    )
                    .is_none()
            );
            assert!(
                gate.consume(operation, now).is_ok(),
                "a foreign press erased a reservation"
            );
            assert!(gate.consume(operation, now).is_err());
        }
    }
    assert!(matches!(review.state(), ReviewState::Approvable));
    assert_eq!(setup.plans.get(), 2);
}

#[test]
fn publish_press_refuses_double_click_held_key_and_look_only_gate() {
    let setup = Setup::new();
    let mut review = setup.prepare(OWNER);
    let (mut gate, now) = gate(OWNER);
    let mut try_press = |gate: &mut Gate, press| {
        assert!(
            review
                .publish(
                    PublishPress {
                        owner: OWNER,
                        review: review.id(),
                        press,
                        now
                    },
                    gate,
                    &setup.rules,
                    Some(MACHINE),
                )
                .is_none()
        );
        assert!(matches!(review.state(), ReviewState::Approvable));
    };
    try_press(&mut gate, Press::of_pointer(false, 2));
    try_press(&mut gate, Press::of_key(true));
    gate.look_only();
    try_press(&mut gate, Press::Direct);
    assert_eq!(setup.plans.get(), 1);
}

#[test]
fn first_handoff_signs_the_exact_canonical_message_and_sends_only_closed_params() {
    for payload in [
        None,
        Some((EditAction::Set(json!(12.5)), &b"{\"set\":12.5}"[..])),
        Some((EditAction::Remove, &b"{\"clear\":true}"[..])),
    ] {
        let mut setup = Setup::new();
        if let Some((action, bytes)) = payload {
            setup.payload(action, bytes);
        }
        let signer = hex::encode(setup.key.fingerprint());
        let digest = hex::encode(Sha256::digest(
            URL_SAFE_NO_PAD.decode(&setup.plan.record_b64url).unwrap(),
        ));
        let expected = format!(
            r#"{{"kind":"fleet-signature/v1","record_digest":"{digest}","signer":{{"fingerprint":"{signer}","key":"device"}}}}"#
        );
        let signature_b64url = URL_SAFE_NO_PAD.encode(signature(expected.as_bytes()).unwrap());
        let mut review = setup.prepare(OWNER);
        let (mut gate, now) = gate(OWNER);
        let job = queue(&mut review, &setup.rules, &mut gate, now);
        cannot_press_again(&mut review, &setup.rules, &mut gate, now);
        let check = Check::new(|message| {
            assert!(matches!(review.state(), ReviewState::Signing));
            assert_eq!(message, expected.as_bytes());
            signature(message)
        });
        let result = job.run(&check);
        assert_eq!(check.calls.get(), 1);
        assert!(matches!(review.state(), ReviewState::Signing));

        let mut transport = Transport::default();
        transport.nothing_sent();
        let unrelated = Operation::transcribe(2);
        gate.authorize(unrelated.clone(), Press::Direct, now)
            .unwrap();
        transport.record(review.signing_finished(result, &setup.rules, Some(MACHINE)));
        assert!(
            gate.consume(&unrelated, now).is_ok(),
            "the signing result must not spend a second press"
        );
        assert!(gate.consume(&unrelated, now).is_err());
        assert!(matches!(review.state(), ReviewState::InFlight));
        let [(ticket, (route, _, body))] = &transport.0[..] else {
            panic!("the review must hand off exactly one request");
        };
        assert_eq!(ticket.machine_id(), MACHINE);
        assert_eq!(ticket.id().review, review.id());
        assert_eq!(ticket.id().epoch, EPOCH);
        assert_eq!(ticket.id().sequence, 1);
        assert_eq!(ticket.revision(), REVISION);
        assert_eq!(
            route,
            &RouteTarget::ManagementSurface {
                module_id: "cingulate".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(body).unwrap(),
            json!({
                "method":"fleet.setting_publish",
                "params":{
                    "record_b64url":setup.plan.record_b64url,
                    "payload_b64url":setup.plan.payload_b64url,
                    "signer":signer,
                    "signature_b64url":signature_b64url
                }
            })
        );
        cannot_press_again(&mut review, &setup.rules, &mut gate, now);
        assert_eq!(setup.plans.get(), 1);
    }
}

#[test]
fn signer_errors_and_cancelling_a_queued_check_end_the_spent_press() {
    for (error, run, cause) in [
        (SignError::Cancelled, true, Cause::SignerCancelled),
        (SignError::Failed, true, Cause::SignerFailed),
        (SignError::Cancelled, false, Cause::SignerCancelled),
    ] {
        let setup = Setup::new();
        let mut review = setup.prepare(OWNER);
        let (mut gate, now) = gate(OWNER);
        let job = queue(&mut review, &setup.rules, &mut gate, now);
        let check = Check::new(|_| Err(error));
        let result = if run { job.run(&check) } else { job.cancel() };
        let mut transport = Transport::default();
        transport.record(review.signing_finished(result, &setup.rules, Some(MACHINE)));
        transport.nothing_sent();
        assert_eq!(check.calls.get(), usize::from(run));
        rejected(&review, cause);
        cannot_press_again(&mut review, &setup.rules, &mut gate, now);
        assert_eq!(setup.plans.get(), 1);
    }
}

#[test]
fn wrong_message_wrong_key_malformed_der_and_high_s_never_leave_the_review() {
    for (name, make_bytes) in [
        (
            "wrong message",
            (|_: &[u8]| low_signature(1, b"other").to_der().as_bytes().to_vec())
                as fn(&[u8]) -> Vec<u8>,
        ),
        ("wrong key", |bytes| {
            low_signature(2, bytes).to_der().as_bytes().to_vec()
        }),
        ("malformed DER", |_| vec![0x30, 0x06, 0x02]),
        ("high S", |bytes| {
            let low = low_signature(1, bytes);
            let high = Signature::from_scalars(low.r().to_bytes(), (-low.s()).to_bytes()).unwrap();
            assert_eq!(high.normalize_s(), Some(low));
            high.to_der().as_bytes().to_vec()
        }),
    ] {
        let setup = Setup::new();
        let mut review = setup.prepare(OWNER);
        let (mut gate, now) = gate(OWNER);
        let job = queue(&mut review, &setup.rules, &mut gate, now);
        let check = Check::new(|message| Ok(make_bytes(message)));
        let mut transport = Transport::default();
        transport.record(review.signing_finished(job.run(&check), &setup.rules, Some(MACHINE)));
        assert_eq!(transport.0.len(), 0, "{name} handed off a request");
        assert_eq!(check.calls.get(), 1);
        rejected(&review, Cause::BadSignature);
        cannot_press_again(&mut review, &setup.rules, &mut gate, now);
        assert_eq!(setup.plans.get(), 1);
    }
}

#[test]
fn invalidation_and_look_only_cancel_before_or_during_the_check() {
    for (looks_only, during) in [(false, false), (false, true), (true, false), (true, true)] {
        let setup = Setup::new();
        let mut review = setup.prepare(OWNER);
        let (mut gate, now) = gate(OWNER);
        let job = queue(&mut review, &setup.rules, &mut gate, now);
        let review_cell = std::cell::RefCell::new(&mut review);
        let gate_cell = std::cell::RefCell::new(&mut gate);
        let invalidate = || {
            let mut review = review_cell.borrow_mut();
            assert!(matches!(review.state(), ReviewState::Signing));
            if looks_only {
                gate_cell.borrow_mut().look_only();
                review.look_only();
            } else {
                review.edited(REVISION + 1);
                review.edited(REVISION);
            }
        };
        if !during {
            invalidate();
        }
        let check = Check::new(|message| {
            if during {
                invalidate();
            }
            signature(message)
        });
        let result = job.run(&check);
        assert_eq!(check.calls.get(), usize::from(during));
        rejected(&review, Cause::Invalidated);
        let mut transport = Transport::default();
        transport.record(review.signing_finished(result, &setup.rules, Some(MACHINE)));
        transport.nothing_sent();
        if !looks_only {
            cannot_press_again(&mut review, &setup.rules, &mut gate, now);
        }
    }
}

#[test]
fn closing_the_review_cancels_a_job_even_on_another_thread() {
    let setup = Setup::new();
    let mut review = setup.prepare(OWNER);
    let (mut gate, now) = gate(OWNER);
    let job = queue(&mut review, &setup.rules, &mut gate, now);
    drop(review);
    let result = std::thread::spawn(move || {
        let check = Check::new(signature);
        let result = job.run(&check);
        assert_eq!(check.calls.get(), 0);
        result
    })
    .join()
    .unwrap();
    let mut replacement = setup.prepare(OWNER);
    let next = queue(&mut replacement, &setup.rules, &mut gate, now);
    let mut transport = Transport::default();
    transport.record(replacement.signing_finished(result, &setup.rules, Some(MACHINE)));
    transport.nothing_sent();
    assert!(matches!(replacement.state(), ReviewState::Signing));
    let check = Check::new(signature);
    transport.record(replacement.signing_finished(next.run(&check), &setup.rules, Some(MACHINE)));
    assert_eq!(check.calls.get(), 1);
    assert_eq!(transport.0.len(), 1);
    assert!(matches!(replacement.state(), ReviewState::InFlight));
}

#[test]
fn an_identical_background_read_cancels_the_queued_job_but_not_an_idle_review() {
    let mut setup = Setup::new();
    let mut signing = setup.prepare(OWNER);
    let mut idle = setup.prepare(OWNER);
    let (mut gate, now) = gate(OWNER);
    let job = queue(&mut signing, &setup.rules, &mut gate, now);
    let read = start_read(&mut setup.rules);
    signing.observe_registration(&setup.rules, Some(MACHINE));
    idle.observe_registration(&setup.rules, Some(MACHINE));
    cannot_press_again(&mut idle, &setup.rules, &mut gate, now);
    assert!(matches!(idle.state(), ReviewState::Approvable));
    setup
        .rules
        .local_status_finished(&read, Ok(status(&setup.key)));
    signing.observe_registration(&setup.rules, Some(MACHINE));
    idle.observe_registration(&setup.rules, Some(MACHINE));

    let check = Check::new(signature);
    let mut transport = Transport::default();
    transport.record(signing.signing_finished(job.run(&check), &setup.rules, Some(MACHINE)));
    transport.nothing_sent();
    assert_eq!(check.calls.get(), 0);
    rejected(&signing, Cause::Invalidated);
    assert!(matches!(idle.state(), ReviewState::Approvable));
    assert_eq!(setup.plans.get(), 2);
}

#[test]
fn key_a_to_b_to_a_cannot_restore_an_already_signed_result() {
    let mut setup = Setup::new();
    let mut review = setup.prepare(OWNER);
    let (mut gate, now) = gate(OWNER);
    let job = queue(&mut review, &setup.rules, &mut gate, now);
    let check = Check::new(signature);
    let waiting_result = job.run(&check);
    setup.rules.observe_keys(keys(public_key(2)));
    review.observe_registration(&setup.rules, Some(MACHINE));
    rejected(&review, Cause::Ineligible);
    setup.rules.observe_keys(keys(setup.key.clone()));
    review.observe_registration(&setup.rules, Some(MACHINE));
    let mut transport = Transport::default();
    transport.record(review.signing_finished(waiting_result, &setup.rules, Some(MACHINE)));
    transport.nothing_sent();
    rejected(&review, Cause::Ineligible);
    assert_eq!(check.calls.get(), 1);
    cannot_press_again(&mut review, &setup.rules, &mut gate, now);
}

#[test]
fn a_pair_refresh_blocks_an_idle_press_and_cancels_signing_on_issue() {
    let setup = Setup::new();
    let mut review = setup.prepare(OWNER);
    let (mut gate, now) = gate(OWNER);
    let idle = review
        .request_pair_refresh(OWNER, &setup.rules, Some(MACHINE))
        .unwrap();
    cannot_press_again(&mut review, &setup.rules, &mut gate, now);
    review.pair_finished(
        &idle,
        Some(setup.pair_reply(&idle)),
        &setup.rules,
        Some(MACHINE),
    );

    let job = queue(&mut review, &setup.rules, &mut gate, now);
    let check = Check::new(signature);
    let result = job.run(&check);
    let refresh = review
        .request_pair_refresh(OWNER, &setup.rules, Some(MACHINE))
        .unwrap();
    assert_ne!(refresh.id(), idle.id());
    rejected(&review, Cause::Invalidated);
    assert!(
        review
            .request_pair_refresh(OWNER, &setup.rules, Some(MACHINE))
            .is_none()
    );
    let mut transport = Transport::default();
    transport.record(review.signing_finished(result, &setup.rules, Some(MACHINE)));
    transport.nothing_sent();
    cannot_press_again(&mut review, &setup.rules, &mut gate, now);
    review.pair_finished(
        &refresh,
        Some(setup.pair_reply(&refresh)),
        &setup.rules,
        Some(MACHINE),
    );
    rejected(&review, Cause::Invalidated);
    assert_eq!(check.calls.get(), 1);

    let mut queued = setup.prepare(OWNER);
    let job = queue(&mut queued, &setup.rules, &mut gate, now);
    let refresh = queued
        .request_pair_refresh(OWNER, &setup.rules, Some(MACHINE))
        .unwrap();
    queued.pair_finished(
        &refresh,
        Some(setup.pair_reply(&refresh)),
        &setup.rules,
        Some(MACHINE),
    );
    transport.record(queued.signing_finished(job.run(&check), &setup.rules, Some(MACHINE)));
    transport.nothing_sent();
    rejected(&queued, Cause::Invalidated);
    assert_eq!(
        check.calls.get(),
        1,
        "the cancelled queued job must not call the signer"
    );
}

#[test]
fn machine_or_target_replacement_prevents_a_handoff_or_any_further_send() {
    enum Phase {
        Ready,
        Queued,
        Dispatched,
    }
    for replace_target in [false, true] {
        for phase in [Phase::Ready, Phase::Queued, Phase::Dispatched] {
            let mut setup = Setup::new();
            let mut review = setup.prepare(OWNER);
            let (mut gate, now) = gate(OWNER);
            let mut transport = Transport::default();
            let check = Check::new(signature);
            let job = match phase {
                Phase::Ready => None,
                Phase::Queued => Some(queue(&mut review, &setup.rules, &mut gate, now)),
                Phase::Dispatched => {
                    let result = queue(&mut review, &setup.rules, &mut gate, now).run(&check);
                    transport.record(review.signing_finished(result, &setup.rules, Some(MACHINE)));
                    assert!(matches!(review.state(), ReviewState::InFlight));
                    None
                }
            };
            let current_machine = if replace_target {
                set_target(&mut setup.rules, OTHER_TARGET, EPOCH);
                MACHINE
            } else {
                OTHER_MACHINE
            };
            // In Ready, the press itself must recheck the new machine and target.
            if !matches!(phase, Phase::Ready) {
                review.observe_registration(&setup.rules, Some(current_machine));
            }
            if let Some(job) = job {
                transport.record(review.signing_finished(
                    job.run(&check),
                    &setup.rules,
                    Some(current_machine),
                ));
            }
            let unrelated = Operation::transcribe(1);
            gate.authorize(unrelated.clone(), Press::Direct, now)
                .unwrap();
            assert!(
                review
                    .publish(
                        PublishPress {
                            owner: OWNER,
                            review: review.id(),
                            press: Press::Direct,
                            now
                        },
                        &mut gate,
                        &setup.rules,
                        Some(current_machine),
                    )
                    .is_none()
            );
            assert!(gate.consume(&unrelated, now).is_ok());
            if matches!(phase, Phase::Dispatched) {
                assert!(matches!(review.state(), ReviewState::InFlight));
                assert_eq!(transport.0.len(), 1);
                assert_eq!(check.calls.get(), 1);
            } else {
                transport.nothing_sent();
                assert_eq!(check.calls.get(), 0);
                rejected(&review, Cause::Ineligible);
            }
        }
    }
}

#[test]
fn completing_a_check_rechecks_live_rules_and_the_trusted_machine() {
    enum Change {
        Machine,
        Target,
        Epoch,
        BackgroundRead,
    }
    for (change, cause) in [
        (Change::Machine, Cause::Ineligible),
        (Change::Target, Cause::Ineligible),
        (Change::Epoch, Cause::Invalidated),
        (Change::BackgroundRead, Cause::Invalidated),
    ] {
        let mut setup = Setup::new();
        let mut review = setup.prepare(OWNER);
        let (mut gate, now) = gate(OWNER);
        let job = queue(&mut review, &setup.rules, &mut gate, now);
        let check = Check::new(signature);
        let result = job.run(&check);
        // Give the completion fresh evidence directly to prove it is not just
        // trusting the registration checked at the press or the cancellation latch.
        let machine = match change {
            Change::Machine => OTHER_MACHINE,
            Change::Target => {
                set_target(&mut setup.rules, OTHER_TARGET, EPOCH);
                MACHINE
            }
            Change::Epoch => {
                set_target(&mut setup.rules, TARGET, EPOCH + 1);
                MACHINE
            }
            Change::BackgroundRead => {
                start_read(&mut setup.rules);
                MACHINE
            }
        };
        let mut transport = Transport::default();
        transport.record(review.signing_finished(result, &setup.rules, Some(machine)));
        transport.nothing_sent();
        assert_eq!(check.calls.get(), 1);
        rejected(&review, cause);
    }
}

#[test]
fn an_epoch_change_or_disconnect_cancels_signing_before_the_job_runs() {
    for disconnect in [false, true] {
        let mut setup = Setup::new();
        let mut review = setup.prepare(OWNER);
        let (mut gate, now) = gate(OWNER);
        let job = queue(&mut review, &setup.rules, &mut gate, now);
        let machine = if disconnect {
            setup.rules.observe_local_target(None);
            None
        } else {
            set_target(&mut setup.rules, TARGET, EPOCH + 1);
            Some(MACHINE)
        };
        review.observe_registration(&setup.rules, machine);
        let check = Check::new(signature);
        let mut transport = Transport::default();
        transport.record(review.signing_finished(job.run(&check), &setup.rules, machine));
        transport.nothing_sent();
        assert_eq!(check.calls.get(), 0);
        rejected(&review, Cause::Invalidated);
    }
}

#[test]
fn a_valid_signature_from_another_opening_cannot_finish_the_same_plan() {
    // Both checks sign exactly the same bytes. Only their review identities differ.
    for other in [OWNER, OWNER + 1] {
        let setup = Setup::new();
        let mut original = setup.prepare(OWNER);
        let mut second = setup.prepare(other);
        let (mut original_gate, now) = gate(OWNER);
        let (mut second_gate, later) = gate(other);
        let original_job = queue(&mut original, &setup.rules, &mut original_gate, now);
        let press = PublishPress {
            owner: other,
            review: second.id(),
            press: Press::Assistive,
            now: later,
        };
        let second_gate = if other == OWNER {
            &mut original_gate
        } else {
            &mut second_gate
        };
        let second_job = second
            .publish(press, second_gate, &setup.rules, Some(MACHINE))
            .unwrap();
        let check = Check::new(signature);
        let mut transport = Transport::default();
        let late = original_job.run(&check);
        drop(original);
        transport.record(second.signing_finished(late, &setup.rules, Some(MACHINE)));
        transport.nothing_sent();
        assert!(matches!(second.state(), ReviewState::Signing));
        transport.record(second.signing_finished(
            second_job.run(&check),
            &setup.rules,
            Some(MACHINE),
        ));
        assert_eq!(transport.0.len(), 1);
        assert_eq!(transport.0[0].0.id().review, second.id());
        assert_eq!(check.calls.get(), 2);
    }
}

#[test]
fn moving_the_owner_restarts_the_dwell_for_the_same_review() {
    let setup = Setup::new();
    let mut review = setup.prepare(OWNER);
    let (mut gate, now) = gate(OWNER);
    gate.moved(OWNER.into(), now);
    let id = review.id();
    for press in [Press::Direct, Press::Assistive] {
        let premature = PublishPress {
            owner: OWNER,
            review: id,
            press,
            now,
        };
        assert!(
            review
                .publish(premature, &mut gate, &setup.rules, Some(MACHINE))
                .is_none()
        );
    }
    let check = Check::new(signature);
    let mut transport = Transport::default();
    let job = queue(&mut review, &setup.rules, &mut gate, now + DWELL);
    transport.record(review.signing_finished(job.run(&check), &setup.rules, Some(MACHINE)));
    assert_eq!(check.calls.get(), 1);
    assert_eq!(transport.0.len(), 1);
    assert_eq!(transport.0[0].0.id().sequence, 1);
    assert_eq!(transport.0[0].0.id().review, id);
}

#[test]
fn losing_the_local_machine_id_cancels_even_if_the_same_machine_returns() {
    for already_checked in [false, true] {
        let setup = Setup::new();
        let mut review = setup.prepare(OWNER);
        let (mut gate, now) = gate(OWNER);
        let job = queue(&mut review, &setup.rules, &mut gate, now);
        let check = Check::new(signature);
        let mut transport = Transport::default();
        let lose_and_restore = |review: &mut Review<u8>| {
            review.observe_registration(&setup.rules, None);
            review.observe_registration(&setup.rules, Some(MACHINE));
        };
        if !already_checked {
            lose_and_restore(&mut review);
        }
        let result = job.run(&check);
        if already_checked {
            lose_and_restore(&mut review);
        }
        transport.record(review.signing_finished(result, &setup.rules, Some(MACHINE)));
        transport.nothing_sent();
        assert_eq!(check.calls.get(), usize::from(already_checked));
        rejected(&review, Cause::Invalidated);
        cannot_press_again(&mut review, &setup.rules, &mut gate, now);
    }
}

/// This computer with the key in its store but not registered, and the press
/// of a first Apply on `setup`'s change, whose set-up then went through.
fn set_up_first(setup: &mut Setup, opening: u64) -> (Carried<ReviewedChange>, Instant) {
    let mut rules = Rules::new(keys(setup.key.clone()));
    set_target(&mut rules, TARGET, EPOCH);
    assert!(rules.observe_local_check(true));
    let read = start_read(&mut rules);
    rules.local_status_finished(&read, Ok(LocalStatus::Absent { computer: None }));
    let change = ReviewedChange::new(
        opening,
        &ReviewDraft {
            revision: REVISION,
            edit: &setup.edit,
            also: None,
            schema: &setup.schema,
            reference: &setup.pair,
        },
    )
    .expect("a change that can be shared");
    let press = FirstAllow::new(rules.prepare_local_setup().unwrap(), change).unwrap();
    let (mut gate, now) = gate(OWNER);
    gate.authorize(press.operation(), Press::Direct, now)
        .unwrap();
    let (action, carried) = rules.start_first_allow(press, &mut gate, now).unwrap();
    let LocalAction::Register(ticket, _) = action else {
        panic!("the key is in the store, so it is registered at once");
    };
    let LocalStatus::Registered(receipt) = status(&setup.key) else {
        unreachable!("a registered status")
    };
    let Some(LocalAction::Status(read, _)) =
        rules.local_register_finished(&ticket, Ok(receipt), now)
    else {
        panic!("one read follows the registration");
    };
    rules.local_status_finished(&read, Ok(status(&setup.key)));
    setup.rules = rules;
    (carried, now)
}

const OPENING: u64 = 31;

#[test]
fn a_first_apply_goes_on_into_the_ordinary_signature_of_the_same_change() {
    let mut setup = Setup::new();
    let (carried, now) = set_up_first(&mut setup, OPENING);
    let mut review = setup.prepare(OWNER);
    let job = review
        .publish_carried(OWNER, OPENING, carried, &setup.rules, Some(MACHINE), now)
        .expect("the same change over the same values");
    assert!(matches!(review.state(), ReviewState::Signing));
    let check = Check::new(signature);
    let result = job.run(&check);
    assert_eq!(check.calls.get(), 1);
    assert!(
        review
            .signing_finished(result, &setup.rules, Some(MACHINE))
            .is_some()
    );
}

/// Another change, other values, another opening or window, or a press too
/// long ago: the review stays ready for a press of its own, and nothing is
/// signed.
#[test]
fn a_first_apply_signs_nothing_but_what_was_pressed() {
    for what in ["change", "values", "opening", "owner", "late"] {
        let mut setup = Setup::new();
        let (carried, mut now) = set_up_first(&mut setup, OPENING);
        let (mut owner, mut opening) = (OWNER, OPENING);
        match what {
            "change" => setup.payload(EditAction::Remove, b"{\"clear\":true}"),
            "values" => setup.pair.shown.base_generation += 1,
            "opening" => opening += 1,
            "owner" => owner += 1,
            _ => now += CHAIN + std::time::Duration::from_millis(1),
        }
        if what == "values" {
            setup.pair.above.base_generation += 1;
        }
        let mut review = setup.prepare(OWNER);
        assert!(
            review
                .publish_carried(owner, opening, carried, &setup.rules, Some(MACHINE), now)
                .is_none(),
            "{what}"
        );
        assert!(matches!(review.state(), ReviewState::Approvable), "{what}");
    }
}
