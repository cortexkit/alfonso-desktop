use super::*;

/// The candidate boundaries of the card the fixture lists, read straight
/// from its fields rather than through the accessor under test.
fn card_boundaries(fixture: &Fixture) -> Vec<i64> {
    let card = fixture.card();
    let review = card.grant_review().unwrap();
    let mut all = vec![
        card.expires_at.unwrap(),
        review.deliver_until_ms(),
        review.issued_at_ms() - 300_000,
    ];
    all.extend(review.first_permission_end_ms());
    all
}

#[test]
fn the_slot_phase_follows_a_reservation_and_its_release() {
    let fixture = Fixture::new(0, false);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    assert_eq!(rules.opening_phase(&opening), None);
    assert_eq!(rules.slot_phase(COMPUTER, &fixture.id), None);
    let intent = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    let started = rules
        .start(&fixture.current(), &mut gate, now, intent)
        .unwrap();
    assert_eq!(rules.opening_phase(&opening), Some(SlotPhase::Reserved));
    assert_eq!(
        rules.slot_phase(COMPUTER, &fixture.id),
        Some(SlotPhase::Reserved)
    );
    assert_eq!(rules.slot_phase("another computer", &fixture.id), None);
    drop(started);
    assert_eq!(rules.opening_phase(&opening), Some(SlotPhase::Free));
}

#[test]
fn intent_validity_tracks_the_start_predicates_without_spending_anything() {
    let mut fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let first = fixture.open(&mut rules, OWNER);
    let second = fixture.open(&mut rules, OWNER + 1);
    let allow = rules
        .prepare(&fixture.current(), &first, Decision::Allow)
        .unwrap();
    let decline = rules
        .prepare(&fixture.current(), &first, Decision::Decline)
        .unwrap();
    assert!(rules.intent_valid(&fixture.current(), &allow));
    assert!(rules.intent_valid(&fixture.current(), &decline));
    // Asking twice neither reserves nor changes the answer.
    assert!(rules.intent_valid(&fixture.current(), &decline));
    assert_eq!(rules.opening_phase(&first), None);

    // Another window's press takes the shared slot.
    let other = rules
        .prepare(&fixture.current(), &second, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER + 1, &other);
    let started = rules
        .start(&fixture.current(), &mut gate, now, other)
        .unwrap();
    assert!(!rules.intent_valid(&fixture.current(), &decline));
    // Its release moves the generation, so the earlier intents stay invalid.
    drop(started);
    assert_eq!(rules.opening_phase(&first), Some(SlotPhase::Free));
    assert!(!rules.intent_valid(&fixture.current(), &allow));
    assert!(!rules.intent_valid(&fixture.current(), &decline));

    // A registration change invalidates only Allow.
    let allow = rules
        .prepare(&fixture.current(), &first, Decision::Allow)
        .unwrap();
    let decline = rules
        .prepare(&fixture.current(), &first, Decision::Decline)
        .unwrap();
    fixture.registration.observe_keys(missing_keys());
    assert!(!rules.intent_valid(&fixture.current(), &allow));
    assert!(rules.intent_valid(&fixture.current(), &decline));

    // A cancelled opening is no longer held, and its intents are invalid.
    assert!(rules.holds(&first));
    rules.cancel(&fixture.current(), &first);
    assert!(!rules.holds(&first));
    assert!(!rules.intent_valid(&fixture.current(), &decline));
    // A later opening in the same window replaces an earlier one too.
    let reopened = fixture.open(&mut rules, OWNER);
    assert!(rules.holds(&reopened));
    let replacement = fixture.open(&mut rules, OWNER);
    assert!(!rules.holds(&reopened));
    assert!(rules.holds(&replacement));
}

#[test]
fn the_next_boundary_covers_open_cards_and_retained_slots_only() {
    let mut fixture = Fixture::new(0, true);
    let mut finite = fixture.record();
    let expiry = NOW + 1000;
    edit_fixture(&mut finite, |payload, card, _| {
        payload["expires_at_ms"] = json!(expiry);
        card["expires_at_ms"] = json!(expiry);
    });
    fixture.list_record(finite);
    let mut rules = Rules::default();
    assert_eq!(rules.next_boundary(&fixture.approvals, NOW), None);

    let opening = fixture.open(&mut rules, OWNER);
    let mut ahead: Vec<i64> = card_boundaries(&fixture)
        .into_iter()
        .filter(|&at| at > NOW)
        .collect();
    ahead.sort_unstable();
    ahead.dedup();
    assert!(
        ahead.contains(&expiry),
        "the permission expiry is a boundary"
    );
    let mut at = NOW;
    for boundary in &ahead {
        assert_eq!(rules.next_boundary(&fixture.approvals, at), Some(*boundary));
        // Exactly at a boundary, the next one is ahead.
        at = *boundary;
    }
    assert_eq!(rules.next_boundary(&fixture.approvals, at), None);

    // Without the opening, only a retained slot keeps a boundary.
    drop(opening);
    assert_eq!(rules.next_boundary(&fixture.approvals, NOW), None);
    let opening = fixture.open(&mut rules, OWNER);
    let intent = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER, &intent);
    let started = rules
        .start(&fixture.current(), &mut gate, now, intent)
        .unwrap();
    drop(started);
    let retained = rules
        .state
        .lock()
        .unwrap()
        .retention_deadline(&slots_key(&fixture))
        .unwrap();
    drop(opening);
    assert_eq!(
        rules.next_boundary(&fixture.approvals, NOW),
        Some(retained).filter(|&at| at > NOW)
    );
}

fn slots_key(fixture: &Fixture) -> checks::SlotKey {
    checks::SlotKey {
        computer: COMPUTER.into(),
        id: fixture.id.clone(),
    }
}

/// A permission is judged by the clock of the computer that filed it: with
/// that clock ten minutes behind it stays answerable ten minutes longer by
/// this computer's, and with it ten minutes ahead that much shorter. The
/// moments to look again are this computer's.
#[test]
fn a_permission_lives_by_its_own_computers_clock() {
    use crate::wire::consent::served_time::Reading;
    const TEN: i64 = 600_000;
    for ours_ahead in [TEN, -TEN] {
        let mut fixture = Fixture::new(0, true);
        let at = std::time::Instant::now();
        fixture.approvals.learn_clock(
            Some(COMPUTER),
            Some(Reading::for_tests(NOW, at)),
            NOW + ours_ahead,
        );
        // What the wait for this line adds to the difference is not real.
        let ahead = fixture.approvals.clock_on(Some(COMPUTER)).our_time(0);
        assert!(
            (ours_ahead - 1_000..=ours_ahead).contains(&ahead),
            "{ahead}"
        );
        let end = fixture.card().expires_at.unwrap() + ahead;
        let mut rules = Rules::default();
        let open = |rules: &mut Rules, ours: i64| {
            rules.open(&fixture.at(ours, &Utc), OWNER, &fixture.id).ok()
        };
        assert!(open(&mut rules, end).is_none(), "{ours_ahead}: at its end");
        assert!(
            !fixture
                .approvals
                .grant_eligible(Some(COMPUTER), &fixture.id, end)
        );
        assert!(
            fixture
                .approvals
                .grant_eligible(Some(COMPUTER), &fixture.id, end - 1)
        );
        let opening = open(&mut rules, end - 1).expect("until its end");
        let next = rules.next_boundary(&fixture.approvals, end - 1);
        assert_eq!(next, Some(end), "{ours_ahead}");

        // A press just before its end keeps its slot until that end, not
        // until this computer's clock reads the same.
        let current = fixture.at(end - 1, &Utc);
        let intent = rules
            .prepare(&current, &opening, Decision::Decline)
            .expect("a decline before the end");
        let (mut gate, now) = pressed(OWNER, &intent);
        let started = rules.start(&current, &mut gate, now, intent).unwrap();
        rules.recheck(&fixture.at(end - 1, &Utc));
        assert_eq!(rules.opening_phase(&opening), Some(SlotPhase::Reserved));
        rules.recheck(&fixture.at(end, &Utc));
        assert_eq!(rules.opening_phase(&opening), None, "{ours_ahead}");
        drop(started);
    }
}
