use super::{signing_tests::listed_computers, *};
use crate::{
    approval_registration::{Failure, GrantSetupAction, LocalTarget, Permission, Ticket},
    wire::paired_approval::registration::StatusRefusal,
};

fn status(fixture: &mut Fixture, reply: Result<StatusObservation, Failure<StatusRefusal>>) {
    let (_, Action::ReadStatus(ticket, _)) = fixture
        .registration
        .check_again_on(COMPUTER, &fixture.routes)
        .unwrap()
    else {
        panic!("expected a route-bound status read");
    };
    fixture
        .registration
        .status_finished_on(&fixture.routes, &ticket, reply);
}

fn off(fixture: &Fixture) -> StatusObservation {
    let identity = fixture.registration.pairing_identity(COMPUTER).unwrap();
    StatusObservation {
        reply: StatusReply::None(PairingFacts {
            computer: identity.remote_static_key().into(),
            pairing_id: identity.pairing_id().into(),
            device_fingerprint: identity.device_fingerprint().into(),
        }),
        eligibility: Eligibility::Unverified,
    }
}

pub(super) fn fresh_off(fixture: &mut Fixture) {
    let reply = off(fixture);
    status(fixture, Ok(reply));
    assert_eq!(
        fixture.registration.permission(COMPUTER),
        Some(Permission::Off)
    );
}

fn offer(rules: &Rules, fixture: &Fixture, opening: &Opening) -> SetupOffer {
    let SetupReadiness::Offer(offer) = rules.setup_readiness(&fixture.current(), opening) else {
        panic!("expected a setup offer");
    };
    offer
}

#[test]
fn setup_first_becomes_available_at_the_allow_skew_boundary() {
    let mut fixture = Fixture::new(0, false);
    fresh_off(&mut fixture);
    let mut rules = Rules::default();
    let boundary = fixture.card().grant_review().unwrap().issued_at_ms() - 300_000;
    let early = fixture.at(boundary - 1, &Utc);
    let opening = rules.open(&early, OWNER, &fixture.id).unwrap();
    assert_eq!(
        rules.next_boundary(&fixture.approvals, boundary - 1),
        Some(boundary)
    );
    assert!(
        matches!(
            rules.setup_readiness(&early, &opening),
            SetupReadiness::Unavailable
        ),
        "a request 300001 ms in the future must not offer setup"
    );
    assert!(rules.prepare(&early, &opening, Decision::Decline).is_ok());
    let on_time = fixture.at(boundary, &Utc);
    assert!(matches!(
        rules.setup_readiness(&on_time, &opening),
        SetupReadiness::Offer(_)
    ));
    let expired = fixture.at(opening.facts.deadline_ms, &Utc);
    assert!(matches!(
        rules.setup_readiness(&expired, &opening),
        SetupReadiness::Unavailable
    ));

    let mut finite = fixture.record();
    let expiry = NOW + 1000;
    edit_fixture(&mut finite, |payload, card, _| {
        payload["expires_at_ms"] = json!(expiry);
        card["expires_at_ms"] = json!(expiry);
    });
    fixture.list_record(finite);
    let opening = fixture.open(&mut rules, OWNER);
    assert!(matches!(
        rules.setup_readiness(&fixture.at(expiry - 1, &Utc), &opening),
        SetupReadiness::Offer(_)
    ));
    assert!(matches!(
        rules.setup_readiness(&fixture.at(expiry, &Utc), &opening),
        SetupReadiness::Unavailable
    ));
}

#[test]
fn setup_not_available_for_unreadable_unobserved_or_replaced_filings() {
    let mut fixture = Fixture::new(0, false);
    fresh_off(&mut fixture);
    let mut rules = Rules::default();
    let first = fixture.open(&mut rules, OWNER);
    let original = offer(&rules, &fixture, &first);
    let replacement = fixture.open(&mut rules, OWNER);
    assert!(!rules.setup_offer_valid(&fixture.current(), &replacement, &original));
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &first),
        SetupReadiness::Unavailable
    ));

    let mut unreadable = fixture.record();
    // An unsupported payload version makes the review unreadable, but the
    // filing can still be corroborated for Decline.
    edit_fixture(&mut unreadable, |payload, _, _| {
        payload["kind"] = json!("grant-payload/v99")
    });
    fixture.list_record(unreadable);
    let opening = fixture.open(&mut rules, OWNER);
    assert!(fixture.card().grant_review().is_none());
    assert!(
        rules
            .prepare(&fixture.current(), &opening, Decision::Decline)
            .is_ok()
    );
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &opening),
        SetupReadiness::Unavailable
    ));
    assert!(!original.still_current(&fixture.current()));

    fixture.relist();
    assert!(!original.still_current(&fixture.current()));
    let opening = fixture.open(&mut rules, OWNER);
    let untyped = Update::Changed(Box::new(fixture.card().clone()));
    fixture.approvals.apply_there(COMPUTER, untyped);
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &opening),
        SetupReadiness::Unavailable
    ));
    assert!(
        rules
            .open(&fixture.current(), OWNER, "unrelated id")
            .is_err()
    );
}

#[test]
fn setup_fit_is_independent_of_registration_and_keeps_all_checked_recipients() {
    for count in [1, 6, 7, 64] {
        let mut fixture = Fixture::new(0, false);
        let labels: Vec<_> = (1..=count).map(|n| format!("Computer {n:02}")).collect();
        fixture.list_record(listed_computers(&fixture, &labels));
        fresh_off(&mut fixture);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let setup = offer(&rules, &fixture, &opening);
        assert_eq!(setup.computer(), COMPUTER);
        assert_eq!(setup.action(), GrantSetupAction::Paired);
        assert!(!labels.iter().any(|label| label == setup.computer()));
        assert!(
            rules
                .prepare(&fixture.current(), &opening, Decision::Allow)
                .is_err()
        );

        fixture.register();
        assert!(matches!(
            rules.setup_readiness(&fixture.current(), &opening),
            SetupReadiness::Registered
        ));
        let allow = rules
            .prepare(&fixture.current(), &opening, Decision::Allow)
            .unwrap();
        let confirmation = allow.confirmation().unwrap();
        assert_eq!(confirmation.computers(), labels);
        match confirmation.targets() {
            ConfirmationTargets::Names(names) if count <= 6 => assert_eq!(names, labels),
            ConfirmationTargets::Count(n) if count > 6 => assert_eq!(n, count),
            _ => panic!("the confirmation used the wrong kind of target"),
        }
    }
}

fn start_paired(fixture: &mut Fixture) -> Action {
    let prepared = fixture.registration.prepare_setup(COMPUTER).unwrap();
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    fixture
        .registration
        .start_setup(prepared, &mut gate, now)
        .unwrap()
        .unwrap()
}

fn started_key(fixture: &mut Fixture) -> Ticket {
    let Action::Key(ticket, _, _) = start_paired(fixture) else {
        panic!("expected key creation first");
    };
    ticket
}

fn registered(
    fixture: &Fixture,
    eligibility: Eligibility,
    fingerprint: String,
) -> StatusObservation {
    let StatusReply::None(pairing) = off(fixture).reply else {
        unreachable!()
    };
    StatusObservation {
        reply: StatusReply::Registered(RegisteredFacts {
            pairing,
            approval_key_fingerprint: fingerprint,
        }),
        eligibility,
    }
}

#[test]
fn setup_cannot_fit_takes_precedence_over_every_paired_registration_state() {
    let mut fixture = Fixture::new(0, true);
    let name = "é".repeat(54);
    fixture.list_record(listed_computers(&fixture, &[name.clone(), name]));
    assert!(fixture.card().grant_review().is_some());
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let check = |rules: &mut Rules, fixture: &Fixture, permission| {
        assert_eq!(fixture.registration.permission(COMPUTER), Some(permission));
        assert!(
            matches!(
                rules.setup_readiness(&fixture.current(), &opening),
                SetupReadiness::CannotFit
            ),
            "{permission:?} must not suggest setup, recheck, or a status probe for an oversized review"
        );
        assert!(
            rules
                .prepare(&fixture.current(), &opening, Decision::Allow)
                .is_err()
        );
        assert!(
            rules
                .prepare(&fixture.current(), &opening, Decision::Decline)
                .is_ok()
        );
    };
    check(&mut rules, &fixture, Permission::Eligible);

    let route = fixture.routes.paired(COMPUTER).unwrap();
    let fingerprint = hex::encode(
        fixture
            .registration
            .grant_binding(&route, &fixture.routes)
            .unwrap()
            .approval_key()
            .fingerprint(),
    );
    let lost = registered(&fixture, Eligibility::Lost, fingerprint);
    let different = registered(&fixture, Eligibility::Lost, "2a".repeat(32));
    status(&mut fixture, Ok(lost));
    check(&mut rules, &fixture, Permission::Lost);
    status(&mut fixture, Ok(different));
    check(&mut rules, &fixture, Permission::RegisteredElsewhere);

    let (_, Action::ReadStatus(ticket, _)) = fixture
        .registration
        .check_again_on(COMPUTER, &fixture.routes)
        .unwrap()
    else {
        unreachable!()
    };
    check(&mut rules, &fixture, Permission::Reading);
    fixture
        .registration
        .status_finished_on(&fixture.routes, &ticket, Err(Failure::Malformed));
    check(&mut rules, &fixture, Permission::CheckFailed);
    fresh_off(&mut fixture);
    check(&mut rules, &fixture, Permission::Off);

    fixture.registration.observe_keys(Keys {
        approval: Slot::Found(synthetic_key(42)),
        deposit: Slot::Found([4; 32]),
    });
    let Action::Confirm(ticket, _) = start_paired(&mut fixture) else {
        panic!("expected registration")
    };
    fixture.registration.cancel(&ticket);
    check(&mut rules, &fixture, Permission::SetupUnconfirmed);
}

fn synthetic_key(seed: u8) -> ApprovalKey {
    let mut bytes = [seed; 65];
    bytes[0] = 4;
    ApprovalKey::from_public(ApprovalPublicKey::P256(&bytes)).unwrap()
}

#[test]
fn setup_answer_admission_ends_a_chain_even_when_the_slot_is_released() {
    let mut fixture = Fixture::new(0, false);
    fresh_off(&mut fixture);
    let mut rules = Rules::default();
    let painted = fixture.open(&mut rules, OWNER);
    let setup = offer(&rules, &fixture, &painted);
    drop(painted);
    assert!(
        setup.still_current(&fixture.current()),
        "covering the review only retires the painted opening"
    );
    let other = fixture.open(&mut rules, OWNER + 1);
    let decline = rules
        .prepare(&fixture.current(), &other, Decision::Decline)
        .unwrap();
    let (mut gate, now) = pressed(OWNER + 1, &decline);
    let started = rules
        .start(&fixture.current(), &mut gate, now, decline)
        .unwrap();
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &other),
        SetupReadiness::Unavailable
    ));
    assert!(!setup.still_current(&fixture.current()));
    drop(started);
    assert!(
        !setup.still_current(&fixture.current()),
        "a released answer slot cannot revive an earlier setup chain"
    );
    assert!(matches!(
        rules.setup_readiness(&fixture.current(), &other),
        SetupReadiness::Offer(_)
    ));
}

#[test]
fn setup_press_needs_the_original_proven_status_revision() {
    let mut fixture = Fixture::new(0, true);
    fixture.registration.observe_local_target(Some(LocalTarget {
        computer: "local computer".into(),
        epoch: 1,
    }));
    let route = fixture.routes.paired(COMPUTER).unwrap();
    let fingerprint = hex::encode(
        fixture
            .registration
            .grant_binding(&route, &fixture.routes)
            .unwrap()
            .approval_key()
            .fingerprint(),
    );
    let lost = registered(&fixture, Eligibility::Lost, fingerprint);
    fresh_off(&mut fixture);
    let mut rules = Rules::default();
    let opening = fixture.open(&mut rules, OWNER);
    let initial = offer(&rules, &fixture, &opening);
    assert!(rules.setup_offer_valid(&fixture.current(), &opening, &initial));
    status(&mut fixture, Ok(lost));
    assert_eq!(
        offer(&rules, &fixture, &opening).action(),
        GrantSetupAction::Again
    );
    fresh_off(&mut fixture);
    assert!(!rules.setup_offer_valid(&fixture.current(), &opening, &initial));
}

#[test]
fn setup_missing_key_only_advances_for_the_tracked_creation() {
    for (proven, changed_back) in [(true, false), (false, false), (true, true)] {
        let mut fixture = Fixture::new(0, false);
        fresh_off(&mut fixture);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let mut setup = offer(&rules, &fixture, &opening);
        let ticket = started_key(&mut fixture);
        assert!(setup.track_key_creation(&fixture.current(), &ticket));
        assert!(setup.still_current(&fixture.current()));
        assert!(!rules.setup_offer_valid(&fixture.current(), &opening, &setup));
        let created = synthetic_key(42);
        if changed_back {
            fixture.registration.observe_keys(Keys {
                approval: Slot::Found(synthetic_key(43)),
                deposit: Slot::Missing,
            });
            fixture.registration.observe_keys(missing_keys());
        }
        fixture.registration.observe_keys(Keys {
            approval: Slot::Found(created.clone()),
            deposit: Slot::Missing,
        });
        assert!(
            !setup.still_current(&fixture.current()),
            "a slot observation is not a ticket-owned result"
        );
        if proven {
            assert_eq!(
                setup.key_created(&fixture.current(), &ticket, &created),
                !changed_back
            );
        }
        assert_eq!(
            setup.still_current(&fixture.current()),
            proven && !changed_back
        );
    }
}
