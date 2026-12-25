//! The registration an Allow was prepared under, compared after the fact
//! by a check that has no live connection to consult.

use super::*;

fn allow_registration(fixture: &Fixture, rules: &mut Rules) -> AllowRegistration {
    let opening = fixture.open(rules, OWNER);
    rules
        .prepare(&fixture.current(), &opening, Decision::Allow)
        .unwrap()
        .allow_registration()
        .expect("an Allow carries its registration")
}

#[test]
fn decline_carries_no_registration_and_allow_holds_while_nothing_changes() {
    let fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let decline = rules
        .prepare(&fixture.current(), &opening, Decision::Decline)
        .unwrap();
    assert!(decline.allow_registration().is_none());
    let allow = allow_registration(&fixture, &mut rules);
    assert!(allow.still_holds(&fixture.registration));
    // Another poll's look at the same registration changes nothing.
    fixture.registration.pairing_identity(COMPUTER).unwrap();
    assert!(allow.still_holds(&fixture.registration));
}

#[test]
fn a_registration_lost_and_registered_again_no_longer_holds() {
    let mut fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let allow = allow_registration(&fixture, &mut rules);
    fixture.registration.observe_keys(missing_keys());
    assert!(!allow.still_holds(&fixture.registration));
    fixture.register();
    assert!(!allow.still_holds(&fixture.registration));
}

#[test]
fn a_status_read_in_progress_fails_the_comparison() {
    let mut fixture = Fixture::new(0, true);
    let mut rules = Rules::default();
    let allow = allow_registration(&fixture, &mut rules);
    fixture.registration.observe_status_read(COMPUTER, LINK);
    assert!(!allow.still_holds(&fixture.registration));
}

#[test]
fn equal_revision_numbers_from_other_registration_rules_do_not_match() {
    let first = Fixture::new(0, true);
    // The same link, so the two registrations differ only in which rules
    // made them.
    let second = Fixture::with_routes(0, true, Routes(first.routes.0.clone()));
    let route = first.routes.paired(COMPUTER).unwrap();
    let numbers = |fixture: &Fixture| {
        fixture
            .registration
            .grant_binding(&route, &fixture.routes)
            .unwrap()
            .revision_numbers()
    };
    assert_eq!(numbers(&first), numbers(&second));
    let mut rules = Rules::default();
    let allow = allow_registration(&first, &mut rules);
    assert!(allow.still_holds(&first.registration));
    assert!(!allow.still_holds(&second.registration));
}

#[test]
fn a_binding_is_still_refused_on_a_route_that_is_not_live() {
    let fixture = Fixture::new(0, true);
    let elsewhere = Routes::default();
    let stale = elsewhere.paired(COMPUTER).unwrap();
    assert!(
        fixture
            .registration
            .grant_binding(&stale, &fixture.routes)
            .is_none()
    );
    let live = fixture.routes.paired(COMPUTER).unwrap();
    assert!(
        fixture
            .registration
            .grant_binding(&live, &fixture.routes)
            .is_some()
    );
}
