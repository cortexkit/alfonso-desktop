use super::*;
use crate::{gate::Press, wire::Op};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;

mod after_pairing;
mod first_allow;
mod lifetime;
mod local;
mod permission;
mod rsa;
mod vault_kept;

const A: &str = "first";
const B: &str = "other";
const DEVICE: &str = "99428f8b20c25e950740451df43b4ace";
const STATIC: &str = "5dfedd3b6bd47f6fa28ee15d969d5bb0ea53774d488bdaf9df1c6e0124b3ef22";
const PAIR: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1";
const APPROVAL_SHA: &str = "16ae88b8403de2b42369857421e7ad43491657651fc1af301c8cc9a5b74a27d6";
const DEPOSIT_SHA: &str = "8c0cc17a04942cc4f8e0fe0b302606d3108860c126428ba2ceeb5f9ed41c2b05";
const DEPOSIT: [u8; 32] = [9; 32];

fn sample() -> Value {
    serde_json::from_str(fixture!("callosum-desktop-approver-v1.1/cases.json")).unwrap()
}

fn approval() -> ApprovalKey {
    let bytes = STANDARD
        .decode(
            sample()["target"]["frames"][0]["approval_key"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
    ApprovalKey::from_public(ApprovalPublicKey::P256(&bytes.try_into().unwrap())).unwrap()
}

fn alternate_approval() -> ApprovalKey {
    let mut synthetic = [42; 65];
    synthetic[0] = 4;
    ApprovalKey::from_public(ApprovalPublicKey::P256(&synthetic)).unwrap()
}

fn found() -> Keys {
    Keys {
        approval: Slot::Found(approval()),
        deposit: Slot::Found(DEPOSIT),
    }
}

#[test]
fn computers_vault_retry_sends_only_registration_and_rejects_a_stale_press() {
    let now = Instant::now();
    let mut rules = rules(found());
    rules.observe_status(A, &StatusReply::Registered(facts(A, APPROVAL_SHA)));
    rules.records.get_mut(A).unwrap().vault = Vault::OutcomeUnknown;
    let pressed = rules.prepare_vault_retry(A).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(pressed.operation(), Press::Direct, now)
        .unwrap();
    let Some(Action::RegisterWithVault(ticket, plan)) =
        rules.start_setup(pressed.clone(), &mut gate, now).unwrap()
    else {
        panic!("the press must only ask the vault to register the existing keys");
    };
    assert_vault_params(&plan, A, &approval(), DEPOSIT);
    let _ = rules.vault_finished(&ticket, Err(Failure::Refused(PhoneKeysRefusal::VaultHeld)));
    assert!(rules.prepare_vault_retry(A).is_none());
    let mut gate = Gate::settled(now);
    gate.authorize(pressed.operation(), Press::Direct, now)
        .unwrap();
    assert!(matches!(
        rules.start_setup(pressed, &mut gate, now),
        Err(SetupError::Stale)
    ));
}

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

fn rules(keys: Keys) -> Rules {
    let mut rules = Rules::new(keys);
    rules.pair(pairing(A));
    rules.pair(pairing(B));
    rules
}

/// A status read's answer that says nothing about permission approvals, as
/// a reply without the eligibility fields decodes.
fn observed(
    reply: Result<StatusReply, Failure<StatusRefusal>>,
) -> Result<StatusObservation, Failure<StatusRefusal>> {
    reply.map(|reply| StatusObservation {
        reply,
        eligibility: wire::Eligibility::Unverified,
    })
}

fn facts(computer: &str, fingerprint: &str) -> RegisteredFacts {
    RegisteredFacts {
        pairing: PairingFacts {
            computer: pairing(computer).remote_static_key,
            pairing_id: PAIR.into(),
            device_fingerprint: DEVICE.into(),
        },
        approval_key_fingerprint: fingerprint.into(),
    }
}

fn sampled_registered() -> ConfirmReply {
    wire::decode_confirm(&serde_json::to_vec(&sample()["local_replies"][10]).unwrap()).unwrap()
}

fn confirmation_needed() -> ConfirmRefusal {
    match wire::decode_confirm(&serde_json::to_vec(&sample()["local_replies"][9]).unwrap()) {
        Err(ReplyError::Refused(refused)) => refused,
        _ => panic!("expected a typed challenge"),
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

fn confirm(action: Option<Action>) -> (Ticket, Plan) {
    match action {
        Some(Action::Confirm(ticket, plan)) => (ticket, plan),
        _ => panic!("expected exactly one confirm"),
    }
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

fn vault(action: Option<Action>) -> (Ticket, Plan) {
    match action {
        Some(Action::RegisterWithVault(ticket, plan)) => (ticket, plan),
        _ => panic!("expected one vault write without a confirm"),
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

fn finish_confirm(rules: &mut Rules, ticket: &Ticket, now: Instant) -> (Ticket, Plan) {
    let fingerprint = hex::encode(rules.keys.approval.found().unwrap().fingerprint());
    vault(rules.confirm_finished(
        ticket,
        Ok(ConfirmReply::Registered(facts(
            &ticket.computer,
            &fingerprint,
        ))),
        now,
    ))
}

fn begin_vault(rules: &mut Rules, computer: &str, now: Instant) -> Ticket {
    let (ticket, _) = confirm(start(rules, computer, now));
    finish_confirm(rules, &ticket, now).0
}

/// Set `computer` up through the vault, and answer set-up's read for
/// permissions that follows with this desktop's key registered there.
fn ready(rules: &mut Rules, computer: &str, now: Instant) {
    let ticket = begin_vault(rules, computer, now);
    let check = read(rules.vault_finished(&ticket, Ok(PhoneKeysReply::Stored)));
    let fingerprint = hex::encode(rules.keys.approval.found().unwrap().fingerprint());
    let registered = StatusReply::Registered(facts(computer, &fingerprint));
    assert!(
        rules
            .status_finished(&check, observed(Ok(registered)))
            .is_none()
    );
}

fn assert_confirm_params(plan: &Plan, computer: &str, expected: &ApprovalKey) {
    let (op, params) = plan.for_test_connection(None).unwrap();
    assert_eq!(op, Op::CallosumApprovalKeyConfirm);
    assert_eq!(plan.target_fingerprint(), computer);
    assert_eq!(params["computer"], computer);
    assert_eq!(
        params["device_key"],
        hex::encode(pairing(computer).device_key)
    );
    assert_eq!(params["approval_key"], STANDARD.encode(expected.public()));
}

fn assert_vault_params(plan: &Plan, computer: &str, approval: &ApprovalKey, deposit: [u8; 32]) {
    let (op, params) = plan.for_test_connection(Some(computer)).unwrap();
    assert_eq!(op, Op::VaultPhoneKeysRegister);
    assert_eq!(params["approval_pub"], hex::encode(approval.public()));
    assert_eq!(params["deposit_pub"], hex::encode(deposit));
    assert!(plan.for_test_connection(None).is_err());
    assert!(plan.for_test_connection(Some("wrong")).is_err());
}

#[test]
fn setup_gate_choice_names_exact_keys_and_pairing() {
    let now = Instant::now();
    let present = found();
    let operation = setup_operation(
        &Pairing {
            computer: "é".into(),
            pairing_id: ":1".into(),
            ..pairing(A)
        },
        &present,
    );
    assert_eq!(operation.target, "2:é2::1");
    assert_eq!(
        operation.choice,
        format!("64:{APPROVAL_SHA}64:{DEPOSIT_SHA}")
    );
    for (approval, deposit, choice) in [
        (Slot::Missing, Slot::Missing, "7:new key7:new key".into()),
        (
            Slot::HalfMade(Some([3; 32])),
            Slot::Found(DEPOSIT),
            format!("7:new key64:{DEPOSIT_SHA}"),
        ),
        (
            Slot::Found(approval()),
            Slot::HalfMade(None),
            format!("64:{APPROVAL_SHA}7:new key"),
        ),
    ] {
        assert_eq!(
            setup_operation(&pairing(A), &Keys { approval, deposit }).choice,
            choice
        );
    }
    assert_ne!(components(["a", "bc"]), components(["ab", "c"]));
    let mut rules = rules(present);
    let mut gate = Gate::settled(now);
    let prepared = rules.prepare_setup(A).unwrap();
    assert!(matches!(
        rules.start_setup(prepared, &mut gate, now),
        Err(SetupError::Gate(_))
    ));
    let prepared = rules.prepare_setup(A).unwrap();
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    rules.observe_keys(Keys {
        deposit: Slot::Found([8; 32]),
        ..found()
    });
    assert!(matches!(
        rules.start_setup(prepared, &mut gate, now),
        Err(SetupError::Gate(_))
    ));
    assert!(rules.records[A].pending.is_none());
    assert!(matches!(
        ApprovalKey::from_public(ApprovalPublicKey::Rsa(&[0; 8])),
        Err(wire::BuildError::NotWindowsRsaSpki)
    ));
}

#[test]
fn setup_press_makes_only_missing_keys_and_uses_stored_result() {
    let now = Instant::now();
    for (row, initial_ready, approval_gone, deposit_gone) in [
        ("first setup", false, true, true),
        ("approval gone", true, true, false),
        ("deposit gone", true, false, true),
    ] {
        let mut rules = rules(found());
        if initial_ready {
            ready(&mut rules, A, now);
            ready(&mut rules, B, now);
        }
        rules.observe_keys(Keys {
            approval: if approval_gone {
                Slot::Missing
            } else {
                Slot::Found(approval())
            },
            deposit: if deposit_gone {
                Slot::Missing
            } else {
                Slot::Found(DEPOSIT)
            },
        });
        for computer in [A, B] {
            assert_eq!(rules.step(computer), Step::MakeKey, "{row}");
            assert_eq!(
                rules.presence_binding(computer).is_some(),
                !approval_gone,
                "{row}"
            );
            assert_eq!(rules.vault(computer), Some(&Vault::None), "{row}");
        }
        let mut action = start(&mut rules, A, now);
        let stored_approval = if approval_gone {
            let ticket = key(action, KeyKind::Approval, KeyAction::MakeIfAbsent);
            let stored = alternate_approval();
            action = rules.key_finished(&ticket, Ok(MadeKey::Approval(stored.clone())));
            stored
        } else {
            approval()
        };
        let stored_deposit = if deposit_gone {
            let ticket = key(action, KeyKind::Deposit, KeyAction::MakeIfAbsent);
            action = rules.key_finished(&ticket, Ok(MadeKey::Deposit([8; 32])));
            [8; 32]
        } else {
            DEPOSIT
        };
        let (_, plan) = if approval_gone {
            let (ticket, plan) = confirm(action);
            assert_confirm_params(&plan, A, &stored_approval);
            finish_confirm(&mut rules, &ticket, now)
        } else {
            vault(action)
        };
        assert_vault_params(&plan, A, &stored_approval, stored_deposit);
        if initial_ready {
            if approval_gone {
                let (_, plan) = confirm(start(&mut rules, B, now));
                assert_confirm_params(&plan, B, &stored_approval);
            } else {
                let (_, plan) = vault(start(&mut rules, B, now));
                assert_vault_params(&plan, B, &stored_approval, stored_deposit);
            }
        }
    }
}

#[test]
fn simultaneous_makes_bind_one_stored_key_and_late_results_do_not_write() {
    let now = Instant::now();
    for row in [
        "overlap",
        "re-paired",
        "cancelled",
        "replaced",
        "store failed",
    ] {
        let mut rules = rules(Keys {
            approval: Slot::Missing,
            ..found()
        });
        let a = key(
            start(&mut rules, A, now),
            KeyKind::Approval,
            KeyAction::MakeIfAbsent,
        );
        match row {
            "overlap" => {
                let b = key(
                    start(&mut rules, B, now),
                    KeyKind::Approval,
                    KeyAction::MakeIfAbsent,
                );
                for (computer, ticket) in [(B, b), (A, a)] {
                    let (_, plan) =
                        confirm(rules.key_finished(&ticket, Ok(MadeKey::Approval(approval()))));
                    assert_confirm_params(&plan, computer, &approval());
                }
                continue;
            }
            "re-paired" => rules.pair(Pairing {
                pairing_id: "replacement".into(),
                ..pairing(A)
            }),
            "cancelled" => rules.cancel(&a),
            "replaced" => rules.observe_keys(Keys {
                approval: Slot::Found(alternate_approval()),
                ..found()
            }),
            "store failed" => {
                assert!(rules.key_finished(&a, Err(KeyFailure::Backend)).is_none());
                assert_eq!(rules.setup_failure(A), Some(KeyFailure::Backend));
            }
            _ => unreachable!(),
        }
        assert!(
            rules
                .key_finished(&a, Ok(MadeKey::Approval(approval())))
                .is_none(),
            "{row}"
        );
        assert!(rules.last_known_facts(A).is_none(), "{row}");
        assert!(rules.records[A].pending.is_none(), "{row}");
    }

    let mut rules = rules(Keys {
        approval: Slot::Missing,
        deposit: Slot::Missing,
    });
    let approval_make = key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::MakeIfAbsent,
    );
    let deposit_make = key(
        rules.key_finished(&approval_make, Ok(MadeKey::Approval(approval()))),
        KeyKind::Deposit,
        KeyAction::MakeIfAbsent,
    );
    rules.observe_keys(Keys {
        approval: Slot::Found(alternate_approval()),
        deposit: Slot::Missing,
    });
    assert!(
        rules
            .key_finished(&deposit_make, Ok(MadeKey::Deposit(DEPOSIT)))
            .is_none(),
        "replacement between make and confirm"
    );
}

#[test]
fn only_unnamed_half_made_slots_can_be_deleted_and_made() {
    let now = Instant::now();
    for kind in [KeyKind::Approval, KeyKind::Deposit] {
        for public in [None, Some([17; 32])] {
            let mut keys = found();
            let stored = match kind {
                KeyKind::Approval => {
                    keys.approval = Slot::HalfMade(public);
                    MadeKey::Approval(approval())
                }
                KeyKind::Deposit => {
                    keys.deposit = Slot::HalfMade(public);
                    MadeKey::Deposit(DEPOSIT)
                }
            };
            let mut rules = rules(keys);
            // Nothing but A's own set-up may rely on the half-made key: the
            // other paired computer and this computer's own Connected
            // Devices both said afresh that they hold none.
            none_there(&mut rules, B);
            absent_here(&mut rules);
            let ticket = key(
                start(&mut rules, A, now),
                kind,
                KeyAction::RepairHalfMade(public),
            );
            // The one repair intent is the adapter's single delete and make transaction.
            let (next, plan) = confirm(rules.key_finished(&ticket, Ok(stored)));
            assert_confirm_params(&plan, A, &approval());
            assert_ne!(next.number, ticket.number);
        }

        let mut saved = rules(found());
        ready(&mut saved, B, now);
        let snap = saved.snapshot(B).unwrap();
        let mut keys = found();
        match kind {
            KeyKind::Approval => keys.approval = Slot::HalfMade(Some(approval().fingerprint())),
            KeyKind::Deposit => keys.deposit = Slot::HalfMade(Some(fingerprint(&DEPOSIT))),
        }
        let mut rules = Rules::new(keys);
        rules.pair(pairing(A));
        rules.restore(pairing(B), snap);
        assert_eq!(rules.connected_devices(B), Some(ConnectedDevices::Unknown));
        let prepared = rules.prepare_setup(A).unwrap();
        let mut gate = Gate::settled(now);
        gate.authorize(prepared.operation(), Press::Direct, now)
            .unwrap();
        assert!(matches!(
            rules.start_setup(prepared, &mut gate, now),
            Err(SetupError::Key(KeyFailure::Backend))
        ));
        assert_eq!(rules.setup_failure(A), Some(KeyFailure::Backend));
        assert!(
            rules.records[A].pending.is_none(),
            "named half-slot emitted a repair or write"
        );
    }
}

#[test]
fn typed_continuation_is_single_use_same_params_and_expires() {
    let now = Instant::now();
    for row in [
        "valid",
        "expired",
        "changed params",
        "re-paired",
        "changed approval",
        "changed deposit",
    ] {
        let mut rules = rules(found());
        let (ticket, original) = confirm(start(&mut rules, A, now));
        assert!(
            rules
                .confirm_finished(&ticket, Err(Failure::Refused(confirmation_needed())), now)
                .is_none()
        );
        assert_eq!(
            rules.connected_devices(A),
            Some(ConnectedDevices::TypedConfirmationNeeded)
        );
        assert_eq!(rules.step(A), Step::ConfirmWithToken);
        let prepared = rules.prepare_setup(A).unwrap();
        let replay = rules.prepare_setup(A).unwrap();
        let when = match row {
            "expired" => now + Duration::from_secs(120),
            "changed params" => {
                rules.pair(Pairing {
                    device_key: [17; 32],
                    ..pairing(A)
                });
                now
            }
            "re-paired" => {
                rules.pair(Pairing {
                    pairing_id: "new".into(),
                    ..pairing(A)
                });
                now
            }
            "changed approval" => {
                rules.observe_keys(Keys {
                    approval: Slot::Found(alternate_approval()),
                    ..found()
                });
                now
            }
            "changed deposit" => {
                rules.observe_keys(Keys {
                    deposit: Slot::Found([5; 32]),
                    ..found()
                });
                now
            }
            _ => now + Duration::from_secs(119),
        };
        let mut gate = Gate::settled(when);
        gate.authorize(prepared.operation(), Press::Direct, when)
            .unwrap();
        let next = rules.start_setup(prepared, &mut gate, when);
        if row != "valid" {
            assert!(next.is_err(), "{row}");
            assert_eq!(
                rules.connected_devices(A),
                Some(ConnectedDevices::NotRegistered),
                "{row}"
            );
            assert!(rules.records[A].pending.is_none(), "{row}");
            continue;
        }
        let (next, plan) = confirm(next.unwrap());
        let mut params = plan.for_test_connection(None).unwrap().1.clone();
        assert!(params.as_object_mut().unwrap().remove("confirm").is_some());
        assert_eq!(&params, original.for_test_connection(None).unwrap().1);
        let (vault_ticket, _) =
            vault(rules.confirm_finished(&next, Ok(sampled_registered()), when));
        let check = read(rules.vault_finished(
            &vault_ticket,
            Err(Failure::Refused(PhoneKeysRefusal::ApprovalKeyUnproven)),
        ));
        assert!(
            rules
                .status_finished(&check, Err(Failure::Unreachable))
                .is_none()
        );
        gate.authorize(replay.operation(), Press::Direct, when)
            .unwrap();
        assert!(matches!(
            rules.start_setup(replay, &mut gate, when),
            Err(SetupError::Stale)
        ));
        assert!(rules.records[A].pending.is_none());
    }
}

/// A receipt naming another pairing or key than the one submitted settles
/// that confirmation with nothing installed and nothing more sent, and a
/// fresh read is allowed straight away. Late answers for another computer's
/// or an older action settle nothing of the current one.
#[test]
fn stale_replies_cannot_advance_another_action() {
    let now = Instant::now();
    for facts in [
        facts(B, APPROVAL_SHA),
        facts(A, "old-key"),
        RegisteredFacts {
            pairing: PairingFacts {
                pairing_id: "old-pairing".into(),
                ..facts(A, APPROVAL_SHA).pairing
            },
            ..facts(A, APPROVAL_SHA)
        },
    ] {
        let mut rules = rules(found());
        let (a, _) = confirm(start(&mut rules, A, now));
        assert!(
            rules
                .confirm_finished(&a, Ok(ConfirmReply::Registered(facts)), now)
                .is_none(),
            "no vault write and no read follow a mismatched receipt"
        );
        assert_eq!(
            rules.connected_devices(A),
            Some(ConnectedDevices::ConfirmOutcomeUnknown)
        );
        assert!(rules.last_known_facts(A).is_none());
        assert!(rules.busy(A).is_none());
        assert_eq!(rules.permission(A), Some(Permission::SetupUnconfirmed));
        assert!(
            rules
                .confirm_finished(&a, Ok(sampled_registered()), now)
                .is_none(),
            "a settled confirmation takes no second answer"
        );
        assert!(rules.presence_binding(A).is_none());
        read(rules.read_status(A));
    }
    let mut rules = rules(found());
    let (a, _) = confirm(start(&mut rules, A, now));
    let (b, _) = confirm(start(&mut rules, B, now));
    let (old, _) = finish_confirm(&mut rules, &a, now);
    let (other, _) = finish_confirm(&mut rules, &b, now);
    let check = read(rules.vault_finished(&old, Err(Failure::Unreachable)));
    assert!(
        rules
            .status_finished(&check, Err(Failure::Unreachable))
            .is_none()
    );
    let (latest, _) = vault(start(&mut rules, A, now));
    assert!(
        rules
            .vault_finished(&old, Ok(PhoneKeysReply::Stored))
            .is_none()
    );
    assert_eq!(rules.vault(A), Some(&Vault::Registering));
    read(rules.vault_finished(&other, Ok(PhoneKeysReply::Stored)));
    assert_eq!(rules.vault(A), Some(&Vault::Registering));
    let check = read(rules.vault_finished(&latest, Ok(PhoneKeysReply::Stored)));
    assert!(
        rules
            .status_finished(&check, Err(Failure::Unreachable))
            .is_none()
    );
    let old = read(rules.read_status(A));
    rules.cancel(&old);
    let latest = read(rules.read_status(A));
    assert!(
        rules
            .status_finished(
                &old,
                observed(Ok(StatusReply::Registered(facts(A, "old-key"))))
            )
            .is_none()
    );
    assert_eq!(rules.busy(A), Some(Busy::Checking));
    assert!(
        rules
            .status_finished(
                &latest,
                observed(Ok(StatusReply::Registered(facts(B, APPROVAL_SHA))))
            )
            .is_none()
    );
    assert!(rules.vault_binding(A).is_some());
    assert!(
        rules.busy(A).is_none(),
        "the read for another pairing settled"
    );
    let latest = read(rules.read_status(A));
    assert!(
        rules
            .status_finished(
                &latest,
                observed(Ok(StatusReply::Registered(facts(A, APPROVAL_SHA))))
            )
            .is_none()
    );
    assert!(rules.vault_binding(A).is_some());
}

#[test]
fn confirm_transition_table() {
    let now = Instant::now();
    for reply in [
        sampled_registered(),
        ConfirmReply::AlreadyRegistered(facts(A, APPROVAL_SHA)),
        ConfirmReply::Replaced(facts(A, APPROVAL_SHA)),
    ] {
        let mut rules = rules(found());
        let (ticket, _) = confirm(start(&mut rules, A, now));
        let (_, plan) = vault(rules.confirm_finished(&ticket, Ok(reply), now));
        assert_eq!(
            rules.connected_devices(A),
            Some(ConnectedDevices::Registered)
        );
        assert_eq!(
            rules
                .presence_binding(A)
                .unwrap()
                .facts
                .pairing
                .device_fingerprint,
            DEVICE
        );
        assert_vault_params(&plan, A, &approval(), DEPOSIT);
    }
    use ConfirmReason as Reason;
    for (input, expected) in [
        (Failure::Unreachable, Failure::Unreachable),
        (Failure::Malformed, Failure::Malformed),
        (Failure::Cancelled, Failure::Cancelled),
        (
            Failure::Refused(ConfirmRefusal::AppOnly),
            Failure::Refused(Reason::AppOnly),
        ),
        (
            Failure::Refused(ConfirmRefusal::NotEnrolled),
            Failure::Refused(Reason::NotEnrolled),
        ),
        (
            Failure::Refused(ConfirmRefusal::NotPaired),
            Failure::Refused(Reason::NotPaired),
        ),
        (
            Failure::Refused(ConfirmRefusal::PeerUnreachable {
                retryable: Some(true),
            }),
            Failure::Refused(Reason::PeerUnreachable {
                retryable: Some(true),
            }),
        ),
        (
            Failure::Refused(ConfirmRefusal::BadRequest),
            Failure::Refused(Reason::BadRequest),
        ),
        (
            Failure::Refused(ConfirmRefusal::Busy),
            Failure::Refused(Reason::Busy),
        ),
        (
            Failure::Refused(ConfirmRefusal::ConfirmationRefused),
            Failure::Refused(Reason::ConfirmationRefused),
        ),
        (
            Failure::Refused(ConfirmRefusal::VouchRefused(VouchRefusal::NotAllowed)),
            Failure::Refused(Reason::VouchRefused(VouchRefusal::NotAllowed)),
        ),
        (
            Failure::Refused(ConfirmRefusal::VouchRefused(VouchRefusal::NotPaired)),
            Failure::Refused(Reason::VouchRefused(VouchRefusal::NotPaired)),
        ),
        (
            Failure::Refused(ConfirmRefusal::VouchRefused(VouchRefusal::BadKey)),
            Failure::Refused(Reason::VouchRefused(VouchRefusal::BadKey)),
        ),
        (
            Failure::Refused(ConfirmRefusal::VouchRefused(VouchRefusal::Unknown(
                "unproven".into(),
            ))),
            Failure::Refused(Reason::VouchRefused(VouchRefusal::Unknown(
                "unproven".into(),
            ))),
        ),
        (
            Failure::Refused(ConfirmRefusal::ConfirmationStale),
            Failure::Refused(Reason::ConfirmationStale),
        ),
        (
            Failure::Refused(ConfirmRefusal::Unknown("unproven".into())),
            Failure::Refused(Reason::Unknown("unproven".into())),
        ),
    ] {
        let mut rules = rules(found());
        ready(&mut rules, A, now);
        let known = rules.last_known_facts(A).cloned();
        let check = read(rules.read_status(A));
        assert!(
            rules
                .status_finished(
                    &check,
                    observed(Ok(StatusReply::Registered(facts(A, "different"))))
                )
                .is_none()
        );
        let (ticket, _) = confirm(start(&mut rules, A, now));
        assert!(rules.confirm_finished(&ticket, Err(input), now).is_none());
        assert_eq!(
            rules.connected_devices(A),
            Some(ConnectedDevices::Failed(DeviceFailure::Confirm(expected)))
        );
        assert_eq!(rules.last_known_facts(A), known.as_ref());
        assert_eq!(rules.step(A), Step::Nothing);
        assert!(rules.presence_binding(A).is_none());
        confirm(start(&mut rules, A, now));
    }
}

#[test]
fn status_transition_table_and_failed_read_retry_never_write() {
    let now = Instant::now();
    let statuses = [
        (
            Ok(StatusReply::Registered(facts(A, APPROVAL_SHA))),
            ConnectedDevices::Registered,
        ),
        (
            Ok(StatusReply::Registered(facts(A, "different"))),
            ConnectedDevices::RegisteredElsewhere("different".into()),
        ),
        (
            Ok(StatusReply::None(facts(A, APPROVAL_SHA).pairing)),
            ConnectedDevices::NotRegistered,
        ),
        (
            Err(Failure::Unreachable),
            ConnectedDevices::Failed(DeviceFailure::ReadStatus(Failure::Unreachable)),
        ),
        (
            Err(Failure::Malformed),
            ConnectedDevices::Failed(DeviceFailure::ReadStatus(Failure::Malformed)),
        ),
        (
            Err(Failure::Cancelled),
            ConnectedDevices::Failed(DeviceFailure::ReadStatus(Failure::Cancelled)),
        ),
        (
            Err(Failure::Refused(StatusRefusal::NotExposed)),
            ConnectedDevices::Failed(DeviceFailure::ReadStatus(Failure::Refused(
                StatusRefusal::NotExposed,
            ))),
        ),
        (
            Err(Failure::Refused(StatusRefusal::Invalid)),
            ConnectedDevices::Failed(DeviceFailure::ReadStatus(Failure::Refused(
                StatusRefusal::Invalid,
            ))),
        ),
        (
            Err(Failure::Refused(StatusRefusal::Unavailable)),
            ConnectedDevices::Failed(DeviceFailure::ReadStatus(Failure::Refused(
                StatusRefusal::Unavailable,
            ))),
        ),
        (
            Err(Failure::Refused(StatusRefusal::Unknown(
                "not_allowed".into(),
            ))),
            ConnectedDevices::Failed(DeviceFailure::ReadStatus(Failure::Refused(
                StatusRefusal::Unknown("not_allowed".into()),
            ))),
        ),
    ];
    for (reply, expected) in statuses {
        for source in ["no press", "unknown confirm", "reload"] {
            let mut rules = rules(found());
            let ticket = match source {
                "no press" => read(rules.read_status(A)),
                "unknown confirm" => {
                    let (ticket, _) = confirm(start(&mut rules, A, now));
                    let next = rules.confirm_finished(
                        &ticket,
                        Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
                        now,
                    );
                    assert_eq!(
                        rules.connected_devices(A),
                        Some(ConnectedDevices::ConfirmOutcomeUnknown)
                    );
                    read(next)
                }
                "reload" => {
                    ready(&mut rules, A, now);
                    let saved = rules.snapshot(A).unwrap();
                    rules = Rules::new(found());
                    rules.restore(pairing(A), saved);
                    assert_eq!(rules.step(A), Step::ReadStatus);
                    read(start(&mut rules, A, now))
                }
                _ => unreachable!(),
            };
            let before = rules.last_known_facts(A).cloned();
            let last_vault = rules.vault(A).cloned();
            let next = rules.status_finished(&ticket, observed(reply.clone()));
            if source == "unknown confirm" && expected == ConnectedDevices::Registered {
                vault(next);
            } else {
                assert!(next.is_none(), "{source} / {expected:?}");
                assert_eq!(rules.vault(A), last_vault.as_ref());
            }
            assert_eq!(
                rules.connected_devices(A),
                Some(expected.clone()),
                "{source}"
            );
            if matches!(expected, ConnectedDevices::Failed(_)) {
                assert_eq!(rules.last_known_facts(A), before.as_ref());
                assert!(rules.presence_binding(A).is_none());
                assert!(rules.vault_binding(A).is_none());
                assert_eq!(rules.step(A), Step::Nothing);
                let retry = read(start(&mut rules, A, now));
                assert!(
                    rules
                        .status_finished(
                            &retry,
                            observed(Ok(StatusReply::Registered(facts(A, APPROVAL_SHA))))
                        )
                        .is_none(),
                    "status retry attempted a write"
                );
                assert!(rules.presence_binding(A).is_some());
                if last_vault == Some(Vault::None) {
                    vault(start(&mut rules, A, now));
                }
            }
        }
    }
}

#[test]
fn vault_transition_table() {
    let now = Instant::now();
    let vectors: Value =
        serde_json::from_str(fixture!("claustrum-vault-app-approval-v1/cases.json")).unwrap();
    let stored = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "register_app_keys")
        .unwrap();
    type Outcome = Result<PhoneKeysReply, Failure<PhoneKeysRefusal>>;
    use PhoneKeysRefusal as Refusal;
    let rows: Vec<(Outcome, Vault, Step)> = vec![
        (
            wire::decode_phone_keys(&serde_json::to_vec(&stored["body"]).unwrap())
                .map_err(Failure::from),
            Vault::Ready,
            Step::Nothing,
        ),
        (
            Ok(PhoneKeysReply::AlreadyStored),
            Vault::Ready,
            Step::Nothing,
        ),
        (
            wire::decode_phone_keys(br#"{"error":{"code":"fed_outcome_unknown"}}"#)
                .map_err(Failure::from),
            Vault::OutcomeUnknown,
            Step::Nothing,
        ),
        (
            Err(Failure::Refused(Refusal::NotExposed)),
            Vault::Held,
            Step::Nothing,
        ),
        (
            Err(Failure::Refused(Refusal::PhoneKeyConflict)),
            Vault::Conflict,
            Step::Nothing,
        ),
        (
            Err(Failure::Refused(Refusal::ApprovalKeyUnproven)),
            Vault::None,
            Step::Confirm,
        ),
        (
            Err(Failure::Refused(Refusal::PhoneNotRegistered)),
            Vault::None,
            Step::Confirm,
        ),
        (
            Err(Failure::Unreachable),
            Vault::Failed(Failure::Unreachable),
            Step::Nothing,
        ),
        (
            Err(Failure::Malformed),
            Vault::Failed(Failure::Malformed),
            Step::Nothing,
        ),
        (
            Err(Failure::Cancelled),
            Vault::Failed(Failure::Cancelled),
            Step::Nothing,
        ),
        (
            Err(Failure::Refused(Refusal::NotFound)),
            Vault::Failed(Failure::Refused(Refusal::NotFound)),
            Step::Nothing,
        ),
        (
            Err(Failure::Refused(Refusal::InvalidParams)),
            Vault::Failed(Failure::Refused(Refusal::InvalidParams)),
            Step::Nothing,
        ),
        (
            Err(Failure::Refused(Refusal::Unknown("unproven".into()))),
            Vault::Failed(Failure::Refused(Refusal::Unknown("unproven".into()))),
            Step::Nothing,
        ),
    ];
    for (reply, expected, step) in rows {
        let mut rules = rules(found());
        let ticket = begin_vault(&mut rules, A, now);
        let known = rules.last_known_facts(A).cloned();
        assert!(rules.presence_binding(A).is_some());
        assert!(rules.vault_binding(A).is_none());
        assert!(rules.prepare_setup(A).is_none());
        // Whatever the vault said, set-up's read for permissions follows,
        // shows as no card's check, and its failure changes nothing the
        // cards rely on.
        let check = read(rules.vault_finished(&ticket, reply));
        assert!(rules.busy(A).is_none());
        assert_eq!(rules.permission(A), Some(Permission::Reading));
        assert!(
            rules
                .status_finished(&check, Err(Failure::Unreachable))
                .is_none()
        );
        assert_eq!(rules.vault(A), Some(&expected));
        assert_eq!(rules.step(A), step);
        assert_eq!(rules.presence_binding(A).is_some(), step != Step::Confirm);
        assert_eq!(rules.vault_binding(A).is_some(), expected == Vault::Ready);
        if step != Step::Confirm {
            assert_eq!(rules.last_known_facts(A), known.as_ref());
        }
        match expected {
            Vault::Ready | Vault::Conflict => assert!(start(&mut rules, A, now).is_none()),
            Vault::None => {
                confirm(start(&mut rules, A, now));
            }
            Vault::Held | Vault::OutcomeUnknown | Vault::Failed(_) => {
                vault(start(&mut rules, A, now));
            }
            Vault::Registering => unreachable!(),
        }
    }
}

#[test]
fn the_two_app_conflict_never_produces_an_unpressed_write() {
    let now = Instant::now();
    let mut first = rules(found());
    ready(&mut first, A, now);
    ready(&mut first, B, now);
    let original_other = first.vault_binding(B);
    let mut second = rules(Keys {
        approval: Slot::Found(alternate_approval()),
        ..found()
    });
    let other_fingerprint = hex::encode(alternate_approval().fingerprint());
    let (b, _) = confirm(start(&mut second, A, now));
    // Both apps use the same local device key and Callosum device fingerprint.
    let (b, _) = vault(second.confirm_finished(
        &b,
        Ok(ConfirmReply::Replaced(facts(A, &other_fingerprint))),
        now,
    ));
    second.vault_finished(
        &b,
        Err(Failure::Refused(PhoneKeysRefusal::PhoneKeyConflict)),
    );
    assert_eq!(
        second.connected_devices(A),
        Some(ConnectedDevices::Registered)
    );
    let check = read(first.read_status(A));
    assert!(
        first
            .status_finished(
                &check,
                observed(Ok(StatusReply::Registered(facts(A, &other_fingerprint))))
            )
            .is_none()
    );
    assert_eq!(
        first.connected_devices(A),
        Some(ConnectedDevices::RegisteredElsewhere(other_fingerprint))
    );
    assert!(first.vault_binding(A).is_none());
    let mut gate = Gate::settled(now);
    let prepared = first.prepare_setup(A).unwrap();
    assert!(matches!(
        first.start_setup(prepared, &mut gate, now),
        Err(SetupError::Gate(_))
    ));
    assert!(start(&mut second, A, now).is_none());
    second.observe_keys(Keys {
        deposit: Slot::Missing,
        ..second.keys.clone()
    });
    assert_eq!(second.vault(A), Some(&Vault::None));
    assert!(
        start(&mut second, A, now).is_none(),
        "losing a key must not clear a conflict"
    );
    let saved = second.snapshot(A).unwrap();
    let mut second = Rules::new(found());
    second.restore(pairing(A), saved);
    assert!(
        start(&mut second, A, now).is_none(),
        "reload and replacement must not clear a conflict"
    );
    second.pair(Pairing {
        pairing_id: "new".into(),
        ..pairing(A)
    });
    confirm(start(&mut second, A, now));
    assert_eq!(first.vault_binding(B), original_other);
    first.pair(Pairing {
        pairing_id: "another".into(),
        ..pairing(A)
    });
    assert_eq!(first.vault_binding(B), original_other);
    assert_eq!(first.keys, found());
}

/// Why the person's confirmation is missing shows in Connected Devices' own
/// sentence, which the saved record leaves out: the app version before this
/// one can't read a reason it doesn't know, and would lose the whole record.
/// What is saved is exactly what an older Connected Devices' refusal saves.
#[test]
fn a_confirmation_sentence_is_shown_but_never_saved() {
    use crate::wire::operator_confirmation::samples::{older, refusals};
    let now = Instant::now();
    let refused = |refusal: &subc_protocol::ErrorBody| {
        let mut rules = rules(found());
        let (ticket, _) = confirm(start(&mut rules, A, now));
        let answer = Err(Failure::Refused(
            ConfirmRefusal::from_error(refusal).unwrap(),
        ));
        assert!(rules.confirm_finished(&ticket, answer, now).is_none());
        rules
    };
    let failed =
        |reason| ConnectedDevices::Failed(DeviceFailure::Confirm(Failure::Refused(reason)));
    for refusal in refusals("No change was made.") {
        let rules = refused(&refusal);
        assert_eq!(
            rules.connected_devices(A),
            Some(failed(ConfirmReason::Unconfirmed {
                code: refusal.code.clone(),
                sentence: refusal.message.clone(),
            }))
        );
        assert!(
            rules.prepare_setup(A).is_some(),
            "it can be pressed again, as after any refusal"
        );
        let (reason, spelled) = match refusal.code.as_str() {
            "fed_operator_confirmation_refused" => (
                ConfirmReason::ConfirmationRefused,
                serde_json::json!("ConfirmationRefused"),
            ),
            code => (
                ConfirmReason::Unknown(code.into()),
                serde_json::json!({ "Unknown": code }),
            ),
        };
        let saved = serde_json::to_string(&rules.snapshot(A).unwrap()).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&saved).unwrap()["devices"],
            serde_json::json!({ "Failed": { "Confirm": { "Refused": spelled } } })
        );
        let before = refused(&older(&refusal)).snapshot(A).unwrap();
        assert_eq!(saved, serde_json::to_string(&before).unwrap());
        // It reads back, with the words the code alone gives.
        let mut again = Rules::new(found());
        again.restore(pairing(A), serde_json::from_str(&saved).unwrap());
        assert_eq!(again.connected_devices(A), Some(failed(reason)));
    }
}

fn reload(rules: &Rules, keys: Keys, pairing: Pairing) -> (Rules, Snapshot) {
    let snapshot = rules.snapshot(A).unwrap();
    let encoded = serde_json::to_string(&snapshot).unwrap();
    let fields = serde_json::from_str::<Value>(&encoded).unwrap();
    assert_eq!(fields.as_object().unwrap().len(), 9);
    for transient in [
        "\"press\"",
        "\"token\"",
        "\"deadline\"",
        "\"attempt\"",
        "\"device_key\"",
        "setup_failure",
        "pending",
        "summary",
        "00000000000000000000000000000000",
    ] {
        assert!(
            !encoded.contains(transient),
            "snapshot retained a transient field or value"
        );
    }
    let decoded: Snapshot = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, snapshot);
    let mut reloaded = Rules::new(keys);
    reloaded.restore(pairing, decoded);
    (reloaded, snapshot)
}

#[test]
fn reloading_a_ready_record_checks_each_binding_separately() {
    let now = Instant::now();
    let mut live = rules(found());
    ready(&mut live, A, now);
    for (row, keys, pairing, same_devices) in [
        ("computer", found(), pairing(B), false),
        (
            "pairing",
            found(),
            Pairing {
                pairing_id: "another".into(),
                ..pairing(A)
            },
            false,
        ),
        (
            "approval key",
            Keys {
                approval: Slot::Found(alternate_approval()),
                ..found()
            },
            pairing(A),
            false,
        ),
        (
            "approval gone",
            Keys {
                approval: Slot::Missing,
                ..found()
            },
            pairing(A),
            false,
        ),
        (
            "deposit key",
            Keys {
                deposit: Slot::Found([8; 32]),
                ..found()
            },
            pairing(A),
            true,
        ),
        (
            "deposit gone",
            Keys {
                deposit: Slot::Missing,
                ..found()
            },
            pairing(A),
            true,
        ),
    ] {
        let computer = pairing.computer.clone();
        let (mut rules, _) = reload(&live, keys, pairing);
        assert_eq!(rules.vault(&computer), Some(&Vault::None), "{row}");
        assert!(rules.presence_binding(&computer).is_none(), "{row}");
        assert!(rules.vault_binding(&computer).is_none(), "{row}");
        if same_devices {
            assert_eq!(rules.last_known_facts(A), live.last_known_facts(A));
            assert_eq!(rules.step(A), Step::ReadStatus);
            let check = read(rules.read_status(A));
            assert!(
                rules
                    .status_finished(
                        &check,
                        observed(Ok(StatusReply::Registered(facts(A, APPROVAL_SHA))))
                    )
                    .is_none()
            );
            let mut action = start(&mut rules, A, now);
            if row == "deposit gone" {
                let ticket = key(action, KeyKind::Deposit, KeyAction::MakeIfAbsent);
                action = rules.key_finished(&ticket, Ok(MadeKey::Deposit([8; 32])));
            }
            vault(action);
        } else {
            assert!(rules.last_known_facts(&computer).is_none(), "{row}");
            assert_eq!(
                rules.connected_devices(&computer),
                Some(ConnectedDevices::NotRegistered),
                "{row}"
            );
        }
    }
    for keys in [
        Keys {
            approval: Slot::Blocked(KeyFailure::LockedOrUnavailable),
            ..found()
        },
        Keys {
            deposit: Slot::Blocked(KeyFailure::LockedOrUnavailable),
            ..found()
        },
        Keys {
            approval: Slot::Blocked(KeyFailure::Backend),
            ..found()
        },
    ] {
        let (mut rules, saved) = reload(&live, keys, pairing(A));
        assert_eq!(rules.snapshot(A), Some(saved));
        assert_eq!(rules.connected_devices(A), Some(ConnectedDevices::Unknown));
        assert!(rules.read_status(A).is_none());
        assert!(start(&mut rules, A, now).is_none());
        assert!(rules.presence_binding(A).is_none());
        rules.observe_keys(found());
        assert_eq!(rules.step(A), Step::ReadStatus);
    }
    let (mut rules, _) = reload(&live, found(), pairing(A));
    assert!(rules.vault_binding(A).is_none());
    let check = read(rules.read_status(A));
    let replaced =
        wire::decode_status(&serde_json::to_vec(&sample()["target"]["status"]).unwrap()).unwrap();
    assert!(
        rules
            .status_finished(&check, observed(Ok(replaced)))
            .is_none()
    );
    assert!(matches!(
        rules.connected_devices(A),
        Some(ConnectedDevices::RegisteredElsewhere(_))
    ));
    assert!(rules.presence_binding(A).is_none());
    assert!(rules.vault_binding(A).is_none());
}

#[test]
fn snapshot_round_trips_every_vault_state_and_reverifies_connected_devices() {
    let now = Instant::now();
    for (reply, saved) in [
        (Some(Ok(PhoneKeysReply::Stored)), Vault::Ready),
        (
            Some(Err(Failure::Refused(PhoneKeysRefusal::PhoneKeyConflict))),
            Vault::Conflict,
        ),
        (
            Some(Err(Failure::Refused(PhoneKeysRefusal::OutcomeUnknown))),
            Vault::OutcomeUnknown,
        ),
        (
            Some(Err(Failure::Refused(PhoneKeysRefusal::NotExposed))),
            Vault::Held,
        ),
        (
            Some(Err(Failure::Refused(PhoneKeysRefusal::VaultHeld))),
            Vault::Held,
        ),
        (
            Some(Err(Failure::Malformed)),
            Vault::Failed(Failure::Malformed),
        ),
        (None, Vault::OutcomeUnknown),
    ] {
        let mut live = rules(found());
        let ticket = begin_vault(&mut live, A, now);
        if let Some(reply) = reply {
            live.vault_finished(&ticket, reply);
        }
        let (mut rules, snapshot) = reload(&live, found(), pairing(A));
        assert_eq!(rules.connected_devices(A), Some(ConnectedDevices::Unknown));
        assert_eq!(rules.vault(A), Some(&saved));
        assert_eq!(rules.step(A), Step::ReadStatus);
        assert!(rules.presence_binding(A).is_none());
        assert!(rules.vault_binding(A).is_none());
        let check = read(rules.read_status(A));
        assert!(
            rules
                .status_finished(
                    &check,
                    observed(Ok(StatusReply::Registered(facts(A, APPROVAL_SHA))))
                )
                .is_none()
        );
        assert_eq!(
            rules.connected_devices(A),
            Some(ConnectedDevices::Registered)
        );
        assert_eq!(rules.vault(A), Some(&saved));
        assert_eq!(rules.vault_binding(A).is_some(), saved == Vault::Ready);
        assert_eq!(rules.snapshot(A), Some(snapshot));
    }
}

#[test]
fn snapshot_round_trips_every_connected_devices_state_without_a_continuation() {
    let now = Instant::now();
    use ConnectedDevices as CD;
    for (row, expected, step) in [
        ("fresh", CD::NotRegistered, Step::Confirm),
        ("confirming", CD::ConfirmOutcomeUnknown, Step::ReadStatus),
        (
            "confirm outcome unknown",
            CD::ConfirmOutcomeUnknown,
            Step::ReadStatus,
        ),
        ("typed confirmation", CD::NotRegistered, Step::Confirm),
        (
            "token dispatched",
            CD::ConfirmOutcomeUnknown,
            Step::ReadStatus,
        ),
        (
            "elsewhere",
            CD::RegisteredElsewhere("elsewhere".into()),
            Step::Confirm,
        ),
        (
            "confirm failed",
            CD::Failed(DeviceFailure::Confirm(Failure::Cancelled)),
            Step::Nothing,
        ),
        (
            "read failed",
            CD::Failed(DeviceFailure::ReadStatus(Failure::Unreachable)),
            Step::Nothing,
        ),
    ] {
        let mut live = rules(found());
        let old_ticket = match row {
            "fresh" => None,
            "elsewhere" => {
                let check = read(live.read_status(A));
                assert!(
                    live.status_finished(
                        &check,
                        observed(Ok(StatusReply::Registered(facts(A, "elsewhere"))))
                    )
                    .is_none()
                );
                Some(check)
            }
            "read failed" => {
                let check = read(live.read_status(A));
                assert!(
                    live.status_finished(&check, observed(Err(Failure::Unreachable)))
                        .is_none()
                );
                Some(check)
            }
            _ => {
                let (ticket, _) = confirm(start(&mut live, A, now));
                match row {
                    "confirming" => {}
                    "confirm outcome unknown" => {
                        read(live.confirm_finished(
                            &ticket,
                            Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
                            now,
                        ));
                    }
                    "typed confirmation" | "token dispatched" => {
                        assert!(
                            live.confirm_finished(
                                &ticket,
                                Err(Failure::Refused(confirmation_needed())),
                                now
                            )
                            .is_none()
                        );
                        if row == "token dispatched" {
                            confirm(start(&mut live, A, now));
                        }
                    }
                    "confirm failed" => {
                        assert!(
                            live.confirm_finished(&ticket, Err(Failure::Cancelled), now)
                                .is_none()
                        );
                    }
                    _ => unreachable!(),
                }
                Some(ticket)
            }
        };
        let (mut rules, saved) = reload(&live, found(), pairing(A));
        assert_eq!(rules.connected_devices(A), Some(expected), "{row}");
        assert_eq!(rules.step(A), step, "{row}");
        assert!(rules.confirmation_summary(A).is_none());
        assert!(rules.records[A].pending.is_none());
        assert_eq!(rules.snapshot(A), Some(saved));
        if let Some(ticket) = old_ticket {
            let check = read(rules.read_status(A));
            assert!(
                rules
                    .status_finished(
                        &ticket,
                        observed(Ok(StatusReply::Registered(facts(A, "old-attempt"))))
                    )
                    .is_none()
            );
            assert!(
                rules
                    .status_finished(
                        &check,
                        observed(Ok(StatusReply::Registered(facts(A, APPROVAL_SHA))))
                    )
                    .is_none()
            );
            assert!(rules.presence_binding(A).is_some());
        }
    }
}

#[test]
fn out_of_stage_inputs_leave_the_record_and_next_step_unchanged() {
    let now = Instant::now();
    #[derive(PartialEq, Eq)]
    enum Stage {
        Key,
        Confirm,
        Status,
        Vault,
    }
    for stage in [Stage::Key, Stage::Confirm, Stage::Status, Stage::Vault] {
        let mut rules = rules(if stage == Stage::Key {
            Keys {
                approval: Slot::Missing,
                ..found()
            }
        } else {
            found()
        });
        let ticket = match stage {
            Stage::Key => key(
                start(&mut rules, A, now),
                KeyKind::Approval,
                KeyAction::MakeIfAbsent,
            ),
            Stage::Confirm => confirm(start(&mut rules, A, now)).0,
            Stage::Status => read(rules.read_status(A)),
            Stage::Vault => begin_vault(&mut rules, A, now),
        };
        let before = rules.snapshot(A).unwrap();
        let devices = rules.connected_devices(A);
        let vault = rules.vault(A).cloned();
        let step = rules.step(A);
        if stage != Stage::Key {
            assert!(
                rules
                    .key_finished(&ticket, Ok(MadeKey::Approval(approval())))
                    .is_none()
            );
        }
        if stage != Stage::Confirm {
            assert!(
                rules
                    .confirm_finished(&ticket, Ok(sampled_registered()), now)
                    .is_none()
            );
        }
        if stage != Stage::Status {
            assert!(
                rules
                    .status_finished(
                        &ticket,
                        observed(Ok(StatusReply::Registered(facts(A, APPROVAL_SHA))))
                    )
                    .is_none()
            );
        }
        if stage != Stage::Vault {
            rules.vault_finished(&ticket, Ok(PhoneKeysReply::Stored));
        }
        assert_eq!(rules.snapshot(A), Some(before));
        assert_eq!(rules.connected_devices(A), devices);
        assert_eq!(rules.vault(A), vault.as_ref());
        assert_eq!(rules.step(A), step);
        assert!(rules.flight(&ticket).is_some());
    }
}

#[test]
fn blocked_slots_never_make_delete_or_register() {
    let now = Instant::now();
    for reason in [
        KeyFailure::LockedOrUnavailable,
        KeyFailure::CheckUnavailable,
        KeyFailure::Cancelled,
        KeyFailure::Backend,
        KeyFailure::UnsupportedApprovalForm,
    ] {
        for keys in [
            Keys {
                approval: Slot::Blocked(reason),
                deposit: Slot::Missing,
            },
            Keys {
                approval: Slot::Missing,
                deposit: Slot::Blocked(reason),
            },
        ] {
            let mut rules = rules(keys);
            let prepared = rules.prepare_setup(A).unwrap();
            let mut gate = Gate::settled(now);
            gate.authorize(prepared.operation(), Press::Direct, now)
                .unwrap();
            assert!(
                matches!(rules.start_setup(prepared, &mut gate, now), Err(SetupError::Key(actual)) if actual == reason)
            );
            assert_eq!(rules.setup_failure(A), Some(reason));
            assert!(rules.records[A].pending.is_none());
        }
    }
}

#[test]
fn reload_with_an_unnamed_half_slot_can_make_a_key_before_confirm() {
    let now = Instant::now();
    let mut previous = rules(found());
    ready(&mut previous, A, now);
    let (mut current, _) = reload(
        &previous,
        Keys {
            approval: Slot::HalfMade(None),
            ..found()
        },
        pairing(A),
    );
    // This computer's own Connected Devices holds no registration of the
    // half-made key, so nothing but A's own set-up may rely on it.
    absent_here(&mut current);
    assert!(current.read_status(A).is_none());
    assert_eq!(current.step(A), Step::MakeKey);
    let ticket = key(
        start(&mut current, A, now),
        KeyKind::Approval,
        KeyAction::RepairHalfMade(None),
    );
    let new_key = alternate_approval();
    let (_, plan) = confirm(current.key_finished(&ticket, Ok(MadeKey::Approval(new_key.clone()))));
    assert_confirm_params(&plan, A, &new_key);
    assert!(current.last_known_facts(A).is_none());
}

fn status_none(computer: &str) -> StatusReply {
    StatusReply::None(facts(computer, "").pairing)
}

/// What `computer` answers when it holds no key of this desktop, naming the
/// pairing and the account device key recorded for it now.
fn none_for(rules: &Rules, computer: &str) -> StatusReply {
    let pairing = &rules.records[computer].pairing;
    StatusReply::None(PairingFacts {
        computer: pairing.remote_static_key.clone(),
        pairing_id: pairing.pairing_id.clone(),
        device_fingerprint: hex::encode(&fingerprint(&pairing.device_key)[..16]),
    })
}

/// `computer` said, in a read the caller made over its current link (link
/// 1 if it had none), that it holds no key of this desktop.
fn none_there(rules: &mut Rules, computer: &str) {
    let link = match rules.links.get(computer) {
        Some(link) => *link,
        None => {
            let mut links = rules.links.clone();
            links.insert(computer.into(), 1);
            rules.observe_links(
                links
                    .iter()
                    .map(|(computer, link)| (computer.as_str(), *link)),
            );
            1
        }
    };
    let reply = none_for(rules, computer);
    rules.observe_status(computer, &reply);
    rules.observe_fresh_status(computer, link, &observed(Ok(reply)));
}

/// This computer can confirm a setup. Its Connected Devices reported no
/// registration of this desktop's key on the current connection.
fn absent_here(rules: &mut Rules) {
    rules.observe_local_target(Some(local::here(1)));
    rules.observe_local_check(true);
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("expected one local status read");
    };
    rules.local_status_finished(
        &ticket,
        Ok(crate::wire::paired_approval::local::LocalStatus::Absent { computer: None }),
    );
}

fn turn_off(rules: &mut Rules, computer: &str, now: Instant) -> Ticket {
    let prepared = rules.prepare_turn_off(computer).expect("Turn off offered");
    let operation = prepared.operation();
    assert_eq!(operation.kind, "approval_key.turn_off");
    assert_eq!(
        operation.choice,
        hex::encode(rules.keys.approval.found().unwrap().fingerprint())
    );
    let mut gate = Gate::settled(now);
    gate.authorize(operation.clone(), Press::Direct, now)
        .unwrap();
    let action = rules.start_turn_off(prepared, &mut gate, now).unwrap();
    assert!(
        gate.consume(&operation, now).is_err(),
        "one press, one removal"
    );
    match action {
        Action::Remove(ticket, plan) => {
            let (op, params) = plan.for_test_connection(Some(computer)).unwrap();
            assert_eq!(op, Op::CallosumConsentKeyRemove);
            assert_eq!(params, &serde_json::json!({}));
            assert!(plan.for_test_connection(None).is_err());
            ticket
        }
        _ => panic!("expected one removal"),
    }
}

#[test]
fn a_status_read_before_set_up_says_whether_this_key_is_there() {
    let now = Instant::now();
    let mut rules = rules(found());
    let fingerprint = hex::encode(approval().fingerprint());
    rules.observe_status(A, &StatusReply::Registered(facts(A, &fingerprint)));
    assert_eq!(
        rules.connected_devices(A),
        Some(ConnectedDevices::Registered)
    );
    assert!(rules.presence_binding(A).is_some());
    rules.observe_status(B, &StatusReply::Registered(facts(B, "another-key")));
    assert_eq!(
        rules.connected_devices(B),
        Some(ConnectedDevices::RegisteredElsewhere("another-key".into()))
    );
    // A reply about another pairing changes nothing.
    let mut stray = facts(A, &fingerprint);
    stray.pairing.pairing_id = "someone-else".into();
    rules.observe_status(A, &StatusReply::None(stray.pairing));
    assert_eq!(
        rules.connected_devices(A),
        Some(ConnectedDevices::Registered)
    );
    rules.observe_status(A, &status_none(A));
    assert_eq!(
        rules.connected_devices(A),
        Some(ConnectedDevices::NotRegistered)
    );
    // Nothing is sent: the next step still waits for a press.
    assert!(rules.prepare_setup(A).is_some());
    let _ = now;
}

#[test]
fn turn_off_removes_this_key_there_once_and_asks_for_no_check() {
    let now = Instant::now();
    let mut rules = rules(found());
    ready(&mut rules, A, now);
    assert!(rules.prepare_turn_off(B).is_none(), "not registered there");
    let ticket = turn_off(&mut rules, A, now);
    assert_eq!(rules.busy(A), Some(Busy::TurningOff));
    assert!(rules.prepare_turn_off(A).is_none(), "one at a time");
    assert!(rules.remove_finished(&ticket, Ok(RemoveReply::Removed)));
    assert!(
        !rules.remove_finished(&ticket, Ok(RemoveReply::Removed)),
        "settled once"
    );
    assert_eq!(
        rules.connected_devices(A),
        Some(ConnectedDevices::NotRegistered)
    );
    assert!(rules.vault_binding(A).is_none());
    assert!(rules.presence_binding(A).is_none());
    assert_eq!(rules.busy(A), None);
    // B was never read, so it may still hold the keys; once its status
    // says none, nothing does.
    assert!(rules.others_may_hold_keys(A, [A, B]));
    rules.observe_status(B, &status_none(B));
    assert!(!rules.others_may_hold_keys(A, [A, B]));
    assert!(
        rules.others_may_hold_keys(A, [A, B, "third"]),
        "a paired computer with no record"
    );
}

#[test]
fn a_refused_or_lost_turn_off_keeps_the_key_and_says_why() {
    let now = Instant::now();
    let mut rules = rules(found());
    ready(&mut rules, A, now);
    let ticket = turn_off(&mut rules, A, now);
    let refused = Failure::Refused(RemoveRefusal("fed_peer_unreachable".into()));
    assert!(!rules.remove_finished(&ticket, Err(refused.clone())));
    assert_eq!(rules.turn_off_failure(A), Some(&refused));
    assert_eq!(
        rules.connected_devices(A),
        Some(ConnectedDevices::Registered)
    );
    assert!(rules.vault_binding(A).is_some());
    // A press that wasn't authorised removes nothing.
    let prepared = rules.prepare_turn_off(A).unwrap();
    assert_eq!(
        rules
            .start_turn_off(prepared, &mut Gate::settled(now), now)
            .err(),
        Some(SetupError::Gate(gate::Refusal::NotAuthorized))
    );
    // An answer that never came leaves the key there unknown.
    let ticket = turn_off(&mut rules, A, now);
    assert_eq!(rules.turn_off_failure(A), None);
    rules.cancel(&ticket);
    assert_eq!(rules.connected_devices(A), Some(ConnectedDevices::Unknown));
    rules.observe_status(B, &status_none(B));
    assert!(rules.others_may_hold_keys(B, [A, B]));
}
