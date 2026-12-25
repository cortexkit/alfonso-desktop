use std::sync::Arc;
use std::time::{Duration as Span, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::*;
use crate::approval_registration::{ApprovalKey, Keys, LiveRoute, Pairing, Rules, Slot};
use crate::fleet_secret_card::{Refusal, allow_for_tests, declines_with, switched_for_tests};
use crate::gate::{DWELL, Gate, Operation, Press};
use crate::wire::Op;
use crate::wire::conn::{Conn, PairedError, PairedFuture, PairedLink, PairedStream};
use crate::wire::consent::{Card, card};
use crate::wire::paired_approval::{
    PairingFacts,
    registration::{ApprovalPublicKey, RegisteredFacts},
};
use crate::wire::vault_approval::Duration;

mod choices;
mod ready;
mod receipts;
mod vectors;

const F: &str = "11111111111111111111111111111111";
const M: &str = "22222222222222222222222222222222";
const OTHER: &str = "33333333333333333333333333333333";
const PAIR: &str = "pair:é";
const NOW: i64 = 1_700_000_000_000;
const END: i64 = NOW + 600_000;
const LINK: u64 = 4;
const ALLOW: &str = fixture!("secret-use-fleet-statements-v1.9/paired-desktop-v4-allow.json");
const OLD_ALLOW: &str = fixture!("secret-use-fleet-statements-v1.7/paired-desktop-v4-allow.json");
const GET: &str = fixture!("secret-use-fleet-statements-v1.9/v4-get.json");

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn decode(encoded: &Value) -> Value {
    serde_json::from_slice(&BASE64.decode(encoded.as_str().unwrap()).unwrap()).unwrap()
}

fn pending(text: &str) -> Value {
    let mut row = parse(text)["reply"]["result"]["elicitation"].take();
    let fields = row.as_object_mut().unwrap();
    for key in [
        "answeredAtMs",
        "answeredChoiceId",
        "answeredDevice",
        "secretUseAnswer",
    ] {
        fields.remove(key);
    }
    row["state"] = json!("pending");
    row
}

struct NoTransport;

impl PairedLink for NoTransport {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Span,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("the offline signing handoff makes no call")
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Span,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("the offline signing handoff starts no watch")
    }
}

fn route() -> LiveRoute {
    route_to(F)
}

fn route_to(computer: &str) -> LiveRoute {
    LiveRoute::paired(
        LINK,
        Conn::Paired {
            fingerprint: computer.into(),
            link: Arc::new(NoTransport),
            name: Some("Paired study".into()),
        },
    )
    .unwrap()
}

fn key_material(byte: u8) -> (SigningKey, ApprovalKey) {
    let signer = SigningKey::from_bytes((&[byte; 32]).into()).unwrap();
    let point = signer.verifying_key().to_encoded_point(false);
    let key = ApprovalKey::from_public(ApprovalPublicKey::P256(
        point.as_bytes().try_into().unwrap(),
    ))
    .unwrap();
    (signer, key)
}

fn sign(signer: &SigningKey, bytes: &[u8]) -> Vec<u8> {
    let der: Signature = signer.sign(bytes);
    der.normalize_s()
        .unwrap_or(der)
        .to_der()
        .as_bytes()
        .to_vec()
}

fn pairing() -> Pairing {
    pairing_with(F)
}

fn pairing_with(computer: &str) -> Pairing {
    Pairing {
        computer: computer.into(),
        remote_static_key: "ab".repeat(32),
        pairing_id: PAIR.into(),
        device_key: [6; 32],
    }
}

struct Case {
    /// The one paired computer, by the fingerprint that serves the card, with
    /// its machine id, and the time there.
    computer: [(&'static str, Option<&'static str>); 1],
    now: i64,
    card: Card,
    live: LiveRoute,
    served: Served,
    rules: Rules,
    ready: Readiness,
    signer: SigningKey,
    key: ApprovalKey,
    registration: RegisteredFacts,
}

impl Case {
    fn of(value: &Value) -> Self {
        Self::on(value, F, 31, NOW)
    }

    /// `value` on the list of `computer` at `now` there, with the key made of
    /// `key` registered.
    fn on(value: &Value, computer: &'static str, key: u8, now: i64) -> Self {
        let card = crate::fleet_secret_card::samples::card(value);
        let live = route_to(computer);
        let served = Served::from_watch(&card, &live, 1).unwrap();
        let (signer, key) = key_material(key);
        let mut rules = Rules::new(Keys {
            approval: Slot::Found(key.clone()),
            deposit: Slot::Missing,
        });
        rules.pair(pairing_with(computer));
        let paired = rules.pairing_identity(computer).unwrap();
        let registration = RegisteredFacts {
            pairing: PairingFacts {
                computer: paired.remote_static_key().into(),
                device_fingerprint: paired.device_fingerprint().into(),
                pairing_id: paired.pairing_id().into(),
            },
            approval_key_fingerprint: hex::encode(key.fingerprint()),
        };
        let ready = Readiness::for_tests(
            &served,
            paired,
            key.clone(),
            registration.clone(),
            now as u64,
        );
        Self {
            computer: [(computer, Some(M))],
            now,
            card,
            live,
            served,
            rules,
            ready,
            signer,
            key,
            registration,
        }
    }

    fn ready_for(&self, served: &Served, registration: RegisteredFacts) -> Readiness {
        Readiness::for_tests(
            served,
            self.rules.pairing_identity(F).unwrap(),
            self.key.clone(),
            registration,
            NOW as u64,
        )
    }

    fn facts(&self) -> Facts<'_> {
        Facts {
            issued_at_ms: self.now,
            served: &self.served,
            live: &self.live,
            paired: &self.computer,
            local_machine: None,
            registrations: &self.rules,
            readiness: Some(&self.ready),
            duration: Duration::Session,
            window: 4,
            opening: 1,
            review_revision: 0,
        }
    }

    fn review(&self) -> Review {
        review(&self.card, &self.facts(), self.now).unwrap()
    }
}

fn window_gate() -> (Gate, Instant) {
    let mut gate = Gate::default();
    let now = Instant::now();
    gate.set_active(4, true, now);
    (gate, now + DWELL)
}

fn issued(drawn: &Review) -> Issued {
    let (mut gate, now) = window_gate();
    drawn
        .clone()
        .activate(Some(drawn), true, NOW, NOW, |op| {
            gate.press(op, Press::Direct, now).is_ok()
        })
        .unwrap()
}

#[test]
fn real_assisted_activation_binds_the_exact_envelope_and_hands_off_one_answer() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let drawn = case.review();
    let (mut gate, now) = window_gate();
    let mut operation = None;
    let issued = drawn
        .clone()
        .activate(Some(&drawn), true, NOW, NOW, |op| {
            operation = Some(op.clone());
            gate.press(op, Press::Assistive, now).is_ok()
        })
        .unwrap();
    let digest = hex::encode(Sha256::digest(issued.bytes_to_sign()));
    let fingerprint = hex::encode(Sha256::digest(case.key.public()));
    let operation = operation.unwrap();
    assert_eq!(
        operation,
        Operation {
            kind: "fleet_secret_card.allow",
            target: format!("32:{F}4:el_1"),
            choice: format!("64:{digest}1:05:allow7:pair:é64:{fingerprint}"),
        }
    );
    assert!(gate.consume(&operation, now).is_err());
    let frozen = BASE64.encode(issued.bytes_to_sign());
    let signature = sign(&case.signer, issued.bytes_to_sign());
    let key: &[u8; 65] = case.key.public().try_into().unwrap();
    assert!(crate::wire::paired_approval::signature::verify_p256(
        key,
        issued.bytes_to_sign(),
        &signature
    ));
    let signed = issued.verify(Some(&drawn), &signature, NOW + 111).unwrap();
    let device = case.rules.pairing_identity(F).unwrap();
    assert_eq!(signed.answering_device(), device.device_fingerprint());
    assert_ne!(signed.answering_device(), F);
    assert_ne!(signed.answering_device(), M);
    let (op, mut actual, _) = signed.handoff(Some(&drawn), &case.live, NOW + 222).unwrap();
    assert_eq!(op, Op::ConsentAnswer);
    assert!(
        actual["envelope_b64url"] == frozen,
        "the handoff keeps the signed bytes"
    );
    assert!(
        actual["signature_b64url"] == BASE64.encode(&signature),
        "the handoff keeps the verified signature"
    );
    let mut recorded = parse(ALLOW)["params"].take();
    let envelope = decode(&actual["envelope_b64url"]);
    let mut expected = decode(&recorded["envelope_b64url"]);
    expected["device_fingerprint"] = json!(fingerprint);
    assert_eq!(envelope, expected);
    for key in ["envelope_b64url", "signature_b64url"] {
        actual.as_object_mut().unwrap().remove(key).unwrap();
        recorded.as_object_mut().unwrap().remove(key).unwrap();
    }
    assert_eq!(actual, recorded);
}

#[test]
fn a_local_program_served_by_the_paired_computer_only_offers_once_duration() {
    let _scope = allow_for_tests();
    let recording = parse(fixture!(
        "secret-use-fleet-statements-v1.9/local-desktop-local-v2-get.json"
    ));
    let case = Case::of(&recording["reply"]["result"]);
    let mut facts = case.facts();
    assert_eq!(
        review(&case.card, &facts, NOW).err(),
        Some(Refusal::Duration)
    );
    facts.duration = Duration::Once;
    let drawn = review(&case.card, &facts, NOW).unwrap();
    let issued = issued(&drawn);
    let sig = sign(&case.signer, issued.bytes_to_sign());
    let signed = issued.verify(Some(&drawn), &sig, NOW).unwrap();
    let (op, params, _) = signed.handoff(Some(&drawn), &case.live, NOW).unwrap();
    assert_eq!(op, Op::ConsentAnswer);
    assert_eq!(decode(&params["envelope_b64url"])["duration"], "once");
}

#[test]
fn same_id_replacement_changes_the_review_without_rearming_its_attempt_key() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let drawn = case.review();
    let other = parse(fixture!(
        "secret-use-fleet-statements-v1.9/v4-flat-host-get.json"
    ));
    let other = card(&other["reply"]["result"]).unwrap();
    assert_eq!(case.card.id, other.id);
    assert!(
        case.card.fleet != other.fleet,
        "the two recordings must differ"
    );
    let mut facts = case.facts();
    assert_eq!(review(&other, &facts, NOW).err(), Some(Refusal::Unserved));
    let new_served = Served::from_watch(&other, &case.live, 2).unwrap();
    let new_ready = case.ready_for(&new_served, case.registration.clone());
    facts.served = &new_served;
    facts.readiness = Some(&new_ready);
    let replacement = review(&other, &facts, NOW).unwrap();
    assert_eq!(replacement.key(), drawn.key());
    let (mut gate, now) = window_gate();
    let refused = drawn
        .clone()
        .activate(Some(&replacement), true, NOW, NOW, |op| {
            assert!(op.choice.starts_with("1:05:allow"));
            gate.press(op, Press::Direct, now).is_ok()
        });
    assert_eq!(refused.err(), Some(ActivationError::Stale));
    let check = issued(&drawn);
    let sig = sign(&case.signer, check.bytes_to_sign());
    assert_eq!(
        check.verify(Some(&replacement), &sig, NOW).err(),
        Some(ActivationError::Stale)
    );
}

#[test]
fn off_and_rejected_activations_never_make_an_envelope_or_leave_gate_authority() {
    let _off = switched_for_tests(false);
    let case = Case::of(&pending(ALLOW));
    assert_eq!(
        review(&case.card, &case.facts(), NOW).err(),
        Some(Refusal::Off)
    );
    let drawn = {
        let _scope = allow_for_tests();
        case.review()
    };
    let (mut gate, now) = window_gate();
    let mut spent = Vec::new();
    let mut try_press = |current: Option<&Review>, free, clock, press| {
        drawn
            .clone()
            .activate(current, free, clock, clock, |op| {
                let result = gate.press(op, press, now);
                assert!(gate.consume(op, now).is_err());
                spent.push(op.clone());
                result.is_ok()
            })
            .err()
    };
    assert_eq!(
        try_press(Some(&drawn), true, NOW, Press::Direct),
        Some(ActivationError::Review(Refusal::Off))
    );
    let _scope = allow_for_tests();
    assert_eq!(
        try_press(None, true, NOW, Press::Assistive),
        Some(ActivationError::Stale)
    );
    assert_eq!(
        try_press(Some(&drawn), false, NOW, Press::Direct),
        Some(ActivationError::Held)
    );
    assert_eq!(
        try_press(Some(&drawn), true, END, Press::Direct),
        Some(ActivationError::Review(Refusal::Deadline))
    );
    assert_eq!(
        try_press(Some(&drawn), true, NOW, Press::of_key(true)),
        Some(ActivationError::Gate)
    );
    assert_eq!(spent.len(), 5);
    let fingerprint = &case.registration.approval_key_fingerprint;
    for operation in &spent[..4] {
        assert_eq!(
            operation.choice,
            format!("1:05:allow7:pair:é64:{fingerprint}")
        );
        assert_eq!(operation.target, format!("32:{F}4:el_1"));
    }
}

#[test]
fn bad_signature_or_a_signature_from_another_key_cannot_reach_handoff() {
    let _scope = allow_for_tests();
    let case = Case::of(&pending(ALLOW));
    let drawn = case.review();
    let issued_good = issued(&drawn);
    let wrong = sign(&key_material(32).0, issued_good.bytes_to_sign());
    assert_eq!(
        issued_good.verify(Some(&drawn), &wrong, NOW).err(),
        Some(ActivationError::Signature)
    );
    assert_eq!(
        issued(&drawn).verify(Some(&drawn), &[1, 2, 3], NOW).err(),
        Some(ActivationError::Signature)
    );
}

#[test]
fn a_replaced_link_with_the_same_binding_number_cannot_use_an_old_watch_or_signature() {
    let _scope = allow_for_tests();
    let case = Case::of(&pending(ALLOW));
    let drawn = case.review();
    let issued1 = issued(&drawn);
    let issued2 = issued(&drawn);
    let sig = sign(&case.signer, issued1.bytes_to_sign());
    let signed = issued1.verify(Some(&drawn), &sig, NOW).unwrap();
    let replacement = route();
    assert_eq!(replacement.generation(), case.live.generation());
    let mut facts = case.facts();
    facts.live = &replacement;
    assert_eq!(
        review(&case.card, &facts, NOW).err(),
        Some(Refusal::Unserved)
    );
    let serving = Served::from_watch(&case.card, &replacement, 2).unwrap();
    facts.served = &serving;
    assert_eq!(
        review(&case.card, &facts, NOW).err(),
        Some(Refusal::Readiness)
    );
    let ready = case.ready_for(&serving, case.registration.clone());
    facts.readiness = Some(&ready);
    let fresh = review(&case.card, &facts, NOW).unwrap();
    assert!(fresh.key() == drawn.key());
    assert_eq!(
        issued2.verify(Some(&fresh), &sig, NOW).err(),
        Some(ActivationError::Stale)
    );
    assert_eq!(
        signed.handoff(Some(&drawn), &replacement, NOW).err(),
        Some(ActivationError::Stale)
    );
}

#[test]
fn retired_watch_and_changed_then_restored_review_inputs_stay_stale_on_the_same_link() {
    let _scope = allow_for_tests();
    let case = Case::of(&pending(ALLOW));
    let drawn = case.review();
    let mut facts = case.facts();
    facts.duration = Duration::Once;
    let shorter = review(&case.card, &facts, NOW).unwrap();
    let check = issued(&drawn);
    let sig = sign(&case.signer, check.bytes_to_sign());
    assert_eq!(
        check.verify(Some(&shorter), &sig, NOW).err(),
        Some(ActivationError::Stale)
    );
    facts.duration = Duration::Session;
    facts.window += 1;
    let another_window = review(&case.card, &facts, NOW).unwrap();
    assert_eq!(
        issued(&drawn)
            .verify(Some(&another_window), &sig, NOW)
            .err(),
        Some(ActivationError::Stale)
    );
    facts.window -= 1;
    facts.opening += 1;
    let another_opening = review(&case.card, &facts, NOW).unwrap();
    assert_eq!(
        issued(&drawn)
            .verify(Some(&another_opening), &sig, NOW)
            .err(),
        Some(ActivationError::Stale),
        "a review drawn in another opening of the same window"
    );
    facts.opening -= 1;
    facts.review_revision += 1;
    let restored = review(&case.card, &facts, NOW).unwrap();
    assert_eq!(
        issued(&drawn).verify(Some(&restored), &sig, NOW).err(),
        Some(ActivationError::Stale)
    );
    let served_again = Served::from_watch(&case.card, &case.live, 2).unwrap();
    facts.served = &served_again;
    assert_eq!(
        review(&case.card, &facts, NOW).err(),
        Some(Refusal::Readiness)
    );
    let ready = case.ready_for(&served_again, case.registration.clone());
    facts.readiness = Some(&ready);
    let restored = review(&case.card, &facts, NOW).unwrap();
    assert_eq!(
        issued(&drawn).verify(Some(&restored), &sig, NOW).err(),
        Some(ActivationError::Stale)
    );
}

#[test]
fn route_requires_both_the_serving_member_and_the_independent_unique_machine() {
    let _scope = allow_for_tests();
    let case = Case::of(&pending(ALLOW));
    let mut facts = case.facts();
    facts.local_machine = Some(OTHER);
    assert!(review(&case.card, &facts, NOW).is_ok());
    for inventory in [
        &[(F, Some(F))][..],
        &[(F, Some(OTHER))],
        &[(F, None)],
        &[(F, Some(M)), (F, None)],
        &[(F, Some(M)), (OTHER, Some(M))],
    ] {
        facts.paired = inventory;
        assert_eq!(
            review(&case.card, &facts, NOW).err(),
            Some(Refusal::Machine)
        );
    }
    facts.paired = &[(F, Some(M))];
    facts.local_machine = Some(M);
    assert_eq!(
        review(&case.card, &facts, NOW).err(),
        Some(Refusal::Machine)
    );
    let drawn = case.review();
    let in_flight = issued(&drawn);
    let sig = sign(&case.signer, in_flight.bytes_to_sign());
    assert_eq!(
        in_flight
            .verify(review(&case.card, &facts, NOW).ok().as_ref(), &sig, NOW)
            .err(),
        Some(ActivationError::Stale)
    );

    // Both served member fields move together so the card reader accepts
    // them. Only the serving route can tell it names a different member.
    let mut row = pending(ALLOW);
    let item = &mut row["secretUse"]["items"][0]["statement_b64url"];
    let mut statement = decode(item);
    let other_member = format!("fed-computer:{OTHER}");
    statement["member_id"] = json!(other_member);
    *item = json!(BASE64.encode(serde_json::to_vec(&statement).unwrap()));
    row["secretUse"]["computer"]["member_id"] = json!(other_member);
    row["secretUse"]["computer"]["short_id"] = json!(&OTHER[..8]);
    let wrong_f = Case::of(&row);
    assert!(wrong_f.card.vault.as_ref().unwrap().is_ok());
    assert_eq!(
        review(&wrong_f.card, &wrong_f.facts(), NOW).err(),
        Some(Refusal::Machine)
    );
}

#[test]
fn observed_registration_changes_and_pairing_loss_are_local_zero_handoff_reasons() {
    let _scope = allow_for_tests();
    let mut case = Case::of(&pending(ALLOW));
    let drawn = case.review();
    let mut different_key = case.registration.clone();
    different_key.approval_key_fingerprint = hex::encode(key_material(32).1.fingerprint());
    let different_key = case.ready_for(&case.served, different_key);
    let mut facts = case.facts();
    facts.readiness = Some(&different_key);
    assert_eq!(
        review(&case.card, &facts, NOW).err(),
        Some(Refusal::Readiness)
    );
    let check = issued(&drawn);
    let signature = sign(&case.signer, check.bytes_to_sign());
    let signed = check.verify(Some(&drawn), &signature, NOW).unwrap();
    case.rules.unpair(F);
    assert_eq!(
        review(&case.card, &case.facts(), NOW).err(),
        Some(Refusal::Readiness)
    );
    case.rules.pair(pairing());
    assert_eq!(
        review(&case.card, &case.facts(), NOW).err(),
        Some(Refusal::Readiness)
    );
    assert_eq!(
        signed.handoff(None, &case.live, NOW).err(),
        Some(ActivationError::Stale)
    );
}

#[test]
fn only_the_raw_vault_filer_can_allow_and_old_served_cards_stay_decline_only() {
    let _scope = allow_for_tests();
    for (raw, display) in [
        (Some(json!("reserved:aft")), "Abel"),
        (Some(json!("reserved:cerebellum")), "Credential Vault"),
        (None, "Credential Vault"),
    ] {
        let mut row = pending(ALLOW);
        row["requesterName"] = json!(display);
        let fields = row.as_object_mut().unwrap();
        if let Some(raw) = raw {
            fields.insert("requesterLabel".into(), raw);
        } else {
            fields.remove("requesterLabel");
        }
        let candidate = Case::of(&row);
        assert_eq!(
            review(&candidate.card, &candidate.facts(), NOW).err(),
            Some(Refusal::Filer)
        );
        assert!(declines_with(&candidate.card, "decline"));
    }
    for recording in [
        OLD_ALLOW,
        fixture!("secret-use-fleet-statements-v1.4/v4-answer.json"),
        fixture!("secret-use-fleet-statements-v1.4/local-v2-answer.json"),
    ] {
        let row = pending(recording);
        assert!(row["secretUse"]["computer"].get("member_id").is_none());
        let old = Case::of(&row);
        assert_eq!(
            review(&old.card, &old.facts(), NOW).err(),
            Some(Refusal::Unreadable)
        );
        assert!(declines_with(&old.card, "decline"));
    }
}

#[test]
fn paired_allow_deadline_is_checked_at_review_activation_verification_and_handoff() {
    let _scope = allow_for_tests();
    let case = Case::of(&pending(ALLOW));
    let drawn = case.review();
    assert!(review(&case.card, &case.facts(), END - 1).is_ok());
    for invalid in [
        NOW - 1,
        END,
        END + 1,
        -1,
        crate::fleet_secret_card::MOST_SAFE + 1,
    ] {
        assert_eq!(
            review(&case.card, &case.facts(), invalid).err(),
            Some(Refusal::Deadline)
        );
    }
    let offline_gate = |op: &Operation| {
        let (mut gate, now) = window_gate();
        gate.press(op, Press::Direct, now).is_ok()
    };
    let at_end = drawn
        .clone()
        .activate(Some(&drawn), true, END - 1, END - 1, offline_gate)
        .unwrap();
    let bytes = sign(&case.signer, at_end.bytes_to_sign());
    assert_eq!(
        at_end.verify(Some(&drawn), &bytes, END).err(),
        Some(ActivationError::Review(Refusal::Deadline))
    );
    let at_end = drawn
        .clone()
        .activate(Some(&drawn), true, END - 1, END - 1, offline_gate)
        .unwrap();
    let signed = at_end.verify(Some(&drawn), &bytes, END - 1).unwrap();
    assert_eq!(
        signed.handoff(Some(&drawn), &case.live, END).err(),
        Some(ActivationError::Review(Refusal::Deadline))
    );

    let mut row = pending(ALLOW);
    row.as_object_mut().unwrap().remove("expiresAtMs");
    let candidate = Case::of(&row);
    assert!(review(&candidate.card, &candidate.facts(), NOW).is_err());
    assert!(!declines_with(&candidate.card, "decline"));
    for deadline in [
        json!(null),
        json!("1700000600000"),
        json!(-1),
        json!(crate::fleet_secret_card::MOST_SAFE + 1),
    ] {
        row["expiresAtMs"] = deadline;
        let candidate = Case::of(&row);
        assert!(review(&candidate.card, &candidate.facts(), NOW).is_err());
        assert!(!declines_with(&candidate.card, "decline"));
    }
    for deadline in [END - 1, END + 1] {
        row["expiresAtMs"] = json!(deadline);
        let candidate = Case::of(&row);
        assert_eq!(
            review(&candidate.card, &candidate.facts(), NOW).err(),
            Some(Refusal::Unreadable)
        );
        assert!(declines_with(&candidate.card, "decline"));
    }
}

/// An Allow holds its filing for the whole app from its press on: no other
/// window or opening starts one and no Decline goes while it is held, and
/// once it is handed to the link nothing more ever goes for the same
/// filing. One that never reached the link frees only itself, only for a
/// new press, and only the window and opening holding it can free it or
/// hand it on: another opening of the same window can't. An omitted round
/// and an explicit zero hold the same first round; a later round and
/// another card or computer are other filings.
#[test]
fn a_paired_allow_holds_its_filing_app_wide_from_its_press_on() {
    let key =
        |pairing: Option<&str>, round: Option<u64>| AttemptKey::new(F, pairing, "el_1", round);
    let owner = |window: u64, opening: u64| Owner { window, opening };
    let (first, reopened, other) = (owner(4, 1), owner(4, 2), owner(5, 3));
    let pressed = key(Some(PAIR), None);
    let mut held = Attempts::default();
    assert!(held.reserve(&pressed, first));
    assert!(held.holds(&pressed, first));
    for elsewhere in [reopened, other] {
        assert!(!held.holds(&pressed, elsewhere), "{elsewhere:?} holds");
        assert!(!held.reserve(&pressed, elsewhere), "{elsewhere:?} pressed");
    }
    for pairing in [None, Some(PAIR)] {
        assert!(!held.allows(&key(pairing, None)), "{pairing:?}");
        assert!(!held.declines(&key(pairing, None)), "{pairing:?}");
    }
    // Another opening of the same window, or another window, can't let it
    // go, nor hand it on.
    for elsewhere in [reopened, other] {
        held.release(&pressed, elsewhere);
        assert!(!held.hand_on(&pressed, elsewhere), "{elsewhere:?}");
        assert!(held.holds(&pressed, first), "{elsewhere:?}");
    }
    // Never handed to the link: free again, for a new press.
    held.release(&pressed, first);
    assert!(held.allows(&pressed) && held.declines(&key(None, None)));
    // Handed to the link: held for good, whatever window or opening asks.
    assert!(held.reserve(&pressed, other));
    assert!(held.hand_on(&pressed, other));
    assert!(!held.hand_on(&pressed, other), "handed on once");
    held.release(&pressed, other);
    assert!(!held.allows(&pressed), "rearmed after it was handed on");
    assert!(!held.reserve(&pressed, first));
    assert!(!held.declines(&key(None, None)));
    assert!(!held.declines(&pressed));
    // Spelling the first round as an explicit zero names the same filing
    // to hold against, under the pairing or without it.
    for respelled in [key(Some(PAIR), Some(0)), key(None, Some(0))] {
        assert!(!held.allows(&respelled), "{respelled:?}");
        assert!(!held.declines(&respelled), "{respelled:?}");
        assert!(!held.reserve(&respelled, first), "{respelled:?}");
    }
    for unrelated in [
        key(Some(PAIR), Some(1)),
        AttemptKey::new(F, Some(PAIR), "el_2", None),
        AttemptKey::new(OTHER, Some(PAIR), "el_1", None),
    ] {
        assert!(held.allows(&unrelated), "{unrelated:?}");
        assert!(held.declines(&unrelated), "{unrelated:?}");
    }
    // Held under an explicit zero, the omitted round can't start one.
    let mut held = Attempts::default();
    assert!(held.reserve(&key(Some(PAIR), Some(0)), first));
    assert!(!held.reserve(&pressed, other));
    assert!(!held.declines(&key(None, None)));
    // A Decline held while the pairing wasn't known bars every pairing's
    // Allow of the same filing, whichever way its first round is spelled,
    // and one held under the pairing does too.
    for declined in [key(None, None), key(None, Some(0)), pressed.clone()] {
        let mut held = Attempts::default();
        assert!(held.decline(&declined));
        assert!(!held.reserve(&pressed, first), "{declined:?}");
        assert!(
            !held.reserve(&key(Some(PAIR), Some(0)), first),
            "{declined:?}"
        );
        assert!(
            held.reserve(&key(Some(PAIR), Some(1)), first),
            "{declined:?}"
        );
    }
}

/// The key store's signature over one issued envelope, recorded.
struct RecordedSigner {
    key: SigningKey,
    signed: std::sync::Mutex<Vec<Vec<u8>>>,
}

impl super::Signer for RecordedSigner {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError> {
        self.signed.lock().unwrap().push(input.as_bytes().to_vec());
        Ok(sign(&self.key, input.as_bytes()))
    }
}

/// An issued envelope goes to one check of the person, once: its bytes,
/// unchanged, are what the key store signs, and that signature checks.
#[test]
fn an_issued_envelope_goes_to_one_check_of_the_person_only() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let drawn = case.review();
    let mut issued = issued(&drawn);
    let job = issued.signing_job().expect("one signing job");
    assert!(issued.signing_job().is_none(), "a second signing job");
    let signer = RecordedSigner {
        key: case.signer.clone(),
        signed: Default::default(),
    };
    let signature = job.run(&signer).unwrap();
    assert_eq!(
        *signer.signed.lock().unwrap(),
        [issued.bytes_to_sign().to_vec()]
    );
    assert!(issued.verify(Some(&drawn), &signature, NOW).is_ok());
}
