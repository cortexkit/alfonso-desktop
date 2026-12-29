//! Window tests for the key an automation waits for: when its line has a
//! button, what each press sends, and when the form it opened goes. The
//! overviews, the vault's answers and the requests are the recorded ones, or
//! one with the change its test names, and every call the route would make
//! is counted.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::flows as rules;
use alfonso_core::sign_ins::state::{Effect, Read, ReadKind, SessionWatch, WriteBody, WriteKind};
use alfonso_core::wire::{SnapshotEvent, flows};
use rune::{ElementInfo, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::route::{self, Arrival, StandIn};
use super::*;
use crate::screen_tests::{
    assert_same_look, click, look_without, quiet_motion, rect_of, settle, window_of,
};
use crate::state::FIRST;

mod answers;
mod named;
mod note;
mod offered;
mod presses;
mod together;
mod withdrawn;

const AGENT: &str = "agent_0123456789abcdef";
const FLOW: &str = "example--flow-watch_fa0c99df808d3088";
const REF: &str = "00000000000000000000000000000001";
/// The first moment the recorded key can no longer be added. The recording
/// is never rewritten; the app's clock moves to it.
const DEADLINE: i64 = 120_000;
const EARLIER: i64 = DEADLINE - 5_000;
const SESSION: &str = "00000000000000000000000000000000";
const KEY: &str = "sk-SECRET-MARKER";
const HAS_KEY: &str = "This connection already has its key. Nothing was saved.";
/// What the line and the button call the recorded key once the vault has
/// described its provider.
const OPENAI: &str = "OpenAI (API Key)";

#[derive(Default)]
struct Recording {
    reads: Vec<Read>,
    homes: Vec<(WindowId, u64)>,
    writes: Vec<(WriteId, WriteKind, Value)>,
    watches: Vec<SessionWatch>,
    /// How often the vault's list was watched.
    lists_watched: usize,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::default();
}

fn record(_: &mut App, effect: Effect, _: &mut Tx) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::Read(read) => route.reads.push(read),
        Effect::Write { id, kind, body } => {
            let bytes = match body {
                WriteBody::Plain((_, _, body)) => body,
                WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
                WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
            };
            let body = serde_json::from_slice(&bytes).unwrap();
            route.writes.push((id, kind, body));
        }
        Effect::WatchSession(watch) => route.watches.push(watch),
        Effect::WatchInventory(_) => route.lists_watched += 1,
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("the form opens no page")
        }
    });
}

fn stand_in(link: Option<u64>) -> StandIn {
    StandIn {
        link,
        run: record,
        home: |window, serial| {
            ROUTE.with_borrow_mut(|route| route.homes.push((window, serial)));
        },
    }
}

fn fixture(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Basal's recorded overview `name` of an install that waits for a key.
fn asks(name: &str) -> Value {
    fixture(&format!("flows-phone-v1-connect-needed/{name}.json"))["response"]["result"].clone()
}

/// The recorded first install, with its one request changed.
fn asking(change: impl FnOnce(&mut Value)) -> Value {
    let mut reply = asks("overview-first-waiting");
    change(&mut reply["flows"][0]["connect_needed"][0]);
    reply
}

/// The recorded first install, asking for the keys `changes` make of it.
fn asking_for(changes: &[fn(&mut Value)]) -> Value {
    let mut reply = asks("overview-first-waiting");
    let row = &mut reply["flows"][0];
    let asked = row["connect_needed"][0].clone();
    row["connect_needed"] = changes
        .iter()
        .enumerate()
        .map(|(at, change)| {
            let mut asked = asked.clone();
            asked["connect_ref"] = format!("{:032}", at + 1).into();
            change(&mut asked);
            asked
        })
        .collect();
    reply
}

/// `reply` with a second flow after its own, waiting for the same.
fn beside_another(reply: &Value) -> Value {
    let mut both = reply.clone();
    let rows = both["flows"].as_array_mut().unwrap();
    let mut other = rows[0].clone();
    other["flow_id"] = "another-flow".into();
    rows.push(other);
    both
}

fn for_app_store(asked: &mut Value) {
    asked["provider"] = "appstoreconnect".into();
    asked["name"] = "store".into();
}

/// The vault's recorded answer to `secret.home` in `case`.
fn home(case: &str) -> Value {
    fixture(&format!("secret-home-desktop-v1/home.{case}.json"))["reply"].clone()
}

fn confirms(fingerprint: &str) -> Value {
    let mut reply = home("confirm");
    reply["result"]["desktop_approval"]["device_fingerprint"] = fingerprint.into();
    reply
}

/// The vault's recorded catalog: `ask` while it asks about voice and media,
/// else `automatic`.
fn providers(case: &str) -> Value {
    fixture("vault-safety-settings-v1/vault-safety-settings.json")["login.providers"][case]["reply"]
        ["body"]
        .clone()
}

fn described() -> Value {
    fixture("connect-flow-v1/connect-describe.json")["cases"]["desktop_disconnected"]["body"]
        .clone()
}

fn vault_reply(path: &[&str]) -> Value {
    let mut value = &fixture("desktop-vault-actions-v1/desktop-vault-actions.json");
    for step in path {
        value = match step.parse::<usize>() {
            Ok(at) => &value[at],
            Err(_) => &value[*step],
        };
    }
    value["body"].clone()
}

fn modules(provides: &[&str]) -> subc_client_rs::CatalogList {
    serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": "claustrum", "ready": true, "roles": [], "control_ops": [],
        "nonce_verified": true,
        "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
    }]}))
    .unwrap()
}

fn lost() -> CallError {
    CallError::OutcomeUnknown("lost reply".into())
}

/// The Flows place at the recorded Alfonso with its flow picked, over a
/// connection that stands in for the vault's.
struct Rig {
    rt: Runtime<App>,
    clock: Rc<Cell<i64>>,
}

impl Rig {
    /// Connected to a vault that saves one key a connection, with `reply`
    /// taken five seconds before its key's time is up, and nothing answered.
    fn waiting(reply: &Value) -> Self {
        Self::connected(reply, Some(1), &["connect-ref-bound/v1"])
    }

    fn connected(reply: &Value, modules_read_on: Option<u64>, provides: &[&str]) -> Self {
        let rt = window_of((1400., 1000.));
        Self::over(rt, reply, modules_read_on, provides)
    }

    fn over(
        mut rt: Runtime<App>,
        reply: &Value,
        modules_read_on: Option<u64>,
        provides: &[&str],
    ) -> Self {
        ROUTE.with_borrow_mut(|route| *route = Recording::default());
        let clock = Rc::new(Cell::new(EARLIER));
        let modules = modules(provides);
        rt.update(|s, _| {
            s.model.source = Source::Live;
            s.model.now = clock.get();
            s.model.agents[0].id = AGENT.into();
            s.model.agents[0].name = "Juniper".into();
            s.test_clock = Some(clock.clone());
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.panes.sign_ins.route.stand_in = Some(stand_in(Some(1)));
            if let Some(link) = modules_read_on {
                s.data.local_vault.observe(link, Some(&modules));
            }
            s.show_view_keyed("Flows");
            rules::change_scope(&mut s.data.flows, Some(AGENT.into()));
            take(s, reply);
            rules::pick(&mut s.data.flows, FLOW.into());
        });
        quiet_motion(&mut rt);
        settle(&mut rt, 3);
        Self { rt, clock }
    }

    /// `waiting`, with every read answered as recorded, the catalog as
    /// `case`.
    fn ready(reply: &Value, case: &str) -> Self {
        Self::with_catalog(reply, &providers(case))
    }

    fn with_catalog(reply: &Value, catalog: &Value) -> Self {
        let mut rig = Self::waiting(reply);
        rig.answer_reads(catalog);
        rig
    }

    /// Answers every read of a window that waits, and says which were asked.
    fn answer_reads(&mut self, catalog: &Value) -> Vec<String> {
        self.answer_home(&home("confirm"));
        self.answer_catalog(catalog);
        self.answer_services(&described());
        self.asked()
    }

    /// Takes `reply` as the watch's newest overview.
    fn now_reads(&mut self, reply: &Value) {
        self.rt.update(|s, _| take(s, reply));
        settle(&mut self.rt, 3);
    }

    /// The calls that read, by name, since the last look.
    fn asked(&mut self) -> Vec<String> {
        settle(&mut self.rt, 2);
        ROUTE.with_borrow_mut(|route| {
            let homes = std::mem::take(&mut route.homes);
            let reads = std::mem::take(&mut route.reads);
            homes
                .iter()
                .map(|_| "secret.home".to_owned())
                .chain(reads.iter().map(|read| {
                    let body: Value = serde_json::from_slice(&read.request().2).unwrap();
                    body["method"].as_str().unwrap().to_owned()
                }))
                .collect()
        })
    }

    fn land(&mut self, arrival: Arrival) {
        self.rt.update(|s, tx| {
            route::apply(s, arrival, tx);
        });
        settle(&mut self.rt, 3);
    }

    /// Answers the last `secret.home` asked.
    fn answer_home(&mut self, reply: &Value) {
        self.answer_home_with(Ok(serde_json::to_vec(reply).unwrap()));
    }

    fn answer_home_with(&mut self, reply: Result<Vec<u8>, CallError>) {
        let (window, serial) =
            ROUTE.with_borrow(|route| *route.homes.last().expect("the vault was asked"));
        self.land(Arrival::Home(window, serial, reply));
    }

    fn answer_read(
        &mut self,
        wanted: impl Fn(&ReadKind) -> bool,
        reply: Result<Vec<u8>, CallError>,
    ) {
        let read = ROUTE.with_borrow(|route| {
            let mut reads = route.reads.iter().rev();
            reads.find(|read| wanted(&read.kind)).cloned()
        });
        self.land(Arrival::Read(read.expect("the read was asked"), reply));
    }

    fn answer_catalog(&mut self, reply: &Value) {
        self.answer_read(
            |kind| *kind == ReadKind::Providers,
            Ok(serde_json::to_vec(reply).unwrap()),
        );
    }

    fn answer_services(&mut self, reply: &Value) {
        self.answer_read(
            |kind| matches!(kind, ReadKind::FlowServices(_)),
            Ok(serde_json::to_vec(reply).unwrap()),
        );
    }

    fn pane(&self) -> u64 {
        let panes = self.rt.state.view_of(FIRST).root.panes();
        panes
            .into_iter()
            .find(|(_, kind)| *kind == Component::FlowDetails)
            .unwrap()
            .0
    }

    fn elements(&self) -> Vec<ElementInfo> {
        let mut all = self.rt.elements();
        all.retain(|element| !element.exiting);
        all
    }

    /// Each "Key needed" line, checked to say aloud what it shows.
    fn lines(&self) -> Vec<String> {
        let all = self.elements();
        let mut lines: Vec<&ElementInfo> = all
            .iter()
            .filter(|e| {
                e.role == "label"
                    && e.label
                        .as_deref()
                        .is_some_and(|said| said.starts_with("Key needed: "))
            })
            .collect();
        lines.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        lines
            .into_iter()
            .map(|line| {
                let said = line.label.clone().unwrap();
                let value = said.strip_prefix("Key needed: ").unwrap();
                let [_, top, _, height] = line.rect;
                assert!(
                    all.iter().any(|e| e.text.as_deref() == Some(value)
                        && (top - 1. ..top + height).contains(&e.rect[1])),
                    "{said} is drawn as it is spoken"
                );
                value.to_owned()
            })
            .collect()
    }

    /// What each Add key… button says aloud, and whether it can be pressed.
    /// Each is checked to be drawn at the end of its own line.
    fn buttons(&self) -> Vec<(String, bool)> {
        let all = self.elements();
        let mut buttons: Vec<&ElementInfo> = all
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("flow-key-add-"))
            })
            .collect();
        buttons.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        let drawn = all
            .iter()
            .filter(|e| e.text.as_deref() == Some("Add key…"))
            .count();
        assert_eq!(buttons.len(), drawn, "every button is drawn and spoken");
        buttons
            .into_iter()
            .map(|button| {
                assert_eq!(button.role, "button");
                let label = button.label.clone().unwrap();
                let name = label.strip_prefix("Add key for ").expect("spoken in full");
                let middle = button.rect[1] + button.rect[3] / 2.;
                assert!(
                    all.iter().any(|e| e.role == "label"
                        && e.label.as_deref() == Some(&format!("Key needed: {name}"))
                        && (e.rect[1]..e.rect[1] + e.rect[3]).contains(&middle)
                        && e.rect[0] + e.rect[2] <= button.rect[0]),
                    "{label} stands at the end of its line"
                );
                (label, !button.disabled)
            })
            .collect()
    }

    /// The rectangle of the one button, or of the `at`th.
    fn button(&self, at: usize) -> [f32; 4] {
        let mut buttons: Vec<[f32; 4]> = self
            .elements()
            .into_iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("flow-key-add-"))
            })
            .map(|e| e.rect)
            .collect();
        buttons.sort_by(|a, b| a[1].total_cmp(&b[1]));
        buttons[at]
    }

    fn assert_ready(&self) {
        assert_eq!(self.lines(), [OPENAI]);
        assert_eq!(self.buttons(), [(format!("Add key for {OPENAI}"), true)]);
    }

    /// Clicks the control keyed `key`, a moment after the last press.
    fn press(&mut self, key: &str) {
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        self.click(rect);
    }

    fn click(&mut self, rect: [f32; 4]) {
        self.later();
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    /// Lets enough time pass that two presses never make a double click.
    fn later(&mut self) {
        self.rt.frame(1.);
    }

    fn open(&mut self) {
        let button = self.button(0);
        self.click(button);
    }

    fn key(&mut self, key: Key) {
        self.later();
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt, 3);
    }

    fn shift_tab(&mut self) {
        let mods = Mods {
            shift: true,
            ..Mods::default()
        };
        self.rt.key(KeyEvent {
            key: Key::Tab,
            mods,
        });
        settle(&mut self.rt, 3);
    }

    fn type_text(&mut self, text: &str) {
        self.rt.key(KeyEvent {
            key: Key::Text(text.into()),
            mods: Mods::default(),
        });
        settle(&mut self.rt, 2);
    }

    fn focused(&self) -> Option<String> {
        self.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    fn shows(&self, words: &str) -> bool {
        self.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(words))
    }

    /// Whether the control keyed `key`, which is drawn, takes no press.
    fn disabled(&self, key: &str) -> bool {
        let drawn = self.elements();
        let control = drawn.iter().find(|e| e.key.as_deref() == Some(key));
        control.unwrap_or_else(|| panic!("{key} is drawn")).disabled
    }

    /// The words of the form, from the top down, buttons included.
    fn form(&self) -> Option<Vec<String>> {
        let [x, y, w, h] = self
            .elements()
            .into_iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("flow-key-form-"))
            })?
            .rect;
        let mut inside: Vec<_> = self
            .elements()
            .into_iter()
            .filter(|e| {
                let [a, b, c, d] = e.rect;
                a >= x - 0.5 && b >= y - 0.5 && a + c <= x + w + 0.5 && b + d <= y + h + 0.5
            })
            .filter_map(|e| Some((e.rect, e.text?)))
            .collect();
        // Words side by side can stand a little apart in height.
        let line = |rect: &[f32; 4]| ((rect[1] + rect[3] / 2.) / 6.).round();
        inside.sort_by(|(a, _), (b, _)| line(a).total_cmp(&line(b)).then(a[0].total_cmp(&b[0])));
        Some(inside.into_iter().map(|(_, words)| words).collect())
    }

    /// The number of the open form.
    fn opening(&self) -> u64 {
        let form = self.rt.state.panes.sign_ins.flow_keys.form.as_ref();
        form.expect("a form is open").opening
    }

    fn is_open(&self) -> bool {
        let open = self.rt.state.panes.sign_ins.flow_keys.form.is_some();
        assert_eq!(open, self.form().is_some(), "what is held is drawn");
        assert_eq!(
            open,
            self.rt.state.panes.sign_ins.vault.flow_key().is_some(),
            "the window and core hold the same form"
        );
        open
    }

    /// The writes sent since the last look, whole.
    fn sent(&mut self) -> Vec<Value> {
        ROUTE.with_borrow_mut(|route| {
            std::mem::take(&mut route.writes)
                .into_iter()
                .map(|(id, kind, body)| {
                    LAST.set(Some((id, kind)));
                    body
                })
                .collect()
        })
    }

    /// The one write sent since the last look.
    fn sent_one(&mut self) -> Value {
        let mut sent = self.sent();
        assert_eq!(sent.len(), 1, "{sent:?}");
        sent.remove(0)
    }

    /// Answers the write [`Self::sent`] saw last.
    fn reply(&mut self, reply: Result<Vec<u8>, CallError>) {
        let (id, kind) = LAST.get().expect("a write was sent");
        self.land(Arrival::Write(id, kind, reply));
    }

    fn reply_with(&mut self, reply: &Value) {
        self.reply(Ok(serde_json::to_vec(reply).unwrap()));
    }

    /// The vault opens the key step just asked for.
    fn vault_opens(&mut self) {
        self.reply_with(&vault_reply(&["login.start", "key"]));
    }

    fn event(&mut self, body: &Value) {
        let watch = self.watch();
        self.land(Arrival::Session(
            watch,
            Ok(serde_json::to_vec(body).unwrap()),
        ));
    }

    /// The watch on the session opened last.
    fn watch(&self) -> SessionWatch {
        ROUTE.with_borrow(|route| route.watches.last().unwrap().clone())
    }

    /// The event that ends the recorded session `case`.
    fn ends(&mut self, case: &str) {
        self.event(&vault_reply(&["login.watch", case, "1"]));
    }

    /// Opens a single key's form, with the vault's step open and `KEY` typed.
    fn typed(&mut self) {
        self.open();
        assert_eq!(self.sent_one(), start(REF, None));
        self.vault_opens();
        self.type_text(KEY);
    }

    /// Presses Save on a key typed as in [`Self::typed`].
    fn saved(&mut self) {
        self.typed();
        self.press(draw::SAVE);
        assert_eq!(self.sent_one(), complete());
    }
}

/// How the name of an Add key… button begins. The number after it counts the
/// offers the pane has drawn, over all cases.
const OFFER: &str = "/flow-key-";

/// One window that several cases use in turn, each starting as from a new
/// one with `reply` and the catalog `case` ([`Rig::ready`]).
struct InTurn<'a> {
    reply: &'a Value,
    case: &'a str,
    rig: Option<Rig>,
    /// What the new window showed as the first case began, and what it had
    /// asked by then.
    new: (Vec<String>, Vec<String>),
}

impl<'a> InTurn<'a> {
    fn new(reply: &'a Value, case: &'a str) -> Self {
        Self {
            reply,
            case,
            rig: None,
            new: Default::default(),
        }
    }

    /// The window for the case `what`. What the case before it did to the
    /// sign-ins, the flows and the vault is dropped, everything is asked for
    /// and answered anew, and the window must then have asked and show what
    /// it did when it was new.
    fn ready(&mut self, what: &str) -> &mut Rig {
        let catalog = providers(self.case);
        // Time doesn't go back, so a window in which it moved isn't used again.
        // Nor is one that has built its list of agents anew from its service's
        // answers: there are none here, so that list is empty.
        let used = self
            .rig
            .take()
            .filter(|rig| rig.clock.get() == EARLIER && !rig.rt.state.model.agents.is_empty());
        let Some(mut used) = used else {
            let mut rig = Rig::waiting(self.reply);
            let asked = rig.answer_reads(&catalog);
            self.new = (look_without(&rig.rt, OFFER), asked);
            return self.rig.insert(rig);
        };
        used.rt.pointer_move(-1., -1.);
        used.rt.update(|s, tx| {
            tx.blur();
            *s.panes.sign_ins = Default::default();
            *s.data.flows = Default::default();
            *s.data.local_vault = Default::default();
            s.show_view_keyed("Focus");
        });
        settle(&mut used.rt, 2);
        let mut rig = Rig::over(used.rt, self.reply, Some(1), &["connect-ref-bound/v1"]);
        assert_eq!(rig.answer_reads(&catalog), self.new.1, "{what}: the reads");
        assert_same_look(&look_without(&rig.rt, OFFER), &self.new.0, what);
        assert_eq!(rig.sent(), [Value::Null; 0], "{what}: before the case");
        self.rig.insert(rig)
    }
}

thread_local! {
    static LAST: Cell<Option<(WriteId, WriteKind)>> = const { Cell::new(None) };
}

fn take(s: &mut App, reply: &Value) {
    let (overview, unreadable) = flows::overview(reply).unwrap();
    let notice = SnapshotEvent::Notice(overview, unreadable);
    assert_eq!(s.data.flows.apply_event(Some(AGENT.into()), notice), None);
}

fn start(connect_ref: &str, media: Option<bool>) -> Value {
    let mut body = json!({"method": "login.start", "params": {
        "provider": "openai", "id": "apikey:openai", "replace": false,
        "connect_ref": connect_ref,
    }});
    if let Some(media) = media {
        body["params"]["media"] = media.into();
    }
    body
}

fn complete() -> Value {
    json!({"method": "login.complete", "params": {"session": SESSION, "key": KEY}})
}

/// The vault's recorded answer `case` to `key.create`.
fn created(case: &str) -> Value {
    fixture("token-key-v1.1/desktop-key.json")["key.create"][case]["body"].clone()
}

fn cancel() -> Value {
    json!({"method": "login.cancel", "params": {"session": SESSION}})
}
