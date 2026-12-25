use super::*;

#[test]
fn foreign_ticket_cannot_complete_or_abandon_a_local_read() {
    for foreign_key in [A, B] {
        for abandon in [false, true] {
            let rows = [key(A), key(B)];
            let inventory = snapshot(&rows, 1);
            let mut local = Coordinator::new(FIRST);
            let mut foreign = Coordinator::new(FIRST);
            let own = ticket(accept(&mut local, inventory, demand(Some(A), 0)), A);
            let other = ticket(
                accept(&mut foreign, inventory, demand(Some(foreign_key), 0)),
                foreign_key,
            );

            let ignored = if abandon {
                local.abandon_read(&other, 1)
            } else {
                local.complete_read(&other, 1, good_reply(&other), MONTH, ZONE)
            };
            assert_eq!(
                ignored,
                BalanceWork::None,
                "foreign {foreign_key} ticket, abandon={abandon}"
            );
            assert_eq!(local.balance(), &BalanceState::Pending);
            assert_eq!(
                local.poll(inventory, demand(Some(A), 1), false),
                BalanceWork::None
            );

            let (finished, expected) = if abandon {
                (local.abandon_read(&own, 2), BalanceState::Unavailable)
            } else {
                (
                    local.complete_read(&own, 2, good_reply(&own), MONTH, ZONE),
                    active(),
                )
            };
            assert_eq!(finished, BalanceWork::Deadline(30_002));
            assert_eq!(local.balance(), &expected);
        }
    }
}

#[test]
fn two_uses_and_two_windows_share_the_same_live_read() {
    let rows = [recorded_key()];
    let id = rows[0].id.as_str();
    let listings = crate::sign_ins::uses::sections(&rows[0]);
    assert_eq!(listings.len(), 2);
    let inventory = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);

    assert_eq!(
        accept(&mut coordinator, inventory, demand(None, 0)),
        BalanceWork::None
    );
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(coordinator.configured_allowance(), None);

    let first = ticket(coordinator.poll(inventory, demand(Some(id), 1), false), id);
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(
        coordinator.configured_allowance(),
        Some(&Allowance::new("1000", Unit::Request).unwrap())
    );
    assert_eq!(
        coordinator.poll(inventory, demand(Some(id), 1), false),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.poll(inventory, demand(Some(id), 2), false),
        BalanceWork::None
    );
    assert_eq!(
        coordinator.complete_read(&first, 2, good_reply(&first), MONTH, ZONE),
        BalanceWork::Deadline(30_002)
    );
    assert_eq!(coordinator.balance(), &active());
}

#[test]
fn periodic_deadline_runs_from_finish_and_a_late_poll_issues_only_one_ticket() {
    enum Answer {
        Good,
        Failed,
        MonthMismatch,
        ZoneMismatch,
        Abandoned,
    }
    for answer in [
        Answer::Good,
        Answer::Failed,
        Answer::MonthMismatch,
        Answer::ZoneMismatch,
        Answer::Abandoned,
    ] {
        let rows = [key(A)];
        let inventory = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        let first = ticket(accept(&mut coordinator, inventory, demand(Some(A), 3)), A);
        let end = match answer {
            Answer::Good => coordinator.complete_read(&first, 7, good_reply(&first), MONTH, ZONE),
            Answer::Failed => {
                coordinator.complete_read(&first, 7, Err(Failure::CallFailed), MONTH, ZONE)
            }
            Answer::MonthMismatch => {
                coordinator.complete_read(&first, 7, good_reply(&first), "2026-02", ZONE)
            }
            Answer::ZoneMismatch => {
                coordinator.complete_read(&first, 7, good_reply(&first), MONTH, "Etc/UTC")
            }
            Answer::Abandoned => coordinator.abandon_read(&first, 7),
        };
        let expected = if matches!(answer, Answer::Good) {
            active()
        } else {
            BalanceState::Unavailable
        };
        assert_eq!(end, BalanceWork::Deadline(30_007));
        assert_eq!(coordinator.balance(), &expected);
        assert_eq!(coordinator.poll(inventory, demand(Some(A), 7), false), end);
        assert_eq!(
            coordinator.poll(inventory, demand(Some(A), 30_006), false),
            end
        );
        let refresh = ticket(
            coordinator.poll(inventory, demand(Some(A), 30_007), false),
            A,
        );
        assert_ne!(refresh, first);
        assert_eq!(coordinator.balance(), &expected);
        assert_eq!(coordinator.abandon_read(&first, 30_007), BalanceWork::None);
        assert_eq!(
            coordinator.poll(inventory, demand(Some(A), 30_007), false),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.complete_read(&refresh, 30_010, Err(Failure::CallFailed), MONTH, ZONE),
            BalanceWork::Deadline(60_010)
        );
        assert_eq!(coordinator.balance(), &BalanceState::Unavailable);

        let late = ticket(
            coordinator.poll(inventory, demand(Some(A), 200_000), false),
            A,
        );
        assert_eq!(
            coordinator.poll(inventory, demand(Some(A), 200_000), false),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.abandon_read(&late, 200_000),
            BalanceWork::Deadline(230_000)
        );
        assert_eq!(
            coordinator.poll(inventory, demand(None, 200_000), false),
            BalanceWork::None
        );
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        assert_eq!(
            coordinator.poll(inventory, demand(None, 230_000), false),
            BalanceWork::None
        );
    }
}

#[test]
fn external_invalidation_issues_now_instead_of_waiting_for_the_deadline() {
    let rows = [key(A)];
    let inventory = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let first = ticket(accept(&mut coordinator, inventory, demand(Some(A), 0)), A);
    assert_eq!(
        coordinator.complete_read(&first, 0, good_reply(&first), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    assert_eq!(coordinator.balance(), &active());
    assert_eq!(
        coordinator.poll(inventory, demand(Some(A), 5), false),
        BalanceWork::Deadline(30_000)
    );
    assert_eq!(coordinator.balance(), &active());
    let replacement = ticket(coordinator.poll(inventory, demand(Some(A), 5), true), A);
    assert_ne!(replacement, first);
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(
        coordinator.poll(inventory, demand(Some(A), 5), false),
        BalanceWork::None
    );
}

#[test]
fn notices_during_a_live_read_coalesce_after_completion_or_abandonment() {
    for abandon in [false, true] {
        let rows = [key(A)];
        let inventory = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        let first = ticket(accept(&mut coordinator, inventory, demand(Some(A), 0)), A);
        assert_eq!(
            coordinator.complete_read(&first, 0, good_reply(&first), MONTH, ZONE),
            BalanceWork::Deadline(30_000)
        );
        let reading = ticket(
            coordinator.poll(inventory, demand(Some(A), 30_000), false),
            A,
        );
        assert_eq!(coordinator.balance(), &active());
        for now in [30_001, 30_002] {
            assert_eq!(
                coordinator.poll(inventory, demand(Some(A), now), true),
                BalanceWork::None
            );
            assert_eq!(coordinator.balance(), &BalanceState::Pending);
        }
        let after = if abandon {
            coordinator.abandon_read(&reading, 30_003)
        } else {
            coordinator.complete_read(&reading, 30_003, good_reply(&reading), MONTH, ZONE)
        };
        let replacement = ticket(after, A);
        assert_ne!(replacement, reading);
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        assert_eq!(
            coordinator.abandon_read(&reading, 30_004),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.poll(inventory, demand(Some(A), 30_004), false),
            BalanceWork::None
        );
        assert_eq!(
            coordinator.complete_read(&replacement, 30_005, good_reply(&replacement), MONTH, ZONE),
            BalanceWork::Deadline(60_005)
        );
        assert_eq!(coordinator.balance(), &active());
    }
}

#[test]
fn calendar_reset_replaces_a_live_ticket_even_if_a_notice_was_pending() {
    let rows = [key(A)];
    let inventory = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let first = ticket(accept(&mut coordinator, inventory, demand(Some(A), 0)), A);
    assert_eq!(
        coordinator.poll(inventory, demand(Some(A), 1), true),
        BalanceWork::None
    );

    let reset = Demand {
        calendar_revision: CalendarRevision(1),
        ..demand(Some(A), 2)
    };
    let second = ticket(coordinator.poll(inventory, reset, false), A);
    assert_ne!(second, first);
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(coordinator.poll(inventory, reset, false), BalanceWork::None);
    assert_eq!(
        coordinator.complete_read(&first, 3, good_reply(&first), MONTH, ZONE),
        BalanceWork::None
    );
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    assert_eq!(
        coordinator.complete_read(&second, 4, good_reply(&second), MONTH, ZONE),
        BalanceWork::Deadline(30_004)
    );
    assert_eq!(coordinator.balance(), &active());
}

#[test]
fn switch_away_and_back_and_collapse_do_not_revive_a_ticket() {
    let rows = [key(A), key(B)];
    let inventory = snapshot(&rows, 1);
    let mut coordinator = Coordinator::new(FIRST);
    let first_a = ticket(accept(&mut coordinator, inventory, demand(Some(A), 0)), A);
    let b = ticket(coordinator.poll(inventory, demand(Some(B), 1), false), B);
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    let second_a = ticket(coordinator.poll(inventory, demand(Some(A), 2), false), A);
    assert_ne!(second_a, first_a);
    assert_eq!(
        coordinator.complete_read(&second_a, 3, good_reply(&second_a), MONTH, ZONE),
        BalanceWork::Deadline(30_003)
    );
    for retired in [&b, &first_a] {
        assert_eq!(
            coordinator.complete_read(retired, 4, Err(Failure::CallFailed), MONTH, ZONE),
            BalanceWork::None
        );
        assert_eq!(coordinator.balance(), &active());
    }
    let third_a = ticket(
        coordinator.poll(inventory, demand(Some(A), 30_003), false),
        A,
    );
    assert_eq!(
        coordinator.poll(inventory, demand(None, 30_004), false),
        BalanceWork::None
    );
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
    let fourth_a = ticket(
        coordinator.poll(inventory, demand(Some(A), 30_005), false),
        A,
    );
    assert_ne!(fourth_a, third_a);
    assert_eq!(
        coordinator.complete_read(&third_a, 30_006, good_reply(&third_a), MONTH, ZONE),
        BalanceWork::None
    );
    assert_eq!(coordinator.balance(), &BalanceState::Pending);
}
