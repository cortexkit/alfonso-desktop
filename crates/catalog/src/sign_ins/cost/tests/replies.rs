use super::*;
use crate::wire::allowance::{Balance, left_request};
use subc_protocol::RouteTarget;

const TAVILY: &str = "apikey:tavily:search";
const UNKNOWN: &str = "unknown-key";
const WRONG_UNIT: &str = "apikey:openai:wrong-unit";
const CASH: &str = "apikey:openai:cash";
const IDS: &[&str] = &[TAVILY, UNKNOWN, WRONG_UNIT, CASH];

#[test]
fn a_balance_never_follows_a_new_expansion_before_the_next_poll() {
    let rows = [A, B].map(|id| Connector {
        cost: cost("1000", Unit::Request, Source::Override),
        ..key(id)
    });
    let mut coordinator = Coordinator::new(FIRST);
    let read = ticket(
        accept(&mut coordinator, snapshot(&rows, 1), demand(Some(A), 0)),
        A,
    );
    assert_eq!(
        coordinator.complete_read(&read, 0, good_reply(&read), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    let show = |row| {
        coordinator
            .cost_row(row, None, |_| Some("Studio".into()))
            .unwrap()
    };
    assert_eq!(
        show(&rows[0]).detail,
        "Free this month: 999 requests of 1,000 requests left"
    );
    let mut replacement = rows[0].clone();
    replacement.incarnation = "c".repeat(64);
    for row in [&rows[1], &replacement] {
        let next = show(row);
        assert_eq!(next.detail, "Free each month: 1,000 requests");
        assert_eq!(next.warning, None);
    }
}

#[test]
fn replay_full_recorded_exchange_then_project_each_row_into_its_ticket_reply() {
    let exchange: Value =
        serde_json::from_slice(fixture_bytes!("allowance-left-v1/exchanges.json")).unwrap();
    let (target, identity, request_body) = left_request(IDS).unwrap();
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "astrocyte".into()
        }
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&request_body).unwrap(),
        exchange["request"]
    );
    let envelope = &exchange["reply"];
    let full = parse(envelope, IDS).unwrap();
    assert_eq!(
        (full.month.as_str(), full.time_zone.as_str()),
        (MONTH, ZONE)
    );
    assert_eq!(full.keys.len(), 4);
    assert_eq!(full.keys[WRONG_UNIT].computers_missing, [COMPUTER]);
    assert!(matches!(
        full.keys[WRONG_UNIT].balance,
        Balance::UnitNotBilled { .. }
    ));

    let cases = [
        (
            TAVILY,
            "3",
            Unit::Request,
            BalanceState::Active {
                used: "1".into(),
                left: "2".into(),
                computers_missing: vec![COMPUTER.into()],
            },
        ),
        (UNKNOWN, "1", Unit::Request, BalanceState::Unavailable),
        (WRONG_UNIT, "7", Unit::Result, BalanceState::UnitNotBilled),
        (
            CASH,
            "1.25",
            Unit::Usd,
            BalanceState::Active {
                used: "0.650000001".into(),
                left: "0.599999999".into(),
                computers_missing: vec![COMPUTER.into()],
            },
        ),
    ];
    for (index, (id, amount, unit, expected)) in cases.into_iter().enumerate() {
        let rows = [Connector {
            cost: cost(amount, unit, Source::Override),
            ..key(id)
        }];
        let mut coordinator = Coordinator::new(FIRST);
        let read = ticket(
            accept(&mut coordinator, snapshot(&rows, 1), demand(Some(id), 0)),
            id,
        );
        let (ticket_target, ticket_identity, ticket_body) = read.request();
        assert_eq!(
            (ticket_target, ticket_identity),
            (target.clone(), identity.clone())
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&ticket_body).unwrap(),
            json!({
                "method": "allowance.left", "params": {"credentials": [id]}
            })
        );
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        let configured = Allowance::new(amount, unit).unwrap();
        assert_eq!(coordinator.configured_allowance(), Some(&configured));

        let mut projected = envelope.clone();
        projected["result"]["keys"] = json!([envelope["result"]["keys"][index]]);
        let reply = parse(&projected, &[read.credential_key()]).unwrap();
        assert_eq!(
            (reply.month.as_str(), reply.time_zone.as_str()),
            (MONTH, ZONE)
        );
        assert_eq!(reply.keys[id], full.keys[id]);
        assert_eq!(
            coordinator.complete_read(&read, 0, Ok(reply), MONTH, ZONE),
            BalanceWork::Deadline(30_000)
        );
        assert_eq!(coordinator.balance(), &expected);
        assert_eq!(coordinator.configured_allowance(), Some(&configured));
    }

    let rows = [Connector {
        cost: cost("3", Unit::Request, Source::Override),
        ..key(TAVILY)
    }];
    let mut coordinator = Coordinator::new(FIRST);
    let read = ticket(
        accept(
            &mut coordinator,
            snapshot(&rows, 1),
            demand(Some(TAVILY), 0),
        ),
        TAVILY,
    );
    let extra_rows = parse(envelope, &[read.credential_key()]);
    assert_eq!(extra_rows, Err(Failure::Unreadable));
    assert_eq!(
        coordinator.complete_read(&read, 1, extra_rows, MONTH, ZONE),
        BalanceWork::Deadline(30_001)
    );
    assert_eq!(coordinator.balance(), &BalanceState::Unavailable);
}

#[test]
fn active_and_unit_not_billed_require_exact_echoes_including_trailing_zeroes() {
    let rows = [Connector {
        cost: cost("5.00", Unit::Usd, Source::Override),
        ..key(A)
    }];
    for (amount, unit, matches) in [
        ("5.00", "usd", true),
        ("5", "usd", false),
        ("5.0", "usd", false),
        ("5.01", "usd", false),
    ] {
        for billed in [true, false] {
            let allowance = json!({"amount": amount, "unit": unit});
            let row = if billed {
                active_row(A, allowance)
            } else {
                json!({"credential": A, "status": "unit_not_billed", "allowance": allowance, "computers_missing": [COMPUTER]})
            };
            let expected = match (matches, billed) {
                (true, true) => active(),
                (true, false) => BalanceState::UnitNotBilled,
                (false, _) => BalanceState::Unavailable,
            };
            assert_single_row(&rows, row, expected);
        }
    }

    let rows = [key(A)];
    let wrong_unit = json!({"amount": "1000", "unit": "result"});
    assert_single_row(
        &rows,
        active_row(A, wrong_unit.clone()),
        BalanceState::Unavailable,
    );
    assert_single_row(
        &rows,
        json!({
            "credential": A, "status": "unit_not_billed", "allowance": wrong_unit, "computers_missing": [COMPUTER]
        }),
        BalanceState::Unavailable,
    );
}

fn assert_single_row(rows: &[Connector], row: Value, expected: BalanceState) {
    let mut coordinator = Coordinator::new(FIRST);
    let read = ticket(
        accept(&mut coordinator, snapshot(rows, 1), demand(Some(A), 0)),
        A,
    );
    let reply = parse(&report(&[row]), &[read.credential_key()]).unwrap();
    assert_eq!(
        coordinator.complete_read(&read, 0, Ok(reply), MONTH, ZONE),
        BalanceWork::Deadline(30_000)
    );
    assert_eq!(coordinator.balance(), &expected);
}

#[test]
fn malformed_wire_data_and_misaddressed_decoded_replies_are_unavailable() {
    let rows = [key(A)];
    let a = active_row(A, json!({"amount": "1000", "unit": "request"}));
    let b = active_row(B, json!({"amount": "1000", "unit": "request"}));
    let mut malformed = a.clone();
    malformed["used"] = json!(1);
    let malformed = parse(&report(&[malformed]), &[A]);
    assert_eq!(malformed, Err(Failure::Unreadable));
    // Simulate a caller mixing up already decoded replies, not the decoder
    // accepting a reply for the wrong credential list.
    let wrong_key = parse(&report(std::slice::from_ref(&b)), &[B]).unwrap();
    let extra_key = parse(&report(&[a, b]), &[A, B]).unwrap();
    for reply in [malformed, Ok(wrong_key), Ok(extra_key)] {
        let mut coordinator = Coordinator::new(FIRST);
        let read = ticket(
            accept(&mut coordinator, snapshot(&rows, 1), demand(Some(A), 0)),
            A,
        );
        assert_eq!(
            coordinator.complete_read(&read, 0, reply, MONTH, ZONE),
            BalanceWork::Deadline(30_000)
        );
        assert_eq!(coordinator.balance(), &BalanceState::Unavailable);
    }
}
