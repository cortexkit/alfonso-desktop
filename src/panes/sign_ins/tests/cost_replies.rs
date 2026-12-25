use alfonso_core::sign_ins::cost::BalanceState;
use serde_json::{Value, json};

use super::super::route;
use super::cost_transport::{
    KEY, allowance_for, answer_status, balance, bytes, expand_row, listed_key_as, transport,
    windows,
};
use crate::shown::Shown;

#[test]
fn the_expanded_row_shows_the_reported_balance_and_missing_computer() {
    use super::{cost_transport::complete, wait, words};
    let (mut rt, _) = windows();
    rt.update(complete);
    wait(&mut rt, "the balance is visible", |rt| {
        words(rt, "Pay per use  ·  Free this month: $0.59 of $1.25 left")
    });
    assert!(words(&rt, "Cost"));
    assert!(words(
        &rt,
        "Usage from another computer is missing. The amount left may be lower."
    ));
    assert!(crate::panes::sign_ins::allowance_needs_names(&rt.state));
    rt.update(|s, _| {
        let machine = "00000000000000000000000000000002";
        s.data
            .links
            .stand_in_entries(&[("paired", Some(machine))], vec![("paired".into(), None)]);
        let directory = bytes(json!({"result": {
            "generation": 1,
            "thisComputer": "00000000000000000000000000000001",
            "projects": [],
            "workspaces": [{
                "workspaceId": "studio",
                "computers": [{"machine": machine,"name": "Studio"}]
            }]
        }}));
        Shown::quiet(&mut s.data.project_computers).calls =
            Some(std::sync::Arc::new(move |request| {
                assert_eq!(request.op(), alfonso_core::wire::Op::ProjectComputers);
                Ok(directory.clone())
            }));
    });
    const WARNING: &str = "Usage from Studio is missing. The amount left may be lower.";
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        rt.set_viewport(size, 1.);
        rt.frame(0.);
        wait(&mut rt, "the missing computer is named", |rt| {
            words(rt, WARNING)
        });
        let bounds = |value: &str| {
            let el = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(value))
                .unwrap();
            assert!(el.rect[2] > 0. && el.rect[3] > 0.);
            assert!(
                (el.visible[2] - el.rect[2]).abs() < 1. && (el.visible[3] - el.rect[3]).abs() < 1.,
                "{value} is clipped at {size:?}: {:?} vs {:?}",
                el.rect,
                el.visible
            );
            el.rect
        };
        let balance = bounds("Pay per use  ·  Free this month: $0.59 of $1.25 left");
        let note = bounds(WARNING);
        assert!(balance[1] + balance[3] <= note[1]);
        assert_eq!(balance[0], note[0]);
    }
    assert!(transport(&mut rt.state).requests.is_empty());
}

fn assert_reply(
    id: &str,
    amount: &str,
    unit: &str,
    edit: impl FnOnce(&mut Value),
    expected: BalanceState,
) {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        expand_row(s, tx, listed_key_as(id, amount, unit));
        assert_eq!(balance(s), &BalanceState::Pending);
        answer_status(s, tx);
        assert_eq!(balance(s), &BalanceState::Pending);
        let request = transport(s).take_request("allowance.left", json!({"credentials": [id]}));
        let mut reply = allowance_for(id);
        edit(&mut reply);
        assert!(request.answer(Ok(bytes(reply))));
        route::poll(s, tx);
        assert_eq!(balance(s), &expected);
    });
}

#[test]
fn recorded_active_balances_keep_exact_amounts_and_missing_computers() {
    for (id, amount, unit, used, left) in [
        (KEY, "1.25", "usd", "0.650000001", "0.599999999"),
        ("apikey:tavily:search", "3", "request", "1", "2"),
    ] {
        assert_reply(
            id,
            amount,
            unit,
            |_| {},
            BalanceState::Active {
                used: used.into(),
                left: left.into(),
                computers_missing: vec!["00000000000000000000000000000002".into()],
            },
        );
    }

    assert_reply(
        KEY,
        "1.25",
        "usd",
        |reply| {
            reply["result"]["keys"][0]["computers_missing"] = json!([]);
        },
        BalanceState::Active {
            used: "0.650000001".into(),
            left: "0.599999999".into(),
            computers_missing: Vec::new(),
        },
    );
}

#[test]
fn recorded_unit_not_billed_and_status_none_reach_the_shared_balance() {
    assert_reply(
        "apikey:openai:wrong-unit",
        "7",
        "result",
        |_| {},
        BalanceState::UnitNotBilled,
    );
    assert_reply(
        "unknown-key",
        "1",
        "request",
        |_| {},
        BalanceState::Unavailable,
    );
}

#[test]
fn mismatched_month_and_zone_are_unavailable_on_the_shared_state() {
    for field in ["month", "time_zone"] {
        assert_reply(
            KEY,
            "1.25",
            "usd",
            |reply| {
                reply["result"][field] = if field == "month" {
                    json!("2025-12")
                } else {
                    json!("Etc/UTC")
                };
            },
            BalanceState::Unavailable,
        );
    }
}

#[test]
fn a_reply_projected_to_a_different_credential_is_unavailable() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        expand_row(s, tx, listed_key_as(KEY, "1.25", "usd"));
        answer_status(s, tx);
        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(request.answer(Ok(bytes(allowance_for("apikey:tavily:search")))));
        assert!(route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Unavailable);
        assert!(transport(s).requests.is_empty());
    });
}

#[test]
fn a_stale_allowance_does_not_redraw_or_replace_the_current_pending_read() {
    const OTHER: &str = "apikey:tavily:search";
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        super::cost_transport::list(
            s,
            vec![
                listed_key_as(KEY, "1.25", "usd"),
                listed_key_as(OTHER, "3", "request"),
            ],
        );
        route::poll(s, tx);
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        route::poll(s, tx);
        answer_status(s, tx);
        let old = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(s.panes.sign_ins.vault.open_row(OTHER));
        route::poll(s, tx);
        let current = transport(s).take_request("allowance.left", json!({"credentials": [OTHER]}));

        let version = Shown::version(&s.panes.sign_ins);
        assert!(old.answer(Ok(bytes(allowance_for(KEY)))));
        assert!(!route::poll(s, tx));
        assert_eq!(Shown::version(&s.panes.sign_ins), version);
        assert_eq!(balance(s), &BalanceState::Pending);
        assert!(transport(s).requests.is_empty());

        assert!(current.answer(Ok(bytes(allowance_for(OTHER)))));
        assert!(route::poll(s, tx));
        assert_ne!(Shown::version(&s.panes.sign_ins), version);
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
