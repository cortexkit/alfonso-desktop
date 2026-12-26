//! Which key is this computer's own where the Credential Vault can keep one,
//! driven with the vault's recorded replies (`approver-key-v1`) and
//! constructed status answers from Connected Devices.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::json;

use super::local::{
    absent, answer, here, local_key, local_read, local_register, local_rules, ours, recorded_reply,
    refusal, registered_status, removed, status, theirs,
};
use super::*;
use crate::approval_registration::first_allow::{
    self, Carried, FirstAllow, Reviewed, SetupProgress,
};
use crate::approval_registration::local::vault_kept::switch_signing;
use crate::wire::paired_approval::vault_kept::{KeyRefusal, KeyState, read_key};

const NO_STORE: Slot<ApprovalKey> = Slot::Blocked(KeyFailure::NoStore);

fn samples() -> Value {
    serde_json::from_str(fixture!("approver-key-v1/samples.json")).unwrap()
}

/// The vault's recorded answer `name`, as this app reads it.
fn said(name: &str) -> Result<KeyState, KeyRefusal> {
    let samples = samples();
    let case = samples["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == name)
        .unwrap_or_else(|| panic!("no recorded case {name}"));
    read_key(Ok(&serde_json::to_vec(&case["body"]).unwrap()))
}

fn vaults() -> ApprovalKey {
    let point = URL_SAFE_NO_PAD
        .decode(samples()["public_key_b64url"].as_str().unwrap())
        .unwrap();
    ApprovalKey::from_public(ApprovalPublicKey::P256(
        point.as_slice().try_into().unwrap(),
    ))
    .unwrap()
}

fn vaults_fingerprint() -> String {
    samples()["key_fingerprint"].as_str().unwrap().to_owned()
}

fn look(rules: &mut Rules, approval: Slot<ApprovalKey>) {
    rules.observe_keys(Keys {
        approval,
        deposit: Slot::Missing,
    });
}

/// Rules over connection epoch 1 whose store was looked at and holds
/// `approval`.
fn looked(approval: Slot<ApprovalKey>) -> Rules {
    let mut rules = local_rules(approval.clone());
    look(&mut rules, approval);
    rules
}

/// The one call to the vault or Connected Devices in `action`, by its name,
/// checked to stay on this computer.
fn sent(action: Option<LocalAction>) -> (Ticket, &'static str) {
    let (ticket, plan) = match action.expect("a call") {
        LocalAction::Status(ticket, plan)
        | LocalAction::Register(ticket, plan)
        | LocalAction::Remove(ticket, plan)
        | LocalAction::Look(ticket, plan)
        | LocalAction::VaultStatus(ticket, plan)
        | LocalAction::VaultCreate(ticket, plan)
        | LocalAction::VaultDelete(ticket, plan) => (ticket, plan),
        LocalAction::Key(..) => panic!("key work in the system's store"),
    };
    let (op, params) = plan.for_test_connection(None).unwrap();
    assert_eq!(params, &json!({}));
    assert!(plan.for_test_connection(Some("paired")).is_err());
    (ticket, op.name())
}

/// Asks the vault, which must be due, and answers with the recorded `name`.
fn vault_answers(rules: &mut Rules, name: &str) {
    let (ticket, op) = sent(rules.read_vault_key());
    assert_eq!(op, "approver.key_status");
    assert!(rules.read_vault_key().is_none(), "one question at a time");
    rules.vault_key_finished(&ticket, said(name));
}

/// A computer without a store, where nothing is registered and the vault
/// holds no key.
fn off() -> Rules {
    let mut rules = looked(NO_STORE);
    answer(&mut rules, &absent());
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    rules
}

/// The same computer with the vault's key registered.
fn on() -> Rules {
    let mut rules = looked(NO_STORE);
    answer(&mut rules, &registered_status(&vaults_fingerprint()));
    vault_answers(&mut rules, "status-with-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::On));
    rules
}

/// The same computer with a key registered that nobody here has.
fn another() -> Rules {
    let mut rules = looked(NO_STORE);
    answer(&mut rules, &registered_status(&"ab".repeat(32)));
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
    rules
}

fn press(rules: &mut Rules, prepared: PreparedLocal) -> Option<LocalAction> {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let operation = prepared.operation();
    gate.authorize(operation.clone(), Press::Direct, now)
        .unwrap();
    let action = rules.start_local(prepared, &mut gate, now).unwrap();
    assert!(gate.consume(&operation, now).is_err(), "the press is used");
    Some(action)
}

fn set_up(rules: &mut Rules) -> Ticket {
    let prepared = rules.prepare_local_setup().expect("Set up is offered");
    assert!(prepared.kept_by_vault());
    assert_eq!(prepared.operation().kind, "approval_key.vault_setup");
    let (ticket, op) = sent(press(rules, prepared));
    assert_eq!(op, "approver.key_create");
    assert_eq!(rules.local_state(), Some(LocalState::SettingUp));
    ticket
}

/// Nothing of a system's store that works, or that is only locked, ever
/// leads to the vault.
#[test]
fn a_computer_with_a_store_never_asks_the_vault() {
    let ours_here = hex::encode(ours().fingerprint());
    for (slot, reply, state) in [
        (Slot::Missing, absent(), LocalState::Off),
        (Slot::Found(ours()), absent(), LocalState::Off),
        (
            Slot::Found(ours()),
            registered_status(&ours_here),
            LocalState::On,
        ),
        (
            Slot::Blocked(KeyFailure::LockedOrUnavailable),
            absent(),
            LocalState::KeyUnavailable,
        ),
        (
            Slot::Blocked(KeyFailure::LockedOrUnavailable),
            registered_status(&ours_here),
            LocalState::KeyUnavailable,
        ),
        (
            Slot::Blocked(KeyFailure::Backend),
            registered_status(&ours_here),
            LocalState::KeyUnavailable,
        ),
    ] {
        let mut rules = looked(slot.clone());
        answer(&mut rules, &reply);
        assert!(rules.read_vault_key().is_none(), "{slot:?}");
        assert_eq!(rules.local_state(), Some(state), "{slot:?}");
        assert!(!rules.vault_keeps_key());
        if let Some(prepared) = rules.prepare_local_setup() {
            assert!(!prepared.kept_by_vault());
        }
    }
}

/// Before the store was looked at, the rules can't know that it doesn't hold
/// the registered key.
#[test]
fn an_unread_store_asks_nothing_of_the_vault() {
    let mut rules = local_rules(Slot::Missing);
    answer(&mut rules, &registered_status(&"ab".repeat(32)));
    assert!(rules.read_vault_key().is_none());
}

#[test]
fn set_up_is_one_call_and_on_needs_both_answers() {
    let mut rules = off();
    let ticket = set_up(&mut rules);
    let (read, op) = sent(rules.vault_create_finished(&ticket, said("create")));
    assert_eq!(op, "callosum.local_approval_key_status");
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    assert!(
        rules.read_vault_key().is_none(),
        "asked only once the registration was read"
    );
    rules.local_status_finished(&read, status(&registered_status(&vaults_fingerprint())));
    assert_eq!(
        rules.local_state(),
        Some(LocalState::Reading),
        "the make's own answer is no proof"
    );
    vault_answers(&mut rules, "status-with-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::On));
    assert!(rules.read_vault_key().is_none());
    assert!(rules.prepare_local_setup().is_none());
    // The vault registered the key with itself, and nothing that signs with
    // the system's store may take this registration for its own.
    assert!(rules.vault_key().is_none());
    assert!(rules.local_binding().is_none());
    assert!(rules.vault_keeps_key());
}

#[test]
fn a_registered_key_the_vault_does_not_hold_is_another_one() {
    let mut rules = looked(NO_STORE);
    answer(&mut rules, &registered_status(&vaults_fingerprint()));
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
    assert!(rules.prepare_local_turn_off().is_none());
    assert!(rules.prepare_local_setup().is_none());
}

/// The person set up Windows Hello after the vault made the key.
#[test]
fn a_store_that_comes_later_leaves_the_vaults_key_in_use() {
    for slot in [Slot::Missing, Slot::Found(theirs())] {
        let mut rules = looked(slot);
        answer(&mut rules, &registered_status(&vaults_fingerprint()));
        assert_ne!(rules.local_state(), Some(LocalState::On));
        vault_answers(&mut rules, "status-with-a-key");
        assert_eq!(rules.local_state(), Some(LocalState::On));
        assert!(rules.vault_keeps_key());
        assert!(rules.vault_key().is_none());
        assert!(rules.local_binding().is_none());
        // Turn off removes the vault's key. The next set-up is the store's.
        let turn_off = rules.prepare_local_turn_off().unwrap();
        let (ticket, op) = sent(press(&mut rules, turn_off));
        assert_eq!(op, "approver.key_delete");
        let read = local_read(rules.vault_delete_finished(&ticket, said("delete")));
        rules.local_status_finished(&read, status(&absent()));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
        assert!(rules.read_vault_key().is_none());
        assert!(!rules.prepare_local_setup().unwrap().kept_by_vault());
    }
}

/// With a store, each registration it doesn't know is asked about once.
/// Until the vault has said whether it holds that key, nothing says whose it
/// is, and nothing is offered.
#[test]
fn an_unknown_registration_is_asked_about_once() {
    for reply in [
        "status-without-a-key",
        "not-found-direct-without-the-mark-approver.key_status",
    ] {
        let mut rules = looked(Slot::Found(ours()));
        answer(&mut rules, &registered_status(&"ab".repeat(32)));
        assert_eq!(rules.local_state(), Some(LocalState::Reading));
        assert!(rules.prepare_local_replace().is_none());
        vault_answers(&mut rules, reply);
        assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
        assert!(!rules.vault_keeps_key());
        answer(&mut rules, &registered_status(&"ab".repeat(32)));
        look(&mut rules, Slot::Found(ours()));
        assert!(rules.read_vault_key().is_none(), "the same registration");
        answer(&mut rules, &registered_status(&"cd".repeat(32)));
        assert!(rules.read_vault_key().is_some(), "another registration");
    }
}

#[test]
fn a_vault_that_does_not_serve_this_app_offers_nothing() {
    let mut rules = looked(NO_STORE);
    answer(&mut rules, &absent());
    vault_answers(
        &mut rules,
        "not-found-direct-without-the-mark-approver.key_status",
    );
    assert_eq!(rules.local_state(), Some(LocalState::NotServed));
    assert!(rules.prepare_local_setup().is_none());
    assert!(!rules.answered_elsewhere(), "the row's own words say why");
    // It may have been updated since: Check again asks it afresh.
    let read = local_read(rules.check_local_again());
    rules.local_status_finished(&read, status(&absent()));
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    // A vault that stops serving it between the two calls.
    let mut rules = off();
    let ticket = set_up(&mut rules);
    let refused = said("not-found-direct-without-the-mark-approver.key_create");
    assert!(rules.vault_create_finished(&ticket, refused).is_none());
    assert_eq!(rules.local_state(), Some(LocalState::NotServed));
}

#[test]
fn a_question_that_failed_is_asked_again_after_the_next_read() {
    let mut rules = looked(NO_STORE);
    answer(&mut rules, &absent());
    let (ticket, _) = sent(rules.read_vault_key());
    rules.vault_key_finished(&ticket, Err(KeyRefusal::Lost));
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));
    assert!(rules.read_vault_key().is_none(), "not by itself");
    answer(&mut rules, &absent());
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::Off));
}

#[test]
fn an_answer_over_an_earlier_connection_says_nothing() {
    let mut rules = looked(NO_STORE);
    answer(&mut rules, &absent());
    let (ticket, _) = sent(rules.read_vault_key());
    rules.observe_local_target(Some(here(2)));
    answer(&mut rules, &registered_status(&vaults_fingerprint()));
    rules.vault_key_finished(&ticket, said("status-with-a-key"));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    vault_answers(&mut rules, "status-with-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::On));
}

/// Connected Devices couldn't be asked: nothing goes on until the person
/// checks again.
#[test]
fn a_registration_that_could_not_be_asked_for_waits_for_check_again() {
    let mut rules = off();
    let ticket = set_up(&mut rules);
    let refused = said("refused-create-not-ready");
    assert!(rules.vault_create_finished(&ticket, refused).is_none());
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));
    assert!(rules.local_setup_unavailable());
    answer(&mut rules, &absent());
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));
    assert!(rules.prepare_local_setup().is_none());
    let read = local_read(rules.check_local_again());
    rules.local_status_finished(&read, status(&absent()));
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    assert!(rules.prepare_local_setup().is_some());
}

#[test]
fn a_make_refused_for_another_key_leads_to_that_key() {
    let mut rules = off();
    let ticket = set_up(&mut rules);
    let refused = said("refused-create-another-key-is-registered");
    let read = local_read(rules.vault_create_finished(&ticket, refused));
    rules.local_status_finished(&read, status(&registered_status(&"ef".repeat(32))));
    vault_answers(&mut rules, "status-after-a-refused-create");
    assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
    assert_eq!(rules.local_note(), None, "the row itself says it");
}

#[test]
fn a_make_refused_without_a_reason_is_noted_and_nothing_follows() {
    for refused in [
        said("refused-create-not-authorized"),
        Err(KeyRefusal::NotSent),
        Err(KeyRefusal::Refused("something_new".into())),
    ] {
        let mut rules = off();
        let ticket = set_up(&mut rules);
        assert!(rules.vault_create_finished(&ticket, refused).is_none());
        assert_eq!(rules.local_state(), Some(LocalState::Off));
        assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
    }
}

/// The make may have gone through: the reads say what it left, and it isn't
/// sent again.
#[test]
fn a_lost_make_is_settled_by_reading() {
    let mut rules = off();
    let ticket = set_up(&mut rules);
    let read = local_read(rules.vault_create_finished(&ticket, Err(KeyRefusal::Lost)));
    assert!(
        rules
            .vault_create_finished(&ticket, said("create"))
            .is_none()
    );
    rules.local_status_finished(&read, status(&registered_status(&vaults_fingerprint())));
    vault_answers(&mut rules, "status-with-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::On));
}

#[test]
fn turn_off_removes_the_vaults_key() {
    let mut rules = on();
    let prepared = rules.prepare_local_turn_off().unwrap();
    let operation = prepared.operation();
    assert_eq!(operation.kind, "approval_key.vault_turn_off");
    assert_eq!(operation.choice, vaults_fingerprint());
    let (ticket, op) = sent(press(&mut rules, prepared));
    assert_eq!(op, "approver.key_delete");
    assert_eq!(rules.local_state(), Some(LocalState::TurningOff));
    let read = local_read(rules.vault_delete_finished(&ticket, said("delete")));
    rules.local_status_finished(&read, status(&absent()));
    vault_answers(&mut rules, "status-after-delete");
    assert_eq!(rules.local_state(), Some(LocalState::Off));

    let mut rules = on();
    let prepared = rules.prepare_local_turn_off().unwrap();
    let (ticket, _) = sent(press(&mut rules, prepared));
    let refused = Err(KeyRefusal::Later("store_error".into()));
    assert!(rules.vault_delete_finished(&ticket, refused).is_none());
    assert_eq!(rules.local_state(), Some(LocalState::On));
    assert_eq!(rules.local_note(), Some(LocalNote::TurnOffFailed));
}

/// A read that failed keeps Turn off, as with any other key.
#[test]
fn a_failed_read_keeps_turn_off() {
    let mut rules = on();
    let read = local_read(rules.read_local_status());
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    assert_eq!(rules.local_state(), Some(LocalState::CheckFailed));
    let prepared = rules.prepare_local_turn_off().unwrap();
    assert_eq!(prepared.operation().kind, "approval_key.vault_turn_off");
}

#[test]
fn set_up_again_removes_the_key_it_names_and_then_makes_one() {
    let mut rules = another();
    let prepared = rules.prepare_local_replace().unwrap();
    let operation = prepared.operation();
    assert_eq!(operation.kind, "approval_key.vault_replace");
    assert_eq!(operation.choice, "ab".repeat(32));
    let (looks, op) = sent(press(&mut rules, prepared));
    assert_eq!(op, "callosum.local_approval_key_status");
    assert_eq!(rules.local_state(), Some(LocalState::SettingUp));
    let still = status(&registered_status(&"ab".repeat(32)));
    let (removes, op) = sent(rules.local_look_finished(&looks, still));
    assert_eq!(op, "callosum.local_approval_key_remove");
    let gone = removed(&recorded_reply("remove"));
    let (checks, op) = sent(rules.local_remove_finished(&removes, gone));
    assert_eq!(op, "callosum.local_approval_key_status");
    let (makes, op) = sent(rules.local_look_finished(&checks, status(&absent())));
    assert_eq!(op, "approver.key_create");
    let read = local_read(rules.vault_create_finished(&makes, said("create")));
    rules.local_status_finished(&read, status(&registered_status(&vaults_fingerprint())));
    vault_answers(&mut rules, "status-with-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::On));
}

/// The key the press named is no longer the registered one.
#[test]
fn set_up_again_removes_no_other_key() {
    let mut rules = another();
    let prepared = rules.prepare_local_replace().unwrap();
    let (looks, _) = sent(press(&mut rules, prepared.clone()));
    let other = status(&registered_status(&"cd".repeat(32)));
    assert!(rules.local_look_finished(&looks, other).is_none());
    assert_eq!(rules.local_note(), Some(LocalNote::AnotherSince));
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
    assert_eq!(rules.local_note(), Some(LocalNote::AnotherSince));
    assert_eq!(
        rules.prepare_local_replace().unwrap().operation().choice,
        "cd".repeat(32),
        "another press names what is there now"
    );
    // One drawn for the earlier key starts nothing.
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    assert!(matches!(
        rules.start_local(prepared, &mut gate, now),
        Err(SetupError::Stale)
    ));
}

#[test]
fn set_up_again_makes_nothing_while_a_key_may_still_be_registered() {
    let removing = |rules: &mut Rules| {
        let prepared = rules.prepare_local_replace().unwrap();
        let (looks, _) = sent(press(rules, prepared));
        let still = status(&registered_status(&"ab".repeat(32)));
        sent(rules.local_look_finished(&looks, still)).0
    };
    // The removal was refused.
    let mut rules = another();
    let removes = removing(&mut rules);
    let refused = removed(&refusal("fed_busy"));
    assert!(rules.local_remove_finished(&removes, refused).is_none());
    assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
    assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
    // It was lost, and the key is still there.
    let mut rules = another();
    let removes = removing(&mut rules);
    let lost = Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown));
    let (checks, _) = sent(rules.local_remove_finished(&removes, lost));
    let still = status(&registered_status(&"ab".repeat(32)));
    assert!(rules.local_look_finished(&checks, still).is_none());
    assert_eq!(rules.local_note(), Some(LocalNote::NotConfirmed));
    // Nothing says whether it is gone.
    let mut rules = another();
    let removes = removing(&mut rules);
    let gone = removed(&recorded_reply("remove"));
    let (checks, _) = sent(rules.local_remove_finished(&removes, gone));
    assert!(
        rules
            .local_look_finished(&checks, Err(Failure::Unreachable))
            .is_none()
    );
    assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
}

/// The service checks the person for this key, so this app's own check of
/// them, or its absence, changes nothing.
#[test]
fn the_vaults_key_needs_no_check_of_this_apps() {
    let mut rules = off();
    rules.observe_local_check(false);
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    assert!(rules.prepare_local_setup().is_some());
    let mut rules = on();
    rules.observe_local_check(false);
    assert_eq!(rules.local_state(), Some(LocalState::On));
}

/// The app has the vault sign. Were that switched off, this computer's own
/// requests would be left to the phone, but never where a store holds the key.
#[test]
fn only_a_vault_that_does_not_sign_leaves_requests_to_the_phone() {
    for rules in [off(), on(), another()] {
        assert!(!rules.answered_elsewhere());
        let _off = switch_signing(false);
        assert!(rules.answered_elsewhere());
    }
    let mut rules = looked(Slot::Found(ours()));
    answer(&mut rules, &absent());
    let _off = switch_signing(false);
    assert!(!rules.answered_elsewhere());
}

/// The vault had no key when it should have signed: nothing it said before
/// counts, and both are asked again. A registration that went with the key
/// leaves approvals off here, and one that stayed is another key's.
#[test]
fn a_key_the_vault_lost_is_read_afresh() {
    for (reply, state) in [
        (absent(), LocalState::Off),
        (
            registered_status(&vaults_fingerprint()),
            LocalState::DifferentKey,
        ),
    ] {
        let mut rules = on();
        rules.vault_key_gone();
        assert_eq!(rules.local_state(), Some(LocalState::Reading));
        let read = local_read(rules.check_local_again());
        rules.local_status_finished(&read, status(&reply));
        vault_answers(&mut rules, "status-without-a-key");
        assert_eq!(rules.local_state(), Some(state));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Request;

impl Reviewed for Request {
    fn operation(&self) -> Operation {
        Operation {
            kind: "test.answer",
            target: "card".into(),
            choice: "allow".into(),
        }
    }
}

fn first(rules: &mut Rules, now: Instant) -> (Ticket, Carried<Request>) {
    let setup = rules.prepare_local_setup().unwrap();
    let press = FirstAllow::new(setup, Request).expect("Set up's own press");
    let mut gate = Gate::settled(now);
    gate.authorize(press.operation(), Press::Direct, now)
        .unwrap();
    let (action, carried) = rules.start_first_allow(press, &mut gate, now).unwrap();
    let (ticket, op) = sent(Some(action));
    assert_eq!(op, "approver.key_create");
    (ticket, carried)
}

/// The first Allow's set-up is done only once both answers name the vault's
/// key, and its answer may then be signed with exactly that one.
#[test]
fn a_first_allow_ends_with_the_vaults_key() {
    let now = Instant::now();
    // A make whose answer was lost ends the same way.
    for made in [said("create"), Err(KeyRefusal::Lost)] {
        let mut rules = off();
        let (ticket, carried) = first(&mut rules, now);
        let progress = |rules: &Rules| rules.first_allow_progress(carried.run());
        assert_eq!(progress(&rules), SetupProgress::UnderWay);
        let read = local_read(rules.vault_create_finished(&ticket, made));
        assert_eq!(progress(&rules), SetupProgress::UnderWay);
        rules.local_status_finished(&read, status(&registered_status(&vaults_fingerprint())));
        assert_eq!(
            progress(&rules),
            SetupProgress::UnderWay,
            "the vault still has to say that it holds this key"
        );
        vault_answers(&mut rules, "status-with-a-key");
        assert_eq!(progress(&rules), SetupProgress::Registered);
        assert_eq!(
            carried.redeem(&rules, &Request, now + first_allow::CHAIN),
            Some(&vaults())
        );
    }
}

#[test]
fn a_first_allow_whose_set_up_fails_carries_nothing_on() {
    let now = Instant::now();
    let mut rules = off();
    let (ticket, carried) = first(&mut rules, now);
    rules.vault_create_finished(&ticket, said("refused-create-not-ready"));
    assert_eq!(
        rules.first_allow_progress(carried.run()),
        SetupProgress::Ended
    );
    assert_eq!(carried.redeem(&rules, &Request, now), None);
}

/// Rules with a store that holds `slot`, over a registered key that neither
/// it nor the vault has.
fn stranger(slot: Slot<ApprovalKey>) -> Rules {
    let gone = slot == Slot::Missing;
    let mut rules = looked(slot);
    answer(&mut rules, &registered_status(&"ab".repeat(32)));
    vault_answers(&mut rules, "status-without-a-key");
    let state = if gone {
        LocalState::KeyGone
    } else {
        LocalState::DifferentKey
    };
    assert_eq!(rules.local_state(), Some(state));
    assert!(rules.prepare_local_setup().is_none());
    assert!(rules.prepare_local_turn_off().is_none());
    rules
}

/// Presses Set up again and has the first read answer that the key the press
/// named is still registered: the work on the store that follows.
fn replacing(rules: &mut Rules) -> Ticket {
    let prepared = rules.prepare_local_replace().unwrap();
    let (looks, op) = sent(press(rules, prepared));
    assert_eq!(op, "callosum.local_approval_key_status");
    assert_eq!(rules.local_state(), Some(LocalState::SettingUp));
    let still = status(&registered_status(&"ab".repeat(32)));
    let ticket = local_key(
        rules.local_look_finished(&looks, still),
        KeyAction::MakeIfAbsent,
    );
    assert!(rules.begin_local_key(&ticket, []));
    ticket
}

/// The same up to the one registration, of the key the store holds then.
fn registering(rules: &mut Rules) -> Ticket {
    let ticket = replacing(rules);
    look(rules, Slot::Found(ours()));
    let (ticket, params) =
        local_register(rules.local_key_finished(&ticket, Ok(MadeKey::Approval(ours()))));
    let sent = params["public_key_b64url"].as_str().unwrap();
    let point = URL_SAFE_NO_PAD.decode(sent).unwrap();
    assert_eq!(
        crate::approval_registration::fingerprint(&point),
        ours().fingerprint()
    );
    ticket
}

/// The registered key is replaced in one step: the key found in the store, or
/// one made there first, is registered once, and nothing is removed.
#[test]
fn a_key_of_the_store_takes_the_place_of_one_that_is_gone() {
    for slot in [Slot::Missing, Slot::Found(ours())] {
        let mut rules = stranger(slot);
        let operation = rules.prepare_local_replace().unwrap().operation();
        assert_eq!(operation.kind, "approval_key.local_replace");
        assert!(operation.choice.contains(&"ab".repeat(32)));
        let ticket = registering(&mut rules);
        let ours_here = registered_status(&hex::encode(ours().fingerprint()));
        let done = super::local::registered(&ours_here);
        let read = local_read(rules.local_register_finished(&ticket, done, Instant::now()));
        rules.local_status_finished(&read, status(&ours_here));
        assert_eq!(rules.local_state(), Some(LocalState::On));
        assert!(rules.local_on_since_change());
        assert_eq!(rules.vault_key(), Some(&ours()), "what the vault is told");
        assert!(rules.read_vault_key().is_none());
    }
}

/// The person doesn't confirm: the earlier registration stands, and the same
/// is offered again.
#[test]
fn a_replacement_that_is_not_confirmed_leaves_the_registration() {
    let mut rules = stranger(Slot::Missing);
    let ticket = registering(&mut rules);
    let declined = Err(Failure::Refused(ConfirmRefusal::Unconfirmed {
        code: "operator_confirmation_declined".into(),
        sentence: "Not confirmed.".into(),
        declined: true,
    }));
    assert!(
        rules
            .local_register_finished(&ticket, declined, Instant::now())
            .is_none()
    );
    // The key made for it stays in the store, for the next press.
    assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
    assert_eq!(
        rules.local_note(),
        Some(LocalNote::Unconfirmed("Not confirmed.".into()))
    );
    let again = rules.prepare_local_replace().unwrap().operation();
    assert!(again.choice.contains(&"ab".repeat(32)));
}

/// An answer that was lost: nothing is offered or sent before a read has said
/// what is registered.
#[test]
fn a_lost_replacement_is_settled_by_reading() {
    let lost = || Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown));
    let mut rules = stranger(Slot::Missing);
    let ticket = registering(&mut rules);
    let read = local_read(rules.local_register_finished(&ticket, lost(), Instant::now()));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    assert!(rules.prepare_local_replace().is_none());
    assert!(rules.prepare_local_setup().is_none());
    rules.local_status_finished(&read, Err(Failure::Unreachable));
    assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
    assert!(rules.prepare_local_replace().is_none());
    // It didn't arrive after all.
    answer(&mut rules, &registered_status(&"ab".repeat(32)));
    assert_eq!(rules.local_state(), Some(LocalState::Reading));
    vault_answers(&mut rules, "status-without-a-key");
    assert_eq!(rules.local_state(), Some(LocalState::DifferentKey));
    assert!(rules.prepare_local_replace().is_some());
}

/// A store that is locked or can't be read may still hold the registered
/// key: nothing is offered, and a press that finds it so sends nothing.
#[test]
fn a_store_that_cannot_be_read_replaces_nothing() {
    for failure in [KeyFailure::LockedOrUnavailable, KeyFailure::Backend] {
        let mut rules = looked(Slot::Blocked(failure));
        answer(&mut rules, &registered_status(&"ab".repeat(32)));
        assert_eq!(rules.local_state(), Some(LocalState::KeyUnavailable));
        assert!(rules.prepare_local_replace().is_none());

        let mut rules = stranger(Slot::Missing);
        let ticket = replacing(&mut rules);
        look(&mut rules, Slot::Blocked(failure));
        assert!(rules.local_key_finished(&ticket, Err(failure)).is_none());
        assert_eq!(rules.local_state(), Some(LocalState::KeyUnavailable));
        assert!(rules.prepare_local_replace().is_none());
    }
    // Nor does a computer that can't check the person now.
    let mut rules = stranger(Slot::Missing);
    rules.observe_local_check(false);
    assert_eq!(rules.local_state(), Some(LocalState::CheckUnavailable));
    assert!(rules.prepare_local_replace().is_none());
}

/// What the press named has changed when its work comes to it.
#[test]
fn a_replacement_ends_where_another_key_is_registered_or_the_old_one_is_back() {
    let mut rules = stranger(Slot::Missing);
    let prepared = rules.prepare_local_replace().unwrap();
    let (looks, _) = sent(press(&mut rules, prepared));
    let other = status(&registered_status(&"cd".repeat(32)));
    assert!(rules.local_look_finished(&looks, other).is_none());
    assert_eq!(rules.local_note(), Some(LocalNote::AnotherSince));

    // The store has the registered key after all.
    let ours_here = registered_status(&hex::encode(ours().fingerprint()));
    let mut rules = looked(Slot::Missing);
    answer(&mut rules, &ours_here);
    vault_answers(&mut rules, "status-without-a-key");
    let prepared = rules.prepare_local_replace().unwrap();
    let (looks, _) = sent(press(&mut rules, prepared));
    let ticket = local_key(
        rules.local_look_finished(&looks, status(&ours_here)),
        KeyAction::MakeIfAbsent,
    );
    look(&mut rules, Slot::Found(ours()));
    let found = Ok(MadeKey::Approval(ours()));
    assert!(rules.local_key_finished(&ticket, found).is_none());
    assert_eq!(rules.local_state(), Some(LocalState::On));
}
