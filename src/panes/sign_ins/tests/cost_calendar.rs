use std::time::Duration;

use alfonso_core::sign_ins::cost::BalanceState;
use serde_json::json;

use super::super::route;
use super::cost_transport::{
    KEY, RESET, STATUS, allowance, allowance_for, answer_status, balance, bytes, complete,
    failed_call, issue_list, list, listed_key, listed_key_as, open, status, tick, transport,
    windows,
};

fn active(s: &crate::state::App) {
    assert_eq!(
        balance(s),
        &BalanceState::Active {
            used: "0.650000001".into(),
            left: "0.599999999".into(),
            computers_missing: vec!["00000000000000000000000000000002".into()],
        }
    );
}

#[test]
fn a_known_reset_clears_active_and_reads_a_fresh_period() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        s.test_clock.as_ref().unwrap().set(RESET - 5_000);
        complete(s, tx);
        active(s);
        assert_eq!(transport(s).wakes.len(), 1);
        tick(s, 5., 5_000);
        assert!(transport(s).wakes[0].fire());
        s.wake_for_poll();
        assert!(transport(s).requests.is_empty());

        assert!(route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Pending);
        let fresh = transport(s).take_request("spend.limits.status", json!({}));
        assert!(fresh.answer(Ok(status(RESET + 60_000, "UTC"))));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn reset_precedes_a_queued_success_from_a_live_periodic_allowance() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        s.test_clock.as_ref().unwrap().set(RESET - 35_000);
        complete(s, tx);
        active(s);

        tick(s, 30., 30_000);
        assert!(!route::poll(s, tx));
        let old = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        active(s);
        assert!(old.answer(Ok(bytes(allowance()))));
        tick(s, 5., 5_000);
        assert!(transport(s).wakes.last_mut().unwrap().fire());

        assert!(route::poll(s, tx));
        assert_eq!(
            balance(s),
            &BalanceState::Pending,
            "the old success was drained only after the reset retired its ticket"
        );
        transport(s).take_request("spend.limits.status", json!({}));
    });
}

#[test]
fn a_failed_initial_status_retries_at_completion_plus_thirty_seconds() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let initial = transport(s).take_request("spend.limits.status", json!({}));
        assert!(initial.answer(Err(failed_call())));
        assert!(route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Unavailable);
        assert!(transport(s).requests.is_empty());
        assert_eq!(transport(s).wakes.len(), 1);
        let deadline = transport(s).wakes[0].deadline - crate::gate::now(s);
        assert!(deadline.abs_diff(Duration::from_secs(30)) <= Duration::from_micros(500));

        tick(s, 29.999, 0);
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        tick(s, 0.001, 0);
        assert!(!route::poll(s, tx));
        let retry = transport(s).take_request("spend.limits.status", json!({}));
        assert_eq!(balance(s), &BalanceState::Unavailable);
        assert!(retry.answer(Ok(STATUS.to_vec())));
        assert!(!route::poll(s, tx));
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn a_zone_contradiction_defers_one_revision_then_accepts_a_new_zone() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        answer_status(s, tx);
        let initial = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        let mut mismatch = allowance();
        mismatch["result"]["time_zone"] = json!("Europe/London");
        assert!(initial.answer(Ok(bytes(mismatch))));
        assert!(route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Unavailable);
        assert!(transport(s).requests.is_empty());

        tick(s, 29.999, 0);
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        tick(s, 0.001, 0);
        assert!(route::poll(s, tx));
        let retry = transport(s).take_request("spend.limits.status", json!({}));
        assert_eq!(balance(s), &BalanceState::Pending);

        assert!(retry.answer(Ok(status(RESET, "Europe/London"))));
        assert!(!route::poll(s, tx));
        let allowance_read =
            transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(!route::poll(s, tx));
        assert!(
            transport(s).requests.is_empty(),
            "installing the retry status did not retire its own ticket"
        );
        let mut matching = allowance();
        matching["result"]["time_zone"] = json!("Europe/London");
        assert!(allowance_read.answer(Ok(bytes(matching))));
        assert!(route::poll(s, tx));
        active(s);
        assert!(transport(s).requests.is_empty());
    });
}

#[test]
fn simultaneous_reset_and_contradiction_retry_produce_one_replacement() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        s.test_clock.as_ref().unwrap().set(RESET - 30_000);
        open(s, tx);
        answer_status(s, tx);
        let initial = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        let mut mismatch = allowance();
        mismatch["result"]["month"] = json!("2025-12");
        assert!(initial.answer(Ok(bytes(mismatch))));
        route::poll(s, tx);
        assert_eq!(balance(s), &BalanceState::Unavailable);

        tick(s, 30., 30_000);
        assert!(route::poll(s, tx));
        let retry = transport(s).take_request("spend.limits.status", json!({}));
        assert!(transport(s).requests.is_empty());
        assert!(retry.answer(Ok(status(RESET + 60_000, "UTC"))));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        tick(s, 30., 30_000);
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
    });
}

#[test]
fn an_early_wake_after_wall_time_moves_back_recomputes_the_reset() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        s.test_clock.as_ref().unwrap().set(RESET - 5_000);
        complete(s, tx);
        let original = transport(s).wakes[0].deadline;
        tick(s, 5., -2_000);
        assert!(transport(s).wakes[0].fire());
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        assert_eq!(transport(s).wakes.len(), 2);
        assert!(!transport(s).wakes[0].fire());
        let now = crate::gate::now(s);
        let recomputed = transport(s).wakes[1].deadline;
        assert!(recomputed > original);
        assert!((recomputed - now).abs_diff(Duration::from_secs(7)) <= Duration::from_micros(500));

        tick(s, 7., 7_000);
        assert!(transport(s).wakes[1].fire());
        route::poll(s, tx);
        transport(s).take_request("spend.limits.status", json!({}));
    });
}

#[test]
fn a_direct_key_switch_reuses_the_cached_period() {
    const OTHER: &str = "apikey:tavily:search";
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        list(s, vec![listed_key(), listed_key_as(OTHER, "3", "request")]);
        route::poll(s, tx);
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        route::poll(s, tx);
        answer_status(s, tx);
        let first = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(first.answer(Ok(bytes(allowance()))));
        route::poll(s, tx);
        active(s);

        assert!(s.panes.sign_ins.vault.open_row(OTHER));
        assert!(route::poll(s, tx));
        let other = transport(s).take_request("allowance.left", json!({"credentials": [OTHER]}));
        assert!(other.answer(Ok(bytes(allowance_for(OTHER)))));
        route::poll(s, tx);
        assert_eq!(
            balance(s),
            &BalanceState::Active {
                used: "1".into(),
                left: "2".into(),
                computers_missing: vec!["00000000000000000000000000000002".into()],
            }
        );
    });
}

#[test]
fn a_reset_without_demand_starts_no_status() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        s.test_clock.as_ref().unwrap().set(RESET - 5_000);
        complete(s, tx);
        let at = super::super::actions::opened(&s.panes.sign_ins).unwrap();
        let row = s.panes.sign_ins.vault.row_key(KEY).unwrap();
        super::super::actions::disclose(s, 1, &at, &row, tx);
        route::poll(s, tx);
        assert!(transport(s).requests.is_empty());
        assert!(!transport(s).wakes.last_mut().unwrap().fire());
        tick(s, 5., 5_000);
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
    });
}

#[test]
fn a_retirement_before_the_retry_deadline_cancels_the_calendar_revision() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        answer_status(s, tx);
        let initial = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        let mut mismatch = allowance();
        mismatch["result"]["time_zone"] = json!("Europe/London");
        assert!(initial.answer(Ok(bytes(mismatch))));
        route::poll(s, tx);
        assert_eq!(balance(s), &BalanceState::Unavailable);

        // A new subject before the deadline cancels the old one's deferred
        // revision; the cached calendar was already dropped by the mismatch.
        issue_list(s, tx, 1);
        let mut changed = listed_key();
        changed["incarnation"] = json!("00000000000000000000000000000002");
        list(s, vec![changed]);
        route::poll(s, tx);
        transport(s).take_request("spend.limits.status", json!({}));
        tick(s, 30., 0);
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
    });
}
