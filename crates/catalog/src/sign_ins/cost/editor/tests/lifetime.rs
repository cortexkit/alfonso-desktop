use super::*;
use crate::sign_ins::cost::tests::{B, NEXT, deliver, good_reply, ticket};
use crate::sign_ins::cost::{BalanceState, InventoryAcceptance};
use crate::wire::connectors::{Kind, Plan, State};
use crate::wire::sync::{Conflict, Synced};

fn changed_review(
    coordinator: &mut Coordinator,
    owner: Owner,
    token: &OpeningToken,
) -> ReviewToken {
    coordinator
        .set_choice(owner, token, Choice::CoveredByPlan)
        .unwrap();
    coordinator.review(owner, token).unwrap()
}

#[test]
fn stale_snapshots_do_not_open_refresh_or_prepare_and_an_ignored_delivery_does_not_end_openings() {
    let rows = [key(A), key(B)];
    let older = snapshot(&rows, 41);
    let current = snapshot(&rows, 42);
    let mut coordinator = Coordinator::new(FIRST);
    assert_eq!(
        coordinator.open(WINDOW, older, B).unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    assert_eq!(
        accept(&mut coordinator, older, demand(None, 0)),
        BalanceWork::None
    );
    assert_eq!(
        accept(&mut coordinator, current, demand(None, 1)),
        BalanceWork::None
    );
    let read = ticket(coordinator.poll(current, demand(Some(B), 2), false), B);
    let opening = coordinator.open(WINDOW, current, B).unwrap();
    assert_eq!(
        coordinator.poll(current, demand(Some(B), 2), false),
        BalanceWork::None
    );
    let latest = coordinator
        .refresh_units(WINDOW, &opening.token, current)
        .unwrap()
        .unwrap();
    let review = changed_review(&mut coordinator, WINDOW, &opening.token);
    assert_eq!(
        coordinator.open(WINDOW, older, B).unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    assert_eq!(
        coordinator
            .refresh_units(WINDOW, &opening.token, older)
            .unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    assert_eq!(
        coordinator.prepare(WINDOW, &review, older).unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    for disregarded in [
        snapshot(&[], 41),
        snapshot(&[], 42),
        Snapshot {
            rows: &[],
            generation: NEXT,
            sequence: InventorySequence(43),
        },
    ] {
        assert_eq!(
            deliver(&mut coordinator, disregarded, demand(None, 3)),
            InventoryAcceptance::Ignored
        );
    }
    authorize_requests(&mut coordinator, &latest);
    let prepared = coordinator.prepare(WINDOW, &review, current).unwrap();
    assert_eq!(request_body(&prepared)["params"]["credential_id"], B);
    assert_eq!(
        coordinator.complete_read(&read, 3, good_reply(&read), "2026-01", "UTC"),
        BalanceWork::Deadline(30_003)
    );
    assert!(matches!(coordinator.balance(), BalanceState::Active { .. }));
    assert!(coordinator.prepared_is_current(WINDOW, &prepared));
}

#[test]
fn prepare_checks_rows_without_spending_review_on_a_refusal() {
    let rows = [key(A)];
    let current = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(current);
    let review = changed_review(&mut coordinator, WINDOW, &opening.token);
    let different = [Connector {
        label: Some("not reviewed".into()),
        ..key(A)
    }];
    assert_eq!(
        coordinator
            .prepare(WINDOW, &review, snapshot(&different, 1))
            .unwrap_err(),
        EditRefusal::IneligibleSubject
    );
    assert_eq!(
        coordinator.prepare(OTHER, &review, current).unwrap_err(),
        EditRefusal::WrongOwner
    );
    let prepared = coordinator.prepare(WINDOW, &review, current).unwrap();
    assert!(!coordinator.prepared_is_current(OTHER, &prepared));
    assert!(coordinator.prepared_is_current(WINDOW, &prepared));
}

#[test]
fn review_prepares_once_and_new_review_or_edit_and_reversal_expires_it() {
    let rows = [key(A)];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    let r1 = changed_review(&mut coordinator, WINDOW, &opening.token);
    let p1 = coordinator.prepare(WINDOW, &r1, snapshot).unwrap();
    assert_eq!(
        coordinator.prepare(WINDOW, &r1, snapshot).unwrap_err(),
        EditRefusal::AlreadyPrepared
    );
    assert!(coordinator.prepared_is_current(WINDOW, &p1));
    let r2 = coordinator.review(WINDOW, &opening.token).unwrap();
    assert_ne!(r1, r2);
    assert!(!coordinator.prepared_is_current(WINDOW, &p1));
    assert_eq!(
        coordinator.prepare(WINDOW, &r1, snapshot).unwrap_err(),
        EditRefusal::ExpiredReview
    );

    let p2 = coordinator.prepare(WINDOW, &r2, snapshot).unwrap();
    coordinator
        .set_choice(WINDOW, &opening.token, Choice::CoveredByPlan)
        .unwrap();
    assert!(coordinator.prepared_is_current(WINDOW, &p2));
    coordinator
        .set_choice(WINDOW, &opening.token, Choice::Default)
        .unwrap();
    coordinator
        .set_choice(WINDOW, &opening.token, Choice::CoveredByPlan)
        .unwrap();
    assert!(!coordinator.prepared_is_current(WINDOW, &p2));
    assert_eq!(
        coordinator.prepare(WINDOW, &r2, snapshot).unwrap_err(),
        EditRefusal::ExpiredReview
    );
    let r3 = coordinator.review(WINDOW, &opening.token).unwrap();
    assert!(coordinator.prepare(WINDOW, &r3, snapshot).is_ok());
}

#[test]
fn accepted_change_and_restoration_ends_both_openings_permanently() {
    type RowChange = fn(&mut Connector);
    let changes: [(&str, RowChange); 11] = [
        ("label", |row| row.label = Some("Different label".into())),
        ("name", |row| row.name = "Different name".into()),
        ("catalog provider", |row| {
            row.provider = Some("another-catalog-provider".into())
        }),
        ("model provider", |row| {
            row.fusiform_provider_id = Some("another-model-provider".into())
        }),
        ("plan", |row| {
            row.plan = Some(Plan {
                tier: "pro".into(),
                name: None,
                source: "user".into(),
            })
        }),
        ("uses", |row| {
            row.groups.retain(|group| group != "media-provider")
        }),
        ("basis", |row| {
            row.cost = Metadata::Known {
                basis: Basis::SubscriptionIncluded,
                source: Source::Override,
                allowance: None,
            }
        }),
        ("incarnation", |row| {
            row.incarnation = "00000000000000000000000000000002".into()
        }),
        ("allowance", |row| {
            row.cost = cost("1001", Unit::Request, Source::Override)
        }),
        ("synced", |row| {
            row.sync = Some(Synced { items: Vec::new() })
        }),
        ("damaged", |row| row.status.state = State::Damaged),
    ];
    for (fact, change) in changes {
        let rows = [key(A)];
        let initial = snapshot(&rows, 1);
        let (mut coordinator, first) = opened(initial);
        let second = coordinator.open(OTHER, initial, A).unwrap();
        let review_first = changed_review(&mut coordinator, WINDOW, &first.token);
        let review_second = changed_review(&mut coordinator, OTHER, &second.token);
        let prepared = coordinator.prepare(WINDOW, &review_first, initial).unwrap();

        let mut changed = rows.clone();
        change(&mut changed[0]);
        assert_eq!(
            accept(&mut coordinator, snapshot(&changed, 2), demand(None, 1)),
            BalanceWork::None
        );
        let restored = snapshot(&rows, 3);
        assert_eq!(
            accept(&mut coordinator, restored, demand(None, 2)),
            BalanceWork::None
        );

        assert!(
            !coordinator.prepared_is_current(WINDOW, &prepared),
            "{fact}"
        );
        for (owner, opening, review) in [
            (WINDOW, first, review_first),
            (OTHER, second, review_second),
        ] {
            assert_eq!(
                coordinator.review(owner, &opening.token),
                Err(EditRefusal::EndedOpening),
                "{fact}"
            );
            assert_eq!(
                coordinator.prepare(owner, &review, restored).unwrap_err(),
                EditRefusal::EndedOpening,
                "{fact}"
            );
            assert!(
                !coordinator.complete_units(&opening.lookup.unwrap(), Lookup::NoCoverage),
                "{fact}"
            );
        }
        let fresh = coordinator.open(WINDOW, restored, A).unwrap();
        let review = changed_review(&mut coordinator, WINDOW, &fresh.token);
        let expected = json!({"method": "operator.op", "params": {
            "charge_basis": "subscription_included", "credential_id": A,
            "incarnation": "00000000000000000000000000000001", "op": "admin.set_charge_basis", "v": 3
        }});
        assert_eq!(
            request_body(&coordinator.prepare(WINDOW, &review, restored).unwrap()),
            expected,
            "{fact}"
        );
    }
}

#[test]
fn missing_subject_ends_its_opening_without_ending_an_unrelated_opening() {
    let rows = [key(A), key(B)];
    let (mut coordinator, a) = opened(snapshot(&rows, 1));
    let b = coordinator.open(OTHER, snapshot(&rows, 1), B).unwrap();
    let remaining = snapshot(&rows[1..], 2);
    assert_eq!(
        accept(&mut coordinator, remaining, demand(None, 1)),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.editor(WINDOW, &a.token).unwrap_err(),
        EditRefusal::EndedOpening
    );
    let review = changed_review(&mut coordinator, OTHER, &b.token);
    assert!(coordinator.prepare(OTHER, &review, remaining).is_ok());
    assert_eq!(
        coordinator.editor(OTHER, &b.token).unwrap().seed_sequence,
        InventorySequence(1)
    );
}

#[test]
fn rejects_non_edit_subjects_and_invalid_wire_identity() {
    let original = key(A);
    let inventory_cases = [
        (
            vec![Connector {
                id: "  ".into(),
                ..original.clone()
            }],
            "  ",
        ),
        (vec![original.clone(), original.clone()], A),
        (
            vec![Connector {
                kind: Kind::Account,
                ..original.clone()
            }],
            A,
        ),
        (
            vec![Connector {
                home_computer: Some("remote".into()),
                ..original.clone()
            }],
            A,
        ),
        (
            vec![Connector {
                sync_conflict: Some(Conflict {
                    candidates: Vec::new(),
                }),
                ..original.clone()
            }],
            A,
        ),
        (
            vec![Connector {
                sync: Some(Synced { items: Vec::new() }),
                ..original.clone()
            }],
            A,
        ),
        (
            vec![Connector {
                cost: Metadata::Unreadable,
                ..original.clone()
            }],
            A,
        ),
        (vec![original.clone()], B),
    ];
    for (rows, key) in inventory_cases {
        let snapshot = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        assert_eq!(
            accept(&mut coordinator, snapshot, demand(None, 0)),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.open(WINDOW, snapshot, key).unwrap_err(),
            EditRefusal::IneligibleSubject
        );
    }
    let rows = [Connector {
        incarnation: "not a fingerprint".into(),
        ..original
    }];
    let snapshot = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    assert_eq!(
        accept(&mut coordinator, snapshot, demand(None, 0)),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.open(WINDOW, snapshot, A).unwrap_err(),
        EditRefusal::Wire(InvalidEdit::InvalidIdentity)
    );
}

#[test]
fn distinct_openings_survive_only_their_own_lifetime_and_coordinator() {
    let rows = [key(A)];
    let initial = snapshot(&rows, 1);
    let (mut coordinator, first) = opened(initial);
    let (mut other_coordinator, foreign) = opened(initial);
    assert_ne!(first.token, foreign.token);
    assert_eq!(
        coordinator.editor(WINDOW, &foreign.token).unwrap_err(),
        EditRefusal::EndedOpening
    );
    assert!(!other_coordinator.complete_units(first.lookup.as_ref().unwrap(), Lookup::NoCoverage));
    authorize_requests(&mut other_coordinator, &foreign.lookup.unwrap());

    let second = coordinator.open(WINDOW, initial, A).unwrap();
    assert_ne!(first.token, second.token);
    assert_eq!(
        coordinator.close(OTHER, &first.token),
        Err(EditRefusal::WrongOwner)
    );
    coordinator.close(WINDOW, &first.token).unwrap();
    assert!(!coordinator.complete_units(&first.lookup.unwrap(), Lookup::NoCoverage));
    assert_eq!(
        coordinator.review(WINDOW, &first.token),
        Err(EditRefusal::EndedOpening)
    );
    let review = changed_review(&mut coordinator, WINDOW, &second.token);
    let prepared = coordinator.prepare(WINDOW, &review, initial).unwrap();

    coordinator.change_connection(NEXT, InventorySequence(1));
    assert!(!coordinator.prepared_is_current(WINDOW, &prepared));
    assert!(!coordinator.complete_units(&second.lookup.unwrap(), Lookup::NoCoverage));
    assert_eq!(
        coordinator.review(WINDOW, &second.token),
        Err(EditRefusal::EndedOpening)
    );
    assert_eq!(
        coordinator.prepare(WINDOW, &review, initial).unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    let next = Snapshot {
        rows: &rows,
        sequence: InventorySequence(2),
        generation: NEXT,
    };
    assert_eq!(
        coordinator.open(WINDOW, next, A).unwrap_err(),
        EditRefusal::StaleSnapshot
    );
    assert_eq!(
        accept(&mut coordinator, next, demand(None, 1)),
        BalanceWork::None
    );
    let reopened = coordinator.open(WINDOW, next, A).unwrap();
    assert_ne!(first.token, reopened.token);
    assert_ne!(second.token, reopened.token);
    assert_eq!(
        coordinator.prepare(WINDOW, &review, next).unwrap_err(),
        EditRefusal::EndedOpening
    );
}
