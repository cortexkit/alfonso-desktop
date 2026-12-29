//! A stand-in for the runtime and one window: the reservations, one
//! opening, the gate, the overview's read stamps and every call counted by
//! kind. Replies are synthetic or recorded; nothing is sent anywhere.

use std::time::Instant;

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;
use zeroize::Zeroizing;

use super::super::Approval;
use super::super::dialog::{Dialog, InventoryRead, Method};
use super::super::import::header_value_ok;
use super::super::picks::{self, Candidate, Fact, Standing};
use super::super::reserve::{AttemptId, Reservations, Step, Why};
use crate::gate::{Gate, Press};
use crate::panes::connections::tools::shared::{Shared, Stamp};
use crate::wire::Op;
use crate::wire::connections::{Connection, Health, Origin, Overview};
use crate::wire::connectors::Connector;
use crate::wire::login::create::KeyText;

pub const DOCS: &str = "https://Docs.Example.test:443/MCP?team=dev";
pub const DOCS_KEY: &str = "apikey:mcp-remote:docs.example.test-7c95f1ba";
pub const INCARNATION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub const OTHER_INCARNATION: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// A key no output but the create's request may ever hold.
pub const SENTINEL: &str = "sentinel-key-0b7e";

/// Every call made, by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Calls {
    pub creates: usize,
    pub adds: usize,
    pub overviews: usize,
    pub lists: usize,
    pub stale: usize,
}

impl Calls {
    pub fn writes(&self) -> usize {
        self.creates + self.adds
    }
}

/// A change made to the world between two steps of a test.
pub type Change = Box<dyn Fn(&mut World)>;

pub struct World {
    pub reservations: Reservations,
    pub dialog: Dialog,
    pub gate: Gate,
    pub now: Instant,
    pub clock: Shared,
    pub calls: Calls,
    pub candidates: Vec<Candidate>,
    pub link: Option<u64>,
    /// The vault's list the app holds.
    pub held_rows: Option<Vec<Connector>>,
    /// The protected key field.
    pub field: Zeroizing<String>,
    /// Each write's body as sent, in order.
    pub sent: Vec<Vec<u8>>,
    /// Each operation a press let through.
    pub operations: Vec<crate::gate::Operation>,
    /// The overview reads sent, in order.
    pub reads: Vec<(Stamp, Why)>,
    /// The vault list read the opening asked for last.
    pub inventory: Option<InventoryRead>,
    /// The vault list reads asked for, in order.
    pub inventories: Vec<InventoryRead>,
}

pub fn fact<'a>(id: &'a str, name: &'a str, binding: u64) -> Fact<'a> {
    Fact {
        id,
        name,
        workspace: Some("Studio"),
        standing: Standing::Here { binding },
    }
}

impl World {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            reservations: Reservations::default(),
            dialog: Dialog::default(),
            gate: Gate::settled(now),
            now,
            clock: Shared::default(),
            calls: Calls::default(),
            candidates: picks::candidates([fact("ada", "Ada", 1), fact("bo", "Bo", 2)]),
            link: Some(1),
            held_rows: Some(Vec::new()),
            field: Zeroizing::new(String::new()),
            sent: Vec::new(),
            operations: Vec::new(),
            reads: Vec::new(),
            inventory: None,
            inventories: Vec::new(),
        }
    }

    /// The form filled for `url`, connected as `method`.
    pub fn form(&mut self, url: &str, method: Method) {
        self.dialog.edit_url(url);
        self.dialog.choose_method(method);
    }

    /// The header's name and key typed into the form.
    pub fn key(&mut self, header_name: &str, key: &str) {
        self.dialog.edit_header(header_name);
        self.type_key(key);
    }

    pub fn type_key(&mut self, key: &str) {
        *self.field = key.to_owned();
        self.dialog.key_edited(header_value_ok(key));
    }

    /// Continue to the review page, named and picked as given.
    pub fn review(&mut self, name: &str, picks: &[&str]) {
        assert!(self.dialog.continue_to_review(), "the form is complete");
        self.dialog.edit_name(name);
        for pick in picks {
            assert!(self.dialog.toggle_pick(pick, &self.candidates));
        }
    }

    /// A key form for the recorded address, reviewed.
    pub fn key_review(&mut self) {
        self.form(DOCS, Method::Key);
        self.key("X-API-Key", SENTINEL);
        self.review("Team docs", &[]);
    }

    pub fn approval(&self) -> Result<Approval, String> {
        self.dialog
            .approval(
                self.reservations.held(self.dialog.url()),
                &self.candidates,
                self.link,
            )
            .map_err(|blocked| format!("{blocked:?}"))
    }

    /// A press on Add server, as the window makes it: the gate lets the
    /// operation through, the key moves out of its field, and the first
    /// write goes.
    pub fn press(&mut self) -> Result<AttemptId, String> {
        self.press_as(Press::Direct)
    }

    pub fn press_as(&mut self, press: Press) -> Result<AttemptId, String> {
        let approval = self.approval()?;
        self.gate
            .press(&approval.operation, press, self.now)
            .map_err(|refusal| format!("{refusal:?}"))?;
        self.operations.push(approval.operation.clone());
        let key = (!self.field.is_empty()).then(|| KeyText::new(std::mem::take(&mut *self.field)));
        let (attempt, step) = self
            .reservations
            .start(&approval, key)
            .map_err(|refused| format!("{refused:?}"))?;
        self.dialog
            .pressed(&approval, attempt, self.link.expect("pressed on a link"));
        self.run(vec![step]);
        Ok(attempt)
    }

    /// Runs what the reservations asked for, counting each call.
    pub fn run(&mut self, steps: Vec<Step>) {
        for step in steps {
            match step {
                Step::Create { request, .. } => {
                    self.calls.creates += 1;
                    self.sent.push(request.2.as_ref().to_vec());
                }
                Step::Add { request, .. } => {
                    self.calls.adds += 1;
                    self.sent.push(request.2.clone());
                }
                Step::ReadOverview(why) => {
                    self.calls.overviews += 1;
                    let sent = self.clock.overview_sent();
                    match &why {
                        Why::Settle { url } => self.reservations.settle_sent(url, sent),
                        Why::Added { opening, attempt } => {
                            if *opening == self.dialog.opening() {
                                self.dialog.overview_sent(*attempt, sent);
                            }
                        }
                    }
                    self.reads.push((sent, why));
                }
                Step::StaleAccess => self.calls.stale += 1,
                Step::Report(report) => {
                    if let Some(read) = self.dialog.report(&report) {
                        self.list_read(read);
                    }
                }
                Step::Settled { url, in_list } => self.dialog.settled(&url, in_list),
            }
        }
    }

    pub fn list_read(&mut self, read: InventoryRead) {
        let body: Value = serde_json::from_slice(&read.request().2).unwrap();
        assert_eq!(body["method"], Op::ConnectorsList.name());
        self.calls.lists += 1;
        self.inventory = Some(read);
        self.inventories.push(read);
    }

    /// The key's create for `attempt` answered.
    pub fn create_answers(&mut self, attempt: AttemptId, reply: Result<Vec<u8>, CallError>) {
        let current = self
            .dialog
            .current_for(attempt, &self.candidates, self.link);
        let steps = self.reservations.created(
            attempt,
            reply.as_ref().map(Vec::as_slice),
            self.held_rows.as_deref(),
            current,
        );
        self.run(steps);
    }

    /// The key's create answered after the opening that pressed closed.
    pub fn create_answers_closed(&mut self, attempt: AttemptId, reply: Result<Vec<u8>, CallError>) {
        let steps = self.reservations.created(
            attempt,
            reply.as_ref().map(Vec::as_slice),
            self.held_rows.as_deref(),
            false,
        );
        self.run(steps);
    }

    pub fn add_answers(&mut self, attempt: AttemptId, reply: Result<Vec<u8>, CallError>) {
        let steps = self.reservations.added(attempt, reply);
        self.run(steps);
    }

    /// The overview read stamped `sent` answered, or failed (`None`).
    pub fn overview_answers(&mut self, sent: Stamp, overview: Option<Overview>) {
        let steps = self.reservations.overview_answered(sent, overview.as_ref());
        self.dialog.overview_answered(sent, overview.as_ref());
        self.run(steps);
    }

    /// The stamp of the last overview read sent.
    pub fn last_read(&self) -> Stamp {
        self.reads.last().expect("an overview read").0
    }

    /// The daemon link changed: the runtime's reservations and the opening
    /// are told before anything is read on the new link.
    pub fn reconnect(&mut self) {
        self.reservations.link_changed();
        self.dialog.link_changed();
        self.link = self.link.map_or(Some(1), |link| Some(link + 1));
    }

    /// The vault list read asked for last answered.
    pub fn list_answers(&mut self, reply: Result<Vec<u8>, CallError>) {
        let read = self.inventory.take().expect("a list read out");
        self.dialog
            .inventory_answered(read, reply.as_ref().map(Vec::as_slice));
    }

    /// The last write's `{method, params}`.
    pub fn last_sent(&self) -> Value {
        serde_json::from_slice(self.sent.last().expect("a write")).unwrap()
    }
}

pub fn body(value: Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&value).unwrap())
}

/// The vault kept the key as `id`, the incarnation given.
pub fn created(id: &str, incarnation: &str) -> Result<Vec<u8>, CallError> {
    body(json!({ "result": { "id": id, "incarnation": incarnation } }))
}

/// The vault's recorded `exists` answer.
pub fn exists() -> Result<Vec<u8>, CallError> {
    let sample: Value =
        serde_json::from_slice(fixture_bytes!("mcp-remote-key-v1/mcp-remote-key.json")).unwrap();
    body(sample["apikey.create"]["exists"]["body"].clone())
}

/// One of the vault's recorded refusals of a key's name.
pub fn invalid_name() -> Result<Vec<u8>, CallError> {
    let sample: Value =
        serde_json::from_slice(fixture_bytes!("mcp-remote-key-v1/mcp-remote-key.json")).unwrap();
    body(sample["apikey.create"]["refusals"]["short_hash"]["reply"]["body"].clone())
}

pub fn added(connection_id: &str, state: &str) -> Result<Vec<u8>, CallError> {
    body(json!({ "connection_id": connection_id, "state": state }))
}

pub fn declined() -> Result<Vec<u8>, CallError> {
    body(json!({ "outcome": "declined" }))
}

pub fn refusal(code: &str, detail: Option<Value>) -> Result<Vec<u8>, CallError> {
    let mut error = ErrorBody::new(code, "words this app never shows");
    error.detail = detail;
    Err(CallError::Module(error))
}

/// One of the recorded refusals of an add, as the client hands it over.
pub fn recorded_refusal(name: &str) -> Result<Vec<u8>, CallError> {
    let samples: Value = serde_json::from_slice(fixture_bytes!(
        "connections-app-v1.17/mcp-add-refusals.json"
    ))
    .unwrap();
    let frame = &samples[name]["reply"];
    match frame["type"].as_str() {
        Some("Response") => body(frame["body"].clone()),
        _ => refusal(
            frame["body"]["code"].as_str().unwrap(),
            frame["body"].get("detail").cloned(),
        ),
    }
}

/// No answer came after the request may have left.
pub fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "lost",
    ))))
}

/// Refused before it could leave this computer.
pub fn not_sent() -> Result<Vec<u8>, CallError> {
    Err(CallError::from(
        subc_protocol::FrameBuildError::BodyExceedsMax {
            body_len: 2,
            max: 1,
        },
    ))
}

/// A row of the vault's list for a key kept under `id`.
pub fn key_row(id: &str, incarnation: &str, state: &str) -> Value {
    json!({
        "id": id,
        "incarnation": incarnation,
        "kind": "api_key",
        "name": id,
        "category": "connector",
        "permissions": [],
        "setup": [],
        "status": { "state": state },
    })
}

/// The vault's list answering with `rows`.
pub fn listed(rows: Vec<Value>) -> Result<Vec<u8>, CallError> {
    body(json!({ "result": { "rows": rows, "version": "v", "watch": true } }))
}

pub fn connector(row: Value) -> Connector {
    serde_json::from_value(row).unwrap()
}

/// An overview listing `rows`.
pub fn overview(rows: Vec<Connection>) -> Overview {
    Overview {
        connections_complete: true,
        digest: "digest".into(),
        connections: rows,
        not_added: Vec::new(),
        bots: Vec::new(),
        search: Vec::new(),
    }
}

/// A server added at `url` as `id`.
pub fn added_row(id: &str, url: &str, state: Health) -> Connection {
    Connection {
        connection_id: id.into(),
        name: Some("Team docs".into()),
        account: None,
        credential: None,
        plugin: None,
        url: Some(url.into()),
        origin: Some(Origin::Added),
        kind: None,
        server_digest: None,
        server: None,
        command: None,
        args: Vec::new(),
        enabled_for: None,
        tools: None,
        start_error: None,
        purpose: None,
        env_var: None,
        missing_scopes: Vec::new(),
        missing_access: Vec::new(),
        ask_for_access: None,
        needs_access: None,
        change: None,
        problem: None,
        state,
    }
}
