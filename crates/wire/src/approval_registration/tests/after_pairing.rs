//! Set-up on the person's yes to a pairing: one confirmation that names the
//! pairing's window, only for the keys the yes named, and a press after it
//! that asks for itself again.

use super::*;

const WINDOW: u64 = 4294967297;

fn sent(plan: &Plan) -> &Value {
    plan.for_test_connection(None).unwrap().1
}

/// The computer said that it holds no key of this desktop.
fn known(keys: Keys) -> Rules {
    let mut rules = rules(keys);
    let none = StatusReply::None(facts(A, APPROVAL_SHA).pairing);
    rules.observe_status(A, &none);
    rules
}

fn start_on_yes(rules: &mut Rules) -> Option<Action> {
    rules.start_after_pairing(A, WINDOW, &[6; 32], approval().fingerprint())
}

fn refused(refusal: ConfirmRefusal) -> Result<ConfirmReply, Failure<ConfirmRefusal>> {
    Err(Failure::Refused(refusal))
}

#[test]
fn the_confirmation_names_the_window_and_the_vault_follows() {
    let now = Instant::now();
    let mut rules = known(found());
    let (ticket, plan) = confirm(start_on_yes(&mut rules));
    assert_eq!(sent(&plan)["window_id"], WINDOW);
    assert_eq!(rules.after_pairing(A), AfterPairing::Working);
    assert!(start_on_yes(&mut rules).is_none(), "it went out twice");
    let registered = Ok(ConfirmReply::Registered(facts(A, APPROVAL_SHA)));
    let (ticket, _) = vault(rules.confirm_finished(&ticket, registered, now));
    let read = read(rules.vault_finished(&ticket, Ok(PhoneKeysReply::Stored)));
    assert_eq!(rules.after_pairing(A), AfterPairing::Working);
    let reply = Ok(StatusReply::Registered(facts(A, APPROVAL_SHA)));
    rules.status_finished(&read, observed(reply));
    assert_eq!(rules.after_pairing(A), AfterPairing::Registered);
}

/// The yes names one approval key and one device key, and says nothing of a
/// computer that hasn't said what it holds.
#[test]
fn nothing_starts_for_other_keys_or_a_computer_not_read_yet() {
    let mut unread = rules(found());
    assert!(!unread.knows(A));
    assert!(start_on_yes(&mut unread).is_none());
    let mut rules = known(found());
    assert!(rules.knows(A));
    let other = alternate_approval().fingerprint();
    assert!(
        rules
            .start_after_pairing(A, WINDOW, &[6; 32], other)
            .is_none()
    );
    let mine = approval().fingerprint();
    assert!(
        rules
            .start_after_pairing(A, WINDOW, &[7; 32], mine)
            .is_none()
    );
    let mut missing = known(Keys {
        approval: Slot::Missing,
        deposit: Slot::Missing,
    });
    assert!(start_on_yes(&mut missing).is_none(), "it would make a key");
}

/// A computer that isn't connected yet used nothing up: the same request may
/// go again.
#[test]
fn a_computer_not_connected_yet_can_be_asked_the_same_again() {
    let now = Instant::now();
    let mut rules = known(found());
    for _ in 0..3 {
        let (ticket, plan) = confirm(start_on_yes(&mut rules));
        assert_eq!(sent(&plan)["window_id"], WINDOW);
        let refusal = ConfirmRefusal::PeerUnreachable {
            retryable: Some(true),
        };
        assert!(
            rules
                .confirm_finished(&ticket, refused(refusal), now)
                .is_none()
        );
        assert_eq!(rules.after_pairing(A), AfterPairing::NotConnected);
    }
}

/// A yes that no longer counts leaves the row as if nothing had been sent,
/// and the person's own press asks again, without the window.
#[test]
fn a_stale_yes_leaves_set_up_to_a_press_that_asks_for_itself() {
    let now = Instant::now();
    let mut rules = known(found());
    let (ticket, _) = confirm(start_on_yes(&mut rules));
    let stale = refused(ConfirmRefusal::ConfirmationStale);
    assert!(rules.confirm_finished(&ticket, stale, now).is_none());
    assert_eq!(rules.after_pairing(A), AfterPairing::Ended);
    assert_eq!(
        rules.connected_devices(A),
        Some(ConnectedDevices::NotRegistered)
    );
    let (ticket, plan) = confirm(start(&mut rules, A, now));
    assert!(sent(&plan).get("window_id").is_none());
    // On a press of its own, a stale confirmation is an error to read.
    let stale = refused(ConfirmRefusal::ConfirmationStale);
    rules.confirm_finished(&ticket, stale, now);
    assert!(matches!(
        rules.connected_devices(A),
        Some(ConnectedDevices::Failed(_))
    ));
}

/// A lost answer is followed by a read, never by the same confirmation.
#[test]
fn a_lost_answer_is_read_and_not_sent_again() {
    let mut rules = known(found());
    let (ticket, _) = confirm(start_on_yes(&mut rules));
    let lost = refused(ConfirmRefusal::OutcomeUnknown);
    let read = read(rules.confirm_finished(&ticket, lost, Instant::now()));
    assert!(start_on_yes(&mut rules).is_none());
    let none = Ok(StatusReply::None(facts(A, APPROVAL_SHA).pairing));
    assert!(rules.status_finished(&read, observed(none)).is_none());
    assert_eq!(rules.after_pairing(A), AfterPairing::Ended);
}

/// Making the deposit key comes first, as after a press. When that fails, a
/// later press doesn't inherit the window.
#[test]
fn the_window_goes_with_a_failed_key() {
    let now = Instant::now();
    let keys = Keys {
        approval: Slot::Found(approval()),
        deposit: Slot::Missing,
    };
    for fails in [false, true] {
        let mut rules = known(keys.clone());
        let Some(Action::Key(ticket, KeyKind::Deposit, _)) = start_on_yes(&mut rules) else {
            panic!("the deposit key comes first");
        };
        if !fails {
            let made = rules.key_finished(&ticket, Ok(MadeKey::Deposit(DEPOSIT)));
            assert_eq!(sent(&confirm(made).1)["window_id"], WINDOW);
            continue;
        }
        assert!(
            rules
                .key_finished(&ticket, Err(KeyFailure::Backend))
                .is_none()
        );
        assert_eq!(rules.after_pairing(A), AfterPairing::Ended);
        rules.observe_keys(found());
        let (_, plan) = confirm(start(&mut rules, A, now));
        assert!(sent(&plan).get("window_id").is_none());
    }
}

/// The yes counted only on the connection to this computer it was given on:
/// once that is replaced, a key still being made leads to nothing, and an
/// answer over the old one settles nothing.
#[test]
fn a_new_connection_to_this_computer_ends_it() {
    let target = |epoch| {
        Some(LocalTarget {
            computer: "here".into(),
            epoch,
        })
    };
    let mut rules = known(found());
    rules.observe_local_target(target(1));
    let (ticket, _) = confirm(start_on_yes(&mut rules));
    assert_eq!(ticket.epoch(), Some(1));
    rules.observe_local_target(target(2));
    assert!(!rules.is_out(&ticket));
    assert!(start_on_yes(&mut rules).is_none());

    let mut rules = known(Keys {
        approval: Slot::Found(approval()),
        deposit: Slot::Missing,
    });
    rules.observe_local_target(target(1));
    let Some(Action::Key(ticket, ..)) = start_on_yes(&mut rules) else {
        panic!("the deposit key comes first");
    };
    rules.observe_local_target(target(2));
    let made = Ok(MadeKey::Deposit(DEPOSIT));
    assert!(rules.key_finished(&ticket, made).is_none());
}

/// Stopped, no further step goes out, and the answer to one that is out
/// starts nothing.
#[test]
fn a_stopped_set_up_sends_nothing_more() {
    let mut rules = known(found());
    let (ticket, _) = confirm(start_on_yes(&mut rules));
    rules.stop_after_pairing(A);
    assert!(!rules.is_out(&ticket));
    let registered = Ok(ConfirmReply::Registered(facts(A, APPROVAL_SHA)));
    assert!(
        rules
            .confirm_finished(&ticket, registered, Instant::now())
            .is_none()
    );
}
