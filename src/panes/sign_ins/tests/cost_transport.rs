use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use alfonso_core::sign_ins::cost::BalanceState;
use alfonso_core::sign_ins::state::{Effect, InventoryWatch, Read, ReadKind};
use alfonso_core::wire::{self, Op, Request};
use alfonso_core::{gate::Gate, model::Source};
use rune::{Runtime, Tx};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::{ErrorBody, RouteTarget};
use tokio::sync::{mpsc, oneshot};

use super::super::{
    TITLE,
    route::{self, Arrival, Body},
};
use crate::{instance::Run, screen_tests::window_draws::two_windows, shown::Shown, state::App};

type Inbox = mpsc::UnboundedSender<Arrival>;

pub(in super::super) struct Transport {
    pub(in super::super) epoch: Option<u64>,
    pub(in super::super) run: Run,
    pub(super) requests: Vec<RecordedRequest>,
    /// The cost dialog's saves, kept apart from the reads.
    pub(super) saves: Vec<RecordedRequest>,
    effects: Vec<Effect>,
    pub(super) wakes: Vec<RecordedWake>,
    inbox: Option<Inbox>,
}

pub(super) struct RecordedRequest {
    request: Request,
    reply: Box<dyn FnOnce(Body) -> Arrival + Send>,
    inbox: Inbox,
}

impl RecordedRequest {
    pub(super) fn request(&self) -> &Request {
        &self.request
    }

    pub(super) fn expect(&self, method: &str, params: Value) {
        let op = match method {
            "spend.limits.status" => Op::SpendLimitsStatus,
            "allowance.left" => Op::AllowanceLeft,
            other => panic!("unexpected cost operation: {other}"),
        };
        let (target, identity, bytes) = wire::request(op, &params);
        assert!(
            matches!(&target, RouteTarget::ManagementSurface { module_id } if module_id == "astrocyte")
        );
        assert_eq!(self.request.0, target);
        assert_eq!(self.request.1, identity);
        let body: Value = serde_json::from_slice(&self.request.2).unwrap();
        assert_eq!(body, json!({"method": method, "params": params}));
        assert_eq!(self.request.2, bytes);
    }

    pub(super) fn answer(self, body: Body) -> bool {
        let inbox = self.inbox.clone();
        self.answer_through(body, &inbox)
    }

    fn answer_through(self, body: Body, inbox: &Inbox) -> bool {
        inbox.send((self.reply)(body)).is_ok()
    }
}

pub(super) struct RecordedWake {
    pub(super) deadline: Instant,
    cancelled: oneshot::Receiver<()>,
    fired: bool,
}

impl RecordedWake {
    pub(super) fn fire(&mut self) -> bool {
        if self.fired
            || !matches!(
                self.cancelled.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            )
        {
            return false;
        }
        self.fired = true;
        true
    }
}

impl Transport {
    pub(in super::super) fn record_effect(&mut self, effect: Effect, inbox: Inbox) {
        assert!(
            !matches!(effect, Effect::Write { .. } | Effect::WatchSession(_)),
            "cost tests must never start sign-in or send a write"
        );
        self.effects.push(effect);
        self.inbox = Some(inbox);
    }

    pub(in super::super) fn record_request(
        &mut self,
        request: Request,
        reply: impl FnOnce(Body) -> Arrival + Send + 'static,
        inbox: Inbox,
    ) {
        self.requests.push(RecordedRequest {
            request,
            reply: Box::new(reply),
            inbox,
        });
    }

    pub(in super::super) fn record_save(
        &mut self,
        request: Request,
        reply: impl FnOnce(Body) -> Arrival + Send + 'static,
        inbox: Inbox,
    ) {
        self.saves.push(RecordedRequest {
            request,
            reply: Box::new(reply),
            inbox,
        });
    }

    pub(in super::super) fn record_wake(
        &mut self,
        deadline: Instant,
        cancelled: oneshot::Receiver<()>,
    ) {
        self.wakes.push(RecordedWake {
            deadline,
            cancelled,
            fired: false,
        });
    }

    pub(super) fn take_request(&mut self, method: &str, params: Value) -> RecordedRequest {
        assert_eq!(
            self.requests.len(),
            1,
            "expected just one cost request: {method}"
        );
        let request = self.requests.pop().unwrap();
        request.expect(method, params);
        request
    }

    pub(super) fn take_list(&mut self) -> Read {
        self.take_read(ReadKind::List)
    }

    /// Takes the recorded read that is exactly `request`, among any others.
    pub(super) fn take_exact(&mut self, request: &Request) -> RecordedRequest {
        let at = self
            .requests
            .iter()
            .position(|recorded| recorded.request == *request)
            .expect("the request was recorded");
        self.requests.remove(at)
    }

    /// Whether any recorded read is exactly `request`.
    pub(super) fn has_exact(&self, request: &Request) -> bool {
        self.requests
            .iter()
            .any(|recorded| recorded.request == *request)
    }

    /// Whether the vault was asked for its list since the last take.
    pub(super) fn has_list(&self) -> bool {
        self.effects
            .iter()
            .any(|effect| matches!(effect, Effect::Read(read) if read.kind == ReadKind::List))
    }

    pub(super) fn take_read(&mut self, kind: ReadKind) -> Read {
        let index = self
            .effects
            .iter()
            .position(|effect| matches!(effect, Effect::Read(read) if read.kind == kind))
            .unwrap_or_else(|| panic!("the vault issued {kind:?}"));
        let Effect::Read(read) = self.effects.remove(index) else {
            unreachable!()
        };
        read
    }

    pub(super) fn effect_count(&self) -> usize {
        self.effects.len()
    }

    /// Delivers a request through the current inbox even when its recorded
    /// epoch is old, exercising the arrival's own epoch check.
    pub(super) fn answer_late(&self, request: RecordedRequest, body: Body) -> bool {
        request.answer_through(body, self.inbox.as_ref().unwrap())
    }

    pub(super) fn inventory(&self) -> InventoryWatch {
        self.effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                Effect::WatchInventory(watch) => Some(*watch),
                _ => None,
            })
            .expect("the vault is watching inventory")
    }

    pub(super) fn enqueue(&self, arrival: Arrival) {
        assert!(
            self.inbox.as_ref().unwrap().send(arrival).is_ok(),
            "route inbox is open"
        );
    }
}

pub(super) const KEY: &str = "apikey:openai:cash";
pub(super) const RESET: i64 = 1_769_904_000_000;
pub(super) const WALL: i64 = 1_767_312_000_000;
pub(super) const STATUS: &[u8] =
    include_bytes!("../../../../fixtures/budget-owner-v1.2/status-day-one.reply.json");

pub(super) fn listed_key() -> Value {
    listed_key_as(KEY, "1.25", "usd")
}

pub(super) fn listed_key_as(id: &str, amount: &str, unit: &str) -> Value {
    let mut admin: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/charge-allowance-v1/admin.json"
    ))
    .unwrap();
    let mut row = admin["connectors_list_row"].take();
    row["id"] = json!(id);
    row["charge_allowance"] = json!({"amount": amount, "unit": unit});
    row
}

pub(super) fn allowance() -> Value {
    allowance_for(KEY)
}

pub(super) fn allowance_for(credential: &str) -> Value {
    let mut exchanges: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/allowance-left-v1/exchanges.json"
    ))
    .unwrap();
    let mut reply = exchanges["reply"].take();
    reply["result"]["keys"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["credential"] == credential);
    assert_eq!(
        reply["result"]["keys"].as_array().unwrap().len(),
        1,
        "the recording contains {credential}"
    );
    reply
}

pub(super) fn status(reset: i64, zone: &str) -> Vec<u8> {
    let mut status: Value = serde_json::from_slice(STATUS).unwrap();
    status["result"]["overall"]["month"]["resets_at_ms"] = json!(reset);
    status["result"]["time_zone"] = json!(zone);
    bytes(status)
}

pub(super) fn failed_call() -> CallError {
    CallError::Module(ErrorBody::new("unavailable", "test read failed"))
}

pub(super) fn bytes(body: Value) -> Vec<u8> {
    serde_json::to_vec(&body).unwrap()
}

pub(super) fn transport(s: &mut App) -> &mut Transport {
    Shown::quiet(&mut s.panes.sign_ins)
        .route
        .test_cost
        .as_mut()
        .unwrap()
}

pub(super) fn windows() -> (Runtime<App>, String) {
    let (mut rt, b) = two_windows();
    rt.update(install);
    (rt, b)
}

/// Has every window show the place over the recorded route, as a person's
/// live, settled windows do, and opens the route, which asks for the list.
pub(super) fn install(s: &mut App, tx: &mut Tx) {
    s.model.source = Source::Live;
    s.test_clock = Some(Rc::new(Cell::new(WALL)));
    s.panes.sign_ins.vault = Default::default();
    for id in s.windows.ids() {
        s.show_view_in(id, crate::views::place_key(TITLE));
        *s.windows.get_mut(id).gate = Gate::settled(crate::gate::now(s));
    }
    Shown::quiet(&mut s.panes.sign_ins).route.test_cost = Some(Transport {
        epoch: Some(1),
        run: Run::classify(false, false, false, true, false),
        requests: Vec::new(),
        saves: Vec::new(),
        effects: Vec::new(),
        wakes: Vec::new(),
        inbox: None,
    });
    route::poll(s, tx);
    assert!(route::is_open(s), "the real route open must issue its list");
}

pub(super) fn list(s: &mut App, rows: Vec<Value>) {
    let transport = transport(s);
    let list = transport.take_list();
    transport.enqueue(Arrival::Read(
        list,
        Ok(bytes(json!({"result":{"rows": rows}}))),
    ));
}

pub(super) fn expand_row(s: &mut App, tx: &mut Tx, row: Value) -> String {
    let id = row["id"].as_str().unwrap().to_owned();
    list(s, vec![row]);
    route::poll(s, tx);
    assert!(s.panes.sign_ins.vault.open_row(&id));
    route::poll(s, tx);
    id
}

pub(super) fn open(s: &mut App, tx: &mut Tx) {
    expand_row(s, tx, listed_key());
}

pub(super) fn answer_status(s: &mut App, tx: &mut Tx) {
    let request = transport(s).take_request("spend.limits.status", json!({}));
    assert!(request.answer(Ok(STATUS.to_vec())));
    route::poll(s, tx);
}

pub(super) fn answer_allowance(s: &mut App, tx: &mut Tx, reply: Value) {
    let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    assert!(request.answer(Ok(bytes(reply))));
    route::poll(s, tx);
}

pub(super) fn complete(s: &mut App, tx: &mut Tx) {
    open(s, tx);
    answer_status(s, tx);
    answer_allowance(s, tx, allowance());
}

pub(super) fn balance(s: &App) -> &BalanceState {
    Shown::peek(&s.panes.sign_ins).cost.balance()
}

pub(super) fn tick(s: &mut App, seconds: f64, wall_ms: i64) {
    s.gate_clock += seconds;
    let wall = s.test_clock.as_ref().unwrap();
    wall.set(wall.get() + wall_ms);
}

pub(super) fn issue_list(s: &mut App, tx: &mut Tx, notice: u64) {
    let transport = transport(s);
    transport.enqueue(Arrival::Inventory(
        transport.inventory(),
        bytes(json!({
            "result":{"kind":"changed", "epoch":"test", "seq":notice, "version":"1"}
        })),
    ));
    route::poll(s, tx);
}
