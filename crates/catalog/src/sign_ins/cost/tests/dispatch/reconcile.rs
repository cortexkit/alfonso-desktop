use super::*;

#[test]
fn acknowledged_edit_issues_one_balance_ticket_at_t5_and_no_ticket_on_identical_reread() {
    let rows = [key(A)];
    let first = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let read = ticket(accept(&mut coordinator, first, demand(Some(A), 0)), A);
    assert_eq!(
        coordinator.complete_read(&read, 0, good_reply(&read), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    assert_eq!(coordinator.balance(), &active());

    let opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
    let prepared = prepare(&mut coordinator, WINDOW, &opening, first);
    let dispatch = coordinator.admit(WINDOW, prepared).unwrap();
    let effects = coordinator
        .complete_dispatch(
            &dispatch,
            5,
            first.sequence,
            EditDelivery::Delivered(CLEARED),
        )
        .unwrap();
    assert_eq!(effects.credential_key, A);
    assert_eq!(effects.outcome, DispatchOutcome::Acknowledged);
    assert_eq!(effects.openings_ended, [opening]);
    assert_eq!(effects.barrier, Some(first.sequence));
    assert!(effects.reread_required);
    assert!(effects.balance_invalidated);
    let due_at_five = effects
        .balance_ticket
        .expect("acknowledgement must issue a read at t=5");
    assert_eq!(due_at_five.credential_key(), A);
    assert_eq!(
        due_at_five.request(),
        crate::wire::allowance::left_request(&[A]).unwrap()
    );
    assert_ne!(due_at_five, read);
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(
        coordinator.configured_allowance(),
        Some(&Allowance::new("1000", Unit::Request).unwrap())
    );

    let reread = snapshot(&rows, 2);
    assert_eq!(
        accept(&mut coordinator, reread, demand(Some(A), 5)),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.poll(reread, demand(Some(A), 5), false),
        BalanceWork::None
    );
    assert!(
        coordinator
            .complete_dispatch(&dispatch, 6, reread.sequence, EditDelivery::NotDelivered)
            .is_none()
    );
    assert_eq!(
        coordinator.complete_read(&due_at_five, 6, good_reply(&due_at_five), MONTH, ZONE),
        BalanceWork::Deadline(30_006)
    );
    assert_eq!(coordinator.balance(), &active());
}

#[test]
fn edit_invalidates_live_balance_read_and_only_its_completion_reissues_work() {
    let rows = [key(A)];
    let latest = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let read = ticket(accept(&mut coordinator, latest, demand(Some(A), 0)), A);
    assert_eq!(
        coordinator.complete_read(&read, 0, good_reply(&read), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    let refresh = ticket(coordinator.poll(latest, demand(Some(A), 30_000), false), A);
    assert_eq!(coordinator.balance(), &active());

    let opening = clear_opening(&mut coordinator, WINDOW, latest, A).token;
    let prepared = prepare(&mut coordinator, WINDOW, &opening, latest);
    let dispatch = coordinator.admit(WINDOW, prepared).unwrap();
    let effects = coordinator
        .complete_dispatch(
            &dispatch,
            30_005,
            latest.sequence,
            EditDelivery::Delivered(CLEARED),
        )
        .unwrap();
    assert!(effects.balance_invalidated);
    assert!(effects.balance_ticket.is_none());
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    let reread = snapshot(&rows, 2);
    assert_eq!(
        accept(&mut coordinator, reread, demand(Some(A), 30_006)),
        BalanceWork::None
    );
    let next = ticket(
        coordinator.complete_read(&refresh, 30_007, good_reply(&refresh), MONTH, ZONE),
        A,
    );
    assert_ne!(next, refresh);
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(
        coordinator.complete_read(&refresh, 30_008, good_reply(&refresh), MONTH, ZONE),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.poll(reread, demand(Some(A), 30_008), false),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.complete_read(&next, 30_009, good_reply(&next), MONTH, ZONE),
        BalanceWork::Deadline(60_009)
    );
}

#[test]
fn approval_refusals_return_no_barrier_and_keep_both_openings_and_balance() {
    for (reply, reason) in [
        (DECLINED, Refusal::ApprovalDeclined),
        (UNAVAILABLE, Refusal::ApprovalUnavailable),
    ] {
        let rows = [key(A)];
        let latest = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        let read = ticket(accept(&mut coordinator, latest, demand(Some(A), 0)), A);
        assert_eq!(
            coordinator.complete_read(&read, 0, good_reply(&read), MONTH, ZONE),
            BalanceWork::Deadline(30_000)
        );
        let opening = clear_opening(&mut coordinator, WINDOW, latest, A).token;
        let other = coordinator.open(OTHER, latest, A).unwrap().token;
        let prepared = prepare(&mut coordinator, WINDOW, &opening, latest);
        let dispatch = coordinator.admit(WINDOW, prepared).unwrap();
        let effects = coordinator
            .complete_dispatch(
                &dispatch,
                5,
                latest.sequence,
                EditDelivery::Delivered(reply),
            )
            .unwrap();
        assert_eq!(effects.credential_key, A);
        assert_eq!(effects.outcome, DispatchOutcome::Refused(reason));
        assert!(effects.openings_ended.is_empty());
        assert!(effects.barrier.is_none());
        assert!(!effects.balance_invalidated);
        assert!(effects.balance_ticket.is_none());
        assert!(!effects.reread_required);
        assert_eq!(coordinator.balance(), &active());
        assert_eq!(
            coordinator.editor(WINDOW, &opening).unwrap().choice,
            &Choice::Default
        );
        assert!(coordinator.editor(OTHER, &other).is_ok());
        let new_review = prepare(&mut coordinator, WINDOW, &opening, latest);
        assert!(coordinator.admit(WINDOW, new_review).is_ok());
    }
}

#[test]
fn bad_replies_and_a_lost_reply_require_a_new_inventory_opening_and_review() {
    let mismatched = br#"{"result":{"charge_basis":"metered_api","allowance":{"amount":"1000","unit":"request"}}}"#;
    for (delivery, expected) in [
        (EditDelivery::NotDelivered, DispatchOutcome::UnknownOutcome),
        (
            EditDelivery::Delivered(mismatched),
            DispatchOutcome::MalformedOrMismatched,
        ),
        (
            EditDelivery::Delivered(br#"{"result":{}}"#),
            DispatchOutcome::MalformedOrMismatched,
        ),
        (
            EditDelivery::Delivered(br#"{"error":{"code":"not_found"}}"#),
            DispatchOutcome::StaleName,
        ),
        (
            EditDelivery::Delivered(br#"{"error":{"code":"future_code"}}"#),
            DispatchOutcome::Refused(Refusal::Unknown),
        ),
        (
            EditDelivery::Delivered(br#"{"error":{"code":"conflict"}}"#),
            DispatchOutcome::Refused(Refusal::Conflict),
        ),
    ] {
        let rows = [key(A)];
        let latest = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        let read = ticket(accept(&mut coordinator, latest, demand(Some(A), 0)), A);
        assert_eq!(
            coordinator.complete_read(&read, 0, good_reply(&read), MONTH, ZONE),
            BalanceWork::Deadline(30_000)
        );

        let first = clear_opening(&mut coordinator, WINDOW, latest, A).token;
        let second = clear_opening(&mut coordinator, OTHER, latest, A).token;
        let mut transport = Transport::default();
        let prepared = prepare(&mut coordinator, WINDOW, &first, latest);
        let original = transport
            .after_gate(&mut coordinator, WINDOW, prepared)
            .unwrap();
        let before_result = prepare(&mut coordinator, WINDOW, &first, latest);
        let b_review = coordinator.review(OTHER, &second).unwrap();
        let b_prepared = coordinator.prepare(OTHER, &b_review, latest).unwrap();
        assert!(coordinator.prepared_is_current(OTHER, &b_prepared));

        let result = coordinator
            .complete_dispatch(&original, 5, InventorySequence(2), delivery)
            .unwrap();
        assert_eq!(result.credential_key, A);
        assert_eq!(result.outcome, expected);
        assert_eq!(result.openings_ended, [first.clone(), second.clone()]);
        assert_eq!(result.barrier, Some(InventorySequence(2)));
        assert!(result.balance_invalidated);
        assert_eq!(result.balance_ticket.unwrap().credential_key(), A);
        assert!(result.reread_required);
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        assert_eq!(
            transport
                .after_gate(&mut coordinator, WINDOW, before_result)
                .unwrap_err(),
            EditRefusal::EndedOpening
        );
        assert_eq!(
            coordinator.open(OTHER, latest, A).unwrap_err(),
            EditRefusal::FreshInventoryRequired
        );
        assert_eq!(
            coordinator.prepare(OTHER, &b_review, latest).unwrap_err(),
            EditRefusal::EndedOpening
        );

        let later = snapshot(&rows, 3);
        assert_eq!(
            accept(&mut coordinator, later, demand(Some(A), 6)),
            BalanceWork::None
        );
        assert!(
            coordinator
                .complete_dispatch(
                    &original,
                    6,
                    later.sequence,
                    EditDelivery::Delivered(CLEARED)
                )
                .is_none()
        );
        assert_eq!(
            transport
                .after_gate(&mut coordinator, OTHER, b_prepared)
                .unwrap_err(),
            EditRefusal::EndedOpening
        );
        assert_eq!(
            coordinator.review(OTHER, &second),
            Err(EditRefusal::EndedOpening)
        );
        assert_eq!(transport.sent, [original.request().clone()]);

        let fresh = coordinator.open(OTHER, later, A).unwrap().token;
        assert_ne!(fresh, first);
        assert_ne!(fresh, second);
        assert_eq!(
            coordinator.editor(OTHER, &fresh).unwrap().choice,
            &Choice::PayPerUse(Some(AllowanceInput {
                amount: "1000".into(),
                unit: Unit::Request,
            }))
        );
        coordinator
            .set_choice(OTHER, &fresh, Choice::Default)
            .unwrap();
        let fresh_review = coordinator.review(OTHER, &fresh).unwrap();
        assert_ne!(fresh_review, b_review);
        let prepared = coordinator.prepare(OTHER, &fresh_review, later).unwrap();
        let new_dispatch = transport
            .after_gate(&mut coordinator, OTHER, prepared)
            .unwrap();
        assert_clear(&new_dispatch, &rows[0], &rows);
        assert_eq!(transport.sent.len(), 2);
    }
}
