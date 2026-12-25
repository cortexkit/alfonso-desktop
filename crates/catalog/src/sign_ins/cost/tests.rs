mod demand;
mod dispatch;
mod inventory;
mod replies;

use super::*;
use crate::wire::allowance::left_reply;
use crate::wire::connectors::cost::{Basis, Metadata, Source, Unit};
use crate::wire::connectors::decode_list;
use serde_json::{Value, json};

pub(super) const A: &str = "key-a";
pub(super) const B: &str = "key-b";
pub(super) const FIRST: ConnectionGeneration = ConnectionGeneration(1);
pub(super) const NEXT: ConnectionGeneration = ConnectionGeneration(2);
const MONTH: &str = "2026-01";
const ZONE: &str = "UTC";
const COMPUTER: &str = "00000000000000000000000000000002";

pub(super) fn recorded_key() -> Connector {
    let admin: Value =
        serde_json::from_slice(fixture_bytes!("charge-allowance-v1/admin.json")).unwrap();
    decode_list(&body(
        &json!({"result": {"rows": [&admin["connectors_list_row"]]}}),
    ))
    .unwrap()
    .remove(0)
}

pub(super) fn key(id: &str) -> Connector {
    Connector {
        id: id.into(),
        ..recorded_key()
    }
}

pub(super) fn cost(amount: &str, unit: Unit, source: Source) -> Metadata {
    Metadata::Known {
        basis: Basis::MeteredApi,
        source,
        allowance: Some(Allowance::new(amount, unit).unwrap()),
    }
}

pub(super) fn snapshot(rows: &[Connector], sequence: u64) -> Snapshot<'_> {
    Snapshot {
        rows,
        sequence: InventorySequence(sequence),
        generation: FIRST,
    }
}

pub(super) fn demand(expanded_key: Option<&str>, now: u64) -> Demand<'_> {
    Demand {
        expanded_key,
        now,
        calendar_revision: CalendarRevision(0),
    }
}

pub(super) fn deliver(
    coordinator: &mut Coordinator,
    snapshot: Snapshot<'_>,
    demand: Demand<'_>,
) -> InventoryAcceptance {
    coordinator.accept_inventory(
        InventoryDelivery {
            rows: snapshot.rows,
            sequence: snapshot.sequence,
            generation: snapshot.generation,
        },
        demand,
    )
}

pub(super) fn accept(
    coordinator: &mut Coordinator,
    snapshot: Snapshot<'_>,
    demand: Demand<'_>,
) -> BalanceWork {
    let InventoryAcceptance::Accepted(work) = deliver(coordinator, snapshot, demand) else {
        panic!("inventory was not accepted");
    };
    work
}

pub(super) fn ticket(work: BalanceWork, key: &str) -> ReadTicket {
    let BalanceWork::Read(ticket) = work else {
        panic!("expected a balance read, got {work:?}");
    };
    assert_eq!(ticket.credential_key(), key);
    ticket
}

fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn report(rows: &[Value]) -> Value {
    json!({"result": {"month": MONTH, "time_zone": ZONE, "keys": rows}})
}

fn active_row(credential: &str, allowance: Value) -> Value {
    json!({
        "credential": credential, "status": "active", "allowance": allowance,
        "used": "1", "left": "999", "computers_missing": [COMPUTER]
    })
}

pub(super) fn good_reply(ticket: &ReadTicket) -> Result<Left, Failure> {
    let id = ticket.credential_key();
    parse(
        &report(&[active_row(id, json!({"amount": "1000", "unit": "request"}))]),
        &[id],
    )
}

fn parse(reply: &Value, ids: &[&str]) -> Result<Left, Failure> {
    left_reply(&body(reply), ids)
}

fn active() -> BalanceState {
    BalanceState::Active {
        used: "1".into(),
        left: "999".into(),
        computers_missing: vec![COMPUTER.into()],
    }
}
