//! Presses that wait for a presence request, kept apart by pairing: one
//! press per pairing lets its request through, and two unanswered presses
//! on one pairing let neither through, because a request names its pairing
//! and not the press it follows.

use super::*;

/// A confirmed change in an Alfonso's details, numbered `number`.
fn change(number: u64) -> Awaiting {
    Awaiting::Details(number)
}

fn press_on(gate: &mut Gate, computer: &str, awaiting: Awaiting, now: Instant) {
    gate.press_expecting_presence(
        &answer("Allow"),
        Press::Direct,
        presence_facts(computer),
        awaiting,
        now,
    )
    .unwrap();
}

/// A card's press and a change's press on two pairings each keep their own
/// wait, and each request takes only its own pairing's press; a refused
/// press takes nothing away from another pairing's.
#[test]
fn presses_on_two_pairings_keep_their_own_waits() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    press_on(&mut gate, "vm", card(), now);
    press_on(&mut gate, "studio", change(1), now);
    assert_eq!(
        gate.awaited_presence(&presence_facts("studio"), now),
        Some(&change(1))
    );
    assert_eq!(
        gate.spend_presence(&presence_facts("studio"), approve("r1"), now),
        Ok(())
    );
    assert_eq!(gate.consume(&approve("r1"), now), Ok(()));
    assert_eq!(
        gate.awaited_presence(&presence_facts("vm"), now),
        Some(&card()),
        "the card's wait after the other pairing's request"
    );
    assert_eq!(
        gate.press_expecting_presence(
            &answer("Allow"),
            Press::Refused,
            presence_facts("studio"),
            change(2),
            now,
        ),
        Err(Refusal::NotAPress)
    );
    assert_eq!(gate.awaiting_presence(&presence_facts("studio")), 0);
    assert_eq!(
        gate.spend_presence(&presence_facts("vm"), approve("r2"), now),
        Ok(()),
        "the card's wait after a refused press on another pairing"
    );
}

/// A press whose wait ran out is still unanswered: a second press on the
/// same pairing lets no request through, and neither press gets its wait
/// back when the first is over. Once both are over, a new press waits
/// again.
#[test]
fn two_unanswered_presses_on_one_pairing_let_neither_request_through() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    press_on(&mut gate, "vm", change(1), now);
    let later = now + PRESENCE_EXPIRY + Duration::from_secs(1);
    press_on(&mut gate, "vm", change(2), later);
    assert_eq!(gate.awaiting_presence(&presence_facts("vm")), 2);
    assert!(!gate.expects_presence(&presence_facts("vm"), later));
    assert_eq!(
        gate.spend_presence(&presence_facts("vm"), approve("r1"), later),
        Err(Refusal::NotAuthorized)
    );
    gate.keep_presence(|_, awaiting| *awaiting != change(1));
    assert_eq!(gate.awaiting_presence(&presence_facts("vm")), 1);
    assert_eq!(
        gate.spend_presence(&presence_facts("vm"), approve("r2"), later),
        Err(Refusal::NotAuthorized),
        "the second press got its wait back"
    );
    gate.keep_presence(|_, _| false);
    assert!(!gate.holds_presence());
    press_on(&mut gate, "vm", change(3), later);
    assert_eq!(
        gate.spend_presence(&presence_facts("vm"), approve("r3"), later),
        Ok(())
    );
}

/// A closed wait, from the window's dialog changing or the press's own
/// page, still counts as unanswered; closing one press's wait leaves the
/// other pairing's, and another window's press on the pairing closes the
/// one here.
#[test]
fn a_closed_wait_still_counts_until_its_press_is_over() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    press_on(&mut gate, "vm", card(), now);
    gate.drop_presence();
    assert!(!gate.expects_presence(&presence_facts("vm"), now));
    assert_eq!(gate.awaiting_presence(&presence_facts("vm")), 1);
    press_on(&mut gate, "vm", change(1), now);
    assert!(
        !gate.expects_presence(&presence_facts("vm"), now),
        "a press after a closed one on the same pairing"
    );

    let mut gate = Gate::settled(now);
    press_on(&mut gate, "vm", change(1), now);
    press_on(&mut gate, "studio", change(2), now);
    gate.close_presence(|_, awaiting| *awaiting == change(1));
    assert!(!gate.expects_presence(&presence_facts("vm"), now));
    assert!(gate.expects_presence(&presence_facts("studio"), now));
    gate.overlap_presence(&presence_facts("studio"));
    assert!(!gate.expects_presence(&presence_facts("studio"), now));
    assert_eq!(gate.awaiting_presence(&presence_facts("studio")), 1);
}

/// Pressing the same card again waits once, not twice; the same card id on
/// another pairing is another press, and both stay.
#[test]
fn a_press_again_for_the_same_card_takes_the_earlier_ones_place() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    press_on(&mut gate, "vm", card(), now);
    press_on(&mut gate, "vm", card(), now + Duration::from_secs(1));
    assert_eq!(gate.awaiting_presence(&presence_facts("vm")), 1);
    press_on(&mut gate, "studio", card(), now + Duration::from_secs(1));
    assert_eq!(
        gate.awaiting_presence(&presence_facts("vm")),
        1,
        "another pairing's press took the place of this one's"
    );
    assert_eq!(gate.awaiting_presence(&presence_facts("studio")), 1);
    assert_eq!(
        gate.spend_presence(
            &presence_facts("vm"),
            approve("r1"),
            now + Duration::from_secs(1) + PRESENCE_EXPIRY
        ),
        Ok(()),
        "the wait counts from the second press"
    );
}

/// A closing window hands over its presses, open or not, and lets none of
/// them through afterwards.
#[test]
fn a_closing_window_hands_over_its_presses_and_keeps_none() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    press_on(&mut gate, "vm", change(1), now);
    press_on(&mut gate, "studio", card(), now);
    gate.drop_presence();
    press_on(&mut gate, "studio", change(2), now);
    let taken = gate.take_presence();
    assert_eq!(
        taken,
        [
            Unanswered {
                facts: presence_facts("vm"),
                awaiting: change(1),
            },
            Unanswered {
                facts: presence_facts("studio"),
                awaiting: card(),
            },
            Unanswered {
                facts: presence_facts("studio"),
                awaiting: change(2),
            },
        ]
    );
    assert!(!gate.holds_presence());
    assert_eq!(
        gate.spend_presence(&presence_facts("vm"), approve("r1"), now),
        Err(Refusal::NotAuthorized)
    );
}
