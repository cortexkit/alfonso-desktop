use std::{
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::*;

mod paired_reviews;
mod presence_results;
use crate::{
    approval_registration::{Action, ApprovalKey, Failure, Keys, Pairing, Slot, Ticket, Vault},
    gate::{Gate, Operation, Press},
    wire::{
        Op,
        paired_approval::{
            PairingFacts,
            presence::BadStatement,
            registration::{
                ApprovalPublicKey, ConfirmRefusal, Eligibility, PhoneKeysReply, RegisteredFacts,
                StatusObservation, StatusReply,
            },
        },
    },
};

const A: &str = "first-computer";
const B: &str = "other-computer";
const EXPIRY: u64 = 4_102_444_800_000;
const HARD_END: u64 = EXPIRY + 10_000;
const ID: &str = "00000000000000000000000000000010";

fn fixture() -> Value {
    serde_json::from_str(fixture!("callosum-presence-v1/cases.json")).unwrap()
}

fn notice() -> Value {
    fixture()["notice"].clone()
}

fn encoded(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn pairing(computer: &str, notice: &Value) -> Pairing {
    Pairing {
        computer: computer.into(),
        remote_static_key: notice["computer"].as_str().unwrap().into(),
        pairing_id: notice["pairing_id"].as_str().unwrap().into(),
        device_key: [6; 32],
    }
}

fn sign_key(which: u8) -> SigningKey {
    SigningKey::from_bytes((&[which; 32]).into()).unwrap()
}

fn keys(which: u8, deposit: u8) -> Keys {
    let public = sign_key(which).verifying_key().to_encoded_point(false);
    Keys {
        approval: Slot::Found(
            ApprovalKey::from_public(ApprovalPublicKey::P256(
                public.as_bytes().try_into().unwrap(),
            ))
            .unwrap(),
        ),
        deposit: Slot::Found([deposit; 32]),
    }
}

fn fingerprint(which: u8) -> String {
    let Slot::Found(key) = keys(which, 5).approval else {
        unreachable!()
    };
    hex::encode(key.fingerprint())
}

/// A registered status read that says nothing about permission approvals.
fn status(notice: &Value, fingerprint: String) -> StatusObservation {
    StatusObservation {
        reply: StatusReply::Registered(RegisteredFacts {
            pairing: serde_json::from_value::<PairingFacts>(notice.clone()).unwrap(),
            approval_key_fingerprint: fingerprint,
        }),
        eligibility: Eligibility::Unverified,
    }
}

fn read_status(registration: &mut Registration, computer: &str) -> Ticket {
    let Some(Action::ReadStatus(ticket, _)) = registration.read_status(computer) else {
        panic!("expected a status read")
    };
    ticket
}

fn register(registration: &mut Registration, computer: &str, notice: &Value, key: u8) {
    registration.pair(pairing(computer, notice));
    let ticket = read_status(registration, computer);
    assert!(
        registration
            .status_finished(&ticket, Ok(status(notice, fingerprint(key))))
            .is_none()
    );
    assert!(registration.presence_binding(computer).is_some());
}

fn press(operation: Operation, now: Instant) -> Gate {
    let mut gate = Gate::settled(now);
    gate.authorize(operation, Press::Direct, now).unwrap();
    gate
}

// Test-only software key. The recording holds only the bytes the signer saw.
#[derive(Clone, Default)]
struct SyntheticSigner {
    seen: Arc<Mutex<Vec<Vec<u8>>>>,
    wrong_key: bool,
}

impl Signer for SyntheticSigner {
    fn sign(&self, input: SigningInput) -> Result<Vec<u8>, SignError> {
        self.seen.lock().unwrap().push(input.as_bytes().to_vec());
        let signature: Signature =
            sign_key(if self.wrong_key { 4 } else { 3 }).sign(input.as_bytes());
        Ok(signature
            .normalize_s()
            .unwrap_or(signature)
            .to_der()
            .as_bytes()
            .into())
    }
}

impl SyntheticSigner {
    fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

struct PausedSigner {
    inner: SyntheticSigner,
    entered: mpsc::SyncSender<()>,
    release: mpsc::Receiver<()>,
}

impl Signer for PausedSigner {
    fn sign(&self, input: SigningInput) -> Result<Vec<u8>, SignError> {
        self.entered.send(()).unwrap();
        self.release.recv_timeout(Duration::from_secs(5)).unwrap();
        self.inner.sign(input)
    }
}

struct Drive {
    id: String,
    rules: Rules,
    registration: Registration,
    watch: Watch,
    now_ms: u64,
    now: Instant,
}

impl Drive {
    fn new() -> Self {
        let drive = Self::for_notice(&notice());
        assert_eq!(drive.id, ID);
        drive
    }

    fn for_notice(sample: &Value) -> Self {
        let mut rules = Rules::default();
        let watch = rules.open_watch(A);
        let mut registration = Registration::new(keys(3, 5));
        register(&mut registration, A, sample, 3);
        Self {
            id: sample["request_id"].as_str().unwrap().into(),
            rules,
            registration,
            watch,
            now_ms: EXPIRY - 500,
            now: Instant::now(),
        }
    }

    fn event(&mut self, value: &Value) -> Option<Exit> {
        self.rules
            .watch_event(
                &self.watch,
                self.registration
                    .last_known_facts(A)
                    .map(|facts| &facts.pairing),
                &encoded(value),
                self.now_ms,
            )
            .unwrap()
    }

    fn reconnect(&mut self, end: Result<(), CallError>) {
        let failed = end.is_err();
        assert_eq!(
            self.rules
                .watch_finished(&self.watch, end)
                .unwrap()
                .is_err(),
            failed
        );
        self.watch = self.rules.open_watch(A);
    }

    fn prepare(&self, decision: Decision) -> Result<PreparedAnswer, AnswerError> {
        self.rules
            .prepare(&self.registration, A, &self.id, decision, self.now_ms)
    }

    fn approve(&mut self, signer: impl Signer) -> Result<Send, AnswerError> {
        let prepared = self.prepare(Decision::Approve)?;
        let mut gate = press(prepared.operation(), self.now);
        let job = self.rules.start_approve(
            &self.registration,
            prepared,
            &mut gate,
            self.now,
            self.now_ms,
            signer,
        )?;
        self.rules
            .finish_signing(&self.registration, job.run(), self.now_ms)
    }

    fn decline(&mut self) -> Result<Send, AnswerError> {
        let prepared = self.prepare(Decision::Decline)?;
        let mut gate = press(prepared.operation(), self.now);
        self.rules.decline(
            &self.registration,
            prepared,
            &mut gate,
            self.now,
            self.now_ms,
        )
    }

    fn availability(&self) -> Option<Availability> {
        self.rules
            .rows(&self.registration, |_| self.now_ms)
            .next()
            .map(|row| row.availability)
    }

    fn setup(&self) -> Setup {
        self.rules
            .rows(&self.registration, |_| self.now_ms)
            .next()
            .unwrap()
            .setup
    }
}

#[test]
fn queue_is_unique_by_computer_and_id_and_chooses_oldest_answerable() {
    let mut d = Drive::new();
    let sample = notice();
    assert!(sample["expires_at_ms"].is_number());
    let watch = d.watch.plan();
    assert_eq!(
        watch.for_test_connection(Some(A)).unwrap(),
        (Op::CallosumPresenceWatch, &json!({"any_device":true}))
    );
    assert!(d.event(&sample).is_none());
    let mut as_text = sample.clone();
    as_text["expires_at_ms"] = json!(EXPIRY.to_string());
    assert!(d.event(&json!({"result": as_text})).is_none());
    let b = d.rules.open_watch(B);
    register(&mut d.registration, B, &sample, 3);
    assert!(
        d.rules
            .watch_event(
                &b,
                d.registration
                    .last_known_facts(B)
                    .map(|facts| &facts.pairing),
                &encoded(&sample),
                d.now_ms
            )
            .unwrap()
            .is_none()
    );
    let rows = d
        .rules
        .rows(&d.registration, |_| d.now_ms)
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter().map(|row| row.computer).collect::<Vec<_>>(),
        [A, B]
    );
    assert_eq!(rows[0].request.expires_at_ms, EXPIRY);
    assert_eq!(
        d.rules
            .current(&d.registration, |_| d.now_ms)
            .unwrap()
            .computer,
        A
    );
    d.reconnect(Ok(()));
    assert_eq!(
        d.rules
            .current(&d.registration, |_| d.now_ms)
            .unwrap()
            .computer,
        B
    );
    d.event(&sample);
    assert_eq!(
        d.rules
            .current(&d.registration, |_| d.now_ms)
            .unwrap()
            .computer,
        A
    );
}

#[test]
fn stale_watches_cannot_deliver_or_end_and_reconnect_requires_every_field() {
    for failed in [false, true] {
        let mut d = Drive::new();
        let sample = notice();
        let old = d.watch.clone();
        d.event(&sample);
        let result = if failed {
            Err(CallError::OutcomeUnknown("stream lost".into()))
        } else {
            Ok(())
        };
        d.reconnect(result);
        assert_eq!(d.availability(), Some(Availability::WatchClosed));
        assert!(d.rules.watch_finished(&old, Ok(())).is_none());
        assert!(
            d.rules
                .watch_event(&old, None, &encoded(&fixture()["end_notice"]), d.now_ms)
                .unwrap()
                .is_none()
        );
        for field in [
            "asked_by",
            "summary",
            "summary_sha256",
            "computer",
            "device_fingerprint",
            "pairing_id",
            "expires_at_ms",
        ] {
            let mut changed = sample.clone();
            changed[field] = if field == "expires_at_ms" {
                json!(EXPIRY + 1)
            } else {
                json!("changed")
            };
            assert!(d.event(&changed).is_none());
            assert_eq!(d.availability(), Some(Availability::WatchClosed), "{field}");
        }
        d.event(&sample);
        assert_eq!(d.availability(), Some(Availability::Answerable));
    }
}

#[test]
fn answered_ended_and_unseen_notices_obey_the_hard_end() {
    let mut d = Drive::new();
    let sample = notice();
    let unknown_end = json!({"request_id": ID, "ended": "new-reason"});
    assert!(d.event(&unknown_end).is_none());
    d.event(&sample);
    assert_eq!(
        d.event(&unknown_end).unwrap().reason,
        ExitReason::Watch(EndReason::Unknown("new-reason".into()))
    );
    let second = json!({"request_id": ID, "ended": "withdrawn"});
    assert!(d.event(&second).is_none());
    d.reconnect(Ok(()));
    d.event(&sample);
    assert_eq!(d.availability(), None);

    let mut d = Drive::new();
    d.event(&sample);
    let (_, receipt) = d.decline().unwrap().into_parts();
    assert_eq!(
        d.rules
            .answer_finished(&receipt, Ok(b"{}".to_vec()), d.now_ms)
            .unwrap()
            .reason,
        ExitReason::Answered
    );
    d.reconnect(Ok(()));
    d.event(&sample);
    assert_eq!(d.availability(), None);
    assert!(d.rules.expire(|_| HARD_END).is_empty());
    assert!(d.rules.queue.is_empty());

    let mut d = Drive::new();
    d.event(&sample);
    d.now_ms = EXPIRY;
    assert_eq!(d.availability(), Some(Availability::Expired));
    assert!(matches!(
        d.decline(),
        Err(AnswerError::Unavailable(Availability::Expired))
    ));
    assert!(d.rules.expire(|_| HARD_END - 1).is_empty());
    d.now_ms = HARD_END;
    assert_eq!(
        d.rules.expire(|_| d.now_ms),
        [Exit {
            computer: A.into(),
            request_id: ID.into(),
            reason: ExitReason::Expired
        }]
    );
    d.event(&sample);
    assert!(d.rules.queue.is_empty());
}

#[test]
fn wrong_hash_is_decline_only_and_all_three_registered_facts_must_match() {
    let mut d = Drive::new();
    let mut bad = notice();
    bad["summary_sha256"] = json!("sha256:wrong");
    bad["request_id"] = fixture()["unsigned_decline"]["request_id"].clone();
    d.event(&bad);
    let id = bad["request_id"].as_str().unwrap();
    assert_eq!(d.setup(), Setup::Ready);
    assert_eq!(d.availability(), Some(Availability::BadStatement));
    assert!(matches!(
        d.rules
            .prepare(&d.registration, A, id, Decision::Approve, d.now_ms),
        Err(AnswerError::Unavailable(Availability::BadStatement))
    ));
    let decline = d
        .rules
        .prepare(&d.registration, A, id, Decision::Decline, d.now_ms)
        .unwrap();
    let mut gate = press(decline.operation(), d.now);
    let (plan, _) = d
        .rules
        .decline(&d.registration, decline, &mut gate, d.now, d.now_ms)
        .unwrap()
        .into_parts();
    assert_eq!(
        plan.for_test_connection(Some(A)).unwrap(),
        (Op::CallosumPresenceAnswer, &fixture()["unsigned_decline"])
    );
    assert!(plan.for_test_connection(Some(B)).is_err());

    for field in ["computer", "device_fingerprint", "pairing_id"] {
        let mut d = Drive::new();
        let mut wrong = notice();
        wrong[field] = json!("different");
        d.event(&wrong);
        assert_eq!(d.availability(), Some(Availability::WrongFacts), "{field}");
        for decision in [Decision::Approve, Decision::Decline] {
            assert!(
                matches!(
                    d.prepare(decision),
                    Err(AnswerError::Unavailable(Availability::WrongFacts))
                ),
                "{field}"
            );
        }
    }
}

#[test]
fn cached_and_failed_status_are_never_eligible_for_either_answer() {
    let mut d = Drive::new();
    let sample = notice();
    d.event(&sample);
    let snapshot = d.registration.snapshot(A).unwrap();
    let mut reloaded = Registration::new(keys(3, 5));
    reloaded.restore(pairing(A, &sample), snapshot);

    let signer = SyntheticSigner::default();
    for failure in [None, Some(Failure::Unreachable), Some(Failure::Malformed)] {
        if let Some(failure) = failure {
            let ticket = read_status(&mut reloaded, A);
            assert!(reloaded.status_finished(&ticket, Err(failure)).is_none());
        }
        let row = d.rules.rows(&reloaded, |_| d.now_ms).next().unwrap();
        assert_eq!(
            row.setup,
            if reloaded.connected_devices(A) == Some(ConnectedDevices::Unknown) {
                Setup::Checking
            } else {
                Setup::Missing
            }
        );
        assert_eq!(row.availability, Availability::SetupRequired);
        let prep = d.prepare(Decision::Approve).unwrap();
        let mut gate = press(prep.operation(), d.now);
        assert!(matches!(
            d.rules
                .start_approve(&reloaded, prep, &mut gate, d.now, d.now_ms, signer.clone()),
            Err(AnswerError::Unavailable(Availability::SetupRequired))
        ));
        let prep = d.prepare(Decision::Decline).unwrap();
        let mut gate = press(prep.operation(), d.now);
        assert!(matches!(
            d.rules.decline(&reloaded, prep, &mut gate, d.now, d.now_ms),
            Err(AnswerError::Unavailable(Availability::SetupRequired))
        ));
    }
    assert_eq!(signer.calls(), 0);
    let ticket = read_status(&mut reloaded, A);
    assert!(
        reloaded
            .status_finished(&ticket, Ok(status(&sample, fingerprint(3))))
            .is_none()
    );
    d.registration = reloaded;
    assert_eq!(d.setup(), Setup::Ready);
    assert!(d.prepare(Decision::Approve).is_ok());
    assert!(d.decline().is_ok());
}

#[test]
fn setup_follows_connected_devices_during_confirm_and_after_the_key_is_gone() {
    let mut d = Drive::new();
    let sample = notice();
    d.event(&sample);
    assert_eq!(d.setup(), Setup::Ready);
    let mut missing = keys(3, 5);
    missing.approval = Slot::Missing;
    d.registration.observe_keys(missing);
    assert_eq!(d.setup(), Setup::Missing);
    d.registration.observe_keys(keys(3, 5));
    let prepared = d.registration.prepare_setup(A).unwrap();
    let mut gate = press(prepared.operation(), d.now);
    let Some(Action::Confirm(ticket, _)) = d
        .registration
        .start_setup(prepared, &mut gate, d.now)
        .unwrap()
    else {
        panic!("expected a confirmation after the key was gone");
    };
    assert_eq!(
        d.registration.connected_devices(A),
        Some(ConnectedDevices::Confirming)
    );
    assert_eq!(d.setup(), Setup::Checking);
    let Some(Action::ReadStatus(_, _)) = d.registration.confirm_finished(
        &ticket,
        Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
        d.now,
    ) else {
        panic!("expected a status read after an unknown confirmation");
    };
    assert_eq!(
        d.registration.connected_devices(A),
        Some(ConnectedDevices::ConfirmOutcomeUnknown)
    );
    assert_eq!(d.setup(), Setup::Checking);
    assert_eq!(d.availability(), Some(Availability::SetupRequired));
}

#[test]
fn gate_names_the_exact_sample_statement_bytes_given_to_the_synthetic_signer() {
    let mut d = Drive::new();
    d.event(&notice());
    let sample = fixture();
    let statement = sample["approve"]["statement"].as_str().unwrap();
    let digest = hex::encode(Sha256::digest(statement.as_bytes()));
    let key = fingerprint(3);
    let signer = SyntheticSigner::default();
    let _unpressed = d.prepare(Decision::Approve).unwrap();
    let prepare = d.prepare(Decision::Approve).unwrap();
    let expected = Operation {
        kind: "presence.approve",
        target: "14:first-computer32:00000000000000000000000000000010".into(),
        choice: format!("64:{digest}1:164:{key}"),
    };
    assert_eq!(prepare.operation(), expected);
    let decline = d.prepare(Decision::Decline).unwrap().operation();
    assert_eq!(decline.target, expected.target);
    assert_eq!(decline.kind, "presence.decline");
    assert_eq!(
        decline.choice,
        format!("38:0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:11:113:410244480000064:{key}")
    );
    let mut gate = press(expected.clone(), d.now);
    let job = d
        .rules
        .start_approve(
            &d.registration,
            prepare,
            &mut gate,
            d.now,
            d.now_ms,
            signer.clone(),
        )
        .unwrap();
    assert!(gate.consume(&expected, d.now).is_err());
    let (plan, _) = d
        .rules
        .finish_signing(&d.registration, job.run(), d.now_ms)
        .unwrap()
        .into_parts();
    let (op, params) = plan.for_test_connection(Some(A)).unwrap();
    assert_eq!(op, Op::CallosumPresenceAnswer);
    assert!(plan.for_test_connection(None).is_err());
    assert_eq!(signer.calls(), 1);
    let seen = signer.seen.lock().unwrap();
    assert!(
        seen[0] == statement.as_bytes(),
        "signer did not receive the authorized statement"
    );
    assert_eq!(hex::encode(Sha256::digest(&seen[0])), digest);
    assert!(
        params["statement"].as_str().unwrap().as_bytes() == seen[0],
        "plan changed the signed statement"
    );
    let signature = STANDARD
        .decode(params["signature"].as_str().unwrap())
        .unwrap();
    assert!(crate::wire::paired_approval::signature::verify_p256(
        sign_key(3)
            .verifying_key()
            .to_encoded_point(false)
            .as_bytes()
            .try_into()
            .unwrap(),
        &seen[0],
        &signature
    ));
}

#[test]
fn recorded_rsa_presence_answer_passes_the_bound_key_check() {
    let vectors: Value =
        serde_json::from_str(fixture!("callosum-desktop-approver-v2.6/cases.json")).unwrap();
    let watch = vectors["presence_watch"]["rsa_opened"].as_str().unwrap();
    let notice: Value = serde_json::from_str(watch).unwrap();
    let value = |group: &str, part: &str| -> Value {
        serde_json::from_str(vectors[group]["rsa"][part].as_str().unwrap()).unwrap()
    };
    let confirm = value("approval_key_confirm", "request");
    let spki = STANDARD
        .decode(confirm["params"]["approval_key"].as_str().unwrap())
        .unwrap();
    let approval = ApprovalKey::from_public(ApprovalPublicKey::Rsa(&spki)).unwrap();
    let mut registration = Registration::new(Keys {
        approval: Slot::Found(approval),
        deposit: Slot::Missing,
    });
    registration.pair(pairing(A, &notice));
    let ticket = read_status(&mut registration, A);
    let fingerprint = value("approval_key_confirm", "reply")["fingerprint"]
        .as_str()
        .unwrap()
        .to_owned();
    registration.status_finished(&ticket, Ok(status(&notice, fingerprint)));

    let request = value("presence_answer", "request");
    let fields = &request["params"];
    let statement = fields["statement"].as_str().unwrap();
    let signature = STANDARD
        .decode(fields["signature"].as_str().unwrap())
        .unwrap();
    struct RecordedSigner<'a>(&'a str, Vec<u8>);
    impl Signer for RecordedSigner<'_> {
        fn sign(&self, input: SigningInput) -> Result<Vec<u8>, SignError> {
            assert_eq!(input.as_bytes(), self.0.as_bytes());
            Ok(self.1.clone())
        }
    }
    let mut rules = Rules::default();
    let opened = rules.open_watch(A);
    let now = Instant::now();
    let now_ms = EXPIRY - 500;
    rules
        .watch_event(
            &opened,
            registration.last_known_facts(A).map(|facts| &facts.pairing),
            watch.as_bytes(),
            now_ms,
        )
        .unwrap();
    let id = notice["request_id"].as_str().unwrap();
    let prepared = rules
        .prepare(&registration, A, id, Decision::Approve, now_ms)
        .unwrap();
    let mut gate = press(prepared.operation(), now);
    let job = rules
        .start_approve(
            &registration,
            prepared,
            &mut gate,
            now,
            now_ms,
            RecordedSigner(statement, signature),
        )
        .unwrap();
    let (plan, _) = rules
        .finish_signing(&registration, job.run(), now_ms)
        .expect("recorded RSA presence signature must verify")
        .into_parts();
    let (op, params) = plan.for_test_connection(Some(A)).unwrap();
    assert_eq!(json!({"method": op.name(), "params": params}), request);
}

#[test]
fn a_press_for_another_expiry_pairing_generation_or_key_cannot_answer() {
    for decision in [Decision::Approve, Decision::Decline] {
        let mut original = Drive::new();
        original.event(&notice());
        let operation = original.prepare(decision).unwrap().operation();
        for change in [
            "expires_at_ms",
            "pairing_id",
            "generation",
            "approval_key",
            "request_id",
            "transport",
        ] {
            let mut d = Drive::new();
            let mut sample = notice();
            match change {
                "expires_at_ms" => sample[change] = json!(EXPIRY + 1),
                "pairing_id" => {
                    sample[change] = json!("a-new-pairing");
                    register(&mut d.registration, A, &sample, 3);
                }
                "generation" => d.reconnect(Ok(())),
                "approval_key" => {
                    d.registration.observe_keys(keys(4, 5));
                    register(&mut d.registration, A, &sample, 4);
                }
                "request_id" => sample[change] = json!("a-different-request"),
                "transport" => {
                    register(&mut d.registration, B, &sample, 3);
                    d.watch = d.rules.open_watch(B);
                }
                _ => unreachable!(),
            }
            d.event(&sample);
            let computer = if change == "transport" { B } else { A };
            let prep = d
                .rules
                .prepare(
                    &d.registration,
                    computer,
                    sample["request_id"].as_str().unwrap(),
                    decision,
                    d.now_ms,
                )
                .unwrap();
            let fresh = prep.operation();
            assert_ne!(fresh, operation, "{change}");
            let mut gate = press(operation.clone(), d.now);
            let signer = SyntheticSigner::default();
            let result = match decision {
                Decision::Approve => d
                    .rules
                    .start_approve(
                        &d.registration,
                        prep,
                        &mut gate,
                        d.now,
                        d.now_ms,
                        signer.clone(),
                    )
                    .map(|_| ()),
                Decision::Decline => d
                    .rules
                    .decline(&d.registration, prep, &mut gate, d.now, d.now_ms)
                    .map(|_| ()),
            };
            assert_eq!(
                result,
                Err(AnswerError::Gate(crate::gate::Refusal::NotAuthorized)),
                "{change}"
            );
            assert_eq!(signer.calls(), 0);
            assert_eq!(d.availability(), Some(Availability::Answerable));
        }
    }
}

#[test]
fn an_approve_prepared_and_pressed_before_reconnect_needs_a_new_press() {
    let mut d = Drive::new();
    let sample = notice();
    d.event(&sample);
    let prep = d.prepare(Decision::Approve).unwrap();
    let mut gate = press(prep.operation(), d.now);
    let signer = SyntheticSigner::default();
    d.reconnect(Ok(()));
    d.event(&sample);
    assert!(matches!(
        d.rules.start_approve(
            &d.registration,
            prep,
            &mut gate,
            d.now,
            d.now_ms,
            signer.clone()
        ),
        Err(AnswerError::Gate(_))
    ));
    assert_eq!(signer.calls(), 0);
    assert!(d.approve(signer.clone()).is_ok());
    assert_eq!(signer.calls(), 1);
}

fn begin_vault(d: &mut Drive) -> Ticket {
    let prepared = d.registration.prepare_setup(A).unwrap();
    let mut gate = press(prepared.operation(), d.now);
    let action = d
        .registration
        .start_setup(prepared, &mut gate, d.now)
        .unwrap();
    let Some(Action::RegisterWithVault(ticket, _)) = action else {
        panic!("expected one vault write without confirmation")
    };
    ticket
}

#[test]
fn paused_signer_rechecks_expiry_end_watch_pairing_and_registered_key_but_not_vault() {
    for change in [
        "expiry",
        "end",
        "reconnect",
        "pairing",
        "other-key",
        "stored",
        "deposit",
    ] {
        let mut d = Drive::new();
        let sample = notice();
        d.event(&sample);
        let vault = matches!(change, "stored" | "deposit").then(|| begin_vault(&mut d));
        if change == "deposit" {
            d.registration
                .vault_finished(vault.as_ref().unwrap(), Ok(PhoneKeysReply::Stored));
        }
        let ahead_of_approve = d.prepare(Decision::Approve).unwrap();
        let ahead_of_decline = d.prepare(Decision::Decline).unwrap();
        let prepared = d.prepare(Decision::Approve).unwrap();
        let mut gate = press(prepared.operation(), d.now);
        let (entered, waiting) = mpsc::sync_channel(0);
        let (release, released) = mpsc::sync_channel(0);
        let signer = SyntheticSigner::default();
        let job = d
            .rules
            .start_approve(
                &d.registration,
                prepared,
                &mut gate,
                d.now,
                d.now_ms,
                PausedSigner {
                    inner: signer.clone(),
                    entered,
                    release: released,
                },
            )
            .unwrap();
        let completion = thread::spawn(move || job.run());
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();

        assert_eq!(d.availability(), Some(Availability::Reserved));
        let mut gate = press(ahead_of_approve.operation(), d.now);
        assert!(matches!(
            d.rules.start_approve(
                &d.registration,
                ahead_of_approve,
                &mut gate,
                d.now,
                d.now_ms,
                signer.clone()
            ),
            Err(AnswerError::Unavailable(Availability::Reserved))
        ));
        let mut gate = press(ahead_of_decline.operation(), d.now);
        assert!(matches!(
            d.rules.decline(
                &d.registration,
                ahead_of_decline,
                &mut gate,
                d.now,
                d.now_ms
            ),
            Err(AnswerError::Unavailable(Availability::Reserved))
        ));
        match change {
            "expiry" => d.now_ms = EXPIRY,
            "end" => assert_eq!(
                d.event(&json!({"request_id": ID, "ended": "withdrawn"}))
                    .unwrap()
                    .reason,
                ExitReason::Watch(EndReason::Withdrawn)
            ),
            "reconnect" => {
                d.reconnect(Ok(()));
                d.event(&sample);
                assert_eq!(d.availability(), Some(Availability::Reserved));
            }
            "pairing" => {
                let mut new = sample.clone();
                new["pairing_id"] = json!("re-paired");
                register(&mut d.registration, A, &new, 3);
            }
            "other-key" => {
                let ticket = read_status(&mut d.registration, A);
                let other = fingerprint(4);
                d.registration
                    .status_finished(&ticket, Ok(status(&sample, other.clone())));
                assert_eq!(
                    d.registration.connected_devices(A),
                    Some(ConnectedDevices::RegisteredElsewhere(other))
                );
            }
            "stored" => {
                d.registration
                    .vault_finished(vault.as_ref().unwrap(), Ok(PhoneKeysReply::Stored));
                assert_eq!(d.registration.vault(A), Some(&Vault::Ready));
            }
            "deposit" => {
                assert_eq!(d.registration.vault(A), Some(&Vault::Ready));
                d.registration.observe_keys(keys(3, 6));
                assert_eq!(d.registration.vault(A), Some(&Vault::None));
            }
            _ => unreachable!(),
        }
        release.send(()).unwrap();
        let outcome = d
            .rules
            .finish_signing(&d.registration, completion.join().unwrap(), d.now_ms);
        assert_eq!(signer.calls(), 1, "{change}");
        if matches!(change, "stored" | "deposit") {
            let (plan, _) = outcome.unwrap().into_parts();
            assert_eq!(
                plan.for_test_connection(Some(A)).unwrap().0,
                Op::CallosumPresenceAnswer
            );
        } else {
            assert!(matches!(outcome, Err(AnswerError::Stale)), "{change}");
            assert!(
                d.rules.current(&d.registration, |_| d.now_ms).is_none(),
                "{change}"
            );
        }
        if change == "reconnect" {
            assert_eq!(d.availability(), Some(Availability::WatchClosed));
            d.event(&sample);
            assert_eq!(d.availability(), Some(Availability::Answerable));
        }
    }
}

#[test]
fn a_cancelled_or_non_verifying_signer_sends_nothing_and_releases_the_request() {
    let mut d = Drive::new();
    let sample = notice();
    d.event(&sample);
    let signer = SyntheticSigner {
        wrong_key: true,
        ..Default::default()
    };
    assert!(matches!(
        d.approve(signer.clone()),
        Err(AnswerError::SignatureDoesNotVerify)
    ));
    assert_eq!(d.availability(), Some(Availability::Answerable));
    let prep = d.prepare(Decision::Approve).unwrap();
    let mut gate = press(prep.operation(), d.now);
    let job = d
        .rules
        .start_approve(
            &d.registration,
            prep,
            &mut gate,
            d.now,
            d.now_ms,
            signer.clone(),
        )
        .unwrap();
    assert!(matches!(
        d.rules
            .finish_signing(&d.registration, job.cancel(), d.now_ms),
        Err(AnswerError::Sign(SignError::Cancelled))
    ));
    assert_eq!(signer.calls(), 1);
    d.reconnect(Ok(()));
    assert_eq!(d.availability(), Some(Availability::WatchClosed));
    d.event(&sample);
    assert_eq!(d.availability(), Some(Availability::Answerable));
    assert!(d.decline().is_ok());
}

#[test]
fn answer_pending_and_unknown_outcomes_never_emit_a_second_answer() {
    let sample = notice();
    for reply in [
        Err(CallError::OutcomeUnknown("link lost".into())),
        Ok(b"not a reply".to_vec()),
        Ok(br#"{"error":{"code":"fed_outcome_unknown"}}"#.to_vec()),
    ] {
        let mut d = Drive::new();
        d.event(&sample);
        let second = d.prepare(Decision::Approve).unwrap();
        let mut fresh_press = press(second.operation(), d.now);
        let signer = SyntheticSigner::default();
        let (_, receipt) = d.approve(signer.clone()).unwrap().into_parts();
        assert_eq!(d.availability(), Some(Availability::Reserved));
        assert!(matches!(
            d.decline(),
            Err(AnswerError::Unavailable(Availability::Reserved))
        ));
        assert!(d.rules.answer_finished(&receipt, reply, d.now_ms).is_none());
        assert!(
            d.rules
                .answer_finished(&receipt, Ok(b"{}".to_vec()), d.now_ms)
                .is_none()
        );
        assert_eq!(d.availability(), Some(Availability::OutcomeUnknown));
        d.reconnect(Ok(()));
        for notice in fixture()["reopened_watch"]["notices"].as_array().unwrap() {
            d.event(notice);
        }
        assert_eq!(d.availability(), Some(Availability::OutcomeUnknown));
        assert!(matches!(
            d.rules.start_approve(
                &d.registration,
                second,
                &mut fresh_press,
                d.now,
                d.now_ms,
                signer.clone()
            ),
            Err(AnswerError::Unavailable(Availability::OutcomeUnknown))
        ));
        assert!(matches!(
            d.decline(),
            Err(AnswerError::Unavailable(Availability::OutcomeUnknown))
        ));
        assert_eq!(signer.calls(), 1);
        assert_eq!(
            d.event(&fixture()["end_notice"]).unwrap().reason,
            ExitReason::Answered
        );
        assert_eq!(d.availability(), None);
    }
}

/// Connected Devices tells the device whose answer it took "answered", and
/// that notice can overtake the answer's own reply.
#[test]
fn an_end_notice_ahead_of_the_reply_is_this_devices_own_answer() {
    for approve in [true, false] {
        let mut d = Drive::new();
        d.event(&notice());
        let send = if approve {
            d.approve(SyntheticSigner::default()).unwrap()
        } else {
            d.decline().unwrap()
        };
        let (_, receipt) = send.into_parts();
        assert_eq!(
            d.event(&fixture()["end_notice"]).unwrap().reason,
            ExitReason::Answered
        );
        assert_eq!(d.availability(), None);
        // The reply that follows has nothing left to change.
        assert!(
            d.rules
                .answer_finished(&receipt, Ok(b"{}".to_vec()), d.now_ms)
                .is_none()
        );
    }
}

/// Without an answer from this device on its way, "answered" is not its own.
#[test]
fn an_end_notice_without_an_answer_of_this_device_says_so() {
    let mut d = Drive::new();
    d.event(&notice());
    assert_eq!(
        d.event(&fixture()["end_notice"]).unwrap().reason,
        ExitReason::Watch(EndReason::Answered)
    );
}

#[test]
fn a_refused_answer_keeps_the_recorded_request_open_for_a_separate_decline() {
    let cases: Value =
        serde_json::from_str(fixture!("callosum-presence-any-v1/cases.json")).unwrap();
    let sample = &cases["bad_statement_then_decline"];
    let first = &sample["phone_notices"][0];
    let other = &sample["desktop_notices"][0];
    let mut device = Drive::for_notice(first);
    let mut desktop = Drive::for_notice(other);
    assert_eq!(device.id, desktop.id);
    device.event(first);
    desktop.event(other);
    let signer = SyntheticSigner::default();
    let (_, receipt) = device.approve(signer.clone()).unwrap().into_parts();
    assert!(
        device
            .rules
            .answer_finished(
                &receipt,
                Ok(encoded(&sample["bad_answer"]["error"])),
                device.now_ms
            )
            .is_none()
    );
    let open = device
        .rules
        .current(&device.registration, |_| device.now_ms)
        .unwrap();
    assert_eq!(
        open.refusal,
        Some(&AnswerRefusal::BadStatement(BadStatement::Signature))
    );
    assert_eq!(desktop.availability(), Some(Availability::Answerable));
    let (plan, receipt) = device.decline().unwrap().into_parts();
    assert_eq!(
        plan.for_test_connection(Some(A)).unwrap(),
        (
            Op::CallosumPresenceAnswer,
            &sample["decline"]["request"]["params"]
        )
    );
    assert_eq!(signer.calls(), 1);
    assert_eq!(
        device
            .rules
            .answer_finished(
                &receipt,
                Ok(encoded(&sample["decline"]["reply"])),
                device.now_ms
            )
            .unwrap()
            .reason,
        ExitReason::Answered
    );
    assert!(device.event(&sample["phone_notices"][1]).is_none());
    assert_eq!(
        desktop.event(&sample["desktop_notices"][1]).unwrap().reason,
        ExitReason::Watch(EndReason::Withdrawn)
    );
    assert_eq!(
        (device.availability(), desktop.availability()),
        (None, None)
    );
}

#[test]
fn a_broadcast_already_answered_is_final_but_a_refused_statement_allows_decline() {
    for (code, ended) in [
        ("fed_presence_already_answered", true),
        ("fed_presence_bad_statement", false),
        ("fed_busy", false),
        ("fed_not_ready", false),
    ] {
        let mut d = Drive::new();
        let mut group = notice();
        group["any_device"] = json!(true);
        group["computer_name"] = json!("Hosted Computer");
        d.event(&group);
        let signer = SyntheticSigner::default();
        let (_, receipt) = d.approve(signer.clone()).unwrap().into_parts();
        assert_eq!(signer.calls(), 1);
        let error = json!({"code":code,"detail":{"reason":"value"}});
        let result = d
            .rules
            .answer_finished(&receipt, Ok(encoded(&error)), d.now_ms);
        assert_eq!(result.is_some(), ended, "{code}");
        if ended {
            d.event(&group);
            assert_eq!(d.availability(), None);
            assert!(d.decline().is_err());
        } else {
            assert_eq!(d.availability(), Some(Availability::Answerable));
            assert!(d.decline().is_ok());
        }
        assert_eq!(signer.calls(), 1);
    }
}

#[test]
fn answer_refusals_end_or_keep_open_as_typed_reasons() {
    let sample = fixture();
    for (name, reason) in [
        ("expired", ExitReason::Expired),
        ("unknown", ExitReason::UnknownRequest),
    ] {
        let mut d = Drive::new();
        d.event(&sample["notice"]);
        let (_, receipt) = d.decline().unwrap().into_parts();
        let exit = d
            .rules
            .answer_finished(
                &receipt,
                Ok(encoded(&sample["answer_refusals"][name])),
                d.now_ms,
            )
            .unwrap();
        assert_eq!(exit.reason, reason);
        assert_eq!(d.availability(), None);
    }
    for (name, reason) in [
        ("canonical", BadStatement::Canonical),
        ("members", BadStatement::Members),
        ("signature", BadStatement::Signature),
        ("value", BadStatement::Value),
        ("future", BadStatement::Unknown("future".into())),
    ] {
        let mut d = Drive::new();
        d.event(&sample["notice"]);
        let (_, receipt) = d.decline().unwrap().into_parts();
        let error = if name == "future" {
            json!({"error":{"code":"fed_presence_bad_statement", "detail":{"reason":"future"}}})
        } else {
            sample["answer_refusals"][name].clone()
        };
        assert!(
            d.rules
                .answer_finished(&receipt, Ok(encoded(&error)), d.now_ms)
                .is_none()
        );
        let row = d.rules.current(&d.registration, |_| d.now_ms).unwrap();
        assert_eq!(row.refusal, Some(&AnswerRefusal::BadStatement(reason)));
        let (_, new_receipt) = d.decline().unwrap().into_parts();
        assert!(
            d.rules
                .answer_finished(&receipt, Ok(b"{}".to_vec()), d.now_ms)
                .is_none()
        );
        assert_eq!(d.availability(), Some(Availability::Reserved));
        assert!(
            d.rules
                .answer_finished(
                    &new_receipt,
                    Ok(br#"{"code":"new_code"}"#.to_vec()),
                    d.now_ms
                )
                .is_none()
        );
        let row = d.rules.current(&d.registration, |_| d.now_ms).unwrap();
        assert_eq!(
            row.refusal,
            Some(&AnswerRefusal::Unknown("new_code".into()))
        );
    }
}
