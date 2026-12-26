//! Tests of `crate::approval_registration::local` that need a page: its words, rows or controls.

use crate::approval_registration::local::LocalAction;
use crate::approval_registration::local::LocalState;
use crate::approval_registration::local::LocalTarget;
use crate::approval_registration::local::PreparedLocal;
use crate::approval_registration::setup_operation;
use crate::approval_registration::*;
use crate::gate::Gate;
use crate::gate::Press;
use crate::panes::settings::shared::RegistrationIdentity;
use crate::panes::settings::shared::RegistrationObservation;
use crate::wire::Op;
use crate::wire::paired_approval::local::LocalRegistration;
use crate::wire::paired_approval::local::LocalStatus;
use crate::wire::paired_approval::local::decode_local_register;
use crate::wire::paired_approval::local::decode_local_status;
use crate::wire::paired_approval::registration::ApprovalPublicKey;
use crate::wire::paired_approval::registration::ConfirmRefusal;
use crate::wire::paired_approval::registration::RemoveReply;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use serde_json::json;
use std::time::Instant;

const A: &str = "first";

const STATIC: &str = "5dfedd3b6bd47f6fa28ee15d969d5bb0ea53774d488bdaf9df1c6e0124b3ef22";

const PAIR: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1";

fn pairing(computer: &str) -> Pairing {
    Pairing {
        computer: computer.into(),
        remote_static_key: if computer == A {
            STATIC
        } else {
            "another-static-key"
        }
        .into(),
        pairing_id: PAIR.into(),
        device_key: [6; 32],
    }
}

fn start(rules: &mut Rules, computer: &str, now: Instant) -> Option<Action> {
    let prepared = rules.prepare_setup(computer)?;
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let action = rules.start_setup(prepared, &mut gate, now).unwrap();
    // A second use cannot authorize setup even if setup has already finished.
    assert!(
        gate.consume(&setup_operation(&pairing(computer), &rules.keys), now)
            .is_err()
    );
    action
}

fn read(action: Option<Action>) -> Ticket {
    match action {
        Some(Action::ReadStatus(ticket, plan)) => {
            assert_eq!(plan.target_fingerprint(), ticket.computer);
            assert_eq!(
                plan.for_test_connection(Some(&ticket.computer)).unwrap().0,
                Op::CallosumConsentKeyStatus
            );
            ticket
        }
        _ => panic!("expected one status read and no write"),
    }
}

fn key(action: Option<Action>, kind: KeyKind, step: KeyAction) -> Ticket {
    match action {
        Some(Action::Key(ticket, got_kind, got_step)) => {
            assert_eq!((got_kind, got_step), (kind, step));
            ticket
        }
        _ => panic!("expected one local key operation and no write"),
    }
}

/// A constructed local inventory identifier for this computer.
const HERE: &str = "c0ffee11d2a94b7e";

/// The recorded P-256 key's fingerprint, and the recorded RSA key's.
pub(super) const P256_SHA: &str =
    "550baec2e009d8c4ba938306605e9c55657d613e13ee25e208736c90567b6d88";

fn case(name: &str) -> Value {
    let cases: Value =
        serde_json::from_str(fixture!("local-approval-key-v1.3/cases.json")).unwrap();
    cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no recorded case {name}"))
}

fn recorded_key(name: &str) -> ApprovalKey {
    let bytes = URL_SAFE_NO_PAD
        .decode(
            case(name)["request"]["params"]["public_key_b64url"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
    let public = match <&[u8; 65]>::try_from(bytes.as_slice()) {
        Ok(point) => ApprovalPublicKey::P256(point),
        Err(_) => ApprovalPublicKey::Rsa(&bytes),
    };
    ApprovalKey::from_public(public).unwrap()
}

/// This desktop's approval key: the recorded P-256 key.
pub(super) fn ours() -> ApprovalKey {
    recorded_key("register")
}

pub(super) fn recorded_reply(name: &str) -> Vec<u8> {
    serde_json::to_vec(&case(name)["reply"]).unwrap()
}

pub(super) fn status(bytes: &[u8]) -> Result<LocalStatus, Failure<ConfirmRefusal>> {
    decode_local_status(bytes).map_err(Failure::from)
}

pub(super) fn registered(bytes: &[u8]) -> Result<LocalRegistration, Failure<ConfirmRefusal>> {
    decode_local_register(bytes).map_err(Failure::from)
}

/// A constructed status naming `fingerprint`, the shape the recorded
/// `status` case has.
pub(super) fn registered_status(fingerprint: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "registered": true,
        "fingerprint": fingerprint,
        "registered_at_ms": 100,
    }))
    .unwrap()
}

pub(super) fn absent() -> Vec<u8> {
    recorded_reply("status_absent")
}

pub(super) fn here(epoch: u64) -> LocalTarget {
    LocalTarget {
        computer: HERE.into(),
        epoch,
    }
}

fn keys(approval: Slot<ApprovalKey>) -> Keys {
    Keys {
        approval,
        deposit: Slot::Missing,
    }
}

/// Rules for this computer alone, with no pairings, over connection epoch 1.
pub(super) fn local_rules(approval: Slot<ApprovalKey>) -> Rules {
    let mut rules = Rules::new(keys(approval));
    rules.observe_local_target(Some(here(1)));
    rules.observe_local_check(true);
    rules
}

pub(super) fn local_read(action: Option<LocalAction>) -> Ticket {
    match action {
        Some(LocalAction::Status(ticket, plan)) => {
            let (op, params) = plan.for_test_connection(None).unwrap();
            assert_eq!(op, Op::CallosumLocalApprovalKeyStatus);
            assert_eq!(params, &json!({}));
            assert!(plan.for_test_connection(Some(HERE)).is_err());
            assert_eq!(ticket.computer(), HERE);
            ticket
        }
        _ => panic!("expected one local status read and no write"),
    }
}

pub(super) fn local_register(action: Option<LocalAction>) -> (Ticket, Value) {
    match action {
        Some(LocalAction::Register(ticket, plan)) => {
            let (op, params) = plan.for_test_connection(None).unwrap();
            assert_eq!(op, Op::CallosumLocalApprovalKeyRegister);
            assert!(plan.for_test_connection(Some(HERE)).is_err());
            // It asks the person first, which may take 290 seconds.
            assert_eq!(plan.options().timeout.as_secs(), 300);
            (ticket, params.clone())
        }
        _ => panic!("expected one local registration"),
    }
}

fn local_remove(action: Option<LocalAction>) -> Ticket {
    match action {
        Some(LocalAction::Remove(ticket, plan)) => {
            let (op, params) = plan.for_test_connection(None).unwrap();
            assert_eq!(op, Op::CallosumLocalApprovalKeyRemove);
            assert_eq!(params, &json!({}));
            ticket
        }
        _ => panic!("expected one local removal"),
    }
}

pub(super) fn local_key(action: Option<LocalAction>, step: KeyAction) -> Ticket {
    match action {
        Some(LocalAction::Key(ticket, got)) => {
            assert_eq!(got, step);
            ticket
        }
        _ => panic!("expected one key action and no write"),
    }
}

/// One background read, answered with `reply`.
pub(super) fn answer(rules: &mut Rules, reply: &[u8]) {
    let ticket = local_read(rules.read_local_status());
    rules.local_status_finished(&ticket, status(reply));
}

/// A direct press on the drawn control, authorized for what it showed.
fn press(
    rules: &mut Rules,
    prepared: PreparedLocal,
    now: Instant,
) -> Result<LocalAction, SetupError> {
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    rules.start_local(prepared, &mut gate, now)
}

pub(super) fn set_up(rules: &mut Rules, now: Instant) -> Option<LocalAction> {
    let prepared = rules.prepare_local_setup().expect("Set up is offered");
    Some(press(rules, prepared, now).unwrap())
}

pub(super) fn turn_off(rules: &mut Rules, now: Instant) -> Ticket {
    let prepared = rules.prepare_local_turn_off().expect("Turn off is offered");
    local_remove(Some(press(rules, prepared, now).unwrap()))
}

/// This computer with this desktop's key registered, as a fresh read said.
fn on() -> Rules {
    let mut rules = local_rules(Slot::Found(ours()));
    answer(&mut rules, &registered_status(P256_SHA));
    assert_eq!(rules.local_state(), Some(LocalState::On));
    rules
}

const MACHINE: &str = "0123456789abcdef0123456789abcdef";

fn evidence_read(
    rules: &mut Rules,
    frozen: &RegistrationIdentity,
    pending: fn(RegistrationObservation<'_>) -> bool,
) -> Ticket {
    let read = local_read(rules.read_local_status());
    assert!(pending(frozen.observe(rules, MACHINE)));
    assert!(rules.local_evidence().read_pending);
    read
}

fn unavailable(observation: RegistrationObservation<'_>) -> bool {
    matches!(observation, RegistrationObservation::Unavailable)
}

fn replaced(observation: RegistrationObservation<'_>) -> bool {
    matches!(observation, RegistrationObservation::Replaced)
}

#[test]
fn evidence_reports_local_work_and_failed_reads_after_a_write() {
    let mut rules = on();
    let frozen = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    let remove = turn_off(&mut rules, Instant::now());
    assert!(unavailable(frozen.observe(&rules, MACHINE)));
    let evidence = rules.local_evidence();
    assert!(evidence.local_work_pending);
    assert_eq!(evidence.state, Some(LocalState::TurningOff));
    assert!(matches!(
        evidence.registration,
        Some(LocalStatus::Registered(registration)) if registration.fingerprint == P256_SHA
    ));

    let read = local_read(rules.local_remove_finished(&remove, Ok(RemoveReply::Removed)));
    assert!(unavailable(frozen.observe(&rules, MACHINE)));
    let evidence = rules.local_evidence();
    assert!(!evidence.local_work_pending);
    assert!(evidence.read_pending);
    assert!(!evidence.last_read_failed);
    assert!(matches!(
        evidence.registration,
        Some(LocalStatus::Registered(registration)) if registration.fingerprint == P256_SHA
    ));
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    assert!(unavailable(frozen.observe(&rules, MACHINE)));
    let evidence = rules.local_evidence();
    assert_eq!(evidence.state, Some(LocalState::Unconfirmed));
    assert!(evidence.last_read_failed);
    assert!(!evidence.read_pending);
    assert!(evidence.registration.is_none());

    let failed = read;
    let read = evidence_read(&mut rules, &frozen, unavailable);
    rules.local_status_finished(&failed, status(&absent()));
    assert!(unavailable(frozen.observe(&rules, MACHINE)));
    assert!(rules.local_evidence().last_read_failed);
    assert!(rules.local_evidence().registration.is_none());
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));
    assert!(!rules.local_evidence().last_read_failed);
}

#[test]
fn evidence_keeps_a_contrary_read_until_the_follow_up_answers() {
    let mut rules = on();
    let frozen = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    let read = evidence_read(&mut rules, &frozen, unavailable);
    rules.local_status_finished(&read, status(&absent()));
    assert!(replaced(frozen.observe(&rules, MACHINE)));

    let now = Instant::now();
    let (register, _) = local_register(set_up(&mut rules, now));
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    let reply = registered(&recorded_reply("register"));
    let read = local_read(rules.local_register_finished(&register, reply, now));
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    let evidence = rules.local_evidence();
    assert!(matches!(
        evidence.registration,
        Some(LocalStatus::Absent { .. })
    ));
    assert!(evidence.read_pending);

    rules.local_status_finished(&read, Err(Failure::Unreachable));
    assert!(unavailable(frozen.observe(&rules, MACHINE)));
    assert!(rules.local_evidence().last_read_failed);
    assert!(rules.local_evidence().registration.is_none());
    let read = evidence_read(&mut rules, &frozen, unavailable);
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));
    assert!(!rules.local_evidence().last_read_failed);
}

#[test]
fn evidence_reports_local_key_work_and_challenge_without_masking_absence() {
    let mut rules = on();
    let frozen = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    let read = evidence_read(&mut rules, &frozen, unavailable);
    rules.local_status_finished(&read, status(&absent()));
    assert!(replaced(frozen.observe(&rules, MACHINE)));

    rules.observe_keys(keys(Slot::Missing));
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    let now = Instant::now();
    let make = local_key(set_up(&mut rules, now), KeyAction::MakeIfAbsent);
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    assert!(rules.local_evidence().local_work_pending);
    rules.observe_keys(keys(Slot::Found(ours())));
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    let (register, _) =
        local_register(rules.local_key_finished(&make, Ok(MadeKey::Approval(ours()))));
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    assert!(rules.local_evidence().local_work_pending);

    let reply = registered(&recorded_reply("typed_challenge"));
    assert!(
        rules
            .local_register_finished(&register, reply, now)
            .is_none()
    );
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    let evidence = rules.local_evidence();
    assert!(evidence.challenge_pending);
    assert!(!evidence.local_work_pending);
    assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_none());
    assert!(rules.cancel_local_confirmation(&register));
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    assert!(!rules.local_evidence().challenge_pending);
}

#[test]
fn evidence_blocks_both_queued_and_running_deletion() {
    for running in [false, true] {
        let mut rules = on();
        let frozen = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
        let read = evidence_read(&mut rules, &frozen, unavailable);
        rules.local_status_finished(&read, status(&absent()));
        assert!(replaced(frozen.observe(&rules, MACHINE)));
        let cleanup = rules.queue_cleanup([]).expect("nothing uses the keys");
        assert!(replaced(frozen.observe(&rules, MACHINE)));
        assert!(rules.local_evidence().deletion_pending);
        assert!(!rules.deleting());
        if running {
            assert!(rules.begin_cleanup(&cleanup, []).is_some());
            assert!(replaced(frozen.observe(&rules, MACHINE)));
            assert!(rules.local_evidence().deletion_pending);
            assert!(rules.deleting());
        }

        let read = evidence_read(&mut rules, &frozen, replaced);
        rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
        assert!(
            unavailable(frozen.observe(&rules, MACHINE)),
            "deletion running: {running}"
        );
        assert_eq!(rules.local_evidence().state, Some(LocalState::On));
        assert!(rules.local_evidence().deletion_pending);
        if running {
            rules.cleanup_finished(&cleanup, keys(Slot::Found(ours())));
        } else {
            assert!(rules.begin_cleanup(&cleanup, []).is_none());
        }
        assert!(matches!(
            frozen.observe(&rules, MACHINE),
            RegistrationObservation::Eligible(_)
        ));
        assert!(!rules.local_evidence().deletion_pending);
    }
}

#[test]
fn evidence_blocks_paired_approval_key_work_but_not_deposit_work_or_a_read() {
    let now = Instant::now();
    let mut rules = on();
    let frozen = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    rules.pair(pairing(A));
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));

    let deposit = key(
        start(&mut rules, A, now),
        KeyKind::Deposit,
        KeyAction::MakeIfAbsent,
    );
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));
    assert!(!rules.local_evidence().paired_approval_work_pending);
    rules.cancel(&deposit);
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));

    let read = read(rules.read_status(A));
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));
    assert!(!rules.local_evidence().paired_approval_work_pending);
    rules.cancel(&read);
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));

    rules.observe_keys(keys(Slot::Missing));
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    let approval = key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::MakeIfAbsent,
    );
    assert!(replaced(frozen.observe(&rules, MACHINE)));
    assert!(rules.local_evidence().paired_approval_work_pending);
    rules.observe_keys(keys(Slot::Found(ours())));
    assert!(unavailable(frozen.observe(&rules, MACHINE)));
    assert!(rules.local_evidence().paired_approval_work_pending);
    assert_eq!(rules.local_evidence().state, Some(LocalState::On));
    let version = rules.local_evidence().version;
    rules.cancel(&approval);
    assert!(matches!(
        frozen.observe(&rules, MACHINE),
        RegistrationObservation::Eligible(_)
    ));
    assert!(!rules.local_evidence().paired_approval_work_pending);
    assert_eq!(rules.local_evidence().version, version);
}
