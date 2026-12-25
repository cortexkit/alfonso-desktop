use std::cell::RefCell;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use serde_json::json;
use sha2::{Digest as _, Sha256};

use super::*;
use crate::{
    approval_registration::{Action, ApprovalKey, Failure, Keys, Pairing, Slot, Ticket},
    gate::Press,
    wire::{
        paired_approval::{
            ReplyError,
            registration::{
                ApprovalPublicKey, ConfirmReply, Eligibility, PhoneKeysRefusal, PhoneKeysReply,
                RegisteredFacts, StatusObservation, StatusReply, decode_confirm,
            },
        },
        vault_approval::Duration,
    },
};

const COMPUTER: &str = "22222222222222222222222222222222";
const OTHER: &str = "33333333333333333333333333333333";
const PAIRING: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1";
const NEW_PAIRING: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:2";
const DEVICE: &str = "99428f8b20c25e950740451df43b4ace";
const NOW_MS: i64 = 4_000_000_000_000;
const EXPIRES: i64 = NOW_MS + 3_600_000;

macro_rules! paired_pin {
    ($name:literal, $suffix:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/cingulate-desktop-paired-vault-cards-v1/",
            $name,
            "-",
            $suffix,
            ".json"
        ))
    };
}

fn read(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn encoded(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn record(raw: &str) -> Value {
    let rows = read(raw)["result"]["records"].clone();
    let [card] = rows.as_array().unwrap().as_slice() else {
        panic!("expected one pinned card")
    };
    card.clone()
}

fn listed(raw: &str) -> consent::Card {
    let (cards, next, unreadable) = consent::page(raw.as_bytes()).unwrap();
    assert!(next.is_none() && unreadable.is_empty());
    let [card] = <[consent::Card; 1]>::try_from(cards).ok().unwrap();
    card
}

fn access_card() -> consent::Card {
    listed(paired_pin!("vault-access", "list-pending-reply"))
}

fn located(card: &consent::Card) -> CardOnComputer<'_> {
    CardOnComputer {
        computer: COMPUTER,
        card,
        clock: Default::default(),
    }
}

fn registered_reply() -> Value {
    read(fixture!("callosum-desktop-approver-v1.1/cases.json"))["local_replies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["state"] == "registered")
        .unwrap()
        .clone()
}

fn confirm(reply: &Value) -> ConfirmReply {
    decode_confirm(&encoded(reply)).unwrap()
}

fn facts(reply: &Value) -> RegisteredFacts {
    let ConfirmReply::Registered(facts) = confirm(reply) else {
        panic!("expected registered facts")
    };
    facts
}

fn test_key(byte: u8) -> SigningKey {
    SigningKey::from_bytes((&[byte; 32]).into()).unwrap()
}

fn keys(approval: u8, deposit: u8) -> Keys {
    let public = test_key(approval).verifying_key().to_encoded_point(false);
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

fn pairing(computer: &str, reply: &Value) -> Pairing {
    Pairing {
        computer: computer.into(),
        remote_static_key: reply["computer"].as_str().unwrap().into(),
        pairing_id: reply["pairing_id"].as_str().unwrap().into(),
        device_key: [6; 32],
    }
}

fn authorize(operation: Operation, now: Instant) -> Gate {
    let mut gate = Gate::settled(now);
    gate.authorize(operation, Press::Direct, now).unwrap();
    gate
}

fn register(registration: &mut Registration, computer: &str, reply: &Value) -> Ticket {
    registration.pair(pairing(computer, reply));
    let now = Instant::now();
    let setup = registration.prepare_setup(computer).unwrap();
    let mut gate = authorize(setup.operation(), now);
    let Some(Action::Confirm(ticket, _)) = registration.start_setup(setup, &mut gate, now).unwrap()
    else {
        panic!("expected confirmation")
    };
    let Some(Action::RegisterWithVault(ticket, _)) =
        registration.confirm_finished(&ticket, Ok(confirm(reply)), now)
    else {
        panic!("expected vault setup after the decoded confirmation")
    };
    ticket
}

fn ready_for(reply: &Value) -> Registration {
    let mut registration = Registration::new(keys(5, 9));
    let ticket = register(&mut registration, COMPUTER, reply);
    stored(&mut registration, &ticket);
    registration
}

/// The vault stores the keys, and the read for permissions that set-up
/// makes next finds them registered.
fn stored(registration: &mut Registration, ticket: &Ticket) {
    let Some(Action::ReadStatus(read, _)) =
        registration.vault_finished(ticket, Ok(PhoneKeysReply::Stored))
    else {
        panic!("set-up reads status after the vault")
    };
    let facts = registration
        .presence_binding(ticket.computer())
        .unwrap()
        .facts;
    let reply = StatusObservation {
        reply: StatusReply::Registered(facts),
        eligibility: Eligibility::Unverified,
    };
    assert!(registration.status_finished(&read, Ok(reply)).is_none());
}

// Synthetic signatures use only the Callosum fixture's test key. Nothing
// here calls a system key store or signs with a person's key.
#[derive(Default)]
struct FakeSigner {
    seen: RefCell<Vec<Vec<u8>>>,
    wrong_key: bool,
}

impl Signer for FakeSigner {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.seen.borrow_mut().push(input.as_bytes().to_vec());
        let signature: Signature =
            test_key(if self.wrong_key { 4 } else { 5 }).sign(input.as_bytes());
        Ok(signature
            .normalize_s()
            .unwrap_or(signature)
            .to_der()
            .as_bytes()
            .into())
    }
}

fn begin(
    rules: &mut Rules,
    registration: &Registration,
    card: &consent::Card,
    prepared: PreparedAllow,
) -> Result<SigningJob, AllowError> {
    let now = Instant::now();
    let operation = prepared.operation();
    let mut gate = authorize(operation.clone(), now);
    let job = rules.start_allow(
        located(card),
        registration,
        prepared,
        &mut gate,
        now,
        NOW_MS,
    );
    assert_eq!(gate.consume(&operation, now), Err(Refusal::NotAuthorized));
    job
}

fn issue(
    rules: &mut Rules,
    registration: &Registration,
    card: &consent::Card,
) -> (FakeSigner, VaultRequest) {
    let signer = FakeSigner::default();
    let prepared = rules
        .prepare(located(card), registration, ALLOW, NOW_MS)
        .unwrap();
    let signed = begin(rules, registration, card, prepared)
        .unwrap()
        .run(&signer);
    let request = rules
        .finish_signing(signed, Some(located(card)), registration, NOW_MS)
        .unwrap();
    (signer, request)
}

#[test]
fn recorded_rsa_vault_answer_passes_the_bound_key_check() {
    let vectors = read(fixture!("claustrum-vault-app-approval-v2/cases.json"));
    let row = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "rsa_app_access_approval")
        .unwrap();
    let params = &row["params"];
    let output = json!({"method": row["method"], "params": params});
    let spki = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/claustrum-vault-app-approval-v2/public.spki"
    ));
    let approval = ApprovalKey::from_public(ApprovalPublicKey::Rsa(spki)).unwrap();
    let device = &vectors["callosum_paired_devices_read_fixtures"]["matching"]["devices"][0];
    let mut reply = registered_reply();
    reply["fingerprint"] = device["approval_key_fingerprint"].clone();
    reply["device_fingerprint"] = device["fingerprint"].clone();
    reply["pairing_id"] = device["pairing_id"].clone();
    let mut registration = Registration::new(Keys {
        approval: Slot::Found(approval),
        deposit: Slot::Found([0x42; 32]),
    });
    registration.pair(pairing(COMPUTER, &reply));
    let ticket = register(&mut registration, COMPUTER, &reply);
    registration.vault_finished(&ticket, Ok(PhoneKeysReply::Stored));

    // Put the recorded vault statement in a pending Cingulate card.
    let mut pending = read(paired_pin!("vault-access", "list-pending-reply"));
    pending["result"]["records"][0]["vaultAccess"]["statement_b64url"] =
        vectors["statement_b64url"]["access"].clone();
    let card = listed(&pending.to_string());
    let mut rules = Rules::default();
    let prepared = rules
        .prepare(located(&card), &registration, ALLOW, NOW_MS)
        .unwrap();
    struct RecordedSigner<'a>(&'a Value);
    impl Signer for RecordedSigner<'_> {
        fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
            assert_eq!(
                URL_SAFE_NO_PAD.encode(input.as_bytes()),
                self.0["envelope_b64url"]
            );
            Ok(URL_SAFE_NO_PAD
                .decode(self.0["signature_b64url"].as_str().unwrap())
                .unwrap())
        }
    }
    let signed = begin(&mut rules, &registration, &card, prepared)
        .unwrap()
        .run(&RecordedSigner(params));
    let (_, request, _) = rules
        .finish_signing(signed, Some(located(&card)), &registration, NOW_MS)
        .expect("recorded RSA vault signature must verify")
        .into_parts();
    assert_eq!(request, output);
}

#[test]
fn vault_card_approval_binds_press_signature_request_and_choice_to_the_paired_access_card() {
    let confirmation = registered_reply();
    let binding_facts = facts(&confirmation);
    let registration = ready_for(&confirmation);
    let binding = registration.vault_binding(COMPUTER).unwrap();
    assert_eq!(binding.presence.facts, binding_facts);
    assert_eq!(binding.presence.facts.pairing.device_fingerprint, DEVICE);
    assert_ne!(DEVICE, COMPUTER);
    assert_ne!(DEVICE, binding_facts.approval_key_fingerprint);
    let raw = paired_pin!("vault-access", "list-pending-reply");
    let card = listed(raw);
    let statement_encoding = record(raw)["vaultAccess"]["statement_b64url"]
        .as_str()
        .unwrap()
        .to_owned();
    let statement = URL_SAFE_NO_PAD.decode(statement_encoding).unwrap();
    let fields = serde_json::from_slice::<Value>(&statement).unwrap();
    assert!(fields.get("computer").is_none());
    let expected_envelope = encoded(&json!({
        "decision": "allow", "device_fingerprint": DEVICE, "issued_at_ms": NOW_MS,
        "request_id": fields["request_id"], "statement_sha256": hex::encode(Sha256::digest(&statement)),
        "v": "ck-vault-access-envelope/v1"
    }));
    let mut rules = Rules::default();
    let unpressed = rules
        .prepare(located(&card), &registration, ALLOW, NOW_MS)
        .unwrap();
    let pressed = rules
        .prepare(located(&card), &registration, ALLOW, NOW_MS)
        .unwrap();
    assert!(rules.round_state(COMPUTER, PAIRING, &card.id, 0).is_none());
    let operation = pressed.operation();
    assert_eq!(operation, unpressed.operation());
    assert_eq!(operation.target, format!("32:{COMPUTER}4:el_1"));
    assert_eq!(
        operation.choice,
        format!(
            "64:{}1:05:allow{}:{PAIRING}64:{}64:8c0cc17a04942cc4f8e0fe0b302606d3108860c126428ba2ceeb5f9ed41c2b05",
            hex::encode(Sha256::digest(&expected_envelope)),
            PAIRING.len(),
            binding_facts.approval_key_fingerprint,
        )
    );
    let signer = FakeSigner::default();
    let job = begin(&mut rules, &registration, &card, pressed).unwrap();
    let signed = job.run(&signer);
    let seen = signer.seen.borrow();
    assert!(seen.as_slice() == [expected_envelope.clone()]);
    let outgoing = rules
        .finish_signing(signed, Some(located(&card)), &registration, NOW_MS)
        .unwrap();
    let (computer, mut request, receipt) = outgoing.into_parts();
    assert_eq!(computer, COMPUTER);
    let envelope = URL_SAFE_NO_PAD
        .decode(request["params"]["envelope_b64url"].as_str().unwrap())
        .unwrap();
    let signature = URL_SAFE_NO_PAD
        .decode(request["params"]["signature_b64url"].as_str().unwrap())
        .unwrap();
    assert!(envelope == expected_envelope);
    assert!(binding.presence.approval_key.verify(&envelope, &signature));
    let vault = read(fixture!("claustrum-vault-app-approval-v1/cases.json"));
    let sample = vault["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "app_access_approval")
        .unwrap();
    // The recorded vault request has a different statement and key. Normalize
    // those two already-verified fields to compare the entire wire shape.
    request["params"]["envelope_b64url"] = sample["params"]["envelope_b64url"].clone();
    request["params"]["signature_b64url"] = sample["params"]["signature_b64url"].clone();
    assert!(request == json!({"method": sample["method"], "params": sample["params"]}));
    assert_eq!(
        rules.round_state(COMPUTER, PAIRING, &card.id, 0),
        Some(RoundState::Issued(None))
    );

    let choice = rules
        .finish_vault(
            receipt,
            VaultOutcome::Succeeded,
            Some(located(&card)),
            &registration,
            NOW_MS,
        )
        .unwrap();
    let (computer, round, body) = choice.into_parts();
    assert_eq!((computer.as_str(), round), (COMPUTER, 0));
    assert!(
        body == paired_pin!("vault-access", "answer-confirmed-request")
            .trim_end()
            .as_bytes()
    );
    assert_eq!(
        begin(&mut rules, &registration, &card, unpressed).err(),
        Some(AllowError::RoundUnavailable)
    );
    assert_eq!(seen.len(), 1);
}

#[test]
fn a_fleet_wide_card_cannot_take_a_single_computers_vault_access_path() {
    let registration = ready_for(&registered_reply());
    let rules = Rules::default();
    let mut raw = record(paired_pin!("vault-access", "list-pending-reply"));
    let here = consent::card(&raw).unwrap();
    assert!(
        rules
            .prepare(located(&here), &registration, ALLOW, NOW_MS)
            .is_ok()
    );
    raw["appliesTo"] = json!("every_computer");
    let all = consent::card(&raw).unwrap();
    assert_eq!(
        rules
            .prepare(located(&all), &registration, ALLOW, NOW_MS)
            .err(),
        Some(AllowError::Unsupported)
    );
}

/// The request ends on the clock of the computer that filed it, here ten
/// minutes ahead of this one's.
#[test]
fn an_access_allow_ends_by_the_clock_of_the_computer_that_filed_the_card() {
    use crate::wire::consent::{Approvals, served_time::Reading};
    const MINUTE: i64 = 60_000;
    let card = access_card();
    let end = card.expires_at.unwrap();
    let registration = ready_for(&registered_reply());
    let mut approvals = Approvals::default();
    let told = json!({"servedAtMs": NOW_MS + 10 * MINUTE});
    let read = Reading::of_card(&serde_json::to_vec(&told).unwrap(), Instant::now());
    approvals.learn_clock(Some(COMPUTER), read, NOW_MS);
    let current = CardOnComputer {
        clock: approvals.clock_on(Some(COMPUTER)),
        ..located(&card)
    };
    let prepare = |ours: i64| {
        Rules::default()
            .prepare(current, &registration, ALLOW, ours)
            .map(|_| ())
    };
    assert_eq!(prepare(end - 11 * MINUTE), Ok(()));
    assert_eq!(prepare(end - 9 * MINUTE), Err(AllowError::NotPending));
}

#[test]
fn vault_card_approval_rejects_another_digest_round_option_or_target_before_signing() {
    let card = access_card();
    let mut registration = ready_for(&registered_reply());
    let mut other = registered_reply();
    other["computer"] = json!("synthetic second computer static key");
    let ticket = register(&mut registration, OTHER, &other);
    registration.vault_finished(&ticket, Ok(PhoneKeysReply::Stored));
    let current = located(&card);
    let mut rules = Rules::default();
    let now = Instant::now();
    let operation = rules
        .prepare(current, &registration, ALLOW, NOW_MS)
        .unwrap()
        .operation();
    let mut next_round = card.clone();
    next_round.round = 1;
    let mut different_id = card.clone();
    different_id.id = "another card".into();
    for (selected, issued) in [
        (current, NOW_MS + 1),
        (located(&next_round), NOW_MS),
        (located(&different_id), NOW_MS),
        (
            CardOnComputer {
                computer: OTHER,
                card: &card,
                clock: Default::default(),
            },
            NOW_MS,
        ),
    ] {
        let other = rules
            .prepare(selected, &registration, ALLOW, issued)
            .unwrap();
        let mut gate = authorize(operation.clone(), now);
        assert_eq!(
            rules
                .start_allow(selected, &registration, other, &mut gate, now, NOW_MS + 1)
                .err(),
            Some(AllowError::Gate(Refusal::NotAuthorized))
        );
    }
    assert_eq!(
        rules
            .prepare(current, &registration, "decline", NOW_MS)
            .err(),
        Some(AllowError::Unsupported)
    );
    assert_eq!(components(["é", "a:b"]), "2:é3:a:b");
    assert_ne!(components(["alpha", "beta"]), components(["alphab", "eta"]));
    assert_ne!(components(["1:a", "b"]), components(["a", "1:b"]));
}

#[test]
fn vault_card_approval_reserves_at_press_and_releases_cancellation_before_a_request() {
    let card = access_card();
    let registration = ready_for(&registered_reply());
    let mut rules = Rules::default();
    let signer = FakeSigner::default();
    let one = rules
        .prepare(located(&card), &registration, ALLOW, NOW_MS)
        .unwrap();
    let two = rules
        .prepare(located(&card), &registration, ALLOW, NOW_MS)
        .unwrap();
    let paused = begin(&mut rules, &registration, &card, one).unwrap();
    assert_eq!(
        rules.round_state(COMPUTER, PAIRING, &card.id, 0),
        Some(RoundState::Reserved)
    );
    let second = begin(&mut rules, &registration, &card, two).map(|job| job.run(&signer));
    assert_eq!(second.err(), Some(AllowError::RoundUnavailable));
    assert!(signer.seen.borrow().is_empty());
    assert_eq!(
        rules
            .finish_signing(paused.cancel(), Some(located(&card)), &registration, NOW_MS)
            .err(),
        Some(AllowError::Sign(SignError::Cancelled))
    );
    assert_eq!(rules.round_state(COMPUTER, PAIRING, &card.id, 0), None);

    let wrong = FakeSigner {
        wrong_key: true,
        ..Default::default()
    };
    let prepared = rules
        .prepare(located(&card), &registration, ALLOW, NOW_MS)
        .unwrap();
    let signed = begin(&mut rules, &registration, &card, prepared)
        .unwrap()
        .run(&wrong);
    assert_eq!(
        rules
            .finish_signing(signed, Some(located(&card)), &registration, NOW_MS)
            .err(),
        Some(AllowError::SignatureDoesNotVerify)
    );
    assert_eq!(rules.round_state(COMPUTER, PAIRING, &card.id, 0), None);
    assert_eq!(
        issue(&mut rules, &registration, &card)
            .0
            .seen
            .borrow()
            .len(),
        1
    );
}

fn status_update(registration: &mut Registration, facts: RegisteredFacts) {
    let Some(Action::ReadStatus(ticket, _)) = registration.read_status(COMPUTER) else {
        panic!("expected a status read")
    };
    assert!(
        registration
            .status_finished(
                &ticket,
                Ok(StatusObservation {
                    reply: StatusReply::Registered(facts),
                    eligibility: Eligibility::Unverified,
                })
            )
            .is_none()
    );
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Withdrawn,
    Closed,
    Expired,
    AnotherRound,
    RemovedOption,
    Repaired,
    DepositChanged,
    ApprovalChanged,
    DeviceFactChanged,
    StatusNamesOtherKey,
}

const CHANGES: [Change; 10] = [
    Change::Withdrawn,
    Change::Closed,
    Change::Expired,
    Change::AnotherRound,
    Change::RemovedOption,
    Change::Repaired,
    Change::DepositChanged,
    Change::ApprovalChanged,
    Change::DeviceFactChanged,
    Change::StatusNamesOtherKey,
];

impl Change {
    fn apply<'a>(
        self,
        registration: &mut Registration,
        card: &'a mut consent::Card,
    ) -> (Option<CardOnComputer<'a>>, i64) {
        let mut now_ms = NOW_MS;
        match self {
            Self::Withdrawn => return (None, now_ms),
            Self::Closed => card.state = "closed".into(),
            Self::Expired => now_ms = EXPIRES,
            Self::AnotherRound => card.round += 1,
            Self::RemovedOption => card.options.retain(|option| option.id != ALLOW),
            Self::Repaired => {
                let mut reply = registered_reply();
                reply["pairing_id"] = json!(NEW_PAIRING);
                let ticket = register(registration, COMPUTER, &reply);
                registration.vault_finished(&ticket, Ok(PhoneKeysReply::Stored));
            }
            Self::DepositChanged => registration.observe_keys(keys(5, 10)),
            Self::ApprovalChanged => registration.observe_keys(keys(4, 9)),
            Self::DeviceFactChanged => {
                let mut facts = facts(&registered_reply());
                facts.pairing.device_fingerprint = "fffed000000000000000000000000000".into();
                status_update(registration, facts);
                assert!(registration.vault_binding(COMPUTER).is_some());
            }
            Self::StatusNamesOtherKey => {
                let mut facts = facts(&registered_reply());
                facts.approval_key_fingerprint = "other key".into();
                status_update(registration, facts);
            }
        }
        (Some(located(card)), now_ms)
    }
}

#[test]
fn vault_card_approval_rechecks_card_and_registration_after_signing() {
    for change in CHANGES {
        let mut card = access_card();
        let mut registration = ready_for(&registered_reply());
        let mut rules = Rules::default();
        let signer = FakeSigner::default();
        let prepared = rules
            .prepare(located(&card), &registration, ALLOW, NOW_MS)
            .unwrap();
        let paused = begin(&mut rules, &registration, &card, prepared).unwrap();
        let (current, now) = change.apply(&mut registration, &mut card);
        assert!(
            rules
                .finish_signing(paused.run(&signer), current, &registration, now)
                .is_err(),
            "{change:?}"
        );
        assert_eq!(signer.seen.borrow().len(), 1);
        assert_eq!(rules.round_state(COMPUTER, PAIRING, &card.id, 0), None);
    }
}

#[test]
fn vault_card_approval_late_success_suppresses_choice_but_records_the_issued_effect() {
    for change in CHANGES {
        let original = access_card();
        let mut card = original.clone();
        let mut registration = ready_for(&registered_reply());
        let mut rules = Rules::default();
        let (_, outgoing) = issue(&mut rules, &registration, &card);
        let (_, _, receipt) = outgoing.into_parts();
        let (current, now) = change.apply(&mut registration, &mut card);
        assert!(
            rules
                .finish_vault(
                    receipt,
                    VaultOutcome::Succeeded,
                    current,
                    &registration,
                    now
                )
                .is_none(),
            "{change:?}"
        );
        assert_eq!(
            rules.round_state(COMPUTER, PAIRING, &card.id, 0),
            Some(RoundState::Issued(Some(VaultOutcome::Succeeded)))
        );
        if matches!(change, Change::Repaired) {
            // Same destination, card and round, but a new pairing is independent.
            assert!(
                rules
                    .prepare(located(&original), &registration, ALLOW, NOW_MS)
                    .is_ok()
            );
        }
        let old_registration = ready_for(&registered_reply());
        assert_eq!(
            rules
                .prepare(located(&original), &old_registration, ALLOW, NOW_MS)
                .err(),
            Some(AllowError::RoundUnavailable)
        );
    }
}

#[test]
fn vault_card_approval_refused_or_unknown_outcome_never_yields_choice_or_reopens_round() {
    let card = access_card();
    let registration = ready_for(&registered_reply());
    for outcome in [VaultOutcome::Refused, VaultOutcome::Unknown] {
        let mut rules = Rules::default();
        let (signer, outgoing) = issue(&mut rules, &registration, &card);
        let (_, _, receipt) = outgoing.into_parts();
        assert!(
            rules
                .finish_vault(
                    receipt,
                    outcome,
                    Some(located(&card)),
                    &registration,
                    NOW_MS
                )
                .is_none()
        );
        assert_eq!(
            rules.round_state(COMPUTER, PAIRING, &card.id, 0),
            Some(RoundState::Issued(Some(outcome)))
        );
        assert_eq!(
            rules
                .prepare(located(&card), &registration, ALLOW, EXPIRES)
                .err(),
            Some(AllowError::NotPending)
        );
        assert_eq!(
            rules
                .prepare(located(&card), &registration, ALLOW, NOW_MS)
                .err(),
            Some(AllowError::RoundUnavailable)
        );
        assert_eq!(signer.seen.borrow().len(), 1);
    }
}

#[test]
fn vault_card_approval_ack_loss_cannot_repeat_a_choice() {
    let card = access_card();
    let registration = ready_for(&registered_reply());
    let mut rules = Rules::default();
    let second = rules
        .prepare(located(&card), &registration, ALLOW, NOW_MS)
        .unwrap();
    let (signer, outgoing) = issue(&mut rules, &registration, &card);
    let (_, _, receipt) = outgoing.into_parts();
    // Outside these rules a receipt is owned by one completion. Simulate a
    // repeated outcome internally as well, rather than relying on that alone.
    let repeated = VaultReceipt {
        prepared: rules_for_retry(&registration, &card),
        attempt: receipt.attempt.clone(),
    };
    let first = rules.finish_vault(
        receipt,
        VaultOutcome::Succeeded,
        Some(located(&card)),
        &registration,
        NOW_MS,
    );
    let after_lost_ack = rules.finish_vault(
        repeated,
        VaultOutcome::Succeeded,
        Some(located(&card)),
        &registration,
        NOW_MS,
    );
    assert!(first.is_some() && after_lost_ack.is_none());
    assert_eq!(
        begin(&mut rules, &registration, &card, second)
            .map(|job| job.run(&signer))
            .err(),
        Some(AllowError::RoundUnavailable)
    );
    assert_eq!(signer.seen.borrow().len(), 1);
}

fn rules_for_retry(registration: &Registration, card: &consent::Card) -> PreparedAllow {
    Rules::default()
        .prepare(located(card), registration, ALLOW, NOW_MS)
        .unwrap()
}

fn try_sign(
    rules: &mut Rules,
    registration: &Registration,
    card: CardOnComputer<'_>,
    signer: &FakeSigner,
) -> Result<SigningResult, AllowError> {
    let prepared = rules.prepare(card, registration, ALLOW, NOW_MS)?;
    let now = Instant::now();
    let mut gate = authorize(prepared.operation(), now);
    rules
        .start_allow(card, registration, prepared, &mut gate, now, NOW_MS)
        .map(|job| job.run(signer))
}

#[test]
fn vault_card_approval_restart_relies_on_the_cards_answered_or_closed_state() {
    let reply = read(paired_pin!("vault-access", "answer-confirmed-reply"));
    let answered = consent::card(&reply["result"]["elicitation"]).unwrap();
    assert_eq!(answered.state, "answered");
    let mut closed = answered.clone();
    closed.state = "closed".into();
    let registration = ready_for(&registered_reply());
    let signer = FakeSigner::default();
    for card in [&answered, &closed] {
        assert_eq!(
            try_sign(&mut Rules::default(), &registration, located(card), &signer).err(),
            Some(AllowError::NotPending)
        );
    }
    assert!(signer.seen.borrow().is_empty());
}

#[test]
fn vault_card_approval_requires_valid_device_facts_from_the_registered_reply() {
    let card = access_card();
    let signer = FakeSigner::default();
    for device in [
        "wrong",
        "99428F8b20c25e950740451df43b4ace",
        // Zeros have a fingerprint's shape but name no device.
        "00000000000000000000000000000000",
    ] {
        let mut reply = registered_reply();
        reply["device_fingerprint"] = json!(device);
        let registration = ready_for(&reply);
        assert_eq!(
            try_sign(
                &mut Rules::default(),
                &registration,
                located(&card),
                &signer
            )
            .err(),
            Some(AllowError::Envelope(
                paired::PrepareError::InvalidDeviceFingerprint
            ))
        );
    }
    let mut absent = registered_reply();
    absent.as_object_mut().unwrap().remove("device_fingerprint");
    assert_eq!(
        decode_confirm(&encoded(&absent)),
        Err(ReplyError::Malformed)
    );
    let mut registration = Registration::new(keys(5, 9));
    registration.pair(pairing(COMPUTER, &absent));
    assert_eq!(
        try_sign(
            &mut Rules::default(),
            &registration,
            located(&card),
            &signer
        )
        .err(),
        Some(AllowError::NotReady)
    );
    assert!(signer.seen.borrow().is_empty());
}

#[test]
fn vault_card_approval_requires_the_current_vault_registration_on_the_card_computer() {
    let card = access_card();
    let reply = registered_reply();
    let signer = FakeSigner::default();
    let mut rules = Rules::default();
    for refusal in [
        None,
        Some(PhoneKeysRefusal::NotExposed),
        Some(PhoneKeysRefusal::PhoneKeyConflict),
    ] {
        let mut registration = Registration::new(keys(5, 9));
        let ticket = register(&mut registration, COMPUTER, &reply);
        if let Some(refusal) = refusal {
            registration.vault_finished(&ticket, Err(Failure::Refused(refusal)));
        }
        assert!(registration.presence_binding(COMPUTER).is_some());
        assert_eq!(
            try_sign(&mut rules, &registration, located(&card), &signer).err(),
            Some(AllowError::NotReady)
        );
    }
    let ready = ready_for(&reply);
    let other_card = CardOnComputer {
        computer: OTHER,
        card: &card,
        clock: Default::default(),
    };
    assert_eq!(
        try_sign(&mut rules, &ready, other_card, &signer).err(),
        Some(AllowError::NotReady)
    );
    let mut restored = Registration::new(keys(5, 9));
    restored.restore(pairing(COMPUTER, &reply), ready.snapshot(COMPUTER).unwrap());
    assert_eq!(
        try_sign(&mut rules, &restored, located(&card), &signer).err(),
        Some(AllowError::NotReady)
    );
    assert!(signer.seen.borrow().is_empty());
}

const LOWER_CLASS: [(&str, &str, &str); 6] = [
    (
        "secret_use",
        paired_pin!("secret-use", "list-pending-reply"),
        paired_pin!("secret-use", "answer-confirmed-request"),
    ),
    (
        "manifest_binding",
        paired_pin!("manifest-binding", "list-pending-reply"),
        paired_pin!("manifest-binding", "answer-confirmed-request"),
    ),
    (
        "broker_action",
        paired_pin!("broker-action", "list-pending-reply"),
        paired_pin!("broker-action", "answer-confirmed-request"),
    ),
    (
        "flow_install",
        paired_pin!("flow-install-secrets", "list-pending-reply"),
        paired_pin!("flow-install-secrets", "answer-confirmed-request"),
    ),
    (
        "config_plan",
        paired_pin!("config-plan", "list-pending-reply"),
        paired_pin!("config-plan", "answer-confirmed-request"),
    ),
    (
        "vault_recovery_passkey",
        paired_pin!("vault-recovery-passkey", "list-pending-reply"),
        paired_pin!("vault-recovery-passkey", "answer-confirmed-request"),
    ),
];

#[test]
fn vault_card_approval_lower_classes_never_start_the_signer_even_with_a_ready_vault() {
    let registration = ready_for(&registered_reply());
    let signer = FakeSigner::default();
    for (kind, list, answer) in LOWER_CLASS {
        let card = listed(list);
        let answer = read(answer);
        assert_eq!(card.kind, kind);
        let result = (|| {
            let mut rules = Rules::default();
            let current = located(&card);
            let choice = answer["params"]["choiceId"].as_str().unwrap();
            let prepared = rules.prepare(current, &registration, choice, card.created_at)?;
            let now = Instant::now();
            let mut press = authorize(prepared.operation(), now);
            rules
                .start_allow(
                    current,
                    &registration,
                    prepared,
                    &mut press,
                    now,
                    card.created_at,
                )
                .map(|job| job.run(&signer))
        })();
        assert_eq!(result.err(), Some(AllowError::Unsupported), "{kind}");
    }
    assert!(signer.seen.borrow().is_empty());
}

/// Holds back the paired Allow on a fleet secret-use card, as Approvals serves
/// each one, and on earlier statements in a current card. This access
/// flow approves only vault access cards, so even with this desktop's keys
/// registered on the paired computer, Allow on any of them is refused before
/// a signature is asked for. A fleet card's paired Allow has its own rules.
#[test]
fn vault_card_approval_refuses_every_served_fleet_secret_card() {
    let registration = ready_for(&registered_reply());
    let served = [
        fixture!("secret-use-fleet-statements-v1.9/v4-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/v4-flat-host-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/v4-flat-prefix-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/v4-flat-login-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/local-v2-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/local-v2-ssh-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/vault-worker-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/null-agent-v4-get.json"),
        fixture!("secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"),
    ];
    let earlier = [
        fixture!("secret-use-fleet-statements-v1.3/v4-get.json"),
        fixture!("secret-use-fleet-statements-v1.3/v4-flat-host-get.json"),
        fixture!("secret-use-fleet-statements-v1.3/v4-flat-prefix-get.json"),
        fixture!("secret-use-fleet-statements-v1.3/v4-flat-login-get.json"),
        fixture!("secret-use-fleet-statements-v1.3/local-v2-get.json"),
        fixture!("secret-use-fleet-statements-v1.3/local-v2-ssh-get.json"),
        fixture!("secret-use-fleet-statements-v1.3/vault-worker-get.json"),
    ];
    let record = |raw| read(raw)["reply"]["result"].clone();
    let controls = earlier.map(|raw| {
        // A requester label does not identify the wire format. The older
        // cards lack the issuer field, even when filed by the vault itself.
        let row = record(raw);
        let old = consent::card(&row).unwrap();
        assert!(matches!(old.vault, Some(Err(_))));
        assert_eq!(
            Rules::default()
                .prepare(located(&old), &registration, "allow", old.created_at)
                .err(),
            Some(AllowError::Unsupported)
        );
        crate::fleet_secret_card::samples::historical(row)
    });
    for row in served.into_iter().map(record).chain(controls) {
        let card = consent::card(&row).unwrap();
        assert_eq!(card.kind, "secret_use");
        assert!(
            matches!(
                card.vault,
                Some(Ok(crate::wire::vault_cards::VaultCard::FleetSecretUse(_)))
            ),
            "{}: read as a fleet card",
            card.id
        );
        let rules = Rules::default();
        assert_eq!(
            rules
                .prepare(located(&card), &registration, "allow", card.created_at)
                .err(),
            Some(AllowError::Unsupported),
            "{}",
            card.id
        );
    }
}

fn statement(row: &Value, id_field: &str) -> Statement {
    let statement_b64url = row["statement_b64url"].as_str().unwrap().to_owned();
    let bytes = URL_SAFE_NO_PAD.decode(&statement_b64url).unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let request_id = value[id_field].as_str().unwrap().to_owned();
    if let Some(id) = row.get(id_field) {
        assert!(id == &request_id);
    }
    Statement {
        request_id,
        statement_b64url,
    }
}

#[test]
fn vault_card_approval_replays_lower_class_cingulate_answers_without_signing() {
    let mut facts = facts(&registered_reply());
    // The Cingulate captures stamp their own test device. This replay only
    // demonstrates their encoding, not readiness or a signed vault request.
    facts.pairing.device_fingerprint = "11111111111111111111111111111111".into();
    for (kind, list, answer) in LOWER_CLASS.into_iter().take(4) {
        let card = record(list);
        let issued_at = card["createdAtMs"].as_i64().unwrap();
        let (envelope, choice, feature) = match kind {
            "secret_use" | "flow_install" => {
                let (rows, duration, choice) = if kind == "secret_use" {
                    (&card["secretUse"]["items"], Duration::Hour, ALLOW)
                } else {
                    (
                        &card["flowInstall"]["secrets"],
                        Duration::Version,
                        "install",
                    )
                };
                let statements: Vec<_> = rows
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| statement(row, "request_id"))
                    .collect();
                let envelope = paired::prepare(
                    paired::Form::SecretUse {
                        statements: &statements,
                        duration,
                    },
                    &facts,
                    issued_at,
                );
                (envelope, choice, "secret-use-approval")
            }
            "manifest_binding" => (
                paired::prepare(
                    paired::Form::Manifest(&statement(&card["manifestBinding"], "proposal_id")),
                    &facts,
                    issued_at,
                ),
                ALLOW,
                "manifest-binding-approval",
            ),
            "broker_action" => (
                paired::prepare(
                    paired::Form::BrokerAction(&statement(&card["brokerAction"], "request_id")),
                    &facts,
                    issued_at,
                ),
                ALLOW,
                "broker-action-approval",
            ),
            _ => unreachable!("only envelope-bearing samples have a byte replay"),
        };
        let envelope = envelope.unwrap();
        let reply = read(answer);
        let bytes = URL_SAFE_NO_PAD
            .decode(reply["params"]["envelope_b64url"].as_str().unwrap())
            .unwrap();
        assert!(
            envelope.bytes() == bytes,
            "{kind}: canonical envelope differs"
        );
        let params = json!({"choiceId": choice, "clientFeatures": [feature], "elicitationId": card["elicitationId"], "envelope_b64url": envelope.base64url()});
        let (_, _, body) = request(Op::ConsentAnswer, &params);
        assert!(
            body == answer.trim_end().as_bytes(),
            "{kind}: Cingulate answer differs"
        );
    }
}

#[test]
fn vault_card_approval_old_press_cannot_sign_the_same_envelope_after_binding_changes() {
    for change in [
        Change::Repaired,
        Change::DepositChanged,
        Change::ApprovalChanged,
        Change::StatusNamesOtherKey,
    ] {
        let mut card = access_card();
        let mut registration = ready_for(&registered_reply());
        let mut rules = Rules::default();
        let prepared = rules
            .prepare(located(&card), &registration, ALLOW, NOW_MS)
            .unwrap();
        let now = Instant::now();
        let mut gate = authorize(prepared.operation(), now);
        let (current, now_ms) = change.apply(&mut registration, &mut card);
        assert_eq!(
            rules
                .start_allow(
                    current.unwrap(),
                    &registration,
                    prepared,
                    &mut gate,
                    now,
                    now_ms
                )
                .err(),
            Some(AllowError::Stale),
            "{change:?}"
        );
        assert_eq!(rules.round_state(COMPUTER, PAIRING, &card.id, 0), None);
    }
}
