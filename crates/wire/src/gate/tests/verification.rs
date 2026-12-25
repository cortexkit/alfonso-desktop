//! Approve on a full review opens the system's check of the person, and the
//! app may have only one such check open at a time, whatever window or
//! review the press came from. The press takes the check in the same step
//! the gate lets it through, and only that press gives it back.

use super::*;

fn approve(opening: u64) -> Operation {
    Operation::full_review(true, opening, 1)
}

/// A press the gate lets through takes the check; one the gate refuses
/// leaves it free and spends nothing.
#[test]
fn only_a_press_the_gate_lets_through_takes_the_check() {
    let now = Instant::now();
    let mut checks = Verification::default();
    let mut early = Gate::just_activated(now);
    assert_eq!(
        early.press_verifying(&approve(1), Press::Direct, now, &mut checks),
        Err(Refusal::TooSoon)
    );
    let mut gate = Gate::settled(now);
    assert_eq!(
        gate.press_verifying(&approve(1), Press::Refused, now, &mut checks),
        Err(Refusal::NotAPress)
    );
    assert!(!checks.busy(), "a refused press took the check");

    let ticket = gate
        .press_verifying(&approve(1), Press::Assistive, now, &mut checks)
        .expect("a screen reader's press is a press");
    assert!(checks.busy() && checks.holds(&ticket));
    // The press was used for its operation: nothing is left to consume.
    assert_eq!(gate.consume(&approve(1), now), Err(Refusal::NotAuthorized));
}

/// While one review's check is open, Approve on any other review, in this
/// window or another, is refused and authorizes nothing there; Decline
/// needs no check and goes on as before.
#[test]
fn a_second_check_waits_for_the_first_to_return() {
    let now = Instant::now();
    let mut checks = Verification::default();
    let mut here = Gate::settled(now);
    let mut there = Gate::settled(now);
    let first = here
        .press_verifying(&approve(1), Press::Direct, now, &mut checks)
        .unwrap();
    for gate in [&mut here, &mut there] {
        gate.authorize(answer("Earlier"), Press::Direct, now)
            .unwrap();
        assert_eq!(
            gate.press_verifying(&approve(2), Press::Direct, now, &mut checks),
            Err(Refusal::NotAuthorized)
        );
        // The refused Approve left what the window had authorized alone.
        assert!(gate.authorized(&answer("Earlier"), now));
        let decline = Operation::full_review(false, 2, 1);
        assert_eq!(gate.press(&decline, Press::Direct, now), Ok(()));
    }
    assert!(checks.holds(&first));
    assert!(checks.release(&first));
    let second = there
        .press_verifying(&approve(2), Press::Direct, now, &mut checks)
        .expect("the check is free again");
    assert!(checks.holds(&second));
}

/// A result that comes back for an earlier press, after that press's
/// check was given back and another press took it, frees nothing.
#[test]
fn a_late_result_never_frees_a_later_check() {
    let now = Instant::now();
    let mut checks = Verification::default();
    let mut gate = Gate::settled(now);
    let first = gate
        .press_verifying(&approve(1), Press::Direct, now, &mut checks)
        .unwrap();
    assert!(checks.release(&first));
    let second = gate
        .press_verifying(&approve(1), Press::Direct, now, &mut checks)
        .unwrap();
    assert_ne!(first, second);
    assert!(!checks.release(&first), "the earlier press freed the check");
    assert!(checks.busy() && checks.holds(&second));
    assert!(checks.release(&second));
    assert!(!checks.busy());
}

/// The check is held by the ticket itself: work that drops its ticket
/// unfinished gives the check back without anyone releasing it, and a
/// ticket that no longer holds the check frees nothing when it is dropped.
#[test]
fn dropping_the_ticket_gives_the_check_back() {
    let now = Instant::now();
    let mut checks = Verification::default();
    let mut gate = Gate::settled(now);
    let first = gate
        .press_verifying(&approve(1), Press::Direct, now, &mut checks)
        .unwrap();
    assert!(checks.busy());
    drop(first);
    assert!(!checks.busy(), "an abandoned ticket kept the check");

    let second = gate
        .press_verifying(&approve(1), Press::Direct, now, &mut checks)
        .expect("the check is free again");
    assert!(checks.release(&second));
    let third = gate
        .press_verifying(&approve(1), Press::Direct, now, &mut checks)
        .unwrap();
    drop(second);
    assert!(
        checks.busy() && checks.holds(&third),
        "an earlier ticket freed a later press's check"
    );
    assert_eq!(
        gate.press_verifying(&approve(2), Press::Direct, now, &mut checks),
        Err(Refusal::NotAuthorized)
    );
}

/// The operation names the decision, the opening and the authority, and
/// nothing of the review: each differs from the others.
#[test]
fn a_review_operation_is_exact_and_names_no_review() {
    let approve = Operation::full_review(true, 7, 3);
    assert_eq!(approve.kind, REVIEW_APPROVE);
    assert_eq!(
        (approve.target.as_str(), approve.choice.as_str()),
        ("7", "3")
    );
    for other in [
        Operation::full_review(false, 7, 3),
        Operation::full_review(true, 8, 3),
        Operation::full_review(true, 7, 4),
    ] {
        assert_ne!(approve, other);
    }
}
