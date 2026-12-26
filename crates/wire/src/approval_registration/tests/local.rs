//! This computer's own registration, driven with the replies recorded in
//! `local-approval-key-v1.3` and with constructed races and refusals. No key
//! store or connection is used: each step is the rules' answer to one input,
//! and every request is checked before it would be sent.

use super::*;
use crate::wire::paired_approval::local::{
    LocalRegistration, LocalStatus, decode_local_register, decode_local_remove, decode_local_status,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::json;

/// A constructed local inventory identifier for this computer.
const HERE: &str = "c0ffee11d2a94b7e";
/// The recorded P-256 key's fingerprint, and the recorded RSA key's.
pub(super) const P256_SHA: &str =
    "550baec2e009d8c4ba938306605e9c55657d613e13ee25e208736c90567b6d88";
const RSA_SHA: &str = "67261d9a3a5483bbbe22eee2d6b3561dc31d8eb45615b0585e34f10344e246e3";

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

/// Another key: the recorded RSA replacement.
pub(super) fn theirs() -> ApprovalKey {
    recorded_key("replace")
}

pub(super) fn recorded_reply(name: &str) -> Vec<u8> {
    serde_json::to_vec(&case(name)["reply"]).unwrap()
}

/// A constructed refusal with `code`, as Connected Devices spells one.
pub(super) fn refusal(code: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"code": code, "message": "constructed"})).unwrap()
}

pub(super) fn status(bytes: &[u8]) -> Result<LocalStatus, Failure<ConfirmRefusal>> {
    decode_local_status(bytes).map_err(Failure::from)
}

pub(super) fn registered(bytes: &[u8]) -> Result<LocalRegistration, Failure<ConfirmRefusal>> {
    decode_local_register(bytes).map_err(Failure::from)
}

pub(super) fn removed(bytes: &[u8]) -> Result<RemoveReply, Failure<ConfirmRefusal>> {
    decode_local_remove(bytes).map_err(Failure::from)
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

/// This computer with no key registered, as a fresh read said.
pub(super) fn off(approval: Slot<ApprovalKey>) -> Rules {
    let mut rules = local_rules(approval);
    answer(&mut rules, &absent());
    rules
}

/// This computer with this desktop's key registered, as a fresh read said.
fn on() -> Rules {
    let mut rules = local_rules(Slot::Found(ours()));
    answer(&mut rules, &registered_status(P256_SHA));
    assert_eq!(rules.local_state(), Some(LocalState::On));
    rules
}

/// Set up from Off with this desktop's key, answered with a typed
/// confirmation.
fn challenged(now: Instant) -> (Rules, Ticket) {
    let mut rules = off(Slot::Found(ours()));
    let (ticket, _) = local_register(set_up(&mut rules, now));
    assert!(
        rules
            .local_register_finished(&ticket, registered(&recorded_reply("typed_challenge")), now)
            .is_none()
    );
    assert_eq!(rules.local_state(), Some(LocalState::Confirming));
    (rules, ticket)
}

#[test]
fn a_local_check_is_not_the_shared_slot_or_an_answer_from_an_earlier_connection() {
    let mut rules = on();
    let now = Instant::now();
    let previous = rules.prepare_local_turn_off().unwrap();
    assert!(rules.observe_local_check(false));
    assert!(!rules.observe_local_check(false));
    assert_eq!(rules.local_state(), Some(LocalState::CheckUnavailable));
    assert_eq!(rules.keys.approval, Slot::Found(ours()));
    assert!(rules.prepare_local_turn_off().is_some());
    assert!(matches!(
        press(&mut rules, previous, now),
        Err(SetupError::Stale)
    ));
    let check = local_read(rules.check_local_again());
    rules.local_status_finished(&check, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::CheckUnavailable));
    assert!(rules.prepare_local_setup().is_none());
    assert!(rules.observe_local_check(true));
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    assert!(rules.prepare_local_setup().is_some());
    rules.observe_local_target(Some(here(2)));
    answer(&mut rules, &registered_status(P256_SHA));
    assert_eq!(rules.local_state(), Some(LocalState::CheckUnavailable));
    assert!(rules.observe_local_check(true));
    assert_eq!(rules.local_state(), Some(LocalState::On));
}

#[test]
fn a_lost_check_retires_local_setup_even_if_it_returns_immediately() {
    let now = Instant::now();
    let mut rules = off(Slot::Missing);
    let key = local_key(set_up(&mut rules, now), KeyAction::MakeIfAbsent);
    rules.observe_local_check(false);
    rules.observe_local_check(true);
    assert!(!rules.begin_local_key(&key, []));
    assert!(rules.prepare_local_setup().is_some());

    let mut rules = off(Slot::Found(ours()));
    let (ticket, _) = local_register(set_up(&mut rules, now));
    assert!(rules.local_register_current(&ticket));
    rules.observe_local_check(false);
    rules.observe_local_check(true);
    assert!(!rules.local_register_current(&ticket));
    assert!(
        rules
            .local_register_finished(&ticket, registered(&recorded_reply("typed_challenge")), now)
            .is_none()
    );
    assert!(rules.local_confirmation().is_none());
    assert!(rules.prepare_local_confirm().is_none());
    let (mut rules, _) = challenged(now);
    rules.observe_local_check(false);
    rules.observe_local_check(true);
    assert!(rules.prepare_local_confirm().is_none());
    assert!(rules.prepare_local_setup().is_some());
}

#[test]
fn local_status_is_read_fresh_for_each_connection() {
    let now = Instant::now();
    let mut rules = Rules::new(keys(Slot::Found(ours())));
    assert_eq!(rules.local_state(), None, "no connection, no row state");
    assert!(rules.read_local_status().is_none());

    rules.observe_local_target(Some(here(1)));
    rules.observe_local_check(true);
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    assert!(rules.prepare_local_setup().is_none());
    assert!(rules.prepare_local_turn_off().is_none());
    let first = local_read(rules.read_local_status());
    assert_eq!(first.epoch(), Some(1));
    assert!(rules.read_local_status().is_none(), "one read at a time");
    rules.local_status_finished(&first, status(&registered_status(P256_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::On));

    // A new connection epoch knows nothing yet, and a read from the old one
    // that answers late settles nothing.
    let late = local_read(rules.read_local_status());
    rules.observe_local_target(Some(here(2)));
    rules.observe_local_check(true);
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    assert!(rules.prepare_local_turn_off().is_none());
    rules.local_status_finished(&late, status(&registered_status(P256_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    let second = local_read(rules.read_local_status());
    assert_eq!(second.epoch(), Some(2));
    rules.local_status_finished(&second, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::Off));

    // The inventory naming this computer differently is a new target too,
    // and a dropped connection leaves no state.
    rules.observe_local_target(Some(LocalTarget {
        computer: "another-name".into(),
        epoch: 2,
    }));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    rules.observe_local_target(None);
    assert_eq!(rules.local_state(), None);

    // A paired computer's saved record never says anything about this one:
    // rules rebuilt from a ready snapshot still read before showing On.
    let mut paired = super::rules(found());
    super::ready(&mut paired, A, now);
    let (mut reloaded, _) = reload(&paired, found(), pairing(A));
    assert_eq!(reloaded.local_state(), None);
    reloaded.observe_local_target(Some(here(1)));
    assert_eq!(reloaded.local_state(), Some(LocalState::Reading));
}

#[test]
fn local_presses_name_this_computer_its_connection_and_the_key() {
    let target = format!("{}:{HERE}2:12", HERE.len());
    let mut rules = Rules::new(keys(Slot::Found(ours())));
    rules.observe_local_target(Some(here(12)));
    rules.observe_local_check(true);
    answer(&mut rules, &absent());
    assert_eq!(
        rules.prepare_local_setup().unwrap().operation(),
        Operation {
            kind: "approval_key.local_setup",
            target: target.clone(),
            choice: P256_SHA.into(),
        }
    );

    let mut empty = Rules::new(keys(Slot::Missing));
    empty.observe_local_target(Some(here(12)));
    empty.observe_local_check(true);
    answer(&mut empty, &absent());
    assert_eq!(
        empty.prepare_local_setup().unwrap().operation(),
        Operation {
            kind: "approval_key.local_setup",
            target: target.clone(),
            choice: "new key".into(),
        }
    );

    answer(&mut rules, &registered_status(P256_SHA));
    assert!(rules.prepare_local_setup().is_none());
    assert_eq!(
        rules.prepare_local_turn_off().unwrap().operation(),
        Operation {
            kind: "approval_key.local_turn_off",
            target,
            choice: P256_SHA.into(),
        }
    );
}

#[test]
fn set_up_is_offered_only_on_a_fresh_absence_with_a_usable_or_safe_slot() {
    let unread = local_rules(Slot::Found(ours()));
    assert!(unread.prepare_local_setup().is_none());

    let mut failed = local_rules(Slot::Found(ours()));
    let ticket = local_read(failed.read_local_status());
    failed.local_status_finished(&ticket, Err(Failure::Unreachable));
    assert_eq!(failed.local_state(), Some(LocalState::CheckFailed));
    assert!(failed.prepare_local_setup().is_none());

    let mut malformed = local_rules(Slot::Found(ours()));
    answer(
        &mut malformed,
        &serde_json::to_vec(&json!({"registered": false, "fingerprint": P256_SHA})).unwrap(),
    );
    assert_eq!(malformed.local_state(), Some(LocalState::CheckFailed));
    assert!(malformed.prepare_local_setup().is_none());

    let mut elsewhere = local_rules(Slot::Found(ours()));
    elsewhere.observe_keys(keys(Slot::Found(ours())));
    answer(&mut elsewhere, &recorded_reply("status"));
    // Whether the vault keeps that key is asked first.
    assert_eq!(elsewhere.local_state(), Some(LocalState::Reading));
    assert!(elsewhere.prepare_local_setup().is_none());
    assert!(elsewhere.prepare_local_turn_off().is_none());

    for (failure, state) in [
        (KeyFailure::LockedOrUnavailable, LocalState::KeyUnavailable),
        (
            KeyFailure::UnsupportedApprovalForm,
            LocalState::KeyUnavailable,
        ),
        (KeyFailure::CheckUnavailable, LocalState::CheckUnavailable),
    ] {
        let blocked = off(Slot::Blocked(failure));
        assert_eq!(blocked.local_state(), Some(state));
        assert!(blocked.prepare_local_setup().is_none());
    }

    // A half-made key that a paired computer may still hold is protected.
    let mut protected = off(Slot::HalfMade(None));
    protected.pair(pairing(A));
    assert_eq!(protected.local_state(), Some(LocalState::KeyUnavailable));
    assert!(protected.prepare_local_setup().is_none());

    // With nothing else relying on it, set-up repairs it, as a new key.
    let mut repairable = off(Slot::HalfMade(None));
    assert_eq!(repairable.local_state(), Some(LocalState::Off));
    let prepared = repairable.prepare_local_setup().unwrap();
    assert_eq!(prepared.operation().choice, "new key");
    local_key(
        Some(press(&mut repairable, prepared, Instant::now()).unwrap()),
        KeyAction::RepairHalfMade(None),
    );

    // With no key registered and no key here, the slot is made afresh.
    let missing = off(Slot::Missing);
    assert_eq!(missing.local_state(), Some(LocalState::Off));
    assert!(missing.prepare_local_setup().is_some());
}

#[test]
fn set_up_from_an_empty_store_changes_nothing_before_the_gate() {
    let now = Instant::now();
    let mut rules = off(Slot::Missing);
    let prepared = rules.prepare_local_setup().unwrap();

    // An unauthorized press starts nothing, not even the key.
    let mut gate = Gate::settled(now);
    assert_eq!(
        rules.start_local(prepared, &mut gate, now).err(),
        Some(SetupError::Gate(gate::Refusal::NotAuthorized))
    );
    assert_eq!(rules.local_state(), Some(LocalState::Off));

    let ticket = local_key(set_up(&mut rules, now), KeyAction::MakeIfAbsent);
    assert_eq!(ticket.epoch(), Some(1));
    assert_eq!(rules.local_state(), Some(LocalState::SettingUp));
    assert!(rules.prepare_local_setup().is_none());

    // The store made the key and a look straight after shows it: the one
    // registration carries exactly that key.
    rules.observe_keys(keys(Slot::Found(ours())));
    let (ticket, params) =
        local_register(rules.local_key_finished(&ticket, Ok(MadeKey::Approval(ours()))));
    assert_eq!(params, case("register")["request"]["params"]);

    // The receipt is not a read: one read follows, and only it says On.
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("register")),
        now,
    ));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    assert!(rules.prepare_local_turn_off().is_none());
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::On));
}

#[test]
fn creation_registers_only_the_returned_key_while_absence_still_holds() {
    let now = Instant::now();
    let begin = || {
        let mut rules = off(Slot::Missing);
        let ticket = local_key(set_up(&mut rules, now), KeyAction::MakeIfAbsent);
        (rules, ticket)
    };

    // A look after the work shows another key than the one returned.
    let (mut rules, ticket) = begin();
    rules.observe_keys(keys(Slot::Found(theirs())));
    assert!(
        rules
            .local_key_finished(&ticket, Ok(MadeKey::Approval(ours())))
            .is_none()
    );
    assert_eq!(rules.local_state(), Some(LocalState::Off));

    // A read during the work names a key: nothing is registered.
    let (mut rules, ticket) = begin();
    answer(&mut rules, &registered_status(RSA_SHA));
    rules.observe_keys(keys(Slot::Found(ours())));
    assert!(
        rules
            .local_key_finished(&ticket, Ok(MadeKey::Approval(ours())))
            .is_none()
    );
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    assert!(rules.read_vault_key().is_some());

    // A read that fails during the work leaves no confirmed absence.
    let (mut rules, ticket) = begin();
    let read = local_read(rules.read_local_status());
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    rules.observe_keys(keys(Slot::Found(ours())));
    assert!(
        rules
            .local_key_finished(&ticket, Ok(MadeKey::Approval(ours())))
            .is_none()
    );

    // The connection changing during the work ends it there.
    let (mut rules, ticket) = begin();
    rules.observe_local_target(Some(here(2)));
    rules.observe_keys(keys(Slot::Found(ours())));
    assert!(
        rules
            .local_key_finished(&ticket, Ok(MadeKey::Approval(ours())))
            .is_none()
    );
    assert_eq!(rules.local_state(), Some(LocalState::Reading));

    // The store's failure is a set-up that didn't happen.
    let (mut rules, ticket) = begin();
    assert!(
        rules
            .local_key_finished(&ticket, Err(KeyFailure::Cancelled))
            .is_none()
    );
    assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
    assert_eq!(rules.local_state(), Some(LocalState::Off));

    // The same absence read again during the work changes nothing: the key
    // goes, once.
    let (mut rules, ticket) = begin();
    answer(&mut rules, &absent());
    rules.observe_keys(keys(Slot::Found(ours())));
    local_register(rules.local_key_finished(&ticket, Ok(MadeKey::Approval(ours()))));
    assert!(
        rules
            .local_key_finished(&ticket, Ok(MadeKey::Approval(ours())))
            .is_none()
    );
}

#[test]
fn a_change_between_draw_and_press_makes_it_stale() {
    let now = Instant::now();
    // The press spends the authorization for exactly what it showed, is
    // refused as stale, and starts nothing.
    let stale = |rules: &mut Rules, prepared: PreparedLocal| {
        let operation = prepared.operation();
        let mut gate = Gate::settled(now);
        gate.authorize(operation.clone(), Press::Direct, now)
            .unwrap();
        assert_eq!(
            rules.start_local(prepared, &mut gate, now).err(),
            Some(SetupError::Stale)
        );
        assert!(gate.consume(&operation, now).is_err());
        assert!(!matches!(
            rules.local_state(),
            Some(LocalState::SettingUp | LocalState::TurningOff)
        ));
    };

    let mut rules = off(Slot::Found(ours()));
    let drawn = rules.prepare_local_setup().unwrap();
    answer(&mut rules, &registered_status(RSA_SHA));
    stale(&mut rules, drawn);

    // Another key and back to none before the press is still a change.
    let mut rules = off(Slot::Found(ours()));
    let drawn = rules.prepare_local_setup().unwrap();
    answer(&mut rules, &registered_status(RSA_SHA));
    answer(&mut rules, &absent());
    stale(&mut rules, drawn);

    // A new connection epoch, even one that reads the same absence.
    let mut rules = off(Slot::Found(ours()));
    let drawn = rules.prepare_local_setup().unwrap();
    rules.observe_local_target(Some(here(2)));
    rules.observe_local_check(true);
    answer(&mut rules, &absent());
    stale(&mut rules, drawn);
    assert_eq!(rules.local_state(), Some(LocalState::Off));

    // A different key in the slot, and a key that changed and changed back.
    let mut rules = off(Slot::Found(ours()));
    let drawn = rules.prepare_local_setup().unwrap();
    rules.observe_keys(keys(Slot::Found(theirs())));
    stale(&mut rules, drawn);
    let mut rules = off(Slot::Found(ours()));
    let drawn = rules.prepare_local_setup().unwrap();
    rules.observe_keys(keys(Slot::Found(theirs())));
    rules.observe_keys(keys(Slot::Found(ours())));
    stale(&mut rules, drawn);
    let mut rules = off(Slot::Missing);
    let drawn = rules.prepare_local_setup().unwrap();
    rules.observe_keys(keys(Slot::Found(ours())));
    rules.observe_keys(keys(Slot::Missing));
    stale(&mut rules, drawn);

    // A Turn off drawn on On, once a read says none or the key moved.
    let mut rules = on();
    let drawn = rules.prepare_local_turn_off().unwrap();
    answer(&mut rules, &absent());
    stale(&mut rules, drawn);
    let mut rules = on();
    let drawn = rules.prepare_local_turn_off().unwrap();
    rules.observe_keys(keys(Slot::Blocked(KeyFailure::LockedOrUnavailable)));
    rules.observe_keys(keys(Slot::Found(ours())));
    stale(&mut rules, drawn);

    // The same answer and the same slot looked at again leave the drawn
    // press as it was.
    let mut rules = off(Slot::Found(ours()));
    let drawn = rules.prepare_local_setup().unwrap();
    answer(&mut rules, &absent());
    rules.observe_keys(keys(Slot::Found(ours())));
    local_register(Some(press(&mut rules, drawn, now).unwrap()));

    // The key a set-up's own work makes appears in the slot without
    // stopping that set-up.
    let mut rules = off(Slot::Missing);
    let ticket = local_key(set_up(&mut rules, now), KeyAction::MakeIfAbsent);
    rules.observe_keys(keys(Slot::Found(ours())));
    local_register(rules.local_key_finished(&ticket, Ok(MadeKey::Approval(ours()))));
}

#[test]
fn a_confirmation_for_a_key_the_slot_no_longer_holds_never_waits() {
    let now = Instant::now();
    // The key changes while the registration is out, before its typed
    // confirmation comes back: there is nothing that could be confirmed, so
    // it ends with nothing sent and no confirmation shown.
    for changed in [Slot::Found(theirs()), Slot::Missing] {
        let mut rules = off(Slot::Found(ours()));
        let (ticket, _) = local_register(set_up(&mut rules, now));
        rules.observe_keys(keys(changed));
        assert!(
            rules
                .local_register_finished(
                    &ticket,
                    registered(&recorded_reply("typed_challenge")),
                    now
                )
                .is_none()
        );
        assert!(rules.local_confirmation().is_none());
        assert!(rules.prepare_local_confirm().is_none());
        assert_ne!(rules.local_state(), Some(LocalState::Confirming));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
    }

    // Changed and back to the same key before it comes back: that key can
    // still be confirmed.
    let mut rules = off(Slot::Found(ours()));
    let (ticket, _) = local_register(set_up(&mut rules, now));
    rules.observe_keys(keys(Slot::Found(theirs())));
    rules.observe_keys(keys(Slot::Found(ours())));
    rules.local_register_finished(&ticket, registered(&recorded_reply("typed_challenge")), now);
    assert_eq!(rules.local_state(), Some(LocalState::Confirming));
    assert!(rules.prepare_local_confirm().is_some());
}

#[test]
fn an_empty_inventory_identifier_is_no_target() {
    let mut rules = Rules::new(keys(Slot::Missing));
    rules.observe_local_target(Some(LocalTarget {
        computer: String::new(),
        epoch: 1,
    }));
    assert_eq!(rules.local_state(), None);
    assert!(rules.read_local_status().is_none());
    assert!(rules.check_local_again().is_none());
    assert!(rules.prepare_local_setup().is_none());

    // It also ends what was known under a named target.
    let mut rules = off(Slot::Missing);
    rules.observe_local_target(Some(LocalTarget {
        computer: String::new(),
        epoch: 1,
    }));
    assert_eq!(rules.local_state(), None);
    assert!(rules.prepare_local_setup().is_none());
}

#[test]
fn a_typed_confirmation_spends_its_token_once_for_the_same_key_and_connection() {
    let now = Instant::now();
    let (mut rules, attempt) = challenged(now);
    let recorded = case("typed_challenge");
    let (shown_attempt, summary) = rules.local_confirmation().unwrap();
    assert!(*shown_attempt == attempt);
    assert_eq!(summary, recorded["reply"]["detail"]["summary"]);
    assert_eq!(rules.local_note(), None);
    assert!(rules.prepare_local_setup().is_none());
    assert!(
        rules.read_local_status().is_some(),
        "reads may go meanwhile"
    );

    // Confirm authorizes the registration afresh, with the key it names.
    let confirm = rules.prepare_local_confirm().unwrap();
    assert_eq!(confirm.operation().kind, "approval_key.local_setup");
    assert_eq!(confirm.operation().choice, P256_SHA);
    let (ticket, params) = local_register(Some(press(&mut rules, confirm.clone(), now).unwrap()));
    assert_eq!(params, case("typed_retry_accepted")["request"]["params"]);
    assert!(rules.local_confirmation().is_none());
    assert!(rules.prepare_local_confirm().is_none());

    // The same drawn Confirm can't send the token again.
    let mut gate = Gate::settled(now);
    gate.authorize(confirm.operation(), Press::Direct, now)
        .unwrap();
    assert_eq!(
        rules.start_local(confirm, &mut gate, now).err(),
        Some(SetupError::Stale)
    );

    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("typed_retry_accepted")),
        now,
    ));
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::On));
}

#[test]
fn a_typed_confirmation_ends_with_nothing_sent_on_cancel_expiry_or_change() {
    let now = Instant::now();

    // Cancel forgets the token. A Cancel drawn for an older confirmation
    // can't clear a newer one.
    let (mut rules, first) = challenged(now);
    assert!(rules.cancel_local_confirmation(&first));
    assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    assert!(rules.prepare_local_confirm().is_none());
    let (second, _) = local_register(set_up(&mut rules, now));
    rules.local_register_finished(&second, registered(&recorded_reply("typed_challenge")), now);
    assert!(!rules.cancel_local_confirmation(&first));
    assert_eq!(rules.local_state(), Some(LocalState::Confirming));

    // Two minutes after it was asked for, the confirmation is gone.
    let (mut rules, _) = challenged(now);
    let drawn = rules.prepare_local_confirm().unwrap();
    rules.expire_tokens(now + Duration::from_secs(119));
    assert_eq!(rules.local_state(), Some(LocalState::Confirming));
    rules.expire_tokens(now + Duration::from_secs(120));
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    assert_eq!(rules.local_note(), Some(LocalNote::Expired));
    let later = now + Duration::from_secs(121);
    let mut gate = Gate::settled(later);
    gate.authorize(drawn.operation(), Press::Direct, later)
        .unwrap();
    assert_eq!(
        rules.start_local(drawn, &mut gate, later).err(),
        Some(SetupError::Stale)
    );

    // A changed key, connection or answer leaves nothing to confirm.
    let (mut rules, _) = challenged(now);
    rules.observe_keys(keys(Slot::Found(theirs())));
    assert!(rules.local_confirmation().is_none());
    let (mut rules, _) = challenged(now);
    rules.observe_local_target(Some(here(2)));
    assert!(rules.local_confirmation().is_none());
    let (mut rules, _) = challenged(now);
    let drawn = rules.prepare_local_confirm().unwrap();
    answer(&mut rules, &registered_status(RSA_SHA));
    assert!(rules.local_confirmation().is_none());
    assert_ne!(rules.local_state(), Some(LocalState::Confirming));
    let mut gate = Gate::settled(now);
    gate.authorize(drawn.operation(), Press::Direct, now)
        .unwrap();
    assert_eq!(
        rules.start_local(drawn, &mut gate, now).err(),
        Some(SetupError::Stale)
    );

    // The same absence read again keeps it.
    let (mut rules, _) = challenged(now);
    answer(&mut rules, &absent());
    assert!(rules.prepare_local_confirm().is_some());
}

#[test]
fn summaries_that_cannot_be_shown_are_refused() {
    const CODE: &str = "fed_operator_typed_confirmation_required";
    let hex31 = "0123456789abcdef0123456789ABCDE";
    for (summary, showable) in [
        ("Let Alfonso Desktop use this key?", true),
        (
            "Let Alfonso Desktop use this key?\nIt approves requests.\r\n",
            true,
        ),
        (&*format!("Key {hex31} ok"), true),
        ("", false),
        (" \n\t ", false),
        (CODE, false),
        (&*format!("  {CODE}\n"), false),
        ("Use this key?\tYes", false),
        ("Use this key?\u{7}", false),
        ("Use this key?\u{202E}yek", false),
        ("Use this key?\u{2066}", false),
        (&*format!("Key {hex31}F"), false),
        (P256_SHA, false),
    ] {
        assert_eq!(
            summary::summary_is_showable(summary, CODE),
            showable,
            "{summary:?}"
        );
    }

    // In use: no confirmation to show, a refused set-up, and the next read
    // works as before.
    let now = Instant::now();
    for summary in ["", "   ", CODE, P256_SHA, "Use\u{202E} this"] {
        let mut rules = off(Slot::Found(ours()));
        let (ticket, _) = local_register(set_up(&mut rules, now));
        let reply = serde_json::to_vec(&json!({
            "code": CODE,
            "detail": {"confirm": "00000000000000000000000000000000", "summary": summary},
        }))
        .unwrap();
        assert!(
            rules
                .local_register_finished(&ticket, registered(&reply), now)
                .is_none()
        );
        assert!(rules.local_confirmation().is_none());
        assert!(rules.prepare_local_confirm().is_none());
        assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
        answer(&mut rules, &absent());
        assert!(rules.prepare_local_setup().is_some());
    }
}

#[test]
fn an_uncertain_write_reads_once_then_offers_check_again() {
    let now = Instant::now();
    let unknown = refusal("fed_outcome_unknown");
    for lost in [registered(&unknown), Err(Failure::Malformed)] {
        let mut rules = off(Slot::Found(ours()));
        let (ticket, _) = local_register(set_up(&mut rules, now));
        let read = local_read(rules.local_register_finished(&ticket, lost, now));
        assert_eq!(rules.local_state(), Some(LocalState::Reading));
        rules.local_status_finished(&read, Err(Failure::Unreachable));
        assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
        assert!(rules.prepare_local_setup().is_none());
        assert!(rules.prepare_local_turn_off().is_none());
        assert_eq!(rules.local_note(), None);

        // Check again reads once more, and a fresh answer settles it.
        let again = local_read(rules.check_local_again());
        assert_eq!(rules.local_state(), Some(LocalState::Reading));
        rules.local_status_finished(&again, Err(Failure::Unreachable));
        assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
        let again = local_read(rules.check_local_again());
        rules.local_status_finished(&again, status(&registered_status(P256_SHA)));
        assert_eq!(rules.local_state(), Some(LocalState::On));
    }

    for lost in [removed(&unknown), Err(Failure::Malformed)] {
        let mut rules = on();
        let ticket = turn_off(&mut rules, now);
        assert_eq!(rules.local_state(), Some(LocalState::TurningOff));
        let read = local_read(rules.local_remove_finished(&ticket, lost));
        rules.local_status_finished(&read, Err(Failure::Unreachable));
        assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
        assert!(rules.prepare_local_turn_off().is_none());
        assert!(rules.prepare_local_setup().is_none());
        let again = local_read(rules.check_local_again());
        rules.local_status_finished(&again, status(&absent()));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
    }

    // Check again while a background read is out waits for that read.
    let mut rules = local_rules(Slot::Found(ours()));
    let background = local_read(rules.read_local_status());
    assert!(rules.check_local_again().is_none());
    rules.local_status_finished(&background, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::Off));
}

#[test]
fn a_settled_removal_reads_once_and_only_absence_offers_set_up() {
    let now = Instant::now();
    for reply in ["remove", "remove_absent"] {
        let mut rules = on();
        let ticket = turn_off(&mut rules, now);
        let read =
            local_read(rules.local_remove_finished(&ticket, removed(&recorded_reply(reply))));
        assert_eq!(rules.local_state(), Some(LocalState::Reading));
        assert!(rules.prepare_local_setup().is_none(), "{reply}");
        rules.local_status_finished(&read, status(&absent()));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
        assert!(rules.prepare_local_setup().is_some());
    }

    // A failed read leaves the change unconfirmed, with no Set up, and
    // nothing removed the key from this desktop's store: the only actions
    // were the removal and its read.
    let mut rules = on();
    let ticket = turn_off(&mut rules, now);
    let read = local_read(rules.local_remove_finished(&ticket, removed(&recorded_reply("remove"))));
    rules.local_status_finished(&read, Err(Failure::Malformed));
    assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
    assert!(rules.prepare_local_setup().is_none());
    assert_eq!(rules.keys.approval, Slot::Found(ours()));
}

#[test]
fn a_stale_or_expired_confirmation_notes_that_nothing_changed() {
    let now = Instant::now();
    let (mut rules, _) = challenged(now);
    let confirm = rules.prepare_local_confirm().unwrap();
    let (ticket, _) = local_register(Some(press(&mut rules, confirm, now).unwrap()));
    assert!(
        rules
            .local_register_finished(
                &ticket,
                registered(&recorded_reply("typed_reused_is_stale")),
                now
            )
            .is_none()
    );
    assert_eq!(rules.local_note(), Some(LocalNote::Expired));
    assert_eq!(rules.local_state(), Some(LocalState::Off));

    let (mut rules, _) = challenged(now);
    rules.expire_tokens(now + Duration::from_secs(120));
    assert_eq!(rules.local_note(), Some(LocalNote::Expired));
}

#[test]
fn a_busy_registration_notes_to_wait() {
    let now = Instant::now();
    let mut rules = off(Slot::Found(ours()));
    let (ticket, _) = local_register(set_up(&mut rules, now));
    assert!(
        rules
            .local_register_finished(&ticket, registered(&refusal("fed_busy")), now)
            .is_none()
    );
    assert_eq!(rules.local_note(), Some(LocalNote::Wait));
    assert_eq!(rules.local_state(), Some(LocalState::Off));
}

#[test]
fn every_local_remove_refusal_notes_turn_off_failed() {
    let now = Instant::now();
    for result in [
        removed(&refusal("fed_busy")),
        removed(&refusal("fed_operator_app_only")),
        removed(&refusal("fed_operator_confirmation_stale")),
        removed(&refusal("fed_operator_confirmation_refused")),
        removed(&refusal("fed_something_new")),
        Err(Failure::Unreachable),
    ] {
        let mut rules = on();
        let ticket = turn_off(&mut rules, now);
        assert!(rules.local_remove_finished(&ticket, result).is_none());
        assert_eq!(rules.local_note(), Some(LocalNote::TurnOffFailed));
        // The registration stays as the last read found it, with no retry.
        assert_eq!(rules.local_state(), Some(LocalState::On));
        assert!(rules.prepare_local_turn_off().is_some());
    }
}

#[test]
fn every_other_settled_registration_refusal_notes_not_confirmed() {
    let now = Instant::now();
    let unshowable = serde_json::to_vec(&json!({
        "code": "fed_operator_typed_confirmation_required",
        "detail": {"confirm": "token", "summary": " "},
    }))
    .unwrap();
    for result in [
        registered(&recorded_reply("unstamped_direct")),
        registered(&refusal("fed_operator_confirmation_refused")),
        registered(&recorded_reply("route_closed")),
        registered(
            &serde_json::to_vec(&json!({
                "code": "fed_operator_confirmation_backoff",
                "detail": {"retry_after_ms": 30000},
                "message": "operator confirmation is backed off; no change made",
            }))
            .unwrap(),
        ),
        registered(&refusal("fed_not_enrolled")),
        registered(&refusal("fed_bad_request")),
        registered(
            &serde_json::to_vec(&json!({
                "code": "fed_approval_key_refused",
                "detail": {"reason": "bad_key"},
            }))
            .unwrap(),
        ),
        registered(&unshowable),
        Err(Failure::Unreachable),
        Err(Failure::Cancelled),
    ] {
        let mut rules = off(Slot::Found(ours()));
        let (ticket, _) = local_register(set_up(&mut rules, now));
        assert!(
            rules
                .local_register_finished(&ticket, result, now)
                .is_none()
        );
        assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
    }

    // Cancel on a typed confirmation is one of them.
    let (mut rules, attempt) = challenged(now);
    rules.cancel_local_confirmation(&attempt);
    assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
}

/// A set-up the person didn't confirm, or couldn't be asked about, notes
/// Connected Devices' own sentence; Set up is offered again as after any
/// refusal, and the next press clears the note.
#[test]
fn a_missing_confirmation_notes_connected_devices_sentence() {
    use crate::wire::operator_confirmation::samples::refusals;
    let now = Instant::now();
    let said = refusals("No change was made.")
        .into_iter()
        .map(|refusal| (serde_json::to_vec(&refusal).unwrap(), refusal.message))
        .chain([
            (
                recorded_reply("declined"),
                "You declined. No change was made.".into(),
            ),
            (
                recorded_reply("backoff"),
                "You declined a moment ago, so this computer didn't ask again. Try again in 30 \
                 seconds. No change was made."
                    .into(),
            ),
        ]);
    for (reply, sentence) in said {
        let mut rules = off(Slot::Found(ours()));
        let (ticket, _) = local_register(set_up(&mut rules, now));
        assert!(
            rules
                .local_register_finished(&ticket, registered(&reply), now)
                .is_none(),
            "nothing is sent again"
        );
        assert_eq!(rules.local_note(), Some(LocalNote::Unconfirmed(sentence)));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
        local_register(set_up(&mut rules, now));
        assert_eq!(rules.local_note(), None);
    }
}

#[test]
fn an_unknown_outcome_or_lost_reply_gets_no_note() {
    let now = Instant::now();
    let unknown = refusal("fed_outcome_unknown");
    for result in [registered(&unknown), Err(Failure::Malformed)] {
        let mut rules = off(Slot::Found(ours()));
        let (ticket, _) = local_register(set_up(&mut rules, now));
        local_read(rules.local_register_finished(&ticket, result, now));
        assert_eq!(rules.local_note(), None);
    }
    for result in [removed(&unknown), Err(Failure::Malformed)] {
        let mut rules = on();
        let ticket = turn_off(&mut rules, now);
        local_read(rules.local_remove_finished(&ticket, result));
        assert_eq!(rules.local_note(), None);
    }
}

#[test]
fn earlier_answers_never_restore_readiness_or_prove_absence() {
    let now = Instant::now();

    // On, then a refresh fails: not ready, though Turn off stays for the
    // registration nothing has written over. Looking at the store again,
    // even after it was locked, brings nothing back.
    let mut rules = on();
    let ticket = local_read(rules.read_local_status());
    rules.local_status_finished(&ticket, Err(Failure::Unreachable));
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));
    assert!(rules.prepare_local_turn_off().is_some());
    assert!(rules.prepare_local_setup().is_none());
    rules.observe_keys(keys(Slot::Blocked(KeyFailure::LockedOrUnavailable)));
    rules.observe_keys(keys(Slot::Found(ours())));
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));

    // Off, then a refresh fails: absence is no longer proven.
    let mut rules = off(Slot::Found(ours()));
    let ticket = local_read(rules.read_local_status());
    rules.local_status_finished(&ticket, Err(Failure::Malformed));
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));
    assert!(rules.prepare_local_setup().is_none());
    assert!(rules.prepare_local_turn_off().is_none());

    // Off, then a registration whose outcome is unknown and a failed read:
    // neither the absence from before nor a store observation stands in.
    let mut rules = off(Slot::Found(ours()));
    let (ticket, _) = local_register(set_up(&mut rules, now));
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&refusal("fed_outcome_unknown")),
        now,
    ));
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    rules.observe_keys(keys(Slot::Missing));
    rules.observe_keys(keys(Slot::Found(ours())));
    assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
    assert!(rules.prepare_local_setup().is_none());
    assert!(rules.prepare_local_turn_off().is_none());

    // On, then a Turn off whose answer was lost: the registration from
    // before is no proof either way.
    let mut rules = on();
    let ticket = turn_off(&mut rules, now);
    let read = local_read(rules.local_remove_finished(&ticket, Err(Failure::Malformed)));
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
    assert!(rules.prepare_local_turn_off().is_none());
}

#[test]
fn obsolete_completions_settle_nothing() {
    let now = Instant::now();

    // A read out when the press wrote is set aside: its answer may predate
    // the write, so it neither shows nor settles anything.
    let mut rules = off(Slot::Found(ours()));
    let early = local_read(rules.read_local_status());
    let (ticket, _) = local_register(set_up(&mut rules, now));
    rules.local_status_finished(&early, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::SettingUp));
    assert!(
        rules.read_local_status().is_none(),
        "no read while a write is out"
    );
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("register")),
        now,
    ));
    rules.local_status_finished(&early, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));

    // A completion for another kind of work, a ticket from other rules, or
    // a repeat changes nothing.
    assert!(
        rules
            .local_register_finished(&read, registered(&recorded_reply("register")), now)
            .is_none()
    );
    assert!(
        rules
            .local_remove_finished(&ticket, removed(&recorded_reply("remove")))
            .is_none()
    );
    let mut other = local_rules(Slot::Found(ours()));
    other.sequence = read.number - 1;
    let foreign = local_read(other.read_local_status());
    assert_eq!(foreign.number, read.number);
    rules.local_status_finished(&foreign, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::On));
    rules.local_status_finished(&read, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::On));

    // A registration answered after the connection changed settles nothing
    // and installs nothing.
    let mut rules = off(Slot::Found(ours()));
    let (ticket, _) = local_register(set_up(&mut rules, now));
    rules.observe_local_target(Some(here(2)));
    assert!(
        rules
            .local_register_finished(&ticket, registered(&recorded_reply("typed_challenge")), now)
            .is_none()
    );
    assert!(rules.local_confirmation().is_none());
    assert_eq!(rules.local_note(), None);
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
}

#[test]
fn turn_off_needs_this_desktops_current_registration() {
    let now = Instant::now();
    let mut rules = local_rules(Slot::Found(ours()));
    answer(&mut rules, &registered_status(RSA_SHA));
    assert!(rules.prepare_local_turn_off().is_none());

    for approval in [
        Slot::Missing,
        Slot::HalfMade(None),
        Slot::Blocked(KeyFailure::LockedOrUnavailable),
        Slot::Found(theirs()),
    ] {
        let mut rules = local_rules(approval);
        answer(&mut rules, &registered_status(P256_SHA));
        assert!(rules.prepare_local_turn_off().is_none());
        assert_ne!(rules.local_state(), Some(LocalState::On));
    }

    let mut rules = on();
    turn_off(&mut rules, now);
    assert!(
        rules.prepare_local_turn_off().is_none(),
        "one removal at a time"
    );
    assert!(rules.read_local_status().is_none());
}
