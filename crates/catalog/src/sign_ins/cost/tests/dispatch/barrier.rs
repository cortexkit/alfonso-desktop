use super::*;

#[test]
fn closing_and_reopening_does_not_cancel_a_flight_or_apply_its_refusal_to_the_new_choice() {
    let rows = [key(A)];
    let latest = snapshot(&rows, 1);
    let mut coordinator = setup(latest);
    let old = clear_opening(&mut coordinator, WINDOW, latest, A).token;
    let prepared = prepare(&mut coordinator, WINDOW, &old, latest);
    let dispatch = coordinator.admit(WINDOW, prepared).unwrap();
    coordinator.close(WINDOW, &old).unwrap();
    let new = coordinator.open(WINDOW, latest, A).unwrap().token;
    assert_ne!(old, new);
    coordinator
        .set_choice(WINDOW, &new, Choice::CoveredByPlan)
        .unwrap();
    let prepared = prepare(&mut coordinator, WINDOW, &new, latest);
    let mut transport = Transport::default();
    assert_eq!(
        transport
            .after_gate(&mut coordinator, WINDOW, prepared)
            .unwrap_err(),
        EditRefusal::FlightInProgress
    );
    assert!(transport.sent.is_empty());

    let effects = coordinator
        .complete_dispatch(
            &dispatch,
            5,
            latest.sequence,
            EditDelivery::Delivered(DECLINED),
        )
        .unwrap();
    assert!(effects.openings_ended.is_empty());
    assert_eq!(
        coordinator.editor(WINDOW, &new).unwrap().choice,
        &Choice::CoveredByPlan
    );
    let prepared = prepare(&mut coordinator, WINDOW, &new, latest);
    let fresh = transport
        .after_gate(&mut coordinator, WINDOW, prepared)
        .unwrap();
    assert_eq!(
        fresh.request(),
        &edit_request(&rows[0], &rows, Some(Basis::SubscriptionIncluded), None).unwrap()
    );
    assert!(
        coordinator
            .complete_dispatch(
                &dispatch,
                6,
                latest.sequence,
                EditDelivery::Delivered(DECLINED)
            )
            .is_none()
    );
    assert!(
        coordinator
            .complete_dispatch(
                &fresh,
                6,
                latest.sequence,
                EditDelivery::Delivered(DECLINED)
            )
            .is_some()
    );
}

#[test]
fn same_id_recreated_during_flight_shares_the_barrier_but_another_key_does_not() {
    let rows = [key(A), key(B)];
    let first = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let b_read = ticket(accept(&mut coordinator, first, demand(Some(B), 0)), B);
    assert_eq!(
        coordinator.complete_read(&b_read, 0, good_reply(&b_read), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    let old = clear_opening(&mut coordinator, WINDOW, first, A).token;
    let prepared = prepare(&mut coordinator, WINDOW, &old, first);
    let a_dispatch = coordinator.admit(WINDOW, prepared).unwrap();

    let mut recreated = rows.clone();
    recreated[0].incarnation = "00000000000000000000000000000002".into();
    let second = snapshot(&recreated, 2);
    assert_eq!(
        accept(&mut coordinator, second, demand(Some(B), 1)),
        BalanceWork::Deadline(30_000)
    );
    assert_eq!(
        coordinator.review(WINDOW, &old),
        Err(EditRefusal::EndedOpening)
    );
    let new = clear_opening(&mut coordinator, WINDOW, second, A).token;
    let prepared = prepare(&mut coordinator, WINDOW, &new, second);
    assert_eq!(
        coordinator.admit(WINDOW, prepared).unwrap_err(),
        EditRefusal::FlightInProgress
    );
    let other = clear_opening(&mut coordinator, OTHER, second, B).token;
    let prepared = prepare(&mut coordinator, OTHER, &other, second);
    let b_dispatch = coordinator.admit(OTHER, prepared).unwrap();
    assert_clear(&b_dispatch, &recreated[1], &recreated);

    let effects = coordinator
        .complete_dispatch(
            &a_dispatch,
            5,
            InventorySequence(3),
            EditDelivery::Delivered(CLEARED),
        )
        .unwrap();
    assert_eq!(effects.openings_ended, [new]);
    assert!(!effects.balance_invalidated);
    assert!(effects.balance_ticket.is_none());
    assert_eq!(coordinator.balance(), &active());
    assert_eq!(
        coordinator.open(WINDOW, second, A).unwrap_err(),
        EditRefusal::FreshInventoryRequired
    );
    assert!(coordinator.editor(OTHER, &other).is_ok());
    assert!(
        coordinator
            .complete_dispatch(
                &b_dispatch,
                6,
                InventorySequence(3),
                EditDelivery::Delivered(DECLINED)
            )
            .is_some()
    );
}

#[test]
fn each_save_needs_inventory_issued_after_its_own_result() {
    let rows = [key(A)];
    let first = snapshot(&rows, 1);
    let mut coordinator = setup(first);
    let mut latest = first;
    for (already_issued, reread) in [(2, 3), (4, 5)] {
        let opening = clear_opening(&mut coordinator, WINDOW, latest, A).token;
        let prepared = prepare(&mut coordinator, WINDOW, &opening, latest);
        let dispatch = coordinator.admit(WINDOW, prepared).unwrap();
        let result = coordinator
            .complete_dispatch(
                &dispatch,
                5,
                InventorySequence(already_issued),
                EditDelivery::Delivered(CLEARED),
            )
            .unwrap();
        assert_eq!(result.barrier, Some(InventorySequence(already_issued)));
        let too_early = snapshot(&rows, already_issued);
        assert_eq!(
            accept(&mut coordinator, too_early, demand(None, 6)),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.open(WINDOW, too_early, A).unwrap_err(),
            EditRefusal::FreshInventoryRequired
        );
        latest = snapshot(&rows, reread);
        assert_eq!(
            accept(&mut coordinator, latest, demand(None, 7)),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.review(WINDOW, &opening),
            Err(EditRefusal::EndedOpening)
        );
        assert!(coordinator.open(WINDOW, latest, A).is_ok());
    }
}

#[test]
fn connection_change_reports_two_dropped_flights_and_retires_unrelated_openings() {
    const C: &str = "key-c";
    let rows = [key(A), key(B), key(C)];
    let first = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let old_read = ticket(accept(&mut coordinator, first, demand(Some(A), 0)), A);
    let b_opening = clear_opening(&mut coordinator, OTHER, first, B).token;
    let prepared = prepare(&mut coordinator, OTHER, &b_opening, first);
    let b_dispatch = coordinator.admit(OTHER, prepared).unwrap();
    let a_opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
    let prepared = prepare(&mut coordinator, WINDOW, &a_opening, first);
    let a_dispatch = coordinator.admit(WINDOW, prepared).unwrap();
    let unrelated = clear_opening(&mut coordinator, WINDOW, first, C);
    let c_prepared = prepare(&mut coordinator, WINDOW, &unrelated.token, first);

    assert!(
        coordinator
            .change_connection(FIRST, InventorySequence(7))
            .is_empty()
    );
    assert!(coordinator.prepared_is_current(WINDOW, &c_prepared));
    let dropped = coordinator.change_connection(NEXT, InventorySequence(7));
    assert_eq!(dropped.len(), 2);
    for (effects, key, opening, invalidated) in [
        (&dropped[0], A, a_opening, true),
        (&dropped[1], B, b_opening, false),
    ] {
        assert_eq!(effects.credential_key, key);
        assert_eq!(effects.outcome, DispatchOutcome::UnknownOutcome);
        assert_eq!(effects.openings_ended, [opening]);
        assert_eq!(effects.barrier, Some(InventorySequence(7)));
        assert_eq!(effects.balance_invalidated, invalidated);
        assert!(effects.balance_ticket.is_none());
        assert!(effects.reread_required);
    }
    assert_eq!(
        coordinator.review(WINDOW, &unrelated.token),
        Err(EditRefusal::EndedOpening)
    );
    let c_lookup = unrelated.lookup.unwrap();
    assert!(!coordinator.complete_units(
        &c_lookup,
        decode_reply(c_lookup.provider_id(), Ok(br#"{"models":{}}"#))
    ));
    assert_eq!(
        coordinator.admit(WINDOW, c_prepared).unwrap_err(),
        EditRefusal::EndedOpening
    );
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert!(coordinator.configured_allowance().is_none());
    assert_eq!(
        coordinator.complete_read(&old_read, 5, good_reply(&old_read), MONTH, ZONE),
        BalanceWork::None
    );
    for old in [&a_dispatch, &b_dispatch] {
        assert!(
            coordinator
                .complete_dispatch(
                    old,
                    5,
                    InventorySequence(7),
                    EditDelivery::Delivered(CLEARED)
                )
                .is_none()
        );
    }
    assert_eq!(
        deliver(&mut coordinator, snapshot(&rows, 7), demand(Some(A), 5)),
        InventoryAcceptance::Ignored
    );

    let reconnected = ConnectionGeneration(NEXT.0 + 1);
    assert!(
        coordinator
            .change_connection(reconnected, InventorySequence(7))
            .is_empty()
    );
    let fresh = Snapshot {
        generation: reconnected,
        ..snapshot(&rows, 8)
    };
    assert_eq!(
        coordinator.open(WINDOW, fresh, A).unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    assert_eq!(
        coordinator.poll(fresh, demand(Some(A), 5), false),
        BalanceWork::None
    );
    let read = ticket(accept(&mut coordinator, fresh, demand(Some(A), 6)), A);
    assert_ne!(read, old_read);
    assert_eq!(
        coordinator.poll(fresh, demand(Some(A), 6), false),
        BalanceWork::None
    );
    for key in [A, B, C] {
        let opening = clear_opening(&mut coordinator, WINDOW, fresh, key).token;
        let prepared = prepare(&mut coordinator, WINDOW, &opening, fresh);
        assert!(coordinator.admit(WINDOW, prepared).is_ok());
    }
}

#[test]
fn another_coordinators_ticket_never_completes_a_local_flight() {
    let rows = [key(A)];
    let latest = snapshot(&rows, 1);
    let mut first = setup(latest);
    let mut second = setup(latest);
    let mut flights = [&mut first, &mut second]
        .map(|coordinator| {
            let opening = clear_opening(coordinator, WINDOW, latest, A).token;
            let prepared = prepare(coordinator, WINDOW, &opening, latest);
            coordinator.admit(WINDOW, prepared).unwrap()
        })
        .into_iter();
    let foreign = flights.next().unwrap();
    let local = flights.next().unwrap();
    assert!(
        second
            .complete_dispatch(&foreign, 5, latest.sequence, EditDelivery::NotDelivered)
            .is_none()
    );
    assert_eq!(
        second
            .complete_dispatch(&local, 5, latest.sequence, EditDelivery::Delivered(CLEARED))
            .unwrap()
            .outcome,
        DispatchOutcome::Acknowledged
    );
}
