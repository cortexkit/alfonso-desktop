use alfonso_core::sign_ins::cost::BalanceState;
use alfonso_core::sign_ins::state::ReadKind;
use rune::Runtime;
use serde_json::json;

use super::super::TITLE;
use super::super::route::{self, Arrival};
use super::cost_transport::{
    KEY, STATUS, allowance, answer_status, balance, bytes, issue_list, list, listed_key, open,
    tick, transport, windows,
};
use crate::screen_tests::window_draws::in_window;
use crate::state::App;
use crate::views::place_key;

fn leave_both(rt: &mut Runtime<App>, b: &str) {
    in_window(rt, b, |s, tx| s.press_view(place_key("Fleet"), tx));
    rt.update(|s, tx| s.press_view(place_key("Fleet"), tx));
}

#[test]
fn navigating_away_while_status_is_pending_sends_no_allowance() {
    let (mut rt, b) = windows();
    let mut old = None;
    rt.update(|s, tx| {
        open(s, tx);
        old = Some(transport(s).take_request("spend.limits.status", json!({})));
    });
    let old = old.unwrap();
    leave_both(&mut rt, &b);
    assert!(!route::is_open(&rt.state));
    assert!(old.answer(Ok(STATUS.to_vec())));
    rt.update(|s, tx| {
        assert!(!route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Pending);
        assert!(transport(s).requests.is_empty());
    });
}

#[test]
fn close_fences_a_delayed_list_and_the_first_fresh_list_above_it_resumes() {
    let (mut rt, b) = windows();
    let mut second = None;
    rt.update(|s, tx| {
        open(s, tx);
        transport(s).take_request("spend.limits.status", json!({}));
        issue_list(s, tx, 1);
        second = Some(transport(s).take_list());
    });
    let second = second.unwrap();
    leave_both(&mut rt, &b);
    assert_eq!(
        rt.state.panes.sign_ins.vault.highest_list_sequence(),
        2,
        "the close floor includes the outstanding second list"
    );

    rt.update(|s, tx| {
        s.press_view(place_key(TITLE), tx);
        route::poll(s, tx);
        assert_eq!(s.panes.sign_ins.vault.highest_list_sequence(), 3);
        transport(s).enqueue(Arrival::Read(
            second,
            Ok(bytes(json!({"result":{"rows":[listed_key()]}}))),
        ));
        route::poll(s, tx);
        assert!(
            transport(s).requests.is_empty(),
            "the pre-close second list never reached the coordinator"
        );
        assert_eq!(balance(s), &BalanceState::Pending);
        assert!(s.panes.sign_ins.vault.open_row(KEY));

        issue_list(s, tx, 2);
        assert_eq!(s.panes.sign_ins.vault.highest_list_sequence(), 4);
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        let status = transport(s).take_request("spend.limits.status", json!({}));
        assert!(status.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn providers_admission_loss_fences_status_and_recovers_in_either_order() {
    for list_first in [false, true] {
        let (mut rt, _) = windows();
        rt.update(|s, tx| {
            open(s, tx);
            let status = transport(s).take_request("spend.limits.status", json!({}));
            let providers = transport(s).take_read(ReadKind::Providers);
            transport(s).enqueue(Arrival::Read(
                providers,
                Ok(bytes(
                    json!({"result":{"error":{"code":"not_found","class":"permanent"}}}),
                )),
            ));
            route::poll(s, tx);
            assert!(s.panes.sign_ins.vault.unrecognised());
            assert_eq!(balance(s), &BalanceState::Pending);
            assert!(status.answer(Ok(STATUS.to_vec())));
            route::poll(s, tx);
            assert!(transport(s).requests.is_empty());

            // A reopen issues the next Providers read. The old read cannot be
            // answered twice: its refusal was already applied.
            for id in s.windows.ids() {
                s.show_view_in(id, place_key("Fleet"));
            }
            route::poll(s, tx);
            s.show_view_in(s.windows.first_id(), place_key(TITLE));
            route::poll(s, tx);
            let providers = transport(s).take_read(ReadKind::Providers);
            let success = || {
                Arrival::Read(
                    providers.clone(),
                    Ok(bytes(json!({"result":{"providers":[]}}))),
                )
            };
            if list_first {
                list(s, vec![listed_key()]);
                route::poll(s, tx);
                assert!(s.panes.sign_ins.vault.unrecognised());
                assert!(s.panes.sign_ins.vault.open_row(KEY));
                transport(s).enqueue(success());
                route::poll(s, tx);
            } else {
                transport(s).enqueue(success());
                route::poll(s, tx);
                assert!(
                    transport(s).requests.is_empty(),
                    "provider success alone did not resurrect the pre-loss list"
                );
                assert!(s.panes.sign_ins.vault.unrecognised());
                list(s, vec![listed_key()]);
                route::poll(s, tx);
                assert!(s.panes.sign_ins.vault.open_row(KEY));
                route::poll(s, tx);
            }
            assert!(!s.panes.sign_ins.vault.unrecognised());
            let status = transport(s).take_request("spend.limits.status", json!({}));
            assert!(status.answer(Ok(STATUS.to_vec())));
            route::poll(s, tx);
            transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        });
    }
}

#[test]
fn an_accepted_failed_list_drops_period_work_and_wake_but_not_a_newer_list() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        answer_status(s, tx);
        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(request.answer(Ok(bytes(allowance()))));
        route::poll(s, tx);
        assert!(matches!(balance(s), BalanceState::Active { .. }));
        let old_wakes = transport(s).wakes.len();

        issue_list(s, tx, 1);
        let failed = transport(s).take_list();
        issue_list(s, tx, 2);
        transport(s).enqueue(Arrival::Read(
            failed,
            Ok(bytes(json!({"result":{"rows":[false]}}))),
        ));
        assert!(route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Pending);
        assert!(transport(s).requests.is_empty());
        assert_eq!(transport(s).wakes.len(), old_wakes);
        assert!(!transport(s).wakes.last_mut().unwrap().fire());

        // No close or admission loss invalidated this already-issued newer
        // list, so it is acceptable and must fetch a fresh period.
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        let status = transport(s).take_request("spend.limits.status", json!({}));
        assert!(status.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn same_key_identity_changes_at_a_due_refresh_reject_old_tickets_without_status() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        answer_status(s, tx);
        let initial = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(initial.answer(Ok(bytes(allowance()))));
        route::poll(s, tx);

        tick(s, 30., 30_000);
        route::poll(s, tx);
        let old = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        issue_list(s, tx, 1);
        let mut changed = listed_key();
        changed["incarnation"] = json!("00000000000000000000000000000002");
        list(s, vec![changed]);
        route::poll(s, tx);
        let changed_read =
            transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));

        issue_list(s, tx, 2);
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        let restored = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(old.answer(Ok(bytes(allowance()))));
        assert!(changed_read.answer(Ok(bytes(allowance()))));
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        assert!(restored.answer(Ok(bytes(allowance()))));
        assert!(route::poll(s, tx));
        assert!(matches!(balance(s), BalanceState::Active { .. }));
    });
}

#[test]
fn a_late_status_from_another_epoch_cannot_clear_the_current_ticket() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let old = transport(s).take_request("spend.limits.status", json!({}));
        transport(s).epoch = Some(2);
        route::poll(s, tx);
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        let current = transport(s).take_request("spend.limits.status", json!({}));

        assert!(transport(s).answer_late(old, Ok(STATUS.to_vec())));
        assert!(!route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Pending);
        assert!(transport(s).requests.is_empty());
        assert!(current.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}
