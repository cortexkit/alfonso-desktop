use alfonso_core::{
    approval_registration::{
        ApprovalKey, Failure, KeyFailure, Keys, LocalAction, LocalState, LocalTarget, Rules, Slot,
        Ticket,
    },
    panes::settings::shared::{RegistrationIdentity, RegistrationObservation},
    wire::paired_approval::{
        local::{LocalRegistration, LocalStatus},
        registration::ApprovalPublicKey,
    },
};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};

const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const OTHER_MACHINE: &str = "fedcba9876543210fedcba9876543210";
const TARGET: &str = "c0ffee11d2a94b7e";
const REGISTERED_AT: u64 = 1_700_000_000_000;

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Eligible,
    Unavailable,
    Replaced,
}
use Verdict::{Eligible, Replaced, Unavailable};

fn verdict(identity: &RegistrationIdentity, rules: &Rules, machine: &str) -> Verdict {
    match identity.observe(rules, machine) {
        RegistrationObservation::Eligible(_) => Eligible,
        RegistrationObservation::Unavailable => Unavailable,
        RegistrationObservation::Replaced => Replaced,
    }
}

fn expect(identity: &RegistrationIdentity, rules: &Rules, expected: Verdict) {
    assert_eq!(verdict(identity, rules, MACHINE), expected);
}

fn signer(byte: u8) -> SigningKey {
    SigningKey::from_bytes((&[byte; 32]).into()).unwrap()
}

fn public(signer: &SigningKey) -> ApprovalKey {
    let point = signer.verifying_key().to_encoded_point(false);
    ApprovalKey::from_public(ApprovalPublicKey::P256(
        point.as_bytes().try_into().unwrap(),
    ))
    .unwrap()
}

fn keys(approval: Slot<ApprovalKey>) -> Keys {
    Keys {
        approval,
        deposit: Slot::Missing,
    }
}

fn target(computer: &str, epoch: u64) -> LocalTarget {
    LocalTarget {
        computer: computer.into(),
        epoch,
    }
}

fn status(key: &ApprovalKey, registered_at_ms: u64) -> LocalStatus {
    LocalStatus::Registered(LocalRegistration {
        fingerprint: hex::encode(key.fingerprint()),
        registered_at_ms,
        computer: None,
    })
}

fn ticket(action: Option<LocalAction>) -> Ticket {
    let Some(LocalAction::Status(ticket, _)) = action else {
        panic!("expected a local status read");
    };
    ticket
}

fn registered(key: &ApprovalKey) -> (Rules, RegistrationIdentity) {
    let mut rules = Rules::new(keys(Slot::Found(key.clone())));
    assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_none());
    rules.observe_local_target(Some(target(TARGET, 1)));
    assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_none());
    assert!(rules.observe_local_check(true));
    assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_none());
    let read = ticket(rules.read_local_status());
    assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_none());
    rules.local_status_finished(&read, Ok(status(key, REGISTERED_AT)));
    let identity = RegistrationIdentity::from_rules(&rules, MACHINE).unwrap();
    (rules, identity)
}

#[test]
fn a_checked_key_comes_from_the_matching_store_slot() {
    let signer = signer(1);
    let a = public(&signer);
    let (mut rules, frozen) = registered(&a);
    let message = b"reviewed setting signing input";
    let signature: Signature = signer.sign(message);
    let signature = signature.normalize_s().unwrap_or(signature).to_der();
    let RegistrationObservation::Eligible(checked) = frozen.observe(&rules, MACHINE) else {
        panic!("the matching local registration is eligible");
    };
    assert_eq!(checked.epoch(), 1);
    assert!(checked.verify(message, signature.as_bytes()));
    assert!(!checked.verify(b"different input", signature.as_bytes()));

    rules.observe_keys(keys(Slot::Blocked(KeyFailure::LockedOrUnavailable)));
    expect(&frozen, &rules, Unavailable);
    assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_none());
    rules.observe_keys(keys(Slot::Found(a)));
    expect(&frozen, &rules, Eligible);
}

#[test]
fn background_refresh_and_failed_read_are_unavailable_even_with_the_same_key() {
    let a = public(&signer(1));
    let (mut rules, frozen) = registered(&a);
    let RegistrationObservation::Eligible(initial) = frozen.observe(&rules, MACHINE) else {
        panic!("expected a usable registration before refreshing");
    };
    let version = initial.version();

    let read = ticket(rules.read_local_status());
    expect(&frozen, &rules, Unavailable);
    assert_eq!(rules.local_state(), Some(LocalState::On));
    assert!(RegistrationIdentity::from_rules(&rules, MACHINE).is_none());
    rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
    let RegistrationObservation::Eligible(refreshed) = frozen.observe(&rules, MACHINE) else {
        panic!("an identical completed refresh is eligible again");
    };
    assert_eq!(refreshed.version(), version);

    let read = ticket(rules.check_local_again());
    expect(&frozen, &rules, Unavailable);
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    expect(&frozen, &rules, Unavailable);
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));
    assert!(
        rules.prepare_local_turn_off().is_some(),
        "Rules still has a cached registration"
    );
    let read = ticket(rules.read_local_status());
    expect(&frozen, &rules, Unavailable);
    rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
    expect(&frozen, &rules, Eligible);

    assert!(rules.observe_local_check(false));
    expect(&frozen, &rules, Unavailable);
    assert!(rules.observe_local_check(true));
    expect(&frozen, &rules, Eligible);
}

#[test]
fn a_replaced_registration_read_counts_without_a_matching_slot() {
    let a = public(&signer(1));
    let b = public(&signer(2));
    for (different, can_freeze_new) in [
        (status(&b, REGISTERED_AT), false),
        (status(&a, REGISTERED_AT + 1), true),
        (LocalStatus::Absent { computer: None }, false),
    ] {
        let (mut rules, frozen) = registered(&a);
        let read = ticket(rules.read_local_status());
        expect(&frozen, &rules, Unavailable);
        rules.local_status_finished(&read, Ok(different));
        assert_eq!(
            verdict(&frozen, &rules, MACHINE),
            Replaced,
            "a contrary registration read counts even though the store still holds A"
        );
        assert_eq!(
            RegistrationIdentity::from_rules(&rules, MACHINE).is_some(),
            can_freeze_new,
            "a new review can freeze a new registration only when the store matches"
        );

        let read = ticket(rules.check_local_again());
        expect(&frozen, &rules, Replaced);
        rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
        expect(&frozen, &rules, Eligible);
    }
}

#[test]
fn each_slot_replacement_counts_during_a_read_even_when_a_comes_back() {
    let a = public(&signer(1));
    let b = public(&signer(2));
    for changed in [
        Slot::Found(b.clone()),
        Slot::Missing,
        Slot::HalfMade(Some(b.fingerprint())),
        Slot::HalfMade(None),
    ] {
        let (mut rules, frozen) = registered(&a);
        let read = ticket(rules.check_local_again());
        expect(&frozen, &rules, Unavailable);
        rules.observe_keys(keys(changed));
        assert_eq!(
            verdict(&frozen, &rules, MACHINE),
            Replaced,
            "the approval slot alone can prove replacement while the status read is outstanding"
        );
        assert_eq!(rules.local_state(), Some(LocalState::Reading));
        rules.observe_keys(keys(Slot::Found(a.clone())));
        expect(&frozen, &rules, Unavailable);
        rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
        expect(&frozen, &rules, Eligible);
    }
}

#[test]
fn reconnect_needs_a_fresh_read_but_keeps_store_evidence() {
    let a = public(&signer(1));
    let b = public(&signer(2));
    let (mut rules, frozen) = registered(&a);

    rules.observe_local_target(None);
    expect(&frozen, &rules, Unavailable);
    rules.observe_local_target(Some(target(TARGET, 2)));
    expect(&frozen, &rules, Unavailable);
    assert!(rules.observe_local_check(true));
    expect(&frozen, &rules, Unavailable);
    let read = ticket(rules.read_local_status());
    expect(&frozen, &rules, Unavailable);
    rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
    let RegistrationObservation::Eligible(checked) = frozen.observe(&rules, MACHINE) else {
        panic!("a fresh matching read can use the existing store observation");
    };
    assert_eq!(checked.epoch(), 2);

    rules.observe_local_target(Some(target(TARGET, 3)));
    expect(&frozen, &rules, Unavailable);
    assert!(rules.observe_local_check(true));
    expect(&frozen, &rules, Unavailable);
    let read = ticket(rules.read_local_status());
    expect(&frozen, &rules, Unavailable);
    rules.observe_keys(keys(Slot::Found(b.clone())));
    expect(&frozen, &rules, Replaced);
    rules.observe_keys(keys(Slot::Found(a.clone())));
    expect(&frozen, &rules, Unavailable);
    rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
    expect(&frozen, &rules, Eligible);

    rules.observe_keys(keys(Slot::Found(b)));
    expect(&frozen, &rules, Replaced);
    rules.observe_local_target(Some(target(TARGET, 4)));
    expect(&frozen, &rules, Replaced);
}

#[test]
fn an_unobserved_store_is_unavailable_not_replaced() {
    let a = public(&signer(1));
    let (_, frozen) = registered(&a);
    let mut rules = Rules::new(keys(Slot::Blocked(KeyFailure::CheckUnavailable)));
    expect(&frozen, &rules, Unavailable);
    rules.observe_local_target(Some(target(TARGET, 2)));
    expect(&frozen, &rules, Unavailable);
    assert!(rules.observe_local_check(true));
    expect(&frozen, &rules, Unavailable);
    let read = ticket(rules.read_local_status());
    expect(&frozen, &rules, Unavailable);
    rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
    expect(&frozen, &rules, Unavailable);
    rules.observe_keys(keys(Slot::Found(a)));
    expect(&frozen, &rules, Eligible);
}

#[test]
fn either_machine_identity_component_can_prove_replacement() {
    let a = public(&signer(1));
    let (mut rules, frozen) = registered(&a);
    assert_eq!(verdict(&frozen, &rules, OTHER_MACHINE), Replaced);
    rules.observe_local_target(Some(target("a11face123456789", 2)));
    expect(&frozen, &rules, Replaced);
    assert!(rules.observe_local_check(true));
    expect(&frozen, &rules, Replaced);
    let read = ticket(rules.read_local_status());
    expect(&frozen, &rules, Replaced);
    rules.local_status_finished(&read, Ok(status(&a, REGISTERED_AT)));
    expect(&frozen, &rules, Replaced);
}
