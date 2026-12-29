//! Coordinates cost settings and allowance reads for the shared sign-ins inventory.
//! The caller owns the rows, clock and transport; the coordinator only issues tickets.

mod balances;
mod dispatch;
mod editor;
mod identity;
mod period;
pub mod words;

use crate::wire::allowance::{Failure, Left};
use crate::wire::connectors::{Connector, cost::Allowance};

use balances::Balances;
pub use balances::{BalanceState, BalanceWork, ReadTicket};
use dispatch::Dispatches;
pub use dispatch::{DispatchEffects, DispatchOutcome, DispatchTicket, EditDelivery};
use editor::Editor;
pub use editor::{
    AllowanceInput, Choice, EditRefusal, EditorView, LookupTicket, OpeningCreated, OpeningToken,
    Owner, Prepared, Proposal, ProposalRefusal, Reread, ReviewToken, SAVE_COST, face,
};
pub use period::Period;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionGeneration(pub u64);

/// A globally increasing sequence assigned when a connector list read is issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InventorySequence(pub u64);

/// Changes when the allowance reporting period or time zone changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarRevision(pub u64);

/// A connector list reply, stamped with its sequence and generation at issue.
#[derive(Clone, Copy)]
pub struct InventoryDelivery<'a> {
    pub rows: &'a [Connector],
    pub sequence: InventorySequence,
    pub generation: ConnectionGeneration,
}

/// The caller's latest accepted connector list. Borrowing it does not apply a delivery.
#[derive(Clone, Copy)]
pub struct Snapshot<'a> {
    pub rows: &'a [Connector],
    pub sequence: InventorySequence,
    pub generation: ConnectionGeneration,
}

/// One expanded credential shared across all windows, or none when not visible.
#[derive(Clone, Copy)]
pub struct Demand<'a> {
    pub expanded_key: Option<&'a str>,
    pub calendar_revision: CalendarRevision,
    /// Monotonic milliseconds supplied by the caller.
    pub now: u64,
}

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum InventoryAcceptance {
    Ignored,
    Accepted(BalanceWork),
}

pub struct Coordinator {
    generation: ConnectionGeneration,
    high_water: Option<InventorySequence>,
    inventory_current: bool,
    balances: Balances,
    editor: Editor,
    dispatches: Dispatches,
}

impl Coordinator {
    pub fn new(generation: ConnectionGeneration) -> Self {
        Self {
            generation,
            high_water: None,
            inventory_current: false,
            balances: Balances::default(),
            editor: Editor::default(),
            dispatches: Dispatches::default(),
        }
    }

    pub fn accept_inventory(
        &mut self,
        delivery: InventoryDelivery<'_>,
        demand: Demand<'_>,
    ) -> InventoryAcceptance {
        if delivery.generation != self.generation
            || self
                .high_water
                .is_some_and(|mark| delivery.sequence <= mark)
        {
            return InventoryAcceptance::Ignored;
        }

        self.high_water = Some(delivery.sequence);
        self.inventory_current = true;
        self.dispatches.accept_inventory(delivery.sequence);
        self.editor.accept_inventory(delivery, &self.dispatches);
        InventoryAcceptance::Accepted(self.balances.accept_inventory(delivery.rows, demand))
    }

    /// Retires balances without allowing an old list to become current again,
    /// and every opening that waited for a list to say what its key is now.
    pub fn withdraw_inventory(&mut self) {
        self.inventory_current = false;
        self.editor.end_waiting();
        self.balances.retire();
    }

    fn snapshot_is_current(&self, snapshot: Snapshot<'_>) -> bool {
        self.inventory_current
            && snapshot.generation == self.generation
            && Some(snapshot.sequence) == self.high_water
    }

    pub fn balance(&self) -> &BalanceState {
        self.balances.state()
    }

    /// Whether this coordinator is still waiting for this ticket's reply.
    pub fn read_is_live(&self, ticket: &ReadTicket) -> bool {
        self.balances.read_is_live(ticket)
    }

    pub fn configured_allowance(&self) -> Option<&Allowance> {
        self.balances.configured_allowance()
    }

    /// Raise `external_invalidation` only for changes not observed by the coordinator.
    pub fn poll(
        &mut self,
        snapshot: Snapshot<'_>,
        demand: Demand<'_>,
        external_invalidation: bool,
    ) -> BalanceWork {
        if !self.snapshot_is_current(snapshot) {
            return BalanceWork::None;
        }
        self.balances
            .poll(snapshot.rows, demand, external_invalidation)
    }

    /// The reply must be decoded with the ticket's credential. Month and zone
    /// come from the report's period boundary, not the display device's clock.
    pub fn complete_read(
        &mut self,
        ticket: &ReadTicket,
        now: u64,
        reply: Result<Left, Failure>,
        month: &str,
        time_zone: &str,
    ) -> BalanceWork {
        self.balances.complete(ticket, now, reply, month, time_zone)
    }

    pub fn abandon_read(&mut self, ticket: &ReadTicket, now: u64) -> BalanceWork {
        self.balances.abandon(ticket, now)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod inventory_seam_tests {
    use super::tests::{
        A, FIRST, NEXT, accept, deliver, demand, good_reply, key, snapshot, ticket,
    };
    use super::*;
    use crate::sign_ins::state::{Effect, InventoryWatch, Read, ReadKind, State};
    use serde_json::{Value, json};

    #[test]
    fn read_liveness_requires_matching_serial_and_issuer() {
        let rows = [key(A)];
        let inventory = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        let active = demand(Some(A), 0);
        let first = ticket(accept(&mut coordinator, inventory, active), A);
        let mut other = Coordinator::new(FIRST);
        let foreign = ticket(accept(&mut other, inventory, active), A);
        assert!(
            coordinator.read_is_live(&first),
            "the issued ticket is live"
        );
        assert!(
            !coordinator.read_is_live(&foreign),
            "the other issuer's ticket is not live"
        );
        assert_eq!(
            coordinator.poll(inventory, demand(None, 1), false),
            BalanceWork::None
        );
        assert!(
            !coordinator.read_is_live(&first),
            "there is no live ticket after demand ends"
        );

        let replacement = ticket(coordinator.poll(inventory, active, false), A);
        assert!(
            !coordinator.read_is_live(&first),
            "an older serial is not live"
        );
        assert_eq!(coordinator.poll(inventory, active, true), BalanceWork::None);
        assert!(
            coordinator.read_is_live(&replacement),
            "an invalidated read still awaits a reply"
        );
    }

    fn list_and_watch(effects: Vec<Effect>) -> (Read, InventoryWatch) {
        let (mut list, mut watch) = (None, None);
        for effect in effects {
            match effect {
                Effect::Read(read) if read.kind == ReadKind::List => list = Some(read),
                Effect::WatchInventory(handle) => watch = Some(handle),
                _ => {}
            }
        }
        (list.expect("list read"), watch.expect("inventory watch"))
    }

    fn apply_good_list<'a>(
        vault: &'a mut State,
        read: &Read,
        body: &[u8],
        sequence: u64,
        connection: ConnectionGeneration,
    ) -> Snapshot<'a> {
        assert_eq!(
            vault.read_reply_with_list_acceptance(read, Ok(body)).1,
            Some(sequence)
        );
        let (applied, generation, rows) = vault.latest_good_list().expect("accepted good list");
        assert_eq!(applied, sequence);
        assert_eq!(generation, read.generation);
        Snapshot {
            rows,
            sequence: InventorySequence(applied),
            generation: connection,
        }
    }

    fn notice(vault: &mut State, watch: InventoryWatch, seq: u64) -> Read {
        let body = json!({"result":{"kind":"changed", "epoch":"e", "seq":seq, "version":"v"}});
        let Some(Effect::Read(read)) = vault.inventory_notice(watch, body.to_string().as_bytes())
        else {
            panic!("expected a list read after an inventory notice");
        };
        read
    }

    #[test]
    fn reconnect_requires_fresh_inventory_and_failure_withdraws_it_without_lowering_high_water() {
        let admin: Value =
            serde_json::from_slice(fixture_bytes!("charge-allowance-v1/admin.json")).unwrap();
        let row = &admin["connectors_list_row"];
        let id = row["id"].as_str().unwrap();
        let body = json!({"result":{"rows":[row]}}).to_string();
        let mut vault = State::default();
        vault.open();
        let mut coordinator = Coordinator::new(FIRST);

        let (first, watch) = list_and_watch(vault.reconnect());
        let inventory = apply_good_list(&mut vault, &first, body.as_bytes(), 1, FIRST);
        let old = ticket(accept(&mut coordinator, inventory, demand(Some(id), 0)), id);
        let delayed = notice(&mut vault, watch, 1);
        let floor = InventorySequence(vault.highest_list_sequence());
        assert_eq!(floor, InventorySequence(2));
        assert!(coordinator.change_connection(NEXT, floor).is_empty());
        let (fresh, watch) = list_and_watch(vault.reconnect());
        assert_eq!(vault.rows().unwrap()[0].id, id);
        assert!(
            vault.latest_good_list().is_none(),
            "retained rows are not current inventory"
        );
        assert!(!coordinator.read_is_live(&old));
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&delayed, Ok(body.as_bytes()))
                .1,
            None
        );

        let failure = notice(&mut vault, watch, 1);
        assert_eq!(vault.highest_list_sequence(), 4);
        let inventory = apply_good_list(&mut vault, &fresh, body.as_bytes(), 3, NEXT);
        let fresh_ticket = ticket(accept(&mut coordinator, inventory, demand(Some(id), 1)), id);
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&fresh, Ok(body.as_bytes()))
                .1,
            None
        );
        assert!(coordinator.read_is_live(&fresh_ticket));

        assert_eq!(
            coordinator.complete_read(
                &fresh_ticket,
                1,
                good_reply(&fresh_ticket),
                "2026-01",
                "UTC"
            ),
            BalanceWork::Deadline(30_001)
        );
        let sequence = InventorySequence(3);
        let inventory = Snapshot {
            rows: vault.rows().unwrap(),
            sequence,
            generation: NEXT,
        };
        let due = demand(Some(id), 30_001);
        let refresh = ticket(coordinator.poll(inventory, due, false), id);
        assert!(matches!(coordinator.balance(), BalanceState::Active { .. }));

        let failed = br#"{"result":{"rows":[false]}}"#;
        assert_eq!(
            vault
                .read_reply_with_list_acceptance(&failure, Ok(failed))
                .1,
            Some(4)
        );
        assert!(vault.latest_good_list().is_none());
        coordinator.withdraw_inventory();
        assert_eq!(coordinator.balance(), &BalanceState::Pending);
        assert!(!coordinator.read_is_live(&refresh));

        let retained = Snapshot {
            rows: vault.rows().unwrap(),
            sequence,
            generation: NEXT,
        };
        assert_eq!(
            coordinator.poll(retained, due, false),
            BalanceWork::None,
            "withdrawn rows cannot authorize a read"
        );
        assert_eq!(
            deliver(&mut coordinator, retained, due),
            InventoryAcceptance::Ignored,
            "withdrawing inventory keeps the accepted sequence mark"
        );
    }
}
