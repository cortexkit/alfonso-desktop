mod admission;
mod barrier;
mod reconcile;
mod shared;

use super::*;
use crate::wire::catalog::charge_units::decode_reply;
use crate::wire::connectors::cost::{Refusal, edit_request};
use crate::wire::{Op, Request, request};

const WINDOW: Owner = Owner(1);
const OTHER: Owner = Owner(2);
const CLEARED: &[u8] = br#"{"result":{"charge_basis":null}}"#;
const DECLINED: &[u8] = br#"{"error":{"code":"approval_declined"}}"#;
const UNAVAILABLE: &[u8] = br#"{"error":{"code":"approval_unavailable"}}"#;

fn clear_opening(
    coordinator: &mut Coordinator,
    owner: Owner,
    snapshot: Snapshot<'_>,
    key: &str,
) -> OpeningCreated {
    let opening = coordinator.open(owner, snapshot, key).unwrap();
    coordinator
        .set_choice(owner, &opening.token, Choice::Default)
        .unwrap();
    opening
}

fn prepare(
    coordinator: &mut Coordinator,
    owner: Owner,
    opening: &OpeningToken,
    snapshot: Snapshot<'_>,
) -> Prepared {
    let review = coordinator.review(owner, opening).unwrap();
    coordinator.prepare(owner, &review, snapshot).unwrap()
}

fn setup(snapshot: Snapshot<'_>) -> Coordinator {
    let mut coordinator = Coordinator::new(snapshot.generation);
    assert_eq!(
        accept(&mut coordinator, snapshot, demand(None, 0)),
        BalanceWork::None
    );
    coordinator
}

fn assert_clear(ticket: &DispatchTicket, row: &Connector, rows: &[Connector]) {
    assert_eq!(ticket.credential_key(), row.id);
    assert_eq!(
        ticket.request(),
        &edit_request(row, rows, None, None).unwrap()
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&ticket.request().2).unwrap()["params"],
        json!({
            "op": "admin.set_charge_basis", "v": 3,
            "credential_id": row.id, "incarnation": row.incarnation, "charge_basis": null
        })
    );
}

#[derive(Default)]
struct Transport {
    sent: Vec<Request>,
}

impl Transport {
    fn after_gate(
        &mut self,
        coordinator: &mut Coordinator,
        owner: Owner,
        prepared: Prepared,
    ) -> Result<DispatchTicket, EditRefusal> {
        let ticket = coordinator.admit(owner, prepared)?;
        self.sent.push(ticket.request().clone());
        Ok(ticket)
    }

    fn press(
        &mut self,
        coordinator: &mut Coordinator,
        owner: Owner,
        prepared: &mut Option<Prepared>,
        gate_succeeds: bool,
    ) -> Option<Result<DispatchTicket, EditRefusal>> {
        gate_succeeds.then(|| self.after_gate(coordinator, owner, prepared.take().unwrap()))
    }
}
