use super::*;
use crate::wire::connectors::{Condition, ConditionReason, Kind, Plan, State};
use crate::wire::sync::{Candidate, Conflict, Synced};

fn synced() -> Synced {
    Synced {
        items: vec![Candidate {
            item_id: "saved-item".into(),
            version: 1,
            owner: COMPUTER.into(),
            created_at_ms: 10,
            in_use: true,
        }],
    }
}

fn notice() -> Condition {
    Condition {
        reason: ConditionReason::ProviderIneligible,
        since_ms: 10,
        action_url: None,
    }
}

#[test]
fn inventory_and_poll_require_a_unique_eligible_expanded_key() {
    let base = key(A);
    let no_allowance = Metadata::Known {
        basis: Basis::MeteredApi,
        source: Source::Override,
        allowance: None,
    };
    let cases = [
        ("not expanded", None, vec![base.clone()]),
        ("missing", Some(B), vec![base.clone()]),
        (
            "blank",
            Some(" \t"),
            vec![Connector {
                id: " \t".into(),
                ..base.clone()
            }],
        ),
        (
            "no allowance",
            Some(A),
            vec![Connector {
                cost: no_allowance,
                ..base.clone()
            }],
        ),
        (
            "account",
            Some(A),
            vec![Connector {
                kind: Kind::Account,
                ..base.clone()
            }],
        ),
        (
            "remote copy",
            Some(A),
            vec![Connector {
                home_computer: Some(COMPUTER.into()),
                ..base.clone()
            }],
        ),
        (
            "conflict",
            Some(A),
            vec![Connector {
                sync_conflict: Some(Conflict {
                    candidates: synced().items,
                }),
                ..base.clone()
            }],
        ),
        (
            "damaged",
            Some(A),
            vec![Connector {
                status: crate::wire::connectors::Status {
                    state: State::Damaged,
                },
                ..base.clone()
            }],
        ),
        (
            "unreadable",
            Some(A),
            vec![Connector {
                cost: Metadata::Unreadable,
                ..base.clone()
            }],
        ),
        (
            "ambiguous even if one row is ineligible",
            Some(A),
            vec![
                base.clone(),
                Connector {
                    kind: Kind::Account,
                    ..base
                },
            ],
        ),
    ];
    for (case, expanded, rows) in cases {
        let inventory = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        assert_eq!(
            accept(&mut coordinator, inventory, demand(expanded, 0)),
            BalanceWork::None,
            "{case}"
        );
        assert_eq!(
            coordinator.poll(inventory, demand(expanded, 1), false),
            BalanceWork::None,
            "{case}"
        );
        assert_eq!(coordinator.balance(), &BalanceState::Pending, "{case}");
        assert_eq!(coordinator.configured_allowance(), None, "{case}");
    }
}

#[test]
fn synced_method_and_plan_allowances_are_readable_and_row_ids_are_used_unmodified() {
    for source in [Source::Method, Source::Plan] {
        let id = " key-with-spaces ";
        let rows = [Connector {
            sync: Some(synced()),
            condition: Some(notice()),
            cost: cost("1000", Unit::Request, source),
            ..key(id)
        }];
        let inventory = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        let first = ticket(accept(&mut coordinator, inventory, demand(Some(id), 0)), id);
        assert_eq!(
            coordinator.poll(inventory, demand(Some(id), 0), false),
            BalanceWork::None
        );

        let mut changed = rows.clone();
        changed[0].sync.as_mut().unwrap().items[0].version += 1;
        let replacement = ticket(
            accept(&mut coordinator, snapshot(&changed, 2), demand(Some(id), 1)),
            id,
        );
        assert_ne!(replacement, first);
        assert_eq!(
            coordinator.complete_read(&first, 2, good_reply(&first), MONTH, ZONE),
            BalanceWork::None
        );
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
    }
}

#[test]
fn changing_reviewed_identity_facts_retires_the_read_at_acceptance() {
    let base = Connector {
        plan: Some(Plan {
            tier: "free".into(),
            name: Some("trial".into()),
            source: "detected".into(),
        }),
        ..key(A)
    };
    let changes: [fn(&mut Connector); 12] = [
        |r| r.incarnation = "another-incarnation".into(),
        |r| r.name = "another-name".into(),
        |r| r.label = None,
        |r| r.provider = Some("another-catalog-provider".into()),
        |r| r.fusiform_provider_id = None,
        |r| r.plan.as_mut().unwrap().tier = "another-tier".into(),
        |r| r.plan.as_mut().unwrap().name = None,
        |r| r.plan.as_mut().unwrap().source = "another-plan-source".into(),
        |r| r.cost = cost("1000", Unit::Request, Source::Plan),
        |r| r.cost = cost("1001", Unit::Request, Source::Override),
        |r| r.groups.clear(),
        |r| r.sync = Some(synced()),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let rows = [base.clone()];
        let mut changed = rows.clone();
        change(&mut changed[0]);
        let mut coordinator = Coordinator::new(FIRST);
        let first = ticket(
            accept(&mut coordinator, snapshot(&rows, 1), demand(Some(A), 0)),
            A,
        );
        let work = accept(&mut coordinator, snapshot(&changed, 2), demand(Some(A), 1));
        assert!(
            matches!(work, BalanceWork::Read(_)),
            "change {i} did not retire the first read"
        );
        assert_ne!(ticket(work, A), first);
        assert_eq!(
            coordinator.complete_read(&first, 2, good_reply(&first), MONTH, ZONE),
            BalanceWork::None
        );
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
    }
}

#[test]
fn unchanged_identity_keeps_the_balance_and_deadline() {
    let rows = [key(A)];
    let mut coordinator = Coordinator::new(FIRST);
    let first = ticket(
        accept(&mut coordinator, snapshot(&rows, 1), demand(Some(A), 0)),
        A,
    );
    assert_eq!(
        coordinator.complete_read(&first, 0, good_reply(&first), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    let mut updated = rows.clone();
    updated[0].condition = Some(notice());
    updated[0].groups.reverse();
    assert_eq!(
        accept(&mut coordinator, snapshot(&updated, 2), demand(Some(A), 5)),
        BalanceWork::Deadline(30_000)
    );
    assert_eq!(coordinator.balance(), &active());
}

#[test]
fn an_accepted_removal_or_change_followed_by_restoration_cannot_revive_a_read() {
    let rows = [key(A)];
    let changed = [Connector {
        incarnation: "replacement".into(),
        ..key(A)
    }];
    for intervening in [&[][..], &changed[..]] {
        let mut coordinator = Coordinator::new(FIRST);
        let first = ticket(
            accept(&mut coordinator, snapshot(&rows, 1), demand(Some(A), 0)),
            A,
        );
        let interim = accept(
            &mut coordinator,
            snapshot(intervening, 2),
            demand(Some(A), 1),
        );
        let interim_ticket = if intervening.is_empty() {
            assert_eq!(interim, BalanceWork::None);
            assert_eq!(coordinator.configured_allowance(), None);
            None
        } else {
            Some(ticket(interim, A))
        };
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        let restored = ticket(
            accept(&mut coordinator, snapshot(&rows, 3), demand(Some(A), 2)),
            A,
        );
        assert_ne!(restored, first);
        assert_eq!(
            coordinator.complete_read(&first, 3, good_reply(&first), MONTH, ZONE),
            BalanceWork::None
        );
        if let Some(interim_ticket) = interim_ticket {
            assert_ne!(restored, interim_ticket);
            assert_eq!(
                coordinator.abandon_read(&interim_ticket, 4),
                BalanceWork::None
            );
        }
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        assert_eq!(
            coordinator.complete_read(&restored, 5, good_reply(&restored), MONTH, ZONE),
            BalanceWork::Deadline(30_005)
        );
        assert_eq!(coordinator.balance(), &active());
    }
}

#[test]
fn a_current_snapshot_can_expand_b_and_stale_snapshots_cannot_change_its_demand() {
    let rows = [key(A), key(B)];
    let first = snapshot(&rows, 0);
    let latest = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);

    assert_eq!(
        coordinator.poll(first, demand(Some(A), 0), true),
        BalanceWork::None
    );
    assert_eq!(
        accept(&mut coordinator, first, demand(None, 0)),
        BalanceWork::None
    );
    let b = ticket(coordinator.poll(first, demand(Some(B), 1), false), B);
    assert_eq!(
        accept(&mut coordinator, latest, demand(Some(B), 2)),
        BalanceWork::None
    );

    let empty_duplicate = snapshot(&[], 1);
    let old_generation = Snapshot {
        generation: NEXT,
        ..latest
    };
    let wrong_connection = Snapshot {
        sequence: InventorySequence(20),
        ..old_generation
    };
    for ignored in [first, empty_duplicate, wrong_connection] {
        assert_eq!(
            deliver(&mut coordinator, ignored, demand(None, 3)),
            InventoryAcceptance::Ignored
        );
    }
    for stale in [first, old_generation, snapshot(&rows, 2)] {
        let reset_to_a = Demand {
            calendar_revision: CalendarRevision(99),
            ..demand(Some(A), 4)
        };
        assert_eq!(coordinator.poll(stale, reset_to_a, true), BalanceWork::None);
    }

    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(
        coordinator.complete_read(&b, 5, good_reply(&b), MONTH, ZONE),
        BalanceWork::Deadline(30_005)
    );
    assert_eq!(coordinator.balance(), &active());
    assert_eq!(
        coordinator.poll(latest, demand(Some(B), 6), false),
        BalanceWork::Deadline(30_005)
    );
    assert_eq!(
        accept(&mut coordinator, snapshot(&rows, 2), demand(Some(B), 7)),
        BalanceWork::Deadline(30_005)
    );
}

#[test]
fn reconnect_waits_for_a_fresh_delivery_and_uses_its_current_expanded_key() {
    let rows = [key(A), key(B)];
    let old = snapshot(&rows, 5);
    for (expanded, new_rows, expected) in [
        (Some(A), &rows[..], Some(A)),
        (Some(A), &rows[1..], None),
        (None, &rows[..], None),
        (Some(B), &rows[..], Some(B)),
    ] {
        let mut coordinator = Coordinator::new(FIRST);
        let retired = ticket(accept(&mut coordinator, old, demand(Some(A), 0)), A);
        let highest_issued = InventorySequence(6);
        coordinator.change_connection(NEXT, highest_issued);
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        assert_eq!(coordinator.configured_allowance(), None);

        let unaccepted = Snapshot {
            generation: NEXT,
            ..snapshot(new_rows, 7)
        };
        assert_eq!(
            coordinator.poll(old, demand(expanded, 1), true),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.poll(unaccepted, demand(expanded, 1), true),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.complete_read(&retired, 2, good_reply(&retired), MONTH, ZONE),
            BalanceWork::None
        );
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        assert_eq!(
            deliver(&mut coordinator, snapshot(&rows, 6), demand(Some(A), 3)),
            InventoryAcceptance::Ignored
        );
        assert_eq!(
            deliver(
                &mut coordinator,
                Snapshot {
                    sequence: old.sequence,
                    ..unaccepted
                },
                demand(Some(B), 3)
            ),
            InventoryAcceptance::Ignored
        );

        let work = accept(&mut coordinator, unaccepted, demand(expanded, 4));
        if let Some(key) = expected {
            let fresh = ticket(work, key);
            assert_ne!(fresh, retired);
            assert_eq!(
                coordinator.poll(unaccepted, demand(expanded, 4), false),
                BalanceWork::None
            );
            assert_eq!(coordinator.abandon_read(&retired, 4), BalanceWork::None);
            assert_eq!(
                coordinator.complete_read(&fresh, 5, good_reply(&fresh), MONTH, ZONE),
                BalanceWork::Deadline(30_005)
            );
            assert_eq!(coordinator.balance(), &active());
        } else {
            assert_eq!(work, BalanceWork::None);
            assert_eq!(
                coordinator.poll(unaccepted, demand(expanded, 4), false),
                BalanceWork::None
            );
            assert_eq!(coordinator.balance(), &BalanceState::Pending);
            assert_eq!(coordinator.configured_allowance(), None);
        }
    }
}

#[test]
fn connection_change_clears_a_held_balance() {
    let rows = [key(A)];
    let inventory = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let read = ticket(accept(&mut coordinator, inventory, demand(Some(A), 0)), A);
    assert_eq!(
        coordinator.complete_read(&read, 0, good_reply(&read), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    assert_eq!(coordinator.balance(), &active());

    coordinator.change_connection(NEXT, inventory.sequence);
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(coordinator.configured_allowance(), None);
    assert_eq!(
        coordinator.poll(inventory, demand(Some(A), 30_001), false),
        BalanceWork::None
    );
}
