use super::*;
use crate::wire::catalog::charge_units::Failure;

#[test]
fn only_the_latest_lookup_authorizes_units_and_its_result_is_consumed_once() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..key(A)
    }];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    let l1 = opening.lookup.unwrap();
    let l2 = coordinator
        .refresh_units(WINDOW, &opening.token, snapshot)
        .unwrap()
        .unwrap();
    assert_eq!(l1.request(), &provider_request(&rows[0]).unwrap());
    assert!(!coordinator.complete_units(&l1, request_rates(&l1)));
    let choice = metered("1000", Unit::Request);
    coordinator
        .set_choice(WINDOW, &opening.token, choice.clone())
        .unwrap();
    let view = coordinator.editor(WINDOW, &opening.token).unwrap();
    assert_eq!(view.offered_units, [Unit::Usd]);
    assert_eq!(view.choice, &choice);
    assert_eq!(
        view.proposal,
        Proposal::Blocked(ProposalRefusal::UnauthorizedUnit)
    );
    assert_eq!(
        coordinator.review(WINDOW, &opening.token),
        Err(EditRefusal::Proposal(ProposalRefusal::UnauthorizedUnit))
    );
    authorize_requests(&mut coordinator, &l2);
    assert!(!coordinator.complete_units(&l2, Lookup::NoCoverage));
    assert_eq!(
        coordinator
            .editor(WINDOW, &opening.token)
            .unwrap()
            .offered_units,
        [Unit::Usd, Unit::Request]
    );
}

#[test]
fn prepared_stays_current_while_l2_is_outstanding_after_l1_authorizes() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..key(A)
    }];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    authorize_requests(&mut coordinator, opening.lookup.as_ref().unwrap());
    coordinator
        .set_choice(WINDOW, &opening.token, metered("1000", Unit::Request))
        .unwrap();
    let review = coordinator.review(WINDOW, &opening.token).unwrap();
    let prepared = coordinator.prepare(WINDOW, &review, snapshot).unwrap();
    let l2 = coordinator
        .refresh_units(WINDOW, &opening.token, snapshot)
        .unwrap();
    assert!(l2.is_some());
    assert!(coordinator.prepared_is_current(WINDOW, &prepared));
    assert_eq!(
        coordinator
            .editor(WINDOW, &opening.token)
            .unwrap()
            .offered_units,
        [Unit::Usd, Unit::Request]
    );
}

#[test]
fn accepted_l2_withdrawal_refuses_an_existing_prepared_and_rechecks_at_prepare() {
    for withdrawal in [Lookup::NoCoverage, Lookup::Failed(Failure::Transport)] {
        let rows = [Connector {
            cost: Metadata::Unknown,
            ..key(A)
        }];
        let snapshot = snapshot(&rows, 1);
        let (mut coordinator, opening) = opened(snapshot);
        let l1 = opening.lookup.unwrap();
        authorize_requests(&mut coordinator, &l1);
        let choice = metered("1000", Unit::Request);
        coordinator
            .set_choice(WINDOW, &opening.token, choice.clone())
            .unwrap();
        let review = coordinator.review(WINDOW, &opening.token).unwrap();
        let prepared = coordinator.prepare(WINDOW, &review, snapshot).unwrap();
        let l2 = coordinator
            .refresh_units(WINDOW, &opening.token, snapshot)
            .unwrap()
            .unwrap();
        assert!(coordinator.complete_units(&l2, withdrawal));
        assert!(
            !coordinator.prepared_is_current(WINDOW, &prepared),
            "an accepted withdrawal must revoke the prepared unit"
        );
        assert_eq!(
            coordinator.prepare(WINDOW, &review, snapshot).unwrap_err(),
            EditRefusal::Proposal(ProposalRefusal::UnauthorizedUnit)
        );
        assert!(!coordinator.complete_units(&l1, request_rates(&l1)));
        let view = coordinator.editor(WINDOW, &opening.token).unwrap();
        assert_eq!(view.choice, &choice);
        assert_eq!(view.offered_units, [Unit::Usd]);
        coordinator
            .set_choice(WINDOW, &opening.token, Choice::PayPerUse(None))
            .unwrap();
        let clear_allowance = coordinator.review(WINDOW, &opening.token).unwrap();
        let prepared = coordinator
            .prepare(WINDOW, &clear_allowance, snapshot)
            .unwrap();
        assert!(request_body(&prepared)["params"].get("allowance").is_none());
    }
}

#[test]
fn latest_units_can_arrive_after_review_but_prepare_checks_the_current_offer() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..key(A)
    }];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    authorize_requests(&mut coordinator, &opening.lookup.unwrap());
    coordinator
        .set_choice(WINDOW, &opening.token, metered("1000", Unit::Request))
        .unwrap();
    let review = coordinator.review(WINDOW, &opening.token).unwrap();
    let l2 = coordinator
        .refresh_units(WINDOW, &opening.token, snapshot)
        .unwrap()
        .unwrap();
    assert!(coordinator.complete_units(&l2, Lookup::Rates([Unit::Usd, Unit::Token].into())));
    assert_eq!(
        coordinator
            .editor(WINDOW, &opening.token)
            .unwrap()
            .offered_units,
        [Unit::Usd, Unit::Token]
    );
    assert_eq!(
        coordinator.prepare(WINDOW, &review, snapshot).unwrap_err(),
        EditRefusal::Proposal(ProposalRefusal::UnauthorizedUnit)
    );
}

#[test]
fn missing_or_empty_provider_offers_only_dollars_without_a_lookup() {
    for provider_id in [None, Some(String::new())] {
        let rows = [Connector {
            fusiform_provider_id: provider_id,
            cost: Metadata::Unknown,
            ..key(A)
        }];
        let snapshot = snapshot(&rows, 1);
        let (mut coordinator, opening) = opened(snapshot);
        assert!(opening.lookup.is_none());
        assert!(
            coordinator
                .refresh_units(WINDOW, &opening.token, snapshot)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            coordinator
                .editor(WINDOW, &opening.token)
                .unwrap()
                .offered_units,
            [Unit::Usd]
        );
        coordinator
            .set_choice(WINDOW, &opening.token, metered("1", Unit::Token))
            .unwrap();
        assert_eq!(
            coordinator.review(WINDOW, &opening.token),
            Err(EditRefusal::Proposal(ProposalRefusal::UnauthorizedUnit))
        );
        coordinator
            .set_choice(WINDOW, &opening.token, metered("1", Unit::Usd))
            .unwrap();
        let review = coordinator.review(WINDOW, &opening.token).unwrap();
        assert!(coordinator.prepare(WINDOW, &review, snapshot).is_ok());
    }
}

/// Model Catalog withdraws the list the units were read from: only US
/// dollars can be saved until it is trusted again and answers a new lookup.
#[test]
fn a_withdrawn_list_takes_its_units_back_and_says_nothing_through_an_older_lookup() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..key(A)
    }];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    let token = &opening.token;
    authorize_requests(&mut coordinator, &opening.lookup.unwrap());
    coordinator
        .set_choice(WINDOW, token, metered("1000", Unit::Request))
        .unwrap();
    let review = coordinator.review(WINDOW, token).unwrap();
    let prepared = coordinator.prepare(WINDOW, &review, snapshot).unwrap();
    let older = coordinator
        .refresh_units(WINDOW, token, snapshot)
        .unwrap()
        .unwrap();
    assert!(coordinator.asks_the_current_list(&older));

    assert!(coordinator.set_model_list_withdrawn(true));
    assert!(!coordinator.set_model_list_withdrawn(true), "no news");
    assert!(!coordinator.asks_the_current_list(&older));
    assert!(!coordinator.complete_units(&older, request_rates(&older)));
    assert!(!coordinator.prepared_is_current(WINDOW, &prepared));
    let view = coordinator.editor(WINDOW, token).unwrap();
    assert_eq!(view.offered_units, [Unit::Usd]);
    assert_eq!(
        view.proposal,
        Proposal::Blocked(ProposalRefusal::UnauthorizedUnit)
    );
    assert_eq!(
        coordinator.kept_unit(WINDOW, token, Unit::Request),
        Unit::Usd
    );
    coordinator
        .set_choice(WINDOW, token, metered("5.00", Unit::Usd))
        .unwrap();
    let review = coordinator.review(WINDOW, token).unwrap();
    assert!(coordinator.prepare(WINDOW, &review, snapshot).is_ok());

    // An opening made meanwhile asks too, and its answer ends the wait.
    let during = coordinator.open(OTHER, snapshot, A).unwrap();
    assert!(coordinator.asks_the_current_list(during.lookup.as_ref().unwrap()));
    assert!(coordinator.set_model_list_withdrawn(false));
    let fresh = coordinator
        .refresh_units(WINDOW, token, snapshot)
        .unwrap()
        .unwrap();
    authorize_requests(&mut coordinator, &fresh);
    assert_eq!(
        coordinator.editor(WINDOW, token).unwrap().offered_units,
        [Unit::Usd, Unit::Request]
    );
    assert_eq!(
        coordinator.kept_unit(WINDOW, token, Unit::Request),
        Unit::Request
    );
}

/// The saved allowance's unit was the person's own setting, not the list's,
/// so its amount can be changed while the list is withdrawn.
#[test]
fn a_saved_allowance_keeps_its_unit_while_the_list_is_withdrawn() {
    let rows = [Connector {
        cost: cost("1000", Unit::Request, Source::Override),
        ..key(A)
    }];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    let token = &opening.token;
    assert!(coordinator.set_model_list_withdrawn(true));
    for (picked, kept) in [
        (Unit::Request, Unit::Request),
        (Unit::Usd, Unit::Usd),
        (Unit::Token, Unit::Request),
    ] {
        assert_eq!(coordinator.kept_unit(WINDOW, token, picked), kept);
    }
    // The catalog refusing the units again changes nothing.
    let lookup = coordinator
        .refresh_units(WINDOW, token, snapshot)
        .unwrap()
        .unwrap();
    assert!(coordinator.complete_units(&lookup, Lookup::Failed(Failure::Refused)));
    coordinator
        .set_choice(WINDOW, token, metered("2000", Unit::Request))
        .unwrap();
    let review = coordinator.review(WINDOW, token).unwrap();
    let prepared = coordinator.prepare(WINDOW, &review, snapshot).unwrap();
    assert_eq!(
        request_body(&prepared)["params"]["allowance"],
        json!({"amount": "2000", "unit": "request"})
    );

    // Opened while the list is withdrawn, the dialog has the same unit.
    let during = coordinator.open(OTHER, snapshot, A).unwrap();
    assert_eq!(
        coordinator
            .editor(OTHER, &during.token)
            .unwrap()
            .offered_units,
        [Unit::Usd, Unit::Request]
    );
}
