//! The first Allow's set-up and what its press still allows afterwards, with
//! the replies recorded in `local-approval-key-v1.3`. What each kind of
//! request compares is tested beside its own rules; here a number stands in
//! for the request.

use super::local::{
    P256_SHA, absent, answer, here, local_key, local_read, local_register, off, ours,
    recorded_reply, registered, registered_status, status, theirs, turn_off,
};
use super::*;
use crate::approval_registration::first_allow::{
    self as rules_of, CHAIN, Carried, FirstAllow, Reviewed, SetupProgress,
};
use crate::gate::Refusal;

/// A request, by the number of what it showed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Request(u64);

impl Reviewed for Request {
    fn operation(&self) -> Operation {
        Operation {
            kind: "test.answer",
            target: "card".into(),
            choice: format!("allow:{}", self.0),
        }
    }
}

fn drawn(rules: &Rules) -> FirstAllow<Request> {
    let setup = rules.prepare_local_setup().expect("set-up can start");
    FirstAllow::new(setup, Request(1)).expect("Set up's own press")
}

fn press(rules: &mut Rules, now: Instant) -> (LocalAction, Carried<Request>) {
    let press = drawn(rules);
    let mut gate = Gate::settled(now);
    let operation = press.operation();
    gate.authorize(operation.clone(), Press::Direct, now)
        .unwrap();
    let started = rules.start_first_allow(press, &mut gate, now).unwrap();
    assert_eq!(
        gate.consume(&operation, now),
        Err(Refusal::NotAuthorized),
        "the press is used up"
    );
    started
}

/// Pressed with this desktop's key in the store, and registered: the read
/// that follows is still out.
fn registering(now: Instant) -> (Rules, Carried<Request>, Ticket) {
    let mut rules = off(Slot::Found(ours()));
    let (action, carried) = press(&mut rules, now);
    let (ticket, _) = local_register(Some(action));
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("register")),
        now,
    ));
    (rules, carried, read)
}

/// The same with the read answered: this set-up is done.
fn done(now: Instant) -> (Rules, Carried<Request>) {
    let (mut rules, carried, read) = registering(now);
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(
        rules.first_allow_progress(carried.run()),
        SetupProgress::Registered
    );
    (rules, carried)
}

#[test]
fn one_press_names_the_set_up_and_the_answer_in_full() {
    let rules = off(Slot::Found(ours()));
    let press = drawn(&rules);
    let setup = rules.prepare_local_setup().unwrap().operation();
    let operation = press.operation();
    assert_eq!(operation.kind, "approval_key.first_allow");
    assert_eq!(operation.target, setup.target);
    for part in [
        setup.kind,
        &setup.target,
        &setup.choice,
        "test.answer",
        "card",
        "allow:1",
    ] {
        assert!(
            operation.choice.contains(&format!("{}:{part}", part.len())),
            "{part} in {}",
            operation.choice
        );
    }
    let other = FirstAllow::new(rules.prepare_local_setup().unwrap(), Request(2)).unwrap();
    assert_ne!(
        other.operation(),
        operation,
        "another answer, another press"
    );
}

#[test]
fn only_set_up_itself_can_carry_an_answer() {
    let mut rules = off(Slot::Found(ours()));
    answer(&mut rules, &registered_status(P256_SHA));
    let turn_off = rules.prepare_local_turn_off().unwrap();
    assert!(FirstAllow::new(turn_off, Request(1)).is_none());
}

/// An authorization for the set-up alone, or for another answer, starts
/// nothing: no key is made and nothing is registered.
#[test]
fn a_press_for_less_than_both_parts_starts_nothing() {
    let now = Instant::now();
    let mut rules = off(Slot::Found(ours()));
    let setup = rules.prepare_local_setup().unwrap().operation();
    let other = FirstAllow::new(rules.prepare_local_setup().unwrap(), Request(2))
        .unwrap()
        .operation();
    for authorized in [setup, Request(1).operation(), other] {
        let mut gate = Gate::settled(now);
        gate.authorize(authorized, Press::Direct, now).unwrap();
        let press = drawn(&rules);
        assert!(matches!(
            rules.start_first_allow(press, &mut gate, now),
            Err(SetupError::Gate(_))
        ));
        assert_eq!(rules.local_state(), Some(LocalState::Off));
    }
}

#[test]
fn a_stale_press_starts_nothing_and_is_used_up() {
    let now = Instant::now();
    let mut rules = off(Slot::Found(ours()));
    let press = drawn(&rules);
    answer(&mut rules, &registered_status(P256_SHA));
    answer(&mut rules, &absent());
    let mut gate = Gate::settled(now);
    gate.authorize(press.operation(), Press::Direct, now)
        .unwrap();
    let operation = press.operation();
    assert!(matches!(
        rules.start_first_allow(press, &mut gate, now),
        Err(SetupError::Stale)
    ));
    assert!(gate.consume(&operation, now).is_err());
}

#[test]
fn a_missing_key_is_made_then_registered_then_read_before_the_answer_may_go() {
    let now = Instant::now();
    let mut rules = off(Slot::Missing);
    let (action, carried) = press(&mut rules, now);
    let run = carried.run().clone();
    let key = local_key(Some(action), KeyAction::MakeIfAbsent);
    assert_eq!(rules.first_allow_progress(&run), SetupProgress::UnderWay);
    assert!(rules.begin_local_key(&key, []));
    rules.observe_keys(Keys {
        approval: Slot::Found(ours()),
        deposit: Slot::Missing,
    });
    let (register, _) =
        local_register(rules.local_key_finished(&key, Ok(MadeKey::Approval(ours()))));
    assert_eq!(rules.first_allow_progress(&run), SetupProgress::UnderWay);
    let read = local_read(rules.local_register_finished(
        &register,
        registered(&recorded_reply("register")),
        now,
    ));
    assert_eq!(
        rules.first_allow_progress(&run),
        SetupProgress::UnderWay,
        "a receipt is not a read"
    );
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(rules.first_allow_progress(&run), SetupProgress::Registered);
    assert_eq!(
        carried.redeem(&rules, &Request(1), now),
        Some(&ours()),
        "the key this set-up made"
    );
}

#[test]
fn another_request_or_too_late_a_press_gets_no_key() {
    let now = Instant::now();
    let (rules, carried) = done(now);
    assert_eq!(carried.redeem(&rules, &Request(2), now), None);
    let (rules, carried) = done(now);
    assert!(!carried.overdue(now + CHAIN));
    assert!(carried.overdue(now + CHAIN + Duration::from_millis(1)));
    assert_eq!(
        carried.redeem(&rules, &Request(1), now + CHAIN + Duration::from_millis(1)),
        None
    );
}

#[test]
fn nothing_goes_on_before_the_read_answered() {
    let now = Instant::now();
    let (rules, carried, _read) = registering(now);
    assert_eq!(carried.redeem(&rules, &Request(1), now), None);
}

#[test]
fn a_decline_and_every_other_refusal_end_the_set_up_apart() {
    let now = Instant::now();
    for (reply, ends) in [
        ("declined", SetupProgress::Declined),
        ("backoff", SetupProgress::Ended),
        ("route_closed", SetupProgress::Ended),
        ("unstamped_direct", SetupProgress::Ended),
    ] {
        let mut rules = off(Slot::Found(ours()));
        let (action, carried) = press(&mut rules, now);
        let (ticket, _) = local_register(Some(action));
        assert!(
            rules
                .local_register_finished(&ticket, registered(&recorded_reply(reply)), now)
                .is_none(),
            "{reply}: no read and nothing sent again"
        );
        assert_eq!(rules.first_allow_progress(carried.run()), ends, "{reply}");
        assert_eq!(rules.local_state(), Some(LocalState::Off));
        assert!(rules.prepare_local_setup().is_some(), "{reply}: try again");
        assert_eq!(carried.redeem(&rules, &Request(1), now), None);
    }
}

/// The registration's answer was lost. One read says what became of it, and
/// the registration never goes a second time.
#[test]
fn after_a_lost_answer_the_read_decides() {
    let now = Instant::now();
    for (read, ends) in [
        (Ok(P256_SHA), SetupProgress::Registered),
        (Err(true), SetupProgress::Ended),
        (Err(false), SetupProgress::Ended),
    ] {
        let mut rules = off(Slot::Found(ours()));
        let (action, carried) = press(&mut rules, now);
        let (ticket, _) = local_register(Some(action));
        let lost = Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown));
        let ticket = local_read(rules.local_register_finished(&ticket, lost, now));
        assert_eq!(
            rules.first_allow_progress(carried.run()),
            SetupProgress::UnderWay
        );
        let reply = match read {
            Ok(named) => status(&registered_status(named)),
            Err(true) => status(&absent()),
            Err(false) => Err(Failure::Unreachable),
        };
        rules.local_status_finished(&ticket, reply);
        assert_eq!(rules.first_allow_progress(carried.run()), ends, "{read:?}");
    }
}

#[test]
fn a_typed_confirmation_goes_on_with_the_same_set_up() {
    let now = Instant::now();
    let mut rules = off(Slot::Found(ours()));
    let (action, carried) = press(&mut rules, now);
    let (ticket, _) = local_register(Some(action));
    let typed = registered(&recorded_reply("typed_challenge"));
    assert!(rules.local_register_finished(&ticket, typed, now).is_none());
    assert_eq!(
        rules.first_allow_progress(carried.run()),
        SetupProgress::Typed
    );
    let confirm = rules.prepare_local_confirm().unwrap();
    assert!(
        FirstAllow::new(confirm.clone(), Request(1)).is_none(),
        "Confirm finishes a set-up; it carries no answer of its own"
    );
    let mut gate = Gate::settled(now);
    gate.authorize(confirm.operation(), Press::Direct, now)
        .unwrap();
    let action = rules.start_local(confirm, &mut gate, now).unwrap();
    let (ticket, params) = local_register(Some(action));
    assert!(params.get("confirm").is_some());
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("typed_retry_accepted")),
        now,
    ));
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(
        rules.first_allow_progress(carried.run()),
        SetupProgress::Registered
    );
}

#[test]
fn a_typed_confirmation_that_is_cancelled_or_runs_out_ends_it() {
    let now = Instant::now();
    for expires in [false, true] {
        let mut rules = off(Slot::Found(ours()));
        let (action, carried) = press(&mut rules, now);
        let (ticket, _) = local_register(Some(action));
        let typed = registered(&recorded_reply("typed_challenge"));
        rules.local_register_finished(&ticket, typed, now);
        if expires {
            rules.expire_tokens(now + Duration::from_secs(121));
        } else {
            assert!(rules.cancel_local_confirmation(&ticket));
        }
        assert_eq!(
            rules.first_allow_progress(carried.run()),
            SetupProgress::Ended
        );
    }
}

/// Anything that changes this computer's registration after the set-up takes
/// away what the press still allowed.
#[test]
fn a_changed_key_connection_check_or_registration_ends_it() {
    let now = Instant::now();
    type Change = fn(&mut Rules, Instant);
    let changes: [(&str, Change); 6] = [
        ("another connection", |rules, _| {
            rules.observe_local_target(Some(here(2)));
            rules.observe_local_check(true);
            answer(rules, &registered_status(P256_SHA));
        }),
        ("the connection lost", |rules, _| {
            rules.observe_local_target(None);
        }),
        ("another key in the store", |rules, _| {
            rules.observe_keys(Keys {
                approval: Slot::Found(theirs()),
                deposit: Slot::Missing,
            });
        }),
        ("no check of the person", |rules, _| {
            rules.observe_local_check(false);
        }),
        ("turned off", |rules, now| {
            turn_off(rules, now);
        }),
        ("no longer registered", |rules, _| {
            answer(rules, &absent());
        }),
    ];
    for (what, change) in changes {
        let (mut rules, carried) = done(now);
        change(&mut rules, now);
        assert_eq!(
            rules.first_allow_progress(carried.run()),
            SetupProgress::Ended,
            "{what}"
        );
        assert_eq!(carried.redeem(&rules, &Request(1), now), None, "{what}");
    }
}

/// A second set-up can't lend its registration to an earlier press.
#[test]
fn a_later_set_up_ends_an_earlier_press() {
    let now = Instant::now();
    let mut rules = off(Slot::Found(ours()));
    let (action, first) = press(&mut rules, now);
    let (ticket, _) = local_register(Some(action));
    rules.local_register_finished(&ticket, registered(&recorded_reply("declined")), now);
    let (action, second) = press(&mut rules, now);
    let (ticket, _) = local_register(Some(action));
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("register")),
        now,
    ));
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(
        rules.first_allow_progress(first.run()),
        SetupProgress::Ended
    );
    assert_eq!(
        rules.first_allow_progress(second.run()),
        SetupProgress::Registered
    );
}

/// Whether approvals are on counts only by a read that began after the last
/// change here had ended: a refused Turn off leaves the state an earlier read
/// found.
#[test]
fn a_turn_off_that_failed_is_not_read_again_by_what_was_known_before() {
    let now = Instant::now();
    let mut rules = off(Slot::Found(ours()));
    answer(&mut rules, &registered_status(P256_SHA));
    assert!(rules.local_on_since_change());
    let before = local_read(rules.read_local_status());
    let removal = turn_off(&mut rules, now);
    assert!(!rules.local_on_since_change());
    rules.local_status_finished(&before, status(&registered_status(P256_SHA)));
    rules.local_remove_finished(&removal, Err(Failure::Unreachable));
    assert_eq!(rules.local_state(), Some(LocalState::On));
    assert!(!rules.local_on_since_change(), "an answer from before");
    answer(&mut rules, &registered_status(P256_SHA));
    assert!(rules.local_on_since_change());
}

#[test]
fn a_test_that_turns_it_off_leaves_it_on_for_the_next() {
    assert!(rules_of::enabled());
    let off = rules_of::switch(false);
    assert!(!rules_of::enabled());
    drop(off);
    assert!(rules_of::enabled());
}
