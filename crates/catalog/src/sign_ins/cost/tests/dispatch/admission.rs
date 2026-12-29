use super::*;

#[test]
fn a_local_review_cannot_survive_a_round_trip_through_a_shared_key() {
    let rows = [key(A)];
    let initial = snapshot(&rows, 1);
    let mut coordinator = setup(initial);
    let opening = clear_opening(&mut coordinator, WINDOW, initial, A).token;
    let held = prepare(&mut coordinator, WINDOW, &opening, initial);
    let cases: Value =
        serde_json::from_slice(fixture_bytes!("sync-conflict-listing-v1.3/cases.json")).unwrap();
    let mut shared = rows.clone();
    shared[0].sync =
        Some(serde_json::from_value(cases["duplicate_merge"]["inventory"].clone()).unwrap());
    assert_eq!(shared[0].sync.as_ref().unwrap().items.len(), 2);
    let middle = snapshot(&shared, 2);
    assert_eq!(
        accept(&mut coordinator, middle, demand(None, 1)),
        BalanceWork::None
    );
    let shared = coordinator.open(OTHER, middle, A).unwrap().token;
    let restored = snapshot(&rows, 3);
    assert_eq!(
        accept(&mut coordinator, restored, demand(None, 2)),
        BalanceWork::None
    );
    let mut transport = Transport::default();
    assert_eq!(
        transport
            .after_gate(&mut coordinator, WINDOW, held)
            .unwrap_err(),
        EditRefusal::EndedOpening
    );
    assert_eq!(
        coordinator.review(OTHER, &shared),
        Err(EditRefusal::EndedOpening)
    );
    assert!(transport.sent.is_empty());
    let fresh = clear_opening(&mut coordinator, WINDOW, restored, A).token;
    let prepared = prepare(&mut coordinator, WINDOW, &fresh, restored);
    let ticket = transport
        .after_gate(&mut coordinator, WINDOW, prepared)
        .unwrap();
    assert_clear(&ticket, &rows[0], &rows);
    assert_eq!(transport.sent, [ticket.request().clone()]);
}

#[test]
fn wrong_window_stale_listing_and_edit_reversal_do_not_send() {
    let rows = [key(A)];
    let first = snapshot(&rows, 1);
    let second = snapshot(&rows, 2);
    let mut coordinator = setup(first);
    let opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
    let review = coordinator.review(WINDOW, &opening).unwrap();
    assert_eq!(
        coordinator.prepare(OTHER, &review, first).unwrap_err(),
        EditRefusal::WrongOwner
    );
    let prepared = coordinator.prepare(WINDOW, &review, first).unwrap();
    let mut transport = Transport::default();
    assert_eq!(
        transport
            .after_gate(&mut coordinator, OTHER, prepared)
            .unwrap_err(),
        EditRefusal::WrongOwner
    );
    assert!(coordinator.editor(WINDOW, &opening).is_ok());

    let review = coordinator.review(WINDOW, &opening).unwrap();
    assert_eq!(
        accept(&mut coordinator, second, demand(None, 0)),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.prepare(WINDOW, &review, first).unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    let held = coordinator.prepare(WINDOW, &review, second).unwrap();
    for choice in [Choice::CoveredByPlan, Choice::Default] {
        coordinator.set_choice(WINDOW, &opening, choice).unwrap();
    }
    assert_eq!(
        transport
            .after_gate(&mut coordinator, WINDOW, held)
            .unwrap_err(),
        EditRefusal::ExpiredReview
    );
    assert!(transport.sent.is_empty());

    let fresh = prepare(&mut coordinator, WINDOW, &opening, second);
    let ticket = transport
        .after_gate(&mut coordinator, WINDOW, fresh)
        .unwrap();
    assert_clear(&ticket, &rows[0], &rows);
    assert_eq!(transport.sent, [ticket.request().clone()]);
}

#[test]
fn newer_review_supersedes_and_failed_gate_does_not_spend_prepared_edit() {
    let rows = [key(A)];
    let snapshot = snapshot(&rows, 1);
    let mut coordinator = setup(snapshot);
    let opening = clear_opening(&mut coordinator, WINDOW, snapshot, A).token;
    let obsolete = prepare(&mut coordinator, WINDOW, &opening, snapshot);
    let latest = coordinator.review(WINDOW, &opening).unwrap();
    let mut pending = Some(coordinator.prepare(WINDOW, &latest, snapshot).unwrap());
    let mut transport = Transport::default();
    assert_eq!(
        transport
            .after_gate(&mut coordinator, WINDOW, obsolete)
            .unwrap_err(),
        EditRefusal::ExpiredReview
    );
    assert!(
        transport
            .press(&mut coordinator, WINDOW, &mut pending, false)
            .is_none()
    );
    assert_eq!(
        coordinator.prepare(WINDOW, &latest, snapshot).unwrap_err(),
        EditRefusal::AlreadyPrepared
    );
    assert!(coordinator.prepared_is_current(WINDOW, pending.as_ref().unwrap()));
    assert!(transport.sent.is_empty());

    let ticket = transport
        .press(&mut coordinator, WINDOW, &mut pending, true)
        .unwrap()
        .unwrap();
    assert_clear(&ticket, &rows[0], &rows);
    assert!(pending.is_none());
    assert_eq!(transport.sent, [ticket.request().clone()]);
    assert_eq!(
        coordinator.prepare(WINDOW, &latest, snapshot).unwrap_err(),
        EditRefusal::ExpiredReview
    );
}

#[test]
fn other_windows_review_is_retired_at_admission_even_if_the_winner_is_declined() {
    for reply in [CLEARED, DECLINED, UNAVAILABLE] {
        for delay_loser in [false, true] {
            let rows = [key(A)];
            let snapshot = snapshot(&rows, 1);
            let mut coordinator = setup(snapshot);
            let winner = clear_opening(&mut coordinator, WINDOW, snapshot, A).token;
            let loser = clear_opening(&mut coordinator, OTHER, snapshot, A).token;
            let first = prepare(&mut coordinator, WINDOW, &winner, snapshot);
            let mut second = Some(prepare(&mut coordinator, OTHER, &loser, snapshot));
            let mut transport = Transport::default();
            let ticket = transport
                .after_gate(&mut coordinator, WINDOW, first)
                .unwrap();
            assert_clear(&ticket, &rows[0], &rows);
            if !delay_loser {
                assert_eq!(
                    transport
                        .press(&mut coordinator, OTHER, &mut second, true)
                        .unwrap()
                        .unwrap_err(),
                    EditRefusal::ExpiredReview
                );
            }
            let effects = coordinator
                .complete_dispatch(
                    &ticket,
                    1,
                    snapshot.sequence,
                    EditDelivery::Delivered(reply),
                )
                .unwrap();
            let expected = if reply == CLEARED {
                EditRefusal::EndedOpening
            } else {
                EditRefusal::ExpiredReview
            };
            if delay_loser {
                assert_eq!(
                    transport
                        .press(&mut coordinator, OTHER, &mut second, true)
                        .unwrap()
                        .unwrap_err(),
                    expected
                );
            }
            assert_eq!(transport.sent, [ticket.request().clone()]);
            if reply != CLEARED {
                assert!(effects.barrier.is_none());
                let new_review = prepare(&mut coordinator, OTHER, &loser, snapshot);
                assert!(
                    transport
                        .after_gate(&mut coordinator, OTHER, new_review)
                        .is_ok()
                );
            }
        }
    }
}

fn pending_units(snapshot: Snapshot<'_>) -> (Coordinator, Prepared, LookupTicket) {
    let mut coordinator = setup(snapshot);
    let opening = coordinator.open(WINDOW, snapshot, A).unwrap();
    let l1 = opening.lookup.unwrap();
    let rates = br#"{"result":{"models":{"openai/sample":{"rate.lookup.per_request":{"state":"priced","units":12}}}}}"#;
    assert!(coordinator.complete_units(&l1, decode_reply(l1.provider_id(), Ok(rates))));
    coordinator
        .set_choice(
            WINDOW,
            &opening.token,
            Choice::PayPerUse(Some(AllowanceInput {
                amount: "1000".into(),
                unit: Unit::Request,
            })),
        )
        .unwrap();
    let prepared = prepare(&mut coordinator, WINDOW, &opening.token, snapshot);
    let l2 = coordinator
        .refresh_units(WINDOW, &opening.token, snapshot)
        .unwrap()
        .unwrap();
    (coordinator, prepared, l2)
}

#[test]
fn admission_uses_l1_while_l2_is_pending() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..key(A)
    }];
    let (mut coordinator, prepared, _l2) = pending_units(snapshot(&rows, 1));
    assert!(coordinator.prepared_is_current(WINDOW, &prepared));
    let mut transport = Transport::default();
    let ticket = transport
        .after_gate(&mut coordinator, WINDOW, prepared)
        .unwrap();
    let exact = request(
        Op::VaultOperator,
        &json!({
            "op": "admin.set_charge_basis", "v": 3,
            "credential_id": A, "incarnation": rows[0].incarnation,
            "charge_basis": "metered_api", "allowance": { "amount": "1000", "unit": "request" }
        }),
    );
    assert_eq!(ticket.credential_key(), A);
    assert_eq!(ticket.request(), &exact);
    assert_eq!(transport.sent, [exact]);
}

#[test]
fn admission_after_accepted_l2_withdrawal_cannot_send_or_start_a_flight() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..key(A)
    }];
    let (mut coordinator, prepared, l2) = pending_units(snapshot(&rows, 1));
    let no_rates = br#"{"result":{"models":{}}}"#;
    assert!(coordinator.complete_units(&l2, decode_reply(l2.provider_id(), Ok(no_rates))));
    assert!(!coordinator.prepared_is_current(WINDOW, &prepared));
    let mut transport = Transport::default();
    assert_eq!(
        transport
            .after_gate(&mut coordinator, WINDOW, prepared)
            .unwrap_err(),
        EditRefusal::Proposal(ProposalRefusal::UnauthorizedUnit)
    );
    assert!(transport.sent.is_empty());
    assert!(
        coordinator
            .change_connection(NEXT, InventorySequence(1))
            .is_empty()
    );
}
