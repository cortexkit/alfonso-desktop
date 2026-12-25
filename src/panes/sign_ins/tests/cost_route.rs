use std::time::Duration;

use alfonso_core::sign_ins::cost::BalanceState;
use rune::Tx;
use serde_json::json;

use super::super::route::{self, Arrival};
use super::cost_transport::{
    KEY, RESET, STATUS, WALL, allowance, bytes, list, listed_key, transport, windows,
};
use crate::{screen_tests::window_draws::in_window, shown::Shown, state::App};

fn open(s: &mut App, tx: &mut Tx) {
    list(s, vec![listed_key()]);
    route::poll(s, tx);
    assert!(s.panes.sign_ins.vault.open_row(KEY));
    route::poll(s, tx);
}

fn balance(s: &App) -> &BalanceState {
    Shown::peek(&s.panes.sign_ins).cost.balance()
}

fn tick(s: &mut App, seconds: f64, wall_ms: i64) {
    s.gate_clock += seconds;
    let wall = s.test_clock.as_ref().unwrap();
    wall.set(wall.get() + wall_ms);
}

fn issue_list(s: &mut App, tx: &mut Tx, notice: u64) {
    let transport = transport(s);
    transport.enqueue(Arrival::Inventory(
        transport.inventory(),
        bytes(json!({
            "result":{"kind":"changed", "epoch":"test", "seq":notice, "version":"1"}
        })),
    ));
    route::poll(s, tx);
}

#[test]
fn refresh_only_reads_allowance_and_does_not_redraw_identical_balance() {
    let (mut rt, b) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let version = Shown::version(&s.panes.sign_ins);
        let status = transport(s).take_request("spend.limits.status", json!({}));
        assert!(status.answer(Ok(STATUS.to_vec())));
        assert!(!route::poll(s, tx), "a pending balance stayed pending");
        assert_eq!(Shown::version(&s.panes.sign_ins), version);

        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(request.answer(Ok(bytes(allowance()))));
        assert!(route::poll(s, tx));
        assert_ne!(Shown::version(&s.panes.sign_ins), version);
        assert_eq!(
            balance(s),
            &BalanceState::Active {
                used: "0.650000001".into(),
                left: "0.599999999".into(),
                computers_missing: vec!["00000000000000000000000000000002".into()],
            }
        );
        // The initial allowance read had only a reset wake; completion
        // replaces it with the earlier refresh deadline.
        assert_eq!(transport(s).wakes.len(), 2);
        assert!(
            !transport(s).wakes[0].fire(),
            "the superseded wake was disposed"
        );
        tick(s, 29.999, 30_000);
    });
    in_window(&mut rt, &b, |s, tx| {
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        assert_eq!(
            transport(s).wakes.len(),
            2,
            "another window and 1 ms of wall jitter did not re-arm"
        );
        tick(s, 0.001, 1);
        let now = crate::gate::now(s);
        let scheduled = transport(s).wakes[1].deadline;
        assert!(scheduled.max(now) - scheduled.min(now) <= Duration::from_micros(500));
        assert!(transport(s).wakes[1].fire());
        s.wake_for_poll();
        assert!(
            transport(s).requests.is_empty(),
            "the wake only requests a poll"
        );

        let version = Shown::version(&s.panes.sign_ins);
        assert!(!route::poll(s, tx), "refresh keeps the previous balance");
        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(request.answer(Ok(bytes(allowance()))));
        assert!(
            !route::poll(s, tx),
            "identical Active results do not redraw"
        );
        assert_eq!(Shown::version(&s.panes.sign_ins), version);

        tick(s, 30., 30_000);
        assert!(!route::poll(s, tx));
        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        let mut reply = allowance();
        reply["result"]["keys"][0]["used"] = json!("0.75");
        reply["result"]["keys"][0]["left"] = json!("0.50");
        assert!(request.answer(Ok(bytes(reply))));
        assert!(route::poll(s, tx));
        assert_ne!(Shown::version(&s.panes.sign_ins), version);
    });
}

#[test]
fn queued_inventory_changes_retire_old_status_before_drain_launch() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let old = transport(s).take_request("spend.limits.status", json!({}));
        issue_list(s, tx, 1);
        issue_list(s, tx, 2);

        let mut changed = listed_key();
        changed["incarnation"] = json!("00000000000000000000000000000002");
        list(s, vec![changed]);
        list(s, vec![listed_key()]);
        assert!(old.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        assert_eq!(balance(s), &BalanceState::Pending);
        let replacement = transport(s).take_request("spend.limits.status", json!({}));
        assert!(replacement.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn reconnect_fences_old_inventory_and_failed_list_keeps_newer_read_eligible() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let old = transport(s).take_request("spend.limits.status", json!({}));
        transport(s).epoch = Some(2);
        route::poll(s, tx);
        assert!(
            transport(s).requests.is_empty(),
            "retained inventory is not current"
        );
        assert!(
            !old.answer(Ok(STATUS.to_vec())),
            "the old epoch's inbox was closed"
        );

        issue_list(s, tx, 1);
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        let first = transport(s).take_request("spend.limits.status", json!({}));
        issue_list(s, tx, 2);
        list(s, vec![json!(false)]);
        route::poll(s, tx);

        assert_eq!(balance(s), &BalanceState::Pending);
        let version = Shown::version(&s.panes.sign_ins);
        assert!(first.answer(Ok(STATUS.to_vec())));
        assert!(
            !route::poll(s, tx),
            "a retired status cannot change the balance"
        );
        assert_eq!(Shown::version(&s.panes.sign_ins), version);
        assert!(transport(s).requests.is_empty());

        list(s, vec![listed_key()]);
        route::poll(s, tx);
        transport(s).take_request("spend.limits.status", json!({}));
    });
}

#[test]
fn reset_guard_wins_over_the_deferred_calendar_retry() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        s.test_clock.as_ref().unwrap().set(RESET - 5_000);
        open(s, tx);
        assert!(
            transport(s)
                .take_request("spend.limits.status", json!({}))
                .answer(Ok(STATUS.to_vec()))
        );
        route::poll(s, tx);
        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        let mut reply = allowance();
        reply["result"]["time_zone"] = json!("Europe/London");
        assert!(request.answer(Ok(bytes(reply))));
        assert!(route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Unavailable);
        assert!(transport(s).requests.is_empty());
        assert_eq!(
            transport(s).wakes.len(),
            1,
            "the known reset already had the earliest wake"
        );
        let until_reset = transport(s).wakes[0].deadline - crate::gate::now(s);
        assert!(until_reset.abs_diff(Duration::from_secs(5)) <= Duration::from_micros(500));

        tick(s, 5., 5_000);
        assert!(route::poll(s, tx));
        let fresh = transport(s).take_request("spend.limits.status", json!({}));
        assert_eq!(balance(s), &BalanceState::Pending);
        tick(s, 25., 25_000);
        assert!(!route::poll(s, tx));
        assert!(
            transport(s).requests.is_empty(),
            "the old retry was cancelled when the reset passed"
        );
        let mut next: serde_json::Value = serde_json::from_slice(STATUS).unwrap();
        next["result"]["overall"]["month"]["resets_at_ms"] = json!(RESET + (RESET - WALL));
        assert!(fresh.answer(Ok(bytes(next))));
        assert!(!route::poll(s, tx));
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}
